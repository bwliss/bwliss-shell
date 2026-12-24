// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher query state, ranked desktop results and the Lucid search modes.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::apps::{AppIndex, DesktopEntry};
use crate::icons::IconAsset;
use crate::kit::KitClient;
use crate::look::LookConfig;
use crate::preferences::Preferences;
use crate::prefs_schema;

pub const MAX_QUERY_CHARS: usize = 200;
pub const VISIBLE_ROWS: usize = 7;
pub const MAX_RECENT_APPS: usize = 5;
pub const MAX_FREQUENT_APPS: usize = 5;
const MAX_RECENT_STORED: usize = 16;
const MAX_USAGE_BYTES: u64 = 64 * 1024;
const MAX_CLIPBOARD_ROWS: usize = 300;
const MAX_EMOJI_ROWS: usize = 48;
const MAX_CLIPBOARD_BYTES: u64 = 512 * 1024;
const MAX_DESKTOP_ACTION_BYTES: u64 = 256 * 1024;

pub const EMBEDDED_ICON: &str = "\u{2022}";
/// Glyph marker used by the calculator result card. The painter recognises
/// this value and draws the row in display type; it survives the wayland
/// bridge through `LauncherRow::glyph` without changing `LauncherRow`.
pub const CALC_GLYPH: &str = "calculate";
/// Trailing-value prefix carrying the Return action label ("Open", "Copy",
/// "Switch", "Settings", "Browser", "Run", "Terminal") through
/// `LauncherResult::trailing` and `LauncherRow::trailing`.
pub const TRAILING_HINT_PREFIX: &str = "hint:";

mod modes;
pub use modes::*;
mod commands;
pub use commands::*;
mod data;
pub use data::*;
mod scoring;
pub use scoring::*;
mod search;
pub use search::*;
mod calc;
pub use calc::*;
mod results;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherTheme {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// The built-in catalogue from Lucid `Prefs.builtinThemes`.
#[must_use]
pub fn builtin_themes() -> Vec<LauncherTheme> {
    [
        ("matugen", "Matugen", "Colors generated from your wallpaper"),
        (
            "pywal",
            "Pywal",
            "Wallpaper colors via pywal's classic palette",
        ),
        (
            "catppuccin-mocha",
            "Catppuccin Mocha",
            "Soothing pastel dark theme",
        ),
        ("gruvbox", "Gruvbox", "Retro groove warm palette"),
        ("nightfox", "Nightfox", "Deep navy with muted blue accents"),
        ("nord", "Nord", "Arctic blue-grey palette"),
        ("tokyo-night", "Tokyo Night", "Dark blues and violets"),
        (
            "colour",
            "Your colour",
            "A palette built from one colour you pick",
        ),
    ]
    .into_iter()
    .map(|(id, name, description)| LauncherTheme {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
    })
    .collect()
}

#[derive(Clone, Debug)]
pub struct ClipboardEntry {
    pub id: String,
    pub preview: String,
    pub subtitle: String,
    pub glyph: String,
    pub mime: Option<String>,
    /// Decoded preview for image entries (cliphist binary payload,
    /// downscaled for the row badge); `None` for text/other entries or
    /// when decoding was skipped/failed.
    pub thumb: Option<std::sync::Arc<IconAsset>>,
}

impl PartialEq for ClipboardEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.preview == other.preview
            && self.subtitle == other.subtitle
            && self.glyph == other.glyph
            && self.mime == other.mime
            && match (&self.thumb, &other.thumb) {
                (None, None) => true,
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiEntry {
    pub glyph: String,
    pub name: String,
    pub keywords: String,
}

/// The immersive wallpaper picker's layout and key behaviour (Lucid
/// `Prefs.wallpaperPickerStyle` and friends, Settings → Theme →
/// "Wallpaper picker"). Values are stored normalised to Lucid's keys so a
/// saved preference round-trips unchanged; unknown values fall back to the
/// Lucid defaults (strip, left/right arrows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WallpaperPickerConfig {
    /// `"strip" | "pills" | "tiles" | "bento"`.
    pub style: String,
    /// `"sides"` (left/right) or `"updown"`.
    pub picker_keys: String,
    /// Pills: `"uniform" | "full" | "wave"`.
    pub pills_shape: String,
    /// Strip: `"soft" | "normal" | "steep"`.
    pub strip_steps: String,
    /// Strip: neighbours shown on each side (2 or 3).
    pub strip_sides: u32,
    /// Tiles: grid rows (2..=5).
    pub tiles_rows: u32,
    /// Tiles: `"square" | "wide"`.
    pub tiles_aspect: String,
    /// Bento: `"small" | "medium" | "large"`.
    pub bento_hero: String,
    /// Bento: keep the two wallpapers before the selected one at the edge.
    pub bento_prev: bool,
    /// `"horizontal"` (sideways touchpad swipes scroll the strip; the
    /// wheel falls back) or `"vertical"` (up/down scrolling).
    pub scroll_axis: String,
}

impl Default for WallpaperPickerConfig {
    fn default() -> Self {
        Self {
            style: "strip".to_owned(),
            picker_keys: "sides".to_owned(),
            pills_shape: "uniform".to_owned(),
            strip_steps: "normal".to_owned(),
            strip_sides: 2,
            tiles_rows: 2,
            tiles_aspect: "square".to_owned(),
            bento_hero: "medium".to_owned(),
            bento_prev: true,
            scroll_axis: "horizontal".to_owned(),
        }
    }
}

impl WallpaperPickerConfig {
    #[must_use]
    pub fn is_tiles(&self) -> bool {
        self.style == "tiles"
    }

    #[must_use]
    pub fn keys_updown(&self) -> bool {
        self.picker_keys == "updown"
    }

    /// Hero share of the panel width for the bento layout (Lucid
    /// `WallpaperBento.heroShare`).
    #[must_use]
    pub fn bento_hero_share(&self) -> f32 {
        match self.bento_hero.as_str() {
            "small" => 0.28,
            "large" => 0.45,
            _ => 0.34,
        }
    }

    /// Strip neighbour width shares (Lucid `Dock.wallSteps`): mid and small
    /// as shares of the hero width.
    #[must_use]
    pub fn strip_step_shares(&self) -> (f32, f32) {
        match self.strip_steps.as_str() {
            "soft" => (0.82, 0.64),
            "steep" => (0.56, 0.30),
            _ => (0.70, 0.44),
        }
    }

    #[must_use]
    pub fn tiles_rows_clamped(&self) -> u32 {
        self.tiles_rows.clamp(2, 5)
    }

