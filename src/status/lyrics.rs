// SPDX-License-Identifier: LicenseRef-Unknown
//! Local LRC / enhanced LRC lyrics parsing and playback sync helpers.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MAX_LYRICS_FILE_BYTES: u64 = 512 * 1024;
pub const MAX_LYRICS_LINES: usize = 512;
pub const MAX_EMBEDDED_SCAN_BYTES: u64 = 4 * 1024 * 1024;
const MAX_LYRIC_LINE_CHARS: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<LyricWord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    pub synced: bool,
    pub instrumental: bool,
    pub source: Option<String>,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Index of the line playing at `position_ms`, or None before the
    /// first timestamp / for unsynced or empty lyrics.
    pub fn line_index_at(&self, position_ms: u64) -> Option<usize> {
        if !self.synced || self.lines.is_empty() {
            return None;
        }
        if position_ms < self.lines[0].start_ms {
            return None;
        }
        let mut low = 0usize;
        let mut high = self.lines.len();
        while low + 1 < high {
            let mid = low + (high - low) / 2;
            if self.lines[mid].start_ms <= position_ms {
                low = mid;
            } else {
                high = mid;
            }
        }
        Some(low)
    }
}

/// Pure playback cursor over parsed lyrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricsState {
    pub lyrics: Lyrics,
    pub position_ms: u64,
    pub current_index: Option<usize>,
}

impl LyricsState {
    pub fn new(lyrics: Lyrics) -> Self {
        let mut state = Self {
            lyrics,
            position_ms: 0,
            current_index: None,
        };
        state.sync();
        state
    }

    pub fn update(&mut self, position_ms: u64) -> bool {
        self.position_ms = position_ms;
        let next = self.lyrics.line_index_at(position_ms);
        let changed = next != self.current_index;
        self.current_index = next;
        changed
    }

    pub fn sync(&mut self) {
        self.current_index = self.lyrics.line_index_at(self.position_ms);
    }

    pub fn current_line(&self) -> Option<&LyricLine> {
        self.current_index
            .and_then(|index| self.lyrics.lines.get(index))
    }

    /// 0..1 progress through the highlighted line.
    pub fn line_progress(&self) -> f32 {
        let Some(line) = self.current_line() else {
            return 0.0;
        };
        if line.end_ms <= line.start_ms {
            return if self.position_ms >= line.start_ms {
                1.0
            } else {
                0.0
            };
        }
        let span = (line.end_ms - line.start_ms) as f32;
        ((self.position_ms.saturating_sub(line.start_ms)) as f32 / span).clamp(0.0, 1.0)
    }

    /// 0..1 progress through one word of the highlighted line. Falls back
    /// to line progress for lines without enhanced word timestamps.
    pub fn word_progress(&self, word_index: usize) -> f32 {
        let Some(line) = self.current_line() else {
            return 0.0;
        };
        let Some(word) = line.words.get(word_index) else {
            return 0.0;
        };
        if word.end_ms > word.start_ms {
            let span = (word.end_ms - word.start_ms) as f32;
            ((self.position_ms.saturating_sub(word.start_ms)) as f32 / span).clamp(0.0, 1.0)
        } else if self.position_ms >= word.start_ms {
            1.0
        } else {
            0.0
        }
    }

    /// First visible line for a viewport of `rows` with the current line
    /// anchored at `anchor_row` when possible.
    pub fn scroll_start(&self, rows: usize, anchor_row: usize) -> usize {
        lyrics_scroll_start(
            self.lyrics.lines.len(),
            self.current_index,
            rows,
            anchor_row,
        )
    }
}

/// Window arithmetic for a scrolling lyric list. Keeps the highlighted
/// line at `anchor_row` once enough lines exist, clamped to the list tail.
pub fn lyrics_scroll_start(
    line_count: usize,
    current_index: Option<usize>,
    rows: usize,
    anchor_row: usize,
) -> usize {
    if line_count == 0 || rows == 0 {
        return 0;
    }
    let anchor = anchor_row.min(rows.saturating_sub(1));
    let current = current_index.unwrap_or(0).min(line_count.saturating_sub(1));
    let start = current.saturating_sub(anchor);
    start.min(line_count.saturating_sub(rows))
}

