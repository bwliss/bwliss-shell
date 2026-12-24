use super::lyrics::{file_path_from_url, load_lyrics, LyricLine, LyricWord, Lyrics, LyricsQuery};
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const CACHE_VERSION: u64 = 12;
const DEFAULT_PROVIDER_ORDER: [&str; 9] = [
    "Apple Music",
    "Unison",
    "BetterLyrics",
    "BiniLyrics",
    "QQ Music",
    "NetEase",
    "LRCLIB",
    "YouTube Captions",
    "YouTube Music",
];
const NEWCOMER_PROVIDERS: [(&str, &str, bool); 3] = [
    ("Unison", "BetterLyrics", false),
    ("QQ Music", "NetEase", false),
    ("YouTube Captions", "YouTube Music", false),
];
const VERSION_MARKERS: [&str; 17] = [
    "live",
    "remix",
    "instrumental",
    "acoustic",
    "karaoke",
    "cover",
    "nightcore",
    "sped up",
    "spedup",
    "slowed",
    "reverb",
    "8d audio",
    "demo",
    "rehearsal",
    "unplugged",
    "orchestral",
    "piano version",
];
const GENERIC_TITLE_WORDS: [&str; 13] = [
    "intro",
    "outro",
    "interlude",
    "skit",
    "prelude",
    "overture",
    "untitled",
    "bonus",
    "bonustrack",
    "instrumental",
    "reprise",
    "epilogue",
    "prologue",
];
const CREDIT_KEYWORDS: [&str; 25] = [
    "作词",
    "作曲",
    "编曲",
    "編曲",
    "制作人",
    "製作人",
    "出品人",
    "混音",
    "母带",
    "監製",
    "监制",
    "演唱",
    "和声",
    "录音",
    "lyricist",
    "composer",
    "arranger",
    "producer",
    "mixed by",
    "written by",
    "music by",
    "lyrics by",
    "vocals",
    "vocal",
    "mastered by",
];
const WATERMARKS: [&str; 4] = [
    "purchase your tracks",
    "lyrics licensed",
    "lyrics provided by",
    "unauthorized reproduction",
];

fn yes() -> bool {
    true
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct FetchPart {
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    end: Option<f64>,
    text: String,
    #[serde(default = "yes")]
    space_after: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct FetchLine {
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<FetchPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bg_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bg: Vec<FetchPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    romanization: Option<String>,
}

impl FetchLine {
    fn new(start: Option<f64>, text: impl Into<String>) -> Self {
        Self {
            start,
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct FetchResult {
    #[serde(default)]
    lines: Vec<FetchLine>,
    #[serde(default)]
    synced: bool,
    #[serde(default)]
    source: String,
    #[serde(default, skip_serializing_if = "is_false")]
    user_choice: bool,
}

impl FetchResult {
    fn from_lines(lines: Vec<FetchLine>, source: &str) -> Self {
        let synced = !lines.is_empty() && lines.iter().all(|line| line.start.is_some());
        Self {
            lines,
            synced,
            source: source.to_owned(),
            user_choice: false,
        }
    }

    fn rank(&self) -> u8 {
        if self.lines.is_empty() {
            0
        } else if self.lines.iter().any(|line| !line.parts.is_empty()) {
            3
        } else if self.synced {
            2
        } else {
            1
        }
    }
}

#[derive(Default)]
struct OrderedResults(Vec<(String, FetchResult)>);

impl Serialize for OrderedResults {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedResults {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ResultsVisitor;

        impl<'de> Visitor<'de> for ResultsVisitor {
            type Value = OrderedResults;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object of lyrics results")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    if let Ok(result) = serde_json::from_value::<FetchResult>(value) {
                        out.push((key, result));
                    }
                }
                Ok(OrderedResults(out))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(OrderedResults(Vec::new()))
            }
        }

        deserializer.deserialize_any(ResultsVisitor)
    }
}

#[derive(Serialize, Deserialize)]
struct StoredCache {
    #[serde(default)]
    preferred_source: Option<String>,
    #[serde(default)]
    results: OrderedResults,
    #[serde(default)]
    pipeline: Option<u64>,
}

#[derive(Clone, Debug, Default)]
struct CacheEntry {
    preferred_source: Option<String>,
    results: Vec<(String, FetchResult)>,
}

impl CacheEntry {
    fn get(&self, source: &str) -> Option<&FetchResult> {
        self.results
            .iter()
            .find(|(name, _)| name == source)
            .map(|(_, result)| result)
    }

    fn insert(&mut self, source: String, result: FetchResult) {
        if let Some(slot) = self.results.iter_mut().find(|(name, _)| *name == source) {
            slot.1 = result;
        } else {
            self.results.push((source, result));
        }
    }
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("muse").join("lyrics"))
}

fn valid_video_id(video_id: &str) -> bool {
    !video_id.is_empty()
        && video_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn cache_path(video_id: &str) -> Option<PathBuf> {
    if !valid_video_id(video_id) {
        return None;
    }
    Some(cache_dir()?.join(format!("{video_id}.json")))
}

fn load_cache(video_id: &str) -> Option<CacheEntry> {
    let path = cache_path(video_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    let stored: StoredCache = serde_json::from_str(&text).ok()?;
    let current = stored.pipeline == Some(CACHE_VERSION);
    let results = stored
        .results
        .0
        .into_iter()
        .filter(|(_, result)| current || result.user_choice)
        .collect();
    Some(CacheEntry {
        preferred_source: stored.preferred_source,
        results,
    })
}

fn save_cache(video_id: &str, entry: &CacheEntry) {
    let Some(path) = cache_path(video_id) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let stored = StoredCache {
        preferred_source: entry.preferred_source.clone(),
        results: OrderedResults(entry.results.clone()),
        pipeline: Some(CACHE_VERSION),
    };
    let Ok(bytes) = serde_json::to_vec(&stored) else {
        return;
    };
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&temp, &bytes).is_ok() {
        if std::fs::rename(&temp, &path).is_err() {
            let _ = std::fs::write(&path, &bytes);
            let _ = std::fs::remove_file(&temp);
        }
    } else {
        let _ = std::fs::write(&path, &bytes);
    }
}

fn cache_writer() -> &'static Mutex<()> {
    static WRITER: OnceLock<Mutex<()>> = OnceLock::new();
    WRITER.get_or_init(|| Mutex::new(()))
}

fn cache_add_result(video_id: &str, result: &FetchResult) {
    if !valid_video_id(video_id) || result.lines.is_empty() {
        return;
    }
    let _writing = cache_writer().lock().ok();
    let mut entry = load_cache(video_id).unwrap_or_default();
    let key = if result.source.is_empty() {
        "Unknown".to_owned()
    } else {
        result.source.clone()
    };
    entry.insert(key, result.clone());
    save_cache(video_id, &entry);
}

fn select_cached(entry: &CacheEntry, order: &[Provider], accept_rank: u8) -> Option<FetchResult> {
    if entry.results.is_empty() {
        return None;
    }
    if let Some(pinned) = entry
        .preferred_source
        .as_deref()
        .filter(|name| !name.is_empty())
    {
        if let Some(result) = entry.get(pinned).filter(|result| !result.lines.is_empty()) {
            return Some(result.clone());
        }
    }
    let mut fallback: Option<FetchResult> = None;
    for provider in order {
        let name = provider.name();
        let mut found = entry
            .get(name)
            .filter(|result| !result.lines.is_empty())
            .cloned();
        if found.is_none() && name == "YouTube Music" {
            found = entry
                .results
                .iter()
                .find(|(key, result)| {
                    !DEFAULT_PROVIDER_ORDER.contains(&key.as_str()) && !result.lines.is_empty()
                })
                .map(|(_, result)| result.clone());
        }
        let Some(result) = found else {
            continue;
        };
        if result.rank() >= accept_rank {
            return Some(result);
        }
        if result.rank() > fallback.as_ref().map_or(0, FetchResult::rank) {
            fallback = Some(result);
        }
    }
    fallback
}

fn cache_best(video_id: &str, order: &[Provider], accept_rank: u8) -> Option<FetchResult> {
    let entry = load_cache(video_id)?;
    select_cached(&entry, order, accept_rank)
}

fn cache_any(video_id: &str) -> Option<FetchResult> {
    let entry = load_cache(video_id)?;
    entry
        .results
        .into_iter()
        .map(|(_, result)| result)
        .filter(|result| !result.lines.is_empty())
        .max_by_key(FetchResult::rank)
}

fn prefs_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(base.join("muse").join("prefs.json"))
}