    /// Read the picker keys from `Preferences.extra`, falling back to
    /// Lucid's saved `prefs.json` (never written) per key.
    #[must_use]
    pub fn from_preferences(prefs: &Preferences) -> Self {
        let mut config = Self::default();
        let choice = |key: &str| -> Option<String> {
            prefs
                .extra
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    lucid_prefs_value(key).and_then(|value| value.as_str().map(str::to_owned))
                })
        };
        if let Some(style) = choice("wallpaperPickerStyle") {
            if ["strip", "pills", "tiles", "bento"].contains(&style.as_str()) {
                config.style = style;
            }
        }
        if let Some(keys) = choice("wallpaperPickerKeys") {
            if ["sides", "updown"].contains(&keys.as_str()) {
                config.picker_keys = keys;
            }
        }
        if let Some(axis) = choice("wallpaperScrollAxis") {
            if ["horizontal", "vertical"].contains(&axis.as_str()) {
                config.scroll_axis = axis;
            }
        }
        if let Some(shape) = choice("wallpaperPillsShape") {
            if ["uniform", "full", "wave"].contains(&shape.as_str()) {
                config.pills_shape = shape;
            }
        }
        if let Some(steps) = choice("wallpaperStripSteps") {
            if ["soft", "normal", "steep"].contains(&steps.as_str()) {
                config.strip_steps = steps;
            }
        }
        let number = |key: &str| -> Option<f64> {
            prefs
                .extra
                .get(key)
                .and_then(Value::as_f64)
                .or_else(|| lucid_prefs_value(key).and_then(|value| value.as_f64()))
        };
        if let Some(sides) = number("wallpaperStripSides") {
            config.strip_sides = if (sides.round() as i64) == 3 { 3 } else { 2 };
        }
        if let Some(rows) = number("wallpaperTilesRows") {
            config.tiles_rows = (rows.round() as i64).clamp(2, 5) as u32;
        }
        if let Some(aspect) = choice("wallpaperTilesAspect") {
            if ["square", "wide"].contains(&aspect.as_str()) {
                config.tiles_aspect = aspect;
            }
        }
        if let Some(hero) = choice("wallpaperBentoHero") {
            if ["small", "medium", "large"].contains(&hero.as_str()) {
                config.bento_hero = hero;
            }
        }
        let prev = prefs
            .extra
            .get("wallpaperBentoPrev")
            .and_then(Value::as_bool)
            .or_else(|| lucid_prefs_value("wallpaperBentoPrev").and_then(|value| value.as_bool()));
        if let Some(prev) = prev {
            config.bento_prev = prev;
        }
        config
    }
}

/// Result and search preferences fed from `LookConfig` and `Preferences.extra`.
#[derive(Clone, Debug, PartialEq)]
pub struct LauncherOptions {
    pub frequent_first: bool,
    pub calculator: bool,
    pub settings_results: bool,
    pub windows: bool,
    pub app_actions: bool,
    pub app_descriptions: bool,
    pub web_row: bool,
    pub address_first: bool,
    pub power_search: bool,
    pub hidden_apps: Vec<String>,
    pub search_engine: SearchEngine,
    pub wallpaper_picker: WallpaperPickerConfig,
}

impl Default for LauncherOptions {
    fn default() -> Self {
        Self {
            frequent_first: true,
            calculator: true,
            settings_results: true,
            windows: true,
            app_actions: true,
            app_descriptions: false,
            web_row: true,
            address_first: true,
            power_search: true,
            hidden_apps: Vec::new(),
            search_engine: SearchEngine::DuckDuckGo,
            wallpaper_picker: WallpaperPickerConfig::default(),
        }
    }
}

impl LauncherOptions {
    /// Read the look-backed launcher switches (matches Lucid's defaults).
    #[must_use]
    pub fn from_look(look: &LookConfig) -> Self {
        let mut options = Self::default();
        options.update_from_look(look);
        options
    }

    pub fn update_from_look(&mut self, look: &LookConfig) {
        self.frequent_first = look.launcher.frequent_first;
        self.calculator = look.launcher.calculator;
        self.settings_results = look.launcher.settings_results;
        self.windows = look.launcher.windows;
        self.app_actions = look.launcher.app_actions;
        self.app_descriptions = look.launcher.app_descriptions;
        self.web_row = look.launcher.web_row;
        self.address_first = look.launcher.address_first;
        self.power_search = look.launcher.power_search;
    }

    /// Read Bwliss/Lucid extra preferences (`launcherHiddenApps`,
    /// `launcherSearchEngine`). Bwliss `Preferences.extra` wins; when a key is
    /// absent there, Lucid's `prefs.json` is read (never written) so migrating
    /// users keep their hidden applications and search engine.
    pub fn update_from_preferences(&mut self, prefs: &Preferences) {
        let hidden_value = prefs
            .extra
            .get("launcherHiddenApps")
            .cloned()
            .or_else(|| lucid_prefs_value("launcherHiddenApps"));
        if let Some(value) = hidden_value {
            self.hidden_apps = match value {
                Value::String(raw) => parse_hidden_apps_csv(&raw),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .flat_map(parse_hidden_apps_csv)
                    .collect(),
                _ => self.hidden_apps.clone(),
            };
        }
        let engine_value = prefs
            .extra
            .get("launcherSearchEngine")
            .cloned()
            .or_else(|| lucid_prefs_value("launcherSearchEngine"));
        if let Some(engine) = engine_value.as_ref().and_then(Value::as_str) {
            self.search_engine = SearchEngine::from_id(engine);
        }
        self.wallpaper_picker = WallpaperPickerConfig::from_preferences(prefs);
    }

    #[must_use]
    pub fn from_config(look: &LookConfig, prefs: &Preferences) -> Self {
        let mut options = Self::from_look(look);
        options.update_from_preferences(prefs);
        options
    }

    #[must_use]
    pub fn hidden_apps_csv(&self) -> String {
        self.hidden_apps.join(",")
    }

    pub fn set_hidden_apps_csv(&mut self, raw: &str) {
        self.hidden_apps = parse_hidden_apps_csv(raw);
    }

    #[must_use]
    pub fn is_hidden(&self, entry: &DesktopEntry) -> bool {
        if self.hidden_apps.is_empty() {
            return false;
        }
        let id = entry.id.to_ascii_lowercase();
        let base = normalize_desktop_base(&entry.id);
        self.hidden_apps
            .iter()
            .any(|hidden| hidden == &id || hidden == &base)
    }
}

/// One open window offered to the launcher's window search / `>windows` mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherWindow {
    /// Stable KitWM client id (decimal string or any opaque id understood by
    /// the compositor integration).
    pub id: String,
    pub title: String,
    /// Application id/class, matched against desktop entries for founder
    /// scoring and icons.
    pub app: String,
    /// Human-readable workspace label, e.g. `Workspace 2` or `music`.
    pub workspace: String,
    pub focused: bool,
    /// Lower is more recent (used after the focused penalty).
    pub focus_order: u32,
}

impl LauncherWindow {
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, app: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            app: app.into(),
            workspace: String::new(),
            focused: false,
            focus_order: 0,
        }
    }

    /// Build a launcher window from a polled Kit client snapshot.
    #[must_use]
    pub fn from_kit_client(client: &KitClient, order: usize) -> Self {
        let app = client
            .app_id
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "Window".to_owned());
        let title = client
            .title
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| app.clone());
        let workspace = client
            .tags
            .first()
            .copied()
            .filter(|tag| *tag > 0)
            .map(|tag| format!("Workspace {tag}"))
            .unwrap_or_default();
        Self {
            id: client.id.to_string(),
            title,
            app,
            workspace,
            focused: client.focused,
            focus_order: order as u32,
        }
    }

    #[must_use]
    pub fn display_subtitle(&self) -> String {
        let app = if self.app.trim().is_empty() {
            "Window"
        } else {
            self.app.trim()
        };
        let workspace = self.workspace.trim();
        if workspace.is_empty() {
            app.to_owned()
        } else {
            format!("{app} · {workspace}")
        }
    }
}

// ---------------------------------------------------------------------------
// Configure System search catalogue
// ---------------------------------------------------------------------------

struct SettingsPageEntry {
    slug: &'static str,
    title: &'static str,
    blurb: &'static str,
    icon: &'static str,
    group: &'static str,
    keys: &'static str,
}

