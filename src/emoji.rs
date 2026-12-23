// SPDX-License-Identifier: LicenseRef-Unknown
//! Emoji picker registry, Discord-prioritized search ranking and persistent state.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::Rgb;

pub const EMOJI_DATA_JSON: &str = include_str!("../assets/emoji.json");
pub const MAX_RECENT: usize = 64;
const MAX_STATE_BYTES: u64 = 512 * 1024;
const MAX_LUCID_BYTES: u64 = 4 * 1024 * 1024;

pub const EMOJI_GROUP_ICONS: [&str; 9] = [
    "mood",
    "emoji_people",
    "emoji_nature",
    "emoji_food_beverage",
    "emoji_transportation",
    "emoji_events",
    "emoji_objects",
    "emoji_symbols",
    "emoji_flags",
];

pub const KAOMOJI_GROUP_ICONS: [&str; 12] = [
    "^▽^",
    "♡‿♡",
    "T_T",
    "ಠ_ಠ",
    "・_・",
    "⊙_⊙",
    "^-^ﾉ",
    "･ᴥ･",
    "ᕕᐛᕗ",
    "◕‿◕",
    "°ʖ°",
    "【】",
];

/// Fitzpatrick skin-tone swatch colors matching Lucid's tone picker.
pub const SKIN_TONE_COLORS: [Rgb; 6] = [
    [0xff, 0xc8, 0x3d], // 0: default yellow
    [0xf7, 0xde, 0xce], // 1: light
    [0xf3, 0xd2, 0xa2], // 2: medium-light
    [0xd5, 0xab, 0x88], // 3: medium
    [0xaf, 0x7e, 0x57], // 4: medium-dark
    [0x7c, 0x53, 0x3e], // 5: dark
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmojiTab {
    #[default]
    Emoji,
    Kaomoji,
    Tenor,
    Klipy,
}

impl EmojiTab {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Emoji => "Emoji",
            Self::Kaomoji => "Kaomoji",
            Self::Tenor => "Tenor",
            Self::Klipy => "Klipy",
        }
    }

    #[must_use]
    pub const fn is_gif(self) -> bool {
        matches!(self, Self::Tenor | Self::Klipy)
    }

    #[must_use]
    pub const fn gif_provider(self) -> Option<crate::gif::GifProvider> {
        match self {
            Self::Tenor => Some(crate::gif::GifProvider::Tenor),
            Self::Klipy => Some(crate::gif::GifProvider::Klipy),
            _ => None,
        }
    }

    #[must_use]
    pub fn visible_tabs(has_kaomoji: bool) -> Vec<Self> {
        if has_kaomoji {
            vec![Self::Emoji, Self::Kaomoji, Self::Tenor, Self::Klipy]
        } else {
            vec![Self::Emoji, Self::Tenor, Self::Klipy]
        }
    }

    #[must_use]
    pub fn step(self, delta: isize, has_kaomoji: bool) -> Self {
        let tabs = Self::visible_tabs(has_kaomoji);
        let idx = tabs.iter().position(|t| *t == self).unwrap_or(0) as isize;
        let len = tabs.len() as isize;
        tabs[((idx + delta).rem_euclid(len)) as usize]
    }

    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Emoji => Self::Kaomoji,
            Self::Kaomoji => Self::Tenor,
            Self::Tenor => Self::Klipy,
            Self::Klipy => Self::Emoji,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiRecord {
    pub glyph: String,
    pub name: String,
    pub group: usize,
    pub shortcode: String,
    pub shortcodes: Vec<String>,
    pub keywords: String,
    pub emoticons: Vec<String>,
    pub tones: Option<[String; 5]>,
    search_keywords: String,
    search_name: String,
}

impl EmojiRecord {
    #[must_use]
    pub fn toned(&self, skin_tone: usize) -> &str {
        if skin_tone >= 1 && skin_tone <= 5 {
            if let Some(tones) = &self.tones {
                let candidate = tones[skin_tone - 1].as_str();
                if !candidate.is_empty() {
                    return candidate;
                }
            }
        }
        &self.glyph
    }

    #[must_use]
    pub fn display_shortcode(&self) -> String {
        format!(":{}:", self.shortcode)
    }

