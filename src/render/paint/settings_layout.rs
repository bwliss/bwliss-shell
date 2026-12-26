// SPDX-License-Identifier: MPL-2.0
//! Configure System page models, layout and hit testing.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    General,
    Appearance,
    Matugen,
    Glass,
    Theme,
    Colours,
    Palettes,
    Environment,
    Bar,
    Dock,
    Osd,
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
    Health,
    About,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 38] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Matugen,
        SettingsPage::Glass,
        SettingsPage::Theme,
        SettingsPage::Colours,
        SettingsPage::Palettes,
        SettingsPage::Environment,
        SettingsPage::Bar,
        SettingsPage::Dock,
        SettingsPage::Osd,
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
        SettingsPage::Health,
        SettingsPage::About,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Matugen => "matugen",
            Self::Glass => "glass",
            Self::Theme => "theme",
            Self::Colours => "colours",
            Self::Palettes => "palettes",
            Self::Environment => "environment",
            Self::Bar => "bar",
            Self::Dock => "dock",
            Self::Osd => "osd",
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
            Self::Health => "health",
            Self::About => "about",
        }
    }

    pub fn from_slug(slug: &str) -> Self {
        match slug {
            "appearance" | "glass" | "theme" | "colours" | "colors" | "color" | "colour"
            | "palettes" | "palette" | "compositor" | "kit" | "kitwm" | "hyprland" => {
                Self::Appearance
            }
            "general" | "wallpaper" | "wallpapers" => Self::General,
            "environment" | "env" | "fonts" => Self::Environment,
            "bar" | "bar-layout" => Self::Bar,
            "dock" => Self::Dock,
            "osd" => Self::Osd,
            "launcher" => Self::Launcher,
            "widgets" | "desktop" => Self::Widgets,
            "windows" | "window" | "workspaces" | "workspace" => Self::Windows,
            "titlebar" | "titlebars" | "contextmenus" | "contextmenu" | "context-menu"
            | "context-menus" | "genie" => Self::Titlebar,
            "capture" | "screenshots" | "screenshot" => Self::Capture,
            "keybinds" | "keybinds-page" | "shortcuts" | "input" => Self::Input,
            "displays" | "monitors" | "monitor" | "display" => Self::Monitors,
            "users" | "accounts" | "account" => Self::Users,
            "sound" | "audio" => Self::Audio,
            "network" | "wifi" | "wi-fi" | "bluetooth" | "bt" | "kdeconnect" | "kde-connect"
            | "phone" => Self::Network,
            "startup" | "autostart" => Self::Startup,
            "notifications" | "notification" => Self::Notifications,
            "idle" | "sleep" | "power" | "battery" | "lock" | "lockscreen" | "lock-screen" => {
                Self::Power
            }
            "datetime" | "date-time" | "date" | "time" | "clock" => Self::DateTime,
            "storage" | "disks" => Self::Storage,
            "search" => Self::Search,
            "matugen" => Self::Matugen,
            "health" | "doctor" => Self::Health,
            "about" => Self::About,
            _ => Self::Appearance,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "Wallpaper",
            Self::Appearance => "Appearance",
            Self::Matugen => "Matugen",
            Self::Glass => "Glass",
            Self::Theme => "Theme and Appearance",
            Self::Colours => "Colours",
            Self::Palettes => "Palettes",
            Self::Environment => "Environment",
            Self::Bar => "Bar",
            Self::Dock => "Dock",
            Self::Osd => "OSD",
            Self::Launcher => "Launcher",
            Self::Widgets => "Desktop & Widgets",
            Self::Windows => "Windows",
            Self::Compositor => "Compositor",
            Self::Titlebar => "Titlebars & Menus",
            Self::ContextMenus => "Context Menus",
            Self::Genie => "Genie",
            Self::Workspaces => "Workspaces",
            Self::Capture => "Screenshots",
            Self::Keybinds => "Keybinds",
            Self::Input => "Input",
            Self::Monitors => "Displays",
            Self::Users => "Users & Accounts",
            Self::Audio => "Sound",
            Self::Network => "Network & Phone",
            Self::Bluetooth => "Bluetooth and Devices",
            Self::KdeConnect => "Phone",
            Self::Startup => "Startup",
            Self::Notifications => "Notifications",
            Self::Idle => "Idle and Sleep",
            Self::DateTime => "Locale",
            Self::Storage => "Storage",
            Self::Power => "Power & Lock",
            Self::Lock => "Lockscreen",
            Self::Search => "Search",
            Self::Health => "Health",
            Self::About => "About",
        }
    }

    /// One-line page summary, kept as data (search/tests) but no longer
    /// painted under the page title: the header is title-only, with the
    /// group eyebrow carrying hierarchy instead of a subtitle sentence.
    pub fn blurb(self) -> &'static str {
        match self {
            Self::General => "How Bwliss looks and behaves on this desktop.",
            Self::Appearance => "Wallpaper, colour, glass, size and motion for Bwliss.",
            Self::Matugen => "Install and configure Bwliss and KitWM Matugen templates.",
            Self::Glass => "One level for the desktop, with a separate setting for Files.",
            Self::Theme => "Colour schemes, wallpapers and themes you import.",
            Self::Colours => "How Matugen and Your colour build a palette, and which applications follow it.",
            Self::Palettes => "A gallery of colour schemes, and themes from a repo or a file.",
            Self::Environment => "Cursors, icons, fonts and application themes across GTK, Qt and the compositor.",
            Self::Bar => "The status bar, its modules and how they open.",
            Self::Dock => "The floating dock, its magnification and how icons appear.",
            Self::Osd => "On-screen popups for volume, brightness and other quick changes.",
            Self::Launcher => "The Spotlight launcher panel, its modes and results.",
            Self::Widgets => "Cards you place on the desktop and arrange yourself.",
            Self::Windows => "How windows are drawn, decorated, animated and tiled, and how KitWM hands them the focus.",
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
            Self::Network => "Wi-Fi, wired, Bluetooth, your phone and how this machine gets its address.",
            Self::Bluetooth => "The radio, what it is paired with, and the phone you connect to it.",
            Self::KdeConnect => "Your phone on this machine over KDE Connect: files, notifications, clipboard and a remote.",
            Self::Startup => "Apps opened when you log in, system autostart and environment variables.",
            Self::Notifications => "Choose how incoming notifications appear and how long they stay.",
            Self::Idle => "What happens when you walk away: dimming, locking, screen off and suspend.",
            Self::DateTime => "Where you are, the clock, and its timers.",
            Self::Storage => "What fills your drives, what could go, and the drives themselves.",
            Self::Power => "Battery, profile, idle stages and the lock screen.",
            Self::Lock => "The lock screen, what it shows and how unlocking is protected.",
            Self::Search => "Find any setting across every page.",
            Self::Health => "Doctor checks for Bwliss, KitWM, fonts, portals and Matugen.",
            Self::About => "Version and credits for this Bwliss pilot.",
        }
    }
}

/// Every settings page, in rail order (hidden pages first/last; see
/// [`NAV_PAGES`]). This is the registry: icons, header group eyebrow and
/// slug/title coverage look pages up here.
pub const PAGES: [(SettingsPage, &str, &str); 38] = [
    (SettingsPage::Users, "Account", "account_circle"),
    (SettingsPage::General, "Appearance", "tune"),
    (SettingsPage::Theme, "Appearance", "wallpaper"),
    (SettingsPage::Colours, "Appearance", "format_color_fill"),
    (SettingsPage::Palettes, "Appearance", "colors"),
    (SettingsPage::Glass, "Appearance", "blur_on"),
    (SettingsPage::Appearance, "Appearance", "palette"),
    (SettingsPage::Matugen, "Appearance", "auto_awesome"),
    (SettingsPage::Environment, "Appearance", "format_paint"),
    (SettingsPage::Bar, "Shell", "toolbar"),
    (SettingsPage::Dock, "Shell", "dock_to_bottom"),
    (SettingsPage::Osd, "Shell", "sliders"),
    (SettingsPage::Launcher, "Shell", "search"),
    (SettingsPage::Widgets, "Shell", "widgets"),
    (SettingsPage::Notifications, "Shell", "notifications"),
    (SettingsPage::Capture, "Shell", "screenshot_region"),
    (SettingsPage::Windows, "Windows", "select_window"),
    (SettingsPage::Compositor, "Windows", "computer"),
    (SettingsPage::Titlebar, "Windows", "top_panel_open"),
    (SettingsPage::Genie, "Windows", "wand_stars"),
    (SettingsPage::ContextMenus, "Windows", "menu"),
    (SettingsPage::Workspaces, "Windows", "workspaces"),
    (SettingsPage::Keybinds, "Windows", "keyboard"),
    (SettingsPage::Input, "Devices", "mouse"),
    (SettingsPage::Monitors, "Devices", "desktop_windows"),
    (SettingsPage::Audio, "Devices", "volume_up"),
    (SettingsPage::Network, "Devices", "wifi"),
    (SettingsPage::Bluetooth, "Devices", "bluetooth"),
    (SettingsPage::KdeConnect, "Devices", "smartphone"),
    (SettingsPage::Startup, "System", "start"),
    (SettingsPage::DateTime, "System", "schedule"),
    (SettingsPage::Storage, "System", "hard_drive"),
    (SettingsPage::Power, "System", "power_settings_new"),
    (SettingsPage::Idle, "System", "bedtime"),
    (SettingsPage::Lock, "System", "lock"),
    (SettingsPage::Health, "System", "health_and_safety"),
    (SettingsPage::About, "System", "info"),
    (SettingsPage::Search, "", "search"),
];