fn clean_lyric_text(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_LYRIC_LINE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parse_seconds_ms(text: &str) -> Option<u64> {
    let text = text.trim();
    let (whole, frac) = match text.split_once('.').or_else(|| text.split_once(',')) {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    let whole = if whole.is_empty() { "0" } else { whole };
    let seconds = whole.parse::<u64>().ok()?;
    if !frac.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let digits: String = frac.chars().take(3).collect();
    let millis = match digits.len() {
        0 => 0,
        1 => digits.parse::<u64>().ok()? * 100,
        2 => digits.parse::<u64>().ok()? * 10,
        3 => digits.parse::<u64>().ok()?,
        _ => 0,
    };
    Some(seconds.saturating_mul(1000).saturating_add(millis))
}

fn parse_lrc_timestamp(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    match parts.as_slice() {
        [minutes, rest] => {
            let minutes = minutes.trim().parse::<u64>().ok()?;
            let ms = parse_seconds_ms(rest)?;
            Some(minutes.saturating_mul(60_000).saturating_add(ms))
        }
        [hours, minutes, rest] => {
            let hours = hours.trim().parse::<u64>().ok()?;
            let minutes = minutes.trim().parse::<u64>().ok()?;
            let ms = parse_seconds_ms(rest)?;
            Some(
                hours
                    .saturating_mul(3_600_000)
                    .saturating_add(minutes.saturating_mul(60_000))
                    .saturating_add(ms),
            )
        }
        _ => None,
    }
}

fn looks_like_metadata(inner: &str) -> bool {
    let Some((key, _)) = inner.split_once(':') else {
        return false;
    };
    !key.trim().is_empty()
        && key
            .trim()
            .chars()
            .all(|ch| ch.is_ascii_alphabetic() || ch == '_')
}

fn metadata_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (found, value) = inner.split_once(':')?;
    found
        .trim()
        .eq_ignore_ascii_case(key)
        .then_some(value.trim())
}

fn apply_offset(timestamp: u64, offset_ms: i64) -> u64 {
    if offset_ms >= 0 {
        timestamp.saturating_add(offset_ms as u64)
    } else {
        timestamp.saturating_sub(offset_ms.unsigned_abs())
    }
}

fn parse_enhanced(content: &str, line_start: u64) -> (String, Vec<(u64, String)>) {
    if !content.contains('<') {
        return (clean_lyric_text(content), Vec::new());
    }
    let mut words = Vec::new();
    let mut plain = String::new();
    let mut cursor = 0usize;
    let mut segment_start = 0usize;
    let mut word_start = line_start;
    while let Some(relative) = content[cursor..].find('<') {
        let open = cursor + relative;
        let Some(close_relative) = content[open + 1..].find('>') else {
            break;
        };
        let close = open + 1 + close_relative;
        let inner = &content[open + 1..close];
        let Some(timestamp) = parse_lrc_timestamp(inner) else {
            cursor = close + 1;
            continue;
        };
        let segment = &content[segment_start..open];
        plain.push_str(segment);
        let text = clean_lyric_text(segment);
        if !text.is_empty() {
            words.push((word_start, text));
        }
        word_start = timestamp;
        segment_start = close + 1;
        cursor = close + 1;
    }
    let tail = &content[segment_start..];
    plain.push_str(tail);
    let text = clean_lyric_text(tail);
    if !text.is_empty() {
        words.push((word_start, text));
    }
    (clean_lyric_text(&plain), words)
}

fn estimate_line_end(start_ms: u64, text: &str) -> u64 {
    let chars = text.chars().filter(|ch| !ch.is_whitespace()).count() as u64;
    let span = (chars.saturating_mul(80)).clamp(1500, 15_000);
    start_ms.saturating_add(span)
}

fn plain_lyrics(input: &str) -> Lyrics {
    let lines: Vec<LyricLine> = input
        .lines()
        .map(clean_lyric_text)
        .filter(|text| !text.is_empty())
        .take(MAX_LYRICS_LINES)
        .map(|text| LyricLine {
            text,
            ..LyricLine::default()
        })
        .collect();
    Lyrics {
        lines,
        synced: false,
        instrumental: false,
        source: None,
    }
}

/// Parses standard and enhanced LRC. Supports multiple `[mm:ss.xx]` stamps
/// on one line, `[offset:ms]`, and `<mm:ss.xx>` word timestamps. Plain text
/// without timestamps is returned as unsynced lines.
pub fn parse_lrc(input: &str) -> Lyrics {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut offset_ms = 0i64;
    for raw in input.lines() {
        if let Some(value) = metadata_value(raw, "offset") {
            offset_ms = value.parse::<i64>().unwrap_or(0);
        }
    }

    let mut timed: Vec<LyricLine> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    for raw in input.lines() {
        let line = raw.trim_end_matches('\r');
        let mut rest = line.trim_start();
        if rest.is_empty() {
            continue;
        }
        let mut stamps = Vec::new();
        let mut metadata = false;
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let inner = &rest[1..close];
            if let Some(stamp) = parse_lrc_timestamp(inner) {
                stamps.push(stamp);
                rest = &rest[close + 1..];
            } else if looks_like_metadata(inner) {
                metadata = true;
                break;
            } else {
                break;
            }
        }
        if metadata {
            continue;
        }
        if stamps.is_empty() {
            let text = clean_lyric_text(line);
            if !text.is_empty() {
                plain.push(text);
            }
            continue;
        }
        let content = rest.trim();
        let (text, raw_words) = parse_enhanced(content, stamps[0]);
        for stamp in stamps {
            let adjusted = apply_offset(stamp, offset_ms);
            let shift = i64::from(adjusted as i64 - stamp as i64);
            let mut words = Vec::with_capacity(raw_words.len());
            for (word_start, word_text) in &raw_words {
                let shifted = (*word_start as i64 + shift).max(0) as u64;
                words.push(LyricWord {
                    start_ms: shifted,
                    end_ms: 0,
                    text: word_text.clone(),
                });
            }
            timed.push(LyricLine {
                start_ms: adjusted,
                end_ms: 0,
                text: text.clone(),
                words,
            });
        }
        if timed.len() >= MAX_LYRICS_LINES {
            break;
        }
    }

    if timed.is_empty() {
        return plain_lyrics(&plain.join("\n"));
    }

    timed.sort_by_key(|line| line.start_ms);
    timed.truncate(MAX_LYRICS_LINES);
    let count = timed.len();
    for index in 0..count {
        let start = timed[index].start_ms;
        if timed[index].end_ms <= start {
            let next = if index + 1 < count {
                timed[index + 1].start_ms
            } else {
                estimate_line_end(start, &timed[index].text)
            };
            timed[index].end_ms = next.max(start);
        }
        let end = timed[index].end_ms;
        let word_count = timed[index].words.len();
        for word_index in 0..word_count {
            let next_word = if word_index + 1 < word_count {
                timed[index].words[word_index + 1].start_ms
            } else {
                end
            };
            let word = &mut timed[index].words[word_index];
            if word.start_ms < start {
                word.start_ms = start;
            }
            if word.end_ms <= word.start_ms {
                word.end_ms = next_word.max(word.start_ms).min(end.max(word.start_ms));
            }
        }
    }

    Lyrics {
        lines: timed,
        synced: true,
        instrumental: false,
        source: None,
    }
}