    #[must_use]
    pub fn search_keywords_str(&self) -> &str {
        if !self.keywords.is_empty() {
            &self.keywords
        } else {
            &self.name
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KaomojiRecord {
    pub text: String,
    pub name: String,
    pub group: usize,
    pub keywords: String,
}

#[derive(Clone, Debug)]
pub struct EmojiDisplayItem {
    pub glyph: String,
    pub name: String,
    pub shortcode: Option<String>,
    pub keywords: String,
    pub is_kaomoji: bool,
}

#[derive(Debug)]
pub struct EmojiRegistry {
    pub groups: Vec<String>,
    pub entries: Vec<EmojiRecord>,
    pub kaomoji_groups: Vec<String>,
    pub kaomoji: Vec<KaomojiRecord>,
    glyph_index: HashMap<String, usize>,
    kaomoji_index: HashMap<String, usize>,
}

fn strip_fe0f(text: &str) -> String {
    text.chars()
        .filter(|ch| *ch != '\u{fe0f}' && *ch != '\u{fe0e}')
        .collect()
}

fn slug_from_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_us = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us {
            out.push('_');
            prev_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

fn build_record(
    glyph: String,
    name: String,
    group: usize,
    primary_override: Option<String>,
    mut shortcodes: Vec<String>,
    keywords: String,
    emoticons: Vec<String>,
    tones: Option<[String; 5]>,
) -> EmojiRecord {
    let name_lower = name.to_ascii_lowercase();
    let fallback_sc = slug_from_name(&name_lower);
    let primary = primary_override
        .filter(|s| !s.is_empty())
        .or_else(|| shortcodes.first().cloned())
        .unwrap_or_else(|| fallback_sc.clone());
    if !shortcodes.iter().any(|s| s == &primary) {
        shortcodes.insert(0, primary.clone());
    }
    let search_keywords = keywords.to_ascii_lowercase();
    EmojiRecord {
        glyph,
        name: name_lower.clone(),
        group,
        shortcode: primary,
        shortcodes,
        keywords,
        emoticons,
        tones,
        search_keywords,
        search_name: name_lower,
    }
}

pub fn parse_emoji_registry_json(text: &str) -> Result<(Vec<String>, Vec<EmojiRecord>), String> {
    let value: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let groups: Vec<String> = value
        .get("groups")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let list = value
        .get("emoji")
        .and_then(Value::as_array)
        .ok_or_else(|| "emoji list missing".to_owned())?;

    let mut entries = Vec::with_capacity(list.len());
    for item in list {
        let Some(glyph) = item.get("e").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = item.get("n").and_then(Value::as_str) else {
            continue;
        };
        if glyph.is_empty() || name.is_empty() {
            continue;
        }
        let group = item.get("g").and_then(Value::as_u64).unwrap_or(0) as usize;
        let primary = item
            .get("d")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_matches(':').to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let shortcodes = item
            .get("s")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().trim_matches(':').to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let keywords = item
            .get("k")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let emoticons = item
            .get("m")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let tones = item.get("t").and_then(Value::as_array).and_then(|arr| {
            if arr.len() != 5 {
                return None;
            }
            let v: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            if v.len() == 5 && v.iter().all(|s| !s.is_empty()) {
                v.try_into().ok()
            } else {
                None
            }
        });
        entries.push(build_record(
            glyph.to_owned(),
            name.to_owned(),
            group,
            primary,
            shortcodes,
            keywords,
            emoticons,
            tones,
        ));
    }
    Ok((groups, entries))
}

pub fn parse_kaomoji_json(text: &str) -> Result<(Vec<String>, Vec<KaomojiRecord>), String> {
    let value: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let groups: Vec<String> = value
        .get("groups")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let list = value
        .get("kaomoji")
        .and_then(Value::as_array)
        .ok_or_else(|| "kaomoji list missing".to_owned())?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Some(text) = item.get("e").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = item.get("n").and_then(Value::as_str) else {
            continue;
        };
        if text.is_empty() || name.is_empty() {
            continue;
        }
        let group = item.get("g").and_then(Value::as_u64).unwrap_or(0) as usize;
        let keywords = item
            .get("k")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        out.push(KaomojiRecord {
            text: text.to_owned(),
            name: name.to_ascii_lowercase(),
            group,
            keywords,
        });
    }
    Ok((groups, out))
}

fn read_file_bounded(path: &Path, max: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn lucidmoji_dir() -> Option<PathBuf> {
    Some(
        home_dir()?
            .join(".config")
            .join("quickshell")
            .join("lucidmoji"),
    )
}

pub fn default_state_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path.join("bwliss").join("emoji-state.json"));
        }
    }
    Some(
        home_dir()?
            .join(".local")
            .join("state")
            .join("bwliss")
            .join("emoji-state.json"),
    )
}

fn normalize_query(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve exact emoticon tokens like ":)", ":(", ":D", ":'(", "<3".
    let looks_like_emoticon = trimmed.len() <= 5
        && !trimmed.chars().any(char::is_whitespace)
        && trimmed.chars().any(|c| !c.is_ascii_alphanumeric() && c != '_' && c != ':');
    if looks_like_emoticon {
        return trimmed.to_owned();
    }
    trimmed
        .trim_matches(':')
        .trim()
        .to_ascii_lowercase()
}