fn read_muse_prefs() -> serde_json::Map<String, Value> {
    let Some(path) = prefs_path() else {
        return serde_json::Map::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return serde_json::Map::new();
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

fn provider_order(prefs: &serde_json::Map<String, Value>) -> Vec<Provider> {
    let mut names: Vec<String> = Vec::new();
    let saved = prefs.get("lyrics_provider_order").and_then(Value::as_array);
    if let Some(saved) = saved {
        for name in saved.iter().filter_map(Value::as_str) {
            if DEFAULT_PROVIDER_ORDER.contains(&name)
                && !names.iter().any(|existing| existing == name)
            {
                names.push(name.to_owned());
            }
        }
        let mut newcomers: Vec<&str> = Vec::new();
        let mut had_gaps = false;
        for name in DEFAULT_PROVIDER_ORDER {
            if !names.iter().any(|existing| existing == name) {
                if NEWCOMER_PROVIDERS.iter().any(|(new, _, _)| *new == name) {
                    newcomers.push(name);
                } else {
                    had_gaps = true;
                }
                names.push(name.to_owned());
            }
        }
        if !had_gaps {
            for (name, neighbour, after) in NEWCOMER_PROVIDERS
                .iter()
                .filter(|(name, _, _)| newcomers.contains(name))
            {
                if let Some(from) = names.iter().position(|current| current == name) {
                    let moved = names.remove(from);
                    let to = names
                        .iter()
                        .position(|current| current == neighbour)
                        .map_or(names.len(), |at| at + usize::from(*after));
                    names.insert(to, moved);
                }
            }
        }
    } else {
        names.extend(DEFAULT_PROVIDER_ORDER.iter().map(|name| (*name).to_owned()));
    }
    let disabled: Vec<String> = prefs
        .get("lyrics_providers_disabled")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let enabled: Vec<Provider> = names
        .into_iter()
        .filter(|name| !disabled.iter().any(|item| item == name))
        .filter_map(|name| Provider::from_name(&name))
        .collect();
    if enabled.is_empty() {
        Provider::ALL.to_vec()
    } else {
        enabled
    }
}

fn match_mode(prefs: &serde_json::Map<String, Value>) -> String {
    prefs
        .get("lyrics_match_mode")
        .and_then(Value::as_str)
        .unwrap_or("quality")
        .to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Provider {
    AppleMusic,
    Unison,
    BetterLyrics,
    BiniLyrics,
    QqMusic,
    NetEase,
    Lrclib,
    YouTubeCaptions,
    YouTubeMusic,
}

impl Provider {
    const ALL: [Provider; 9] = [
        Provider::AppleMusic,
        Provider::Unison,
        Provider::BetterLyrics,
        Provider::BiniLyrics,
        Provider::QqMusic,
        Provider::NetEase,
        Provider::Lrclib,
        Provider::YouTubeCaptions,
        Provider::YouTubeMusic,
    ];

    fn name(self) -> &'static str {
        match self {
            Provider::AppleMusic => "Apple Music",
            Provider::Unison => "Unison",
            Provider::BetterLyrics => "BetterLyrics",
            Provider::BiniLyrics => "BiniLyrics",
            Provider::QqMusic => "QQ Music",
            Provider::NetEase => "NetEase",
            Provider::Lrclib => "LRCLIB",
            Provider::YouTubeCaptions => "YouTube Captions",
            Provider::YouTubeMusic => "YouTube Music",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.name() == name)
    }

    fn native_rank(self) -> u8 {
        match self {
            Provider::AppleMusic
            | Provider::Unison
            | Provider::BetterLyrics
            | Provider::BiniLyrics
            | Provider::QqMusic => 3,
            Provider::NetEase | Provider::Lrclib | Provider::YouTubeCaptions => 2,
            Provider::YouTubeMusic => 1,
        }
    }

    fn video_only(self) -> bool {
        matches!(self, Provider::YouTubeCaptions | Provider::YouTubeMusic)
    }
}

fn cooldowns() -> &'static Mutex<HashMap<Provider, Instant>> {
    static MAP: OnceLock<Mutex<HashMap<Provider, Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn provider_ready(provider: Provider) -> bool {
    cooldowns()
        .lock()
        .map(|map| {
            map.get(&provider)
                .is_none_or(|until| Instant::now() >= *until)
        })
        .unwrap_or(true)
}

fn trip_cooldown(provider: Provider, window: Duration) {
    if let Ok(mut map) = cooldowns().lock() {
        let deadline = Instant::now() + window;
        if map.get(&provider).is_none_or(|current| deadline > *current) {
            map.insert(provider, deadline);
        }
    }
}

#[derive(Debug)]
enum HttpErr {
    Status(u16),
    Timeout,
    Other,
}

fn curl_call(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    timeout: Duration,
) -> Result<String, HttpErr> {
    let seconds = timeout.as_secs_f32().max(1.0).ceil() as u32;
    let max_time = seconds.to_string();
    let mut command = Command::new("curl");
    command.args([
        "-sS",
        "-L",
        "--connect-timeout",
        "3",
        "--max-time",
        max_time.as_str(),
        "--max-filesize",
        "8388608",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=http,https",
        "-X",
        method,
        "-w",
        "\n%{http_code}",
    ]);
    for (name, value) in headers {
        command.arg("-H").arg(format!("{name}: {value}"));
    }
    if let Some(body) = body {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
        {
            command.arg("-H").arg("Content-Type: application/json");
        }
        command.arg("--data-binary").arg(body);
    }
    command.arg("--").arg(url);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = command.output().map_err(|_| HttpErr::Other)?;
    if !output.status.success() {
        if output.status.code() == Some(28) {
            return Err(HttpErr::Timeout);
        }
        return Err(HttpErr::Other);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let Some(newline) = text.rfind('\n') else {
        return Err(HttpErr::Other);
    };
    let body = text[..newline].to_owned();
    let code: u16 = text[newline + 1..].trim().parse().unwrap_or(0);
    if (200..300).contains(&code) {
        Ok(body)
    } else {
        Err(HttpErr::Status(code))
    }
}

fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn with_query(base: &str, query: &[(&str, &str)]) -> String {
    if query.is_empty() {
        return base.to_owned();
    }
    let pairs: Vec<String> = query
        .iter()
        .map(|(key, value)| format!("{}={}", encode_component(key), encode_component(value)))
        .collect();
    format!("{base}?{}", pairs.join("&"))
}

fn http_get(
    url: &str,
    query: &[(&str, &str)],
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<String, HttpErr> {
    curl_call("GET", &with_query(url, query), headers, None, timeout)
}

fn http_get_json(
    url: &str,
    query: &[(&str, &str)],
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<Value, HttpErr> {
    let body = http_get(url, query, headers, timeout)?;
    serde_json::from_str(&body).map_err(|_| HttpErr::Other)
}

fn http_post_json(
    url: &str,
    body: &Value,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<Value, HttpErr> {
    let text = serde_json::to_string(body).map_err(|_| HttpErr::Other)?;
    let out = curl_call("POST", url, headers, Some(&text), timeout)?;
    serde_json::from_str(&out).map_err(|_| HttpErr::Other)
}

fn text_at<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn seconds_at(value: &Value, key: &str) -> u32 {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| *value > 0.0)
        .map_or(0, |value| value as u32)
}

fn ms_to_seconds(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .map(|ms| ms / 1000.0)
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
        && value.as_f64() != Some(0.0)
        && value.as_str() != Some("")
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) if number.as_f64() != Some(0.0) => number.to_string(),
        _ => String::new(),
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

fn contains_either(left: &str, right: &str) -> bool {
    !left.is_empty() && !right.is_empty() && (left.contains(right) || right.contains(left))
}

fn titles_match(left: &str, right: &str) -> bool {
    contains_either(&normalize(left), &normalize(right))
}

fn artists_match(left: &str, right: &str) -> bool {
    contains_either(&normalize(left), &normalize(right))
}

fn repeats_line(second: &str, first: &str) -> bool {
    normalize(second) == normalize(first)
}

fn version_mismatch(query: &str, candidate: &str) -> bool {
    let query = query.to_lowercase();
    let candidate = candidate.to_lowercase();
    VERSION_MARKERS
        .iter()
        .any(|marker| candidate.contains(marker) && !query.contains(marker))
}

fn duration_ok(expected: u32, found: u32) -> bool {
    expected == 0 || found == 0 || expected.abs_diff(found) <= 5
}

fn split_artists(artist: &str) -> Vec<String> {
    let mut text = artist.to_lowercase();
    for token in [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " with ",
        " und ",
        " and ",
        " x ",
    ] {
        text = text.replace(token, ",");
    }
    let mut out: Vec<String> = Vec::new();
    for part in text.split([',', '&', ';', '/']) {
        let norm = normalize(part);
        if !norm.is_empty() && !out.contains(&norm) {
            out.push(norm);
        }
    }
    let whole = normalize(artist);
    if !whole.is_empty() && !out.contains(&whole) {
        out.push(whole);
    }
    out
}

fn is_generic_title(title: &str) -> bool {
    let norm: String = title
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == ' ')
        .collect();
    let norm = norm.trim();
    if norm.is_empty() {
        return true;
    }
    let compact: String = norm.chars().filter(|ch| *ch != ' ').collect();
    if GENERIC_TITLE_WORDS.contains(&compact.as_str()) {
        return true;
    }
    if let Some(rest) = norm.strip_prefix("track") {
        let rest = rest.trim_start();
        if !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
            return true;
        }
    }
    false
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_non_latin(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0400..=0x04FF
            | 0x0590..=0x05FF
            | 0x0600..=0x06FF
            | 0x0E00..=0x0E7F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
    )
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
    )
}

fn space_between(left: &str, right: &str) -> bool {
    match (left.chars().next_back(), right.chars().next()) {
        (Some(l), Some(r)) => !(is_cjk(l) && is_cjk(r)),
        _ => false,
    }
}

fn push_unique(out: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if !text.is_empty() && !out.iter().any(|seen| seen == text) {
        out.push(text.to_owned());
    }
}

fn strip_lenticular(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '【' | '〔' | '〖' => depth += 1,
            '】' | '〕' | '〗' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    collapse_ws(&out)
}

fn strip_bracket_groups(text: &str, open: char, close: char) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in text.chars() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth = depth.saturating_sub(1);
        } else if depth == 0 {
            out.push(ch);
        }
    }
    collapse_ws(&out)
}

fn split_script_halves(text: &str) -> Vec<String> {
    let runs: Vec<&str> = text.split_whitespace().collect();
    if runs.len() < 2 {
        return Vec::new();
    }
    let (native, latin): (Vec<&str>, Vec<&str>) =
        runs.iter().partition(|run| run.chars().any(is_non_latin));
    if native.is_empty() || latin.is_empty() {
        return Vec::new();
    }
    vec![native.join(" "), latin.join(" ")]
}

fn strip_trailing_group(text: &str) -> Option<String> {
    let trimmed = text.trim_end();
    let (open, close) = match trimmed.chars().last()? {
        ')' => ('(', ')'),
        ']' => ('[', ']'),
        '）' => ('（', '）'),
        '】' => ('【', '】'),
        _ => return None,
    };
    let mut depth = 0usize;
    let mut open_at = None;
    for (index, ch) in trimmed.char_indices().rev() {
        if ch == close {
            depth += 1;
        } else if ch == open {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                open_at = Some(index);
                break;
            }
        }
    }
    let at = open_at?;
    if at == 0 {
        return None;
    }
    let head = trimmed[..at].trim();
    (!head.is_empty()).then(|| head.to_owned())
}

fn title_variants(title: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let title = title.trim();
    if title.is_empty() {
        return out;
    }
    push_unique(&mut out, title);
    let debracketed = strip_lenticular(title);
    if !debracketed.is_empty() && debracketed != title {
        push_unique(&mut out, &debracketed);
        let mut no_parens = strip_bracket_groups(&debracketed, '(', ')');
        no_parens = strip_bracket_groups(&no_parens, '（', '）');
        no_parens = strip_bracket_groups(&no_parens, '[', ']');
        push_unique(&mut out, &no_parens);
        for half in split_script_halves(&no_parens) {
            push_unique(&mut out, &half);
        }
    }
    if title.contains(" - ") {
        let parts: Vec<&str> = title
            .split(" - ")
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        for part in parts.into_iter().rev() {
            push_unique(&mut out, part);
        }
    }
    if let Some(stripped) = strip_trailing_group(title) {
        push_unique(&mut out, &stripped);
    }
    out
}

trait Candidate {
    fn name(&self) -> &str;
    fn artist(&self) -> &str;
    fn duration(&self) -> u32;
}

fn candidate_matches<C: Candidate>(
    title: &str,
    artists: &[String],
    duration: u32,
    candidate: &C,
) -> bool {
    if !duration_ok(duration, candidate.duration()) {
        return false;
    }
    if version_mismatch(title, candidate.name()) {
        return false;
    }
    if artists
        .iter()
        .any(|artist| artists_match(artist, candidate.artist()))
    {
        return true;
    }
    if !titles_match(title, candidate.name()) {
        return false;
    }
    artists.is_empty() || (duration != 0 && candidate.duration() != 0)
}

