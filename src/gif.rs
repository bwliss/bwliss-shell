// SPDX-License-Identifier: LicenseRef-Unknown
//! GIF picker providers (Tenor & Klipy), URL verification, caching and async fetching.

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

pub const TENOR_SHUTDOWN_NOTE: &str =
    "Tenor API v2 shut down June 30, 2026 — use Klipy or Local GIFs.";
pub const KLIPY_SETUP_HINT: &str =
    "Key from klipy.com (100 req/hr test) → KLIPY_API_KEY or \"klipyKey\"";
pub const TENOR_SETUP_HINT: &str = "Legacy key: TENOR_API_KEY or \"tenorKey\" in emoji-config.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GifProvider {
    Tenor,
    Klipy,
}

impl GifProvider {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Tenor => "tenor",
            Self::Klipy => "klipy",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tenor => "Tenor",
            Self::Klipy => "Klipy",
        }
    }

    #[must_use]
    pub const fn key_env_var(self) -> &'static str {
        match self {
            Self::Tenor => "TENOR_API_KEY",
            Self::Klipy => "KLIPY_API_KEY",
        }
    }

    #[must_use]
    pub const fn config_key_name(self) -> &'static str {
        match self {
            Self::Tenor => "tenorKey",
            Self::Klipy => "klipyKey",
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
            "klipy" => "KLIPY",
            "tenor" => "TENOR",
            "local" => "LOCAL",
            _ if self.is_local() => "LOCAL",
            _ if self.share_url.contains("klipy") => "KLIPY",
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
    pub klipy_key: String,
    pub tenor_key: String,
    pub gif_dir: PathBuf,
    pub customer_id: String,
    pub locale: String,
    pub content_filter: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawGifConfig {
    klipy_key: String,
    tenor_key: String,
    gif_dir: String,
    customer_id: String,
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

        let klipy_key = pick("KLIPY_API_KEY", |c| &c.klipy_key);
        let tenor_key = pick("TENOR_API_KEY", |c| &c.tenor_key);
        let raw_dir = pick("BWLISS_GIF_DIR", |c| &c.gif_dir);
        let gif_dir = if !raw_dir.is_empty() {
            PathBuf::from(raw_dir)
        } else {
            home_dir()
                .map(|h| h.join("Pictures").join("GIFs"))
                .unwrap_or_else(|| PathBuf::from("Pictures/GIFs"))
        };
        let customer_id = bwliss_cfg
            .as_ref()
            .map(|c| c.customer_id.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("bwliss-desktop")
            .to_owned();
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
            klipy_key,
            tenor_key,
            gif_dir,
            customer_id,
            locale,
            content_filter,
        }
    }

    #[must_use]
    pub fn key_for(&self, provider: GifProvider) -> &str {
        match provider {
            GifProvider::Tenor => &self.tenor_key,
            GifProvider::Klipy => &self.klipy_key,
        }
    }

    #[must_use]
    pub fn has_key(&self, provider: GifProvider) -> bool {
        !self.key_for(provider).trim().is_empty()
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
    if host_lower == "api.klipy.com"
        || host_lower == "tenor.googleapis.com"
        || host_lower == "api.giphy.com"
        || host_lower.starts_with("api.")
    {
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

fn u32_at(val: &Value, path: &[&str]) -> u32 {
    let mut cur = val;
    for key in path {
        let Some(next) = cur.get(*key) else {
            return 0;
        };
        cur = next;
    }
    cur.as_u64()
        .or_else(|| cur.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0) as u32
}

#[must_use]
pub fn build_klipy_url(cfg: &GifConfig, kind: &str, query: &str, page: u32) -> String {
    let key = url_encode(&cfg.klipy_key);
    let locale = url_encode(&cfg.locale);
    let filter = url_encode(&cfg.content_filter);
    let cid = url_encode(&cfg.customer_id);
    let page = page.max(1);
    match kind {
        "categories" => {
            format!("https://api.klipy.com/api/v1/{key}/gifs/categories?locale={locale}")
        }
        "trending" => format!(
            "https://api.klipy.com/api/v1/{key}/gifs/trending?page={page}&per_page={MAX_GIF_RESULTS}&customer_id={cid}&locale={locale}&content_filter={filter}"
        ),
        _ => format!(
            "https://api.klipy.com/api/v1/{key}/gifs/search?page={page}&per_page={MAX_GIF_RESULTS}&q={}&customer_id={cid}&locale={locale}&content_filter={filter}",
            url_encode(query)
        ),
    }
}

#[must_use]
pub fn build_klipy_share_url(cfg: &GifConfig, slug: &str) -> Option<String> {
    if cfg.klipy_key.trim().is_empty() || slug.trim().is_empty() {
        return None;
    }
    Some(format!(
        "https://api.klipy.com/api/v1/{}/gifs/share/{}",
        url_encode(&cfg.klipy_key),
        url_encode(slug)
    ))
}

#[must_use]
pub fn build_tenor_url(cfg: &GifConfig, kind: &str, query: &str) -> String {
    let key = url_encode(&cfg.tenor_key);
    let locale = url_encode(&cfg.locale);
    let filter = url_encode(&cfg.content_filter);
    match kind {
        "categories" => format!(
            "https://tenor.googleapis.com/v2/categories?key={key}&client_key=bwliss&locale={locale}&type=featured&contentfilter={filter}"
        ),
        "trending" => format!(
            "https://tenor.googleapis.com/v2/featured?key={key}&client_key=bwliss&locale={locale}&limit={MAX_GIF_RESULTS}&media_filter=tinygif,mediumgif,gif&contentfilter={filter}"
        ),
        _ => format!(
            "https://tenor.googleapis.com/v2/search?key={key}&client_key=bwliss&locale={locale}&q={}&limit={MAX_GIF_RESULTS}&media_filter=tinygif,mediumgif,gif&contentfilter={filter}",
            url_encode(query)
        ),
    }
}

pub fn parse_klipy_gifs_json(text: &str) -> Result<Vec<GifEntry>, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|_| "Klipy returned invalid JSON".to_owned())?;
    let list = root
        .get("data")
        .and_then(|d| d.get("data"))
        .and_then(Value::as_array)
        .or_else(|| root.get("data").and_then(Value::as_array))
        .ok_or_else(|| "Klipy response missing GIF list".to_owned())?;

    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let slug = str_at(item, &["slug"]).to_owned();
        let raw_page = str_at(item, &["url"]);
        let derived_page = if !slug.is_empty() {
            format!("https://klipy.com/gifs/{slug}")
        } else {
            String::new()
        };
        let page_url = if is_valid_share_url(raw_page) {
            raw_page.to_owned()
        } else if is_valid_share_url(&derived_page) {
            derived_page
        } else {
            String::new()
        };

        let hd_gif = str_at(item, &["file", "hd", "gif", "url"]);
        let md_gif = str_at(item, &["file", "md", "gif", "url"]);
        let sm_gif = str_at(item, &["file", "sm", "gif", "url"]);
        let xs_gif = str_at(item, &["file", "xs", "gif", "url"]);
        let hd_webp = str_at(item, &["file", "hd", "webp", "url"]);

        // Prefer direct HD GIF asset for inline chat/Discord embedding, falling
        // back to MD GIF or canonical https://klipy.com/gifs/<slug> page link.
        let Some(share_url) = first_valid_share(&[hd_gif, md_gif, &page_url, hd_webp]) else {
            continue;
        };
        let preview_url = first_valid_preview(&[sm_gif, md_gif, xs_gif, hd_gif]);
        if preview_url.is_empty() {
            continue;
        }
        let (width, height) = {
            let sm_w = u32_at(item, &["file", "sm", "gif", "width"]);
            let sm_h = u32_at(item, &["file", "sm", "gif", "height"]);
            if sm_w > 0 && sm_h > 0 {
                (sm_w, sm_h)
            } else {
                let md_w = u32_at(item, &["file", "md", "gif", "width"]);
                let md_h = u32_at(item, &["file", "md", "gif", "height"]);
                if md_w > 0 && md_h > 0 {
                    (md_w, md_h)
                } else {
                    (
                        u32_at(item, &["file", "hd", "gif", "width"]),
                        u32_at(item, &["file", "hd", "gif", "height"]),
                    )
                }
            }
        };
        let id = item
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| share_url.clone());
        let title = {
            let t = str_at(item, &["title"]).trim();
            if !t.is_empty() {
                t.to_owned()
            } else if !slug.is_empty() {
                slug.replace('-', " ")
            } else {
                "Klipy GIF".to_owned()
            }
        };

        out.push(GifEntry {
            id,
            provider: "klipy".to_owned(),
            title,
            share_url,
            page_url,
            preview_url,
            local_path: None,
            width,
            height,
            slug,
            local: false,
        });
    }
    Ok(out)
}