fn score_emoji(entry: &EmojiRecord, raw_q: &str, q: &str, words: &[&str]) -> Option<(u8, usize, usize)> {
    // 0: exact emoticon (case-sensitive or lowercased, e.g. "<3", ":)", "xD")
    if entry
        .emoticons
        .iter()
        .any(|m| m == raw_q || m.eq_ignore_ascii_case(raw_q))
    {
        return Some((0, entry.shortcode.len(), entry.search_name.len()));
    }
    if q.is_empty() {
        return None;
    }

    let q_slug = q.replace(' ', "_");
    // 1: exact primary Discord shortcode
    if entry.shortcode == q || entry.shortcode == q_slug {
        return Some((1, entry.shortcode.len(), entry.search_name.len()));
    }
    // 2: exact alias shortcode
    if entry
        .shortcodes
        .iter()
        .any(|s| s == q || s == &q_slug)
    {
        return Some((2, entry.shortcode.len(), entry.search_name.len()));
    }
    // 3: prefix match on primary Discord shortcode
    if entry.shortcode.starts_with(q) || entry.shortcode.starts_with(&q_slug) {
        return Some((3, entry.shortcode.len(), entry.search_name.len()));
    }
    // 4: prefix match on alias shortcode
    if let Some(sc) = entry
        .shortcodes
        .iter()
        .find(|s| s.starts_with(q) || s.starts_with(&q_slug))
    {
        return Some((4, sc.len(), entry.search_name.len()));
    }
    // 5: canonical name starts with query
    if entry.search_name.starts_with(q) {
        return Some((5, entry.search_name.len(), entry.shortcode.len()));
    }
    // 6: word-boundary match in name or underscore-boundary in shortcodes
    let name_word = format!(" {q}");
    let sc_part = format!("_{q_slug}");
    if entry.search_name.contains(&name_word)
        || entry.shortcodes.iter().any(|s| s.contains(&sc_part))
    {
        return Some((6, entry.search_name.len(), entry.shortcode.len()));
    }
    // 7: word-boundary match in keywords/synonyms
    if entry.search_keywords == q
        || entry
            .search_keywords
            .split_whitespace()
            .any(|tok| tok == q || tok.starts_with(q))
    {
        return Some((7, entry.search_name.len(), entry.shortcode.len()));
    }
    // 8: multi-word AND match across name, shortcodes and keywords
    if words.len() > 1 {
        let matched = words.iter().all(|w| {
            entry.search_name.contains(w)
                || entry.search_keywords.contains(w)
                || entry.shortcodes.iter().any(|s| s.contains(w))
        });
        if matched {
            return Some((8, entry.search_name.len(), entry.shortcode.len()));
        }
    }
    // 9: substring fallback
    if entry.shortcodes.iter().any(|s| s.contains(&q_slug))
        || entry.search_name.contains(q)
        || entry.search_keywords.contains(q)
    {
        return Some((9, entry.search_name.len(), entry.shortcode.len()));
    }
    None
}

impl EmojiRegistry {
    #[must_use]
    pub fn from_parsed(
        groups: Vec<String>,
        entries: Vec<EmojiRecord>,
        kaomoji_groups: Vec<String>,
        kaomoji: Vec<KaomojiRecord>,
    ) -> Self {
        let mut glyph_index = HashMap::with_capacity(entries.len() * 2);
        for (idx, entry) in entries.iter().enumerate() {
            glyph_index.entry(entry.glyph.clone()).or_insert(idx);
            glyph_index
                .entry(strip_fe0f(&entry.glyph))
                .or_insert(idx);
            if let Some(tones) = &entry.tones {
                for tone in tones {
                    glyph_index.entry(tone.clone()).or_insert(idx);
                }
            }
        }
        let mut kaomoji_index = HashMap::with_capacity(kaomoji.len());
        for (idx, item) in kaomoji.iter().enumerate() {
            kaomoji_index.entry(item.text.clone()).or_insert(idx);
        }
        Self {
            groups,
            entries,
            kaomoji_groups,
            kaomoji,
            glyph_index,
            kaomoji_index,
        }
    }

    #[must_use]
    pub fn load_default() -> Arc<Self> {
        static CACHE: OnceLock<Arc<EmojiRegistry>> = OnceLock::new();
        Arc::clone(CACHE.get_or_init(Self::load_fresh))
    }