const SETTINGS_PAGE_CATALOG: &[SettingsPageEntry] = &[
    SettingsPageEntry { slug: "users", title: "Users and Accounts", blurb: "Who may sign in to this machine, what they are called and what they are allowed to do", icon: "account_circle", group: "Account", keys: "user account password avatar login admin sudo accounts" },
    SettingsPageEntry { slug: "general", title: "General", blurb: "Size, shape, colour and motion across the whole shell", icon: "tune", group: "Appearance", keys: "style islands notches osd accent darkness surface tint motion animation speed font scale typography interface size zoom smaller bigger density" },
    SettingsPageEntry { slug: "appearance", title: "Appearance", blurb: "Global size, shape and motion for Bwliss", icon: "palette", group: "Appearance", keys: "ui scale corners rounding motion jelly wobble global" },
    SettingsPageEntry { slug: "glass", title: "Glass", blurb: "How far the desktop shows through the shell, the terminal and your windows", icon: "blur_on", group: "Appearance", keys: "blur transparency opacity translucent frosted kitty terminal windows" },
    SettingsPageEntry { slug: "theme", title: "Theme and Appearance", blurb: "Colour schemes, wallpapers and themes you import", icon: "wallpaper", group: "Appearance", keys: "colour color scheme wallpaper picker arrow keys live video animated mp4 decoder matugen pywal catppuccin gruvbox nord dark light mode import" },
    SettingsPageEntry { slug: "colours", title: "Colours", blurb: "How Matugen and Your colour build a palette, the applications that follow it, and templates of your own", icon: "format_color_fill", group: "Appearance", keys: "matugen style scheme contrast your colour hex picker templates apps render variables accent punch" },
    SettingsPageEntry { slug: "palettes", title: "Palettes", blurb: "A gallery of colour schemes, and themes from a repo or a file", icon: "colors", group: "Appearance", keys: "gallery schemes base16 base24 tinted import repo file editor export hue saturation" },
    SettingsPageEntry { slug: "environment", title: "Environment", blurb: "Cursors, icons, fonts and application themes, across GTK, Qt and Hyprland alike", icon: "format_paint", group: "Appearance", keys: "cursor icons icon set gravity simplified flat legacy gtk qt fonts application theme" },
    SettingsPageEntry { slug: "bar", title: "Bar", blurb: "The status bar, its modules and how they open", icon: "toolbar", group: "Desktop", keys: "status height margin spacing modules workspaces clock media tray system popup full hover auto-hide autohide corners edit mode arrange move drag join layout" },
    SettingsPageEntry { slug: "dock", title: "Dock", blurb: "The dock, its icons and how it behaves", icon: "dock_to_bottom", group: "Desktop", keys: "icons size magnify autohide dynamic hiding pinned running indicators tooltips windows notch radius corners rounding padding inset edit mode move handle" },
    SettingsPageEntry { slug: "launcher", title: "Launcher", blurb: "The search panel the dock opens into: how wide it is, how its results read, and what it looks through", icon: "search", group: "Desktop", keys: "launcher search spotlight apps results width density rows chips modes prefix engine web emoji run clipboard calculator frequent recent hidden applications windows actions settings address power" },
    SettingsPageEntry { slug: "widgets", title: "Widgets", blurb: "Cards you place on the desktop and arrange yourself", icon: "widgets", group: "Desktop", keys: "desktop cards clock calendar weather presets layouts panel edit mode" },
    SettingsPageEntry { slug: "windows", title: "Windows", blurb: "How KitWM draws your windows, tiles them and hands them the focus", icon: "select_window", group: "Desktop", keys: "kitwm hyprland gaps exclusive zone reserved distance shell bar dock borders border colour rounding corners shadow dim tiling layout dwindle master scrolling focus follow mouse cursor resize snap animations" },
    SettingsPageEntry { slug: "compositor", title: "Compositor", blurb: "KitWM, titlebars and Hyprland-style session behaviour", icon: "computer", group: "Desktop", keys: "kit kitwm compositor blur frost passes radius noise animations maximize genie transition gaps layout master cursor" },
    SettingsPageEntry { slug: "titlebar", title: "Titlebars", blurb: "The macOS-style header above every window: traffic lights, app icon, title, layout and per-window rules", icon: "top_panel_open", group: "Desktop", keys: "titlebar title bar window decoration traffic lights close minimize maximize app icon drag snap layout height radius outline shadow font weight variable opacity blur" },
    SettingsPageEntry { slug: "contextmenus", title: "Context Menus", blurb: "Wine's right-click menus in After Effects: surface, type, spacing, hover and submenu arrows", icon: "menu", group: "Desktop", keys: "context menu right click wine after effects adobe popup rounded material 3 font family size weight row height hover pill submenu arrow border radius" },
    SettingsPageEntry { slug: "genie", title: "Genie", blurb: "The funnel that carries a window into its dock icon, and every value it is built from", icon: "wand_stars", group: "Desktop", keys: "genie animation minimize maximize restore dock funnel duration fold unfold curvature strips opacity" },
    SettingsPageEntry { slug: "workspaces", title: "Special Workspaces", blurb: "Your music, chat, to-do list and a scratchpad, each one key away and gone again with the same key", icon: "workspaces", group: "Desktop", keys: "special scratchpad music chat todo sysmon" },
    SettingsPageEntry { slug: "capture", title: "Screenshots and Recording", blurb: "What a capture leaves behind, where it goes, and how the screen recorder works", icon: "screenshot_region", group: "Desktop", keys: "screenshot screen capture lucidshot print region window record recording video gif ocr text colour color picker pin pinned markup annotate edit folder clipboard countdown encoder frame rate" },
    SettingsPageEntry { slug: "keybinds", title: "Keybinds", blurb: "Every Kit shortcut: change one, switch it off or add your own", icon: "keyboard", group: "Desktop", keys: "shortcuts hotkeys keys bindings hyprland super binds" },
    SettingsPageEntry { slug: "input", title: "Input", blurb: "Keyboard layouts and key repeat, the mouse, the touchpad and its gestures", icon: "mouse", group: "Devices", keys: "keyboard layout layouts xkb caps lock repeat numlock mouse pointer speed acceleration touchpad tap natural scroll gestures swipe" },
    SettingsPageEntry { slug: "displays", title: "Displays", blurb: "Every screen this machine has: resolution, refresh rate, scale, how they are arranged and which one the shell sits on", icon: "desktop_windows", group: "Devices", keys: "monitor monitors screen resolution refresh rate scale vrr arrangement displays" },
    SettingsPageEntry { slug: "sound", title: "Sound", blurb: "Which speakers play and which microphone listens, what each application is using, and how loud any of it is", icon: "volume_up", group: "Devices", keys: "audio volume speakers microphone output input devices combined several multiple outputs at once system sounds chime usb bluetooth charger battery screenshot camera" },
    SettingsPageEntry { slug: "network", title: "Network", blurb: "Wi-Fi, wired, VPN and how this machine gets its address", icon: "wifi", group: "Devices", keys: "wifi wi-fi ethernet vpn dns ip proxy internet wireless" },
    SettingsPageEntry { slug: "bluetooth", title: "Bluetooth and Devices", blurb: "The radio, what it is paired with, and the phone you connect to it", icon: "bluetooth", group: "Devices", keys: "devices pair headphones bt" },
    SettingsPageEntry { slug: "kdeconnect", title: "Phone", blurb: "Your phone on this machine over KDE Connect: files, notifications, clipboard and a remote", icon: "smartphone", group: "Devices", keys: "phone kde connect files notifications clipboard remote android" },
    SettingsPageEntry { slug: "startup", title: "Startup", blurb: "Apps opened when you log in, system autostart and environment variables", icon: "start", group: "System", keys: "autostart login apps open at login run startup environment variables env xdg session" },
    SettingsPageEntry { slug: "notifications", title: "Notifications", blurb: "Popups, quiet hours, sound and which applications may interrupt you", icon: "notifications", group: "System", keys: "popups toasts do not disturb dnd quiet hours sound muted apps caps lock num lock microphone history grouping reply" },
    SettingsPageEntry { slug: "idle", title: "Idle and Sleep", blurb: "What happens when you walk away: dimming, locking, screen off and suspend", icon: "bedtime", group: "System", keys: "sleep suspend lock dim screen off hypridle caffeine keep awake" },
    SettingsPageEntry { slug: "datetime", title: "Date and Time", blurb: "Where you are, the clock, and its timers", icon: "schedule", group: "System", keys: "clock time zone location 24 hour seconds week monday sunday units metric imperial celsius fahrenheit temperature wind mph timer pomodoro focus break alarm world" },
    SettingsPageEntry { slug: "storage", title: "Storage", blurb: "What fills your drives, what could go, and the drives themselves", icon: "hard_drive", group: "System", keys: "disk space storage usage free full clean cleanup cache trash duplicates large files drives ssd health smart trim mount" },
    SettingsPageEntry { slug: "power", title: "Power", blurb: "Battery, performance profile and what this machine does when you stop using it", icon: "power_settings_new", group: "System", keys: "battery profile suspend brightness performance saver dim percentage" },
    SettingsPageEntry { slug: "lock", title: "Lockscreen", blurb: "The lock screen, what it shows and how unlocking is protected", icon: "lock", group: "System", keys: "lockscreen lock screen password unlock media notifications blur pam" },
    SettingsPageEntry { slug: "search", title: "Search", blurb: "Find any setting across every page", icon: "search", group: "System", keys: "search settings find configure" },
    SettingsPageEntry { slug: "about", title: "About", blurb: "Version and credits for this Bwliss pilot", icon: "info", group: "System", keys: "version update upgrade install release beta restart lucid credits" },
];