pub fn parse_klipy_categories_json(text: &str) -> Result<Vec<GifCategory>, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|_| "Klipy returned invalid JSON".to_owned())?;
    let list = root
        .get("data")
        .and_then(|d| d.get("categories"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Klipy response missing categories".to_owned())?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let term = {
            let q = str_at(item, &["query"]).trim();
            if !q.is_empty() {
                q
            } else {
                str_at(item, &["category"]).trim()
            }
        };
        let label = {
            let c = str_at(item, &["category"]).trim();
            if !c.is_empty() {
                c
            } else {
                term
            }
        };
        if term.is_empty() {
            continue;
        }
        let preview_url = first_valid_preview(&[str_at(item, &["preview_url"])]);
        out.push(GifCategory {
            term: term.to_owned(),
            label: label.to_owned(),
            preview_url,
        });
    }
    Ok(out)
}

pub fn parse_tenor_gifs_json(text: &str) -> Result<Vec<GifEntry>, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|_| "Tenor returned invalid JSON".to_owned())?;
    let list = root
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "Tenor response missing results".to_owned())?;

    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let item_url = str_at(item, &["itemurl"]);
        let root_url = str_at(item, &["url"]);
        let full_gif = str_at(item, &["media_formats", "gif", "url"]);
        let med_gif = str_at(item, &["media_formats", "mediumgif", "url"]);
        let tiny_gif = str_at(item, &["media_formats", "tinygif", "url"]);
        let nano_gif = str_at(item, &["media_formats", "nanogif", "url"]);

        // Prefer direct full/medium GIF URL for inline embedding; fall back to
        // canonical https://tenor.com/view/... page link (never tinygif/API URL).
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