fn gate<C: Candidate>(items: Vec<C>, title: &str, artist: &str, duration: u32) -> Vec<C> {
    let artists = split_artists(artist);
    let gated: Vec<C> = items
        .into_iter()
        .filter(|candidate| candidate_matches(title, &artists, duration, candidate))
        .collect();
    if artists.is_empty()
        || !gated.iter().any(|item| {
            artists
                .iter()
                .any(|artist| artists_match(artist, item.artist()))
        })
    {
        return gated;
    }
    gated
        .into_iter()
        .filter(|item| {
            artists
                .iter()
                .any(|artist| artists_match(artist, item.artist()))
        })
        .collect()
}

fn title_and_artist(title: &str, artist: &str) -> String {
    let title = title.trim();
    let artist = artist.trim();
    if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} {artist}")
    }
}

fn plain_lines(text: &str) -> Vec<FetchLine> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| FetchLine::new(None, line))
        .collect()
}

fn strip_leading_watermarks(mut lines: Vec<FetchLine>) -> Vec<FetchLine> {
    let mut remove = 0usize;
    for line in lines.iter().take(2) {
        let lowered = line.text.to_lowercase();
        if WATERMARKS.iter().any(|marker| lowered.contains(marker)) {
            remove += 1;
        } else {
            break;
        }
    }
    lines.drain(..remove.min(lines.len()));
    lines
}

fn strip_leading_credits(lines: Vec<FetchLine>) -> Vec<FetchLine> {
    let is_credit = |text: &str| {
        let trimmed = text.trim();
        let lowered = trimmed.to_lowercase();
        (trimmed.contains(':') || trimmed.contains('：'))
            && CREDIT_KEYWORDS
                .iter()
                .any(|keyword| lowered.contains(keyword))
    };
    let mut skip = 0usize;
    for line in &lines {
        if is_credit(&line.text) {
            skip += 1;
        } else {
            break;
        }
    }
    lines.into_iter().skip(skip).collect()
}

fn parse_lrc_stamp(inner: &str) -> Option<f64> {
    let text = inner.trim();
    let (minutes_text, rest) = text.split_once(':')?;
    if minutes_text.is_empty() || !minutes_text.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let minutes: f64 = minutes_text.parse().ok()?;
    let (seconds_text, fraction_text) = match rest.find([':', '.']) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    if seconds_text.is_empty()
        || seconds_text.len() > 2
        || !seconds_text.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let seconds: f64 = seconds_text.parse().ok()?;
    let fraction = match fraction_text {
        Some(fraction) => {
            if fraction.is_empty()
                || fraction.len() > 3
                || !fraction.chars().all(|ch| ch.is_ascii_digit())
            {
                return None;
            }
            format!("0.{fraction}").parse::<f64>().ok()?
        }
        None => 0.0,
    };
    Some(minutes * 60.0 + seconds + fraction)
}

fn parse_enhanced_lrc(content: &str, line_start: f64) -> (String, Vec<FetchPart>) {
    if !content.contains('<') {
        return (content.trim().to_owned(), Vec::new());
    }
    let mut parts: Vec<FetchPart> = Vec::new();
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
        let Some(stamp) = parse_lrc_stamp(inner) else {
            cursor = close + 1;
            continue;
        };
        let segment = &content[segment_start..open];
        plain.push_str(segment);
        let text = segment.trim();
        if !text.is_empty() {
            parts.push(FetchPart {
                start: Some(word_start),
                end: Some(stamp),
                text: text.to_owned(),
                space_after: segment.ends_with(char::is_whitespace),
            });
        }
        word_start = stamp;
        segment_start = close + 1;
        cursor = close + 1;
    }
    let tail = &content[segment_start..];
    plain.push_str(tail);
    let text = tail.trim();
    if !text.is_empty() {
        parts.push(FetchPart {
            start: Some(word_start),
            end: None,
            text: text.to_owned(),
            space_after: tail.ends_with(char::is_whitespace),
        });
    }
    (plain.trim().to_owned(), parts)
}

fn parse_lrc_lines(lrc: &str) -> Vec<FetchLine> {
    let mut out: Vec<FetchLine> = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut starts: Vec<f64> = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let inner = &rest[1..close];
            let Some(stamp) = parse_lrc_stamp(inner) else {
                break;
            };
            starts.push(stamp);
            rest = rest[close + 1..].trim_start();
        }
        if starts.is_empty() {
            continue;
        }
        let (text, parts) = parse_enhanced_lrc(rest.trim(), starts[0]);
        for (index, start) in starts.into_iter().enumerate() {
            let mut line = FetchLine::new(Some(start), text.clone());
            if index == 0 && !parts.is_empty() {
                line.parts = parts.clone();
            }
            out.push(line);
        }
    }
    out.sort_by(|left, right| {
        left.start
            .unwrap_or(0.0)
            .total_cmp(&right.start.unwrap_or(0.0))
    });
    let starts: Vec<Option<f64>> = out.iter().map(|line| line.start).collect();
    for (index, line) in out.iter_mut().enumerate() {
        let Some(last) = line.parts.last_mut().filter(|part| part.end.is_none()) else {
            continue;
        };
        let by_itself = last.start.unwrap_or(0.0) + 1.5;
        let next_start = starts.get(index + 1).copied().flatten();
        last.end = Some(next_start.map_or(by_itself, |next| next.min(by_itself)));
    }
    out
}

fn attach_secondary(main: &mut [FetchLine], secondary_lrc: &str, romanization: bool) {
    let secondary: Vec<FetchLine> = parse_lrc_lines(secondary_lrc)
        .into_iter()
        .filter(|line| !line.text.trim().is_empty())
        .collect();
    if main.is_empty() || secondary.is_empty() {
        return;
    }
    for line in main.iter_mut() {
        let Some(start) = line.start else {
            continue;
        };
        let mut best: Option<&FetchLine> = None;
        let mut best_delta = 0.45f64;
        for candidate in &secondary {
            let Some(candidate_start) = candidate.start else {
                continue;
            };
            let delta = (candidate_start - start).abs();
            if delta <= best_delta {
                best = Some(candidate);
                best_delta = delta;
            }
        }
        let Some(best) = best else {
            continue;
        };
        let text = best.text.trim();
        if text.is_empty() || repeats_line(text, &line.text) {
            continue;
        }
        if romanization {
            line.romanization = Some(text.to_owned());
        } else {
            line.translation = Some(text.to_owned());
        }
    }
}

enum XmlNode {
    Element(XmlElem),
    Text(String),
}

struct XmlElem {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlNode>,
}

fn local_name(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_lowercase()
}

fn decode_entities(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index + 1..];
        let Some(end) = rest.find(';') else {
            out.push('&');
            break;
        };
        let entity = &rest[..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
        } else {
            out.push('&');
            out.push_str(entity);
            out.push(';');
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_attrs(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let key_start = index;
        while index < bytes.len() && bytes[index] != b'=' && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let key = &raw[key_start..index];
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            break;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let quote = bytes[index];
        if quote != b'"' && quote != b'\'' {
            break;
        }
        index += 1;
        let value_start = index;
        while index < bytes.len() && bytes[index] != quote {
            index += 1;
        }
        let value = decode_entities(&raw[value_start..index]);
        if index < bytes.len() {
            index += 1;
        }
        if !key.is_empty() {
            out.push((local_name(key), value));
        }
    }
    out
}

fn parse_xml(input: &str) -> Option<XmlElem> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let bytes = input.as_bytes();
    let mut stack: Vec<XmlElem> = Vec::new();
    let mut root: Option<XmlElem> = None;
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if input[index..].starts_with("<!--") {
                let end = input[index + 4..].find("-->")?;
                index += 4 + end + 3;
                continue;
            }
            if input[index..].starts_with("<![CDATA[") {
                let end = input[index + 9..].find("]]>")?;
                let text = &input[index + 9..index + 9 + end];
                let parent = stack.last_mut()?;
                parent.children.push(XmlNode::Text(text.to_owned()));
                index += 9 + end + 3;
                continue;
            }
            if input[index..].starts_with("<?") {
                let end = input[index + 2..].find("?>")?;
                index += 2 + end + 2;
                continue;
            }
            if input[index..].starts_with("<!") {
                let end = input[index + 2..].find('>')?;
                index += 2 + end + 1;
                continue;
            }
            let close_rel = input[index..].find('>')?;
            let close = index + close_rel;
            let raw = &input[index + 1..close];
            index = close + 1;
            if let Some(name) = raw.strip_prefix('/') {
                let name = local_name(name.trim());
                let elem = stack.pop()?;
                if elem.name != name {
                    return None;
                }
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Element(elem));
                } else if root.is_none() {
                    root = Some(elem);
                } else {
                    return None;
                }
                continue;
            }
            let trimmed = raw.trim_end();
            let self_closing = trimmed.ends_with('/');
            let content = trimmed.trim_end_matches('/');
            let mut pieces = content.splitn(2, char::is_whitespace);
            let name = pieces.next().unwrap_or("");
            if name.is_empty() {
                return None;
            }
            let attrs = parse_attrs(pieces.next().unwrap_or(""));
            let elem = XmlElem {
                name: local_name(name),
                attrs,
                children: Vec::new(),
            };
            if self_closing {
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Element(elem));
                } else if root.is_none() {
                    root = Some(elem);
                } else {
                    return None;
                }
            } else {
                if stack.is_empty() && root.is_some() {
                    return None;
                }
                stack.push(elem);
            }
        } else {
            let next = input[index..]
                .find('<')
                .map_or(bytes.len(), |offset| index + offset);
            let raw = &input[index..next];
            if stack.is_empty() {
                if !raw.trim().is_empty() {
                    return None;
                }
            } else {
                let text = decode_entities(raw);
                if !text.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Text(text));
                    }
                }
            }
            index = next;
        }
    }
    if !stack.is_empty() {
        return None;
    }
    root
}

fn attr<'a>(elem: &'a XmlElem, name: &str) -> Option<&'a str> {
    elem.attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn deep_text(elem: &XmlElem) -> String {
    fn collect(node: &XmlElem, out: &mut String) {
        for child in &node.children {
            match child {
                XmlNode::Text(text) => out.push_str(text),
                XmlNode::Element(element) => collect(element, out),
            }
        }
    }
    let mut raw = String::new();
    collect(elem, &mut raw);
    collapse_ws(&raw)
}

fn parse_time_attr(elem: &XmlElem, name: &str) -> Option<f64> {
    let value = attr(elem, name)?;
    let parts: Vec<&str> = value.split(':').collect();
    match parts.as_slice() {
        [seconds] => seconds.trim().parse().ok(),
        [minutes, seconds] => {
            let minutes: f64 = minutes.trim().parse().ok()?;
            let seconds: f64 = seconds.trim().parse().ok()?;
            Some(minutes * 60.0 + seconds)
        }
        [hours, minutes, seconds] => {
            let hours: f64 = hours.trim().parse().ok()?;
            let minutes: f64 = minutes.trim().parse().ok()?;
            let seconds: f64 = seconds.trim().parse().ok()?;
            Some(hours * 3600.0 + minutes * 60.0 + seconds)
        }
        _ => None,
    }
}