    #[must_use]
    pub fn load_fresh() -> Arc<Self> {
        let (mut groups, mut entries) = parse_emoji_registry_json(EMOJI_DATA_JSON)
            .unwrap_or_else(|_| (Vec::new(), Vec::new()));

        let mut seen: HashSet<String> = entries.iter().map(|e| strip_fe0f(&e.glyph)).collect();
        let mut kaomoji_groups = Vec::new();
        let mut kaomoji = Vec::new();

        if let Some(dir) = lucidmoji_dir() {
            if let Some(text) = read_file_bounded(&dir.join("emoji.json"), MAX_LUCID_BYTES) {
                if let Ok((lucid_groups, lucid_entries)) = parse_emoji_registry_json(&text) {
                    if groups.is_empty() {
                        groups = lucid_groups;
                    }
                    for entry in lucid_entries {
                        let key = strip_fe0f(&entry.glyph);
                        if seen.insert(key) {
                            entries.push(entry);
                        }
                    }
                }
            }
            if let Some(text) = read_file_bounded(&dir.join("kaomoji.json"), MAX_LUCID_BYTES) {
                if let Ok((kg, ke)) = parse_kaomoji_json(&text) {
                    kaomoji_groups = kg;
                    kaomoji = ke;
                }
            }
        }

        Arc::new(Self::from_parsed(groups, entries, kaomoji_groups, kaomoji))
    }

    #[must_use]
    pub fn find_by_glyph(&self, glyph: &str) -> Option<&EmojiRecord> {
        self.glyph_index
            .get(glyph)
            .or_else(|| self.glyph_index.get(&strip_fe0f(glyph)))
            .and_then(|&idx| self.entries.get(idx))
    }

    #[must_use]
    pub fn find_kaomoji(&self, text: &str) -> Option<&KaomojiRecord> {
        self.kaomoji_index
            .get(text)
            .and_then(|&idx| self.kaomoji.get(idx))
    }

    #[must_use]
    pub fn search(&self, raw_query: &str) -> Vec<usize> {
        let raw_trimmed = raw_query.trim();
        let q = normalize_query(raw_trimmed);
        if raw_trimmed.is_empty() || q.is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = q
            .split_whitespace()
            .filter(|w| !w.is_empty())
            .collect();
        let mut ranked: Vec<((u8, usize, usize), usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| score_emoji(entry, raw_trimmed, &q, &words).map(|s| (s, idx)))
            .collect();
        ranked.sort_by_key(|(score, idx)| (*score, *idx));
        ranked.into_iter().map(|(_, idx)| idx).collect()
    }

    #[must_use]
    pub fn search_kaomoji(&self, raw_query: &str) -> Vec<usize> {
        let q = raw_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut starts = Vec::new();
        let mut words = Vec::new();
        let mut rest = Vec::new();
        let anchored = format!(" {q}");
        for (idx, item) in self.kaomoji.iter().enumerate() {
            let kw_lower = item.keywords.to_ascii_lowercase();
            let combined = format!("{} {}", item.name, kw_lower);
            if item.name.starts_with(&q) {
                starts.push(idx);
            } else if format!(" {}", item.name).contains(&anchored) {
                words.push(idx);
            } else if format!(" {combined}").contains(&anchored) || combined.contains(&q) {
                rest.push(idx);
            }
        }
        starts.extend(words);
        starts.extend(rest);
        starts
    }

    #[must_use]
    pub fn entries_in_group(&self, group_idx: usize) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| (entry.group == group_idx).then_some(idx))
            .collect()
    }

    #[must_use]
    pub fn kaomoji_in_group(&self, group_idx: usize) -> Vec<usize> {
        self.kaomoji
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| (item.group == group_idx).then_some(idx))
            .collect()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct EmojiPrefs {
    pub recent_emoji: Vec<String>,
    pub fav_emoji: Vec<String>,
    pub recent_kaomoji: Vec<String>,
    pub fav_kaomoji: Vec<String>,
    pub recent_gifs: Vec<crate::gif::GifEntry>,
    pub fav_gifs: Vec<crate::gif::GifEntry>,
    pub skin_tone: usize,
}

fn push_capped(list: &mut Vec<String>, value: &str, cap: usize) {
    if value.is_empty() {
        return;
    }
    list.retain(|item| item != value);
    list.insert(0, value.to_owned());
    list.truncate(cap);
}

fn toggle_item(list: &mut Vec<String>, value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    if let Some(pos) = list.iter().position(|item| item == value) {
        list.remove(pos);
        false
    } else {
        list.insert(0, value.to_owned());
        true
    }
}

impl EmojiPrefs {
    #[must_use]
    pub fn load_default() -> Self {
        if let Some(path) = default_state_path() {
            if let Some(text) = read_file_bounded(&path, MAX_STATE_BYTES) {
                if let Ok(mut prefs) = serde_json::from_str::<Self>(&text) {
                    prefs.skin_tone = prefs.skin_tone.min(5);
                    return prefs;
                }
            }
        }
        // Seed once from Lucid's existing state.json without modifying it.
        if let Some(dir) = lucidmoji_dir() {
            if let Some(text) = read_file_bounded(&dir.join("state.json"), MAX_STATE_BYTES) {
                if let Ok(mut prefs) = serde_json::from_str::<Self>(&text) {
                    prefs.skin_tone = prefs.skin_tone.min(5);
                    return prefs;
                }
            }
        }
        Self::default()
    }

