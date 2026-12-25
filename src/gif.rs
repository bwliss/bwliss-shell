// SPDX-License-Identifier: LicenseRef-Unknown
//! GIF picker provider (Tenor public web catalog), URL verification, caching and async fetching.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_RECENT_GIFS: usize = 48;
pub const MAX_GIF_RESULTS: usize = 30;
pub const MAX_PREVIEW_BYTES: u64 = 6 * 1024 * 1024;
pub const MAX_LOCAL_GIFS: usize = 200;
pub const PREVIEW_MAX_DIM: u32 = 240;
pub const PREVIEW_MAX_FRAMES: usize = 24;
const CACHE_TTL_SECS: u64 = 14 * 24 * 60 * 60;
const MAX_CONFIG_BYTES: u64 = 128 * 1024;

const TENOR_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0";
const DEFAULT_CATEGORIES: &[(&str, &str)] = &[
    ("reactions", "Reactions"),
    ("laughing", "Laughing"),
    ("applause", "Applause"),
    ("shrug", "Shrug"),
    ("happy", "Happy"),
    ("sad", "Sad"),
    ("dancing", "Dancing"),
    ("thumbs up", "Thumbs up"),
    ("facepalm", "Facepalm"),
    ("cats", "Cats"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GifProvider {
    #[default]
    Tenor,
}

impl GifProvider {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Tenor => "tenor",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tenor => "Tenor",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifLane {
    #[default]
    Browse,
    Trending,
    Search,
    Favourites,
    Recents,
    Local,
}

impl GifLane {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Browse => "Browse",
            Self::Trending => "Trending",
            Self::Search => "Search",
            Self::Favourites => "Favourites",
            Self::Recents => "Recents",
            Self::Local => "Local",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GifEntry {
    pub id: String,
    pub provider: String,
    #[serde(alias = "desc")]
    pub title: String,
    #[serde(alias = "url")]
    pub share_url: String,
    pub page_url: String,
    #[serde(alias = "preview")]
    pub preview_url: String,
    #[serde(alias = "path")]
    pub local_path: Option<String>,
    #[serde(alias = "w")]
    pub width: u32,
    #[serde(alias = "h")]
    pub height: u32,
    pub slug: String,
    #[serde(default)]
    pub local: bool,
}

impl GifEntry {
    #[must_use]
    pub fn key(&self) -> &str {
        if !self.share_url.is_empty() {
            &self.share_url
        } else if let Some(path) = self.local_path.as_deref() {
            path
        } else {
            &self.preview_url
        }
    }

    #[must_use]
    pub fn is_local(&self) -> bool {
        self.local
            || self.provider == "local"
            || self.local_path.as_deref().is_some_and(|p| !p.is_empty())
    }

    #[must_use]
    pub fn share_domain(&self) -> &str {
        if self.is_local() {
            return "local file";
        }
        extract_host(&self.share_url).unwrap_or("invalid url")
    }

    #[must_use]
    pub fn provider_badge(&self) -> &'static str {
        match self.provider.as_str() {
            "tenor" => "TENOR",
            "local" => "LOCAL",
            _ if self.is_local() => "LOCAL",
            _ if self.share_url.contains("tenor") => "TENOR",
            _ => "GIF",
        }
    }

    #[must_use]
    pub fn aspect_ratio(&self) -> f32 {
        if self.width > 0 && self.height > 0 {
            (self.height as f32 / self.width as f32).clamp(0.42, 1.8)
        } else {
            0.72
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifCategory {
    pub term: String,
    pub label: String,
    pub preview_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifConfig {
    pub gif_dir: PathBuf,
    pub locale: String,
    pub content_filter: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawGifConfig {
    gif_dir: String,
    locale: String,
    content_filter: String,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub fn bwliss_gif_config_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path.join("bwliss").join("emoji-config.json"));
        }
    }
    Some(
        home_dir()?
            .join(".config")
            .join("bwliss")
            .join("emoji-config.json"),
    )
}

fn lucid_gif_config_path() -> Option<PathBuf> {
    Some(
        home_dir()?
            .join(".config")
            .join("quickshell")
            .join("lucidmoji")
            .join("config.json"),
    )
}

pub fn gif_cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path.join("bwliss").join("gif"));
        }
    }
    Some(home_dir()?.join(".cache").join("bwliss").join("gif"))
}

fn read_json_config(path: &Path) -> Option<RawGifConfig> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<RawGifConfig>(&text).ok()
}

