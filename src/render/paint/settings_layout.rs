// SPDX-License-Identifier: LicenseRef-Unknown
//! Configure System page models, layout and hit testing.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    General,
    Appearance,
    Glass,
    Theme,
    Colours,
    Palettes,
    Environment,
    Bar,
    Dock,
    Launcher,
    Widgets,
    Windows,
    Compositor,
    Titlebar,
    ContextMenus,
    Genie,
    Workspaces,
    Capture,
    Keybinds,
    Input,
    Monitors,
    Users,
    Audio,
    Network,
    Bluetooth,
    KdeConnect,
    Startup,
    Notifications,
    Idle,
    DateTime,
    Storage,
    Power,
    Lock,
    Search,
    About,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 35] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Glass,
        SettingsPage::Theme,
        SettingsPage::Colours,
        SettingsPage::Palettes,
        SettingsPage::Environment,
        SettingsPage::Bar,
        SettingsPage::Dock,
        SettingsPage::Launcher,
        SettingsPage::Widgets,
        SettingsPage::Windows,
        SettingsPage::Compositor,
        SettingsPage::Titlebar,
        SettingsPage::ContextMenus,
        SettingsPage::Genie,
        SettingsPage::Workspaces,
        SettingsPage::Capture,
        SettingsPage::Keybinds,
        SettingsPage::Input,
        SettingsPage::Monitors,
        SettingsPage::Users,
        SettingsPage::Audio,
        SettingsPage::Network,
        SettingsPage::Bluetooth,
        SettingsPage::KdeConnect,
        SettingsPage::Startup,
        SettingsPage::Notifications,
        SettingsPage::Idle,
        SettingsPage::DateTime,
        SettingsPage::Storage,
        SettingsPage::Power,
        SettingsPage::Lock,
        SettingsPage::Search,
        SettingsPage::About,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Glass => "glass",
            Self::Theme => "theme",
            Self::Colours => "colours",
            Self::Palettes => "palettes",
            Self::Environment => "environment",
            Self::Bar => "bar",
            Self::Dock => "dock",
            Self::Launcher => "launcher",
            Self::Widgets => "widgets",
            Self::Windows => "windows",
            Self::Compositor => "compositor",
            Self::Titlebar => "titlebar",
            Self::ContextMenus => "contextmenus",
            Self::Genie => "genie",
            Self::Workspaces => "workspaces",
            Self::Capture => "capture",
            Self::Keybinds => "keybinds",
            Self::Input => "input",
            Self::Monitors => "displays",
            Self::Users => "users",
            Self::Audio => "sound",
            Self::Network => "network",
            Self::Bluetooth => "bluetooth",
            Self::KdeConnect => "kdeconnect",
            Self::Startup => "startup",
            Self::Notifications => "notifications",
            Self::Idle => "idle",
            Self::DateTime => "datetime",
            Self::Storage => "storage",
            Self::Power => "power",
            Self::Lock => "lock",
            Self::Search => "search",
            Self::About => "about",
        }
    }

    pub fn from_slug(slug: &str) -> Self {
        match slug {
            "appearance" => Self::Appearance,
            "glass" => Self::Glass,
            "theme" | "wallpaper" | "wallpapers" => Self::Theme,
            "colours" | "colors" | "color" | "colour" => Self::Colours,
            "palettes" | "palette" => Self::Palettes,
            "environment" | "env" => Self::Environment,
            "bar" | "bar-layout" => Self::Bar,
            "dock" => Self::Dock,
            "launcher" => Self::Launcher,
            "widgets" => Self::Widgets,
            "windows" | "window" => Self::Windows,
            "compositor" | "kit" | "kitwm" | "hyprland" => Self::Compositor,
            "titlebar" | "titlebars" => Self::Titlebar,
            "contextmenus" | "contextmenu" | "context-menu" | "context-menus" => {
                Self::ContextMenus
            }
            "genie" => Self::Genie,
            "workspaces" | "workspace" => Self::Workspaces,
            "capture" | "screenshots" | "screenshot" => Self::Capture,
            "keybinds" | "keybinds-page" => Self::Keybinds,
            "input" => Self::Input,
            "displays" | "monitors" | "monitor" | "display" => Self::Monitors,
            "users" | "accounts" | "account" => Self::Users,
            "sound" | "audio" => Self::Audio,
            "network" | "wifi" | "wi-fi" => Self::Network,
            "bluetooth" | "bt" => Self::Bluetooth,
            "kdeconnect" | "kde-connect" | "phone" => Self::KdeConnect,
            "startup" | "autostart" => Self::Startup,
            "notifications" | "notification" => Self::Notifications,
            "idle" | "sleep" => Self::Idle,
            "datetime" | "date-time" | "date" | "time" | "clock" => Self::DateTime,
            "storage" | "disks" => Self::Storage,
            "power" | "battery" => Self::Power,
            "lock" | "lockscreen" | "lock-screen" => Self::Lock,
            "search" => Self::Search,
            "about" => Self::About,
            "general" => Self::General,
            _ => Self::General,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Glass => "Glass",
            Self::Theme => "Theme and Appearance",
            Self::Colours => "Colours",
            Self::Palettes => "Palettes",
            Self::Environment => "Environment",
            Self::Bar => "Bar",
            Self::Dock => "Dock",
            Self::Launcher => "Launcher",
            Self::Widgets => "Widgets",
            Self::Windows => "Windows",
            Self::Compositor => "Compositor",
            Self::Titlebar => "Titlebars",
            Self::ContextMenus => "Context Menus",
            Self::Genie => "Genie",
            Self::Workspaces => "Special Workspaces",
            Self::Capture => "Screenshots and Recording",
            Self::Keybinds => "Keybinds",
            Self::Input => "Input",
            Self::Monitors => "Displays",
            Self::Users => "Users and Accounts",
            Self::Audio => "Sound",
            Self::Network => "Network",
            Self::Bluetooth => "Bluetooth and Devices",
            Self::KdeConnect => "Phone",
            Self::Startup => "Startup",
            Self::Notifications => "Notifications",
            Self::Idle => "Idle and Sleep",
            Self::DateTime => "Date and Time",
            Self::Storage => "Storage",
            Self::Power => "Power",
            Self::Lock => "Lockscreen",
            Self::Search => "Search",
            Self::About => "About",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::General => "How Bwliss looks and behaves on this desktop.",
            Self::Appearance => "Global size, shape and motion for Bwliss.",
            Self::Glass => "One level for the desktop, with a separate setting for Files.",
            Self::Theme => "Colour schemes, wallpapers and themes you import.",
            Self::Colours => "How Matugen and Your colour build a palette, and which applications follow it.",
            Self::Palettes => "A gallery of colour schemes, and themes from a repo or a file.",
            Self::Environment => "Cursors, icons, fonts and application themes across GTK, Qt and the compositor.",
            Self::Bar => "The status bar, its modules and how they open.",
            Self::Dock => "The floating dock, its magnification and how icons appear.",
            Self::Launcher => "The Spotlight launcher panel, its modes and results.",
            Self::Widgets => "Cards you place on the desktop and arrange yourself.",
            Self::Windows => "How KitWM draws your windows, tiles them and hands them the focus.",
            Self::Compositor => "KitWM, titlebars and Hyprland-style session behaviour.",
            Self::Titlebar => "The header above every window: controls, app icon, title, layout and per-window rules.",
            Self::ContextMenus => "Wine's right-click menus drawn with Material surfaces, type and hover pills.",
            Self::Genie => "The funnel that carries a window into its dock icon, and every value it is built from.",
            Self::Workspaces => "Your music, chat, to-do list and scratchpad, each one key away and gone again with the same key.",
            Self::Capture => "What a capture leaves behind, where it goes, and how the screen recorder works.",
            Self::Keybinds => "Every shortcut: change one, switch it off or add your own.",
            Self::Input => "Keyboard layouts and key repeat, the mouse, the touchpad and its gestures.",
            Self::Monitors => "Every screen this machine has: resolution, scale, arrangement and refresh rate.",
            Self::Users => "Who may sign in to this machine, what they are called and what they are allowed to do.",
            Self::Audio => "Which speakers play and which microphone listens, what each application uses, and how loud.",
            Self::Network => "Wi-Fi, wired, VPN and how this machine gets its address.",
            Self::Bluetooth => "The radio, what it is paired with, and the phone you connect to it.",
            Self::KdeConnect => "Your phone on this machine over KDE Connect: files, notifications, clipboard and a remote.",
            Self::Startup => "Apps opened when you log in, system autostart and environment variables.",
            Self::Notifications => "Choose how incoming notifications appear and how long they stay.",
            Self::Idle => "What happens when you walk away: dimming, locking, screen off and suspend.",
            Self::DateTime => "Where you are, the clock, and its timers.",
            Self::Storage => "What fills your drives, what could go, and the drives themselves.",
            Self::Power => "Battery, performance profile and what this machine does when you stop using it.",
            Self::Lock => "The lock screen, what it shows and how unlocking is protected.",
            Self::Search => "Find any setting across every page.",
            Self::About => "Version and credits for this Bwliss pilot.",
        }
    }
}

