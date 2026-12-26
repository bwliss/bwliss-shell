// SPDX-License-Identifier: MPL-2.0
//! Environment font settings: probe, adoption and application.
//!
//! The font slice of Lucid's `Env.qml` + `lucidprefs/envtool.py`:
//!
//! - **Probe** (`probe_fonts_at`): read what the machine currently says —
//!   the GTK 3 `settings.ini` font name first, then the
//!   `org.gnome.desktop.interface` gsettings fonts, with the qt6ct
//!   `Fonts.general`/`Fonts.fixed` values as the fallback envtool uses.
//! - **Adoption** (`adopt_into`): on first run (no `envAdopted`), Lucid
//!   copies the probed values into its preferences and never writes them
//!   back out (`Env.adopt` sets `adopting`, the payload is marked applied).
//!   Keys the user already saved in Bwliss preferences are preserved, so
//!   adopting here is a migration for older preference files, not a reset.
//! - **Apply** (`apply_font_settings`): envtool's font writes — the GTK
//!   font name into gtk3/gtk4 `settings.ini` and the gtk2 rc (GTK scope),
//!   the three font names into gsettings (the live channel, always), and
//!   the qt5ct/qt6ct `Fonts` entries (Qt scope, existing files only).
//!   Hyprland's env module carries no fonts in envtool, so there is no
//!   Hyprland font write. Only the keys below are touched; every other
//!   setting and comment in those files is left where it was.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Map, Value};

use crate::look::LookConfig;
use crate::prefs_schema::{current_bool_with, current_number_with, env_app_font};

pub const GSETTINGS_SCHEMA: &str = "org.gnome.desktop.interface";
pub const DEFAULT_APP_FONT_SIZE: f32 = 11.0;
pub const DEFAULT_DOCUMENT_FONT_SIZE: f32 = 11.0;
pub const DEFAULT_MONO_FONT_SIZE: f32 = 10.0;

/// The three environment font roles (families and sizes), resolved the way
/// Lucid's `Env.payload` resolves them: the application font follows the
/// interface font while `envFontSync` is on.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvFontSettings {
    pub app_family: String,
    pub app_size: f32,
    pub document_family: String,
    pub document_size: f32,
    pub mono_family: String,
    pub mono_size: f32,
}

impl EnvFontSettings {
    /// `"Family Size"` for one role, or `None` for an empty family
    /// (envtool writes nothing for an unset role).
    fn describe(family: &str, size: f32) -> Option<String> {
        let family = family.trim();
        if family.is_empty() || !size.is_finite() || size <= 0.0 {
            return None;
        }
        Some(format!("{family} {}", font_size_label(size)))
    }

    pub fn app_description(&self) -> Option<String> {
        Self::describe(&self.app_family, self.app_size)
    }

    pub fn document_description(&self) -> Option<String> {
        Self::describe(&self.document_family, self.document_size)
    }

    pub fn mono_description(&self) -> Option<String> {
        Self::describe(&self.mono_family, self.mono_size)
    }
}

fn font_size_label(size: f32) -> String {
    if size.fract() == 0.0 {
        format!("{}", size.round() as i64)
    } else {
        format!("{size}")
    }
}

/// Which toolkits environment writes reach. Lucid's `envApplyGtk` /
/// `envApplyQt` toggles; the gsettings fonts are written regardless, as in
/// envtool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontApplyScopes {
    pub gtk: bool,
    pub qt: bool,
}

pub fn scopes_for(look: &LookConfig, extra: &Map<String, Value>) -> FontApplyScopes {
    FontApplyScopes {
        gtk: current_bool_with(look, extra, "envApplyGtk").unwrap_or(false),
        qt: current_bool_with(look, extra, "envApplyQt").unwrap_or(false),
    }
}

/// The resolved settings for the current preferences: saved extra values
/// first, then the look (Lucid prefs merged with extra), then the shipped
/// defaults — the same precedence `font_gsettings_write` uses.
pub fn resolved_settings(look: &LookConfig, extra: &Map<String, Value>) -> EnvFontSettings {
    let saved_family = |key: &str, fallback: &str| -> String {
        extra
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| fallback.to_owned())
    };
    EnvFontSettings {
        app_family: env_app_font(look, extra),
        app_size: current_number_with(look, extra, "envAppFontSize")
            .unwrap_or(DEFAULT_APP_FONT_SIZE),
        document_family: saved_family("envDocumentFont", &look.document_font),
        document_size: current_number_with(look, extra, "envDocumentFontSize")
            .unwrap_or(DEFAULT_DOCUMENT_FONT_SIZE),
        mono_family: saved_family("envMonoFont", &look.mono_font),
        mono_size: current_number_with(look, extra, "envMonoFontSize")
            .unwrap_or(DEFAULT_MONO_FONT_SIZE),
    }
}

// ---------------------------------------------------------------- parsing

/// envtool's `font_split`: `'Google Sans Display 11'` ->
/// `("Google Sans Display", 11)`. A trailing decimal truncates, as
/// `int(float(...))` does there; no trailing size means size 0.
pub fn font_split(desc: &str) -> (String, f32) {
    let desc = desc.trim();
    if desc.is_empty() {
        return (String::new(), 0.0);
    }
    let bytes = desc.as_bytes();
    let mut start = bytes.len();
    while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
        start -= 1;
    }
    if start == bytes.len() || start == 0 || !bytes[start - 1].is_ascii_whitespace() {
        return (desc.to_owned(), 0.0);
    }
    match desc[start..].parse::<f32>() {
        Ok(size) if size.is_finite() => (desc[..start].trim_end().to_owned(), size.trunc()),
        _ => (desc.to_owned(), 0.0),
    }
}

/// The QFont string qt5ct/qt6ct store fonts as (envtool's `qfont`).
pub fn qfont_format(family: &str, size: f32) -> String {
    format!(
        "\"{family},{},-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\"",
        font_size_label(size)
    )
}

/// envtool's `qfont_parse`: the family is the first comma field, the size
/// the second; anything unparseable is family-only with size 0.
pub fn qfont_parse(v: &str) -> (String, f32) {
    let v = v.trim().trim_matches('"');
    if v.is_empty() {
        return (String::new(), 0.0);
    }
    let mut parts = v.split(',');
    let family = parts.next().unwrap_or_default().to_owned();
    let size = parts
        .next()
        .and_then(|part| part.trim().parse::<f32>().ok())
        .filter(|size| size.is_finite())
        .map(f32::trunc)
        .unwrap_or(0.0);
    (family, size)
}

/// The value of `key` inside INI `section`, or `None` (envtool's `ini_get`).
pub fn ini_get(content: &str, section: &str, key: &str) -> Option<String> {
    let mut current: Option<&str> = None;
    for line in content.lines() {
        let s = line.trim();
        if s.starts_with('[') && s.ends_with(']') {
            current = Some(&s[1..s.len() - 1]);
            continue;
        }
        if current != Some(section) || s.starts_with('#') || s.starts_with(';') {
            continue;
        }
        let Some((k, v)) = s.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            return Some(v.trim().to_owned());
        }
    }
    None
}

/// envtool's `ini_set` on file content: set each pair inside `section`,
/// leaving comments and other sections alone, creating the section (and
/// file content) when missing. Returns the new content and whether it
/// changed.
fn ini_set_content(content: Option<&str>, section: &str, pairs: &[(&str, &str)]) -> (String, bool) {
    let created = content.is_none();
    let mut lines: Vec<String> = match content {
        Some(content) => content.lines().map(str::to_owned).collect(),
        None => vec![format!("[{section}]")],
    };

    let mut start: Option<usize> = None;
    let mut end: Option<usize> = None;
    for (i, line) in lines.iter().enumerate() {
        let s = line.trim();
        if s.starts_with('[') && s.ends_with(']') {
            if start.is_some() {
                end = Some(i);
                break;
            }
            if &s[1..s.len() - 1] == section {
                start = Some(i);
            }
        }
    }
    let start = match start {
        Some(start) => start,
        None => {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{section}]"));
            lines.len() - 1
        }
    };
    let end = end.unwrap_or(lines.len());

    let mut left: VecDeque<(&str, &str)> = pairs.iter().copied().collect();
    let mut changed = created;
    for line in lines.iter_mut().take(end).skip(start + 1) {
        let s = line.trim().to_owned();
        if s.starts_with('#') || s.starts_with(';') || !s.contains('=') {
            continue;
        }
        let k = s.split('=').next().unwrap_or_default().trim().to_owned();
        if let Some(pos) = left.iter().position(|(key, _)| *key == k) {
            let (_, value) = left.remove(pos).unwrap();
            let new = format!("{k}={value}");
            if *line != new {
                *line = new;
                changed = true;
            }
        }
    }
    if !left.is_empty() {
        let mut at = end;
        while at > start + 1 && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        for (key, value) in left {
            lines.insert(at, format!("{key}={value}"));
            at += 1;
        }
        changed = true;
    }
    (join_lines(&lines), changed)
}