fn system_locale() -> String {
    let raw = std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LANG").ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "en_US".to_owned());
    let base = raw.split('.').next().unwrap_or("en_US").trim();
    if base.is_empty() || base == "C" || base == "POSIX" {
        "en_US".to_owned()
    } else {
        base.replace('-', "_")
    }
}

impl GifConfig {
    #[must_use]
    pub fn load_default() -> Self {
        let bwliss_cfg = bwliss_gif_config_path().and_then(|p| read_json_config(&p));
        let lucid_cfg = lucid_gif_config_path().and_then(|p| read_json_config(&p));

        let pick = |env_name: &str, f: fn(&RawGifConfig) -> &str| -> String {
            if let Ok(val) = std::env::var(env_name) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_owned();
                }
            }
            if let Some(cfg) = &bwliss_cfg {
                let trimmed = f(cfg).trim();
                if !trimmed.is_empty() {
                    return trimmed.to_owned();
                }
            }
            if let Some(cfg) = &lucid_cfg {
                let trimmed = f(cfg).trim();
                if !trimmed.is_empty() {
                    return trimmed.to_owned();
                }
            }
            String::new()
        };

        let raw_dir = pick("BWLISS_GIF_DIR", |c| &c.gif_dir);
        let gif_dir = if !raw_dir.is_empty() {
            PathBuf::from(raw_dir)
        } else {
            home_dir()
                .map(|h| h.join("Pictures").join("GIFs"))
                .unwrap_or_else(|| PathBuf::from("Pictures/GIFs"))
        };
        let locale = bwliss_cfg
            .as_ref()
            .map(|c| c.locale.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(system_locale);
        let content_filter = bwliss_cfg
            .as_ref()
            .map(|c| c.content_filter.trim())
            .filter(|s| matches!(*s, "off" | "low" | "medium" | "high"))
            .unwrap_or("medium")
            .to_owned();

        Self {
            gif_dir,
            locale,
            content_filter,
        }
    }

    #[must_use]
    pub fn ddg_locale(&self) -> String {
        let lower = self.locale.to_ascii_lowercase();
        let mut parts = lower.split(['_', '-']);
        let lang = parts.next().unwrap_or("en");
        let region = parts.next().unwrap_or("us");
        if lang.is_empty() || region.is_empty() {
            "us-en".to_owned()
        } else {
            format!("{region}-{lang}")
        }
    }

    #[must_use]
    pub fn ddg_safesearch(&self) -> &'static str {
        match self.content_filter.as_str() {
            "off" => "-2",
            "low" => "-1",
            _ => "1",
        }
    }
}

#[must_use]
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push(hex_digit(byte >> 4));
                out.push(hex_digit(byte & 0x0f));
            }
        }
    }
    out
}

const fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

#[must_use]
pub fn extract_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_port = rest.split(['/', '?', '#']).next()?;
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

/// Validates that a URL is safe and useful to copy as a shareable/embeddable
/// GIF link: must be HTTPS, contain no whitespace/control chars, never point
/// at a JSON API endpoint, and never point at tiny preview thumbnails.
#[must_use]
pub fn is_valid_share_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with("https://")
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some(host) = extract_host(trimmed) else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "api.giphy.com" || host_lower.starts_with("api.") {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("/api/v1/")
        || lower.contains("/v2/search")
        || lower.contains("/v2/featured")
        || lower.contains("key=")
        || lower.contains("api_key=")
    {
        return false;
    }
    // Reject obvious thumbnail/nano assets when checking shareability.
    if lower.contains("tinygif")
        || lower.contains("nanogif")
        || lower.contains("microgif")
        || lower.contains("xsmall.gif")
        || lower.contains("/xs/")
    {
        return false;
    }
    true
}

fn is_valid_preview_url(url: &str) -> bool {
    let trimmed = url.trim();
    !trimmed.is_empty()
        && trimmed.starts_with("https://")
        && !trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn first_valid_share(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .copied()
        .find(|u| is_valid_share_url(u))
        .map(str::to_owned)
}

fn first_valid_preview(candidates: &[&str]) -> String {
    candidates
        .iter()
        .copied()
        .find(|u| is_valid_preview_url(u))
        .unwrap_or("")
        .to_owned()
}

fn str_at<'a>(val: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = val;
    for key in path {
        let Some(next) = cur.get(*key) else {
            return "";
        };
        cur = next;
    }
    cur.as_str().unwrap_or("")
}