    pub fn save_default(&self) -> io::Result<()> {
        let Some(path) = default_state_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(tmp, path)
    }

    pub fn push_recent(&mut self, tab: EmojiTab, value: &str) {
        match tab {
            EmojiTab::Emoji => push_capped(&mut self.recent_emoji, value, MAX_RECENT),
            EmojiTab::Kaomoji => push_capped(&mut self.recent_kaomoji, value, MAX_RECENT),
            EmojiTab::Tenor | EmojiTab::Klipy => {}
        }
    }

    pub fn clear_recents(&mut self, tab: EmojiTab) {
        match tab {
            EmojiTab::Emoji => self.recent_emoji.clear(),
            EmojiTab::Kaomoji => self.recent_kaomoji.clear(),
            EmojiTab::Tenor | EmojiTab::Klipy => self.recent_gifs.clear(),
        }
    }

    #[must_use]
    pub fn is_fav(&self, tab: EmojiTab, value: &str) -> bool {
        match tab {
            EmojiTab::Emoji => self.fav_emoji.iter().any(|item| item == value),
            EmojiTab::Kaomoji => self.fav_kaomoji.iter().any(|item| item == value),
            EmojiTab::Tenor | EmojiTab::Klipy => {
                self.fav_gifs.iter().any(|item| item.key() == value)
            }
        }
    }

    pub fn toggle_fav(&mut self, tab: EmojiTab, value: &str) -> bool {
        match tab {
            EmojiTab::Emoji => toggle_item(&mut self.fav_emoji, value),
            EmojiTab::Kaomoji => toggle_item(&mut self.fav_kaomoji, value),
            EmojiTab::Tenor | EmojiTab::Klipy => false,
        }
    }

    pub fn set_skin_tone(&mut self, tone: usize) {
        self.skin_tone = tone.min(5);
    }
}

pub struct EmojiPickerState {
    pub tab: EmojiTab,
    /// Rail index: 0 = Recent, 1 = Favourites, 2+ = groups.
    pub category: usize,
    pub query: String,
    pub query_cursor: usize,
    pub query_anchor: usize,
    pub query_history: glint::text_input::TextEditHistory,
    pub selected: usize,
    pub hover: Option<usize>,
    pub scroll_offset: f32,
    pub last_copied: Option<(String, Instant)>,
    pub last_copied_label: &'static str,
    pub registry: Arc<EmojiRegistry>,
    pub prefs: EmojiPrefs,
    pub gifs: crate::gif::GifManager,
    cached_query: String,
    cached_tab: EmojiTab,
    cached_category: usize,
    cached_skin_tone: usize,
    cached_items: Vec<EmojiDisplayItem>,
    cache_dirty: bool,
}

impl EmojiPickerState {
    #[must_use]
    pub fn new(registry: Arc<EmojiRegistry>, prefs: EmojiPrefs) -> Self {
        let category = if !prefs.recent_emoji.is_empty() { 0 } else { 2 };
        Self {
            tab: EmojiTab::Emoji,
            category,
            query: String::new(),
            query_cursor: 0,
            query_anchor: 0,
            query_history: glint::text_input::TextEditHistory::default(),
            selected: 0,
            hover: None,
            scroll_offset: 0.0,
            last_copied: None,
            last_copied_label: "Copied",
            registry,
            prefs,
            gifs: crate::gif::GifManager::load_default(),
            cached_query: String::new(),
            cached_tab: EmojiTab::Emoji,
            cached_category: category,
            cached_skin_tone: 0,
            cached_items: Vec::new(),
            cache_dirty: true,
        }
    }

    #[must_use]
    pub fn load_default() -> Self {
        Self::new(EmojiRegistry::load_default(), EmojiPrefs::load_default())
    }

    pub fn invalidate(&mut self) {
        self.cache_dirty = true;
    }

    pub fn reset_on_open(&mut self) {
        self.prefs = EmojiPrefs::load_default();
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.query_history = glint::text_input::TextEditHistory::default();
        self.selected = 0;
        self.hover = None;
        self.scroll_offset = 0.0;
        self.query_history.reset_blink(unix_ms_now());
        self.category = self.default_category();
        self.gifs.reload_config();
        if let Some(provider) = self.tab.gif_provider() {
            self.gifs.ensure_loaded(provider);
        }
        self.invalidate();
    }

    #[must_use]
    pub fn default_category(&self) -> usize {
        let has_recents = match self.tab {
            EmojiTab::Emoji => !self.prefs.recent_emoji.is_empty(),
            EmojiTab::Kaomoji => !self.prefs.recent_kaomoji.is_empty(),
            EmojiTab::Tenor | EmojiTab::Klipy => false,
        };
        if has_recents { 0 } else { 2 }
    }