pub fn parse_tenor_categories_json(text: &str) -> Result<Vec<GifCategory>, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|_| "Tenor returned invalid JSON".to_owned())?;
    let list = root
        .get("tags")
        .and_then(Value::as_array)
        .ok_or_else(|| "Tenor response missing tags".to_owned())?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let term = str_at(item, &["searchterm"]).trim();
        let raw_name = str_at(item, &["name"]).trim().trim_start_matches('#');
        let chosen = if !term.is_empty() { term } else { raw_name };
        if chosen.is_empty() {
            continue;
        }
        let preview_url = first_valid_preview(&[str_at(item, &["image"])]);
        out.push(GifCategory {
            term: chosen.to_owned(),
            label: if !raw_name.is_empty() {
                raw_name.to_owned()
            } else {
                chosen.to_owned()
            },
            preview_url,
        });
    }
    Ok(out)
}

#[must_use]
pub fn format_http_error(provider: GifProvider, status_code: u16) -> String {
    let name = provider.label();
    match status_code {
        0 => format!("No connection to {name} — check network and retry"),
        401 | 403 => format!("{name} rejected API key (HTTP {status_code}) — check your key"),
        404 | 410 if provider == GifProvider::Tenor => {
            format!("Tenor API v2 is shut down (HTTP {status_code}) — sunset June 30, 2026")
        }
        429 => format!("{name} rate limit reached (HTTP 429) — wait and retry"),
        500..=599 => format!("{name} server error (HTTP {status_code}) — retry shortly"),
        other => format!("{name} returned HTTP {other} — check key or try again"),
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
    pub tenor: GifProviderState,
    pub klipy: GifProviderState,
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
        Self {
            config: GifConfig::load_default(),
            tenor: GifProviderState::new(GifProvider::Tenor),
            klipy: GifProviderState::new(GifProvider::Klipy),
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

    pub fn state(&self, provider: GifProvider) -> &GifProviderState {
        match provider {
            GifProvider::Tenor => &self.tenor,
            GifProvider::Klipy => &self.klipy,
        }
    }

    pub fn state_mut(&mut self, provider: GifProvider) -> &mut GifProviderState {
        match provider {
            GifProvider::Tenor => &mut self.tenor,
            GifProvider::Klipy => &mut self.klipy,
        }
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
        if !self.config.has_key(provider) {
            return;
        }
        let (need_cats, need_trending) = {
            let st = self.state(provider);
            (
                !st.categories_loaded && !st.loading,
                !st.trending_loaded && !st.loading,
            )
        };
        if need_cats {
            self.spawn_categories(provider);
        }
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

    pub fn spawn_categories(&mut self, provider: GifProvider) {
        if !self.config.has_key(provider) {
            return;
        }
        let url = match provider {
            GifProvider::Klipy => build_klipy_url(&self.config, "categories", "", 1),
            GifProvider::Tenor => build_tenor_url(&self.config, "categories", ""),
        };
        let gen = self.state(provider).generation.load(Ordering::SeqCst);
        let gen_ref = Arc::clone(&self.state(provider).generation);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name(format!("bwliss-gif-cats-{}", provider.id()))
            .spawn(move || {
                let result = curl_get(&url).and_then(|(code, body)| {
                    if code == 200 {
                        match provider {
                            GifProvider::Klipy => parse_klipy_categories_json(&body),
                            GifProvider::Tenor => parse_tenor_categories_json(&body),
                        }
                    } else {
                        Err(format_http_error(provider, code))
                    }
                });
                if gen_ref.load(Ordering::SeqCst) == gen {
                    let _ = tx.send(GifEvent::ApiCategories {
                        provider,
                        generation: gen,
                        result,
                    });
                }
            });
    }

    pub fn spawn_trending(&mut self, provider: GifProvider) {
        if !self.config.has_key(provider) {
            return;
        }
        let url = match provider {
            GifProvider::Klipy => build_klipy_url(&self.config, "trending", "", 1),
            GifProvider::Tenor => build_tenor_url(&self.config, "trending", ""),
        };
        let st = self.state_mut(provider);
        st.loading = true;
        st.error = None;
        let gen = st.generation.load(Ordering::SeqCst);
        let gen_ref = Arc::clone(&st.generation);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name(format!("bwliss-gif-trend-{}", provider.id()))
            .spawn(move || {
                let result = curl_get(&url).and_then(|(code, body)| {
                    if code == 200 {
                        match provider {
                            GifProvider::Klipy => parse_klipy_gifs_json(&body),
                            GifProvider::Tenor => parse_tenor_gifs_json(&body),
                        }
                    } else {
                        Err(format_http_error(provider, code))
                    }
                });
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
        let has_key = self.config.has_key(provider);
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
        if !has_key {
            st.pending_search = None;
            st.loading = false;
            return;
        }
        st.loading = true;
        st.pending_search = Some((trimmed, Instant::now() + Duration::from_millis(320)));
    }

    pub fn spawn_search_now(&mut self, provider: GifProvider, query: String) {
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() || !self.config.has_key(provider) {
            return;
        }
        let url = match provider {
            GifProvider::Klipy => build_klipy_url(&self.config, "search", &trimmed, 1),
            GifProvider::Tenor => build_tenor_url(&self.config, "search", &trimmed),
        };
        let st = self.state_mut(provider);
        let gen = st.next_gen();
        st.pending_search = None;
        st.loading = true;
        st.error = None;
        st.last_query = trimmed.clone();
        st.lane = GifLane::Search;
        let gen_ref = Arc::clone(&st.generation);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name(format!("bwliss-gif-search-{}", provider.id()))
            .spawn(move || {
                let result = curl_get(&url).and_then(|(code, body)| {
                    if code == 200 {
                        match provider {
                            GifProvider::Klipy => parse_klipy_gifs_json(&body),
                            GifProvider::Tenor => parse_tenor_gifs_json(&body),
                        }
                    } else {
                        Err(format_http_error(provider, code))
                    }
                });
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

    pub fn fire_klipy_share_analytics(&self, slug: &str) {
        let Some(url) = build_klipy_share_url(&self.config, slug) else {
            return;
        };
        let _ = thread::Builder::new()
            .name("bwliss-gif-share".to_owned())
            .spawn(move || {
                let _ = Command::new("curl")
                    .args(["-s", "--max-time", "5", "-X", "POST", &url])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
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
        for provider in [GifProvider::Tenor, GifProvider::Klipy] {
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

fn curl_get(url: &str) -> Result<(u16, String), String> {
    let output = Command::new("curl")
        .args(["-sL", "--max-time", "15", "-w", "\n%{http_code}", url])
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
    fn parses_klipy_gifs_and_selects_shareable_hd_url_not_thumbnail() {
        let json = r#"{
            "result": true,
            "data": {
                "current_page": 1,
                "per_page": 24,
                "has_next": true,
                "data": [
                    {
                        "id": 8041071659142944,
                        "slug": "hello-hi-662",
                        "title": "Hello Wave",
                        "url": "https://klipy.com/gifs/hello-hi-662",
                        "file": {
                            "hd": { "gif": { "url": "https://static.klipy.com/ii/abc/hello-hd.gif", "width": 498, "height": 320 } },
                            "sm": { "gif": { "url": "https://static.klipy.com/ii/abc/hello-sm.gif", "width": 220, "height": 141 } },
                            "xs": { "gif": { "url": "https://static.klipy.com/ii/abc/xsmall.gif", "width": 100, "height": 64 } }
                        }
                    }
                ]
            }
        }"#;
        let items = parse_klipy_gifs_json(json).expect("parse klipy");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].provider, "klipy");
        assert_eq!(
            items[0].share_url,
            "https://static.klipy.com/ii/abc/hello-hd.gif"
        );
        assert_eq!(items[0].page_url, "https://klipy.com/gifs/hello-hi-662");
        assert_eq!(
            items[0].preview_url,
            "https://static.klipy.com/ii/abc/hello-sm.gif"
        );
        assert_eq!(items[0].share_domain(), "static.klipy.com");
        assert!(is_valid_share_url(&items[0].share_url));
    }

    #[test]
    fn klipy_falls_back_to_canonical_page_url_when_hd_missing() {
        let json = r#"{
            "result": true,
            "data": {
                "data": [
                    {
                        "id": "42",
                        "slug": "cat-vibe-42",
                        "title": "Cat Vibe",
                        "file": {
                            "xs": { "gif": { "url": "https://static.klipy.com/ii/abc/xsmall.gif", "width": 100, "height": 100 } }
                        }
                    }
                ]
            }
        }"#;
        let items = parse_klipy_gifs_json(json).expect("parse klipy fallback");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].share_url, "https://klipy.com/gifs/cat-vibe-42");
        assert_ne!(items[0].share_url, items[0].preview_url);
    }

    #[test]
    fn parses_tenor_gifs_and_rejects_tinygif_as_share_url() {
        let json = r#"{
            "results": [
                {
                    "id": "18362005",
                    "content_description": "Riding GIF",
                    "itemurl": "https://tenor.com/view/riding-gif-18362005",
                    "url": "https://tenor.com/bpcXx.gif",
                    "media_formats": {
                        "gif": { "url": "https://media.tenor.com/abcAAAAC/riding.gif", "dims": [498, 373] },
                        "tinygif": { "url": "https://media.tenor.com/abcAAAAD/tinygif.gif", "dims": [220, 165] }
                    }
                }
            ]
        }"#;
        let items = parse_tenor_gifs_json(json).expect("parse tenor");
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].share_url,
            "https://media.tenor.com/abcAAAAC/riding.gif"
        );
        assert_eq!(
            items[0].page_url,
            "https://tenor.com/view/riding-gif-18362005"
        );
        assert_eq!(
            items[0].preview_url,
            "https://media.tenor.com/abcAAAAD/tinygif.gif"
        );
        assert!(!is_valid_share_url(
            "https://media.tenor.com/abcAAAAD/tinygif.gif"
        ));
        assert!(!is_valid_share_url(
            "https://tenor.googleapis.com/v2/search?q=cat&key=abc"
        ));
        assert!(!is_valid_share_url(
            "https://api.klipy.com/api/v1/secret/gifs/search?q=cat"
        ));
        assert!(!is_valid_share_url("http://insecure.example/a.gif"));
    }

    #[test]
    fn encodes_urls_and_classifies_http_errors() {
        assert_eq!(url_encode("happy cat & dog!"), "happy%20cat%20%26%20dog%21");
        assert!(format_http_error(GifProvider::Tenor, 410).contains("shut down"));
        assert!(format_http_error(GifProvider::Klipy, 429).contains("rate limit"));
        assert!(format_http_error(GifProvider::Klipy, 401).contains("API key"));
        assert!(format_http_error(GifProvider::Klipy, 0).contains("No connection"));
    }

    #[test]
    fn cancels_stale_search_generation_on_new_query() {
        let mut st = GifProviderState::new(GifProvider::Klipy);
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
            provider: "klipy".into(),
            title: format!("GIF {i}"),
            share_url: format!("https://klipy.com/gifs/g-{i}"),
            page_url: format!("https://klipy.com/gifs/g-{i}"),
            preview_url: format!("https://static.klipy.com/ii/g-{i}.gif"),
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