fn collect_side_texts(
    elem: &XmlElem,
    translations: &mut HashMap<String, String>,
    transliterations: &mut HashMap<String, String>,
) {
    if elem.name == "translation" && translations.is_empty() {
        fn gather(elem: &XmlElem, map: &mut HashMap<String, String>) {
            if elem.name == "text" {
                if let Some(key) = attr(elem, "for").filter(|key| !key.is_empty()) {
                    let value = deep_text(elem);
                    if !value.is_empty() {
                        map.insert(key.to_owned(), value);
                    }
                }
                return;
            }
            for child in &elem.children {
                if let XmlNode::Element(element) = child {
                    gather(element, map);
                }
            }
        }
        gather(elem, translations);
    } else if elem.name == "transliteration" && transliterations.is_empty() {
        fn gather(elem: &XmlElem, map: &mut HashMap<String, String>) {
            if elem.name == "text" {
                if let Some(key) = attr(elem, "for").filter(|key| !key.is_empty()) {
                    let value = deep_text(elem);
                    if !value.is_empty() {
                        map.insert(key.to_owned(), value);
                    }
                }
                return;
            }
            for child in &elem.children {
                if let XmlNode::Element(element) = child {
                    gather(element, map);
                }
            }
        }
        gather(elem, transliterations);
    }
    for child in &elem.children {
        if let XmlNode::Element(element) = child {
            collect_side_texts(element, translations, transliterations);
        }
    }
}

fn find_primary_agent(elem: &XmlElem) -> Option<String> {
    if elem.name == "agent" {
        if let Some(id) = attr(elem, "id").filter(|id| !id.is_empty()) {
            return Some(id.to_owned());
        }
    }
    for child in &elem.children {
        if let XmlNode::Element(element) = child {
            if let Some(found) = find_primary_agent(element) {
                return Some(found);
            }
        }
    }
    None
}

fn walk_paragraphs<'a>(elem: &'a XmlElem, out: &mut Vec<&'a XmlElem>) {
    if elem.name == "p" {
        out.push(elem);
        return;
    }
    for child in &elem.children {
        if let XmlNode::Element(element) = child {
            walk_paragraphs(element, out);
        }
    }
}

fn next_text_has_whitespace(children: &[XmlNode], index: usize) -> bool {
    match children.get(index + 1) {
        Some(XmlNode::Text(text)) => text.chars().next().is_some_and(char::is_whitespace),
        _ => false,
    }
}

struct ParsedTtmlLine<'a> {
    parts: Vec<FetchPart>,
    text: String,
    backgrounds: Vec<&'a XmlElem>,
    translation: Option<String>,
    romanization: Option<String>,
}

fn parse_ttml_line<'a>(elem: &'a XmlElem) -> ParsedTtmlLine<'a> {
    let mut parts: Vec<FetchPart> = Vec::new();
    let mut chunks = String::new();
    let mut backgrounds: Vec<&XmlElem> = Vec::new();
    let mut translation = None;
    let mut romanization = None;
    for (index, child) in elem.children.iter().enumerate() {
        match child {
            XmlNode::Text(text) => chunks.push_str(text),
            XmlNode::Element(element) => {
                if element.name != "span" {
                    let text = deep_text(element);
                    if !text.is_empty() {
                        chunks.push_str(&text);
                        chunks.push(' ');
                    }
                    continue;
                }
                let role = attr(element, "role").unwrap_or("");
                if role == "x-bg" {
                    backgrounds.push(element);
                } else if role.starts_with("x-translation") {
                    translation = Some(deep_text(element));
                } else if role.starts_with("x-roman") || role.starts_with("x-translit") {
                    romanization = Some(deep_text(element));
                } else {
                    let word = deep_text(element);
                    if !word.is_empty() {
                        let space_after = next_text_has_whitespace(&elem.children, index);
                        parts.push(FetchPart {
                            start: parse_time_attr(element, "begin"),
                            end: parse_time_attr(element, "end"),
                            text: word.clone(),
                            space_after,
                        });
                        chunks.push_str(&word);
                        if space_after {
                            chunks.push(' ');
                        }
                    }
                }
            }
        }
    }
    ParsedTtmlLine {
        parts,
        text: collapse_ws(&chunks),
        backgrounds,
        translation,
        romanization,
    }
}

fn ttml_lines(ttml: &str) -> Vec<FetchLine> {
    let Some(root) = parse_xml(ttml) else {
        return Vec::new();
    };
    let mut translations = HashMap::new();
    let mut transliterations = HashMap::new();
    collect_side_texts(&root, &mut translations, &mut transliterations);
    let primary_agent = find_primary_agent(&root);
    let mut paragraphs = Vec::new();
    walk_paragraphs(&root, &mut paragraphs);
    let mut out = Vec::new();
    for paragraph in paragraphs {
        let parsed = parse_ttml_line(paragraph);
        if parsed.text.is_empty() {
            continue;
        }
        let mut line = FetchLine::new(parse_time_attr(paragraph, "begin"), parsed.text.clone());
        line.end = parse_time_attr(paragraph, "end");
        if parsed.parts.iter().any(|part| part.start.is_some()) {
            line.parts = parsed.parts;
        }
        let mut bg_parts: Vec<FetchPart> = Vec::new();
        let mut bg_texts: Vec<String> = Vec::new();
        for background in parsed.backgrounds {
            let sub = parse_ttml_line(background);
            if sub.text.is_empty() {
                continue;
            }
            if sub.parts.is_empty() {
                bg_parts.push(FetchPart {
                    start: parse_time_attr(background, "begin"),
                    end: parse_time_attr(background, "end"),
                    text: sub.text.clone(),
                    space_after: true,
                });
            } else {
                bg_parts.extend(sub.parts);
            }
            bg_texts.push(sub.text);
        }
        if !bg_texts.is_empty() {
            line.bg_text = Some(bg_texts.join(" "));
            if bg_parts.iter().any(|part| part.start.is_some()) {
                line.bg = bg_parts;
            }
        }
        if let (Some(primary), Some(agent)) = (
            primary_agent.as_deref(),
            attr(paragraph, "agent").filter(|agent| !agent.is_empty()),
        ) {
            if agent != primary {
                line.align = Some("end".to_owned());
            }
        }
        let key = attr(paragraph, "key");
        let from_meta = |map: &HashMap<String, String>| key.and_then(|key| map.get(key)).cloned();
        line.translation = parsed
            .translation
            .filter(|text| !text.is_empty())
            .or_else(|| from_meta(&translations))
            .filter(|text| !repeats_line(text, &line.text));
        line.romanization = parsed
            .romanization
            .filter(|text| !text.is_empty())
            .or_else(|| from_meta(&transliterations))
            .filter(|text| !repeats_line(text, &line.text));
        out.push(line);
    }
    out
}

fn betterlyrics_parse(data: &Value) -> Option<FetchResult> {
    if let Some(ttml) = data.get("ttml").and_then(Value::as_str) {
        let lines = ttml_lines(ttml);
        return (!lines.is_empty()).then(|| FetchResult::from_lines(lines, "BetterLyrics"));
    }
    let rows = if data.is_object() {
        data.get("lyrics")?
    } else {
        data
    }
    .as_array()?;
    let lines: Vec<FetchLine> = rows
        .iter()
        .filter(|row| row.is_object())
        .filter_map(|row| {
            let text = ["words", "text"]
                .iter()
                .filter_map(|key| row.get(*key))
                .map(scalar_text)
                .find(|text| !text.is_empty())?;
            Some(FetchLine::new(ms_to_seconds(row.get("startTimeMs")), text))
        })
        .collect();
    (!lines.is_empty()).then(|| FetchResult::from_lines(lines, "BetterLyrics"))
}

fn fetch_betterlyrics(req: &FetchRequest) -> Option<FetchResult> {
    if is_generic_title(req.title) && !req.artist.is_empty() {
        return None;
    }
    let duration = req.duration.to_string();
    let mut query: Vec<(&str, &str)> = vec![("s", req.title), ("a", req.artist)];
    if req.duration > 0 {
        query.push(("d", duration.as_str()));
    }
    let body = match http_get(
        "https://lyrics-api.boidu.dev/getLyrics",
        &query,
        &[("User-Agent", "bwliss-shell (lyrics)")],
        Duration::from_secs(6),
    ) {
        Ok(body) => body,
        Err(HttpErr::Status(401 | 404)) | Err(_) => return None,
    };
    let data: Value = serde_json::from_str(&body).ok()?;
    betterlyrics_parse(&data)
}

#[derive(Clone, Debug)]
struct BiniHit {
    name: String,
    artist: String,
    duration: u32,
    word_level: bool,
    lyrics_url: String,
}

impl Candidate for BiniHit {
    fn name(&self) -> &str {
        &self.name
    }
    fn artist(&self) -> &str {
        &self.artist
    }
    fn duration(&self) -> u32 {
        self.duration
    }
}

fn parse_bini_search(data: &Value) -> Vec<BiniHit> {
    data.get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|row| BiniHit {
            name: [text_at(row, "track_name"), text_at(row, "name")]
                .into_iter()
                .find(|name| !name.is_empty())
                .unwrap_or_default()
                .to_owned(),
            artist: text_at(row, "artist_name").to_owned(),
            duration: seconds_at(row, "duration"),
            word_level: matches!(text_at(row, "timing_type"), "word" | "syllable"),
            lyrics_url: text_at(row, "lyricsUrl").to_owned(),
        })
        .collect()
}

fn pick_bini(mut hits: Vec<BiniHit>, req: &FetchRequest) -> Option<BiniHit> {
    if !req.artist.is_empty() {
        if hits
            .iter()
            .any(|hit| artists_match(req.artist, &hit.artist))
        {
            hits.retain(|hit| artists_match(req.artist, &hit.artist));
        } else if is_generic_title(req.title) {
            return None;
        }
    }
    let mut hits = gate(hits, req.title, req.artist, req.duration);
    hits.sort_by_key(|hit| {
        let mut score = if hit.word_level { 100i64 } else { 0 };
        if req.duration != 0 && hit.duration != 0 {
            score -= i64::from(req.duration.abs_diff(hit.duration).min(30));
        }
        -score
    });
    hits.into_iter().next()
}

fn fetch_binilyrics(req: &FetchRequest) -> Option<FetchResult> {
    let query_text = title_and_artist(req.title, req.artist);
    let body = http_get(
        "https://lyrics-api.binimum.org/getLyrics",
        &[("q", query_text.as_str())],
        &[("User-Agent", "BetterLyrics/1.0")],
        Duration::from_secs(6),
    )
    .ok()?;
    let data: Value = serde_json::from_str(&body).ok()?;
    let hits = parse_bini_search(&data);
    let best = pick_bini(hits, req)?;
    if best.lyrics_url.is_empty() {
        return None;
    }
    let ttml = http_get(
        &best.lyrics_url,
        &[],
        &[("User-Agent", "BetterLyrics/1.0")],
        Duration::from_secs(6),
    )
    .ok()?;
    let lines = ttml_lines(&ttml);
    if lines.is_empty() {
        return None;
    }
    let result = FetchResult::from_lines(lines, "BiniLyrics");
    if best.word_level && !result.lines.iter().any(|line| !line.parts.is_empty()) {
        return None;
    }
    Some(result)
}