    #[must_use]
    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    #[must_use]
    pub fn category_count(&self) -> usize {
        2 + match self.tab {
            EmojiTab::Emoji => self.registry.groups.len(),
            EmojiTab::Kaomoji => self.registry.kaomoji_groups.len(),
            EmojiTab::Tenor | EmojiTab::Klipy => 0,
        }
    }

    #[must_use]
    pub fn category_name(&self, index: usize) -> &str {
        match index {
            0 => "Recent",
            1 => "Favourites",
            other => {
                let g = other - 2;
                match self.tab {
                    EmojiTab::Emoji => self
                        .registry
                        .groups
                        .get(g)
                        .map(String::as_str)
                        .unwrap_or("Emoji"),
                    EmojiTab::Kaomoji => self
                        .registry
                        .kaomoji_groups
                        .get(g)
                        .map(String::as_str)
                        .unwrap_or("Kaomoji"),
                    EmojiTab::Tenor => "Tenor",
                    EmojiTab::Klipy => "Klipy",
                }
            }
        }
    }

    pub fn set_tab(&mut self, tab: EmojiTab) {
        if self.tab == tab {
            return;
        }
        if let Some(prev) = self.tab.gif_provider() {
            self.gifs.state_mut(prev).cancel_inflight();
        }
        self.tab = tab;
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.selected = 0;
        self.hover = None;
        self.scroll_offset = 0.0;
        self.category = self.default_category();
        if let Some(provider) = tab.gif_provider() {
            self.gifs.ensure_loaded(provider);
            let st = self.gifs.state_mut(provider);
            if st.lane == crate::gif::GifLane::Search {
                st.lane = crate::gif::GifLane::Browse;
            }
            st.selected = 0;
            st.hover = None;
            st.scroll_offset = 0.0;
        }
        self.invalidate();
    }

    pub fn set_category(&mut self, category: usize) {
        let clamped = category.min(self.category_count().saturating_sub(1));
        self.category = clamped;
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.selected = 0;
        self.hover = None;
        self.scroll_offset = 0.0;
        self.invalidate();
    }

    pub fn set_query(&mut self, query: String) {
        if self.query == query {
            return;
        }
        let len = query.len();
        self.query = query;
        self.query_cursor = len;
        self.query_anchor = len;
        self.selected = 0;
        self.hover = None;
        self.scroll_offset = 0.0;
        self.query_history.reset_blink(unix_ms_now());
        self.invalidate();
    }

    pub fn sync_query_edit(&mut self, text: String, cursor: usize, anchor: usize) {
        let changed = self.query != text;
        self.query = text;
        self.query_cursor = cursor.min(self.query.len());
        self.query_anchor = anchor.min(self.query.len());
        self.query_history.reset_blink(unix_ms_now());
        if changed {
            self.selected = 0;
            self.hover = None;
            self.scroll_offset = 0.0;
            self.invalidate();
        }
    }

    pub fn set_skin_tone(&mut self, tone: usize) {
        let clamped = tone.min(5);
        if self.prefs.skin_tone == clamped {
            return;
        }
        self.prefs.set_skin_tone(clamped);
        let _ = self.prefs.save_default();
        self.invalidate();
    }

    pub fn items(&mut self) -> &[EmojiDisplayItem] {
        let needs_rebuild = self.cache_dirty
            || self.cached_query != self.query
            || self.cached_tab != self.tab
            || self.cached_category != self.category
            || self.cached_skin_tone != self.prefs.skin_tone;
        if needs_rebuild {
            self.cached_items = self.compute_items();
            self.cached_query = self.query.clone();
            self.cached_tab = self.tab;
            self.cached_category = self.category;
            self.cached_skin_tone = self.prefs.skin_tone;
            self.cache_dirty = false;
            if self.cached_items.is_empty() {
                self.selected = 0;
            } else {
                self.selected = self.selected.min(self.cached_items.len() - 1);
            }
        }
        &self.cached_items
    }