/// Rail order and grouping mirror Lucid's settings pages.
pub const PAGES: [(SettingsPage, &str, &str); 35] = [
    (SettingsPage::Users, "Account", "account_circle"),
    (SettingsPage::General, "Appearance", "tune"),
    (SettingsPage::Appearance, "Appearance", "palette"),
    (SettingsPage::Glass, "Appearance", "blur_on"),
    (SettingsPage::Theme, "Appearance", "wallpaper"),
    (SettingsPage::Colours, "Appearance", "format_color_fill"),
    (SettingsPage::Palettes, "Appearance", "colors"),
    (SettingsPage::Environment, "Appearance", "format_paint"),
    (SettingsPage::Bar, "Desktop", "toolbar"),
    (SettingsPage::Dock, "Desktop", "dock_to_bottom"),
    (SettingsPage::Launcher, "Desktop", "search"),
    (SettingsPage::Widgets, "Desktop", "widgets"),
    (SettingsPage::Windows, "Desktop", "select_window"),
    (SettingsPage::Compositor, "Desktop", "computer"),
    (SettingsPage::Titlebar, "Desktop", "top_panel_open"),
    (SettingsPage::ContextMenus, "Desktop", "menu"),
    (SettingsPage::Genie, "Desktop", "wand_stars"),
    (SettingsPage::Workspaces, "Desktop", "workspaces"),
    (SettingsPage::Capture, "Desktop", "screenshot_region"),
    (SettingsPage::Keybinds, "Desktop", "keyboard"),
    (SettingsPage::Input, "Devices", "mouse"),
    (SettingsPage::Monitors, "Devices", "desktop_windows"),
    (SettingsPage::Audio, "Devices", "volume_up"),
    (SettingsPage::Network, "Devices", "wifi"),
    (SettingsPage::Bluetooth, "Devices", "bluetooth"),
    (SettingsPage::KdeConnect, "Devices", "smartphone"),
    (SettingsPage::Startup, "System", "start"),
    (SettingsPage::Notifications, "System", "notifications"),
    (SettingsPage::Idle, "System", "bedtime"),
    (SettingsPage::DateTime, "System", "schedule"),
    (SettingsPage::Storage, "System", "hard_drive"),
    (SettingsPage::Power, "System", "power_settings_new"),
    (SettingsPage::Lock, "System", "lock"),
    (SettingsPage::Search, "System", "search"),
    (SettingsPage::About, "System", "info"),
];

pub const COMPACT_LABEL: &str = "Compact bar";
pub const COMPACT_DESC: &str = "Shrinks the bar's islands and text so the desktop keeps more room. The bar stays floating at the top of the screen.";
pub const LOGO_DESC: &str =
    "Tints the Bwliss mark on the bar and Configure System. Original keeps the full gradient.";
pub const LOGO_CHIP_H: f32 = 32.0;
pub const LOGO_CHIP_GAP: f32 = 8.0;
pub const PAGE_SLIDE_DISTANCE: f32 = 18.0;
pub const PAGE_ENTER_VELOCITY: f32 = 160.0;
pub const WALLPAPER_DESC: &str = "Changes use Lucid awww transitions and update matugen automatically.";
pub const WALLPAPER_EMPTY: &str = "No wallpaper selected";
pub const WALLPAPER_HEADING_GAP: f32 = 20.0 + 12.0;
pub const WALLPAPER_CARD_PAD_X: f32 = 22.0;
pub const WALLPAPER_BUTTON_H: f32 = 34.0;
pub const WALLPAPER_BUTTON_GAP: f32 = 8.0;
pub const WALLPAPER_ERROR_TOP_GAP: f32 = 4.0;
pub const WALLPAPER_ERROR_LINE_H: f32 = 15.0;
pub const WALLPAPER_ERROR_MAX_LINES: usize = 2;
pub const WALLPAPER_ERROR_SPACE: f32 =
    WALLPAPER_ERROR_TOP_GAP + WALLPAPER_ERROR_MAX_LINES as f32 * WALLPAPER_ERROR_LINE_H + 12.0;