fn unison_parse(data: &Value) -> Option<FetchResult> {
    if data.get("hidden").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let format = text_at(data, "format");
    let body = text_at(data, "lyrics");
    let lines = match format {
        "ttml" => ttml_lines(body),
        "lrc" => parse_lrc_lines(body),
        "plain" => plain_lines(body),
        _ => return None,
    };
    (!lines.is_empty()).then(|| FetchResult::from_lines(lines, "Unison"))
}

fn unison_lookup(query: &[(&str, &str)]) -> Option<Value> {
    if !provider_ready(Provider::Unison) {
        return None;
    }
    match http_get_json(
        "https://unison.boidu.dev/lyrics",
        query,
        &[("User-Agent", "bwliss-shell (lyrics)")],
        Duration::from_secs(5),
    ) {
        Ok(value) => value.get("data").cloned(),
        Err(HttpErr::Status(429)) => {
            trip_cooldown(Provider::Unison, Duration::from_secs(60));
            None
        }
        Err(_) => None,
    }
}

fn fetch_unison(req: &FetchRequest) -> Option<FetchResult> {
    if !req.video_id.is_empty() {
        if let Some(data) = unison_lookup(&[("v", req.video_id)]) {
            if let Some(result) = unison_parse(&data) {
                return Some(result);
            }
        }
    }
    if req.artist.is_empty() {
        return None;
    }
    let data = unison_lookup(&[("song", req.title), ("artist", req.artist)])?;
    if !artists_match(req.artist, text_at(&data, "artist")) {
        return None;
    }
    unison_parse(&data)
}

fn lrclib_result_from(candidate: &Value) -> Option<FetchResult> {
    let synced = text_at(candidate, "syncedLyrics");
    if !synced.trim().is_empty() {
        let lines = parse_lrc_lines(synced);
        if !lines.is_empty() {
            return Some(FetchResult::from_lines(lines, "LRCLIB"));
        }
    }
    let lines = plain_lines(text_at(candidate, "plainLyrics"));
    (!lines.is_empty()).then(|| FetchResult::from_lines(lines, "LRCLIB"))
}

fn pick_lrclib_search(results: &Value, artist: &str, duration: u32) -> Option<Value> {
    let mut rows: Vec<&Value> = results
        .as_array()?
        .iter()
        .filter(|row| artist.is_empty() || artists_match(artist, text_at(row, "artistName")))
        .collect();
    if duration != 0 {
        rows.sort_by(|left, right| {
            let left_duration = left.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            let right_duration = right.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            let left_delta = (f64::from(duration) - left_duration).abs();
            let right_delta = (f64::from(duration) - right_duration).abs();
            left_delta.total_cmp(&right_delta)
        });
    }
    rows.first().map(|row| (*row).clone())
}

fn lrclib_hit(path: &str, query: &[(&str, &str)]) -> Option<Value> {
    if !provider_ready(Provider::Lrclib) {
        return None;
    }
    let url = format!("https://lrclib.net/api/{path}");
    match http_get_json(
        &url,
        query,
        &[("User-Agent", "bwliss-shell (lyrics)")],
        Duration::from_secs(3),
    ) {
        Ok(value) => Some(value),
        Err(HttpErr::Status(429)) => {
            trip_cooldown(Provider::Lrclib, Duration::from_secs(120));
            None
        }
        Err(HttpErr::Status(404)) => None,
        Err(HttpErr::Timeout) => {
            trip_cooldown(Provider::Lrclib, Duration::from_secs(60));
            None
        }
        Err(_) => None,
    }
}

fn fetch_lrclib(req: &FetchRequest) -> Option<FetchResult> {
    let mut base: Vec<(&str, &str)> = vec![("track_name", req.title)];
    if !req.artist.is_empty() {
        base.push(("artist_name", req.artist));
    }
    let mut candidates: Vec<Value> = Vec::new();
    if req.duration > 0 {
        let duration = req.duration.to_string();
        let mut exact = base.clone();
        exact.push(("duration", duration.as_str()));
        if let Some(value) = lrclib_hit("get", &exact).filter(Value::is_object) {
            candidates.push(value);
        }
    }
    if let Some(value) = lrclib_hit("get", &base).filter(Value::is_object) {
        candidates.push(value);
    }
    if candidates.is_empty() {
        let results = lrclib_hit("search", &base)?;
        if let Some(row) = pick_lrclib_search(&results, req.artist, req.duration) {
            candidates.push(row);
        }
    }
    candidates.iter().find_map(lrclib_result_from)
}

#[derive(Clone, Debug)]
struct NeSong {
    id: i64,
    name: String,
    credited: String,
    duration: u32,
}

impl Candidate for NeSong {
    fn name(&self) -> &str {
        &self.name
    }
    fn artist(&self) -> &str {
        &self.credited
    }
    fn duration(&self) -> u32 {
        self.duration
    }
}

fn parse_netease_search(data: &Value) -> Vec<NeSong> {
    let songs = data
        .pointer("/result/songs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    songs
        .iter()
        .map(|song| {
            let artists: Vec<String> = song
                .get("ar")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| text_at(item, "name").to_owned())
                        .collect()
                })
                .unwrap_or_default();
            NeSong {
                id: song.get("id").and_then(Value::as_i64).unwrap_or(0),
                name: text_at(song, "name").to_owned(),
                credited: artists.join(" "),
                duration: (song
                    .get("dt")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .max(0.0)
                    / 1000.0) as u32,
            }
        })
        .collect()
}

fn pick_netease(mut songs: Vec<NeSong>, req: &FetchRequest) -> Option<NeSong> {
    if !req.artist.is_empty() {
        if songs
            .iter()
            .any(|song| artists_match(req.artist, &song.credited))
        {
            songs.retain(|song| artists_match(req.artist, &song.credited));
        } else if is_generic_title(req.title) {
            return None;
        }
    }
    let mut songs = gate(songs, req.title, req.artist, req.duration);
    let title = req.title.trim().to_lowercase();
    songs.sort_by_key(|song| {
        let mut score = 0i64;
        if req.duration != 0 && song.duration != 0 {
            score -= i64::from(req.duration.abs_diff(song.duration).min(30));
        }
        let name = song.name.to_lowercase();
        if !title.is_empty() && (name.contains(&title) || title.contains(&name)) {
            score += 5;
        }
        -score
    });
    songs.into_iter().next()
}

fn netease_parse_lyric(data: &Value) -> Option<FetchResult> {
    let lrc = data
        .pointer("/lrc/lyric")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if lrc.is_empty() {
        return None;
    }
    let mut lines = strip_leading_credits(parse_lrc_lines(lrc));
    if lines.is_empty() {
        return None;
    }
    let romalrc = data
        .pointer("/romalrc/lyric")
        .and_then(Value::as_str)
        .unwrap_or_default();
    attach_secondary(&mut lines, romalrc, true);
    let tlyric = data
        .pointer("/tlyric/lyric")
        .and_then(Value::as_str)
        .unwrap_or_default();
    attach_secondary(&mut lines, tlyric, false);
    Some(FetchResult::from_lines(lines, "NetEase"))
}

fn fetch_netease(req: &FetchRequest) -> Option<FetchResult> {
    let headers = [
        ("User-Agent", "Mozilla/5.0"),
        ("Referer", "https://music.163.com/"),
    ];
    let query_text = title_and_artist(req.title, req.artist);
    let search = http_get_json(
        "https://music.163.com/api/cloudsearch/pc",
        &[
            ("s", query_text.as_str()),
            ("type", "1"),
            ("limit", "8"),
            ("offset", "0"),
        ],
        &headers,
        Duration::from_secs(5),
    )
    .ok()?;
    let best = pick_netease(parse_netease_search(&search), req)?;
    if best.id == 0 {
        return None;
    }
    let id = best.id.to_string();
    let lyric = http_get_json(
        "https://music.163.com/api/song/lyric",
        &[
            ("id", id.as_str()),
            ("lv", "1"),
            ("kv", "1"),
            ("tv", "-1"),
            ("rv", "-1"),
        ],
        &headers,
        Duration::from_secs(5),
    )
    .ok()?;
    netease_parse_lyric(&lyric)
}

#[derive(Clone, Debug)]
struct QqSong {
    mid: String,
    name: String,
    credited: String,
    duration: u32,
}

impl Candidate for QqSong {
    fn name(&self) -> &str {
        &self.name
    }
    fn artist(&self) -> &str {
        &self.credited
    }
    fn duration(&self) -> u32 {
        self.duration
    }
}

fn parse_qq_search(data: &Value) -> Vec<QqSong> {
    let songs = data
        .pointer("/data/song/list")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    songs
        .iter()
        .map(|song| {
            let artists: Vec<String> = song
                .get("singer")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| text_at(item, "name").to_owned())
                        .collect()
                })
                .unwrap_or_default();
            QqSong {
                mid: text_at(song, "mid").to_owned(),
                name: text_at(song, "name").to_owned(),
                credited: artists.join(" "),
                duration: song.get("interval").and_then(Value::as_u64).unwrap_or(0) as u32,
            }
        })
        .filter(|song| !song.mid.is_empty())
        .collect()
}

fn pick_qq(mut songs: Vec<QqSong>, req: &FetchRequest) -> Option<QqSong> {
    if !req.artist.is_empty() {
        if songs
            .iter()
            .any(|song| artists_match(req.artist, &song.credited))
        {
            songs.retain(|song| artists_match(req.artist, &song.credited));
        } else if is_generic_title(req.title) {
            return None;
        }
    }
    let mut songs = gate(songs, req.title, req.artist, req.duration);
    songs.sort_by_key(|song| {
        if req.duration == 0 || song.duration == 0 {
            0
        } else {
            req.duration.abs_diff(song.duration)
        }
    });
    songs.into_iter().next()
}

fn strip_qq_header(lines: Vec<FetchLine>) -> Vec<FetchLine> {
    let is_credit = |line: &FetchLine| {
        let text = line.text.trim();
        text.split([':', '：', '∶'])
            .next()
            .is_some_and(|head| head.len() < text.len() && head.chars().count() <= 4)
    };
    let skip_title = usize::from(
        lines
            .first()
            .is_some_and(|line| line.start == Some(0.0) || line.text.contains(" - ")),
    );
    let first = lines
        .iter()
        .skip(skip_title)
        .position(|line| !is_credit(line))
        .map_or(lines.len(), |at| at + skip_title);
    lines.into_iter().skip(first).collect()
}

fn qq_parse_lyric(data: &Value) -> Option<FetchResult> {
    let lyric = text_at(data, "lyric");
    if lyric.contains("纯音乐") {
        return None;
    }
    let mut lines = strip_qq_header(parse_lrc_lines(lyric));
    if lines.is_empty() {
        return None;
    }
    attach_secondary(&mut lines, text_at(data, "trans"), false);
    Some(FetchResult::from_lines(lines, "QQ Music"))
}

