// SPDX-License-Identifier: LicenseRef-Unknown
//! Parsers for sysfs, wpctl, nmcli, bluetoothctl and playerctl output.

use super::*;

pub use systematics::parse::{
    parse_backlight_dir, parse_battery_dir, parse_bluetooth_show, parse_connected_devices,
    parse_nmcli_devices, parse_nmcli_radio, parse_wifi_signal, parse_wpctl, rank_of,
    read_battery, read_brightness, read_sysfs_u64, split_nmcli_fields,
};

pub fn parse_playback_state(value: &str) -> Option<PlaybackState> {
    match value.trim() {
        value if value.eq_ignore_ascii_case("Playing") => Some(PlaybackState::Playing),
        value if value.eq_ignore_ascii_case("Paused") => Some(PlaybackState::Paused),
        _ => None,
    }
}

/// Parses playerctl media output. Accepts the legacy four-column record,
/// the extended tab-separated record used by [`PLAYERCTL_METADATA_FORMAT`],
/// an unmarked seven-column `status/player/title/artist/art/pos/len` record,
/// and line-oriented `key=value`/`key value` metadata dumps. Returns `None`
/// for `No players found`, stopped/unknown states, missing players and
/// malformed output.
pub fn parse_playerctl(output: &str) -> Option<MediaStatus> {
    if output.trim().is_empty() || output.trim().eq_ignore_ascii_case("No players found") {
        return None;
    }
    if !output.contains("\tart=") {
        if let Some(record) = parse_unmarked_extended_record(output) {
            return Some(record);
        }
    }
    if let Some(record) = parse_playerctl_record(output) {
        return Some(record);
    }
    parse_line_metadata(output)
}

/// Alias for [`parse_playerctl`] for callers that parse a whole metadata
/// response rather than a single record.
pub fn parse_playerctl_metadata(output: &str) -> Option<MediaStatus> {
    parse_playerctl(output)
}

/// Parses one playerctl metadata record line/output.
pub fn parse_media_metadata_line(line: &str) -> Option<MediaStatus> {
    parse_playerctl(line)
}

pub fn parse_playerctl_record(output: &str) -> Option<MediaStatus> {
    let mut fields = output.splitn(4, '\t');
    let status = parse_playback_state(fields.next()?)?;
    let player = clean_field(fields.next()?);
    if player.is_empty() {
        return None;
    }
    let title = clean_field(fields.next()?);
    let rest = fields.next().unwrap_or("");
    let (artist_raw, extras) = match rest.split_once("\tart=") {
        Some((artist, after_art)) => (artist, Some(after_art)),
        None => (rest, None),
    };
    let artist = clean_field(artist_raw);
    let (art_url, position_ms, length_ms) = match extras {
        Some(extras) => parse_marked_extras(extras),
        None => (None, None, None),
    };
    Some(MediaStatus {
        player,
        status,
        title,
        artist,
        art_url,
        position_ms,
        length_ms,
    })
}

pub fn parse_marked_extras(extras: &str) -> (Option<String>, Option<u64>, Option<u64>) {
    let mut tokens = extras.split('\t');
    let art_url = clean_art_url(tokens.next().unwrap_or(""));
    let mut position_ms = None;
    let mut length_ms = None;
    for token in tokens {
        if let Some(value) = token
            .strip_prefix("pos=")
            .or_else(|| token.strip_prefix("position="))
        {
            position_ms = parse_us_to_ms(value);
        } else if let Some(value) = token
            .strip_prefix("len=")
            .or_else(|| token.strip_prefix("length="))
            .or_else(|| token.strip_prefix("mpris:length="))
        {
            length_ms = parse_us_to_ms(value);
        }
    }
    (art_url, position_ms, length_ms)
}

pub fn parse_unmarked_extended_record(output: &str) -> Option<MediaStatus> {
    let fields: Vec<&str> = output.split('\t').collect();
    if fields.len() != 7 {
        return None;
    }
    let status = parse_playback_state(fields[0])?;
    let pos_raw = fields[5].trim();
    let len_raw = fields[6].trim();
    if !(pos_raw.is_empty() || parse_us_raw(pos_raw).is_some()) {
        return None;
    }
    if !(len_raw.is_empty() || parse_us_raw(len_raw).is_some()) {
        return None;
    }
    let art_raw = fields[4].trim();
    if !art_raw.is_empty() && !(art_raw.contains(':') || art_raw.contains('/')) {
        return None;
    }
    let player = clean_field(fields[1]);
    if player.is_empty() {
        return None;
    }
    Some(MediaStatus {
        player,
        status,
        title: clean_field(fields[2]),
        artist: clean_field(fields[3]),
        art_url: clean_art_url(art_raw),
        position_ms: parse_us_to_ms(pos_raw),
        length_ms: parse_us_to_ms(len_raw),
    })
}

pub fn parse_line_metadata(output: &str) -> Option<MediaStatus> {
    let mut status: Option<PlaybackState> = None;
    let mut player: Option<String> = None;
    let mut title = String::new();
    let mut artist = String::new();
    let mut art_url: Option<String> = None;
    let mut position_ms: Option<u64> = None;
    let mut length_ms: Option<u64> = None;
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.eq_ignore_ascii_case("No players found") {
            continue;
        }
        let (key_raw, value_raw) = if let Some(pair) = line.split_once('=') {
            pair
        } else if let Some(pair) = line.split_once('\t') {
            pair
        } else {
            let Some(index) = line.find(|ch: char| ch.is_whitespace()) else {
                continue;
            };
            (&line[..index], &line[index..])
        };
        let key: String = key_raw
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|ch| *ch != '_' && *ch != '-')
            .collect();
        let value = value_raw.trim();
        match key.as_str() {
            "status" | "playbackstatus" | "mpris:status" => {
                status = parse_playback_state(value);
            }
            "player" | "playername" => {
                let cleaned = clean_field(value);
                if !cleaned.is_empty() {
                    player = Some(cleaned);
                }
            }
            "title" | "xesam:title" => title = clean_field(value),
            "artist" | "xesam:artist" => artist = clean_field(value),
            "art" | "arturl" | "mpris:arturl" => art_url = clean_art_url(value),
            "pos" | "position" => position_ms = parse_us_to_ms(value),
            "len" | "length" | "mpris:length" => length_ms = parse_us_to_ms(value),
            _ => {}
        }
    }
    let status = status?;
    let player = player.filter(|value| !value.is_empty())?;
    Some(MediaStatus {
        player,
        status,
        title,
        artist,
        art_url,
        position_ms,
        length_ms,
    })
}

pub fn parse_us_raw(value: &str) -> Option<u64> {
    let cleaned = clean_field_bounded(value, 64);
    let value = cleaned.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(micros) = value.parse::<u64>() {
        return Some(micros);
    }
    let float = value.parse::<f64>().ok()?;
    if !float.is_finite() || float < 0.0 || float > u64::MAX as f64 {
        return None;
    }
    Some(float.trunc() as u64)
}

pub fn parse_us_to_ms(value: &str) -> Option<u64> {
    parse_us_raw(value).map(|micros| micros / 1000)
}

pub fn clean_art_url(field: &str) -> Option<String> {
    let cleaned = clean_field_bounded(field, MAX_ART_URL_FIELD);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub fn clean_field(field: &str) -> String {
    clean_field_bounded(field, MAX_TEXT_FIELD)
}

pub fn clean_field_bounded(field: &str, limit: usize) -> String {
    field
        .chars()
        .filter(|ch| !ch.is_control())
        .take(limit)
        .collect()
}