/// envtool's `gtk2_set` on file content: key=value with quoted strings and
/// no sections. `pairs` carries already-rendered values.
fn gtk2_set_content(content: Option<&str>, pairs: &[(&str, &str)]) -> (String, bool) {
    let mut lines: Vec<String> = content
        .map(|content| content.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let mut left: VecDeque<(&str, &str)> = pairs.iter().copied().collect();
    let mut changed = false;
    for line in lines.iter_mut() {
        let s = line.trim().to_owned();
        if s.starts_with('#') || !s.contains('=') {
            continue;
        }
        let k = s.split('=').next().unwrap_or_default().trim().to_owned();
        if let Some(pos) = left.iter().position(|(key, _)| *key == k) {
            let (_, value) = left.remove(pos).unwrap();
            let new = format!("{k}={value}");
            if *line != new {
                *line = new;
                changed = true;
            }
        }
    }
    for (key, value) in left {
        lines.push(format!("{key}={value}"));
        changed = true;
    }
    (join_lines(&lines), changed)
}

fn join_lines(lines: &[String]) -> String {
    let body = lines.join("\n");
    format!("{}\n", body.trim_end_matches('\n'))
}

fn read_file_string(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// envtool's `write_lines`: write beside the target, then rename over it.
fn write_file_string(path: &Path, content: &str) -> bool {
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let tmp = PathBuf::from(format!("{}.bwliss-tmp", path.display()));
    if std::fs::write(&tmp, content).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

fn ini_set_file(path: &Path, section: &str, pairs: &[(&str, &str)]) -> bool {
    let (content, changed) = ini_set_content(read_file_string(path).as_deref(), section, pairs);
    changed && write_file_string(path, &content)
}

fn gtk2_set_file(path: &Path, pairs: &[(&str, &str)]) -> bool {
    let (content, changed) = gtk2_set_content(read_file_string(path).as_deref(), pairs);
    changed && write_file_string(path, &content)
}

// ------------------------------------------------------------------ paths

pub fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    let home = PathBuf::from(home);
    home.is_absolute().then_some(home)
}

fn gtk3_settings_path(home: &Path) -> PathBuf {
    home.join(".config/gtk-3.0/settings.ini")
}

fn gtk4_settings_path(home: &Path) -> PathBuf {
    home.join(".config/gtk-4.0/settings.ini")
}

fn gtk2_rc_path(home: &Path) -> PathBuf {
    home.join(".gtkrc-2.0")
}

fn qt5ct_path(home: &Path) -> PathBuf {
    home.join(".config/qt5ct/qt5ct.conf")
}

fn qt6ct_path(home: &Path) -> PathBuf {
    home.join(".config/qt6ct/qt6ct.conf")
}

// --------------------------------------------------------------- gsettings

/// envtool's `gsettings_get`: the value with its surrounding quotes
/// stripped, or `None` when the tool or key is unavailable. Bounded like
/// envtool's subprocess timeout so a dead session bus can never stall
/// startup adoption; the lookup itself runs on a scratch thread.
pub fn gsettings_get(key: &str) -> Option<String> {
    let key = key.to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(run_gsettings_get(&key));
    });
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .ok()
        .flatten()
}

fn run_gsettings_get(key: &str) -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", GSETTINGS_SCHEMA, key])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout);
    let value = value.trim();
    let value = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(value);
    (!value.is_empty()).then(|| value.to_owned())
}