fn fetch_qqmusic(req: &FetchRequest) -> Option<FetchResult> {
    let headers = [
        ("User-Agent", "Mozilla/5.0"),
        ("Referer", "https://y.qq.com/"),
    ];
    let query_text = title_and_artist(req.title, req.artist);
    let search = http_get_json(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp",
        &[
            ("w", query_text.as_str()),
            ("format", "json"),
            ("p", "1"),
            ("n", "8"),
            ("cr", "1"),
            ("new_json", "1"),
            ("inCharset", "utf8"),
            ("outCharset", "utf-8"),
        ],
        &headers,
        Duration::from_secs(5),
    )
    .ok()?;
    let best = pick_qq(parse_qq_search(&search), req)?;
    let lyric = http_get_json(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg",
        &[
            ("songmid", best.mid.as_str()),
            ("format", "json"),
            ("nobase64", "1"),
            ("g_tk", "5381"),
        ],
        &headers,
        Duration::from_secs(5),
    )
    .ok()?;
    qq_parse_lyric(&lyric)
}

#[derive(Clone, Debug)]
struct AppleSong {
    id: String,
    name: String,
    artist: String,
    duration: u32,
}

impl Candidate for AppleSong {
    fn name(&self) -> &str {
        &self.name
    }
    fn artist(&self) -> &str {
        &self.artist
    }
    fn duration(&self) -> u32 {
        self.duration
    }
}

fn parse_itunes(data: &Value) -> Vec<AppleSong> {
    data.get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|row| {
            let id = match row.get("trackId")? {
                Value::String(text) => text.clone(),
                Value::Number(number) if number.as_f64() != Some(0.0) => number.to_string(),
                _ => return None,
            };
            Some(AppleSong {
                id,
                name: text_at(row, "trackName").to_owned(),
                artist: text_at(row, "artistName").to_owned(),
                duration: seconds_at(row, "trackTimeMillis") / 1000,
            })
        })
        .filter(|song| !song.id.is_empty())
        .collect()
}

fn shortlist_apple(candidates: Vec<AppleSong>, req: &FetchRequest) -> Vec<AppleSong> {
    let mut gated = gate(candidates, req.title, req.artist, req.duration);
    let title = req.title.trim().to_lowercase();
    gated.sort_by_key(|song| {
        let mut score = 0i32;
        if req.duration != 0 && song.duration != 0 {
            score += match req.duration.abs_diff(song.duration) {
                0..=2 => 100,
                3..=5 => 50,
                _ => 10,
            };
        }
        let name = song.name.to_lowercase();
        if !title.is_empty() && title == name {
            score += 80;
        } else if !title.is_empty() && (name.contains(&title) || title.contains(&name)) {
            score += 40;
        }
        -score
    });
    gated
}

fn words_to_parts(words: &Value) -> Vec<FetchPart> {
    let words = words.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut parts: Vec<FetchPart> = Vec::new();
    for word in words.iter().filter(|word| word.is_object()) {
        let raw = text_at(word, "text");
        if raw.trim().is_empty() {
            continue;
        }
        parts.push(FetchPart {
            start: ms_to_seconds(word.get("timestamp")),
            end: ms_to_seconds(word.get("endtime")),
            text: raw.trim().to_owned(),
            space_after: raw != raw.trim_end(),
        });
    }
    if !parts.iter().any(|part| part.space_after) {
        for index in 0..parts.len() {
            let next = parts.get(index + 1).map(|part| part.text.clone());
            parts[index].space_after = next
                .as_deref()
                .is_some_and(|next| space_between(&parts[index].text, next));
        }
    }
    parts
}

fn join_parts(parts: &[FetchPart]) -> String {
    let mut out = String::new();
    for part in parts {
        out.push_str(&part.text);
        if part.space_after {
            out.push(' ');
        }
    }
    out.trim().to_owned()
}

fn paxsenix_to_lines(data: &Value) -> Option<FetchResult> {
    if !data.is_object() {
        return None;
    }
    if let Some(ttml) = data
        .get("ttmlContent")
        .and_then(Value::as_str)
        .filter(|ttml| !ttml.trim().is_empty())
    {
        let lines = strip_leading_watermarks(ttml_lines(ttml));
        if !lines.is_empty() {
            return Some(FetchResult::from_lines(lines, "Apple Music"));
        }
    }
    let kind = text_at(data, "type");
    let content = data.get("content").and_then(Value::as_array)?;
    let mut lines: Vec<FetchLine> = Vec::new();
    for entry in content.iter().filter(|entry| entry.is_object()) {
        let parts = words_to_parts(entry.get("text").unwrap_or(&Value::Null));
        let text = join_parts(&parts);
        if text.is_empty() {
            continue;
        }
        let mut line = FetchLine::new(ms_to_seconds(entry.get("timestamp")), text);
        line.end = ms_to_seconds(entry.get("endtime"));
        if entry.get("oppositeTurn").is_some_and(truthy) {
            line.align = Some("end".to_owned());
        }
        if kind == "Syllable" && parts.iter().any(|part| part.start.is_some()) {
            line.parts = parts;
        }
        let bg_parts = words_to_parts(entry.get("backgroundText").unwrap_or(&Value::Null));
        let bg_text = join_parts(&bg_parts);
        if !bg_text.is_empty() {
            line.bg_text = Some(bg_text);
            if bg_parts.iter().any(|part| part.start.is_some()) {
                line.bg = bg_parts;
            }
        }
        let side = |key: &str| {
            Some(text_at(entry, key).trim())
                .filter(|value| !value.is_empty() && !repeats_line(value, &line.text))
                .map(str::to_owned)
        };
        line.translation = side("translation");
        line.romanization = side("romanization").or_else(|| side("transliteration"));
        lines.push(line);
    }
    let mut lines = strip_leading_watermarks(lines);
    if lines.is_empty() {
        return None;
    }
    if kind == "None" {
        for line in &mut lines {
            line.start = None;
        }
    }
    Some(FetchResult::from_lines(lines, "Apple Music"))
}

fn fetch_apple(req: &FetchRequest) -> Option<FetchResult> {
    let term = title_and_artist(req.title, req.artist);
    if term.is_empty() {
        return None;
    }
    let data = http_get_json(
        "https://itunes.apple.com/search",
        &[("term", term.as_str()), ("entity", "song"), ("limit", "8")],
        &[("User-Agent", "bwliss-shell/1.0")],
        Duration::from_secs(6),
    )
    .ok()?;
    let candidates = parse_itunes(&data);
    let mut best: Option<FetchResult> = None;
    for song in shortlist_apple(candidates, req).into_iter().take(5) {
        let Ok(lyrics) = http_get_json(
            "https://lyrics.paxsenix.org/apple-music/lyrics",
            &[("id", song.id.as_str())],
            &[("User-Agent", "bwliss-shell/1.0")],
            Duration::from_secs(8),
        ) else {
            continue;
        };
        let Some(result) = paxsenix_to_lines(&lyrics) else {
            continue;
        };
        if result.rank() > best.as_ref().map_or(0, FetchResult::rank) {
            best = Some(result);
        }
        if best.as_ref().is_some_and(|result| result.rank() >= 3) {
            break;
        }
    }
    best
}

fn fetch_youtube_captions(req: &FetchRequest) -> Option<FetchResult> {
    if req.video_id.is_empty() {
        return None;
    }
    let body = json!({
        "context": {
            "client": {
                "clientName": "IOS",
                "clientVersion": "20.10.4",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3",
                "hl": "en",
                "gl": "US"
            }
        },
        "videoId": req.video_id,
        "contentCheckOk": true,
        "racyCheckOk": true
    });
    let player = http_post_json(
        "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
        &body,
        &[(
            "User-Agent",
            "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X)",
        )],
        Duration::from_secs(5),
    )
    .ok()?;
    let tracks = player
        .pointer("/captions/playerCaptionsTracklistRenderer/captionTracks")?
        .as_array()?;
    let track = tracks
        .iter()
        .find(|track| track.get("kind").and_then(Value::as_str) != Some("asr"))?;
    let url = track.get("baseUrl")?.as_str()?;
    let base = url
        .split('&')
        .filter(|part| !part.starts_with("fmt="))
        .collect::<Vec<_>>()
        .join("&");
    let json_url = format!("{base}&fmt=json3");
    let captions = http_get_json(
        &json_url,
        &[],
        &[("User-Agent", "Mozilla/5.0")],
        Duration::from_secs(5),
    )
    .ok()?;
    let events = captions.get("events")?.as_array()?;
    let mut lines: Vec<FetchLine> = Vec::new();
    for event in events {
        let Some(start) = event.get("tStartMs").and_then(Value::as_f64) else {
            continue;
        };
        let Some(segs) = event.get("segs").and_then(Value::as_array) else {
            continue;
        };
        let raw: String = segs
            .iter()
            .filter_map(|seg| seg.get("utf8").and_then(Value::as_str))
            .collect();
        let cleaned: String = raw
            .chars()
            .filter(|ch| !matches!(ch, '\u{266a}' | '\u{266b}'))
            .collect();
        let text = collapse_ws(&cleaned);
        if text.is_empty()
            || (text.starts_with('[') && text.ends_with(']'))
            || (text.starts_with('(') && text.ends_with(')') && !text.contains(' '))
        {
            continue;
        }
        let mut line = FetchLine::new(Some(start / 1000.0), text);
        line.end = event
            .get("dDurationMs")
            .and_then(Value::as_f64)
            .map(|ms| start / 1000.0 + ms / 1000.0);
        lines.push(line);
    }
    (!lines.is_empty()).then(|| FetchResult::from_lines(lines, "YouTube Captions"))
}

fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            map.values().find_map(|child| find_key(child, key))
        }
        Value::Array(items) => items.iter().find_map(|child| find_key(child, key)),
        _ => None,
    }
}

fn ytm_credit(value: Option<&Value>) -> String {
    match value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        Some(text) => text.replace("Source: ", ""),
        None => "YouTube Music".to_owned(),
    }
}

fn parse_ytm_lyrics(response: &Value) -> Option<FetchResult> {
    if let Some(data) = find_key(response, "lyricsData") {
        if let Some(rows) = data.get("timedLyricsData").and_then(Value::as_array) {
            let mut lines: Vec<FetchLine> = Vec::new();
            for row in rows {
                let Some(text) = row
                    .get("lyricLine")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                else {
                    continue;
                };
                let start = ms_to_seconds(row.pointer("/cueRange/startTimeMilliseconds"));
                let end = ms_to_seconds(row.pointer("/cueRange/endTimeMilliseconds"));
                let mut line = FetchLine::new(start, text.trim());
                line.end = end;
                lines.push(line);
            }
            if !lines.is_empty() {
                return Some(FetchResult {
                    lines,
                    synced: true,
                    source: ytm_credit(data.get("sourceMessage")),
                    user_choice: false,
                });
            }
        }
    }
    let shelf = find_key(response, "musicDescriptionShelfRenderer")?;
    let description = shelf
        .pointer("/description/runs/0/text")
        .and_then(Value::as_str)?;
    let lines = plain_lines(description);
    if lines.is_empty() {
        return None;
    }
    Some(FetchResult {
        lines,
        synced: false,
        source: ytm_credit(shelf.pointer("/footer/runs/0/text")),
        user_choice: false,
    })
}