fn be_u32(bytes: &[u8]) -> Option<u32> {
    let bytes: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes))
}

fn be_u24(bytes: &[u8]) -> Option<usize> {
    let bytes = bytes.get(..3)?;
    Some(((bytes[0] as usize) << 16) | ((bytes[1] as usize) << 8) | bytes[2] as usize)
}

fn synchsafe(bytes: &[u8]) -> Option<usize> {
    let bytes = bytes.get(..4)?;
    if bytes.iter().any(|byte| byte & 0x80 != 0) {
        return None;
    }
    Some(
        ((bytes[0] as usize) << 21)
            | ((bytes[1] as usize) << 14)
            | ((bytes[2] as usize) << 7)
            | bytes[3] as usize,
    )
}

fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| *byte as char).collect()
}

fn decode_utf16(bytes: &[u8], default_big_endian: bool) -> String {
    if bytes.len() < 2 {
        return String::new();
    }
    let (big_endian, start) = if bytes[0] == 0xFF && bytes[1] == 0xFE {
        (false, 2)
    } else if bytes[0] == 0xFE && bytes[1] == 0xFF {
        (true, 2)
    } else {
        (default_big_endian, 0)
    };
    let mut units = Vec::new();
    let mut index = start;
    while index + 1 < bytes.len() {
        let unit = if big_endian {
            u16::from_be_bytes([bytes[index], bytes[index + 1]])
        } else {
            u16::from_le_bytes([bytes[index], bytes[index + 1]])
        };
        if unit == 0 {
            break;
        }
        units.push(unit);
        index += 2;
    }
    String::from_utf16_lossy(&units)
}