fn settings_page_entry(slug: &str) -> Option<&'static SettingsPageEntry> {
    SETTINGS_PAGE_CATALOG
        .iter()
        .find(|entry| entry.slug == slug)
}

/// Search Configure System pages and controls. Page hits carry the page slug;
/// control hits carry both the page slug and the control key in
/// [`LauncherResult::settings_key`].
fn search_settings_results(query: &str, limit: usize) -> Vec<LauncherResult> {
    let normalized = prefs_schema::normalize_search(query);
    let words: Vec<&str> = normalized
        .split_whitespace()
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() || limit == 0 {
        return Vec::new();
    }

    struct Hit {
        score: i32,
        order: usize,
        result: LauncherResult,
    }
    let mut hits = Vec::new();
    let mut order = 0usize;

    for (page_index, page) in SETTINGS_PAGE_CATALOG.iter().enumerate() {
        let title = prefs_schema::normalize_search(page.title);
        let group = prefs_schema::normalize_search(page.group);
        let keys = prefs_schema::normalize_search(page.keys);
        let blurb = prefs_schema::normalize_search(page.blurb);
        let hay = format!("{title} {group} {keys} {blurb}");
        if !words.iter().all(|word| hay.contains(word)) {
            continue;
        }
        let mut score = 40;
        if title.starts_with(&normalized) {
            score = 200;
        } else if title
            .split_whitespace()
            .any(|word| word.starts_with(&normalized))
        {
            score = 140;
        } else if title.contains(&normalized) {
            score = 100;
        } else if keys.contains(&normalized) {
            score = 70;
        }
        // Prefer earlier page order on ties via a tiny deterministic penalty.
        score -= page_index as i32 / 100;
        let mut row = LauncherResult::row_kind(
            LauncherResultKind::Setting,
            page.title,
            page.blurb,
            Some(page.icon),
            LauncherAction::OpenSettingsPage(page.slug.to_owned()),
        )
        .with_hint("Settings");
        row.settings_page = Some(page.slug.to_owned());
        hits.push(Hit {
            score,
            order,
            result: row,
        });
        order += 1;
    }

    for hit in prefs_schema::search_settings(query) {
        if hit.key.is_empty() {
            continue;
        }
        let page = settings_page_entry(hit.page_slug);
        let (title, blurb, icon) = page
            .map(|page| (page.title, page.blurb, page.icon))
            .unwrap_or(("Settings", "Configure System", "settings"));
        let subtitle = if hit.description.trim().is_empty() {
            format!("{title} · Settings")
        } else {
            format!("{title} · {}", hit.description.trim())
        };
        let mut row = LauncherResult::row_kind(
            LauncherResultKind::Setting,
            hit.title,
            subtitle,
            Some(icon),
            LauncherAction::OpenSettingsPage(hit.page_slug.to_owned()),
        )
        .with_hint("Settings");
        row.settings_page = Some(hit.page_slug.to_owned());
        row.settings_key = Some(hit.key.to_owned());
        hits.push(Hit {
            score: hit.score - 5,
            order,
            result: row,
        });
        order += 1;
        let _ = blurb;
    }

    hits.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.order.cmp(&right.order))
    });
    hits.truncate(limit);
    hits.into_iter().map(|hit| hit.result).collect()
}

// ---------------------------------------------------------------------------
// Mixed-height launcher scroll metrics
// ---------------------------------------------------------------------------

/// Row geometry derived from `LookConfig`, shared by the model's scroll math
/// and the painter's layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherRowMetrics {
    pub scale: f32,
    pub row_one: f32,
    pub row_two: f32,
    pub row_header: f32,
    pub row_calc: f32,
    pub row_gap: f32,
    pub list_pad: f32,
    pub lead_slot: f32,
    pub edge_space: f32,
    pub between_space: f32,
    pub pad: f32,
    pub mode_h: f32,
    pub mode_gap: f32,
    pub search_h: f32,
    pub content_gap: f32,
    pub footer_h: f32,
}

impl Default for LauncherRowMetrics {
    fn default() -> Self {
        Self::from_look(&LookConfig::default())
    }
}

impl LauncherRowMetrics {
    #[must_use]
    pub fn from_look(look: &LookConfig) -> Self {
        let scale = look.launcher.content_scale.clamp(0.8, 1.4);
        let px = |value: f32| look.dp(value * scale);
        let dense = look.launcher.density != "comfortable";
        let row_one = px(if dense { 48.0 } else { 56.0 });
        let edge_space = look.dp(16.0 * scale).round();
        let lead_slot = look
            .dp(24.0)
            .max(px(40.0).min((row_one - look.dp(8.0)).max(0.0)))
            .round();
        Self {
            scale,
            row_one,
            row_two: px(if dense { 62.0 } else { 72.0 }),
            row_header: px(if dense { 32.0 } else { 38.0 }),
            row_calc: px(if dense { 84.0 } else { 96.0 }),
            row_gap: look.dp(if dense { 2.0 } else { 4.0 }),
            list_pad: look.dp(8.0),
            lead_slot,
            edge_space,
            between_space: look.dp(12.0 * scale).round(),
            pad: px(LAUNCHER_PAD_VALUE).max(8.0),
            mode_h: if look.launcher.mode_bar {
                px(38.0)
            } else {
                0.0
            },
            mode_gap: if look.launcher.mode_bar {
                px(10.0)
            } else {
                0.0
            },
            search_h: px(56.0),
            content_gap: look.dp(12.0),
            footer_h: px(22.0),
        }
    }
}

const LAUNCHER_PAD_VALUE: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherScrollbar {
    pub offset: f32,
    pub max_offset: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub thumb_y: f32,
    pub thumb_h: f32,
    pub track_h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LauncherScrollWindow {
    /// Index into `results` of the first visible row.
    pub start: usize,
    /// Exclusive end index into `results`.
    pub end: usize,
    pub indices: Vec<usize>,
    /// Current pixel scroll offset within the full result list.
    pub offset: f32,
    pub max_offset: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    /// Height of every result row in `results` order.
    pub row_heights: Vec<f32>,
    /// Top of every result row relative to list content start.
    pub row_tops: Vec<f32>,
    pub scrollbar: Option<LauncherScrollbar>,
}

impl LauncherScrollWindow {
    #[must_use]
    pub fn visible<'a>(&self, results: &'a [LauncherResult]) -> Vec<(usize, &'a LauncherResult)> {
        self.indices
            .iter()
            .filter_map(|index| results.get(*index).map(|result| (*index, result)))
            .collect()
    }
}