#[must_use]
pub fn default_gif_categories() -> Vec<GifCategory> {
    DEFAULT_CATEGORIES
        .iter()
        .map(|(term, label)| GifCategory {
            term: (*term).to_owned(),
            label: (*label).to_owned(),
            preview_url: String::new(),
        })
        .collect()
}

#[must_use]
pub fn build_tenor_search_page_url(query: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in query.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "https://tenor.com/".to_owned()
    } else {
        format!("https://tenor.com/search/{}-gifs", url_encode(slug))
    }
}

#[must_use]
pub fn extract_tenor_store_cache(html: &str) -> Option<&str> {
    let marker = "id=\"store-cache\"";
    let start = html.find(marker)?;
    let after_marker = &html[start + marker.len()..];
    let gt = after_marker.find('>')?;
    let body = &after_marker[gt + 1..];
    let end = body.find("</script>")?;
    let json = body[..end].trim();
    (!json.is_empty()).then_some(json)
}

pub fn parse_tenor_store_cache_json(text: &str) -> Result<Vec<GifEntry>, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|_| "Tenor returned invalid data".to_owned())?;
    let list = root
        .get("gifs")
        .and_then(|g| g.get("featured"))
        .and_then(|f| f.get("results"))
        .and_then(Value::as_array)
        .or_else(|| {
            root.get("universal")
                .and_then(|u| u.get("search"))
                .and_then(Value::as_object)
                .and_then(|map| map.values().next())
                .and_then(|v| v.get("results"))
                .and_then(Value::as_array)
        })
        .or_else(|| {
            root.get("gifs")
                .and_then(|g| g.get("search"))
                .and_then(Value::as_object)
                .and_then(|map| map.values().next())
                .and_then(|v| v.get("results"))
                .and_then(Value::as_array)
        })
        .ok_or_else(|| "Tenor response missing results".to_owned())?;

    let mut out = Vec::with_capacity(list.len().min(MAX_GIF_RESULTS));
    for item in list {
        if out.len() >= MAX_GIF_RESULTS {
            break;
        }
        let item_url = str_at(item, &["itemurl"]);
        let root_url = str_at(item, &["url"]);
        let full_gif = str_at(item, &["media_formats", "gif", "url"]);
        let med_gif = str_at(item, &["media_formats", "mediumgif", "url"]);
        let tiny_gif = str_at(item, &["media_formats", "tinygif", "url"]);
        let nano_gif = str_at(item, &["media_formats", "nanogif", "url"]);

        let Some(share_url) = first_valid_share(&[full_gif, med_gif, item_url, root_url]) else {
            continue;
        };
        let page_url = first_valid_share(&[item_url, root_url]).unwrap_or_default();
        let preview_url = first_valid_preview(&[tiny_gif, nano_gif, med_gif, full_gif]);
        if preview_url.is_empty() {
            continue;
        }
        let dims = item
            .get("media_formats")
            .and_then(|m| m.get("tinygif").or_else(|| m.get("gif")))
            .and_then(|f| f.get("dims"))
            .and_then(Value::as_array);
        let (width, height) = dims
            .map(|arr| {
                (
                    arr.first().and_then(Value::as_u64).unwrap_or(0) as u32,
                    arr.get(1).and_then(Value::as_u64).unwrap_or(0) as u32,
                )
            })
            .unwrap_or((0, 0));
        let id = str_at(item, &["id"]).to_owned();
        let title = {
            let desc = str_at(item, &["content_description"]).trim();
            if !desc.is_empty() {
                desc.to_owned()
            } else {
                "Tenor GIF".to_owned()
            }
        };

        out.push(GifEntry {
            id: if id.is_empty() { share_url.clone() } else { id },
            provider: "tenor".to_owned(),
            title,
            share_url,
            page_url,
            preview_url,
            local_path: None,
            width,
            height,
            slug: String::new(),
            local: false,
        });
    }
    Ok(out)
}

