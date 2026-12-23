// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher usage, hidden apps and clipboard/emoji data loading.

use super::*;

/// Launch counts and recent application order, persisted by the frontend.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LauncherUsage {
    /// Lower-cased application id (or Lucid's lower-cased app name) -> launches.
    pub counts: HashMap<String, u32>,
    /// Same keys, most recently launched first.
    pub recent: Vec<String>,
}

impl LauncherUsage {
    #[must_use]
    pub fn load_default() -> io::Result<Self> {
        let Some(path) = default_usage_path() else {
            return Ok(Self::default());
        };
        if path.is_file() {
            return Self::load_from(&path);
        }
        // A Lucid install keeps its counts beside the dock; honour them on the
        // first run so frequent apps stay frequent after moving to Bwliss.
        if let Some(lucid) = lucid_usage_path() {
            if lucid.is_file() {
                return Self::load_from(&lucid);
            }
        }
        Ok(Self::default())
    }

    pub fn load_from(path: &Path) -> io::Result<Self> {
        let bytes = match read_bounded(path, MAX_USAGE_BYTES)? {
            Some(bytes) => bytes,
            None => return Ok(Self::default()),
        };
        let mut usage: Self = serde_json::from_slice(&bytes)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        usage.recent.truncate(64);
        Ok(usage)
    }

    pub fn save_default(&self) -> io::Result<()> {
        let Some(path) = default_usage_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "usage path has no parent"))?;
        fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec(self)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        if bytes.len() as u64 > MAX_USAGE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "launcher usage is too large to save",
            ));
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, path)
    }

    #[must_use]
    pub fn count_for(&self, entry: &DesktopEntry) -> u32 {
        let id = entry_key(entry);
        let name = entry.name.to_ascii_lowercase();
        self.counts
            .get(&id)
            .copied()
            .or_else(|| self.counts.get(&name).copied())
            .unwrap_or(0)
    }

    pub fn record(&mut self, entry: &DesktopEntry) {
        let key = entry_key(entry);
        let name_key = entry.name.to_ascii_lowercase();
        // Fold a Lucid name-keyed count into the stable desktop-id key once.
        if key != name_key {
            if let Some(legacy) = self.counts.remove(&name_key) {
                *self.counts.entry(key.clone()).or_default() += legacy;
            }
        }
        *self.counts.entry(key.clone()).or_default() += 1;
        self.recent.retain(|candidate| candidate != &key && candidate != &name_key);
        self.recent.insert(0, key);
        self.recent.truncate(MAX_RECENT_STORED);
    }

    pub fn key_matches(&self, entry: &DesktopEntry, key: &str) -> bool {
        entry_key(entry) == *key || entry.name.to_ascii_lowercase() == *key
    }
}

/// Parse Lucid's comma-separated `launcherHiddenApps` list into normalized
/// desktop-id bases.
#[must_use]
pub fn parse_hidden_apps_csv(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let token = normalize_desktop_base(part.trim());
        if !token.is_empty() && !out.contains(&token) {
            out.push(token);
        }
    }
    out
}

/// Desktop-entry base id (`org.example.App.desktop` -> `org.example.app`).
#[must_use]
pub fn normalize_desktop_base(id: &str) -> String {
    let lower = id.trim().to_ascii_lowercase();
    lower.strip_suffix(".desktop").unwrap_or(&lower).to_owned()
}

/// Read one key from Lucid's `lucidprefs/prefs.json` without modifying it.
/// Returns `None` when HOME is unavailable, the file is absent/oversized, or
/// the JSON is malformed.
pub fn lucid_prefs_value(key: &str) -> Option<Value> {
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    let home = PathBuf::from(home);
    if !home.is_absolute() {
        return None;
    }
    let path = home
        .join(".config")
        .join("quickshell")
        .join("lucidprefs")
        .join("prefs.json");
    let bytes = read_bounded(&path, 256 * 1024).ok()??;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.as_object()?.get(key).cloned()
}