fn result_has_visible_subtitle(result: &LauncherResult, options: &LauncherOptions) -> bool {
    if result.app_entry.is_some() && !options.app_descriptions {
        return false;
    }
    !result.subtitle.trim().is_empty()
}

/// Height of one result row using the same rules as the painter.
#[must_use]
pub fn launcher_result_height(
    result: &LauncherResult,
    options: &LauncherOptions,
    metrics: &LauncherRowMetrics,
) -> f32 {
    if result.header {
        metrics.row_header
    } else if result.is_calc() {
        metrics.row_calc
    } else if result_has_visible_subtitle(result, options) {
        metrics.row_two
    } else {
        metrics.row_one
    }
}

/// Compute the clamped scroll offset that keeps `selected_row` visible.
#[must_use]
pub fn scroll_offset_for_selection(
    row_heights: &[f32],
    gap: f32,
    bottom_pad: f32,
    selected_row: Option<usize>,
    current_offset: f32,
    viewport_height: f32,
) -> f32 {
    let count = row_heights.len();
    if count == 0 {
        return 0.0;
    }
    let viewport = viewport_height.max(1.0);
    let mut tops = Vec::with_capacity(count);
    let mut y = 0.0;
    for height in row_heights {
        tops.push(y);
        y += *height + gap;
    }
    let content_height = (y - gap).max(0.0) + bottom_pad;
    let max_offset = (content_height - viewport).max(0.0);
    let mut offset = current_offset.clamp(0.0, max_offset);
    if let Some(row) = selected_row.filter(|row| *row < count) {
        let top = tops[row];
        let bottom = top + row_heights[row];
        if top < offset {
            offset = top;
        } else if bottom > offset + viewport {
            offset = bottom - viewport;
        }
    }
    offset.clamp(0.0, max_offset)
}

/// Pure mixed-height scroll math shared by the launcher model and painter.
#[must_use]
pub fn launcher_scroll_window(
    row_heights: &[f32],
    row_result_indices: &[usize],
    gap: f32,
    bottom_pad: f32,
    viewport_height: f32,
    selected_result_index: Option<usize>,
    current_offset: f32,
    max_rows: usize,
) -> LauncherScrollWindow {
    let count = row_heights.len();
    if count == 0 {
        return LauncherScrollWindow {
            start: 0,
            end: 0,
            indices: Vec::new(),
            offset: 0.0,
            max_offset: 0.0,
            content_height: 0.0,
            viewport_height: 0.0,
            row_heights: Vec::new(),
            row_tops: Vec::new(),
            scrollbar: None,
        };
    }
    let viewport = viewport_height.max(1.0);
    let mut tops = Vec::with_capacity(count);
    let mut y = 0.0;
    for height in row_heights {
        tops.push(y);
        y += *height + gap;
    }
    let raw_height = (y - gap).max(0.0);
    let content_height = raw_height + bottom_pad;
    let max_offset = (content_height - viewport).max(0.0);
    let selected_row = selected_result_index.and_then(|wanted| {
        row_result_indices
            .iter()
            .position(|candidate| *candidate == wanted)
            .or(Some(wanted.min(count.saturating_sub(1))))
    });
    let offset = scroll_offset_for_selection(
        row_heights,
        gap,
        bottom_pad,
        selected_row,
        current_offset,
        viewport,
    );
    let visible_top = offset;
    let visible_bottom = offset + viewport;
    let mut visible_positions: Vec<usize> = (0..count)
        .filter(|position| {
            let top = tops[*position];
            let bottom = top + row_heights[*position];
            top >= visible_top - 0.001 && bottom <= visible_bottom + 0.001
        })
        .collect();
    if visible_positions.is_empty() {
        visible_positions = (0..count)
            .filter(|position| {
                let top = tops[*position];
                let bottom = top + row_heights[*position];
                bottom > visible_top + 0.001 && top < visible_bottom - 0.001
            })
            .collect();
    }
    if let Some(selected) = selected_row {
        if !visible_positions.contains(&selected) {
            visible_positions.push(selected);
            visible_positions.sort_unstable();
        }
    }
    if max_rows > 0 && visible_positions.len() > max_rows {
        let anchor_position = selected_row
            .and_then(|selected| visible_positions.iter().position(|p| *p == selected))
            .unwrap_or(0);
        let start = anchor_position
            .saturating_sub(max_rows / 2)
            .min(visible_positions.len() - max_rows);
        visible_positions = visible_positions[start..start + max_rows].to_vec();
    }
    let indices: Vec<usize> = visible_positions
        .iter()
        .map(|position| row_result_indices[*position])
        .collect();
    let start = indices.first().copied().unwrap_or(0);
    let end = indices.last().map_or(0, |last| last + 1);
    let scrollbar = if content_height > viewport + 0.5 && max_offset > 0.0 {
        let track_h = viewport;
        let min_thumb = (track_h * 0.25).min(24.0).max(1.0);
        let thumb_h = (track_h * viewport / content_height)
            .max(min_thumb)
            .min(track_h);
        let thumb_y = if max_offset > 0.0 {
            (offset / max_offset) * (track_h - thumb_h).max(0.0)
        } else {
            0.0
        };
        Some(LauncherScrollbar {
            offset,
            max_offset,
            content_height,
            viewport_height: viewport,
            thumb_y,
            thumb_h,
            track_h,
        })
    } else {
        None
    };
    LauncherScrollWindow {
        start,
        end,
        indices,
        offset,
        max_offset,
        content_height,
        viewport_height: viewport,
        row_heights: row_heights.to_vec(),
        row_tops: tops,
        scrollbar,
    }
}

#[derive(Clone, Debug)]
pub struct Launcher {
    pub query: String,
    /// Shared edit caret/anchor byte indices into `query` (see glint's
    /// `text_input::TextEdit`), kept in sync by keyboard and pointer edits.
    query_cursor: usize,
    query_anchor: usize,
    query_history: glint::text_input::TextEditHistory,
    pub results: Vec<LauncherResult>,
    /// Index into [`Self::results`], always a selectable row when one exists.
    pub selected: usize,
    pub index: Option<AppIndex>,
    pub loading: bool,
    pub error: Option<String>,
    pub usage: LauncherUsage,
    pub wallpapers: Vec<PathBuf>,
    pub themes: Vec<LauncherTheme>,
    pub clipboard: Vec<ClipboardEntry>,
    pub clipboard_available: bool,
    pub clipboard_loaded: bool,
    pub emoji: Vec<EmojiEntry>,
    pub emoji_loaded: bool,
    pub current_wallpaper: Option<PathBuf>,
    pub current_theme: String,
    pub armed_power: Option<PowerAction>,
    pub options: LauncherOptions,
    pub windows: Vec<LauncherWindow>,
    /// Last scroll offset persisted by [`Self::ensure_selected_visible`].
    pub scroll_offset: f32,
    actions: HashMap<usize, Vec<DesktopAction>>,
}

impl Default for Launcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Launcher {
    #[must_use]
    pub fn new() -> Self {
        Self {
            query: String::new(),
            query_cursor: 0,
            query_anchor: 0,
            query_history: glint::text_input::TextEditHistory::default(),
            results: Vec::new(),
            selected: 0,
            index: None,
            loading: false,
            error: None,
            usage: LauncherUsage::default(),
            wallpapers: Vec::new(),
            themes: builtin_themes(),
            clipboard: Vec::new(),
            clipboard_available: false,
            clipboard_loaded: false,
            emoji: Vec::new(),
            emoji_loaded: false,
            current_wallpaper: None,
            current_theme: String::new(),
            armed_power: None,
            options: LauncherOptions::default(),
            windows: Vec::new(),
            scroll_offset: 0.0,
            actions: HashMap::new(),
        }
    }