pub const COMPACT_SHELL_TEXT_WIDTH: f32 = 214.0;
pub const STACKED_SHELL_TEXT_WIDTH: f32 = 508.0;

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsHit {
    Close,
    Nav(SettingsPage),
    CompactBar,
    Logo(LogoColor),
    WallpaperPrev,
    WallpaperNext,
    CompositorKind(bool),
    NotificationToggle(NotificationSetting),
    NotificationValue(NotificationSetting, u32),
    PrefToggle(&'static str),
    PrefChoice(&'static str, &'static str),
    /// Open or close a font dropdown for this preference key.
    PrefFontTrigger(&'static str),
    /// Focus a font dropdown's search field.
    PrefFontSearch(&'static str),
    /// Drag a font dropdown's list scrollbar.
    PrefFontScrollbar(&'static str),
    /// Choose this installed family in a font dropdown.
    PrefFontChoice(&'static str, String),
    PrefValue(&'static str, f32),
    /// Activate a momentary preference action button (e.g. Re-read).
    PrefAction(&'static str),
    /// Collapse or expand the navigation rail.
    ToggleRail,
    /// Focus the rail's settings search.
    SearchFocus,
    /// Open a search result's page, optionally revealing a control key.
    SearchResult(SettingsPage, &'static str),
    /// Reset every setting shown on this page to its shipped default.
    ResetPage(SettingsPage),
    /// Reset one preference key to its shipped default.
    ResetPref(&'static str),
    /// Add an open window class to the Glass catalogue.
    GlassWindow(String),
}

impl SettingsHit {
    pub fn pref_key(&self) -> Option<&'static str> {
        match self {
            Self::PrefToggle(key)
            | Self::PrefChoice(key, _)
            | Self::PrefFontTrigger(key)
            | Self::PrefFontSearch(key)
            | Self::PrefFontScrollbar(key)
            | Self::PrefFontChoice(key, _)
            | Self::PrefValue(key, _)
            | Self::PrefAction(key) => Some(key),
            Self::NotificationToggle(setting)
            | Self::NotificationValue(setting, _) => Some(setting.key()),
            _ => None,
        }
    }
}

/// Snapshot of an open font dropdown, carried from the event loop's input
/// state into painting and hit testing so both agree on its geometry.
/// `highlighted` and `first_visible` index the *filtered* family list.
#[derive(Clone, Debug)]
pub struct FontDropdownModel {
    pub key: &'static str,
    pub filter: String,
    pub highlighted: usize,
    pub first_visible: usize,
    /// Families on offer, including the saved value even when it names a
    /// font that is not installed. Shared so per-frame model builds do not
    /// clone hundreds of names.
    pub families: std::sync::Arc<Vec<String>>,
}

impl FontDropdownModel {
    pub fn matches(&self) -> Vec<String> {
        bwliss_shell::prefs_schema::filter_font_families(&self.families, &self.filter)
    }

}

#[derive(Clone, Debug)]
pub struct SettingsModel {
    pub width: f32,
    pub height: f32,
    pub page: SettingsPage,
    pub compact_bar: bool,
    /// 0 = off, 1 = on; animated by the event loop.
    pub switch_t: f32,
    pub hover: Option<SettingsHit>,
    pub pressed: Option<SettingsHit>,
    /// Hardware adapter description shown on General and About.
    pub adapter: String,
    /// Current mark tint: `None` keeps the exact gradient artwork.
    pub mark_tint: Option<[u8; 3]>,
    pub logo_color: LogoColor,
    /// Basename of the current wallpaper, or a friendly empty-state label.
    pub wallpaper_label: String,
    /// Last wallpaper action failure shown inline under the WALLPAPER card.
    pub wallpaper_error: Option<String>,
    /// True while the keyboard focus is on the Configure System window.
    pub keyboard_focus: bool,
    pub hyprland_tab: bool,
    pub workspaces_shown: usize,
    pub notification_settings: bwliss_shell::notify::NotificationPrefs,
    /// Effective Lucid/Bwliss look values for declarative preference pages.
    pub pref_look: LookConfig,
    /// Raw `Preferences.extra` values so pages beyond the original Lucid
    /// fields display and gate their saved values.
    pub pref_extra: serde_json::Map<String, serde_json::Value>,
    /// Current query in the rail's settings search.
    pub search_query: String,
    /// User preference for the collapsible navigation rail.
    pub sidebar_collapsed: bool,
    /// Animated fold progress (0 collapsed .. 1 expanded) fed by the event
    /// loop's rail tween, mirroring Lucid's `railT`. `None` derives the
    /// binary end state from `sidebar_collapsed` and the search query, so
    /// stills and unit tests keep their snapped geometry.
    pub rail_t: Option<f32>,
    pub rail_scroll: Option<f32>,
    /// Vertical scroll of the page content, mirroring the event loop's
    /// settings scroll so an open font dropdown can flip above its trigger
    /// when the pane bottom is near. Zero in unit tests unless set.
    pub content_scroll: f32,
    /// The font dropdown currently open on this page, if any.
    pub font_dropdown: Option<FontDropdownModel>,
    /// Font trigger holding keyboard focus (Tab on the Environment page),
    /// drawn with a focus ring; `Enter` opens its dropdown.
    pub font_focus_key: Option<&'static str>,
    /// Momentary action button currently armed for confirmation (first
    /// click arms, second click runs), mirroring Lucid's confirm step.
    pub armed_action: Option<&'static str>,
    /// Account card in the rail (Lucid UserCard).
    pub user_display: String,
    pub user_subtitle: String,
    pub user_initials: String,
    pub user_avatar: Option<std::sync::Arc<crate::icons::IconAsset>>,
}

impl SettingsModel {
    pub fn notification_value(&self, setting: NotificationSetting) -> u32 {
        setting.value(&self.notification_settings)
    }

    #[cfg(test)]
    pub fn new(adapter: String) -> Self {
        Self {
            width: SETTINGS_DEFAULT_W as f32,
            height: SETTINGS_DEFAULT_H as f32,
            page: SettingsPage::General,
            compact_bar: false,
            switch_t: 0.0,
            hover: None,
            pressed: None,
            adapter,
            mark_tint: Some(ThemePalette::default().primary),
            logo_color: LogoColor::Accent,
            wallpaper_label: WALLPAPER_EMPTY.to_owned(),
            wallpaper_error: None,
            keyboard_focus: false,
            hyprland_tab: false,
            workspaces_shown: 0,
            notification_settings: Default::default(),
            pref_look: LookConfig::default(),
            pref_extra: serde_json::Map::new(),
            search_query: String::new(),
            sidebar_collapsed: false,
            rail_t: None,
            rail_scroll: None,
            content_scroll: 0.0,
            font_dropdown: None,
            font_focus_key: None,
            armed_action: None,
            user_display: String::new(),
            user_subtitle: String::new(),
            user_initials: String::new(),
            user_avatar: None,
        }
    }
}

pub fn settings_expanded(width: f32) -> bool {
    width >= 880.0
}

/// Whether the rail draws expanded, taking the user's collapse toggle and the
/// active search into account (a collapsed rail opens while searching).
pub fn settings_rail_expanded(width: f32, collapsed: bool, searching: bool) -> bool {
    settings_expanded(width) && (!collapsed || searching)
}

/// Fold target for the rail animation: 1 expanded, 0 folded. Mirrors Lucid's
/// `railExpanded` binding (`railWanted && width >= 880 || searching`); below
/// 880 the rail always folds, whatever the saved preference says.
pub fn settings_rail_target_t(width: f32, collapsed: bool, searching: bool) -> f32 {
    if settings_rail_expanded(width, collapsed, searching) {
        1.0
    } else {
        0.0
    }
}

/// Rail width at fold progress `t` (Lucid animates `rail.width` between
/// dp(88) and dp(268); everything inside reads its own share of the width).
pub fn settings_rail_width_t(rail_t: f32) -> f32 {
    let t = rail_t.clamp(0.0, 1.0);
    RAIL_NARROW + (RAIL_WIDE - RAIL_NARROW) * t
}

/// Lucid rail label fade: labels appear over the second half of the fold.
pub fn settings_rail_label_fade(rail_t: f32) -> f32 {
    ((rail_t.clamp(0.0, 1.0) - 0.5) / 0.5).clamp(0.0, 1.0)
}

/// Lucid heading/wordmark fade: group names and the wordmark arrive a little
/// later than the row labels.
pub fn settings_rail_heading_fade(rail_t: f32) -> f32 {
    ((rail_t.clamp(0.0, 1.0) - 0.55) / 0.45).clamp(0.0, 1.0)
}

/// Lucid collapsed group rule fade: the small rule under a folded group
/// heading is gone by 40% of the unfold.
pub fn settings_rail_rule_fade(rail_t: f32) -> f32 {
    (1.0 - rail_t.clamp(0.0, 1.0) * 2.5).clamp(0.0, 1.0)
}

pub fn settings_rail_width(width: f32) -> f32 {
    if settings_expanded(width) {
        RAIL_WIDE
    } else {
        RAIL_NARROW
    }
}

#[derive(Clone, Debug)]
pub struct WallpaperLayout {
    pub heading_y: f32,
    pub card: Rect,
    pub prev: Rect,
    pub next: Rect,
    pub error_y: f32,
    /// Number of inline error lines that fit below the card.
    pub error_max_lines: usize,
}

#[derive(Clone, Debug)]
pub struct GeneralShellLayout {
    pub x: f32,
    pub heading_y: f32,
    pub rows_top: f32,
    pub width: f32,
    pub compact: bool,
}

#[derive(Clone, Debug)]
pub struct SettingsLayout {
    pub expanded: bool,
    /// Fold progress this layout was built at (0 collapsed .. 1 expanded).
    pub rail_t: f32,
    pub rail_w: f32,
    pub pane: Rect,
    pub close: Rect,
    pub reset: Rect,
    pub rail_toggle: Rect,
    pub user_card: Rect,
    pub search: Rect,
    pub nav: Vec<(SettingsPage, &'static str, &'static str, Rect)>,
    pub rail_scroll: f32,
    pub rail_scroll_limit: f32,
    pub content_x: f32,
    pub content_w: f32,
    pub preview: Option<Rect>,
    pub compact_row: Option<Rect>,
    pub compact_switch: Option<Rect>,
    pub logo_card: Option<Rect>,
    pub logo_chips: Vec<(LogoColor, Rect)>,
    pub wallpaper: Option<WallpaperLayout>,
    pub shell: Option<GeneralShellLayout>,
    pub compositor_segments: Vec<(bool, Rect)>,
    pub pref_page: Option<&'static bwliss_shell::prefs_schema::PrefPage>,
    pub pref_rows: Vec<PrefRowLayout>,
}

pub fn logo_section_geometry(
    pane_y: f32,
    content_x: f32,
    content_w: f32,
) -> (Rect, Vec<(LogoColor, Rect)>) {
    let top = pane_y + 108.0;
    let card_y = top + 20.0 + 12.0;
    let desc_w = (content_w - 44.0).max(40.0);
    let lines = estimate_wrapped_lines(LOGO_DESC, desc_w, 13.5) as f32;
    let chips_top = card_y + 38.0 + lines * 18.0 + 12.0;
    let card = Rect {
        x: content_x,
        y: card_y,
        w: content_w,
        h: chips_top + LOGO_CHIP_H + 16.0 - card_y,
    };
    let inner_x = card.x + 22.0;
    let inner_w = (card.w - 44.0).max(1.0);
    let count = LogoColor::ALL.len() as f32;
    let chip_w = ((inner_w - LOGO_CHIP_GAP * (count - 1.0)) / count).max(40.0);
    let chips = LogoColor::ALL
        .into_iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice,
                Rect {
                    x: inner_x + index as f32 * (chip_w + LOGO_CHIP_GAP),
                    y: chips_top,
                    w: chip_w,
                    h: LOGO_CHIP_H,
                },
            )
        })
        .collect();
    (card, chips)
}

pub fn estimate_wrapped_lines(text: &str, width: f32, font_size: f32) -> usize {
    let per_line = (width / (font_size * TEXT_CHAR_WIDTH)).max(1.0);
    let mut lines = 1usize;
    let mut cur = 0.0f32;
    for word in text.split_whitespace() {
        let w = word.chars().count() as f32;
        if cur > 0.0 && cur + 1.0 + w <= per_line {
            cur += 1.0 + w;
            continue;
        }
        if w <= per_line {
            if cur > 0.0 {
                lines += 1;
            }
            cur = w;
            continue;
        }
        // A long unbreakable token (paths, URLs) wraps across lines too.
        if cur > 0.0 {
            lines += 1;
        }
        let chunks = (w / per_line).ceil().max(1.0) as usize;
        lines += chunks - 1;
        cur = w - (chunks - 1) as f32 * per_line;
    }
    lines
}

pub fn fit_text_lines(text: &str, max_width: f32, font_size: f32, max_lines: usize) -> String {
    let max_lines = max_lines.max(1);
    if text.is_empty() {
        return String::new();
    }
    if max_lines == 1 {
        return capped_text(text, max_width, font_size);
    }
    if estimate_wrapped_lines(text, max_width, font_size) <= max_lines {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high + 1) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if estimate_wrapped_lines(candidate.trim_end(), max_width, font_size) <= max_lines {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut out: String = chars[..low].iter().collect();
    while out.chars().last().is_some_and(char::is_whitespace) {
        out.pop();
    }
    out.push('…');
    out
}

pub fn row_height_for(description: &str, text_width: f32) -> f32 {
    let lines = estimate_wrapped_lines(description, text_width, 13.5) as f32;
    (32.0 + 20.0 + 2.0 + lines * 18.0).max(72.0)
}

pub fn compact_row_height_for(description: &str, text_width: f32) -> f32 {
    let lines = estimate_wrapped_lines(description, text_width, 13.5) as f32;
    24.0 + 18.0 + 2.0 + lines * 17.0
}

pub fn wallpaper_desc_lines(inner_w: f32) -> usize {
    estimate_wrapped_lines(WALLPAPER_DESC, inner_w, 13.0)
}

pub fn wallpaper_section_layout(content_x: f32, heading_y: f32, width: f32) -> WallpaperLayout {
    let inner_w = (width - WALLPAPER_CARD_PAD_X * 2.0).max(40.0);
    let lines = wallpaper_desc_lines(inner_w) as f32;
    let buttons_top = 36.0 + lines * 18.0 + 10.0;
    let card_h = buttons_top + WALLPAPER_BUTTON_H + 14.0;
    let card_y = heading_y + WALLPAPER_HEADING_GAP;
    let card = Rect {
        x: content_x,
        y: card_y,
        w: width,
        h: card_h,
    };
    let button_w = ((inner_w - WALLPAPER_BUTTON_GAP) * 0.5).clamp(84.0, 132.0);
    let buttons_left =
        card.right() - WALLPAPER_CARD_PAD_X - (button_w * 2.0 + WALLPAPER_BUTTON_GAP);
    let button_y = card.y + buttons_top;
    let prev = Rect {
        x: buttons_left,
        y: button_y,
        w: button_w,
        h: WALLPAPER_BUTTON_H,
    };
    let next = Rect {
        x: buttons_left + button_w + WALLPAPER_BUTTON_GAP,
        y: button_y,
        w: button_w,
        h: WALLPAPER_BUTTON_H,
    };
    WallpaperLayout {
        heading_y,
        card,
        prev,
        next,
        error_y: card.bottom() + WALLPAPER_ERROR_TOP_GAP,
        error_max_lines: 0,
    }
}

pub fn general_section_layout(
    pane: Rect,
    content_x: f32,
    content_w: f32,
    logo_card: Rect,
) -> (WallpaperLayout, GeneralShellLayout) {
    let stacked_heading_y = logo_card.bottom() + 16.0;
    let mut stacked_wallpaper = wallpaper_section_layout(content_x, stacked_heading_y, content_w);
    stacked_wallpaper.error_max_lines = WALLPAPER_ERROR_MAX_LINES;
    let stacked_shell_heading_y = stacked_wallpaper.card.bottom() + WALLPAPER_ERROR_SPACE;
    // Reserve room for two rows wrapped to the maximum three lines used by
    // shell_rows_for in the stacked layout.
    let stacked_shell_min_h = 20.0 + 12.0 + (32.0 + 20.0 + 2.0 + 3.0 * 18.0) * 2.0 + 3.0;
    if stacked_shell_heading_y + stacked_shell_min_h <= pane.bottom() - 8.0 {
        return (
            stacked_wallpaper,
            GeneralShellLayout {
                x: content_x,
                heading_y: stacked_shell_heading_y,
                rows_top: stacked_shell_heading_y + 20.0 + 12.0,
                width: content_w,
                compact: false,
            },
        );
    }

    let columns_gap = 16.0;
    let top = logo_card.bottom() + 14.0;
    let col_w = ((content_w - columns_gap) * 0.5).max(120.0);
    let mut wallpaper = wallpaper_section_layout(content_x, top, col_w);
    let error_room = (pane.bottom() - wallpaper.error_y).max(0.0);
    wallpaper.error_max_lines = ((error_room / WALLPAPER_ERROR_LINE_H).floor() as usize)
        .clamp(1, WALLPAPER_ERROR_MAX_LINES);
    let shell = GeneralShellLayout {
        x: content_x + col_w + columns_gap,
        heading_y: top,
        rows_top: top + 20.0 + 12.0,
        width: (content_x + content_w - (content_x + col_w + columns_gap)).max(120.0),
        compact: true,
    };
    (wallpaper, shell)
}

pub fn settings_layout(width: f32, height: f32, page: SettingsPage) -> SettingsLayout {
    settings_layout_with_rail(width, height, page, false, false)
}

/// Layout for a live `SettingsModel` (honours rail collapse and search).
/// When the event loop feeds an animated `rail_t` the whole layout — pane,
/// toggle, search field and navigation rows — is built at that fold
/// progress, so painting and hit testing track the moving rail.
pub fn settings_layout_for(
    model: &SettingsModel,
    height: f32,
    page: SettingsPage,
) -> SettingsLayout {
    let rail_t = model.rail_t.map_or_else(
        || {
            settings_rail_target_t(
                model.width,
                model.sidebar_collapsed,
                !model.search_query.trim().is_empty(),
            )
        },
        |t| t.clamp(0.0, 1.0),
    );
    let mut layout = settings_layout_with_rail_t(model.width, height, page, rail_t);
    layout.layout_navigation(model.height, page, model.rail_scroll);
    layout
}

impl SettingsLayout {
    pub fn layout_navigation(&mut self, height: f32, page: SettingsPage, scroll: Option<f32>) {
        let top = self.search.bottom() + 8.0;
        let bottom = height - 8.0;
        let stride = 42.0;
        let row_h = stride - 4.0;
        // Lucid shrinks each group heading to a rule as the rail folds; the
        // 15px folded heading is the space that rule sits in.
        let heading_h = 15.0 + 3.0 * self.rail_t;
        let margin = 16.0 - 4.0 * self.rail_t;

        let mut positions = Vec::with_capacity(PAGES.len());
        let mut cursor = top;
        for (index, (page, group, icon)) in PAGES.iter().copied().enumerate() {
            let group_start = index == 0 || PAGES[index - 1].1 != group;
            if group_start {
                cursor += heading_h;
            }
            positions.push((page, group, icon, cursor));
            cursor += stride;
        }
        let total_bottom = positions.last().map(|(_, _, _, y)| y + row_h).unwrap_or(top);
        let max_scroll = (total_bottom - bottom).max(0.0);
        let selected = PAGES.iter().position(|(candidate, ..)| *candidate == page).unwrap_or(0);
        let viewport_h = (bottom - top).max(1.0);
        let desired_scroll = match scroll {
            Some(index) => {
                let start = (index.floor().max(0.0) as usize).min(PAGES.len().saturating_sub(1));
                positions.get(start).map(|(_, _, _, y)| y - top).unwrap_or(0.0)
            }
            None => positions
                .get(selected)
                .map(|(_, _, _, y)| y - top - viewport_h * 0.5)
                .unwrap_or(0.0),
        };
        let scroll_px = desired_scroll.clamp(0.0, max_scroll);
        let first = positions
            .iter()
            .position(|(_, _, _, y)| *y >= top + scroll_px - 0.01)
            .unwrap_or(PAGES.len().saturating_sub(1));
        let limit_first = positions
            .iter()
            .position(|(_, _, _, y)| *y >= top + max_scroll - 0.01)
            .unwrap_or(PAGES.len().saturating_sub(1));
        self.rail_scroll_limit = limit_first as f32;
        self.rail_scroll = first as f32;
        self.nav = positions
            .into_iter()
            .skip(first)
            .take_while(|(_, _, _, y)| *y - scroll_px + row_h <= bottom + 0.01)
            .map(|(page, group, icon, y)| {
                (
                    page,
                    group,
                    icon,
                    Rect {
                        x: margin,
                        y: y - scroll_px,
                        w: self.rail_w - margin * 2.0,
                        h: row_h,
                    },
                )
            })
            .collect();
        if self.nav.is_empty() {
            if let Some((page, group, icon, y)) = PAGES
                .iter()
                .copied()
                .enumerate()
                .nth(first)
                .map(|(_, entry)| (entry.0, entry.1, entry.2, top))
            {
                self.nav.push((
                    page,
                    group,
                    icon,
                    Rect {
                        x: margin,
                        y,
                        w: self.rail_w - margin * 2.0,
                        h: row_h,
                    },
                ));
            }
        }
    }
}

pub fn settings_layout_with_rail(
    width: f32,
    height: f32,
    page: SettingsPage,
    collapsed: bool,
    searching: bool,
) -> SettingsLayout {
    settings_layout_with_rail_t(
        width,
        height,
        page,
        settings_rail_target_t(width, collapsed, searching),
    )
}

/// Layout at an explicit fold progress (Lucid's `railT`, 0 collapsed ..
/// 1 expanded). The pane rides the rail's right edge and the toggle, account
/// card and search field all track the animated rail width.
pub fn settings_layout_with_rail_t(
    width: f32,
    height: f32,
    page: SettingsPage,
    rail_t: f32,
) -> SettingsLayout {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let rail_t = rail_t.clamp(0.0, 1.0);
    let expanded = rail_t > 0.5;
    let rail_w = settings_rail_width_t(rail_t);
    let pane = Rect {
        x: rail_w,
        y: PANE_INSET,
        w: (width - rail_w - PANE_INSET).max(1.0),
        h: (height - PANE_INSET * 2.0).max(1.0),
    };
    let close = Rect {
        x: pane.right() - 18.0 - 40.0,
        y: pane.y + 14.0,
        w: 40.0,
        h: 40.0,
    };
    let reset = Rect {
        x: (close.x - 48.0).max(pane.x + 8.0),
        y: close.y,
        w: 40.0,
        h: 40.0,
    };
    // Lucid rail head: the menu button slides from the wordmark's left
    // (x = 20 expanded) to centred in the folded rail.
    let rail_toggle = Rect {
        x: 20.0 * rail_t + ((rail_w - 44.0) * 0.5) * (1.0 - rail_t),
        y: 17.0,
        w: 44.0,
        h: 44.0,
    };
    let user_card = Rect {
        x: 12.0,
        y: 80.0,
        w: (rail_w - 24.0).max(1.0),
        h: 58.0,
    };
    // Lucid's search field keeps the rail pad at both ends; folded, only its
    // magnifier is visible but the field (and its hit area) stays put.
    let search = Rect {
        x: 12.0,
        y: 146.0,
        w: (rail_w - 24.0).max(1.0),
        h: 42.0,
    };

    let content_x = pane.x + 34.0;
    let content_w = (pane.w - 68.0).max(1.0);

    let (preview, compact_row, compact_switch) = if page == SettingsPage::Bar {
        let preview = Rect {
            x: content_x,
            y: pane.y + 108.0,
            w: content_w,
            h: 132.0,
        };
        let desc_w = (content_w - 44.0 - 68.0).max(40.0);
        let row_h = row_height_for(COMPACT_DESC, desc_w);
        let heading_top = preview.bottom() + 24.0;
        let row_y = heading_top + 20.0 + 12.0;
        let row = Rect {
            x: content_x,
            y: row_y,
            w: content_w,
            h: row_h,
        };
        let switch = Rect {
            x: row.right() - 22.0 - 52.0,
            y: row.cy() - 16.0,
            w: 52.0,
            h: 32.0,
        };
        (Some(preview), Some(row), Some(switch))
    } else {
        (None, None, None)
    };

    let (logo_card, logo_chips) = if page == SettingsPage::General {
        let (card, chips) = logo_section_geometry(pane.y, content_x, content_w);
        (Some(card), chips)
    } else {
        (None, Vec::new())
    };

    let (wallpaper, shell) = match logo_card {
        Some(card) if page == SettingsPage::General => {
            let (wallpaper, shell) = general_section_layout(pane, content_x, content_w, card);
            (Some(wallpaper), Some(shell))
        }
        _ => (None, None),
    };

    let compositor_segments = if page == SettingsPage::Compositor {
        let y = pane.y + 108.0 + 118.0 + 16.0;
        let seg_w = 172.0;
        vec![
            (
                false,
                Rect {
                    x: content_x,
                    y,
                    w: seg_w,
                    h: 36.0,
                },
            ),
            (
                true,
                Rect {
                    x: content_x + seg_w + 8.0,
                    y,
                    w: seg_w,
                    h: 36.0,
                },
            ),
        ]
    } else {
        Vec::new()
    };

    let pref_page = pref_page_for(page);
    let mut layout = SettingsLayout {
        expanded,
        rail_t,
        rail_w,
        pane,
        close,
        reset,
        rail_toggle,
        user_card,
        search,
        nav: Vec::new(),
        rail_scroll: 0.0,
        rail_scroll_limit: 0.0,
        content_x,
        content_w,
        preview,
        compact_row,
        compact_switch,
        logo_card,
        logo_chips,
        wallpaper,
        shell,
        compositor_segments,
        pref_page,
        pref_rows: Vec::new(),
    };
    layout.layout_navigation(height, page, None);
    layout
}

pub fn pref_page_for(page: SettingsPage) -> Option<&'static bwliss_shell::prefs_schema::PrefPage> {
    if matches!(
        page,
        SettingsPage::General
            | SettingsPage::Compositor
            | SettingsPage::Notifications
            | SettingsPage::About
            | SettingsPage::Search
    ) {
        return None;
    }
    if page == SettingsPage::Bar {
        return Some(&bwliss_shell::prefs_schema::BAR_PAGE);
    }
    let slug = page.slug();
    bwliss_shell::prefs_schema::PAGES
        .iter()
        .copied()
        .find(|pref| pref.slug == slug)
}

pub fn with_pref_layout(mut layout: SettingsLayout, model: &SettingsModel) -> SettingsLayout {
    if let Some(page) = layout.pref_page {
        let start_y = if model.page == SettingsPage::Bar {
            layout
                .compact_row
                .map_or(layout.pane.y + 108.0, |row| row.bottom() + 32.0)
        } else {
            layout.pane.y + 108.0
        };
        layout.pref_rows = pref_page::layout_page(page, &layout, model, start_y);
    }
    layout
}

pub fn settings_hit(model: &SettingsModel, x: f32, y: f32) -> Option<SettingsHit> {
    settings_hit_scrolled(model, x, y, model.height, 0.0)
}

pub fn lerp_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

pub fn settings_slider_key(hit: &SettingsHit) -> Option<&str> {
    match hit {
        SettingsHit::PrefValue(key, _) => Some(key),
        SettingsHit::NotificationValue(setting, _) => Some(setting.key()),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn settings_slider(
    scene: &mut Scene, palette: &Palette, model: &SettingsModel, anim: &SettingsAnim,
    key: &str, bounds: Rect, fraction: f32, intervals: u32, label: &str, enabled: bool,
) {
    use crate::render::slider::Slider;
    let hot_t = anim.slider_hot(key).unwrap_or_else(|| {
        let dragging = model.pressed.as_ref().and_then(settings_slider_key) == Some(key);
        let hot = dragging || model.hover.as_ref().and_then(settings_slider_key) == Some(key);
        if hot { 1.0 } else { 0.0 }
    });
    let drag_t = anim.slider_drag(key).unwrap_or_else(|| {
        if model.pressed.as_ref().and_then(settings_slider_key) == Some(key) { 1.0 } else { 0.0 }
    });
    let ink = if enabled { palette.primary } else { palette.outline_variant };
    let base_w = 4.0 + (5.5 - 4.0) * hot_t.clamp(0.0, 1.2);
    let handle_w = (base_w + (2.5 - base_w) * drag_t.clamp(0.0, 1.0)).max(2.0);
    let handle_h = 44.0 + (49.28 - 44.0) * hot_t.clamp(0.0, 1.2);
    let slider = Slider {
        track: Rect { y: bounds.cy() - 8., h: 16., ..bounds },
        handle_w, handle_h, gap: 6.,
        active: ink,
        inactive: lerp_color(palette.container_highest, palette.secondary_container, hot_t.clamp(0.0, 1.0)),
    };
    slider.paint(scene, fraction, None);
    let center = slider.center(fraction);
    if (1..=10).contains(&intervals) && bounds.w >= 12. {
        for i in 0..=intervals {
            let x = slider.center(i as f32 / intervals as f32).clamp(bounds.x + 6., bounds.right() - 6.);
            if (x - center).abs() >= 10. {
                scene.circle(x, bounds.cy(), 2., if x < center { palette.on_primary } else { palette.outline });
            }
        }
    }
    let w = (full_text_width(label, 12., 0.) + 18.).min(bounds.w);
    let x = (center - w * 0.5).clamp(bounds.x, (bounds.right() - w).max(bounds.x));
    let y = bounds.cy() - 46. - 2.0 * hot_t.clamp(0.0, 1.2);
    let bubble_bg = lerp_color(palette.container_highest, ink, drag_t.clamp(0.0, 1.0));
    let bubble_fg = lerp_color(palette.on_surface_variant, palette.on_primary, drag_t.clamp(0.0, 1.0));
    scene.round_rect(x, y, w, 22., 11., bubble_bg);
    scene.text_anchored(x + w * 0.5, text_vcenter(y + 11., 12.), label, 12., 600,
        bubble_fg,
        FontFamily::Mono, TextAnchor::Center);
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchResultLayout {
    pub page: SettingsPage,
    pub key: &'static str,
    pub title: String,
    pub description: String,
    pub rect: Rect,
}

/// Geometry for the Search page's results, shared by painting and hit testing.
pub fn search_result_layouts(
    model: &SettingsModel,
    layout: &SettingsLayout,
    content_height: f32,
) -> Vec<SearchResultLayout> {
    if model.page != SettingsPage::Search {
        return Vec::new();
    }
    let _ = content_height;
    let query = model.search_query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let hits = bwliss_shell::prefs_schema::search_settings(query);
    let mut out = Vec::new();
    let mut y = layout.pane.y + 108.0 + 76.0;
    for hit in hits.into_iter().take(40) {
        let rect = Rect {
            x: layout.content_x,
            y,
            w: layout.content_w,
            h: 68.0,
        };
        out.push(SearchResultLayout {
            page: SettingsPage::from_slug(hit.page_slug),
            key: hit.key,
            title: hit.title,
            description: hit.description,
            rect,
        });
        y += rect.h + 4.0;
    }
    out
}

pub fn settings_search_field_rect(layout: &SettingsLayout) -> Rect {
    Rect {
        x: layout.content_x,
        y: layout.pane.y + 108.0,
        w: layout.content_w,
        h: 48.0,
    }
}

pub fn settings_hit_scrolled(
    model: &SettingsModel,
    x: f32,
    y: f32,
    content_height: f32,
    scroll: f32,
) -> Option<SettingsHit> {
    if matches!(model.pressed, Some(SettingsHit::PrefValue(..) | SettingsHit::NotificationValue(..))) {
        let layout = with_pref_layout(
            settings_layout_for(model, content_height, model.page),
            model,
        );
        if let Some(SettingsHit::PrefValue(key, _)) = model.pressed {
            let row = layout.pref_rows.iter().find(|row| row.key == key)?;
            return row.slider_value(x).map(|value| SettingsHit::PrefValue(key, value));
        }
        return notification_settings::hit(model, &layout, x, y + scroll);
    }
    if model.font_dropdown.is_some() {
        // An open font dropdown is modal over the pane: panel hits win, and
        // pane hits underneath the panel are swallowed. Header and rail
        // hits still fall through so the window can be closed or navigated
        // (activating those clears the dropdown in the event loop).
        let mut probe = model.clone();
        probe.content_scroll = scroll;
        let layout = with_pref_layout(
            settings_layout_for(&probe, content_height, model.page),
            &probe,
        );
        if let Some(hit) = pref_page::font_dropdown_hit(&layout, x, y + scroll) {
            return Some(hit);
        }
        if layout.pane.contains(x, y) {
            return None;
        }
    }
    let layout = settings_layout_for(model, model.height, model.page);
    if layout.close.contains(x, y) {
        return Some(SettingsHit::Close);
    }
    if layout.reset.contains(x, y) {
        return Some(SettingsHit::ResetPage(model.page));
    }
    // Lucid's menu button is disabled below 880 wide, where the rail is
    // folded regardless of the saved preference.
    if settings_expanded(model.width) && layout.rail_toggle.contains(x, y) {
        return Some(SettingsHit::ToggleRail);
    }
    if layout.user_card.contains(x, y) {
        return Some(SettingsHit::Nav(SettingsPage::Users));
    }
    if layout.search.contains(x, y) {
        return Some(SettingsHit::SearchFocus);
    }
    for (page, _group, _icon, rect) in &layout.nav {
        if rect.contains(x, y) {
            return Some(SettingsHit::Nav(*page));
        }
    }
    if !layout.pane.contains(x, y) {
        return None;
    }
    let layout = with_pref_layout(
        settings_layout_for(model, content_height, model.page),
        model,
    );
    let y = y + scroll;
    if model.page == SettingsPage::Notifications {
        return notification_settings::hit(model, &layout, x, y);
    }
    if model.page == SettingsPage::Search {
        let field = settings_search_field_rect(&layout);
        if field.contains(x, y) {
            return Some(SettingsHit::SearchFocus);
        }
        for row in search_result_layouts(model, &layout, content_height) {
            if row.rect.contains(x, y) {
                return Some(SettingsHit::SearchResult(row.page, row.key));
            }
        }
        return None;
    }
    if let Some(rect) = layout.compact_row {
        if rect.contains(x, y) {
            return Some(SettingsHit::CompactBar);
        }
    }
    for (choice, rect) in &layout.logo_chips {
        if rect.contains(x, y) {
            return Some(SettingsHit::Logo(*choice));
        }
    }
    if let Some(wallpaper) = &layout.wallpaper {
        if wallpaper.prev.contains(x, y) {
            return Some(SettingsHit::WallpaperPrev);
        }
        if wallpaper.next.contains(x, y) {
            return Some(SettingsHit::WallpaperNext);
        }
    }
    for (hyprland, rect) in &layout.compositor_segments {
        if rect.contains(x, y) {
            return Some(SettingsHit::CompositorKind(*hyprland));
        }
    }
    if layout.pref_page.is_some() {
        return pref_page::hit(model, &layout, x, y);
    }
    None
}

/// First-visible row for a font-dropdown scrollbar drag at screen `y`.
pub fn font_scroll_at_point(
    model: &SettingsModel,
    _x: f32,
    y: f32,
    content_height: f32,
    scroll: f32,
    key: &str,
) -> Option<usize> {
    font_dropdown_window_at_point(model, y, content_height, scroll, key)
        .map(|(first, _, _)| first)
}

/// Scrollbar window for a drag at screen `y`: the first-visible row the
/// track position maps to, how many whole rows the panel actually shows
/// (fewer than the nominal maximum when the panel flips/shrinks near the
/// pane edge), and the total filtered count.
pub fn font_dropdown_window_at_point(
    model: &SettingsModel,
    y: f32,
    content_height: f32,
    scroll: f32,
    key: &str,
) -> Option<(usize, usize, usize)> {
    let mut probe = model.clone();
    probe.content_scroll = scroll;
    let layout = with_pref_layout(
        settings_layout_for(&probe, content_height, model.page),
        &probe,
    );
    let first = pref_page::font_scroll_at(&layout, key, y + scroll)?;
    let row = layout.pref_rows.iter().find(|row| row.key == key)?;
    let panel = row.font_panel.as_ref()?;
    Some((first, panel.visible_rows, panel.total))
}

#[cfg(test)]
mod font_window_tests {
    use super::*;

    #[test]
    fn scrollbar_window_maps_track_ends_to_first_and_last_windows() {
        let families: Vec<String> =
            (0..12).map(|index| format!("Font {index:02}")).collect();
        let mut model = SettingsModel::new(String::new());
        model.page = SettingsPage::Environment;
        // Short pane: the mono-font panel flips above its trigger and
        // shows fewer than the nominal rows.
        model.height = 520.0;
        model.font_dropdown = Some(FontDropdownModel {
            key: "envMonoFont",
            filter: String::new(),
            highlighted: 0,
            first_visible: 0,
            families: std::sync::Arc::new(families),
        });
        let layout = with_pref_layout(
            settings_layout_for(&model, 1600.0, SettingsPage::Environment),
            &model,
        );
        let panel = layout
            .pref_rows
            .iter()
            .find(|row| row.key == "envMonoFont")
            .and_then(|row| row.font_panel.as_ref())
            .expect("open panel missing");
        let (track_top, track_bottom, rows, total) =
            (panel.track.y, panel.track.bottom(), panel.visible_rows, panel.total);
        assert_eq!(total, 12);
        assert!(rows >= 1 && rows <= 6, "visible rows {rows}");

        let (first, at_top_rows, at_top_total) = font_dropdown_window_at_point(
            &model,
            track_top,
            1600.0,
            0.0,
            "envMonoFont",
        )
        .expect("window at track top missing");
        assert_eq!((first, at_top_rows, at_top_total), (0, rows, total));

        let (first, at_bottom_rows, at_bottom_total) = font_dropdown_window_at_point(
            &model,
            track_bottom,
            1600.0,
            0.0,
            "envMonoFont",
        )
        .expect("window at track bottom missing");
        assert_eq!((at_bottom_rows, at_bottom_total), (rows, total));
        assert_eq!(first + rows, total, "bottom window ends at the last row");
    }
}