fn decode_id3_text(encoding: u8, bytes: &[u8]) -> String {
    let trimmed = match encoding {
        0 | 3 => {
            let end = bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(bytes.len());
            &bytes[..end]
        }
        _ => bytes,
    };
    match encoding {
        0 => decode_latin1(trimmed),
        1 => decode_utf16(trimmed, false),
        2 => decode_utf16(trimmed, true),
        3 => String::from_utf8_lossy(trimmed).into_owned(),
        _ => decode_latin1(trimmed),
    }
}

fn decode_lyrics_frame(payload: &[u8]) -> Option<String> {
    if payload.len() < 4 {
        return None;
    }
    let encoding = payload[0];
    let body = &payload[4..];
    let text = match encoding {
        1 | 2 => {
            let mut descriptor_end = None;
            let mut index = 0usize;
            while index + 1 < body.len() {
                if body[index] == 0 && body[index + 1] == 0 {
                    descriptor_end = Some(index + 2);
                    break;
                }
                index += 2;
            }
            decode_id3_text(encoding, &body[descriptor_end?..])
        }
        _ => {
            let descriptor_end = body.iter().position(|byte| *byte == 0)? + 1;
            decode_id3_text(encoding, &body[descriptor_end..])
        }
    };
    let trimmed = text.trim_matches('\0').trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn extract_id3v2_lyrics(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" {
        return None;
    }
    let version = bytes[3];
    if !(2..=4).contains(&version) {
        return None;
    }
    let flags = bytes[5];
    let tag_size = synchsafe(&bytes[6..10])?;
    let end = 10usize.saturating_add(tag_size).min(bytes.len());
    let mut pos = 10usize;
    if flags & 0x40 != 0 {
        if version == 4 {
            let ext = synchsafe(bytes.get(pos..pos + 4)?)?;
            pos = pos.saturating_add(ext.max(4));
        } else if version >= 3 {
            let ext = be_u32(bytes.get(pos..pos + 4)?)? as usize;
            pos = pos.saturating_add(ext.max(4));
        }
    }
    while pos < end {
        let (id, size, header_len) = if version == 2 {
            if pos + 6 > end {
                break;
            }
            let size = be_u24(&bytes[pos + 3..pos + 6])?;
            (&bytes[pos..pos + 3], size, 6usize)
        } else {
            if pos + 10 > end {
                break;
            }
            let size = if version == 4 {
                synchsafe(&bytes[pos + 4..pos + 8])?
            } else {
                be_u32(&bytes[pos + 4..pos + 8])? as usize
            };
            (&bytes[pos..pos + 4], size, 10usize)
        };
        if id.first().copied().unwrap_or(0) == 0 || size == 0 {
            break;
        }
        let data_start = pos.saturating_add(header_len);
        let data_end = data_start.saturating_add(size).min(end);
        if data_end < data_start || data_start >= bytes.len() {
            break;
        }
        if matches!(id, b"USLT" | b"ULT") || matches!(id, b"SYLT" | b"SLT") {
            if let Some(text) = decode_lyrics_frame(&bytes[data_start..data_end]) {
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
        }
        pos = data_end;
    }
    None
}

fn scan_lrc_block(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 8 {
        return None;
    }
    for start in 0..bytes.len().saturating_sub(7) {
        if bytes[start] != b'[' || !bytes[start + 1].is_ascii_digit() {
            continue;
        }
        let has_colon = bytes[start + 1..(start + 5).min(bytes.len())]
            .iter()
            .any(|byte| *byte == b':');
        if !has_colon {
            continue;
        }
        let max_end = bytes.len().min(start.saturating_add(256 * 1024));
        let mut end = start;
        while end < max_end {
            let byte = bytes[end];
            if byte == 0 || (byte < 0x20 && !matches!(byte, b'\n' | b'\r' | b'\t')) {
                break;
            }
            end += 1;
        }
        if end <= start + 6 {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes[start..end]).into_owned();
        let parsed = parse_lrc(&text);
        if !parsed.lines.is_empty() {
            return Some(text);
        }
    }
    None
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn scan_vorbis_lyrics(bytes: &[u8]) -> Option<String> {
    for key in [
        b"LYRICS=".as_slice(),
        b"UNSYNCEDLYRICS=".as_slice(),
        b"SYNCEDLYRICS=".as_slice(),
    ] {
        let Some(index) = find_bytes(bytes, key) else {
            continue;
        };
        let start = index + key.len();
        let mut end = start;
        while end < bytes.len() {
            let byte = bytes[end];
            if byte == 0
                || (byte < 0x20 && !matches!(byte, b'\n' | b'\r' | b'\t'))
            {
                break;
            }
            end += 1;
        }
        if end <= start {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes[start..end]).trim().to_owned();
        if !text.is_empty() && !parse_lrc(&text).lines.is_empty() {
            return Some(text);
        }
    }
    None
}

/// Extracts embedded lyrics from ID3v2 USLT/ULT frames, Vorbis
/// `LYRICS`/`UNSYNCEDLYRICS` comments, or an embedded timestamped LRC text
/// block.
pub fn extract_embedded_lyrics(bytes: &[u8]) -> Option<String> {
    if let Some(text) = extract_id3v2_lyrics(bytes) {
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    if let Some(text) = scan_vorbis_lyrics(bytes) {
        return Some(text);
    }
    if let Some(text) = scan_lrc_block(bytes) {
        return Some(text);
    }
    None
}

fn read_text_bounded(path: &Path, limit: u64) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    String::from_utf8(bytes).ok().or_else(|| {
        let bytes = fs::read(path).ok()?;
        (bytes.len() as u64 <= limit).then(|| String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn read_prefix(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

fn sidecar_paths(path: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let with_lrc = path.with_extension("lrc");
    out.push(with_lrc);
    let upper = path.with_extension("LRC");
    if !out.contains(&upper) {
        out.push(upper);
    }
    if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
        if let Some(parent) = path.parent() {
            let appended = parent.join(format!("{file_name}.lrc"));
            if !out.contains(&appended) {
                out.push(appended);
            }
        }
    }
    out
}

fn load_lrc_file(path: &Path, source: impl Into<String>) -> Option<Lyrics> {
    let text = read_text_bounded(path, MAX_LYRICS_FILE_BYTES)?;
    let mut parsed = parse_lrc(&text);
    if parsed.lines.is_empty() {
        return None;
    }
    parsed.source = Some(source.into());
    Some(parsed)
}

/// Loads lyrics for a local audio file: first an explicit `.lrc` path or
/// sidecar `song.lrc` / `song.<ext>.lrc`, then embedded metadata in the
/// audio file (bounded prefix scan).
pub fn load_lyrics(path: &Path) -> Option<Lyrics> {
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc"))
    {
        if let Some(lyrics) = load_lrc_file(path, path.display().to_string()) {
            return Some(lyrics);
        }
    }
    for candidate in sidecar_paths(path) {
        if candidate == path {
            continue;
        }
        if let Some(lyrics) = load_lrc_file(&candidate, candidate.display().to_string()) {
            return Some(lyrics);
        }
    }
    let bytes = read_prefix(path, MAX_EMBEDDED_SCAN_BYTES)?;
    let text = extract_embedded_lyrics(&bytes)?;
    let mut parsed = parse_lrc(&text);
    if parsed.lines.is_empty() && !text.trim().is_empty() {
        parsed = plain_lyrics(&text);
    }
    if parsed.lines.is_empty() {
        return None;
    }
    parsed.source = Some("embedded".to_owned());
    Some(parsed)
}