/// What the rail actually lists, in display order.
///
/// Groups are balanced by task (the look of the system, the shell's own
/// surfaces, windows and the compositor, attached hardware, then the
/// machine itself) instead of one long "Desktop" run. Two pages are
/// deliberately absent, Lucid-style: a hidden page still gets a pane and
/// a header, it just has no rail entry because something else on screen
/// already leads to it — Users is reached from the account card above
/// the search field, Search from typing in that field. Folded pages
/// (Glass, Theme, Colours, Palettes, Environment into Appearance;
/// Titlebar/Context Menus/Genie/Workspaces into Windows; Bluetooth/Phone
/// into Network; Idle/Lock into Power & Lock) likewise have no entry:
/// their sections live on their host page and their old slugs resolve to
/// the host in [`SettingsPage::from_slug`].
pub const NAV_PAGES: [(SettingsPage, &str, &str); 23] = [
    (SettingsPage::Appearance, "Appearance", "palette"),
    (SettingsPage::General, "Appearance", "wallpaper"),
    (SettingsPage::Matugen, "Appearance", "auto_awesome"),
    (SettingsPage::Environment, "Appearance", "format_paint"),
    (SettingsPage::Bar, "Shell", "toolbar"),
    (SettingsPage::Dock, "Shell", "dock_to_bottom"),
    (SettingsPage::Osd, "Shell", "sliders"),
    (SettingsPage::Launcher, "Shell", "search"),
    (SettingsPage::Widgets, "Shell", "widgets"),
    (SettingsPage::Notifications, "Shell", "notifications"),
    (SettingsPage::Capture, "Shell", "screenshot_region"),
    (SettingsPage::Windows, "Windows", "select_window"),
    (SettingsPage::Titlebar, "Windows", "top_panel_open"),
    (SettingsPage::Monitors, "Devices", "desktop_windows"),
    (SettingsPage::Input, "Devices", "mouse"),
    (SettingsPage::Audio, "Devices", "volume_up"),
    (SettingsPage::Network, "Devices", "wifi"),
    (SettingsPage::Power, "System", "power_settings_new"),
    (SettingsPage::DateTime, "System", "schedule"),
    (SettingsPage::Startup, "System", "start"),
    (SettingsPage::Storage, "System", "hard_drive"),
    (SettingsPage::Health, "System", "health_and_safety"),
    (SettingsPage::About, "System", "info"),
];

impl SettingsPage {
    /// Material Symbols icon for this page (rail + sticky header).
    pub fn icon(self) -> &'static str {
        NAV_PAGES
            .iter()
            .chain(PAGES.iter())
            .find(|(page, _, _)| *page == self)
            .map_or("settings", |(_, _, icon)| icon)
    }

    /// Short rail label. Page titles stay full-length for headers
    /// ("Screenshots & Recording"); the rail uses the compact form.
    pub fn rail_label(self) -> &'static str {
        match self {
            Self::General => "Wallpaper",
            Self::Appearance => "Appearance",
            Self::Matugen => "Matugen",
            Self::Glass => "Glass",
            Self::Theme => "Theme",
            Self::Colours => "Colours",
            Self::Palettes => "Palettes",
            Self::Environment => "Environment",
            Self::Bar => "Bar",
            Self::Dock => "Dock",
            Self::Osd => "OSD",
            Self::Launcher => "Launcher",
            Self::Widgets => "Desktop",
            Self::Windows => "Windows",
            Self::Compositor => "Compositor",
            Self::Titlebar => "Titlebars",
            Self::ContextMenus => "Context Menus",
            Self::Genie => "Genie",
            Self::Workspaces => "Workspaces",
            Self::Capture => "Screenshots",
            Self::Keybinds => "Keybinds",
            Self::Input => "Input",
            Self::Monitors => "Displays",
            Self::Users => "Account",
            Self::Audio => "Sound",
            Self::Network => "Network",
            Self::Bluetooth => "Bluetooth",
            Self::KdeConnect => "Phone",
            Self::Startup => "Startup",
            Self::Notifications => "Notifications",
            Self::Idle => "Idle",
            Self::DateTime => "Locale",
            Self::Storage => "Storage",
            Self::Power => "Power & Lock",
            Self::Lock => "Lockscreen",
            Self::Search => "Search",
            Self::Health => "Health",
            Self::About => "About",
        }
    }

    /// Rail/header group this page belongs to ("" for Search, which
    /// belongs to no group). Drives the header eyebrow.
    pub fn group(self) -> &'static str {
        NAV_PAGES
            .iter()
            .chain(PAGES.iter())
            .find(|(page, _, _)| *page == self)
            .map_or("", |(_, group, _)| group)
    }
}

pub const LOGO_DESC: &str =
    "Tint for the Bwliss mark on the bar and Settings.";
pub const LOGO_CHIP_H: f32 = 32.0;
pub const LOGO_CHIP_GAP: f32 = 8.0;
pub const PAGE_SLIDE_DISTANCE: f32 = 18.0;
pub const PAGE_ENTER_VELOCITY: f32 = 160.0;
pub const WALLPAPER_DESC: &str =
    "Click a wallpaper to apply it and update the colour palette.";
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
/// Picker strip spacing-slot geometry (true 16:9; center hero scales up via 3D engine).
pub const WALLPAPER_TILE_W: f32 = 228.0;
pub const WALLPAPER_TILE_H: f32 = 128.0;
pub const WALLPAPER_TILE_GAP: f32 = 14.0;
pub const WALLPAPER_TILE_RADIUS: f32 = 12.0;
pub const WALLPAPER_STRIP_GAP: f32 = 10.0;
pub const WALLPAPER_SCROLLBAR_H: f32 = 14.0;
/// Hit-only padding above/below the wallpaper scrollbar track: the
/// painted thumb is only 4–8px thick inside the 14px track, so aiming
/// a few px off the visible bar must still grab it. Sizes stay inside
/// the layout gaps around the track (6px above, to the tiles; 10px
/// below, to the Prev/Next buttons), so no neighbour loses hits.
pub const WALLPAPER_SCROLLBAR_HIT_PAD_BEFORE: f32 = 4.0;
pub const WALLPAPER_SCROLLBAR_HIT_PAD_AFTER: f32 = 8.0;
/// Horizontal inset of the picker strip/scrollbar from the card edges:
/// the card padding plus a comfort margin, so the tile grid always sits
/// visibly inside the card instead of running edge-to-edge.
pub const WALLPAPER_STRIP_INSET_X: f32 = WALLPAPER_CARD_PAD_X + 14.0;

/// Total width of the picker strip's tiles (the horizontal scroll extent).
pub fn wallpaper_strip_content_width(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * WALLPAPER_TILE_W + (count - 1) as f32 * WALLPAPER_TILE_GAP
    }
}

/// Max horizontal scroll offset so both the first (`index = 0`) and last
/// (`index = count - 1`) wallpapers can be scrolled dead center inside `strip`.
pub fn wallpaper_scroll_limit(count: usize, _strip_w: f32) -> f32 {
    count.saturating_sub(1) as f32 * (WALLPAPER_TILE_W + WALLPAPER_TILE_GAP)
}

/// Effective horizontal scrollbar content width matching `wallpaper_scroll_limit`
/// (`content_w - strip_w == limit`) so the thumb travels 0% → 100% cleanly.
pub fn wallpaper_scrollbar_content_width(count: usize, strip_w: f32) -> f32 {
    if count <= 1 {
        strip_w
    } else {
        wallpaper_scroll_limit(count, strip_w) + strip_w
    }
}

/// Effective vertical scrollbar content height matching `wallpaper_vertical_scroll_limit`.
pub fn wallpaper_scrollbar_content_height(count: usize, strip_h: f32) -> f32 {
    if count <= 1 {
        strip_h
    } else {
        wallpaper_vertical_scroll_limit(count, wallpaper_vertical_step()) + strip_h
    }
}

pub fn wallpaper_vertical_step() -> f32 {
    VERTICAL_TILE_H_SETTINGS + VERTICAL_TILE_GAP
}

pub fn wallpaper_scroll_to_vertical(scroll: f32) -> f32 {
    scroll * (wallpaper_vertical_step() / (WALLPAPER_TILE_W + WALLPAPER_TILE_GAP))
}

pub fn wallpaper_vertical_to_scroll(scroll_y: f32) -> f32 {
    scroll_y * ((WALLPAPER_TILE_W + WALLPAPER_TILE_GAP) / wallpaper_vertical_step())
}

pub fn wallpaper_is_vertical(model: &SettingsModel) -> bool {
    model
        .pref_extra
        .get("wallpaperScrollAxis")
        .and_then(serde_json::Value::as_str)
        == Some("vertical")
}

/// Max scroll offset in canonical `wallpaper_scroll` units for the active axis.
pub fn wallpaper_scroll_limit_for(model: &SettingsModel, strip: Rect) -> f32 {
    if wallpaper_is_vertical(model) {
        let limit_y = wallpaper_vertical_scroll_limit(
            model.wallpaper_candidates.len(),
            wallpaper_vertical_step(),
        );
        wallpaper_vertical_to_scroll(limit_y)
    } else {
        wallpaper_scroll_limit(model.wallpaper_candidates.len(), strip.w)
    }
}

/// Tile `index` rect at horizontal scroll offset `scroll` with index `0`
/// centered at `scroll = 0` and index `count - 1` centered at `scroll = limit`.
pub fn wallpaper_tile_rect(strip: Rect, index: usize, scroll: f32) -> Rect {
    let cx = strip.cx() + index as f32 * (WALLPAPER_TILE_W + WALLPAPER_TILE_GAP) - scroll;
    Rect {
        x: cx - WALLPAPER_TILE_W * 0.5,
        y: strip.y,
        w: WALLPAPER_TILE_W,
        h: strip.h,
    }
}