#[must_use]
pub fn format_http_error(provider: GifProvider, status_code: u16) -> String {
    let name = provider.label();
    match status_code {
        0 => format!("No connection to {name} — check network and retry"),
        403 | 429 => format!("{name} rate limit reached (HTTP {status_code}) — wait and retry"),
        500..=599 => format!("{name} server error (HTTP {status_code}) — retry shortly"),
        other => format!("{name} returned HTTP {other} — try again"),
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[must_use]
pub fn preview_cache_path(url: &str) -> Option<PathBuf> {
    let dir = gif_cache_dir()?;
    Some(dir.join(format!("{:016x}.img", fnv1a_64(url.as_bytes()))))
}

pub fn prune_old_cache() {
    let Some(dir) = gif_cache_dir() else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("img") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if now
            .duration_since(modified)
            .is_ok_and(|d| d.as_secs() > CACHE_TTL_SECS)
        {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn scan_local_gifs(dir: &Path) -> Vec<GifEntry> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((cur, depth)) = stack.pop() {
        if out.len() >= MAX_LOCAL_GIFS {
            break;
        }
        let Ok(read) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in read.flatten() {
            if out.len() >= MAX_LOCAL_GIFS {
                break;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() && depth < 3 {
                stack.push((path, depth + 1));
            } else if meta.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
            {
                let path_str = path.to_string_lossy().into_owned();
                let title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "GIF".to_owned());
                let file_url = format!("file://{path_str}");
                out.push(GifEntry {
                    id: path_str.clone(),
                    provider: "local".to_owned(),
                    title,
                    share_url: String::new(),
                    page_url: String::new(),
                    preview_url: file_url,
                    local_path: Some(path_str),
                    width: 0,
                    height: 0,
                    slug: String::new(),
                    local: true,
                });
            }
        }
    }
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    out
}

pub enum GifEvent {
    ApiGifs {
        provider: GifProvider,
        lane: GifLane,
        generation: u64,
        query: String,
        result: Result<Vec<GifEntry>, String>,
    },
    ApiCategories {
        provider: GifProvider,
        generation: u64,
        result: Result<Vec<GifCategory>, String>,
    },
    LocalGifs {
        generation: u64,
        entries: Vec<GifEntry>,
    },
    PreviewDecoded {
        key: String,
        frames: Result<Vec<glint::icons::AnimationFrame>, String>,
    },
}

#[derive(Clone)]
pub struct DecodedPreview {
    pub frames: Arc<Vec<glint::icons::AnimationFrame>>,
    pub total_ms: u32,
}

impl DecodedPreview {
    #[must_use]
    pub fn frame_at(&self, elapsed_ms: u64, reduced_motion: bool) -> Arc<glint::icons::IconAsset> {
        if reduced_motion || self.frames.len() <= 1 || self.total_ms == 0 {
            return Arc::clone(&self.frames[0].asset);
        }
        let mut t = (elapsed_ms % u64::from(self.total_ms)) as u32;
        for frame in self.frames.iter() {
            if t < frame.delay_ms {
                return Arc::clone(&frame.asset);
            }
            t -= frame.delay_ms;
        }
        Arc::clone(&self.frames[0].asset)
    }
}

pub struct GifProviderState {
    pub provider: GifProvider,
    pub lane: GifLane,
    pub categories: Vec<GifCategory>,
    pub trending: Vec<GifEntry>,
    pub search_results: Vec<GifEntry>,
    pub loading: bool,
    pub categories_loaded: bool,
    pub trending_loaded: bool,
    pub error: Option<String>,
    pub last_query: String,
    pub selected: usize,
    pub hover: Option<usize>,
    pub scroll_offset: f32,
    pub generation: Arc<AtomicU64>,
    pub pending_search: Option<(String, Instant)>,
}

impl GifProviderState {
    #[must_use]
    pub fn new(provider: GifProvider) -> Self {
        Self {
            provider,
            lane: GifLane::Browse,
            categories: Vec::new(),
            trending: Vec::new(),
            search_results: Vec::new(),
            loading: false,
            categories_loaded: false,
            trending_loaded: false,
            error: None,
            last_query: String::new(),
            selected: 0,
            hover: None,
            scroll_offset: 0.0,
            generation: Arc::new(AtomicU64::new(0)),
            pending_search: None,
        }
    }

    pub fn next_gen(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn cancel_inflight(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.pending_search = None;
        self.loading = false;
    }

    pub fn active_entries<'a>(
        &'a self,
        favs: &'a [GifEntry],
        recents: &'a [GifEntry],
        locals: &'a [GifEntry],
    ) -> &'a [GifEntry] {
        match self.lane {
            GifLane::Trending => &self.trending,
            GifLane::Search => &self.search_results,
            GifLane::Favourites => favs,
            GifLane::Recents => recents,
            GifLane::Local => locals,
            GifLane::Browse => &[],
        }
    }
}

pub struct GifManager {
    pub config: GifConfig,
    pub ddg: GifProviderState,
    pub local_gifs: Vec<GifEntry>,
    pub local_loaded: bool,
    pub previews: HashMap<String, DecodedPreview>,
    pub preview_pending: HashSet<String>,
    pub preview_failed: HashSet<String>,
    pub local_gen: Arc<AtomicU64>,
    pub anim_epoch: Instant,
    tx: mpsc::Sender<GifEvent>,
    rx: Receiver<GifEvent>,
    cache_pruned: bool,
}

impl GifManager {
    #[must_use]
    pub fn load_default() -> Self {
        let (tx, rx) = mpsc::channel();
        let mut ddg = GifProviderState::new(GifProvider::Tenor);
        ddg.categories = default_gif_categories();
        ddg.categories_loaded = true;
        Self {
            config: GifConfig::load_default(),
            ddg,
            local_gifs: Vec::new(),
            local_loaded: false,
            previews: HashMap::new(),
            preview_pending: HashSet::new(),
            preview_failed: HashSet::new(),
            local_gen: Arc::new(AtomicU64::new(0)),
            anim_epoch: Instant::now(),
            tx,
            rx,
            cache_pruned: false,
        }
    }

    pub fn reload_config(&mut self) {
        self.config = GifConfig::load_default();
    }

    pub fn state(&self, _provider: GifProvider) -> &GifProviderState {
        &self.ddg
    }

    pub fn state_mut(&mut self, _provider: GifProvider) -> &mut GifProviderState {
        &mut self.ddg
    }

    pub fn ensure_loaded(&mut self, provider: GifProvider) {
        if !self.cache_pruned {
            self.cache_pruned = true;
            thread::Builder::new()
                .name("bwliss-gif-prune".to_owned())
                .spawn(prune_old_cache)
                .ok();
        }
        if !self.local_loaded {
            self.spawn_local_scan();
        }
        let need_trending = {
            let st = self.state(provider);
            !st.trending_loaded && !st.loading
        };
        if need_trending {
            self.spawn_trending(provider);
        }
    }

    pub fn spawn_local_scan(&mut self) {
        let dir = self.config.gif_dir.clone();
        let gen = self.local_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_ref = Arc::clone(&self.local_gen);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("bwliss-gif-local".to_owned())
            .spawn(move || {
                let entries = scan_local_gifs(&dir);
                if gen_ref.load(Ordering::SeqCst) == gen {
                    let _ = tx.send(GifEvent::LocalGifs {
                        generation: gen,
                        entries,
                    });
                }
            });
    }

    pub fn spawn_trending(&mut self, provider: GifProvider) {
        let st = self.state_mut(provider);
        st.loading = true;
        st.error = None;
        let gen = st.generation.load(Ordering::SeqCst);
        let gen_ref = Arc::clone(&st.generation);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("bwliss-gif-trend-tenor".to_owned())
            .spawn(move || {
                let result = tenor_fetch_gifs("https://tenor.com/");
                if gen_ref.load(Ordering::SeqCst) == gen {
                    let _ = tx.send(GifEvent::ApiGifs {
                        provider,
                        lane: GifLane::Trending,
                        generation: gen,
                        query: String::new(),
                        result,
                    });
                }
            });
    }

    pub fn schedule_search(&mut self, provider: GifProvider, query: String) {
        let trimmed = query.trim().to_owned();
        let st = self.state_mut(provider);
        if trimmed.is_empty() {
            st.cancel_inflight();
            st.lane = GifLane::Browse;
            st.last_query.clear();
            st.search_results.clear();
            st.error = None;
            st.selected = 0;
            st.scroll_offset = 0.0;
            return;
        }
        st.lane = GifLane::Search;
        st.last_query = trimmed.clone();
        st.error = None;
        st.selected = 0;
        st.hover = None;
        st.scroll_offset = 0.0;
        st.loading = true;
        st.pending_search = Some((trimmed, Instant::now() + Duration::from_millis(320)));
    }

    pub fn spawn_search_now(&mut self, provider: GifProvider, query: String) {
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let st = self.state_mut(provider);
        let gen = st.next_gen();
        st.pending_search = None;
        st.loading = true;
        st.error = None;
        st.last_query = trimmed.clone();
        st.lane = GifLane::Search;
        let gen_ref = Arc::clone(&st.generation);
        let tx = self.tx.clone();
        let url = build_tenor_search_page_url(&trimmed);
        let _ = thread::Builder::new()
            .name("bwliss-gif-search-tenor".to_owned())
            .spawn(move || {
                let result = tenor_fetch_gifs(&url);
                if gen_ref.load(Ordering::SeqCst) == gen {
                    let _ = tx.send(GifEvent::ApiGifs {
                        provider,
                        lane: GifLane::Search,
                        generation: gen,
                        query: trimmed,
                        result,
                    });
                }
            });
    }

    pub fn request_preview(&mut self, key: &str, local_path: Option<&str>) {
        if key.is_empty()
            || self.previews.contains_key(key)
            || self.preview_pending.contains(key)
            || self.preview_failed.contains(key)
            || self.preview_pending.len() >= 12
        {
            return;
        }
        self.preview_pending.insert(key.to_owned());
        let key_owned = key.to_owned();
        let local_owned = local_path.map(str::to_owned);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("bwliss-gif-preview".to_owned())
            .spawn(move || {
                let bytes_result = if let Some(path) = local_owned {
                    read_bounded_file(Path::new(&path), MAX_PREVIEW_BYTES)
                } else {
                    fetch_cached_preview(&key_owned)
                };
                let frames = bytes_result.and_then(|bytes| {
                    glint::icons::decode_animated_image(&bytes, PREVIEW_MAX_DIM, PREVIEW_MAX_FRAMES)
                });
                let _ = tx.send(GifEvent::PreviewDecoded {
                    key: key_owned,
                    frames,
                });
            });
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let mut dirty = false;
        for provider in [GifProvider::Tenor] {
            let due = self
                .state(provider)
                .pending_search
                .as_ref()
                .filter(|(_, at)| now >= *at)
                .map(|(q, _)| q.clone());
            if let Some(q) = due {
                self.spawn_search_now(provider, q);
                dirty = true;
            }
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                GifEvent::ApiGifs {
                    provider,
                    lane,
                    generation,
                    query,
                    result,
                } => {
                    let st = self.state_mut(provider);
                    if st.generation.load(Ordering::SeqCst) != generation {
                        continue;
                    }
                    st.loading = false;
                    match result {
                        Ok(entries) => {
                            st.error = None;
                            if lane == GifLane::Trending {
                                st.trending = entries;
                                st.trending_loaded = true;
                            } else if st.last_query == query {
                                st.search_results = entries;
                            }
                        }
                        Err(err) => {
                            st.error = Some(err);
                            if lane == GifLane::Trending {
                                st.trending_loaded = true;
                            }
                        }
                    }
                    dirty = true;
                }
                GifEvent::ApiCategories {
                    provider,
                    generation,
                    result,
                } => {
                    let st = self.state_mut(provider);
                    if st.generation.load(Ordering::SeqCst) != generation {
                        continue;
                    }
                    st.categories_loaded = true;
                    if let Ok(cats) = result {
                        st.categories = cats;
                        dirty = true;
                    }
                }
                GifEvent::LocalGifs {
                    generation,
                    entries,
                } => {
                    if self.local_gen.load(Ordering::SeqCst) == generation {
                        self.local_gifs = entries;
                        self.local_loaded = true;
                        dirty = true;
                    }
                }
                GifEvent::PreviewDecoded { key, frames } => {
                    self.preview_pending.remove(&key);
                    match frames {
                        Ok(list) if !list.is_empty() => {
                            let total_ms = list.iter().map(|f| f.delay_ms).sum();
                            self.previews.insert(
                                key,
                                DecodedPreview {
                                    frames: Arc::new(list),
                                    total_ms,
                                },
                            );
                        }
                        _ => {
                            self.preview_failed.insert(key);
                        }
                    }
                    dirty = true;
                }
            }
        }
        dirty
    }

    #[must_use]
    pub fn has_animating_previews(&self) -> bool {
        self.previews.values().any(|p| p.frames.len() > 1)
    }
}

fn read_bounded_file(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max {
        return Err("GIF file missing or too large".to_owned());
    }
    fs::read(path).map_err(|e| e.to_string())
}

fn fetch_cached_preview(url: &str) -> Result<Vec<u8>, String> {
    if !is_valid_preview_url(url) {
        return Err("invalid preview URL".to_owned());
    }
    if let Some(cache_path) = preview_cache_path(url) {
        if let Ok(bytes) = read_bounded_file(&cache_path, MAX_PREVIEW_BYTES) {
            if !bytes.is_empty() {
                return Ok(bytes);
            }
        }
        let tmp = cache_path.with_extension(format!("img.tmp.{}", std::process::id()));
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let ok = Command::new("curl")
            .args([
                "-sfL",
                "--max-time",
                "12",
                "--max-filesize",
                &MAX_PREVIEW_BYTES.to_string(),
                "-o",
                &tmp.to_string_lossy(),
                url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            if let Ok(bytes) = read_bounded_file(&tmp, MAX_PREVIEW_BYTES) {
                let _ = fs::rename(&tmp, &cache_path);
                return Ok(bytes);
            }
        }
        let _ = fs::remove_file(&tmp);
        return Err("preview download failed".to_owned());
    }
    Err("preview cache unavailable".to_owned())
}

fn tenor_fetch_gifs(url: &str) -> Result<Vec<GifEntry>, String> {
    let (code, html) = curl_get(url, Some("https://tenor.com/"))?;
    if code != 200 {
        return Err(format_http_error(GifProvider::Tenor, code));
    }
    let json = extract_tenor_store_cache(&html)
        .ok_or_else(|| "Tenor page did not contain GIF data — retry shortly".to_owned())?;
    parse_tenor_store_cache_json(json)
}

fn curl_get(url: &str, referer: Option<&str>) -> Result<(u16, String), String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sL", "--max-time", "15", "-A", TENOR_USER_AGENT]);
    if let Some(r) = referer {
        cmd.args(["-e", r]);
    }
    let output = cmd
        .args(["-w", "\n%{http_code}", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "curl is not installed".to_owned())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let Some(cut) = text.rfind('\n') else {
        return Ok((0, String::new()));
    };
    let code = text[cut + 1..].trim().parse::<u16>().unwrap_or(0);
    let body = text[..cut].to_owned();
    Ok((code, body))
}

pub fn copy_gif_to_clipboard(entry: &GifEntry) -> Result<String, String> {
    if entry.is_local() {
        let path = entry
            .local_path
            .as_deref()
            .ok_or_else(|| "local GIF path missing".to_owned())?;
        let data = read_bounded_file(Path::new(path), 32 * 1024 * 1024)?;
        let mut child = Command::new("wl-copy")
            .args(["--type", "image/gif"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("wl-copy unavailable: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(&data).map_err(|e| e.to_string())?;
        }
        return Ok("GIF copied".to_owned());
    }
    let url = entry.share_url.trim();
    if !is_valid_share_url(url) {
        return Err("Refusing to copy invalid or thumbnail URL".to_owned());
    }
    let mut child = Command::new("wl-copy")
        .args(["--", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy unavailable: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(url.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok("Link copied".to_owned())
}

pub fn push_recent_gif(list: &mut Vec<GifEntry>, entry: GifEntry) {
    let key = entry.key().to_owned();
    if key.is_empty() {
        return;
    }
    list.retain(|item| item.key() != key);
    list.insert(0, entry);
    list.truncate(MAX_RECENT_GIFS);
}

pub fn toggle_fav_gif(list: &mut Vec<GifEntry>, entry: &GifEntry) -> bool {
    let key = entry.key();
    if key.is_empty() {
        return false;
    }
    if let Some(pos) = list.iter().position(|item| item.key() == key) {
        list.remove(pos);
        false
    } else {
        list.insert(0, entry.clone());
        true
    }
}

pub fn is_fav_gif(list: &[GifEntry], entry: &GifEntry) -> bool {
    let key = entry.key();
    !key.is_empty() && list.iter().any(|item| item.key() == key)
}

#[allow(dead_code)]
fn _assert_io_error(_: io::Error) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tenor_search_url_and_extracts_store_cache() {
        assert_eq!(
            build_tenor_search_page_url("Cat Jam!"),
            "https://tenor.com/search/cat-jam-gifs"
        );
        assert_eq!(build_tenor_search_page_url("   "), "https://tenor.com/");
        let html = r#"<html><script id="store-cache" type="application/json">{"gifs":{}}</script></html>"#;
        assert_eq!(extract_tenor_store_cache(html), Some(r#"{"gifs":{}}"#));
        assert_eq!(extract_tenor_store_cache("<html></html>"), None);
    }

    #[test]
    fn parses_tenor_store_cache_featured_and_search_results() {
        let featured = r#"{
            "gifs": {
                "featured": {
                    "results": [
                        {
                            "id": "11665503269781078884",
                            "content_description": "Snoopy lights",
                            "itemurl": "https://tenor.com/view/snoopy-11665503269781078884",
                            "media_formats": {
                                "gif": { "url": "https://media1.tenor.com/m/oeQxatl1g2QAAAAC/snoopy.gif", "dims": [498, 498] },
                                "tinygif": { "url": "https://media.tenor.com/oeQxatl1g2QAAAAM/snoopy.gif", "dims": [220, 220] }
                            }
                        }
                    ]
                }
            }
        }"#;
        let items = parse_tenor_store_cache_json(featured).expect("parse featured");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].provider, "tenor");
        assert_eq!(items[0].provider_badge(), "TENOR");
        assert_eq!(items[0].title, "Snoopy lights");
        assert_eq!(
            items[0].share_url,
            "https://media1.tenor.com/m/oeQxatl1g2QAAAAC/snoopy.gif"
        );
        assert_eq!(
            items[0].preview_url,
            "https://media.tenor.com/oeQxatl1g2QAAAAM/snoopy.gif"
        );
        assert_eq!(items[0].width, 220);
        assert_eq!(items[0].height, 220);

        let search = r#"{
            "gifs": {
                "search": {
                    "cat-low-all": {
                        "results": [
                            {
                                "id": "42",
                                "content_description": "Cat dance",
                                "itemurl": "https://tenor.com/view/cat-dance-42",
                                "media_formats": {
                                    "gif": { "url": "https://media1.tenor.com/m/abc/cat.gif", "dims": [320, 240] },
                                    "tinygif": { "url": "https://media.tenor.com/abc/cat-sm.gif", "dims": [220, 165] }
                                }
                            }
                        ]
                    }
                }
            }
        }"#;
        let search_items = parse_tenor_store_cache_json(search).expect("parse search");
        assert_eq!(search_items.len(), 1);
        assert_eq!(search_items[0].title, "Cat dance");
    }

    #[test]
    fn encodes_urls_and_classifies_http_errors() {
        assert_eq!(url_encode("happy cat & dog!"), "happy%20cat%20%26%20dog%21");
        assert!(format_http_error(GifProvider::Tenor, 429).contains("rate limit"));
        assert!(format_http_error(GifProvider::Tenor, 403).contains("rate limit"));
        assert!(format_http_error(GifProvider::Tenor, 0).contains("No connection"));
    }

    #[test]
    fn cancels_stale_search_generation_on_new_query() {
        let mut st = GifProviderState::new(GifProvider::Tenor);
        let g1 = st.next_gen();
        let g2 = st.next_gen();
        assert!(g2 > g1);
        st.cancel_inflight();
        assert!(st.generation.load(Ordering::SeqCst) > g2);
        assert!(!st.loading);
    }

    #[test]
    fn fav_and_recent_gif_helpers_dedupe_and_cap() {
        let mk = |i: usize| GifEntry {
            id: format!("{i}"),
            provider: "tenor".into(),
            title: format!("GIF {i}"),
            share_url: format!("https://media.tenor.com/g-{i}.gif"),
            page_url: format!("https://tenor.com/view/g-{i}"),
            preview_url: format!("https://media.tenor.com/g-{i}.gif"),
            ..Default::default()
        };
        let mut recents = Vec::new();
        for i in 0..60 {
            push_recent_gif(&mut recents, mk(i));
        }
        assert_eq!(recents.len(), MAX_RECENT_GIFS);
        assert_eq!(recents[0].id, "59");
        push_recent_gif(&mut recents, mk(50));
        assert_eq!(recents[0].id, "50");

        let mut favs = Vec::new();
        let g = mk(1);
        assert!(toggle_fav_gif(&mut favs, &g));
        assert!(is_fav_gif(&favs, &g));
        assert!(!toggle_fav_gif(&mut favs, &g));
        assert!(!is_fav_gif(&favs, &g));
    }
}
