// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher modes, session actions, result rows and trailing hints.

use super::*;

/// The launcher's tabs, in the order the mode bar and Ctrl+1..6 present them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LauncherMode {
    #[default]
    Apps,
    Commands,
    Clipboard,
    Wallpapers,
    Themes,
    Power,
    Web,
    Run,
    Emoji,
    /// Open-window switcher reached with the `>windows` prefix. It is not one
    /// of Lucid's six head tabs, so `TABS` and `CYCLE` keep their length.
    Windows,
}

impl LauncherMode {
    pub const TABS: [Self; 6] = [
        Self::Apps,
        Self::Commands,
        Self::Clipboard,
        Self::Wallpapers,
        Self::Themes,
        Self::Power,
    ];
    /// Modes Tab and Shift+Tab walk. Power leaves for the session screen in
    /// Lucid, so it is skipped by the cycle while Ctrl+6 still reaches it.
    pub const CYCLE: [Self; 5] = [
        Self::Apps,
        Self::Commands,
        Self::Clipboard,
        Self::Wallpapers,
        Self::Themes,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Apps => "apps",
            Self::Commands => "commands",
            Self::Clipboard => "clipboard",
            Self::Wallpapers => "wallpaper",
            Self::Themes => "theme",
            Self::Power => "power",
            Self::Web => "web",
            Self::Run => "run",
            Self::Emoji => "emoji",
            Self::Windows => "windows",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Apps => "Apps",
            Self::Commands => "Commands",
            Self::Clipboard => "Clipboard",
            Self::Wallpapers => "Wallpapers",
            Self::Themes => "Themes",
            Self::Power => "Power",
            Self::Web => "Web",
            Self::Run => "Run",
            Self::Emoji => "Emoji",
            Self::Windows => "Windows",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Apps => "apps",
            Self::Commands => "keyboard_command_key",
            Self::Clipboard => "content_paste",
            Self::Wallpapers => "wallpaper",
            Self::Themes => "palette",
            Self::Power => "power_settings_new",
            Self::Web => "travel_explore",
            Self::Run => "terminal_2",
            Self::Emoji => "mood",
            Self::Windows => "select_window",
        }
    }

    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Apps => "",
            Self::Commands => ">",
            Self::Clipboard => ">clip",
            Self::Wallpapers => ">wallpaper",
            Self::Themes => ">theme",
            Self::Power => ">power",
            Self::Web => "?",
            Self::Run => "$",
            Self::Emoji => ":",
            Self::Windows => ">windows",
        }
    }

    #[must_use]
    pub const fn placeholder(self) -> &'static str {
        match self {
            Self::Apps => "Search apps and settings",
            Self::Commands => "Search commands",
            Self::Clipboard => "Search clipboard history",
            Self::Wallpapers => "Search wallpapers",
            Self::Themes => "Search themes",
            Self::Power => "Search session actions",
            Self::Web => "Search the web",
            Self::Run => "Type a command line",
            Self::Emoji => "Find an emoji",
            Self::Windows => "Switch windows",
        }
    }

    #[must_use]
    pub const fn is_list_mode(self) -> bool {
        matches!(
            self,
            Self::Apps
                | Self::Commands
                | Self::Clipboard
                | Self::Wallpapers
                | Self::Themes
                | Self::Power
                | Self::Windows
        )
    }

    #[must_use]
    pub fn tab_at(index: usize) -> Option<Self> {
        Self::TABS.get(index).copied()
    }

    /// Lucid's mode prefix table, checked most specific first.
    #[must_use]
    pub fn for_query(raw: &str) -> Self {
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with(">windows") {
            Self::Windows
        } else if lower.starts_with(">wallpaper") {
            Self::Wallpapers
        } else if lower.starts_with(">theme") {
            Self::Themes
        } else if lower.starts_with(">clip") {
            Self::Clipboard
        } else if lower.starts_with(">live") {
            Self::Wallpapers
        } else if lower.starts_with(">power") {
            Self::Power
        } else if lower.starts_with('>') {
            Self::Commands
        } else if lower.starts_with('?') {
            Self::Web
        } else if lower.starts_with('$') {
            Self::Run
        } else if lower.starts_with(':') {
            Self::Emoji
        } else {
            Self::Apps
        }
    }

    /// The prefix actually present on the raw query. `>live` maps to the
    /// wallpaper tab while still stripping the characters typed after it.
    pub fn matched_prefix(raw: &str) -> &'static str {
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with(">windows") {
            ">windows"
        } else if lower.starts_with(">wallpaper") {
            ">wallpaper"
        } else if lower.starts_with(">theme") {
            ">theme"
        } else if lower.starts_with(">clip") {
            ">clip"
        } else if lower.starts_with(">live") {
            ">live"
        } else if lower.starts_with(">power") {
            ">power"
        } else if lower.starts_with('>') {
            ">"
        } else if lower.starts_with('?') {
            "?"
        } else if lower.starts_with('$') {
            "$"
        } else if lower.starts_with(':') {
            ":"
        } else {
            ""
        }
    }
}