/// Card height excluding the strip tiles themselves (heading, description,
/// gaps, scrollbar, buttons) — the fixed part of the adaptive tile sizing.
fn wallpaper_fixed_card_h(inner_w: f32) -> f32 {
    let lines = wallpaper_desc_lines(inner_w) as f32;
    WALLPAPER_HEADING_GAP
        + 36.0
        + lines * 18.0
        + WALLPAPER_STRIP_GAP
        + 6.0
        + WALLPAPER_SCROLLBAR_H
        + 10.0
        + WALLPAPER_BUTTON_H
        + 14.0
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsHit {
    Close,
    Nav(SettingsPage),
    Logo(LogoColor),
    WallpaperPrev,
    WallpaperNext,
    /// Click a wallpaper picker strip tile to apply it (drag to scroll).
    WallpaperTile(usize),
    /// Drag the picker strip's bottom scrollbar.
    WallpaperScrollbar,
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
    /// Commit an easing editor value (preset, kind switch, or the
    /// live value under the pointer while dragging).
    PrefEasing(&'static str, bwliss_shell::prefs_schema::EasingValue),
    /// Press marker for an easing drag (which sub-control was
    /// grabbed); carries no value — the hover hit computes it.
    PrefEasingPress(&'static str, EasingDragTarget),
    /// Activate a momentary preference action button (e.g. Re-read).
    PrefAction(&'static str),
    MatugenInstall,
    MatugenRegenerate,
    HealthRerun,
    HealthFix(bwliss_shell::health::HealthFix),
    ReopenOnboarding,
    /// Collapse or expand the navigation rail.
    ToggleRail,
    /// Focus the rail's settings search.
    SearchFocus,
    /// Open a search result's page, optionally revealing a control key.
    SearchResult(SettingsPage, &'static str),
    /// Expand or collapse collapsible section `index` on the current page.
    SectionToggle(usize),
    /// Jump to section `index` from the top jump-chip strip (expands if
    /// collapsible and scrolls smoothly into view).
    SectionJump(usize),
    /// Open bar widget section `index` in breadcrumb full-view on the Bar page.
    BarWidgetOpen(usize),
    /// Leave the focused bar widget breadcrumb full-view back to the Bar overview.
    BarWidgetBack,
    /// Reset every setting shown on this page to its shipped default.
    ResetPage(SettingsPage),
    /// Reset one preference key to its shipped default.
    ResetPref(&'static str),
    /// Drag the Configure System content pane's vertical scrollbar.
    PaneScrollbar,
    /// Drag the navigation rail's vertical scrollbar.
    RailScrollbar,
    /// Activate item `n` of an open text-field context menu
    /// (0 Cut, 1 Copy, 2 Paste, 3 Select all).
    TextMenuItem(usize),
    /// Toggle the folded Keybinds section on the Input page.
    KeybindsToggle,
    /// Open inline composer to add a new keybind.
    KeybindsAdd,
    /// Two-click reset to defaults seeded from `lucid_binds.py`.
    KeybindsReset,
    /// Focus inline keybind filter input.
    KeybindsFilterInput,
    /// Clear inline keybind filter input.
    KeybindsFilterClear,
    /// Filter list by category (`None` = All).
    KeybindsCategoryFilter(Option<bwliss_shell::keybinds::KeybindCategory>),
    /// Toggle enable state of a keybind row.
    KeybindsRowToggle(String),
    /// Start live shortcut capture directly on a keybind row.
    KeybindsRowCapture(String),
    /// Edit a keybind row in the inline composer.
    KeybindsRowEdit(String),
    /// Delete a keybind row.
    KeybindsRowDelete(String),
    /// Start live shortcut capture inside the inline composer.
    KeybindsDraftCapture,
    /// Pick action category inside the inline composer.
    KeybindsDraftCategory(bwliss_shell::keybinds::KeybindCategory),
    /// Pick an action preset inside the inline composer.
    KeybindsDraftPreset(usize),
    /// Focus command input inside the inline composer.
    KeybindsDraftCommandInput,
    /// Focus optional label input inside the inline composer.
    KeybindsDraftLabelInput,
    /// Save the inline composer draft and notify KitWM via `libatomical`.
    KeybindsDraftSave,
    /// Cancel the inline composer.
    KeybindsDraftCancel,
    /// Delete the keybind currently open in the composer.
    KeybindsDraftDelete,
}

/// Grab target inside an easing editor row, recorded at press time
/// so pointer motion can compute the dragged value statelessly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EasingDragTarget {
    /// Curve editor handle `0` (`x1,y1`) or `1` (`x2,y2`).
    CurveHandle(usize),
    /// Spring parameter slider: 0 stiffness, 1 damping, 2 mass.
    SpringSlider(usize),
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
            | Self::PrefEasing(key, _)
            | Self::PrefEasingPress(key, _)
            | Self::PrefAction(key) => Some(key),
            Self::NotificationToggle(setting) | Self::NotificationValue(setting, _) => {
                Some(setting.key())
            }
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
    /// Caret/anchor byte indices into `filter` for the shared text-edit
    /// state (painting draws the caret and selection from these).
    pub filter_cursor: usize,
    pub filter_anchor: usize,
}

/// An open right-click text menu (Cut/Copy/Paste/Select all), anchored in
/// window coordinates. Enter progress comes from `SettingsAnim`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsTextMenu {
    pub x: f32,
    pub y: f32,
    pub hover: Option<usize>,
    /// Whether Cut/Copy have a selection to act on (refreshed from the
    /// field's live edit state when the model is built).
    pub has_selection: bool,
    /// Whether Paste has text available on the clipboard.
    pub can_paste: bool,
}

/// Whether item `index` (0 Cut, 1 Copy, 2 Paste, 3 Select all) is enabled.
pub fn settings_text_menu_item_enabled(index: usize, has_selection: bool, can_paste: bool) -> bool {
    match index {
        0 | 1 => has_selection,
        2 => can_paste,
        _ => true,
    }
}

pub const SETTINGS_TEXT_MENU_W: f32 = 190.0;
pub const SETTINGS_TEXT_MENU_ROW_H: f32 = 36.0;
pub const SETTINGS_TEXT_MENU_PAD: f32 = 6.0;
pub const SETTINGS_TEXT_MENU_ITEMS: usize = 4;

/// Rect of the text context menu opened at `(x, y)`, clamped/flipped
/// inside the window (shared by painting and hit testing).
pub fn settings_text_menu_rect(width: f32, height: f32, x: f32, y: f32) -> Rect {
    let h =
        SETTINGS_TEXT_MENU_PAD * 2.0 + SETTINGS_TEXT_MENU_ITEMS as f32 * SETTINGS_TEXT_MENU_ROW_H;
    glint::widgets::context_menu_rect(
        Rect::new(0.0, 0.0, width.max(1.0), height.max(1.0)),
        x,
        y,
        SETTINGS_TEXT_MENU_W.min(width.max(1.0)),
        h.min(height.max(1.0)),
    )
}

/// Painted rect (and coordinate surface) for a hit, used to anchor press
/// ripples exactly to their parent button. Window-surface hits are rail /
/// header chrome; content-surface hits are pane controls in unscrolled
/// page coordinates. `x` disambiguates the two search fields (rail field
/// vs Search-page field, both `SearchFocus`).
pub fn settings_hit_rect(
    model: &SettingsModel,
    hit: &SettingsHit,
    content_height: f32,
    x: f32,
) -> Option<(Rect, bool)> {
    let window_layout = settings_layout_for(model, model.height, model.page);
    match hit {
        SettingsHit::Close => return Some((window_layout.close, true)),
        SettingsHit::ResetPage(_) => return Some((window_layout.reset, true)),
        SettingsHit::ToggleRail => return Some((window_layout.rail_toggle, true)),
        SettingsHit::Nav(page) => {
            if *page == SettingsPage::Users
                && window_layout
                    .user_card
                    .contains(x, window_layout.user_card.cy())
            {
                return Some((window_layout.user_card, true));
            }
            if let Some((_, _, _, rect)) = window_layout.nav.iter().find(|(p, ..)| p == page) {
                return Some((*rect, true));
            }
            if *page == SettingsPage::Users {
                return Some((window_layout.user_card, true));
            }
            return None;
        }
        SettingsHit::SearchFocus => {
            if x < window_layout.rail_w {
                return Some((window_layout.search, true));
            }
        }
        _ => {}
    }
    let layout = with_pref_layout(
        settings_layout_for(model, content_height, model.page),
        model,
    );
    match hit {
        SettingsHit::SearchFocus => Some((settings_search_field_rect(&layout), false)),
        SettingsHit::Logo(choice) => layout
            .logo_chips
            .iter()
            .find(|(candidate, _)| candidate == choice)
            .map(|(_, rect)| (*rect, false)),
        SettingsHit::WallpaperPrev => layout.wallpaper.map(|w| (w.prev, false)),
        SettingsHit::WallpaperNext => layout.wallpaper.map(|w| (w.next, false)),
        SettingsHit::WallpaperTile(index) => layout.wallpaper.as_ref().map(|w| {
            (
                wallpaper_tile_rect(w.strip, *index, model.wallpaper_scroll),
                false,
            )
        }),
        SettingsHit::WallpaperScrollbar => layout.wallpaper.map(|w| (w.scrollbar, false)),
        SettingsHit::CompositorKind(kind) => layout
            .compositor_segments
            .iter()
            .find(|(candidate, _)| candidate == kind)
            .map(|(_, rect)| (*rect, false)),
        SettingsHit::PrefChoice(key, value) => layout
            .pref_rows
            .iter()
            .find(|row| row.key == *key)
            .and_then(|row| {
                row.choices
                    .iter()
                    .find(|(choice, _)| choice.value == *value)
                    .map(|(_, rect)| (*rect, false))
            }),
        SettingsHit::PrefToggle(key) => layout
            .pref_rows
            .iter()
            .find(|row| row.key == *key)
            .map(|row| (row.rect, false)),
        SettingsHit::PrefValue(key, _)
        | SettingsHit::PrefEasing(key, _)
        | SettingsHit::PrefEasingPress(key, _)
        | SettingsHit::PrefAction(key)
        | SettingsHit::PrefFontTrigger(key) => layout
            .pref_rows
            .iter()
            .find(|row| row.key == *key)
            .map(|row| (row.control_rect, false)),
        SettingsHit::PrefFontSearch(key) => layout
            .pref_rows
            .iter()
            .find(|row| row.key == *key)
            .and_then(|row| row.font_panel.as_ref().map(|panel| (panel.search, false))),
        SettingsHit::PrefFontChoice(key, family) => layout
            .pref_rows
            .iter()
            .find(|row| row.key == *key)
            .and_then(|row| {
                row.font_panel.as_ref().and_then(|panel| {
                    panel
                        .items
                        .iter()
                        .find(|(name, _, _)| name == family)
                        .map(|(_, rect, _)| (*rect, false))
                })
            }),
        SettingsHit::SearchResult(page, key) => {
            search_result_layouts(model, &layout, content_height)
                .iter()
                .find(|row| row.page == *page && row.key == *key)
                .map(|row| (row.rect, false))
        }
        SettingsHit::SectionToggle(index) => layout
            .pref_sections
            .iter()
            .find(|(candidate, _)| candidate == index)
            .map(|(_, rect)| (*rect, false)),
        SettingsHit::SectionJump(index) => layout
            .section_chips
            .iter()
            .find(|(candidate, _, _)| candidate == index)
            .map(|(_, _, rect)| (*rect, false)),
        SettingsHit::BarWidgetOpen(index) => layout
            .pref_rows
            .iter()
            .find_map(|row| row.module_open.filter(|(i, _)| i == index).map(|(_, r)| (r, false))),
        SettingsHit::BarWidgetBack => bar_breadcrumb_back_rect(&layout).map(|rect| (rect, false)),
        SettingsHit::ReopenOnboarding => Some((about_reopen_button_rect(&layout), false)),
        SettingsHit::ResetPref(key) => pref_page::glass_action_layouts(model, &layout)
            .iter()
            .find(|(candidate, _, _)| matches!(candidate, SettingsHit::ResetPref(k) if k == key))
            .map(|(_, rect, _)| (*rect, false)),
        _ => None,
    }
}

/// Item index under window point `(x, y)` for an open text menu, if any.
pub fn settings_text_menu_item_at(
    menu: &SettingsTextMenu,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    let rect = settings_text_menu_rect(width, height, menu.x, menu.y);
    if !rect.contains(x, y) {
        return None;
    }
    let row = ((y - rect.y - SETTINGS_TEXT_MENU_PAD) / SETTINGS_TEXT_MENU_ROW_H).floor();
    if row < 0.0 || row >= SETTINGS_TEXT_MENU_ITEMS as f32 {
        return None;
    }
    Some(row as usize)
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
    /// Picker strip candidates in display order.
    pub wallpaper_candidates: Vec<std::path::PathBuf>,
    /// Cover-cropped thumbnails aligned with `wallpaper_candidates`
    /// (`None` until the precache worker has made one).
    pub wallpaper_thumbs: Vec<Option<std::sync::Arc<crate::icons::IconAsset>>>,
    /// Currently applied wallpaper (selected tile ring), if any.
    pub wallpaper_current: Option<std::path::PathBuf>,
    /// Animated horizontal picker-strip scroll offset in pixels.
    pub wallpaper_scroll: f32,
    /// True while the keyboard focus is on the Configure System window.
    pub keyboard_focus: bool,
    /// Whether the window shows Bwliss's own close button. Hidden while
    /// KitWM draws compositor titlebars (which already carry a close control).
    pub show_close: bool,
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
    /// binary end state from `sidebar_collapsed` (never the search), so
    /// stills and unit tests keep their snapped geometry.
    pub rail_t: Option<f32>,
    /// Rail scroll offset in pixels (animated toward its target with a
    /// 170 ms OutCubic tween, Lucid `navFlick`); `None` auto-centres the
    /// active page in the rail viewport.
    pub rail_scroll: Option<f32>,
    /// Caret/anchor byte indices into `search_query` (shared text-edit
    /// state; painting draws the blinking caret and selection from these).
    pub search_cursor: usize,
    pub search_anchor: usize,
    /// Open right-click text menu, if any.
    pub text_menu: Option<SettingsTextMenu>,
    /// Vertical scroll of the page content, mirroring the event loop's
    /// settings scroll so an open font dropdown can flip above its trigger
    /// when the pane bottom is near. Zero in unit tests unless set.
    pub content_scroll: f32,
    /// Maximum vertical scroll offset for the current page, used to size and
    /// place the pane's vertical scrollbar.
    pub scroll_limit: f32,
    /// True while a settings search input holds keyboard focus.
    pub search_focus: bool,
    /// Blink phase for editable input carets (defaults to `true` in tests).
    pub caret_visible: bool,
    /// The font dropdown currently open on this page, if any.
    pub font_dropdown: Option<FontDropdownModel>,
    pub font_scroll_rows: Option<f32>,
    pub fold_sections: bool,
    pub open_section: Option<usize>,
    /// Indices of collapsible sections currently expanded on this page.
    pub expanded_sections: Vec<usize>,
    /// Focused bar widget section open in breadcrumb full-view on `SettingsPage::Bar`.
    pub bar_widget: Option<usize>,
    /// SlideView position (`0.0` = Bar overview, `1.0` = focused module view).
    pub bar_widget_slide: f32,
    /// Saved Bar overview scroll offset so returning from a module never jumps.
    pub bar_overview_scroll: f32,
    /// True after a first click on the header Reset button (second click commits).
    pub reset_armed: bool,
    /// Compact live hardware/system status items for device & system pages.
    pub status_cards: Vec<(String, String)>,
    /// Font trigger holding keyboard focus (Tab on the Environment page),
    /// drawn with a focus ring; `Enter` opens its dropdown.
    pub font_focus_key: Option<&'static str>,
    pub focused_control: Option<SettingsHit>,
    /// Momentary action button currently armed for confirmation (first
    /// click arms, second click runs), mirroring Lucid's confirm step.
    pub armed_action: Option<&'static str>,
    /// Account card in the rail (Lucid UserCard).
    pub user_display: String,
    pub user_subtitle: String,
    pub user_initials: String,
    pub user_avatar: Option<std::sync::Arc<crate::icons::IconAsset>>,
    /// State for the folded Keybinds editor rendered inside `SettingsPage::Input`.
    pub keybinds: Option<super::KeybindsUiModel>,
    /// Cached doctor health checks so paint/hit never block on subprocesses.
    pub health_checks: Vec<bwliss_shell::health::HealthCheck>,
    pub health_loading: bool,
    pub health_fixing: Option<bwliss_shell::health::HealthFix>,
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
            hover: None,
            pressed: None,
            adapter,
            mark_tint: Some(ThemePalette::default().primary),
            logo_color: LogoColor::Accent,
            wallpaper_label: WALLPAPER_EMPTY.to_owned(),
            wallpaper_error: None,
            wallpaper_candidates: Vec::new(),
            wallpaper_thumbs: Vec::new(),
            wallpaper_current: None,
            wallpaper_scroll: 0.0,
            keyboard_focus: false,
            show_close: true,
            hyprland_tab: false,
            workspaces_shown: 0,
            notification_settings: Default::default(),
            pref_look: LookConfig::default(),
            pref_extra: serde_json::Map::new(),
            search_query: String::new(),
            sidebar_collapsed: false,
            rail_t: None,
            rail_scroll: None,
            search_cursor: 0,
            search_anchor: 0,
            text_menu: None,
            content_scroll: 0.0,
            scroll_limit: 0.0,
            search_focus: false,
            caret_visible: true,
            font_dropdown: None,
            font_scroll_rows: None,
            fold_sections: false,
            open_section: Some(0),
            expanded_sections: Vec::new(),
            bar_widget: None,
            bar_widget_slide: 0.0,
            bar_overview_scroll: 0.0,
            reset_armed: false,
            status_cards: Vec::new(),
            font_focus_key: None,
            focused_control: None,
            armed_action: None,
            user_display: String::new(),
            user_subtitle: String::new(),
            user_initials: String::new(),
            user_avatar: None,
            keybinds: None,
            health_checks: Vec::new(),
            health_loading: false,
            health_fixing: None,
        }
    }
}

pub fn settings_expanded(width: f32) -> bool {
    width >= 880.0
}

/// Vertical edge fade for a rail item at `y`, matching the OpenWith list's
/// scroll-edge gradient: rows fade in/out over the top and bottom of the rail
/// viewport, and the edge fade itself eases in only while content exists
/// beyond that edge so the resting top/bottom rows stay fully opaque.
pub fn settings_rail_scroll_fade(
    y: f32,
    top: f32,
    bottom: f32,
    scroll: f32,
    scroll_limit: f32,
    row_h: f32,
) -> f32 {
    let smooth01 = |t: f32| -> f32 {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let row_h = row_h.max(1.0);
    let edge = row_h * 0.65;
    let ramp = (row_h * 0.55).max(1.0);
    let top_strength = smooth01(scroll / ramp);
    let bottom_strength = smooth01((scroll_limit - scroll) / ramp);
    let top_t = smooth01((y - top) / edge);
    let bottom_t = smooth01((bottom - y) / edge);
    (1.0 - top_strength + top_strength * top_t)
        * (1.0 - bottom_strength + bottom_strength * bottom_t)
}

/// Whether the rail draws expanded, taking only the user's collapse toggle
/// (and the 880 px floor) into account. Searching must NOT unfold a
/// collapsed rail (user requirement, superseding Lucid's
/// `railSearch.focused || searching` clause): the `searching` argument is
/// kept for call-site compatibility and ignored.
pub fn settings_rail_expanded(width: f32, collapsed: bool, _searching: bool) -> bool {
    settings_expanded(width) && !collapsed
}

/// Fold target for the rail animation: 1 expanded, 0 folded. Below 880 the
/// rail always folds, whatever the saved preference says; an active search
/// query or search focus never unfolds it (see
/// [`settings_rail_expanded`]).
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

/// Smoothstep over `[edge0, edge1]`: 0 below, 1 above, eased at both ends
/// so fold fades start and settle without a derivative jump.
fn settings_rail_smoothstep(rail_t: f32, edge0: f32, edge1: f32) -> f32 {
    let t = ((rail_t.clamp(0.0, 1.0) - edge0) / (edge1 - edge0).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rail label fade: labels ease in over the middle-to-late fold and are
/// settled before the rail finishes opening. The shared nav-row widget
/// also slides icons with this fade, so starting at 0.30 (rather than
/// 0.50) keeps icons leaving their folded centre in step with the width
/// instead of jumping late.
pub fn settings_rail_label_fade(rail_t: f32) -> f32 {
    settings_rail_smoothstep(rail_t, 0.30, 0.85)
}

/// Heading/wordmark fade: group names and the wordmark arrive a little
/// later than the row labels, likewise eased at both ends.
pub fn settings_rail_heading_fade(rail_t: f32) -> f32 {
    settings_rail_smoothstep(rail_t, 0.45, 0.95)
}

/// Collapsed group rule fade: the small rule under a folded group
/// heading is gone by 35% of the unfold.
pub fn settings_rail_rule_fade(rail_t: f32) -> f32 {
    1.0 - settings_rail_smoothstep(rail_t, 0.0, 0.35)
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
    /// Horizontal picker strip viewport (tiles scroll inside it).
    pub strip: Rect,
    /// Bottom scrollbar track under the strip.
    pub scrollbar: Rect,
    pub prev: Rect,
    pub next: Rect,
    pub error_y: f32,
    /// Number of inline error lines that fit below the card.
    pub error_max_lines: usize,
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
    pub appearance_preview: Option<Rect>,
    pub status_strip: Option<Rect>,
    pub section_chips: Vec<(usize, &'static str, Rect)>,
    pub logo_card: Option<Rect>,
    pub logo_chips: Vec<(LogoColor, Rect)>,
    pub wallpaper: Option<WallpaperLayout>,
    pub compositor_segments: Vec<(bool, Rect)>,
    pub pref_page: Option<&'static bwliss_shell::prefs_schema::PrefPage>,
    pub pref_rows: Vec<PrefRowLayout>,
    pub pref_sections: Vec<(usize, Rect)>,
}

pub fn logo_section_geometry(
    top: f32,
    content_x: f32,
    content_w: f32,
) -> (Rect, Vec<(LogoColor, Rect)>) {
    let card_y = top;
    let desc_w = (content_w - 44.0).max(40.0);
    let lines = estimate_wrapped_lines(LOGO_DESC, desc_w, 13.0) as f32;
    let chips_top = card_y + 38.0 + lines * 17.0 + 10.0;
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

pub fn wallpaper_desc_lines(inner_w: f32) -> usize {
    estimate_wrapped_lines(WALLPAPER_DESC, inner_w, 13.0)
}

pub fn wallpaper_section_layout(
    content_x: f32,
    heading_y: f32,
    width: f32,
    tile_h: f32,
) -> WallpaperLayout {
    let inner_w = (width - WALLPAPER_CARD_PAD_X * 2.0).max(40.0);
    let lines = wallpaper_desc_lines(inner_w) as f32;
    let strip_top = 36.0 + lines * 18.0 + WALLPAPER_STRIP_GAP;
    let scrollbar_top = strip_top + tile_h + 6.0;
    let buttons_top = scrollbar_top + WALLPAPER_SCROLLBAR_H + 10.0;
    let card_h = buttons_top + WALLPAPER_BUTTON_H + 14.0;
    let card_y = heading_y + WALLPAPER_HEADING_GAP;
    let card = Rect {
        x: content_x,
        y: card_y,
        w: width,
        h: card_h,
    };
    // The strip (and its scrollbar) sit a comfort margin inside the card
    // padding on both sides — narrower than the card, never edge-to-edge.
    let strip_w = (width - WALLPAPER_STRIP_INSET_X * 2.0)
        .max(40.0)
        .min(inner_w);
    let strip = Rect {
        x: card.x + WALLPAPER_STRIP_INSET_X,
        y: card.y + strip_top,
        w: strip_w,
        h: tile_h,
    };
    let scrollbar = Rect {
        x: strip.x,
        y: card.y + scrollbar_top,
        w: strip.w,
        h: WALLPAPER_SCROLLBAR_H,
    };
    let button_w = ((inner_w - WALLPAPER_BUTTON_GAP) * 0.5).clamp(64.0, 132.0);
    let buttons_left =
        (card.right() - WALLPAPER_CARD_PAD_X - (button_w * 2.0 + WALLPAPER_BUTTON_GAP))
            .max(card.x + WALLPAPER_CARD_PAD_X);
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
        strip,
        scrollbar,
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
) -> WallpaperLayout {
    let heading_y = pane.y + 104.0;
    let inner_w = (content_w - WALLPAPER_CARD_PAD_X * 2.0).max(40.0);
    let tile_h =
        (pane.bottom() - 8.0 - WALLPAPER_ERROR_SPACE - heading_y - wallpaper_fixed_card_h(inner_w))
            .clamp(72.0, 224.0);
    let mut wallpaper = wallpaper_section_layout(content_x, heading_y, content_w, tile_h);
    wallpaper.error_max_lines = WALLPAPER_ERROR_MAX_LINES;
    wallpaper
}

pub fn page_shows_status_strip(page: SettingsPage) -> bool {
    matches!(
        page,
        SettingsPage::Monitors
            | SettingsPage::Audio
            | SettingsPage::Network
            | SettingsPage::Power
            | SettingsPage::Startup
            | SettingsPage::Storage
            | SettingsPage::Users
    )
}

fn layout_section_chips(
    page: &'static bwliss_shell::prefs_schema::PrefPage,
    x: f32,
    y: f32,
    max_w: f32,
) -> (Vec<(usize, &'static str, Rect)>, f32) {
    // Skip jump chips on short, quickly scrollable pages like Locale.
    if page.sections.len() < 4 || matches!(page.slug, "datetime" | "locale") {
        return (Vec::new(), y);
    }
    let chip_h = 30.0;
    let gap_x = 6.0;
    let gap_y = 6.0;
    let mut cx = x;
    let mut cy = y;
    let mut chips = Vec::with_capacity(page.sections.len());
    for (index, section) in page.sections.iter().enumerate() {
        let label = section.title;
        let cw = (label.chars().count() as f32 * 7.2 + 24.0).clamp(58.0, max_w);
        if cx > x && cx + cw > x + max_w + 0.5 {
            cx = x;
            cy += chip_h + gap_y;
        }
        chips.push((index, label, Rect::new(cx, cy, cw, chip_h)));
        cx += cw + gap_x;
    }
    (chips, cy + chip_h + 18.0)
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
    if !model.show_close {
        layout.reset.x = (layout.pane.right() - 18.0 - layout.reset.w).max(layout.pane.x + 8.0);
        layout.close = Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    if matches!(
        page,
        SettingsPage::About | SettingsPage::Health | SettingsPage::Matugen | SettingsPage::Search
    ) {
        layout.reset = Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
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

        let mut positions = Vec::with_capacity(NAV_PAGES.len());
        let mut cursor = top;
        for (index, (page, group, icon)) in NAV_PAGES.iter().copied().enumerate() {
            let group_start = index == 0 || NAV_PAGES[index - 1].1 != group;
            if group_start {
                cursor += heading_h;
            }
            positions.push((page, group, icon, cursor));
            cursor += stride;
        }
        let total_bottom = positions
            .last()
            .map(|(_, _, _, y)| y + row_h)
            .unwrap_or(top);
        let max_scroll = (total_bottom - bottom).max(0.0);
        // Hidden pages (Users/Search) have no rail row to centre: the
        // account card / search field already shows where you are.
        let selected = NAV_PAGES
            .iter()
            .position(|(candidate, ..)| *candidate == page)
            .unwrap_or(0);
        let viewport_h = (bottom - top).max(1.0);
        // `scroll` is a pixel offset (the event loop tweens it with a
        // 170 ms OutCubic, Lucid `navFlick`); `None` auto-centres the
        // selected page. Rows may sit part-way through the viewport while
        // the tween runs — painting clamps them to the rail viewport.
        let desired_scroll = match scroll {
            Some(px) => px.max(0.0),
            None => positions
                .get(selected)
                .map(|(_, _, _, y)| y - top - viewport_h * 0.5)
                .unwrap_or(0.0),
        };
        let scroll_px = desired_scroll.clamp(0.0, max_scroll);
        let first = positions
            .iter()
            .position(|(_, _, _, y)| *y + row_h > top + scroll_px - 0.01)
            .unwrap_or(NAV_PAGES.len().saturating_sub(1));
        self.rail_scroll_limit = max_scroll;
        self.rail_scroll = scroll_px;
        self.nav = positions
            .into_iter()
            .skip(first)
            .take_while(|(_, _, _, y)| *y - scroll_px < bottom + 0.01)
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
            if let Some((page, group, icon, y)) = NAV_PAGES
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
        x: pane.right() - 18.0 - 38.0,
        y: pane.y + 15.0,
        w: 38.0,
        h: 38.0,
    };
    let reset_w = 78.0;
    let reset = Rect {
        x: (close.x - reset_w - 8.0).max(pane.x + 8.0),
        y: pane.y + 17.0,
        w: reset_w,
        h: 34.0,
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

    let preview = match page {
        SettingsPage::Bar => Some(Rect {
            x: content_x,
            y: pane.y + 104.0,
            w: content_w,
            h: 146.0,
        }),
        SettingsPage::Dock => Some(Rect {
            x: content_x,
            y: pane.y + 104.0,
            w: content_w,
            h: 180.0,
        }),
        _ => None,
    };

    // Live theme swatch preview + Bwliss mark tint chips live together on Appearance.
    let appearance_preview = (page == SettingsPage::Appearance).then_some(Rect {
        x: content_x,
        y: pane.y + 104.0,
        w: content_w,
        h: 96.0,
    });
    let (logo_card, logo_chips) = if let Some(hero) = appearance_preview {
        let (card, chips) = logo_section_geometry(hero.bottom() + 8.0, content_x, content_w);
        (Some(card), chips)
    } else {
        (None, Vec::new())
    };

    // Wallpaper page owns the full-width picker strip directly at the top.
    let wallpaper = (page == SettingsPage::General)
        .then(|| general_section_layout(pane, content_x, content_w));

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
        appearance_preview,
        status_strip: None,
        section_chips: Vec::new(),
        logo_card,
        logo_chips,
        wallpaper,
        compositor_segments,
        pref_page,
        pref_rows: Vec::new(),
        pref_sections: Vec::new(),
    };
    layout.layout_navigation(height, page, None);
    layout
}

pub fn pref_page_for(page: SettingsPage) -> Option<&'static bwliss_shell::prefs_schema::PrefPage> {
    if matches!(
        page,
        SettingsPage::Notifications
            | SettingsPage::Matugen
            | SettingsPage::Health
            | SettingsPage::About
            | SettingsPage::Search
    ) {
        return None;
    }
    if page == SettingsPage::Bar {
        return Some(&bwliss_shell::prefs_schema::BAR_PAGE);
    }
    if page == SettingsPage::Dock {
        return Some(&bwliss_shell::prefs_schema::DOCK_PAGE);
    }
    let slug = page.slug();
    bwliss_shell::prefs_schema::PAGES
        .iter()
        .copied()
        .find(|pref| pref.slug == slug)
}

pub fn with_pref_layout(mut layout: SettingsLayout, model: &SettingsModel) -> SettingsLayout {
    if model.page == SettingsPage::General
        && model
            .pref_extra
            .get("wallpaperScrollAxis")
            .and_then(serde_json::Value::as_str)
            == Some("vertical")
    {
        let heading_y = layout.pane.y + 104.0;
        let mut wp = wallpaper_section_layout(
            layout.content_x,
            heading_y,
            layout.content_w,
            VERTICAL_STRIP_H_SETTINGS,
        );
        let tile_w = VERTICAL_TILE_W_SETTINGS.min((wp.strip.w - 40.0).max(120.0));
        wp.scrollbar = vertical_scrollbar_rect(wp.strip, tile_w, WALLPAPER_SCROLLBAR_H);
        wp.error_max_lines = WALLPAPER_ERROR_MAX_LINES;
        layout.wallpaper = Some(wp);
    }
    if page_shows_status_strip(model.page) && !model.status_cards.is_empty() {
        let count = model.status_cards.len().min(4);
        let cols = if layout.content_w >= 460.0 && count > 1 { 2 } else { 1 };
        let rows = count.div_ceil(cols);
        let tile_h = 56.0;
        let gap = 8.0;
        let h = rows as f32 * tile_h + rows.saturating_sub(1) as f32 * gap;
        layout.status_strip = Some(Rect::new(layout.content_x, layout.pane.y + 104.0, layout.content_w, h));
    }
    if let Some(mut page) = layout.pref_page {
        if model.page == SettingsPage::Bar {
            if let Some(mod_idx) = model.bar_widget {
                if let Some(mod_page) = bwliss_shell::prefs_schema::BAR_MODULE_PAGES.get(mod_idx) {
                    page = mod_page;
                    layout.pref_page = Some(mod_page);
                }
            }
        }
        let mut start_y = if model.page == SettingsPage::Compositor {
            layout
                .compositor_segments
                .last()
                .map_or(layout.pane.y + 104.0, |(_, rect)| rect.bottom() + 24.0)
        } else if matches!(model.page, SettingsPage::Bar | SettingsPage::Dock) {
            layout
                .preview
                .map_or(layout.pane.y + 104.0, |preview| preview.bottom() + 18.0)
        } else if model.page == SettingsPage::Appearance {
            layout
                .logo_card
                .map_or(layout.pane.y + 104.0, |card| card.bottom() + 20.0)
        } else if model.page == SettingsPage::General {
            layout
                .wallpaper
                .as_ref()
                .map_or(layout.pane.y + 104.0, |w| {
                    w.card.bottom() + WALLPAPER_ERROR_SPACE + 20.0
                })
        } else if let Some(strip) = layout.status_strip {
            strip.bottom() + 20.0
        } else {
            layout.pane.y + 104.0
        };
        let (chips, after_chips) = if model.page == SettingsPage::Bar && model.bar_widget.is_some()
        {
            (Vec::new(), start_y + 62.0)
        } else {
            layout_section_chips(page, layout.content_x, start_y, layout.content_w)
        };
        layout.section_chips = chips;
        start_y = after_chips;
        (layout.pref_rows, layout.pref_sections) =
            pref_page::layout_page(page, &layout, model, start_y);
    }
    layout
}

/// Maps every Bar `Modules` toggle key to its `BAR_MODULE_PAGES` index.
pub fn bar_module_section(key: &str) -> Option<usize> {
    match key {
        "showStart" => Some(0),
        "showWorkspaces" => Some(1),
        "showMedia" => Some(2),
        "showTray" => Some(3),
        "showKbLayout" => Some(4),
        "showClock" => Some(5),
        "showNotifications" => Some(6),
        "showSystem" => Some(7),
        "showWindow" => Some(8),
        _ => None,
    }
}

/// Rect of the Edit Mode-style `46×46` back badge shown inside a Bar module view.
pub fn bar_breadcrumb_back_rect(layout: &SettingsLayout) -> Option<Rect> {
    let y = layout
        .preview
        .map_or(layout.pane.y + 104.0, |preview| preview.bottom() + 18.0);
    Some(Rect::new(layout.content_x, y, 46.0, 46.0))
}

/// Vertical extent occupied by a `paint_license_group` block.
pub fn license_group_height(item_count: usize) -> f32 {
    let row_h = 54.0;
    let gap = 3.0;
    24.0 + item_count as f32 * row_h + item_count.saturating_sub(1) as f32 * gap + 18.0
}

/// Centered pill button rect at the very bottom of the About page.
pub fn about_reopen_button_rect(layout: &SettingsLayout) -> Rect {
    let top = layout.pane.y + 104.0;
    let y = top
        + 176.0
        + 28.0
        + 24.0
        + (84.0 + 6.0) * 2.0
        + 84.0
        + 30.0
        + license_group_height(8)
        + license_group_height(9)
        + license_group_height(6)
        + 14.0;
    let w = 186.0_f32.min(layout.content_w);
    let h = 36.0;
    Rect::new(layout.content_x + (layout.content_w - w) * 0.5, y, w, h)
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
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    key: &str,
    bounds: Rect,
    fraction: f32,
    intervals: u32,
    label: &str,
    enabled: bool,
) {
    let hot_t = anim.slider_hot(key).unwrap_or_else(|| {
        let dragging = model.pressed.as_ref().and_then(settings_slider_key) == Some(key);
        let hot = dragging || model.hover.as_ref().and_then(settings_slider_key) == Some(key);
        if hot {
            1.0
        } else {
            0.0
        }
    });
    let drag_t = anim.slider_drag(key).unwrap_or_else(|| {
        if model.pressed.as_ref().and_then(settings_slider_key) == Some(key) {
            1.0
        } else {
            0.0
        }
    });
    let ink = if enabled {
        palette.primary
    } else {
        palette.outline_variant
    };
    glint::sliders::paint_number_slider(
        scene,
        &glint::sliders::NumberSliderSpec {
            bounds,
            fraction,
            hot_t,
            drag_t,
            intervals,
            label,
            accent: ink,
            inactive_base: palette.container_highest,
            inactive_hot: palette.secondary_container,
            on_accent: palette.on_primary,
            bubble_idle: palette.container_highest,
            bubble_idle_ink: palette.on_surface_variant,
        },
    );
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
        let h = if hit.description.trim().is_empty() {
            52.0
        } else {
            68.0
        };
        let rect = Rect {
            x: layout.content_x,
            y,
            w: layout.content_w,
            h,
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

pub const SETTINGS_STICKY_HEADER_H: f32 = 56.0;
pub const SETTINGS_SCROLLBAR_W: f32 = 10.0;

/// Scrollbar geometry for the Configure System content pane, matching Lucid's
/// `Settings.qml` (`topPadding: pageHeader.height`, `bottomPadding: content.radius`).
pub fn settings_pane_scrollbar_metrics(
    model: &SettingsModel,
    scroll: f32,
    scroll_limit: f32,
) -> Option<glint::widgets::ScrollbarMetrics> {
    if scroll_limit <= 0.5 {
        return None;
    }
    let layout = settings_layout_for(model, model.height, model.page);
    let top_pad = SETTINGS_STICKY_HEADER_H;
    let bottom_pad = PANE_RADIUS;
    let track_h = (layout.pane.h - top_pad - bottom_pad).max(0.0);
    let track = Rect::new(
        layout.pane.right() - SETTINGS_SCROLLBAR_W - 2.0,
        layout.pane.y + top_pad,
        SETTINGS_SCROLLBAR_W,
        track_h,
    );
    glint::widgets::scrollbar_metrics(
        track,
        layout.pane.h,
        layout.pane.h + scroll_limit,
        scroll,
        28.0,
    )
}

/// Scrollbar geometry for the navigation rail when pages overflow vertically.
pub fn settings_rail_scrollbar_metrics(
    layout: &SettingsLayout,
    height: f32,
) -> Option<glint::widgets::ScrollbarMetrics> {
    if layout.rail_scroll_limit <= 0.01 {
        return None;
    }
    let top = layout.search.bottom() + 8.0;
    let bottom = (height - 8.0).max(top + 1.0);
    let viewport_h = bottom - top;
    // Total content height is exactly viewport + max scroll (pixels).
    let content_h = viewport_h + layout.rail_scroll_limit;
    let track = Rect::new(layout.rail_w - 10.0, top, 8.0, viewport_h);
    glint::widgets::scrollbar_metrics(track, viewport_h, content_h, layout.rail_scroll, 28.0)
}

/// Full content layout built exactly as painted (content-height based,
/// pref rows applied) — the single geometry source for wallpaper strip
/// drag/wheel/scrollbar handling. Building it at the *window* height
/// instead diverges from the painted strip: tile height and the
/// stacked-vs-columns choice both depend on the height passed in, so
/// the drag track/limit would not match the thumb under the pointer.
pub fn wallpaper_content_layout(model: &SettingsModel, content_height: f32) -> SettingsLayout {
    with_pref_layout(
        settings_layout_for(model, content_height, model.page),
        model,
    )
}

/// Scroll offset for a wallpaper scrollbar-thumb drag that preserves
/// the grab point: the offset at press plus the pointer travel scaled
/// by content-per-track-pixel. A press with no travel never moves the
/// strip (unlike re-centring the thumb on the pointer, which jumps by
/// up to half the thumb's travel).
pub fn wallpaper_scrollbar_drag_offset(
    start_scroll: f32,
    dx: f32,
    track_w: f32,
    thumb_w: f32,
    limit: f32,
) -> f32 {
    let limit = limit.max(0.0);
    let travel = (track_w - thumb_w).max(0.0);
    if travel <= 0.0 || limit <= 0.0 {
        return start_scroll.clamp(0.0, limit);
    }
    (start_scroll + dx * limit / travel).clamp(0.0, limit)
}

/// Scrollbar geometry for the wallpaper picker strip (horizontal or vertical).
pub fn settings_wallpaper_scrollbar_metrics(
    model: &SettingsModel,
    layout: &SettingsLayout,
    scroll: f32,
) -> Option<glint::widgets::ScrollbarMetrics> {
    let wallpaper = layout.wallpaper.as_ref()?;
    if wallpaper_is_vertical(model) {
        let content_h = wallpaper_scrollbar_content_height(
            model.wallpaper_candidates.len(),
            wallpaper.strip.h,
        );
        glint::widgets::scrollbar_metrics(
            wallpaper.scrollbar,
            wallpaper.strip.h,
            content_h,
            wallpaper_scroll_to_vertical(scroll),
            VERTICAL_SCROLLBAR_MIN_THUMB,
        )
    } else {
        let content_w = wallpaper_scrollbar_content_width(
            model.wallpaper_candidates.len(),
            wallpaper.strip.w,
        );
        glint::widgets::scrollbar_metrics_h(
            wallpaper.scrollbar,
            wallpaper.strip.w,
            content_w,
            scroll,
            28.0,
        )
    }
}

pub fn settings_hit_scrolled(
    model: &SettingsModel,
    x: f32,
    y: f32,
    content_height: f32,
    scroll: f32,
) -> Option<SettingsHit> {
    // An open text context menu floats above everything (including an
    // open font dropdown's filter field).
    if let Some(menu) = &model.text_menu {
        if let Some(item) = settings_text_menu_item_at(menu, model.width, model.height, x, y) {
            return Some(SettingsHit::TextMenuItem(item));
        }
    }
    if matches!(model.pressed, Some(SettingsHit::PaneScrollbar)) {
        return Some(SettingsHit::PaneScrollbar);
    }
    if matches!(model.pressed, Some(SettingsHit::RailScrollbar)) {
        return Some(SettingsHit::RailScrollbar);
    }
    if matches!(
        model.pressed,
        Some(SettingsHit::PrefValue(..) | SettingsHit::NotificationValue(..))
    ) {
        let layout = with_pref_layout(
            settings_layout_for(model, content_height, model.page),
            model,
        );
        if let Some(SettingsHit::PrefValue(key, pressed_val)) = model.pressed {
            let row = layout.pref_rows.iter().find(|row| row.key == key)?;
            if row.control.prefers_stepper() || row.key == "glassAmount" {
                return Some(SettingsHit::PrefValue(key, pressed_val));
            }
            return row
                .slider_value(x)
                .map(|value| SettingsHit::PrefValue(key, value));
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
    if let Some(metrics) = settings_rail_scrollbar_metrics(&layout, model.height) {
        if metrics.track.contains(x, y) {
            return Some(SettingsHit::RailScrollbar);
        }
    }
    if !layout.pane.contains(x, y) {
        return None;
    }
    if let Some(metrics) = settings_pane_scrollbar_metrics(model, scroll, model.scroll_limit) {
        if metrics.track.contains(x, y) {
            return Some(SettingsHit::PaneScrollbar);
        }
    }
    let layout = with_pref_layout(
        settings_layout_for(model, content_height, model.page),
        model,
    );
    // Pinned section jump chips sit in window coordinates below the sticky
    // header bar. Test them BEFORE shadowing `y` with `y + scroll`, and eat
    // clicks inside the pinned bar so nothing passes through to rows behind.
    if !layout.section_chips.is_empty() {
        let pinned_y = layout.pane.y + 62.0;
        let chips_top = layout
            .section_chips
            .iter()
            .map(|(_, _, r)| r.y)
            .fold(f32::INFINITY, f32::min);
        let chips_bottom = layout
            .section_chips
            .iter()
            .map(|(_, _, r)| r.bottom())
            .fold(f32::NEG_INFINITY, f32::max);
        if chips_top - scroll < pinned_y {
            let shift_y = pinned_y - chips_top;
            let bar_h = (chips_bottom - chips_top) + 12.0;
            for &(index, _, orig_rect) in &layout.section_chips {
                let rect = Rect::new(orig_rect.x, orig_rect.y + shift_y, orig_rect.w, orig_rect.h);
                if rect.contains(x, y) {
                    return Some(SettingsHit::SectionJump(index));
                }
            }
            if y < pinned_y - 6.0 + bar_h {
                return None;
            }
        }
    }
    // Never let scrolled-out content behind the sticky title bar steal hits
    // or switch the cursor to an I-beam.
    if scroll > 0.5 && y < layout.pane.y + 62.0 {
        return None;
    }
    let y = y + scroll;
    if model.page == SettingsPage::Notifications {
        return notification_settings::hit(model, &layout, x, y);
    }
    if model.page == SettingsPage::Matugen {
        return matugen_settings::hit(model, &layout, x, y);
    }
    if model.page == SettingsPage::Health {
        return health_settings::hit(model, &layout, x, y);
    }
    if model.page == SettingsPage::About {
        if about_reopen_button_rect(&layout).contains(x, y) {
            return Some(SettingsHit::ReopenOnboarding);
        }
        return None;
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
    for (choice, rect) in &layout.logo_chips {
        if rect.contains(x, y) {
            return Some(SettingsHit::Logo(*choice));
        }
    }
    if model.page == SettingsPage::Bar && model.bar_widget.is_some() {
        if let Some(back) = bar_breadcrumb_back_rect(&layout) {
            if back.contains(x, y) {
                return Some(SettingsHit::BarWidgetBack);
            }
        }
    }
    for &(index, _, rect) in &layout.section_chips {
        if rect.contains(x, y) {
            return Some(SettingsHit::SectionJump(index));
        }
    }
    if let Some(wallpaper) = &layout.wallpaper {
        // Hit pad around the thin painted thumb (see
        // WALLPAPER_SCROLLBAR_HIT_PAD_*): aiming a few px off the
        // visible bar still grabs it.
        let vertical_mode = model
            .pref_extra
            .get("wallpaperScrollAxis")
            .and_then(serde_json::Value::as_str)
            == Some("vertical");
        let scrollbar_hit = if vertical_mode {
            Rect {
                x: wallpaper.scrollbar.x - WALLPAPER_SCROLLBAR_HIT_PAD_BEFORE,
                y: wallpaper.scrollbar.y,
                w: wallpaper.scrollbar.w
                    + WALLPAPER_SCROLLBAR_HIT_PAD_BEFORE
                    + WALLPAPER_SCROLLBAR_HIT_PAD_AFTER,
                h: wallpaper.scrollbar.h,
            }
        } else {
            Rect {
                x: wallpaper.scrollbar.x,
                y: wallpaper.scrollbar.y - WALLPAPER_SCROLLBAR_HIT_PAD_BEFORE,
                w: wallpaper.scrollbar.w,
                h: wallpaper.scrollbar.h
                    + WALLPAPER_SCROLLBAR_HIT_PAD_BEFORE
                    + WALLPAPER_SCROLLBAR_HIT_PAD_AFTER,
            }
        };
        let has_overflow = model.wallpaper_candidates.len() > 1;
        if scrollbar_hit.contains(x, y) && has_overflow {
            return Some(SettingsHit::WallpaperScrollbar);
        }
        if wallpaper.strip.contains(x, y) {
            let mut best: Option<(f32, usize)> = None;
            for index in 0..model.wallpaper_candidates.len() {
                let (base, norm_signed) = if vertical_mode {
                    let tile_w =
                        VERTICAL_TILE_W_SETTINGS.min((wallpaper.strip.w - 48.0).max(120.0));
                    let tile_h = VERTICAL_TILE_H_SETTINGS;
                    let step = wallpaper_vertical_step();
                    let scroll_y = wallpaper_scroll_to_vertical(model.wallpaper_scroll);
                    let r = wallpaper_vertical_tile_rect(
                        wallpaper.strip,
                        index,
                        tile_w,
                        tile_h,
                        step,
                        scroll_y,
                    );
                    let n = ((r.cy() - wallpaper.strip.cy()) / (wallpaper.strip.h * 0.44).max(1.0))
                        .clamp(-1.5, 1.5);
                    (r, n)
                } else {
                    let base = wallpaper_tile_rect(wallpaper.strip, index, model.wallpaper_scroll);
                    let card_h = WALLPAPER_TILE_H.min((wallpaper.strip.h - 28.0).max(48.0));
                    let r = Rect::new(
                        base.x,
                        wallpaper.strip.cy() - card_h * 0.5,
                        base.w,
                        card_h,
                    );
                    let n = ((r.cx() - wallpaper.strip.cx()) / (wallpaper.strip.w * 0.42).max(1.0))
                        .clamp(-1.5, 1.5);
                    (r, n)
                };
                let d = norm_signed.abs();
                let s = cover_card_scale(d, vertical_mode);
                let hit_rect = Rect::new(
                    base.cx() - base.w * s * 0.5,
                    base.cy() - base.h * s * 0.5,
                    base.w * s,
                    base.h * s,
                );
                if hit_rect.contains(x, y) && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, index));
                }
            }
            if let Some((_, index)) = best {
                return Some(SettingsHit::WallpaperTile(index));
            }
        }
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
    // On the Compositor page's Hyprland tab the declarative rows are not
    // painted (that tab shows info text in the same space), so they must
    // not take hits either.
    if model.page == SettingsPage::Input {
        if let Some(kb_hit) = super::keybinds_ui::hit(model, &layout, x, y) {
            return Some(kb_hit);
        }
    }
    if layout.pref_page.is_some() && !(model.page == SettingsPage::Compositor && model.hyprland_tab)
    {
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
    font_dropdown_window_at_point(model, y, content_height, scroll, key).map(|(first, _, _)| first)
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
mod rail_tests {
    use super::*;

    #[test]
    fn search_never_unfolds_a_collapsed_rail() {
        // Collapsed + searching (or search-focused) stays folded.
        assert_eq!(settings_rail_target_t(1200.0, true, true), 0.0);
        assert_eq!(settings_rail_target_t(1200.0, true, false), 0.0);
        assert!(!settings_rail_expanded(1200.0, true, true));
        // Expanded preference is unaffected by the query either way.
        assert_eq!(settings_rail_target_t(1200.0, false, true), 1.0);
        assert_eq!(settings_rail_target_t(1200.0, false, false), 1.0);
        // Below 880 the rail always folds.
        assert_eq!(settings_rail_target_t(800.0, false, true), 0.0);
        // Layout-level: a searching collapsed model builds a narrow rail.
        let mut model = SettingsModel::new(String::new());
        model.sidebar_collapsed = true;
        model.search_query = "accent".to_owned();
        let layout = settings_layout_for(&model, model.height, model.page);
        assert_eq!(layout.rail_t, 0.0);
        assert_eq!(layout.rail_w, RAIL_NARROW);
    }

    #[test]
    fn rail_scroll_is_a_smooth_pixel_offset() {
        let mut model = SettingsModel::new(String::new());
        model.height = 420.0;
        model.rail_scroll = Some(37.5);
        let layout = settings_layout_for(&model, model.height, model.page);
        assert!(
            layout.rail_scroll_limit > 37.5,
            "limit {}",
            layout.rail_scroll_limit
        );
        assert!(
            (layout.rail_scroll - 37.5).abs() < 1e-4,
            "scroll {}",
            layout.rail_scroll
        );
        // Rows slide continuously: the first visible row sits part-way up
        // and a row partially below the viewport is still present for the
        // edge fade to paint.
        let first = layout.nav.first().expect("nav rows");
        assert!(
            first.3.y < layout.search.bottom() + 8.0 + 42.0,
            "first row y {}",
            first.3.y
        );
        let last = layout.nav.last().expect("last nav row");
        assert!(last.3.bottom() <= model.height + 42.0);
        // Clamped past the end.
        model.rail_scroll = Some(1.0e9);
        let layout = settings_layout_for(&model, model.height, model.page);
        assert!((layout.rail_scroll - layout.rail_scroll_limit).abs() < 1e-4);
        // Scrollbar metrics use the same pixel units.
        let metrics =
            settings_rail_scrollbar_metrics(&layout, model.height).expect("rail scrollbar");
        assert!((metrics.thumb.y - metrics.track.y).abs() < metrics.track.h);
    }

    #[test]
    fn rail_scroll_fade_eases_partial_rows_at_both_edges() {
        let top = 196.0;
        let bottom = 600.0;
        let row_h = 38.0;
        let limit = 200.0;
        // At the top rest, even a row sitting at the viewport edge is opaque.
        assert_eq!(
            settings_rail_scroll_fade(top, top, bottom, 0.0, limit, row_h),
            1.0
        );
        // Mid-scroll, rows fade in across the top edge and out across the bottom.
        let scroll = 100.0;
        let at_top = settings_rail_scroll_fade(top, top, bottom, scroll, limit, row_h);
        let inside = settings_rail_scroll_fade(top + 40.0, top, bottom, scroll, limit, row_h);
        let at_bottom = settings_rail_scroll_fade(bottom, top, bottom, scroll, limit, row_h);
        let entering = settings_rail_scroll_fade(top + 10.0, top, bottom, scroll, limit, row_h);
        assert!(at_top < 0.01 && at_bottom < 0.01);
        assert!((inside - 1.0).abs() < 1e-4);
        assert!(entering > at_top && entering < inside);
        // At the bottom rest, the bottom edge is opaque again.
        assert_eq!(
            settings_rail_scroll_fade(bottom, top, bottom, limit, limit, row_h),
            1.0
        );
    }

    #[test]
    fn wallpaper_strip_stays_comfortably_inside_its_card() {
        for (width, tile_h) in [
            (900.0, WALLPAPER_TILE_H),
            (520.0, WALLPAPER_TILE_H),
            (340.0, 32.0),
        ] {
            let layout = wallpaper_section_layout(100.0, 200.0, width, tile_h);
            let card = layout.card;
            let strip = layout.strip;
            assert!(
                strip.x >= card.x + WALLPAPER_STRIP_INSET_X - 1e-4,
                "{strip:?} vs {card:?}"
            );
            assert!(
                strip.right() <= card.right() - WALLPAPER_STRIP_INSET_X + 1e-4,
                "{strip:?} vs {card:?}"
            );
            assert!(
                strip.y >= card.y && strip.bottom() <= card.bottom(),
                "{strip:?} vs {card:?}"
            );
            assert!(layout.scrollbar.x >= card.x && layout.scrollbar.right() <= card.right());
            assert!(layout.scrollbar.y >= card.y && layout.scrollbar.bottom() <= card.bottom());
            assert!(
                layout.prev.x >= card.x && layout.next.right() <= card.right(),
                "buttons OOB at width {width}"
            );
            // Tiles never paint outside the (narrower) strip at any scroll.
            let max_scroll = wallpaper_scroll_limit(9, strip.w);
            for scroll in [0.0, max_scroll * 0.5, max_scroll] {
                for index in 0..9 {
                    let tile = wallpaper_tile_rect(strip, index, scroll);
                    let vis_x = tile.x.max(strip.x);
                    let vis_r = tile.right().min(strip.right());
                    if vis_r > vis_x {
                        assert!(vis_x >= strip.x && vis_r <= strip.right());
                    }
                    assert!(tile.y >= card.y && tile.bottom() <= card.bottom());
                }
            }
        }
    }

    #[test]
    fn text_menu_rect_clamps_and_hit_tests_items() {
        let rect = settings_text_menu_rect(800.0, 600.0, 780.0, 590.0);
        assert!(
            rect.right() <= 800.0 - 8.0 + 1.0 && rect.bottom() <= 600.0 - 8.0 + 1.0,
            "{rect:?}"
        );
        let menu = SettingsTextMenu {
            x: 100.0,
            y: 100.0,
            hover: None,
            has_selection: true,
            can_paste: true,
        };
        let rect = settings_text_menu_rect(800.0, 600.0, menu.x, menu.y);
        assert_eq!(
            settings_text_menu_item_at(
                &menu,
                800.0,
                600.0,
                rect.x + 10.0,
                rect.y + SETTINGS_TEXT_MENU_PAD + 5.0
            ),
            Some(0)
        );
        assert_eq!(
            settings_text_menu_item_at(
                &menu,
                800.0,
                600.0,
                rect.x + 10.0,
                rect.y + SETTINGS_TEXT_MENU_PAD + SETTINGS_TEXT_MENU_ROW_H * 3.0 + 5.0
            ),
            Some(3)
        );
        assert_eq!(
            settings_text_menu_item_at(&menu, 800.0, 600.0, rect.x + 10.0, rect.y + 2.0),
            None
        );
        assert_eq!(
            settings_text_menu_item_at(&menu, 800.0, 600.0, 10.0, 10.0),
            None
        );
        assert!(settings_text_menu_item_enabled(0, true, false));
        assert!(!settings_text_menu_item_enabled(0, false, true));
        assert!(!settings_text_menu_item_enabled(1, false, true));
        assert!(!settings_text_menu_item_enabled(2, true, false));
        assert!(settings_text_menu_item_enabled(2, false, true));
        assert!(settings_text_menu_item_enabled(3, false, false));
    }
}

#[cfg(test)]
mod font_window_tests {
    use super::*;

    #[test]
    fn scrollbar_window_maps_track_ends_to_first_and_last_windows() {
        let families: Vec<String> = (0..12).map(|index| format!("Font {index:02}")).collect();
        let mut model = SettingsModel::new(String::new());
        model.page = SettingsPage::Environment;
        // Short pane: the mono-font panel flips above its trigger and
        // shows fewer than the nominal rows.
        model.height = 520.0;
        model.font_dropdown = Some(FontDropdownModel {
            key: "envMonoFont",
            filter: String::new(),
            filter_cursor: 0,
            filter_anchor: 0,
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
        let (track_top, track_bottom, rows, total) = (
            panel.track.y,
            panel.track.bottom(),
            panel.visible_rows,
            panel.total,
        );
        assert_eq!(total, 12);
        assert!(rows >= 1 && rows <= 6, "visible rows {rows}");

        let (first, at_top_rows, at_top_total) =
            font_dropdown_window_at_point(&model, track_top, 1600.0, 0.0, "envMonoFont")
                .expect("window at track top missing");
        assert_eq!((first, at_top_rows, at_top_total), (0, rows, total));

        let (first, at_bottom_rows, at_bottom_total) =
            font_dropdown_window_at_point(&model, track_bottom, 1600.0, 0.0, "envMonoFont")
                .expect("window at track bottom missing");
        assert_eq!((at_bottom_rows, at_bottom_total), (rows, total));
        assert_eq!(first + rows, total, "bottom window ends at the last row");
    }
}