fn fetch_youtube_music(req: &FetchRequest) -> Option<FetchResult> {
    if req.video_id.is_empty() {
        return None;
    }
    let headers = [
        (
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:88.0) Gecko/20100101 Firefox/88.0",
        ),
        ("Origin", "https://music.youtube.com"),
        ("Cookie", "SOCS=CAI"),
    ];
    let next_body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20240101.01.00",
                "hl": "en"
            }
        },
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
        "videoId": req.video_id,
        "playlistId": format!("RDAMVM{}", req.video_id),
        "watchEndpointMusicSupportedConfigs": {
            "watchEndpointMusicConfig": {
                "hasPersistentPlaylistPanel": true,
                "musicVideoType": "MUSIC_VIDEO_TYPE_ATV"
            }
        }
    });
    let next = http_post_json(
        "https://music.youtube.com/youtubei/v1/next?alt=json",
        &next_body,
        &headers,
        Duration::from_secs(8),
    )
    .ok()?;
    let tabs = next
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
        .and_then(Value::as_array)?;
    let tab = tabs.get(1)?.get("tabRenderer")?;
    if tab.get("unselectable").is_some() {
        return None;
    }
    let browse_id = tab
        .pointer("/endpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)?
        .to_owned();
    let mobile_body = json!({
        "context": {
            "client": {
                "clientName": "ANDROID_MUSIC",
                "clientVersion": "7.21.50",
                "hl": "en"
            },
            "user": {}
        },
        "browseId": browse_id
    });
    if let Ok(page) = http_post_json(
        "https://music.youtube.com/youtubei/v1/browse?alt=json",
        &mobile_body,
        &headers,
        Duration::from_secs(8),
    ) {
        if let Some(result) = parse_ytm_lyrics(&page) {
            return Some(result);
        }
    }
    let web_body = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20240101.01.00",
                "hl": "en"
            }
        },
        "browseId": browse_id
    });
    let page = http_post_json(
        "https://music.youtube.com/youtubei/v1/browse?alt=json",
        &web_body,
        &headers,
        Duration::from_secs(8),
    )
    .ok()?;
    parse_ytm_lyrics(&page)
}

struct FetchRequest<'a> {
    video_id: &'a str,
    title: &'a str,
    artist: &'a str,
    duration: u32,
}

fn fetch_provider(provider: Provider, req: &FetchRequest) -> Option<FetchResult> {
    if !provider_ready(provider) {
        return None;
    }
    match provider {
        Provider::AppleMusic => fetch_apple(req),
        Provider::Unison => fetch_unison(req),
        Provider::BetterLyrics => fetch_betterlyrics(req),
        Provider::BiniLyrics => fetch_binilyrics(req),
        Provider::QqMusic => fetch_qqmusic(req),
        Provider::NetEase => fetch_netease(req),
        Provider::Lrclib => fetch_lrclib(req),
        Provider::YouTubeCaptions => fetch_youtube_captions(req),
        Provider::YouTubeMusic => fetch_youtube_music(req),
    }
}

fn run_chain(track: &TrackQuery, order: &[Provider], accept_rank: u8) -> Option<FetchResult> {
    let variants = title_variants(&track.title);
    let mut best: Option<FetchResult> = None;
    'providers: for &provider in order {
        if best.as_ref().map_or(0, FetchResult::rank) >= provider.native_rank() {
            continue;
        }
        if !provider_ready(provider) {
            continue;
        }
        let titles: Vec<String> = if provider.video_only() {
            vec![String::new()]
        } else {
            variants.clone()
        };
        for title in &titles {
            let artist = if provider.video_only() {
                ""
            } else {
                track.artist.as_str()
            };
            let request = FetchRequest {
                video_id: &track.video_id,
                title,
                artist,
                duration: track.duration,
            };
            if let Some(found) = fetch_provider(provider, &request) {
                if found.rank() > best.as_ref().map_or(0, FetchResult::rank) {
                    best = Some(found);
                }
                if best.as_ref().map_or(0, FetchResult::rank) >= accept_rank {
                    break 'providers;
                }
            }
        }
    }
    best
}

struct TrackQuery {
    video_id: String,
    title: String,
    artist: String,
    duration: u32,
}

fn video_id_from_track_id(track_id: &str) -> String {
    let trimmed = track_id.trim().trim_matches(['\'', '"']);
    let candidate = trimmed
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(['\'', '"']);
    if valid_video_id(candidate) {
        candidate.to_owned()
    } else {
        String::new()
    }
}

impl FetchResult {
    fn into_lyrics(self) -> Lyrics {
        let synced = self.synced
            && !self.lines.is_empty()
            && self.lines.iter().all(|line| line.start.is_some());
        let mut lines: Vec<LyricLine> = Vec::with_capacity(self.lines.len());
        for (index, line) in self.lines.iter().enumerate() {
            let start_ms = line
                .start
                .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64);
            let next_start = self
                .lines
                .get(index + 1)
                .and_then(|next| next.start)
                .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64);
            let mut end_ms = line
                .end
                .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64)
                .or_else(|| next_start.filter(|next| start_ms.is_some_and(|start| *next > start)))
                .unwrap_or(0);
            if let Some(start) = start_ms {
                if end_ms <= start {
                    let estimate =
                        ((line.text.chars().count() as u64).saturating_mul(80)).clamp(1500, 15_000);
                    end_ms = start.saturating_add(estimate);
                }
            }
            let convert_parts =
                |parts: &[FetchPart], fallback_start: Option<u64>, fallback_end: u64| {
                    let mut out: Vec<LyricWord> = Vec::with_capacity(parts.len());
                    for (part_index, part) in parts.iter().enumerate() {
                        let part_start = part
                            .start
                            .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64)
                            .or(fallback_start)
                            .unwrap_or(0);
                        let mut part_end = part
                            .end
                            .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64)
                            .or_else(|| {
                                parts
                                    .get(part_index + 1)
                                    .and_then(|next| next.start)
                                    .map(|seconds| (seconds.max(0.0) * 1000.0).round() as u64)
                            })
                            .unwrap_or(0);
                        if part_end <= part_start {
                            part_end = if fallback_end > part_start {
                                fallback_end
                            } else {
                                part_start.saturating_add(
                                    ((part.text.chars().count() as u64).saturating_mul(95))
                                        .saturating_add(220)
                                        .max(300),
                                )
                            };
                        }
                        out.push(LyricWord {
                            start_ms: part_start,
                            end_ms: part_end,
                            text: part.text.trim().to_owned(),
                            space_after: part.space_after,
                        });
                    }
                    out
                };
            let words = convert_parts(&line.parts, start_ms, end_ms);
            let bg_words = convert_parts(&line.bg, start_ms, end_ms);
            let bg_text = line
                .bg_text
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned);
            lines.push(LyricLine {
                start_ms: start_ms.unwrap_or(0),
                end_ms,
                text: line.text.trim().to_owned(),
                words,
                bg_text,
                bg_words,
                opposite_voice: line.align.as_deref() == Some("end"),
                translation: line.translation.clone(),
                romanization: line.romanization.clone(),
            });
        }
        if synced {
            lines.sort_by_key(|line| line.start_ms);
        }
        Lyrics {
            lines,
            synced,
            instrumental: false,
            source: (!self.source.is_empty()).then_some(self.source),
        }
    }
}