pub fn default_config_base() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty());
    if let Some(value) = xdg {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Some(path);
        }
    }
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    let home = PathBuf::from(home);
    home.is_absolute().then(|| home.join(".config"))
}

#[must_use]
pub fn default_usage_path() -> Option<PathBuf> {
    default_config_base().map(|base| base.join("bwliss").join("launcher-usage.json"))
}

pub fn lucid_usage_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| {
            home.join(".config")
                .join("quickshell")
                .join("luciddocks")
                .join("usage.json")
        })
}

#[must_use]
pub fn default_emoji_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| {
            home.join(".config")
                .join("quickshell")
                .join("lucidmoji")
                .join("emoji.json")
        })
}

pub fn read_bounded(path: &Path, max: u64) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    if !metadata.is_file() || metadata.len() > max {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Ok(None);
    }
    Ok(Some(bytes))
}

#[must_use]
pub fn parse_cliphist_list(text: &str) -> Vec<ClipboardEntry> {
    let mut out = Vec::new();
    for line in text.lines().take(MAX_CLIPBOARD_ROWS) {
        if line.is_empty() {
            continue;
        }
        let Some((id, preview)) = line.split_once('\t') else {
            continue;
        };
        if id.is_empty()
            || preview.is_empty()
            || !id.chars().all(|ch| ch.is_ascii_digit())
        {
            continue;
        }
        out.push(clipboard_entry(id, preview));
    }
    out
}

pub fn clipboard_entry(id: &str, preview: &str) -> ClipboardEntry {
    if let Some((title, subtitle, glyph, mime)) = parse_binary_preview(preview) {
        return ClipboardEntry {
            id: id.to_owned(),
            preview: title,
            subtitle,
            glyph,
            mime,
            thumb: None,
        };
    }
    let trimmed = preview.trim();
    let lower = trimmed.to_ascii_lowercase();
    let hex_len = lower.strip_prefix('#').map(str::len);
    let is_hex = lower.starts_with('#')
        && matches!(hex_len, Some(3 | 6 | 8))
        && lower[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    let (glyph, subtitle) = if is_hex {
        ("palette", "Colour".to_owned())
    } else if lower.contains("://") && !lower.chars().any(char::is_whitespace) {
        ("link", "Link".to_owned())
    } else if is_email(trimmed) {
        ("mail", "Email".to_owned())
    } else {
        ("notes", String::new())
    };
    ClipboardEntry {
        id: id.to_owned(),
        preview: trimmed.to_owned(),
        subtitle,
        glyph: glyph.to_owned(),
        mime: None,
        thumb: None,
    }
}

pub fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !text.chars().any(char::is_whitespace)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

pub fn parse_binary_preview(preview: &str) -> Option<(String, String, String, Option<String>)> {
    let inner = preview
        .strip_prefix("[[ binary data ")?
        .strip_suffix(" ]]")?
        .trim();
    let parts: Vec<&str> = inner.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    let size = if parts.len() >= 2 {
        format!("{} {}", parts[0], parts[1])
    } else {
        parts[0].to_owned()
    };
    let format_name = parts.get(2).map(|value| value.to_ascii_lowercase());
    let dimensions = parts
        .iter()
        .skip(2)
        .find(|part| {
            let mut halves = part.split('x');
            matches!((halves.next(), halves.next(), halves.next()), (Some(w), Some(h), None)
                if !w.is_empty()
                    && !h.is_empty()
                    && w.chars().all(|c| c.is_ascii_digit())
                    && h.chars().all(|c| c.is_ascii_digit()))
        })
        .copied();
    if let Some(dimensions) = dimensions {
        let format_upper = format_name
            .as_deref()
            .map(str::to_ascii_uppercase)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "IMAGE".to_owned());
        let mime = match format_name.as_deref() {
            Some("jpg") | Some("jpeg") => Some("image/jpeg".to_owned()),
            Some("png") => Some("image/png".to_owned()),
            Some("webp") => Some("image/webp".to_owned()),
            Some(other) if !other.is_empty() => Some(format!("image/{other}")),
            _ => None,
        };
        let subtitle = format!("{format_upper} · {} · {size}", dimensions.replace('x', "×"));
        Some(("Image".to_owned(), subtitle, "image".to_owned(), mime))
    } else {
        let subtitle = match format_name.as_deref() {
            Some(format) if !format.is_empty() => format!("{format} · {size}"),
            _ => size,
        };
        Some((
            "Binary data".to_owned(),
            subtitle,
            "content_paste".to_owned(),
            Some("application/octet-stream".to_owned()),
        ))
    }
}