/// Set one `org.gnome.desktop.interface` key through `gsettings`.
/// Returns whether the command succeeded.
pub fn gsettings_set(key: &str, value: &str) -> bool {
    Command::new("gsettings")
        .args(["set", GSETTINGS_SCHEMA, key, value])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

// ---------------------------------------------------------------- probing

/// The raw machine values `probe_fonts_at` gathers, kept separate so the
/// fallback chain is testable without touching the filesystem or a bus.
#[derive(Clone, Debug, Default)]
pub struct FontProbeSources {
    pub gtk3_font_name: Option<String>,
    pub gsettings_font_name: Option<String>,
    pub gsettings_document_font_name: Option<String>,
    pub gsettings_monospace_font_name: Option<String>,
    pub qt6_general: Option<String>,
    pub qt6_fixed: Option<String>,
}

/// envtool's `probe()` font fallback chain, verbatim:
///
/// - application: gtk3 `gtk-font-name`, else gsettings `font-name`, split
///   into family/size; family and size each fall back to qt6ct
///   `Fonts.general`, then to 11pt.
/// - document: gsettings `document-font-name`; family falls back to the
///   application family above, size likewise, then 11pt.
/// - monospace: gsettings `monospace-font-name`; family and size fall back
///   to qt6ct `Fonts.fixed`, then `"monospace"`/10pt at adoption time.
pub fn probe_fonts(sources: &FontProbeSources) -> EnvFontSettings {
    let gtk_font = sources
        .gtk3_font_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or(sources.gsettings_font_name.as_deref());
    let (app_family, app_size) = match gtk_font {
        Some(desc) => font_split(desc),
        None => (String::new(), 0.0),
    };
    let (doc_family, doc_size) = match sources.gsettings_document_font_name.as_deref() {
        Some(desc) => font_split(desc),
        None => (String::new(), 0.0),
    };
    let (mono_family, mono_size) = match sources.gsettings_monospace_font_name.as_deref() {
        Some(desc) => font_split(desc),
        None => (String::new(), 0.0),
    };
    let (qt_family, qt_size) = match sources.qt6_general.as_deref() {
        Some(value) => qfont_parse(value),
        None => (String::new(), 0.0),
    };
    let (qt_fixed_family, qt_fixed_size) = match sources.qt6_fixed.as_deref() {
        Some(value) => qfont_parse(value),
        None => (String::new(), 0.0),
    };

    let or_size = |size: f32, fallback: f32, last: f32| {
        if size > 0.0 {
            size
        } else if fallback > 0.0 {
            fallback
        } else {
            last
        }
    };
    EnvFontSettings {
        app_family: if app_family.is_empty() {
            qt_family
        } else {
            app_family.clone()
        },
        app_size: or_size(app_size, qt_size, DEFAULT_APP_FONT_SIZE),
        document_family: if doc_family.is_empty() {
            app_family
        } else {
            doc_family
        },
        // envtool folds this as `doc_size or size or 11`, where `size` is
        // the gtk/gsettings application size above — the qt general size
        // that filled app_size never reaches the document role.
        document_size: or_size(doc_size, app_size, DEFAULT_DOCUMENT_FONT_SIZE),
        mono_family: if mono_family.is_empty() {
            qt_fixed_family
        } else {
            mono_family
        },
        mono_size: or_size(mono_size, qt_fixed_size, DEFAULT_MONO_FONT_SIZE),
    }
}

/// Read the machine's current font settings under `home`, using `get` for
/// the gsettings reads. Never writes anything.
pub fn probe_fonts_at(home: &Path, get: &dyn Fn(&str) -> Option<String>) -> EnvFontSettings {
    let gtk3 = read_file_string(&gtk3_settings_path(home));
    let qt6 = read_file_string(&qt6ct_path(home));
    let sources = FontProbeSources {
        gtk3_font_name: gtk3
            .as_deref()
            .and_then(|content| ini_get(content, "Settings", "gtk-font-name")),
        gsettings_font_name: get("font-name"),
        gsettings_document_font_name: get("document-font-name"),
        gsettings_monospace_font_name: get("monospace-font-name"),
        qt6_general: qt6
            .as_deref()
            .and_then(|content| ini_get(content, "Fonts", "general")),
        qt6_fixed: qt6
            .as_deref()
            .and_then(|content| ini_get(content, "Fonts", "fixed")),
    };
    probe_fonts(&sources)
}

// --------------------------------------------------------------- adoption

/// Whether these preferences have adopted the machine's environment
/// settings (Lucid's `envAdopted`).
pub fn is_adopted(extra: &Map<String, Value>) -> bool {
    extra
        .get("envAdopted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn preserved_family(extra: &Map<String, Value>, key: &str) -> Option<String> {
    extra
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn preserved_size(extra: &Map<String, Value>, key: &str) -> Option<f32> {
    extra
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| value as f32)
}

/// The updates adoption writes into preferences, as `(key, value)` pairs.
/// Empty when already adopted. Otherwise each font key the user has not
/// already saved takes envtool's probed value with `Env.adopt`'s fallbacks
/// (application/doc fall back to the interface font, monospace to
/// `"monospace"`), keys already saved keep their values, and `envAdopted`
/// is set so adoption happens once.
pub fn adoption_updates(
    extra: &Map<String, Value>,
    probe: &EnvFontSettings,
    interface_font: &str,
) -> Vec<(String, Value)> {
    if is_adopted(extra) {
        return Vec::new();
    }
    let interface = interface_font.trim();
    let mut updates: Vec<(String, Value)> = Vec::new();
    fn set_family(
        updates: &mut Vec<(String, Value)>,
        extra: &Map<String, Value>,
        key: &str,
        value: &str,
    ) {
        if preserved_family(extra, key).is_none() {
            updates.push((key.to_owned(), Value::String(value.to_owned())));
        }
    }
    fn set_size(
        updates: &mut Vec<(String, Value)>,
        extra: &Map<String, Value>,
        key: &str,
        value: f32,
    ) {
        if preserved_size(extra, key).is_none() {
            updates.push((
                key.to_owned(),
                serde_json::Number::from_f64(f64::from(value.trunc()))
                    .map(Value::Number)
                    .unwrap_or(Value::Null),
            ));
        }
    }

    let app = if probe.app_family.trim().is_empty() {
        interface
    } else {
        probe.app_family.trim()
    };
    let document = if probe.document_family.trim().is_empty() {
        app
    } else {
        probe.document_family.trim()
    };
    let mono = if probe.mono_family.trim().is_empty() {
        "monospace"
    } else {
        probe.mono_family.trim()
    };
    set_family(&mut updates, extra, "envAppFont", app);
    set_size(
        &mut updates,
        extra,
        "envAppFontSize",
        if probe.app_size > 0.0 {
            probe.app_size
        } else {
            DEFAULT_APP_FONT_SIZE
        },
    );
    set_family(&mut updates, extra, "envDocumentFont", document);
    set_size(
        &mut updates,
        extra,
        "envDocumentFontSize",
        if probe.document_size > 0.0 {
            probe.document_size
        } else {
            DEFAULT_DOCUMENT_FONT_SIZE
        },
    );
    set_family(&mut updates, extra, "envMonoFont", mono);
    set_size(
        &mut updates,
        extra,
        "envMonoFontSize",
        if probe.mono_size > 0.0 {
            probe.mono_size
        } else {
            DEFAULT_MONO_FONT_SIZE
        },
    );
    updates.push(("envAdopted".to_owned(), Value::Bool(true)));
    updates
}

/// Apply [`adoption_updates`] to `extra` in memory. Returns whether
/// anything changed; the caller saves. Adoption itself writes nothing to
/// the machine — that suppression is the point of adopting.
pub fn adopt_into(
    extra: &mut Map<String, Value>,
    probe: &EnvFontSettings,
    interface_font: &str,
) -> bool {
    let updates = adoption_updates(extra, probe, interface_font);
    let changed = !updates.is_empty();
    for (key, value) in updates {
        extra.insert(key, value);
    }
    changed
}

/// Probe this machine and adopt its font settings into `prefs.extra`.
/// Returns whether anything changed; the caller saves. A missing HOME
/// (preferences themselves would be unsavable there) changes nothing.
pub fn adopt_fonts_in_prefs(
    prefs: &mut crate::preferences::Preferences,
    interface_font: &str,
) -> bool {
    if is_adopted(&prefs.extra) {
        return false;
    }
    let Some(home) = home_dir() else {
        return false;
    };
    let probe = probe_fonts_at(&home, &gsettings_get);
    adopt_into(&mut prefs.extra, &probe, interface_font)
}

// ----------------------------------------------------------------- apply

/// envtool's font writes for one settings snapshot. Returns the touched
/// target names (`gsettings`, `gtk2`, `gtk3`, `gtk4`, `qt5ct`, `qt6ct`),
/// sorted, as envtool's `apply` reports them. `set_gsettings` performs
/// each live-channel write; file writes land under `home`.
pub fn apply_font_settings(
    settings: &EnvFontSettings,
    scopes: FontApplyScopes,
    home: &Path,
    set_gsettings: &mut dyn FnMut(&str, &str),
) -> Vec<&'static str> {
    let mut touched: Vec<&'static str> = Vec::new();

    if scopes.gtk {
        if let Some(app_font) = settings.app_description() {
            if ini_set_file(
                &gtk3_settings_path(home),
                "Settings",
                &[("gtk-font-name", app_font.as_str())],
            ) {
                touched.push("gtk3");
            }
            if ini_set_file(
                &gtk4_settings_path(home),
                "Settings",
                &[("gtk-font-name", app_font.as_str())],
            ) {
                touched.push("gtk4");
            }
            let quoted = format!("\"{app_font}\"");
            if gtk2_set_file(&gtk2_rc_path(home), &[("gtk-font-name", quoted.as_str())]) {
                touched.push("gtk2");
            }
        }
    }

    // The live channel: gtk apps watch gsettings even when the GTK scope
    // is off, exactly as envtool writes it.
    let mut wrote_gsettings = false;
    if let Some(value) = settings.app_description() {
        set_gsettings("font-name", &value);
        wrote_gsettings = true;
    }
    if let Some(value) = settings.document_description() {
        set_gsettings("document-font-name", &value);
        wrote_gsettings = true;
    }
    if let Some(value) = settings.mono_description() {
        set_gsettings("monospace-font-name", &value);
        wrote_gsettings = true;
    }
    if wrote_gsettings {
        touched.push("gsettings");
    }

    if scopes.qt {
        for (path, name) in [(qt5ct_path(home), "qt5ct"), (qt6ct_path(home), "qt6ct")] {
            // Only files that already exist; never conjure a config for an
            // unused toolkit.
            if !path.is_file() {
                continue;
            }
            let mut pairs: Vec<(&str, String)> = Vec::new();
            if !settings.app_family.trim().is_empty() {
                pairs.push((
                    "general",
                    qfont_format(settings.app_family.trim(), settings.app_size),
                ));
            }
            if !settings.mono_family.trim().is_empty() {
                pairs.push((
                    "fixed",
                    qfont_format(settings.mono_family.trim(), settings.mono_size),
                ));
            }
            let pairs: Vec<(&str, &str)> = pairs
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect();
            if !pairs.is_empty() && ini_set_file(&path, "Fonts", &pairs) {
                touched.push(name);
            }
        }
    }

    touched.sort();
    touched.dedup();
    touched
}

/// [`apply_font_settings`] with the real `gsettings` command.
pub fn apply_font_settings_real(
    settings: &EnvFontSettings,
    scopes: FontApplyScopes,
    home: &Path,
) -> Vec<&'static str> {
    apply_font_settings(settings, scopes, home, &mut |key, value| {
        let _ = gsettings_set(key, value);
    })
}

/// envtool's `colorScheme` (the Environment page's "Light or dark"):
/// the theme preference offered to GTK and Qt applications. `auto`
/// follows the shell's own mode, as Lucid's `setColorMode` pinning
/// `envColorScheme` to the picked mode does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvScheme {
    Auto,
    Dark,
    Light,
}