    fn compute_items(&self) -> Vec<EmojiDisplayItem> {
        let tone = self.prefs.skin_tone;
        match self.tab {
            EmojiTab::Emoji => {
                if self.searching() {
                    return self
                        .registry
                        .search(&self.query)
                        .into_iter()
                        .filter_map(|idx| self.registry.entries.get(idx))
                        .map(|entry| self.make_emoji_item(entry, tone))
                        .collect();
                }
                match self.category {
                    0 => self
                        .prefs
                        .recent_emoji
                        .iter()
                        .map(|g| self.glyph_to_item(g))
                        .collect(),
                    1 => self
                        .prefs
                        .fav_emoji
                        .iter()
                        .map(|g| self.glyph_to_item(g))
                        .collect(),
                    other => {
                        let g = other - 2;
                        self.registry
                            .entries_in_group(g)
                            .into_iter()
                            .filter_map(|idx| self.registry.entries.get(idx))
                            .map(|entry| self.make_emoji_item(entry, tone))
                            .collect()
                    }
                }
            }
            EmojiTab::Kaomoji => {
                if self.searching() {
                    return self
                        .registry
                        .search_kaomoji(&self.query)
                        .into_iter()
                        .filter_map(|idx| self.registry.kaomoji.get(idx))
                        .map(|item| EmojiDisplayItem {
                            glyph: item.text.clone(),
                            name: item.name.clone(),
                            shortcode: None,
                            keywords: item.keywords.clone(),
                            is_kaomoji: true,
                        })
                        .collect();
                }
                match self.category {
                    0 => self
                        .prefs
                        .recent_kaomoji
                        .iter()
                        .map(|t| self.kaomoji_to_item(t))
                        .collect(),
                    1 => self
                        .prefs
                        .fav_kaomoji
                        .iter()
                        .map(|t| self.kaomoji_to_item(t))
                        .collect(),
                    other => {
                        let g = other - 2;
                        self.registry
                            .kaomoji_in_group(g)
                            .into_iter()
                            .filter_map(|idx| self.registry.kaomoji.get(idx))
                            .map(|item| EmojiDisplayItem {
                                glyph: item.text.clone(),
                                name: item.name.clone(),
                                shortcode: None,
                                keywords: item.keywords.clone(),
                                is_kaomoji: true,
                            })
                            .collect()
                    }
                }
            }
            EmojiTab::Tenor | EmojiTab::Klipy => Vec::new(),
        }
    }

    fn make_emoji_item(&self, entry: &EmojiRecord, tone: usize) -> EmojiDisplayItem {
        EmojiDisplayItem {
            glyph: entry.toned(tone).to_owned(),
            name: entry.name.clone(),
            shortcode: Some(entry.display_shortcode()),
            keywords: entry.search_keywords_str().to_owned(),
            is_kaomoji: false,
        }
    }

    fn glyph_to_item(&self, glyph: &str) -> EmojiDisplayItem {
        if let Some(entry) = self.registry.find_by_glyph(glyph) {
            EmojiDisplayItem {
                glyph: glyph.to_owned(),
                name: entry.name.clone(),
                shortcode: Some(entry.display_shortcode()),
                keywords: entry.search_keywords_str().to_owned(),
                is_kaomoji: false,
            }
        } else {
            EmojiDisplayItem {
                glyph: glyph.to_owned(),
                name: glyph.to_owned(),
                shortcode: None,
                keywords: String::new(),
                is_kaomoji: false,
            }
        }
    }

    fn kaomoji_to_item(&self, text: &str) -> EmojiDisplayItem {
        if let Some(entry) = self.registry.find_kaomoji(text) {
            EmojiDisplayItem {
                glyph: text.to_owned(),
                name: entry.name.clone(),
                shortcode: None,
                keywords: entry.keywords.clone(),
                is_kaomoji: true,
            }
        } else {
            EmojiDisplayItem {
                glyph: text.to_owned(),
                name: text.to_owned(),
                shortcode: None,
                keywords: String::new(),
                is_kaomoji: true,
            }
        }
    }

    #[must_use]
    pub fn current_item(&mut self) -> Option<EmojiDisplayItem> {
        let idx = self.hover.unwrap_or(self.selected);
        self.items().get(idx).cloned()
    }

    pub fn caption(&mut self) -> String {
        let count = self.items().len();
        if self.searching() {
            return format!(
                "{count} {}",
                if count == 1 { "result" } else { "results" }
            );
        }
        let name = self.category_name(self.category).to_owned();
        if self.category <= 1 && count == 0 {
            name
        } else {
            format!("{name} · {count}")
        }
    }

    pub fn move_selection(&mut self, delta: isize) -> usize {
        let count = self.items().len();
        if count == 0 {
            self.selected = 0;
            return 0;
        }
        let next = (self.selected as isize + delta).clamp(0, count as isize - 1) as usize;
        self.selected = next;
        self.hover = None;
        next
    }

    pub fn record_copy(&mut self, glyph: &str) {
        self.prefs.push_recent(self.tab, glyph);
        self.last_copied = Some((glyph.to_owned(), Instant::now()));
        self.last_copied_label = "Copied";
        let _ = self.prefs.save_default();
        if self.category == 0 && !self.searching() {
            self.invalidate();
        }
    }

    pub fn record_gif_copy(&mut self, entry: crate::gif::GifEntry, label: &'static str) {
        let key = entry.key().to_owned();
        if entry.provider == "klipy" && !entry.slug.is_empty() {
            self.gifs.fire_klipy_share_analytics(&entry.slug);
        }
        crate::gif::push_recent_gif(&mut self.prefs.recent_gifs, entry);
        self.last_copied = Some((key, Instant::now()));
        self.last_copied_label = label;
        let _ = self.prefs.save_default();
    }