    #[must_use]
    pub fn with_usage(usage: LauncherUsage) -> Self {
        let mut launcher = Self::new();
        launcher.usage = usage;
        launcher
    }

    /// Replace all launcher search options and recompute.
    pub fn set_options(&mut self, options: LauncherOptions) {
        self.options = options;
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    /// Apply look-backed preferences (called by the shell when preferences
    /// load or change). Extra preferences remain untouched.
    pub fn set_look(&mut self, look: &LookConfig) {
        self.options.update_from_look(look);
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    /// Apply extra preferences (`launcherHiddenApps`, `launcherSearchEngine`).
    pub fn set_preferences(&mut self, prefs: &Preferences) {
        let before_hidden = self.options.hidden_apps.clone();
        let before_engine = self.options.search_engine;
        let before_picker = self.options.wallpaper_picker.clone();
        self.options.update_from_preferences(prefs);
        if before_hidden != self.options.hidden_apps
            || before_engine != self.options.search_engine
            || before_picker != self.options.wallpaper_picker
        {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
    }

    /// Apply both `LookConfig` and `Preferences.extra` in one call.
    pub fn apply_preferences(&mut self, look: &LookConfig, prefs: &Preferences) {
        self.options.update_from_look(look);
        self.options.update_from_preferences(prefs);
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    pub fn set_hidden_apps(&mut self, apps: Vec<String>) {
        let mut hidden = Vec::new();
        for app in apps {
            for token in parse_hidden_apps_csv(&app) {
                if !hidden.contains(&token) {
                    hidden.push(token);
                }
            }
        }
        self.options.hidden_apps = hidden;
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    pub fn set_hidden_apps_csv(&mut self, csv: &str) {
        self.options.set_hidden_apps_csv(csv);
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    #[must_use]
    pub fn hidden_apps(&self) -> &[String] {
        &self.options.hidden_apps
    }

    #[must_use]
    pub fn hidden_apps_csv(&self) -> String {
        self.options.hidden_apps_csv()
    }

    /// Hide one indexed application by desktop base id, returning the stored
    /// id for settings persistence.
    pub fn hide_app(&mut self, entry_index: usize) -> Option<String> {
        let base = normalize_desktop_base(&self.index.as_ref()?.get(entry_index)?.id);
        if base.is_empty() {
            return None;
        }
        if !self.options.hidden_apps.contains(&base) {
            self.options.hidden_apps.push(base.clone());
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
        Some(base)
    }

    /// Remove one desktop base id from the hidden list.
    pub fn unhide_app(&mut self, id: &str) -> bool {
        let base = normalize_desktop_base(id);
        let before = self.options.hidden_apps.len();
        self.options
            .hidden_apps
            .retain(|candidate| candidate != &base);
        let changed = self.options.hidden_apps.len() != before;
        if changed {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
        changed
    }

    pub fn set_windows(&mut self, windows: Vec<LauncherWindow>) {
        self.windows = windows;
        let mode = self.mode();
        let shows_windows = mode == LauncherMode::Windows
            || (mode == LauncherMode::Apps
                && self.options.windows
                && (!self.filter_query().is_empty()
                    || matches!(self.selected_action(), Some(LauncherAction::FocusWindow(_)))));
        if shows_windows {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
    }

    /// Populate the window list straight from a polled Kit snapshot.
    pub fn set_kit_windows(&mut self, clients: &[KitClient]) {
        let windows = clients
            .iter()
            .enumerate()
            .map(|(order, client)| LauncherWindow::from_kit_client(client, order))
            .collect();
        self.set_windows(windows);
    }

    #[must_use]
    pub fn actions_for_entry(&self, entry_index: usize) -> &[DesktopAction] {
        self.actions
            .get(&entry_index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn refresh_desktop_actions(&mut self) {
        self.actions.clear();
        let Some(index) = self.index.as_ref() else {
            return;
        };
        for (entry_index, entry) in index.entries.iter().enumerate() {
            let actions = load_desktop_actions_for_entry(entry);
            if !actions.is_empty() {
                self.actions.insert(entry_index, actions);
            }
        }
    }

    #[must_use]
    pub fn mode(&self) -> LauncherMode {
        LauncherMode::for_query(&self.query)
    }

    #[must_use]
    pub fn filter_query(&self) -> &str {
        query_for(&self.query)
    }

    pub fn set_usage(&mut self, usage: LauncherUsage) {
        self.usage = usage;
        self.recompute();
    }

    pub fn apply_index(&mut self, index: AppIndex) {
        let previous = self.selected_action();
        self.index = Some(index);
        self.loading = false;
        self.error = None;
        self.refresh_desktop_actions();
        self.recompute_keep(previous);
    }

    pub fn begin_refresh(&mut self) {
        self.loading = true;
        self.error = None;
    }

    pub fn apply_error(&mut self, message: String) {
        self.loading = false;
        if self.index.is_none() {
            self.results.clear();
            self.selected = 0;
            self.error = Some(message);
        } else {
            eprintln!("Bwliss: launcher app refresh failed, using cached apps: {message}");
        }
    }

    pub fn set_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn clear_error(&mut self) {
        self.error = None;
    }

    pub fn set_mode(&mut self, mode: LauncherMode) {
        self.query = mode.prefix().to_owned();
        self.query_cursor = self.query.len();
        self.query_anchor = self.query_cursor;
        self.query_history = glint::text_input::TextEditHistory::default();
        self.scroll_offset = 0.0;
        self.recompute();
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.query_cursor = self.query.len();
        self.query_anchor = self.query_cursor;
        self.query_history = glint::text_input::TextEditHistory::default();
        self.selected = 0;
        self.scroll_offset = 0.0;
        self.recompute();
    }

    pub fn cycle_mode(&mut self, delta: i32) {
        let current = self.mode();
        let stops = LauncherMode::CYCLE;
        let at = stops
            .iter()
            .position(|mode| *mode == current)
            .map_or(0, |index| index as i32);
        let count = stops.len() as i32;
        let next = (at + delta).rem_euclid(count) as usize;
        self.set_mode(stops[next]);
    }

    pub fn back_to_apps(&mut self) {
        if self.mode() != LauncherMode::Apps || !self.query.is_empty() {
            self.set_mode(LauncherMode::Apps);
        }
    }

    pub fn select_entry(&mut self, entry_index: usize) -> bool {
        let Some(position) = self.results.iter().position(|result| {
            result.selectable && result.action == Some(LauncherAction::App(entry_index))
        }) else {
            return false;
        };
        self.selected = position;
        true
    }

    pub fn select_result_index(&mut self, result_index: usize) -> bool {
        let Some(result) = self.results.get(result_index) else {
            return false;
        };
        if !result.selectable {
            return false;
        }
        self.selected = result_index;
        true
    }

    pub fn reset_query(&mut self) {
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.query_history = glint::text_input::TextEditHistory::default();
        self.armed_power = None;
        self.scroll_offset = 0.0;
        self.recompute();
    }

    pub fn clear_query(&mut self) {
        if self.query.is_empty() {
            return;
        }
        self.armed_power = None;
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.scroll_offset = 0.0;
        self.recompute();
    }

    /// Restarts the query caret blink visible at `now_ms`.
    pub fn reset_query_blink(&mut self, now_ms: u64) {
        self.query_history.reset_blink(now_ms);
    }

    /// Whether the query caret is visible at `now_ms`.
    #[must_use]
    pub fn query_caret_visible_at(&self, now_ms: u64) -> bool {
        self.query_history.blink_visible_at(now_ms)
    }

    /// Notices the query caret phase at `now_ms`; true on a flip.
    pub fn tick_query_blink(&mut self, now_ms: u64) -> bool {
        self.query_history.tick_blink(now_ms)
    }

    /// Shared edit-state snapshot for the query field.
    #[must_use]
    pub fn query_edit(&self) -> glint::text_input::TextEdit {
        glint::text_input::TextEdit::from_parts_with_history(
            self.query.clone(),
            self.query_cursor,
            self.query_anchor,
            self.query_history.clone(),
        )
    }

    /// Stores an edited query/caret/selection. Returns whether the query
    /// text itself changed (cursor-only moves keep the result list intact).
    pub fn store_query_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (query, cursor, anchor) = edit.into_parts();
        let changed = query != self.query;
        self.query = query;
        self.query_cursor = cursor;
        self.query_anchor = anchor;
        self.query_history = history;
        if changed {
            self.armed_power = None;
            self.scroll_offset = 0.0;
            self.recompute();
        }
        changed
    }

    pub fn insert_text(&mut self, text: &str) {
        let mut changed = false;
        for ch in text.chars() {
            if self.query.chars().count() >= MAX_QUERY_CHARS {
                break;
            }
            if ch.is_control() || ch == '\u{7f}' {
                continue;
            }
            self.query.push(ch);
            changed = true;
        }
        if changed {
            self.query_cursor = self.query.len();
            self.query_anchor = self.query_cursor;
            self.armed_power = None;
            self.scroll_offset = 0.0;
            self.recompute();
        }
    }

    pub fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.query_cursor = self.query.len();
            self.query_anchor = self.query_cursor;
            self.armed_power = None;
            self.scroll_offset = 0.0;
            self.recompute();
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        let len = self.results.len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let selectable: Vec<usize> = self
            .results
            .iter()
            .enumerate()
            .filter_map(|(index, result)| result.selectable.then_some(index))
            .collect();
        if selectable.is_empty() {
            self.selected = 0;
            return;
        }
        let current = selectable
            .iter()
            .position(|index| *index == self.selected)
            .map_or(0, |position| position as i32);
        let count = selectable.len() as i32;
        let next = (current + delta).rem_euclid(count) as usize;
        self.selected = selectable[next];
    }

    /// Selectable result indices, in order (the picker's stepping order).
    #[must_use]
    pub fn selectable_indices(&self) -> Vec<usize> {
        self.results
            .iter()
            .enumerate()
            .filter_map(|(index, result)| result.selectable.then_some(index))
            .collect()
    }

    /// Step the selection by `delta` selectable rows, clamped at both ends
    /// (no wrap): the wallpaper picker's arrow behaviour in Lucid
    /// (`WallpaperSlots.step`). Returns whether the selection moved.
    pub fn step_selection_clamped(&mut self, delta: i32) -> bool {
        let selectable = self.selectable_indices();
        if selectable.is_empty() {
            return false;
        }
        let current = selectable
            .iter()
            .position(|index| *index == self.selected)
            .map_or(0, |position| position as i32);
        let next = (current + delta).clamp(0, selectable.len() as i32 - 1) as usize;
        let moved = selectable[next] != self.selected;
        self.selected = selectable[next];
        moved
    }

    /// Tiles-grid vertical step: one row inside the current column, never
    /// leaving the column (Lucid `WallpaperTiles.stepVertical`).
    pub fn step_selection_vertical(&mut self, delta: i32) -> bool {
        let rows = self.options.wallpaper_picker.tiles_rows_clamped() as i32;
        if rows <= 1 || delta == 0 {
            return false;
        }
        let selectable = self.selectable_indices();
        let Some(position) = selectable.iter().position(|index| *index == self.selected) else {
            return false;
        };
        let next = position as i32 + delta;
        if next < 0 || next as usize >= selectable.len() {
            return false;
        }
        if next / rows != position as i32 / rows {
            return false;
        }
        self.selected = selectable[next as usize];
        true
    }

    #[must_use]
    pub fn row_indices(&self) -> Vec<usize> {
        self.row_indices_for(VISIBLE_ROWS)
    }

    /// Rows that fit the current layout window, centred on the selection.
    #[must_use]
    pub fn row_indices_for(&self, max_rows: usize) -> Vec<usize> {
        if self.results.is_empty() || max_rows == 0 {
            return Vec::new();
        }
        let window = max_rows.min(VISIBLE_ROWS);
        let selected = self.selected.min(self.results.len() - 1);
        let half = window / 2;
        let max_start = self.results.len().saturating_sub(window);
        let start = selected.saturating_sub(half).min(max_start);
        (start..(start + window).min(self.results.len())).collect()
    }

    #[must_use]
    pub fn visible_results_for(&self, max_rows: usize) -> Vec<(usize, &LauncherResult)> {
        self.row_indices_for(max_rows)
            .into_iter()
            .filter_map(|index| self.results.get(index).map(|result| (index, result)))
            .collect()
    }

    /// Mixed-height viewport window for the current results. The offset is
    /// computed so the selected row is always visible, from `scroll_offset`
    /// (call [`Self::ensure_selected_visible`] to persist it).
    #[must_use]
    pub fn visible_window(
        &self,
        metrics: &LauncherRowMetrics,
        viewport_height: f32,
        max_rows: usize,
    ) -> LauncherScrollWindow {
        let heights: Vec<f32> = self
            .results
            .iter()
            .map(|result| launcher_result_height(result, &self.options, metrics))
            .collect();
        let indices: Vec<usize> = (0..self.results.len()).collect();
        let selected_result = self.selected_result_index();
        launcher_scroll_window(
            &heights,
            &indices,
            metrics.row_gap,
            metrics.list_pad,
            viewport_height,
            selected_result,
            self.scroll_offset,
            max_rows,
        )
    }

    /// Update [`Self::scroll_offset`] so the selected row stays in view for a
    /// viewport of `viewport_height` pixels with `metrics` row heights.
    pub fn ensure_selected_visible(
        &mut self,
        metrics: &LauncherRowMetrics,
        viewport_height: f32,
    ) -> LauncherScrollWindow {
        let window = self.visible_window(metrics, viewport_height, 0);
        self.scroll_offset = window.offset;
        window
    }

    /// Visible results for a mixed-height viewport, including the computed
    /// scroll offset and scrollbar metrics.
    #[must_use]
    pub fn visible_results_window(
        &self,
        metrics: &LauncherRowMetrics,
        viewport_height: f32,
        max_rows: usize,
    ) -> (Vec<(usize, &LauncherResult)>, LauncherScrollWindow) {
        let window = self.visible_window(metrics, viewport_height, max_rows);
        let visible = window
            .indices
            .iter()
            .filter_map(|index| self.results.get(*index).map(|result| (*index, result)))
            .collect();
        (visible, window)
    }

    #[must_use]
    pub fn result_count(&self) -> usize {
        self.results
            .iter()
            .filter(|result| result.selectable)
            .count()
    }

    #[must_use]
    pub fn settings_page_for_result(&self, result_index: usize) -> Option<&str> {
        self.results
            .get(result_index)
            .and_then(|result| result.settings_page.as_deref())
    }

    #[must_use]
    pub fn selected_settings_page(&self) -> Option<String> {
        self.selected_result_index().and_then(|result_index| {
            self.results
                .get(result_index)
                .and_then(|result| result.settings_page.clone())
        })
    }

    #[must_use]
    pub fn copy_text_for_result(&self, result_index: usize) -> Option<String> {
        let result = self.results.get(result_index)?;
        if let Some(action) = &result.action {
            match action {
                LauncherAction::CopyText(text) | LauncherAction::Emoji(text) => {
                    return Some(text.clone())
                }
                LauncherAction::Run {
                    command,
                    terminal: false,
                } => {
                    return Some(command.clone());
                }
                _ => {}
            }
        }
        result.copy_text.clone()
    }

    #[must_use]
    pub fn selected_copy_text(&self) -> Option<String> {
        let result_index = self.selected_result_index()?;
        self.copy_text_for_result(result_index)
    }

    #[must_use]
    pub fn selected_result_index(&self) -> Option<usize> {
        self.results
            .get(self.selected)
            .filter(|result| result.selectable)
            .map(|_| self.selected)
    }

    #[must_use]
    pub fn selected_action(&self) -> Option<LauncherAction> {
        self.selected_result_index()
            .and_then(|index| self.results.get(index))
            .and_then(|result| result.action.clone())
    }

    #[must_use]
    pub fn action_for_result_index(&self, result_index: usize) -> Option<LauncherAction> {
        self.results
            .get(result_index)
            .filter(|result| result.selectable)
            .and_then(|result| result.action.clone())
    }

    #[must_use]
    pub fn entry_for_result(&self, entry_index: usize) -> Option<&DesktopEntry> {
        self.index.as_ref().and_then(|index| index.get(entry_index))
    }

    pub fn launch_argv_for(&self, entry_index: usize) -> Result<Vec<String>, String> {
        let entry = self
            .entry_for_result(entry_index)
            .ok_or_else(|| "application is no longer available".to_owned())?;
        entry
            .launch_argv()
            .map_err(|err| format!("cannot prepare launch command: {err}"))
    }

    pub fn record_launch(&mut self, entry_index: usize) {
        let Some(entry) = self
            .index
            .as_ref()
            .and_then(|index| index.get(entry_index))
            .cloned()
        else {
            return;
        };
        self.usage.record(&entry);
        let selected = self.selected_action();
        self.recompute_keep(selected);
    }

    pub fn set_wallpapers(&mut self, wallpapers: Vec<PathBuf>) {
        self.wallpapers = wallpapers;
        if self.mode() == LauncherMode::Wallpapers {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
    }

    pub fn set_environment(&mut self, wallpaper: Option<PathBuf>, theme: String) {
        let changed = self.current_wallpaper != wallpaper || self.current_theme != theme;
        self.current_wallpaper = wallpaper;
        self.current_theme = theme;
        if changed && matches!(self.mode(), LauncherMode::Wallpapers | LauncherMode::Themes) {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
    }

    pub fn set_clipboard(&mut self, entries: Result<Vec<ClipboardEntry>, String>) {
        self.clipboard_loaded = true;
        match entries {
            Ok(entries) => {
                self.clipboard_available = true;
                self.clipboard = entries;
            }
            Err(err) => {
                self.clipboard_available = false;
                self.clipboard.clear();
                if !err.contains("not installed") && !err.contains("unavailable") {
                    eprintln!("Bwliss: launcher clipboard: {err}");
                }
            }
        }
        if self.mode() == LauncherMode::Clipboard {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
    }

    pub fn set_emoji(&mut self, entries: Result<Vec<EmojiEntry>, String>) {
        self.emoji_loaded = true;
        match entries {
            Ok(entries) => self.emoji = entries,
            Err(err) => {
                self.emoji.clear();
                eprintln!("Bwliss: launcher emoji: {err}");
            }
        }
        if self.mode() == LauncherMode::Emoji {
            self.recompute();
        }
    }

    pub fn set_armed_power(&mut self, action: Option<PowerAction>) {
        if self.armed_power == action {
            return;
        }
        self.armed_power = action;
        for result in &mut self.results {
            if let Some(LauncherAction::Power(power)) = &result.action {
                let armed = self.armed_power == Some(*power) && power.risky();
                if self.armed_power == Some(*power) {
                    if let Some(confirm) = power.confirm_label() {
                        result.subtitle = format!("Press Return again to {confirm}");
                    }
                } else {
                    result.subtitle = power.description().to_owned();
                }
                if result.kind == LauncherResultKind::Power {
                    result.trailing = hint_trailing(if armed { "Confirm" } else { "Run" });
                }
            }
        }
    }

    #[must_use]
    pub fn empty_label(&self) -> Option<String> {
        if self.error.is_some() {
            return None;
        }
        match self.mode() {
            LauncherMode::Apps => None,
            LauncherMode::Commands => Some("No commands found".to_owned()),
            LauncherMode::Clipboard => {
                if !self.clipboard_loaded {
                    Some("Loading clipboard history…".to_owned())
                } else if !self.clipboard_available {
                    Some("Clipboard history is off".to_owned())
                } else if self.clipboard.is_empty() {
                    Some("Nothing copied yet".to_owned())
                } else {
                    Some("Nothing matches that".to_owned())
                }
            }
            LauncherMode::Wallpapers => Some(if self.filter_query().is_empty() {
                "No wallpapers found".to_owned()
            } else {
                "Nothing matches that".to_owned()
            }),
            LauncherMode::Themes => Some(if self.filter_query().is_empty() {
                "No themes found".to_owned()
            } else {
                "Nothing matches that".to_owned()
            }),
            LauncherMode::Power => Some("No power actions found".to_owned()),
            LauncherMode::Web => Some("Type what to search for".to_owned()),
            LauncherMode::Run => Some("Type a command line to run".to_owned()),
            LauncherMode::Emoji => {
                if !self.emoji_loaded {
                    Some("Loading emoji…".to_owned())
                } else if self.emoji.is_empty() {
                    Some("Emoji data unavailable".to_owned())
                } else {
                    Some("No emoji match".to_owned())
                }
            }
            LauncherMode::Windows => Some(if self.windows.is_empty() {
                "No open windows".to_owned()
            } else {
                "No windows match".to_owned()
            }),
        }
    }

    #[must_use]
    pub fn empty_hint(&self) -> Option<String> {
        if self.error.is_some() {
            return None;
        }
        match self.mode() {
            LauncherMode::Clipboard if self.clipboard_loaded && !self.clipboard_available => {
                Some("Install cliphist and what you copy is kept for you.".to_owned())
            }
            LauncherMode::Clipboard if self.clipboard_available => {
                Some("Anything you copy from here on shows up in this list.".to_owned())
            }
            LauncherMode::Wallpapers
                if self.wallpapers.is_empty() && self.filter_query().is_empty() =>
            {
                Some("Add images to ~/Pictures/Wallpapers or set wallpaperFolder.".to_owned())
            }
            LauncherMode::Apps if self.index.as_ref().is_none_or(|index| index.is_empty()) => {
                Some("Try a shorter word, or start with one of these:".to_owned())
            }
            _ => None,
        }
    }

    fn recompute(&mut self) {
        let selected = None;
        self.recompute_keep(selected);
    }

    fn recompute_keep(&mut self, keep: Option<LauncherAction>) {
        self.results = self.build_results();
        self.selected = if let Some(action) = keep {
            self.results
                .iter()
                .position(|result| result.selectable && result.action.as_ref() == Some(&action))
                .unwrap_or_else(|| self.first_selectable())
        } else {
            self.first_selectable()
        };
        self.error = None;
    }

    fn first_selectable(&self) -> usize {
        self.results
            .iter()
            .position(|result| result.selectable)
            .unwrap_or(0)
    }

    /// Optimistically removes a clipboard entry by id and recomputes results.
    pub fn remove_clipboard_entry(&mut self, id: &str) -> bool {
        let before = self.clipboard.len();
        self.clipboard.retain(|entry| entry.id != id);
        let removed = self.clipboard.len() != before;
        if removed && self.mode() == LauncherMode::Clipboard {
            let selected = self.selected_action();
            self.recompute_keep(selected);
        }
        removed
    }

    /// Delete-key action for the selected clipboard row.
    #[must_use]
    pub fn selected_clipboard_remove(&self) -> Option<LauncherAction> {
        let action = self.selected_action()?;
        match action {
            LauncherAction::ClipboardCopy { id, .. } if self.mode() == LauncherMode::Clipboard => {
                Some(LauncherAction::ClipboardRemove(id))
            }
            _ => None,
        }
    }
}

fn same_file(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[cfg(test)]
mod tests;