impl EnvScheme {
    pub fn resolve(extra: &Map<String, Value>) -> Self {
        match extra.get("envThemeMode").and_then(Value::as_str) {
            Some("dark") => EnvScheme::Dark,
            Some("light") => EnvScheme::Light,
            _ => EnvScheme::Auto,
        }
    }

    /// Whether applications should be in dark mode. `auto` follows the
    /// shell: the `current_mode` cache file the lucid scripts maintain
    /// when following the wallpaper, else the saved `colorMode`, else
    /// dark.
    pub fn effective_dark(self, extra: &Map<String, Value>, home: &Path) -> bool {
        match self {
            EnvScheme::Dark => true,
            EnvScheme::Light => false,
            EnvScheme::Auto => {
                let file_mode = read_file_string(&home.join(".cache/current_mode"))
                    .map(|text| text.trim().to_owned());
                let pref_mode = extra.get("colorMode").and_then(Value::as_str);
                let follow = extra.get("autoColorMode").and_then(Value::as_bool) == Some(true);
                let mode = if follow {
                    file_mode.as_deref().or(pref_mode)
                } else {
                    pref_mode.or(file_mode.as_deref())
                };
                mode != Some("light")
            }
        }
    }
}

/// The resolved theme-mode settings for one apply: the effective
/// dark/light, plus the installed GTK/icon theme variants matching it
/// (envtool/Env.qml's `variantOf` swap), when the adopted theme has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvThemeSettings {
    pub dark: bool,
    pub gtk_theme: Option<String>,
    pub icon_theme: Option<String>,
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Env.qml's `variantOf`: the name of the opposite-mode variant of
/// `name` (`adw-gtk3-dark` -> `adw-gtk3-light`, or the bare stem
/// `adw-gtk3` when that is the light build), but only when `exists`
/// confirms it is installed — setting a theme the machine has never
/// had must never happen.
fn theme_variant(name: &str, dark: bool, exists: &dyn Fn(&str) -> bool) -> Option<String> {
    if !name.is_ascii() || name.is_empty() {
        return None;
    }
    let (from, to) = if dark {
        ("light", "dark")
    } else {
        ("dark", "light")
    };
    let lower = name.to_ascii_lowercase();
    let mut candidates: Vec<String> = Vec::new();
    if let Some(pos) = lower.rfind(from) {
        if pos + from.len() == lower.len() {
            let sep_len = if pos > 0 && matches!(name.as_bytes()[pos - 1], b'-' | b'_' | b' ') {
                1
            } else {
                0
            };
            let stem_end = pos - sep_len;
            let matched = &name[pos..];
            let word = if matched.chars().all(|c| c.is_ascii_uppercase()) {
                to.to_ascii_uppercase()
            } else if matched.starts_with(|c: char| c.is_ascii_uppercase()) {
                capitalize(to)
            } else {
                to.to_owned()
            };
            candidates.push(format!(
                "{}{}{}",
                &name[..stem_end],
                &name[stem_end..pos],
                word
            ));
            candidates.push(name[..stem_end].to_owned());
        }
    }
    if candidates.is_empty() {
        candidates.push(format!("{name}-{to}"));
        candidates.push(format!("{name}_{}", capitalize(to)));
        candidates.push(format!("{name}-{}", capitalize(to)));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate != name && !candidate.is_empty() && exists(candidate))
}

fn gtk_theme_exists(home: &Path, name: &str) -> bool {
    [
        home.join(".themes"),
        home.join(".local/share/themes"),
        PathBuf::from("/usr/share/themes"),
    ]
    .iter()
    .any(|dir| dir.join(name).is_dir())
}

fn icon_theme_exists(home: &Path, name: &str) -> bool {
    [
        home.join(".icons"),
        home.join(".local/share/icons"),
        PathBuf::from("/usr/share/icons"),
    ]
    .iter()
    .any(|dir| dir.join(name).join("index.theme").is_file())
}

/// Resolve the theme-mode settings from preferences: the effective
/// scheme, and the installed opposite-mode variants of the adopted
/// GTK/icon themes (envtool's probe lists, checked on disk).
pub fn resolved_theme_settings(extra: &Map<String, Value>, home: &Path) -> EnvThemeSettings {
    let dark = EnvScheme::resolve(extra).effective_dark(extra, home);
    let saved = |key: &str| {
        extra
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    EnvThemeSettings {
        dark,
        gtk_theme: saved("envGtkTheme")
            .and_then(|name| theme_variant(&name, dark, &|c| gtk_theme_exists(home, c))),
        icon_theme: saved("envIconTheme")
            .and_then(|name| theme_variant(&name, dark, &|c| icon_theme_exists(home, c))),
    }
}

/// envtool's scheme writes: `color-scheme` (prefer-dark/prefer-light)
/// on the live gsettings channel and `gtk-application-prefer-dark-theme`
/// in the GTK 3/4 settings (GTK scope), plus the resolved theme-name
/// variants when installed, with envtool's gtk-theme bounce so GTK
/// clients repaint. Returns the touched target names.
pub fn apply_theme_settings(
    settings: &EnvThemeSettings,
    scopes: FontApplyScopes,
    home: &Path,
    set_gsettings: &mut dyn FnMut(&str, &str),
) -> Vec<&'static str> {
    let mut touched: Vec<&'static str> = Vec::new();

    set_gsettings(
        "color-scheme",
        if settings.dark {
            "prefer-dark"
        } else {
            "prefer-light"
        },
    );
    touched.push("gsettings");
    if let Some(icons) = &settings.icon_theme {
        set_gsettings("icon-theme", icons);
    }

    if scopes.gtk {
        if let Some(gtk) = &settings.gtk_theme {
            set_gsettings("gtk-theme", gtk);
        }
        let mut pairs: Vec<(&str, String)> = vec![(
            "gtk-application-prefer-dark-theme",
            if settings.dark { "1" } else { "0" }.to_owned(),
        )];
        if let Some(gtk) = &settings.gtk_theme {
            pairs.push(("gtk-theme-name", gtk.clone()));
        }
        if let Some(icons) = &settings.icon_theme {
            pairs.push(("gtk-icon-theme-name", icons.clone()));
        }
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        for (path, name) in [
            (gtk3_settings_path(home), "gtk3"),
            (gtk4_settings_path(home), "gtk4"),
        ] {
            if ini_set_file(&path, "Settings", &pairs) {
                touched.push(name);
            }
        }
        // GTK clients only repaint when the theme name changes, so
        // nudge it off and back, as envtool does.
        if let Some(gtk) = &settings.gtk_theme {
            set_gsettings("gtk-theme", "");
            set_gsettings("gtk-theme", gtk);
        }
    }

    touched.sort();
    touched.dedup();
    touched
}

/// [`apply_theme_settings`] with the real `gsettings` command.
pub fn apply_theme_settings_real(
    settings: &EnvThemeSettings,
    scopes: FontApplyScopes,
    home: &Path,
) -> Vec<&'static str> {
    apply_theme_settings(settings, scopes, home, &mut |key, value| {
        let _ = gsettings_set(key, value);
    })
}

/// Icon theme lookup order for Bwliss Shell surfaces: user's chosen
/// `envIconTheme` first, then standard fallbacks (`hicolor`, `Adwaita`).
pub fn preferred_icon_themes(extra: &Map<String, Value>) -> Vec<String> {
    let mut list = Vec::new();
    let chosen = extra
        .get("envIconTheme")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(theme) = chosen {
        list.push(theme.to_owned());
    } else {
        list.push("MacTahoe-dark".to_owned());
        list.push("MacTahoe".to_owned());
    }
    for fallback in ["hicolor", "Adwaita"] {
        if !list.iter().any(|existing| existing == fallback) {
            list.push(fallback.to_owned());
        }
    }
    list
}