    pub fn toggle_gif_fav(&mut self, entry: &crate::gif::GifEntry) -> bool {
        let fav = crate::gif::toggle_fav_gif(&mut self.prefs.fav_gifs, entry);
        let _ = self.prefs.save_default();
        fav
    }

    pub fn toggle_fav(&mut self, glyph: &str) -> bool {
        let fav = self.prefs.toggle_fav(self.tab, glyph);
        let _ = self.prefs.save_default();
        if self.category == 1 && !self.searching() {
            self.invalidate();
        }
        fav
    }

    pub fn clear_recents(&mut self) {
        self.prefs.clear_recents(self.tab);
        let _ = self.prefs.save_default();
        if self.category == 0 && !self.searching() {
            self.selected = 0;
            self.scroll_offset = 0.0;
            self.invalidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_retains_lucid_and_prioritizes_discord_shortcodes() {
        let reg = EmojiRegistry::load_default();
        assert!(reg.entries.len() >= 1946, "got {} entries", reg.entries.len());
        assert_eq!(reg.groups.len(), 9);

        let check = |query: &str, expected_glyph: &str| {
            let hits = reg.search(query);
            assert!(
                !hits.is_empty(),
                "expected matches for query {query:?}"
            );
            let first = &reg.entries[hits[0]];
            assert_eq!(
                strip_fe0f(&first.glyph),
                strip_fe0f(expected_glyph),
                "query {query:?} ranked {} ({}) first, expected {expected_glyph}",
                first.glyph,
                first.shortcode
            );
        };

        check(":sob:", "😭");
        check("sob", "😭");
        check(":joy", "😂");
        check("skull", "💀");
        check("thumbsup", "👍");
        check("+1", "👍");
        check(":fire:", "🔥");
        check("rocket", "🚀");
        check("white_check_mark", "✅");
        check(":x:", "❌");
        check("warning", "⚠");
        check("saluting_face", "🫡");
        check("melting_face", "🫠");
        check("<3", "❤");
        check("shipit", "🚀");
    }

    #[test]
    fn search_finds_synonyms_and_slang_keywords() {
        let reg = EmojiRegistry::load_default();
        let top_glyphs = |q: &str| -> Vec<String> {
            reg.search(q)
                .into_iter()
                .take(12)
                .map(|i| strip_fe0f(&reg.entries[i].glyph))
                .collect()
        };
        assert!(top_glyphs("lmao").contains(&"😂".to_owned()) || top_glyphs("lmao").contains(&"🤣".to_owned()));
        assert!(top_glyphs("lgtm").contains(&"👍".to_owned()));
        assert!(top_glyphs("ded").contains(&"💀".to_owned()));
        assert!(top_glyphs("o7").contains(&"🫡".to_owned()));
        assert!(top_glyphs("uwu").contains(&"🥺".to_owned()));
        assert!(top_glyphs("caffeine").contains(&"☕".to_owned()));
    }

    #[test]
    fn parses_legacy_lucid_schema_without_shortcodes() {
        let raw = r#"{"v":"16.0","groups":["Smileys"],"emoji":[{"e":"😀","n":"grinning face","g":0,"k":"happy smile"}]}"#;
        let (groups, entries) = parse_emoji_registry_json(raw).expect("parse lucid schema");
        assert_eq!(groups, vec!["Smileys"]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].shortcode, "grinning_face");
        assert_eq!(entries[0].toned(0), "😀");
        assert_eq!(entries[0].toned(3), "😀");
    }

    #[test]
    fn skin_tone_variants_resolve_and_recents_cap() {
        let reg = EmojiRegistry::load_default();
        let thumbs = reg.find_by_glyph("👍").expect("thumbs up");
        assert!(thumbs.tones.is_some());
        assert_ne!(thumbs.toned(1), thumbs.glyph);
        assert_eq!(thumbs.toned(0), thumbs.glyph);

        let mut prefs = EmojiPrefs::default();
        for i in 0..80 {
            prefs.push_recent(EmojiTab::Emoji, &format!("e{i}"));
        }
        assert_eq!(prefs.recent_emoji.len(), MAX_RECENT);
        assert_eq!(prefs.recent_emoji[0], "e79");

        assert!(prefs.toggle_fav(EmojiTab::Emoji, "🔥"));
        assert!(prefs.is_fav(EmojiTab::Emoji, "🔥"));
        assert!(!prefs.toggle_fav(EmojiTab::Emoji, "🔥"));
        assert!(!prefs.is_fav(EmojiTab::Emoji, "🔥"));
    }
}