#[must_use]
pub fn parse_emoji_json(text: &str) -> Result<Vec<EmojiEntry>, String> {
    let (_groups, entries) = crate::emoji::parse_emoji_registry_json(text)?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            let mut kw = entry.shortcodes.join(" ");
            if !entry.keywords.is_empty() {
                if !kw.is_empty() {
                    kw.push(' ');
                }
                kw.push_str(&entry.keywords);
            }
            EmojiEntry {
                glyph: entry.glyph,
                name: entry.name,
                keywords: kw,
            }
        })
        .collect())
}

pub fn load_clipboard_default() -> Result<Vec<ClipboardEntry>, String> {
    let output = std::process::Command::new("cliphist")
        .arg("list")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|_| "cliphist is not installed".to_owned())?;
    if !output.status.success() {
        return Err("cliphist history is unavailable".to_owned());
    }
    if output.stdout.len() as u64 > MAX_CLIPBOARD_BYTES {
        return Err("cliphist history is too large".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = parse_cliphist_list(&text);
    enrich_clipboard_thumbs(&mut entries);
    Ok(entries)
}

/// Decodes bounded thumbnails for image entries (`cliphist decode <id>`),
/// so clipboard image rows can preview the picture in their badge instead
/// of a generic glyph. Runs on the clipboard loader thread; capped in
/// count and per-entry size so a history full of screenshots stays cheap.
pub fn enrich_clipboard_thumbs(entries: &mut [ClipboardEntry]) {
    const MAX_THUMBS: usize = 24;
    const MAX_THUMB_DIM: u32 = 160;
    let mut decoded = 0usize;
    for entry in entries.iter_mut() {
        if decoded >= MAX_THUMBS {
            break;
        }
        let is_image = entry
            .mime
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"));
        if !is_image {
            continue;
        }
        let Ok(output) = std::process::Command::new("cliphist")
            .args(["decode", &entry.id])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            continue;
        };
        if !output.status.success()
            || output.stdout.is_empty()
            || output.stdout.len() > crate::icons::MAX_RASTER_INPUT_BYTES
        {
            continue;
        }
        if let Ok(asset) = crate::icons::decode_raster_asset(&output.stdout, MAX_THUMB_DIM) {
            entry.thumb = Some(std::sync::Arc::new(asset));
            decoded += 1;
        }
    }
}

pub fn load_emoji_default() -> Result<Vec<EmojiEntry>, String> {
    let registry = crate::emoji::EmojiRegistry::load_default();
    if registry.entries.is_empty() {
        return Err("emoji data is unavailable".to_owned());
    }
    Ok(registry
        .entries
        .iter()
        .map(|entry| {
            let mut kw = entry.shortcodes.join(" ");
            if !entry.keywords.is_empty() {
                if !kw.is_empty() {
                    kw.push(' ');
                }
                kw.push_str(&entry.keywords);
            }
            EmojiEntry {
                glyph: entry.glyph.clone(),
                name: entry.name.clone(),
                keywords: kw,
            }
        })
        .collect())
}

pub fn entry_key(entry: &DesktopEntry) -> String {
    entry.id.to_ascii_lowercase()
}