/// Applies an explicitly chosen icon theme to GTK 2/3/4, gsettings,
/// qt5ct/qt6ct, and KDE globals so both GTK and Qt apps pick it up.
pub fn apply_explicit_icon_theme(
    theme: &str,
    home: &Path,
    set_gsettings: &mut dyn FnMut(&str, &str),
) -> Vec<&'static str> {
    let theme = theme.trim();
    if theme.is_empty() {
        return Vec::new();
    }
    let mut touched = Vec::new();
    set_gsettings("icon-theme", theme);
    touched.push("gsettings");

    for (path, name) in [
        (gtk3_settings_path(home), "gtk3"),
        (gtk4_settings_path(home), "gtk4"),
    ] {
        if ini_set_file(&path, "Settings", &[("gtk-icon-theme-name", theme)]) {
            touched.push(name);
        }
    }
    let gtk2_val = format!("\"{theme}\"");
    if gtk2_set_file(&gtk2_rc_path(home), &[("gtk-icon-theme-name", &gtk2_val)]) {
        touched.push("gtk2");
    }
    for (path, name) in [(qt5ct_path(home), "qt5ct"), (qt6ct_path(home), "qt6ct")] {
        if path.is_file() && ini_set_file(&path, "Appearance", &[("icon_theme", theme)]) {
            touched.push(name);
        }
    }
    let kdeglobals = home.join(".config/kdeglobals");
    if kdeglobals.is_file() && ini_set_file(&kdeglobals, "Icons", &[("Theme", theme)]) {
        touched.push("kdeglobals");
    }
    touched.sort();
    touched.dedup();
    touched
}

pub fn apply_explicit_icon_theme_real(theme: &str, home: &Path) -> Vec<&'static str> {
    apply_explicit_icon_theme(theme, home, &mut |key, value| {
        let _ = gsettings_set(key, value);
    })
}

/// Applies an explicitly chosen cursor theme (and optional size) to
/// gsettings, GTK 2/3/4, and `~/.icons/default/index.theme`.
pub fn apply_explicit_cursor_theme(
    theme: &str,
    size: Option<u32>,
    home: &Path,
    set_gsettings: &mut dyn FnMut(&str, &str),
) -> Vec<&'static str> {
    let theme = theme.trim();
    if theme.is_empty() {
        return Vec::new();
    }
    let mut touched = Vec::new();
    set_gsettings("cursor-theme", theme);
    let size_str = size.filter(|&s| s >= 8 && s <= 128).map(|s| s.to_string());
    if let Some(ref sz) = size_str {
        set_gsettings("cursor-size", sz);
    }
    touched.push("gsettings");

    let mut pairs = vec![("gtk-cursor-theme-name", theme)];
    if let Some(ref sz) = size_str {
        pairs.push(("gtk-cursor-theme-size", sz.as_str()));
    }
    for (path, name) in [
        (gtk3_settings_path(home), "gtk3"),
        (gtk4_settings_path(home), "gtk4"),
    ] {
        if ini_set_file(&path, "Settings", &pairs) {
            touched.push(name);
        }
    }
    let gtk2_name = format!("\"{theme}\"");
    let mut gtk2_pairs = vec![("gtk-cursor-theme-name", gtk2_name.as_str())];
    if let Some(ref sz) = size_str {
        gtk2_pairs.push(("gtk-cursor-theme-size", sz.as_str()));
    }
    if gtk2_set_file(&gtk2_rc_path(home), &gtk2_pairs) {
        touched.push("gtk2");
    }
    let default_cursor = home.join(".icons/default/index.theme");
    if ini_set_file(&default_cursor, "Icon Theme", &[("Inherits", theme)]) {
        touched.push("default-cursor");
    }
    touched.sort();
    touched.dedup();
    touched
}

pub fn apply_explicit_cursor_theme_real(
    theme: &str,
    size: Option<u32>,
    home: &Path,
) -> Vec<&'static str> {
    apply_explicit_cursor_theme(theme, size, home, &mut |key, value| {
        let _ = gsettings_set(key, value);
    })
}

/// One queued font apply, stamped with the generation its submitter
/// assigned. A job whose generation is no longer the latest submitted is
/// stale and must not run.
#[derive(Clone, Debug)]
pub struct FontApplyJob {
    pub generation: u64,
    pub settings: EnvFontSettings,
    pub theme: EnvThemeSettings,
    pub scopes: FontApplyScopes,
    pub home: PathBuf,
}