pub(super) fn resolve_query(query: &LyricsQuery) -> Option<Lyrics> {
    if let Some(path) = query.url.as_deref().and_then(file_path_from_url) {
        if path.is_file() {
            if let Some(lyrics) = load_lyrics(&path) {
                return Some(lyrics);
            }
        }
    }
    let track = TrackQuery {
        video_id: video_id_from_track_id(query.track_id.as_deref().unwrap_or("")),
        title: query.title.trim().to_owned(),
        artist: query.artist.trim().to_owned(),
        duration: (query.duration_ms.unwrap_or(0) / 1000).min(u64::from(u32::MAX)) as u32,
    };
    if track.title.is_empty() && !valid_video_id(&track.video_id) {
        return None;
    }
    let prefs = read_muse_prefs();
    let order = provider_order(&prefs);
    let accept_rank = if match_mode(&prefs) == "strict" { 1 } else { 2 };
    if valid_video_id(&track.video_id) {
        if let Some(cached) = cache_best(&track.video_id, &order, accept_rank) {
            return Some(cached.into_lyrics());
        }
    }
    if let Some(result) = run_chain(&track, &order, accept_rank) {
        if valid_video_id(&track.video_id) {
            cache_add_result(&track.video_id, &result);
        }
        return Some(result.into_lyrics());
    }
    if valid_video_id(&track.video_id) {
        if let Some(cached) = cache_any(&track.video_id) {
            return Some(cached.into_lyrics());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: Option<f64>, text: &str) -> FetchLine {
        FetchLine::new(start, text)
    }

    #[test]
    fn matching_helpers_handle_scripts_and_variants() {
        assert_eq!(normalize("Daft-Punk!"), "daftpunk");
        assert_eq!(normalize("初音ミク"), "初音ミク");
        assert!(artists_match("Daft Punk", "daft-punk feat. Pharrell"));
        assert!(titles_match("Lemon", "Lemon (Special Edition)"));
        assert!(!titles_match("Lemon", "Peace Sign"));
        assert!(version_mismatch("Creep", "Creep (Live at Glastonbury)"));
        assert!(!version_mismatch("Creep", "Creep (2009 Remaster)"));
        assert!(duration_ok(200, 205));
        assert!(!duration_ok(200, 206));
        assert!(is_generic_title("Intro"));
        assert!(is_generic_title("Track 01"));
        assert!(is_generic_title("千本桜"));
        assert!(!is_generic_title("Introduction to Love"));
        let artists = split_artists("Hatsune Miku, WhiteFlame");
        assert!(artists.iter().any(|artist| artist == "hatsunemiku"));
        assert!(artists.iter().any(|artist| artist == "whiteflame"));
        let variants =
            title_variants("【初音ミク(40㍍)】 トリノコシティ Torinoko City【オリジナル】");
        assert!(variants.iter().any(|variant| variant == "Torinoko City"));
        assert!(variants.iter().any(|variant| variant == "トリノコシティ"));
        let translated = title_variants("イガク - Medicine");
        assert_eq!(
            translated.first().map(String::as_str),
            Some("イガク - Medicine")
        );
        assert!(translated.iter().any(|variant| variant == "Medicine"));
    }

    #[test]
    fn lrc_parser_reads_word_stamps_and_secondary_tracks() {
        let lrc = "[00:01.00]<00:01.00>Hello <00:01.50>world\n[00:03.00]Second line\n[00:05.00]\n";
        let lines = parse_lrc_lines(lrc);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].parts.len(), 2);
        assert!(lines[0].parts[0].space_after);
        assert_eq!(lines[0].parts[0].start, Some(1.0));
        assert_eq!(lines[0].parts[0].end, Some(1.5));
        assert_eq!(lines[0].parts[1].start, Some(1.5));
        let mut main = lines;
        attach_secondary(
            &mut main,
            "[00:01.00]Hola mundo\n[00:03.00]Segunda línea\n",
            false,
        );
        assert_eq!(main[0].translation.as_deref(), Some("Hola mundo"));
        assert_eq!(main[1].translation.as_deref(), Some("Segunda línea"));
        attach_secondary(&mut main, "[00:01.00]Hello world\n", true);
        assert!(main[0].romanization.is_none());
    }

    #[test]
    fn lrc_stamps_accept_colon_fractions_and_cap_last_word_end() {
        let lines = parse_lrc_lines(
            "[ar:Someone]\n[00:01.5] first\n[01:02:250] second\n[00:40.00][00:10.00] chorus\n",
        );
        let starts: Vec<Option<f64>> = lines.iter().map(|line| line.start).collect();
        assert_eq!(starts, [Some(1.5), Some(10.0), Some(40.0), Some(62.25)]);
        let worded = parse_lrc_lines("[00:01.00]<00:01.00>Hello\n[00:05.00]Next");
        assert_eq!(worded[0].parts[0].start, Some(1.0));
        assert_eq!(worded[0].parts[0].end, Some(2.5));
    }

    #[test]
    fn preferences_follow_saved_order_newcomers_and_switches() {
        let prefs = json!({
            "lyrics_provider_order": [
                "Apple Music",
                "BetterLyrics",
                "BiniLyrics",
                "NetEase",
                "LRCLIB",
                "YouTube Music"
            ],
            "lyrics_providers_disabled": ["LRCLIB"]
        });
        let map = prefs.as_object().unwrap();
        let names: Vec<&str> = provider_order(map)
            .into_iter()
            .map(Provider::name)
            .collect();
        assert_eq!(
            names,
            [
                "Apple Music",
                "Unison",
                "BetterLyrics",
                "BiniLyrics",
                "QQ Music",
                "NetEase",
                "YouTube Captions",
                "YouTube Music"
            ]
        );
        let all_off = json!({
            "lyrics_provider_order": ["LRCLIB"],
            "lyrics_providers_disabled": DEFAULT_PROVIDER_ORDER
        });
        assert_eq!(
            provider_order(all_off.as_object().unwrap()),
            Provider::ALL.to_vec()
        );
        assert_eq!(
            provider_order(json!({}).as_object().unwrap())
                .into_iter()
                .map(Provider::name)
                .collect::<Vec<_>>(),
            DEFAULT_PROVIDER_ORDER
        );
    }

    #[test]
    fn ttml_parser_rejects_malformed_documents() {
        assert!(ttml_lines("").is_empty());
        assert!(ttml_lines("not xml at all").is_empty());
        assert!(ttml_lines("<tt><body><p>unclosed").is_empty());
        assert!(ttml_lines("<tt><body><p>a</p></body>").is_empty());
        assert!(ttml_lines("<tt><body><p>a</span></p></body></tt>").is_empty());
        assert!(
            !ttml_lines("<tt><body><div><p begin=\"1\" end=\"2\">ok</p></div></body></tt>")
                .is_empty()
        );
    }

    #[test]
    fn ttml_parser_keeps_words_backgrounds_and_side_texts() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal"><head><metadata><ttm:agent type="person" xml:id="v1"/><ttm:agent type="person" xml:id="v2"/></metadata></head><body><div><p begin="1.0" end="2.0" ttm:agent="v1" itunes:key="L1"><span begin="1.0" end="1.5">Hey</span> <span begin="1.5" end="2.0">you</span><span ttm:role="x-bg" begin="1.8" end="2.0"><span begin="1.8" end="2.0">ooh</span></span><span ttm:role="x-translation">Hola</span></p><p begin="3.0" end="4.0" ttm:agent="v2"><span begin="3.0" end="4.0">Second</span></p></div></body><iTunesMetadata><translations><translation type="subtitle" xml:lang="en"><text for="L1">Hey you</text></translation></translations><transliterations><transliteration xml:lang="en"><text for="L1">Hei yu</text></transliteration></transliterations></iTunesMetadata></tt>"#;
        let lines = ttml_lines(ttml);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Hey you");
        assert_eq!(lines[0].parts.len(), 2);
        assert!(lines[0].parts[0].space_after);
        assert_eq!(lines[0].parts[0].start, Some(1.0));
        assert_eq!(lines[0].bg_text.as_deref(), Some("ooh"));
        assert_eq!(lines[0].translation.as_deref(), Some("Hola"));
        assert_eq!(lines[0].romanization.as_deref(), Some("Hei yu"));
        assert_eq!(lines[1].align.as_deref(), Some("end"));
    }

    #[test]
    fn paxsenix_json_fallback_and_watermark_strip() {
        let data = json!({"type": "Syllable", "content": [
            {"timestamp": 0, "text": [{"text": "Lyrics provided by X"}]},
            {"timestamp": 1000, "endtime": 3000, "oppositeTurn": true, "text": [
                {"text": "Hello", "timestamp": 1000, "endtime": 1500},
                {"text": "千", "timestamp": 1500, "endtime": 2000},
                {"text": "本", "timestamp": 2000, "endtime": 3000}
            ], "backgroundText": [{"text": "ooh", "timestamp": 2500, "endtime": 3000}],
             "translation": "Hello", "romanization": "hello sen bon"}
        ]});
        let result = paxsenix_to_lines(&data).unwrap();
        assert_eq!(result.source, "Apple Music");
        assert_eq!(result.lines.len(), 1);
        let entry = &result.lines[0];
        assert_eq!(entry.text, "Hello 千本");
        assert_eq!(entry.align.as_deref(), Some("end"));
        assert_eq!(entry.parts.len(), 3);
        assert!(entry.parts[0].space_after);
        assert!(!entry.parts[1].space_after);
        assert_eq!(entry.bg_text.as_deref(), Some("ooh"));
        assert_eq!(entry.translation.as_deref(), Some("Hello"));
        assert_eq!(entry.romanization.as_deref(), Some("hello sen bon"));
        assert_eq!(result.rank(), 3);
    }

    #[test]
    fn cache_selection_follows_order_rank_pin_and_credits() {
        let plain = FetchResult::from_lines(vec![line(None, "la")], "Apple Music");
        let synced = FetchResult::from_lines(vec![line(Some(1.0), "la")], "LRCLIB");
        let mut word = synced.clone();
        word.source = "BiniLyrics".to_owned();
        word.lines[0].parts.push(FetchPart {
            start: Some(1.0),
            end: Some(2.0),
            text: "la".to_owned(),
            space_after: true,
        });
        let mut entry = CacheEntry::default();
        entry.insert("Apple Music".to_owned(), plain);
        entry.insert("LRCLIB".to_owned(), synced);
        entry.insert("BiniLyrics".to_owned(), word);
        let order = [Provider::AppleMusic, Provider::Lrclib, Provider::BiniLyrics];
        assert_eq!(select_cached(&entry, &order, 2).unwrap().source, "LRCLIB");
        assert_eq!(
            select_cached(&entry, &order, 1).unwrap().source,
            "Apple Music"
        );
        let only_plain = [Provider::AppleMusic, Provider::NetEase];
        assert_eq!(
            select_cached(&entry, &only_plain, 2).unwrap().source,
            "Apple Music"
        );
        entry.preferred_source = Some("LRCLIB".to_owned());
        assert_eq!(select_cached(&entry, &order, 2).unwrap().source, "LRCLIB");
        let mut credited = CacheEntry::default();
        credited.insert(
            "Musixmatch".to_owned(),
            FetchResult::from_lines(vec![line(None, "la")], "Musixmatch"),
        );
        let yt = [Provider::YouTubeMusic];
        assert_eq!(
            select_cached(&credited, &yt, 1).unwrap().source,
            "Musixmatch"
        );
        assert!(select_cached(&credited, &[Provider::Lrclib], 1).is_none());
    }

    #[test]
    fn cache_serialization_round_trips_in_shared_format() {
        let mut result = FetchResult::from_lines(vec![line(Some(1.5), "Hello")], "NetEase");
        result.lines[0].romanization = Some("hello".to_owned());
        let mut entry = CacheEntry::default();
        entry.preferred_source = Some("NetEase".to_owned());
        entry.insert("NetEase".to_owned(), result);
        let stored = StoredCache {
            preferred_source: entry.preferred_source.clone(),
            results: OrderedResults(entry.results.clone()),
            pipeline: Some(CACHE_VERSION),
        };
        let value = serde_json::to_value(&stored).unwrap();
        assert_eq!(value["pipeline"], 12);
        assert_eq!(value["results"]["NetEase"]["lines"][0]["start"], 1.5);
        assert_eq!(
            value["results"]["NetEase"]["lines"][0]["romanization"],
            "hello"
        );
        let back: StoredCache = serde_json::from_value(value).unwrap();
        assert_eq!(back.preferred_source.as_deref(), Some("NetEase"));
        assert_eq!(back.results.0.len(), 1);
        assert_eq!(back.results.0[0].1.lines[0].text, "Hello");
    }

    #[test]
    fn fetched_result_converts_to_ui_lyrics_with_word_timing() {
        let mut result = FetchResult::from_lines(
            vec![FetchLine {
                start: Some(1.0),
                text: "Hello 千本".to_owned(),
                parts: vec![
                    FetchPart {
                        start: Some(1.0),
                        end: Some(1.5),
                        text: "Hello".to_owned(),
                        space_after: true,
                    },
                    FetchPart {
                        start: Some(1.5),
                        end: Some(2.0),
                        text: "千本".to_owned(),
                        space_after: false,
                    },
                ],
                ..FetchLine::default()
            }],
            "Apple Music",
        );
        result.synced = true;
        let lyrics = result.into_lyrics();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 1);
        assert_eq!(lyrics.lines[0].start_ms, 1000);
        assert_eq!(lyrics.lines[0].words.len(), 2);
        assert!(lyrics.lines[0].words[0].space_after);
        assert!(!lyrics.lines[0].words[1].space_after);
        assert_eq!(lyrics.source.as_deref(), Some("Apple Music"));
    }

    #[test]
    #[ignore]
    fn live_chain_fetches_known_track() {
        let track = TrackQuery {
            video_id: "4NRXx6U8ABQ".to_owned(),
            title: "Blinding Lights".to_owned(),
            artist: "The Weeknd".to_owned(),
            duration: 200,
        };
        let order = provider_order(&serde_json::Map::new());
        let result = run_chain(&track, &order, 2).expect("chain finds Blinding Lights");
        eprintln!(
            "source={} lines={} rank={}",
            result.source,
            result.lines.len(),
            result.rank()
        );
        assert!(!result.lines.is_empty());
        assert!(result.rank() >= 2);
    }
}