/// Trimmed text after the active mode prefix.
#[must_use]
pub fn query_for(raw: &str) -> &str {
    let prefix = LauncherMode::matched_prefix(raw);
    raw.get(prefix.len()..).unwrap_or("").trim()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Suspend,
    Logout,
    Reboot,
    Shutdown,
}

impl PowerAction {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Suspend,
        Self::Logout,
        Self::Reboot,
        Self::Shutdown,
    ];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Suspend => "Suspend",
            Self::Logout => "Log out",
            Self::Reboot => "Restart",
            Self::Shutdown => "Shut down",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Lock => "Lock the session",
            Self::Suspend => "Sleep, keeping the session in memory",
            Self::Logout => "End the session",
            Self::Reboot => "Reboot the computer",
            Self::Shutdown => "Power the computer off",
        }
    }

    #[must_use]
    pub const fn keywords(self) -> &'static str {
        match self {
            Self::Lock => "lock screen",
            Self::Suspend => "sleep suspend",
            Self::Logout => "log out logout sign out exit",
            Self::Reboot => "reboot restart",
            Self::Shutdown => "shutdown poweroff power off shut down",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "bedtime",
            Self::Logout => "logout",
            Self::Reboot => "restart_alt",
            Self::Shutdown => "power_settings_new",
        }
    }

    #[must_use]
    pub const fn confirm_label(self) -> Option<&'static str> {
        match self {
            Self::Logout => Some("log out"),
            Self::Reboot => Some("restart"),
            Self::Shutdown => Some("shut down"),
            _ => None,
        }
    }

    #[must_use]
    pub const fn risky(self) -> bool {
        self.confirm_label().is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherAction {
    App(usize),
    Mode(LauncherMode),
    OpenSettings,
    /// Open Configure System on a specific page slug.
    OpenSettingsPage(String),
    Wallpaper(PathBuf),
    WallpaperCycle(i32),
    Theme(String),
    ClipboardCopy {
        id: String,
        mime: Option<String>,
    },
    ClipboardRemove(String),
    Power(PowerAction),
    Web(String),
    Run {
        command: String,
        terminal: bool,
    },
    Emoji(String),
    /// Open the centered emoji/GIF picker popup, optionally on a specific tab.
    OpenEmoji(Option<String>),
    /// Copy a plain string (a calculated result) to the clipboard.
    CopyText(String),
    /// Focus an open KitWM/KIT window by its stable id.
    FocusWindow(String),
    /// Run one Desktop Entry `Actions=` action.
    AppAction {
        entry_index: usize,
        action_id: String,
        action_name: String,
        command: String,
        terminal: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherResultKind {
    #[default]
    App,
    Action,
    Setting,
    Calc,
    Window,
    Command,
    Clipboard,
    Wallpaper,
    Theme,
    Power,
    Web,
    Run,
    RunTerminal,
    Emoji,
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherResult {
    pub title: String,
    pub subtitle: String,
    pub glyph: Option<String>,
    pub emoji: Option<String>,
    pub trailing: Option<String>,
    pub header: bool,
    pub selectable: bool,
    pub app_entry: Option<usize>,
    pub action: Option<LauncherAction>,
    /// Structured result kind for integrations and height/scroll math.
    pub kind: LauncherResultKind,
    /// Configure System page slug for settings results.
    pub settings_page: Option<String>,
    /// Configure System control key for settings control results.
    pub settings_key: Option<String>,
    /// Stable KitWM window id for window results.
    pub window_id: Option<String>,
    /// Text copied by a CopyText action (or the calculated value).
    pub copy_text: Option<String>,
}

pub fn hint_trailing(hint: &str) -> Option<String> {
    (!hint.is_empty()).then(|| format!("{TRAILING_HINT_PREFIX}{hint}"))
}

/// Action label carried in `trailing` (e.g. `hint:Copy`), if any.
#[must_use]
pub fn trailing_action_hint(trailing: Option<&str>) -> Option<&str> {
    trailing.and_then(|value| value.strip_prefix(TRAILING_HINT_PREFIX))
}

impl LauncherResult {
    pub fn header(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            subtitle: String::new(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: true,
            selectable: false,
            app_entry: None,
            action: None,
            kind: LauncherResultKind::Header,
            settings_page: None,
            settings_key: None,
            window_id: None,
            copy_text: None,
        }
    }

    pub fn row_kind(
        kind: LauncherResultKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        glyph: Option<&str>,
        action: LauncherAction,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            glyph: glyph.map(str::to_owned),
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
            app_entry: None,
            action: Some(action),
            kind,
            settings_page: None,
            settings_key: None,
            window_id: None,
            copy_text: None,
        }
    }

    pub fn with_hint(mut self, hint: &str) -> Self {
        self.trailing = hint_trailing(hint);
        self
    }
}

impl LauncherResult {
    #[must_use]
    pub fn is_calc(&self) -> bool {
        self.kind == LauncherResultKind::Calc || self.glyph.as_deref() == Some(CALC_GLYPH)
    }
}