/// Serialized, latest-wins execution of font applies.
///
/// Spawning one thread per save races: two applies can interleave their
/// file reads/writes (sharing one tmp path) and their `gsettings` sets,
/// landing an older snapshot last. Lucid avoids this with its single
/// `applyProc` restarted per change, a payload dedupe and a 500ms
/// debounce. This queue is the same shape in one worker thread: jobs run
/// one at a time in submit order, pending jobs coalesce to the newest,
/// and a job overtaken by a newer submit while it waited is skipped.
/// The final state on disk therefore always reflects the latest settings
/// submitted, however fast saves arrive.
pub struct FontApplyQueue {
    sender: std::sync::mpsc::Sender<FontApplyJob>,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl FontApplyQueue {
    /// Spawn the worker running `apply` for each surviving job. If the
    /// thread cannot be spawned the queue simply never applies (submits
    /// are fire-and-forget, as Lucid's apply process is).
    pub fn spawn<F>(mut apply: F) -> Self
    where
        F: FnMut(&FontApplyJob) + Send + 'static,
    {
        let (sender, receiver): (
            std::sync::mpsc::Sender<FontApplyJob>,
            std::sync::mpsc::Receiver<FontApplyJob>,
        ) = std::sync::mpsc::channel();
        let generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let worker_generation = std::sync::Arc::clone(&generation);
        let _ = atomical::spawn_named("bwliss-env-fonts".to_owned(), move || {
                use std::sync::atomic::Ordering;
                while let Ok(mut job) = receiver.recv() {
                    // Coalesce everything already queued behind this job
                    // down to the newest pending snapshot.
                    while let Ok(newer) = receiver.try_recv() {
                        job = newer;
                    }
                    // Overtaken while waiting (a newer submit bumped the
                    // generation but its job is still in flight): skip,
                    // the newer job applies next and wins.
                    if job.generation != worker_generation.load(Ordering::SeqCst) {
                        continue;
                    }
                    apply(&job);
                }
            });
        Self { sender, generation }
    }

    /// Queue one apply of the given snapshot. Snapshots must be submitted
    /// in the order they were resolved from preferences; the queue then
    /// guarantees the last one submitted is the last one applied.
    pub fn submit(
        &self,
        settings: EnvFontSettings,
        theme: EnvThemeSettings,
        scopes: FontApplyScopes,
        home: PathBuf,
    ) {
        use std::sync::atomic::Ordering;
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.sender.send(FontApplyJob {
            generation,
            settings,
            theme,
            scopes,
            home,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs_schema::current_number_with;
    use std::collections::HashMap;
    use std::fs;

    fn settings(
        app: &str,
        app_size: f32,
        doc: &str,
        doc_size: f32,
        mono: &str,
        mono_size: f32,
    ) -> EnvFontSettings {
        EnvFontSettings {
            app_family: app.to_owned(),
            app_size,
            document_family: doc.to_owned(),
            document_size: doc_size,
            mono_family: mono.to_owned(),
            mono_size,
        }
    }

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bwliss-env-fonts-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn font_split_and_qfont_round_trip_like_envtool() {
        assert_eq!(
            font_split("Google Sans Display 11"),
            ("Google Sans Display".into(), 11.0)
        );
        assert_eq!(font_split("Inter 11.9"), ("Inter".into(), 11.0));
        assert_eq!(font_split("Cantarell"), ("Cantarell".into(), 0.0));
        assert_eq!(font_split("  "), ("".into(), 0.0));
        assert_eq!(font_split("11"), ("11".into(), 0.0));
        assert_eq!(
            qfont_parse("\"Fira Code,13,-1,5,400\""),
            ("Fira Code".into(), 13.0)
        );
        assert_eq!(qfont_parse(""), ("".into(), 0.0));
        assert_eq!(qfont_parse("monospace"), ("monospace".into(), 0.0));
        let rendered = qfont_format("Fira Code", 13.0);
        assert_eq!(
            rendered,
            "\"Fira Code,13,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\""
        );
        assert_eq!(qfont_parse(&rendered), ("Fira Code".into(), 13.0));
    }

    #[test]
    fn probe_fallback_chain_matches_envtool() {
        // gtk3 ini wins for the application role; gsettings supplies
        // document/monospace; qt sizes fill only their own roles.
        let sources = FontProbeSources {
            gtk3_font_name: Some("Cantarell 12".into()),
            gsettings_font_name: Some("Ignored 9".into()),
            gsettings_document_font_name: Some("Serif Body 13".into()),
            gsettings_monospace_font_name: Some("Fira Code 14".into()),
            qt6_general: Some("\"Qt General,15,-1,5,400\"".into()),
            qt6_fixed: Some("\"Qt Fixed,16,-1,5,400\"".into()),
        };
        assert_eq!(
            probe_fonts(&sources),
            settings("Cantarell", 12.0, "Serif Body", 13.0, "Fira Code", 14.0)
        );

        // No gtk3/gsettings application font: qt general supplies family
        // and size. Document family follows the gtk/gsettings application
        // family (empty here), not qt's, and document size folds with the
        // gtk/gsettings size (0 here), so it lands on the 11 default.
        let sources = FontProbeSources {
            qt6_general: Some("\"Qt General,15,-1,5,400\"".into()),
            qt6_fixed: Some("\"Qt Fixed,16,-1,5,400\"".into()),
            ..FontProbeSources::default()
        };
        let probed = probe_fonts(&sources);
        assert_eq!(probed.app_family, "Qt General");
        assert_eq!(probed.app_size, 15.0);
        assert_eq!(probed.document_family, "");
        assert_eq!(probed.document_size, 11.0);
        assert_eq!(probed.mono_family, "Qt Fixed");
        assert_eq!(probed.mono_size, 16.0);

        // Application family without a size takes the qt size; document
        // takes the application family and size.
        let sources = FontProbeSources {
            gsettings_font_name: Some("Named".into()),
            qt6_general: Some("\"Qt General,15,-1,5,400\"".into()),
            ..FontProbeSources::default()
        };
        let probed = probe_fonts(&sources);
        assert_eq!(probed.app_family, "Named");
        assert_eq!(probed.app_size, 15.0);
        assert_eq!(probed.document_family, "Named");
        assert_eq!(probed.document_size, 11.0);

        // Nothing anywhere: shipped defaults, empty families.
        assert_eq!(
            probe_fonts(&FontProbeSources::default()),
            settings("", 11.0, "", 11.0, "", 10.0)
        );
    }

    #[test]
    fn probe_reads_home_files_and_gsettings_sources() {
        let home = temp_home("probe");
        fs::create_dir_all(home.join(".config/gtk-3.0")).unwrap();
        fs::write(
            home.join(".config/gtk-3.0/settings.ini"),
            "[Settings]\ngtk-font-name=Gtk Three 13\ngtk-theme-name=Adwaita\n",
        )
        .unwrap();
        fs::create_dir_all(home.join(".config/qt6ct")).unwrap();
        fs::write(
            home.join(".config/qt6ct/qt6ct.conf"),
            "[Appearance]\nstyle=Fusion\n[Fonts]\ngeneral=\"Qt Gen,15,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\"\nfixed=\"Qt Fix,9,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\"\n",
        )
        .unwrap();
        let gsettings: HashMap<&str, &str> = [
            ("font-name", "Gsettings App 10"),
            ("document-font-name", "Doc Face 12"),
            ("monospace-font-name", "Mono Face 8"),
        ]
        .into_iter()
        .collect();
        let probed = probe_fonts_at(&home, &|key| gsettings.get(key).map(|v| v.to_string()));
        assert_eq!(
            probed,
            settings("Gtk Three", 13.0, "Doc Face", 12.0, "Mono Face", 8.0)
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn adoption_on_first_run_matches_env_adopt_fallbacks() {
        // Empty machine: application falls back to the interface font,
        // document to the application font, monospace to "monospace".
        let mut extra = Map::new();
        let probe = settings("", 0.0, "", 0.0, "", 0.0);
        assert!(adopt_into(&mut extra, &probe, "Allo Variable"));
        assert_eq!(
            extra.get("envAppFont").and_then(Value::as_str),
            Some("Allo Variable")
        );
        assert_eq!(
            extra.get("envAppFontSize").and_then(Value::as_f64),
            Some(11.0)
        );
        assert_eq!(
            extra.get("envDocumentFont").and_then(Value::as_str),
            Some("Allo Variable")
        );
        assert_eq!(
            extra.get("envDocumentFontSize").and_then(Value::as_f64),
            Some(11.0)
        );
        assert_eq!(
            extra.get("envMonoFont").and_then(Value::as_str),
            Some("monospace")
        );
        assert_eq!(
            extra.get("envMonoFontSize").and_then(Value::as_f64),
            Some(10.0)
        );
        assert_eq!(extra.get("envAdopted"), Some(&Value::Bool(true)));

        // A probed machine supplies every role directly.
        let mut extra = Map::new();
        let probe = settings("Cantarell", 12.0, "Serif", 13.0, "Fira Code", 14.0);
        assert!(adopt_into(&mut extra, &probe, "Allo Variable"));
        assert_eq!(
            extra.get("envAppFont").and_then(Value::as_str),
            Some("Cantarell")
        );
        assert_eq!(
            extra.get("envDocumentFont").and_then(Value::as_str),
            Some("Serif")
        );
        assert_eq!(
            extra.get("envMonoFont").and_then(Value::as_str),
            Some("Fira Code")
        );
        assert_eq!(
            extra.get("envMonoFontSize").and_then(Value::as_f64),
            Some(14.0)
        );
    }

    #[test]
    fn adoption_preserves_saved_keys_and_never_readopts() {
        // A preference file from before envAdopted existed: the user's
        // saved document font and mono size survive adoption untouched,
        // everything else is filled and the machine is marked adopted.
        let mut extra = Map::new();
        extra.insert("envDocumentFont".into(), Value::String("Mine Serif".into()));
        extra.insert("envMonoFontSize".into(), Value::from(17));
        extra.insert("keep".into(), Value::from(7));
        let probe = settings("Cantarell", 12.0, "Serif", 13.0, "Fira Code", 14.0);
        assert!(adopt_into(&mut extra, &probe, "Allo Variable"));
        assert_eq!(
            extra.get("envDocumentFont").and_then(Value::as_str),
            Some("Mine Serif")
        );
        assert_eq!(
            extra.get("envMonoFontSize").and_then(Value::as_f64),
            Some(17.0)
        );
        assert_eq!(
            extra.get("envAppFont").and_then(Value::as_str),
            Some("Cantarell")
        );
        assert_eq!(
            extra.get("envMonoFont").and_then(Value::as_str),
            Some("Fira Code")
        );
        assert_eq!(extra.get("keep"), Some(&Value::from(7)));
        assert!(is_adopted(&extra));

        // Once adopted, a later machine change is not re-adopted over the
        // user's settings (Lucid adopts only while !envAdopted).
        let changed = settings("Other", 9.0, "Other Doc", 9.0, "Other Mono", 9.0);
        assert!(!adopt_into(&mut extra, &changed, "Allo Variable"));
        assert_eq!(
            extra.get("envAppFont").and_then(Value::as_str),
            Some("Cantarell")
        );
        assert!(adoption_updates(&extra, &changed, "Allo Variable").is_empty());

        // Adopted sizes are what the size controls display.
        let look = LookConfig::default();
        assert_eq!(
            current_number_with(&look, &extra, "envMonoFontSize"),
            Some(17.0)
        );
        assert_eq!(
            current_number_with(&look, &extra, "envAppFontSize"),
            Some(12.0)
        );
    }

    #[test]
    fn resolved_settings_follow_the_sync_toggle() {
        let mut look = LookConfig::default();
        look.font_family = "Interface Face".into();
        let mut extra = Map::new();
        extra.insert("envAppFont".into(), Value::String("Separate App".into()));
        extra.insert("envDocumentFont".into(), Value::String("Doc Face".into()));
        extra.insert("envMonoFont".into(), Value::String("Mono Face".into()));
        extra.insert("envMonoFontSize".into(), Value::from(13));
        let resolved = resolved_settings(&look, &extra);
        assert_eq!(resolved.app_family, "Separate App");
        assert_eq!(resolved.document_family, "Doc Face");
        assert_eq!(resolved.mono_family, "Mono Face");
        assert_eq!(resolved.mono_size, 13.0);

        extra.insert("envFontSync".into(), Value::Bool(true));
        let resolved = resolved_settings(&look, &extra);
        assert_eq!(resolved.app_family, "Interface Face");
        assert_eq!(
            resolved.app_description().as_deref(),
            Some("Interface Face 11")
        );
    }

    #[test]
    fn apply_writes_gtk_qt_and_gsettings_like_envtool() {
        let home = temp_home("apply");
        // Existing GTK 3 file with unrelated content and a comment: only
        // the font line changes. gtk2 keeps its other lines.
        fs::create_dir_all(home.join(".config/gtk-3.0")).unwrap();
        fs::write(
            home.join(".config/gtk-3.0/settings.ini"),
            "[Settings]\ngtk-theme-name=Adwaita\n# keep me\ngtk-font-name=Old 10\n\n[Other]\nx=1\n",
        )
        .unwrap();
        fs::write(home.join(".gtkrc-2.0"), "gtk-theme-name=\"Adwaita\"\n").unwrap();
        // Existing qt6ct config; qt5ct absent and must not be conjured.
        fs::create_dir_all(home.join(".config/qt6ct")).unwrap();
        fs::write(
            home.join(".config/qt6ct/qt6ct.conf"),
            "[Appearance]\nstyle=Fusion\nicon_theme=Adwaita\n",
        )
        .unwrap();

        let resolved = settings("Cantarell", 12.0, "Serif", 13.0, "Fira Code", 14.0);
        let mut calls: Vec<(String, String)> = Vec::new();
        let touched = apply_font_settings(
            &resolved,
            FontApplyScopes {
                gtk: true,
                qt: true,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert_eq!(touched, ["gsettings", "gtk2", "gtk3", "gtk4", "qt6ct"]);
        assert_eq!(
            calls,
            [
                ("font-name".to_owned(), "Cantarell 12".to_owned()),
                ("document-font-name".to_owned(), "Serif 13".to_owned()),
                ("monospace-font-name".to_owned(), "Fira Code 14".to_owned()),
            ]
        );
        let gtk3 = fs::read_to_string(home.join(".config/gtk-3.0/settings.ini")).unwrap();
        assert!(gtk3.contains("gtk-theme-name=Adwaita"), "{gtk3}");
        assert!(gtk3.contains("# keep me"), "{gtk3}");
        assert!(gtk3.contains("gtk-font-name=Cantarell 12"), "{gtk3}");
        assert!(gtk3.contains("[Other]\nx=1"), "{gtk3}");
        let gtk4 = fs::read_to_string(home.join(".config/gtk-4.0/settings.ini")).unwrap();
        assert_eq!(gtk4, "[Settings]\ngtk-font-name=Cantarell 12\n");
        let gtk2 = fs::read_to_string(home.join(".gtkrc-2.0")).unwrap();
        assert!(gtk2.contains("gtk-theme-name=\"Adwaita\""), "{gtk2}");
        assert!(gtk2.contains("gtk-font-name=\"Cantarell 12\""), "{gtk2}");
        let qt6 = fs::read_to_string(home.join(".config/qt6ct/qt6ct.conf")).unwrap();
        assert!(
            qt6.contains("[Appearance]\nstyle=Fusion\nicon_theme=Adwaita"),
            "{qt6}"
        );
        assert!(qt6.contains("[Fonts]"), "{qt6}");
        assert!(
            qt6.contains("general=\"Cantarell,12,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\""),
            "{qt6}"
        );
        assert!(
            qt6.contains("fixed=\"Fira Code,14,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\""),
            "{qt6}"
        );
        assert!(!home.join(".config/qt5ct/qt5ct.conf").exists());

        // Re-applying the same settings touches no file again.
        let mut calls: Vec<(String, String)> = Vec::new();
        let touched = apply_font_settings(
            &resolved,
            FontApplyScopes {
                gtk: true,
                qt: true,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert_eq!(touched, ["gsettings"]);
        assert_eq!(calls.len(), 3);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn theme_variant_matches_envql_candidate_rules() {
        let installed =
            |names: &'static [&'static str]| move |candidate: &str| names.contains(&candidate);
        // adw-gtk3-dark's light build is the bare stem.
        assert_eq!(
            theme_variant("adw-gtk3-dark", false, &installed(&["adw-gtk3"])).as_deref(),
            Some("adw-gtk3")
        );
        assert_eq!(
            theme_variant("adw-gtk3-dark", false, &installed(&["adw-gtk3-light"])).as_deref(),
            Some("adw-gtk3-light")
        );
        // Case of the matched word maps to the replacement word.
        assert_eq!(
            theme_variant("FairyWren_Dark", false, &installed(&["FairyWren_Light"])).as_deref(),
            Some("FairyWren_Light")
        );
        // No suffix: bare, underscore-capitalised and hyphen-capitalised.
        assert_eq!(
            theme_variant("Adwaita", true, &installed(&["Adwaita_Dark"])).as_deref(),
            Some("Adwaita_Dark")
        );
        assert_eq!(
            theme_variant("Adwaita", true, &installed(&["Adwaita-dark"])).as_deref(),
            Some("Adwaita-dark")
        );
        // Nothing installed, empty and non-ASCII names never resolve.
        assert_eq!(theme_variant("Adwaita", true, &installed(&[])), None);
        assert_eq!(theme_variant("", true, &installed(&["-dark"])), None);
        assert_eq!(
            theme_variant("Thème", true, &installed(&["Thème-dark"])),
            None
        );
    }

    #[test]
    fn theme_apply_writes_scheme_and_variants_like_envtool() {
        let home = temp_home("theme-apply");
        fs::create_dir_all(home.join(".config/gtk-3.0")).unwrap();
        fs::write(
            home.join(".config/gtk-3.0/settings.ini"),
            "[Settings]\ngtk-theme-name=adw-gtk3-dark\ngtk-application-prefer-dark-theme=1\n",
        )
        .unwrap();

        let resolved = EnvThemeSettings {
            dark: false,
            gtk_theme: Some("adw-gtk3".to_owned()),
            icon_theme: Some("MacTahoe-light".to_owned()),
        };
        let mut calls: Vec<(String, String)> = Vec::new();
        let touched = apply_theme_settings(
            &resolved,
            FontApplyScopes {
                gtk: true,
                qt: true,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert!(touched.contains(&"gsettings"), "{touched:?}");
        assert!(touched.contains(&"gtk3"), "{touched:?}");
        assert!(touched.contains(&"gtk4"), "{touched:?}");
        // Live channel first, theme bounce last.
        assert_eq!(
            calls[0],
            ("color-scheme".to_owned(), "prefer-light".to_owned())
        );
        assert_eq!(
            calls[1],
            ("icon-theme".to_owned(), "MacTahoe-light".to_owned())
        );
        assert_eq!(
            calls[calls.len() - 2],
            ("gtk-theme".to_owned(), String::new())
        );
        assert_eq!(
            calls[calls.len() - 1],
            ("gtk-theme".to_owned(), "adw-gtk3".to_owned())
        );
        let gtk3 = fs::read_to_string(home.join(".config/gtk-3.0/settings.ini")).unwrap();
        assert!(gtk3.contains("gtk-theme-name=adw-gtk3"), "{gtk3}");
        assert!(
            gtk3.contains("gtk-application-prefer-dark-theme=0"),
            "{gtk3}"
        );
        assert!(
            gtk3.contains("gtk-icon-theme-name=MacTahoe-light"),
            "{gtk3}"
        );

        // GTK scope off: only the live gsettings channel is written.
        let mut calls: Vec<(String, String)> = Vec::new();
        apply_theme_settings(
            &resolved,
            FontApplyScopes {
                gtk: false,
                qt: true,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert!(calls.iter().all(|(key, _)| key != "gtk-theme"), "{calls:?}");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn theme_resolution_follows_scheme_and_shell_mode() {
        let home = temp_home("theme-resolve");
        // Installed variants: adw-gtk3 (light stem) + adw-gtk3-dark.
        fs::create_dir_all(home.join(".themes/adw-gtk3")).unwrap();
        fs::create_dir_all(home.join(".themes/adw-gtk3-dark")).unwrap();
        // Synthetic icon name so the real /usr/share/icons cannot make
        // the resolution nondeterministic.
        fs::create_dir_all(home.join(".local/share/icons/BwlissTestIcon-dark")).unwrap();
        fs::write(
            home.join(".local/share/icons/BwlissTestIcon-dark/index.theme"),
            "[Icon Theme]\n",
        )
        .unwrap();
        fs::create_dir_all(home.join(".local/share/icons/BwlissTestIcon")).unwrap();
        fs::write(
            home.join(".local/share/icons/BwlissTestIcon/index.theme"),
            "[Icon Theme]\n",
        )
        .unwrap();

        let mut extra = Map::new();
        extra.insert(
            "envGtkTheme".to_owned(),
            Value::String("adw-gtk3-dark".to_owned()),
        );
        extra.insert(
            "envIconTheme".to_owned(),
            Value::String("BwlissTestIcon-dark".to_owned()),
        );

        // Explicit light: variants resolve to the light builds.
        extra.insert("envThemeMode".to_owned(), Value::String("light".to_owned()));
        let resolved = resolved_theme_settings(&extra, &home);
        assert!(!resolved.dark);
        assert_eq!(resolved.gtk_theme.as_deref(), Some("adw-gtk3"));
        assert_eq!(resolved.icon_theme.as_deref(), Some("BwlissTestIcon"));

        // Auto follows the saved shell mode.
        extra.insert("envThemeMode".to_owned(), Value::String("auto".to_owned()));
        extra.insert("colorMode".to_owned(), Value::String("dark".to_owned()));
        let resolved = resolved_theme_settings(&extra, &home);
        assert!(resolved.dark);
        assert_eq!(resolved.gtk_theme, None);
        assert_eq!(resolved.icon_theme, None);

        // Auto + follow-the-wallpaper: current_mode file wins.
        extra.insert("autoColorMode".to_owned(), Value::Bool(true));
        fs::create_dir_all(home.join(".cache")).unwrap();
        fs::write(home.join(".cache/current_mode"), "light").unwrap();
        let resolved = resolved_theme_settings(&extra, &home);
        assert!(!resolved.dark);
        assert_eq!(resolved.gtk_theme.as_deref(), Some("adw-gtk3"));

        // No adopted themes saved: names stay untouched, and with no
        // shell mode anywhere the default is dark.
        let _ = fs::remove_file(home.join(".cache/current_mode"));
        let bare = resolved_theme_settings(&Map::new(), &home);
        assert!(bare.dark);
        assert_eq!(bare.gtk_theme, None);
        assert_eq!(bare.icon_theme, None);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn apply_scopes_and_empty_roles_match_envtool() {
        let home = temp_home("scopes");
        fs::create_dir_all(home.join(".config/qt6ct")).unwrap();
        fs::write(
            home.join(".config/qt6ct/qt6ct.conf"),
            "[Fonts]\ngeneral=\"Old,10\"\n",
        )
        .unwrap();

        // Both scopes off: files untouched, gsettings still written for
        // every non-empty role; an empty application family writes no
        // font-name and no GTK/Qt application font.
        let resolved = settings("", 11.0, "Serif", 13.0, "Fira Code", 14.0);
        let mut calls: Vec<(String, String)> = Vec::new();
        let touched = apply_font_settings(
            &resolved,
            FontApplyScopes {
                gtk: false,
                qt: false,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert_eq!(touched, ["gsettings"]);
        assert_eq!(
            calls,
            [
                ("document-font-name".to_owned(), "Serif 13".to_owned()),
                ("monospace-font-name".to_owned(), "Fira Code 14".to_owned()),
            ]
        );
        assert!(!home.join(".config/gtk-3.0/settings.ini").exists());
        assert_eq!(
            fs::read_to_string(home.join(".config/qt6ct/qt6ct.conf")).unwrap(),
            "[Fonts]\ngeneral=\"Old,10\"\n"
        );

        // Qt scope on with an empty application family: only the fixed
        // font is written into the existing qt6ct file.
        let mut calls: Vec<(String, String)> = Vec::new();
        let touched = apply_font_settings(
            &resolved,
            FontApplyScopes {
                gtk: false,
                qt: true,
            },
            &home,
            &mut |key, value| calls.push((key.to_owned(), value.to_owned())),
        );
        assert_eq!(touched, ["gsettings", "qt6ct"]);
        let qt6 = fs::read_to_string(home.join(".config/qt6ct/qt6ct.conf")).unwrap();
        assert!(qt6.contains("general=\"Old,10\""), "{qt6}");
        assert!(
            qt6.contains("fixed=\"Fira Code,14,-1,5,400,0,0,0,0,0,0,0,0,0,0,1,,0,0\""),
            "{qt6}"
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn font_apply_queue_serializes_and_coalesces_to_latest() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        // A fake apply that records entry order, tracks concurrency, and
        // holds the worker briefly so later submits queue up behind it.
        let applied: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let queue = FontApplyQueue::spawn({
            let applied = Arc::clone(&applied);
            let in_flight = Arc::clone(&in_flight);
            let max_in_flight = Arc::clone(&max_in_flight);
            move |job: &FontApplyJob| {
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_in_flight.fetch_max(now, Ordering::SeqCst);
                applied
                    .lock()
                    .unwrap()
                    .push(job.settings.app_family.clone());
                std::thread::sleep(Duration::from_millis(80));
                in_flight.fetch_sub(1, Ordering::SeqCst);
            }
        });
        let scopes = FontApplyScopes {
            gtk: true,
            qt: true,
        };
        let submit = |family: &str| {
            queue.submit(
                settings(family, 11.0, "Doc", 11.0, "Mono", 10.0),
                EnvThemeSettings::default(),
                scopes,
                PathBuf::from("/home/test"),
            )
        };

        submit("First");
        // Wait until the worker has entered the first apply, then queue
        // two more snapshots behind it: the middle one must coalesce
        // away and the newest must land last.
        let deadline = Instant::now() + Duration::from_secs(5);
        while applied.lock().unwrap().is_empty() {
            assert!(Instant::now() < deadline, "first apply never started");
            std::thread::sleep(Duration::from_millis(5));
        }
        submit("Stale");
        submit("Latest");
        let deadline = Instant::now() + Duration::from_secs(5);
        while applied.lock().unwrap().len() < 2 {
            assert!(
                Instant::now() < deadline,
                "latest apply never ran: {applied:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // Give any wrongly-uncoalesced extra apply a chance to appear.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            max_in_flight.load(Ordering::SeqCst),
            1,
            "applies overlapped"
        );
        assert_eq!(
            *applied.lock().unwrap(),
            ["First".to_owned(), "Latest".to_owned()],
            "middle snapshot must coalesce away; latest must land last"
        );
    }

    /// Real-bus round trip: probe through `gsettings get`, apply through
    /// `gsettings set`, against whatever private session bus and private
    /// HOME/dconf the caller provides. Ignored by default so a plain
    /// `cargo test` never touches the host session; run it under a private
    /// bus (see the module docs) with `--ignored`.
    #[test]
    #[ignore = "needs a private session bus and private HOME/dconf"]
    fn real_gsettings_probe_apply_round_trip() {
        let home = home_dir().expect("private HOME for this test");
        let resolved = settings("Cantarell", 12.0, "Serif", 13.0, "Fira Code", 14.0);
        let touched = apply_font_settings_real(
            &resolved,
            FontApplyScopes {
                gtk: true,
                qt: false,
            },
            &home,
        );
        assert!(touched.contains(&"gsettings"), "{touched:?}");
        let probed = probe_fonts_at(&home, &gsettings_get);
        assert_eq!(probed.document_family, "Serif");
        assert_eq!(probed.document_size, 13.0);
        assert_eq!(probed.mono_family, "Fira Code");
        assert_eq!(probed.mono_size, 14.0);
        // The application role probes from the gtk3 file apply just wrote.
        assert_eq!(probed.app_family, "Cantarell");
        assert_eq!(probed.app_size, 12.0);
        assert_eq!(gsettings_get("font-name").as_deref(), Some("Cantarell 12"));
    }
}
