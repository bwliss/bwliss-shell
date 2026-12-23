// SPDX-License-Identifier: LicenseRef-Unknown
//! Path helpers and widget option / kind configuration parsing.

use super::*;

// ---------------------------------------------------------------------------
// Bounded files
// ---------------------------------------------------------------------------

pub fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if meta.len() > max_bytes {
        return Err(format!(
            "{} is larger than the {max_bytes} byte limit",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!(
            "{} is larger than the {max_bytes} byte limit",
            path.display()
        ));
    }
    Ok(bytes)
}

pub fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home);
    if path.is_absolute() {
        Some(path)
    } else {
        None
    }
}

pub fn config_home() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path);
        }
    }
    home_dir().map(|home| home.join(".config"))
}

pub fn cache_home() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path);
        }
    }
    home_dir().map(|home| home.join(".cache"))
}

/// Read-only Lucid config path: `~/.config/quickshell/lucidwidgets/widgets.json`.
pub fn default_config_path() -> Option<PathBuf> {
    config_home().map(|home| home.join("quickshell/lucidwidgets/widgets.json"))
}

/// The path Bwliss owns for widget persistence. Unlike preferences, this never
/// writes into Lucid's `~/.config/quickshell` tree.
pub fn bwliss_config_path() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("BWLISS_WIDGET_CONFIG") {
        let path = PathBuf::from(explicit);
        if path.is_absolute() {
            return Some(path);
        }
    }
    if let Some(dir) = std::env::var_os("BWLISS_CONFIG_DIR") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Some(dir.join("widgets.json"));
        }
    }
    if let Some(dir) = std::env::var_os("BWLISS_CONFIG_HOME") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Some(dir.join("bwliss").join("widgets.json"));
        }
    }
    config_home().map(|home| home.join("bwliss/widgets.json"))
}

/// Ordered widget config read paths: Bwliss's own config first, then Lucid's
/// read-only board. Missing paths are simply skipped.
pub fn widget_config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = bwliss_config_path() {
        paths.push(path);
    }
    if let Some(path) = default_config_path() {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// Locale-independent helper used by layout, painting, edit hit-testing and
/// tests: cards in a config are authored on Lucid's 1920x1080 canvas and scale
/// uniformly to the current output, exactly like Lucid's preset `layoutOf`.
pub fn screen_fit_scale(screen_w: f32, screen_h: f32) -> f32 {
    let w = if screen_w.is_finite() && screen_w > 0.0 {
        screen_w
    } else {
        LAYOUT_REF_W
    };
    let h = if screen_h.is_finite() && screen_h > 0.0 {
        screen_h
    } else {
        LAYOUT_REF_H
    };
    (w / LAYOUT_REF_W).min(h / LAYOUT_REF_H).clamp(0.02, 16.0)
}

/// `~/.cache/quickshell/lucid-weather.json`.
pub fn default_weather_path() -> Option<PathBuf> {
    cache_home().map(|home| home.join("quickshell/lucid-weather.json"))
}

// ---------------------------------------------------------------------------
// Widget kinds, options and board schema
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    Calendar,
    System,
    Media,
    Visualiser,
    Glance,
    Github,
    Clock,
    Progress,
    Thermal,
    Network,
    Battery,
    Toggles,
    Lyrics,
    Games,
    Shortcuts,
    Search,
    Weather,
    Sun,
    Notes,
    Todo,
    Palette,
    KdeConnect,
    Timer,
    Photo,
    Fetch,
}

impl WidgetKind {
    pub const ALL: [Self; 25] = [
        Self::Clock,
        Self::Calendar,
        Self::Progress,
        Self::System,
        Self::Thermal,
        Self::Network,
        Self::Battery,
        Self::Toggles,
        Self::Media,
        Self::Visualiser,
        Self::Lyrics,
        Self::Games,
        Self::Shortcuts,
        Self::Search,
        Self::Github,
        Self::Weather,
        Self::Sun,
        Self::Notes,
        Self::Todo,
        Self::Palette,
        Self::KdeConnect,
        Self::Timer,
        Self::Glance,
        Self::Photo,
        Self::Fetch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::System => "system",
            Self::Media => "media",
            Self::Visualiser => "visualiser",
            Self::Glance => "glance",
            Self::Github => "github",
            Self::Clock => "clock",
            Self::Progress => "progress",
            Self::Thermal => "thermal",
            Self::Network => "network",
            Self::Battery => "battery",
            Self::Toggles => "toggles",
            Self::Lyrics => "lyrics",
            Self::Games => "games",
            Self::Shortcuts => "shortcuts",
            Self::Search => "search",
            Self::Weather => "weather",
            Self::Sun => "sun",
            Self::Notes => "notes",
            Self::Todo => "todo",
            Self::Palette => "palette",
            Self::KdeConnect => "kdeconnect",
            Self::Timer => "timer",
            Self::Photo => "photo",
            Self::Fetch => "fetch",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "calendar" => Some(Self::Calendar),
            "system" => Some(Self::System),
            "media" => Some(Self::Media),
            "visualiser" => Some(Self::Visualiser),
            "glance" => Some(Self::Glance),
            "github" => Some(Self::Github),
            "clock" => Some(Self::Clock),
            "progress" => Some(Self::Progress),
            "thermal" => Some(Self::Thermal),
            "network" => Some(Self::Network),
            "battery" => Some(Self::Battery),
            "toggles" => Some(Self::Toggles),
            "lyrics" => Some(Self::Lyrics),
            "games" => Some(Self::Games),
            "shortcuts" => Some(Self::Shortcuts),
            "search" => Some(Self::Search),
            "weather" => Some(Self::Weather),
            "sun" => Some(Self::Sun),
            "notes" => Some(Self::Notes),
            "todo" => Some(Self::Todo),
            "palette" => Some(Self::Palette),
            "kdeconnect" => Some(Self::KdeConnect),
            "timer" => Some(Self::Timer),
            "photo" => Some(Self::Photo),
            "fetch" => Some(Self::Fetch),
            _ => None,
        }
    }

    /// Every catalogue variant of this kind, in Lucid's catalogue order.
    pub fn variant_ids(self) -> &'static [&'static str] {
        match self {
            Self::Clock => &[
                "digital", "stack", "analog", "shape", "minimal", "world", "oval", "dial",
                "poster",
            ],
            Self::Calendar => &["month", "week", "today", "agenda"],
            Self::Progress => &["ring", "bars", "dots"],
            Self::System => &["rings", "bars", "graph", "tiles", "network", "compact"],
            Self::Thermal => &["detail", "rings", "compact"],
            Self::Network => &["graph", "detail", "compact"],
            Self::Battery => &["ring", "bar", "detail", "devices"],
            Self::Toggles => &["shapes", "row", "tiles"],
            Self::Media => &[
                "card", "row", "art", "disc", "pill", "orbit", "shape", "capsule",
            ],
            Self::Visualiser => &["bars", "mirror", "wave"],
            Self::Lyrics => &["words", "karaoke", "classic"],
            Self::Games => &["shelf", "hero", "list"],
            Self::Shortcuts => &["shapes", "row", "folder"],
            Self::Search => &["pill", "bar"],
            Self::Github => &["year", "streak"],
            Self::Weather => &["current", "forecast", "compact", "hourly", "detail"],
            Self::Sun => &["arc", "times", "compact"],
            Self::Notes => &["sticky", "lined", "headline"],
            Self::Todo => &["list", "focus"],
            Self::Palette => &["swatches", "ramp", "scheme"],
            Self::KdeConnect => &["card", "compact", "remote"],
            Self::Timer => &["ring", "pomodoro", "stopwatch"],
            Self::Glance => &["line", "card"],
            Self::Photo => &["frame", "shape", "polaroid"],
            Self::Fetch => &["card", "terminal"],
        }
    }

    pub fn default_variant(self) -> &'static str {
        // The original seven keep their historical defaults (saved boards
        // and tests rely on them); new kinds take Lucid's first variant.
        match self {
            Self::Calendar => "month",
            Self::System => "tiles",
            Self::Media => "shape",
            Self::Visualiser => "bars",
            Self::Glance => "line",
            Self::Github => "year",
            Self::Clock => "stack",
            other => other.variant_ids()[0],
        }
    }

    pub fn supports_variant(self, variant: &str) -> bool {
        self.variant_ids().contains(&variant)
    }

    /// Only the visualiser is hand-resizable in Lucid; every other variant is
    /// a catalogue size and therefore follows `laidScale`.
    pub fn is_resizable(self) -> bool {
        matches!(self, Self::Visualiser)
    }

    /// Variant-level hand-resizing for the kinds Lucid makes resizable
    /// beyond the visualiser (lyrics faces, the games shelf). GitHub's
    /// `year` is resizable in Lucid too, but Bwliss has always laid it out
    /// at `laidScale`; that behaviour is preserved deliberately.
    pub fn is_resizable_variant(self, variant: &str) -> bool {
        match self {
            Self::Visualiser => true,
            Self::Lyrics => matches!(variant, "words" | "karaoke" | "classic"),
            Self::Games => variant == "shelf",
            _ => false,
        }
    }

    pub fn bare_variant(self, variant: &str) -> bool {
        match self {
            Self::Glance => variant == "line",
            Self::Media => matches!(variant, "shape" | "orbit"),
            Self::Visualiser => true,
            Self::Clock => matches!(variant, "minimal" | "oval" | "dial" | "poster"),
            Self::Shortcuts => variant == "shapes",
            Self::Toggles => variant == "shapes",
            Self::Photo => variant == "shape",
            _ => false,
        }
    }

    /// Variants Lucid draws as a full pill (radius = half the short side).
    pub fn pill_variant(self, variant: &str) -> bool {
        match self {
            Self::Media => matches!(variant, "pill" | "capsule"),
            Self::Search => variant == "pill",
            Self::Shortcuts => variant == "row",
            Self::Toggles => variant == "row",
            _ => false,
        }
    }

    pub fn default_tone(self) -> Tone {
        match self {
            Self::Clock => Tone::Primary,
            Self::Glance => Tone::Secondary,
            Self::Battery => Tone::Secondary,
            Self::Timer => Tone::Primary,
            Self::Weather | Self::Sun => Tone::Tertiary,
            Self::Notes => Tone::Secondary,
            _ => Tone::Surface,
        }
    }

    /// Variant-aware default tone (Lucid `defaultTone` per widget body).
    pub fn default_tone_for(self, variant: &str, opts: &WidgetOptions) -> Tone {
        match self {
            Self::Progress => {
                if variant == "ring" {
                    Tone::Primary
                } else {
                    Tone::Surface
                }
            }
            Self::Timer => {
                if variant == "pomodoro" {
                    Tone::Secondary
                } else {
                    Tone::Primary
                }
            }
            Self::Notes => {
                match opts.note_tint.as_str() {
                    "accent" => Tone::Primary,
                    "tertiary" => Tone::Tertiary,
                    _ => match variant {
                        "sticky" => Tone::Secondary,
                        "headline" => Tone::Primary,
                        _ => Tone::Surface,
                    },
                }
            }
            other => other.default_tone(),
        }
    }

    /// Catalogue storage size for a variant, matching Lucid's `catalogue`.
    pub fn default_size(self, variant: &str) -> (f32, f32) {
        match self {
            Self::Calendar => match variant {
                "week" => (300.0, 132.0),
                "today" => (200.0, 200.0),
                "agenda" => (320.0, 200.0),
                _ => (300.0, 306.0),
            },
            Self::System => match variant {
                "bars" => (300.0, 170.0),
                "rings" => (320.0, 150.0),
                "graph" => (320.0, 200.0),
                "network" => (320.0, 170.0),
                "compact" => (300.0, 80.0),
                _ => (280.0, 220.0),
            },
            Self::Media => match variant {
                "card" => (288.0, 435.0),
                "row" => (330.0, 118.0),
                "art" => (244.0, 244.0),
                "disc" => (220.0, 220.0),
                "pill" => (360.0, 92.0),
                "orbit" => (240.0, 240.0),
                "capsule" => (116.0, 380.0),
                _ => (236.0, 300.0),
            },
            Self::Visualiser => match variant {
                "mirror" => (640.0, 160.0),
                "wave" => (560.0, 150.0),
                _ => (720.0, 140.0),
            },
            Self::Glance => match variant {
                "card" => (440.0, 110.0),
                _ => (460.0, 96.0),
            },
            Self::Github => match variant {
                "streak" => (300.0, 168.0),
                _ => (452.0, 176.0),
            },
            Self::Clock => match variant {
                "digital" => (280.0, 148.0),
                "analog" => (212.0, 212.0),
                "shape" | "oval" | "dial" => (220.0, 220.0),
                "minimal" => (260.0, 96.0),
                "world" => (264.0, 200.0),
                "poster" => (216.0, 272.0),
                _ => (220.0, 236.0),
            },
            Self::Progress => match variant {
                "bars" => (300.0, 204.0),
                "dots" => (300.0, 212.0),
                _ => (204.0, 204.0),
            },
            Self::Thermal => match variant {
                "rings" => (316.0, 158.0),
                "compact" => (236.0, 90.0),
                _ => (308.0, 236.0),
            },
            Self::Network => match variant {
                "detail" => (292.0, 204.0),
                "compact" => (236.0, 90.0),
                _ => (308.0, 186.0),
            },
            Self::Battery => match variant {
                "bar" => (260.0, 112.0),
                "detail" => (280.0, 170.0),
                "devices" => (280.0, 176.0),
                _ => (180.0, 180.0),
            },
            Self::Toggles => match variant {
                "row" => (300.0, 88.0),
                "tiles" => (392.0, 168.0),
                _ => (228.0, 228.0),
            },
            Self::Lyrics => match variant {
                "karaoke" => (620.0, 150.0),
                "classic" => (380.0, 320.0),
                _ => (560.0, 140.0),
            },
            Self::Games => match variant {
                "hero" => (364.0, 172.0),
                "list" => (300.0, 280.0),
                _ => (452.0, 236.0),
            },
            Self::Shortcuts => match variant {
                "row" => (300.0, 88.0),
                "folder" => (252.0, 236.0),
                _ => (228.0, 228.0),
            },
            Self::Search => match variant {
                "bar" => (440.0, 172.0),
                _ => (440.0, 72.0),
            },
            Self::Weather => match variant {
                "current" => (264.0, 168.0),
                "forecast" => (320.0, 232.0),
                "compact" => (196.0, 96.0),
                "hourly" => (360.0, 188.0),
                _ => (340.0, 204.0),
            },
            Self::Sun => match variant {
                "times" => (264.0, 176.0),
                "compact" => (248.0, 88.0),
                _ => (300.0, 184.0),
            },
            Self::Notes => match variant {
                "lined" => (308.0, 240.0),
                "headline" => (320.0, 150.0),
                _ => (244.0, 244.0),
            },
            Self::Todo => match variant {
                "focus" => (280.0, 220.0),
                _ => (290.0, 300.0),
            },
            Self::Palette => match variant {
                "ramp" => (300.0, 140.0),
                "scheme" => (300.0, 220.0),
                _ => (300.0, 232.0),
            },
            Self::KdeConnect => match variant {
                "compact" => (260.0, 80.0),
                "remote" => (300.0, 214.0),
                _ => (290.0, 150.0),
            },
            Self::Timer => match variant {
                "pomodoro" => (230.0, 280.0),
                "stopwatch" => (280.0, 170.0),
                _ => (220.0, 250.0),
            },
            Self::Photo => match variant {
                "shape" => (220.0, 220.0),
                "polaroid" => (230.0, 270.0),
                _ => (300.0, 220.0),
            },
            Self::Fetch => match variant {
                "terminal" => (380.0, 318.0),
                _ => (330.0, 344.0),
            },
        }
    }

    /// `(min_w, min_h, max_w, max_h)` for hand-resizing/editing.
    pub fn size_limits(self, variant: &str) -> (f32, f32, f32, f32) {
        match (self, variant) {
            (Self::Visualiser, "mirror") => (120.0, 40.0, 5120.0, 900.0),
            (Self::Visualiser, "wave") => (120.0, 40.0, 5120.0, 900.0),
            (Self::Visualiser, _) => (120.0, 36.0, 5120.0, 900.0),
            (Self::Github, "year") => (200.0, 150.0, 3840.0, 320.0),
            (Self::Lyrics, "words") => (200.0, 70.0, 3840.0, 600.0),
            (Self::Lyrics, "karaoke") => (240.0, 80.0, 3840.0, 600.0),
            (Self::Lyrics, "classic") => (200.0, 140.0, 1600.0, 2000.0),
            (Self::Games, "shelf") => (160.0, 190.0, 3840.0, 560.0),
            _ => (MIN_WIDGET_W, MIN_WIDGET_H, MAX_WIDGET_W, MAX_WIDGET_H),
        }
    }

    /// Stored body size for a freshly added widget. Catalogue cards keep their
    /// authored size (painting applies `laidScale`); hand-resizable cards are
    /// born at the interface scale like Lucid's `freshSize`.
    pub fn fresh_size(self, variant: &str, laid_scale: f32) -> (f32, f32) {
        let (w, h) = self.default_size(variant);
        if self.is_resizable() || self.is_resizable_variant(variant) {
            let scale = if laid_scale.is_finite() && laid_scale > 0.0 {
                laid_scale
            } else {
                DEFAULT_LAID_SCALE
            };
            let (min_w, min_h, max_w, max_h) = self.size_limits(variant);
            (
                (w * scale).round().clamp(min_w, max_w),
                (h * scale).round().clamp(min_h, max_h),
            )
        } else {
            (w, h)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Auto,
    Surface,
    Primary,
    Secondary,
    Tertiary,
}

impl Tone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Surface => "surface",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Tertiary => "tertiary",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "surface" => Self::Surface,
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            "tertiary" => Self::Tertiary,
            _ => Self::Auto,
        }
    }

    pub fn resolve(self, default: Tone) -> Tone {
        match self {
            Self::Auto => default,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Fine,
    Normal,
    Wide,
}

impl Density {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fine => "fine",
            Self::Normal => "normal",
            Self::Wide => "wide",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "fine" => Some(Self::Fine),
            "normal" => Some(Self::Normal),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }

    pub fn slot_period(self) -> f32 {
        match self {
            Self::Fine => 5.0,
            Self::Normal => 9.0,
            Self::Wide => 18.0,
        }
    }

    pub fn gap_ratio(self) -> f32 {
        match self {
            Self::Fine => 0.50,
            Self::Normal => 0.52,
            Self::Wide => 0.48,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualiserTint {
    Accent,
    Gradient,
    Mono,
}

impl VisualiserTint {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Gradient => "gradient",
            Self::Mono => "mono",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "gradient" => Self::Gradient,
            "mono" => Self::Mono,
            _ => Self::Accent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourMode {
    Auto,
    Twelve,
    TwentyFour,
}

impl HourMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Twelve => "12",
            Self::TwentyFour => "24",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "12" => Self::Twelve,
            "24" => Self::TwentyFour,
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetOptions {
    pub tone: Tone,
    pub show_month_name: bool,
    pub show_cpu: bool,
    pub show_ram: bool,
    pub show_disk: bool,
    pub show_temp: bool,
    pub show_gpu: bool,
    pub interval_ms: u32,
    pub art_tint: bool,
    pub show_progress: bool,
    pub scroll: bool,
    pub density: Density,
    pub tint: VisualiserTint,
    pub frost: bool,
    pub rounded: bool,
    pub flip: bool,
    pub idle_fade: bool,
    pub hour_mode: HourMode,
    pub seconds: bool,
    pub dot: bool,
    pub show_date: bool,
    pub shape: String,
    pub zones: String,
    pub months: bool,
    pub user: String,
    // progress
    pub span: ProgressSpan,
    // battery
    pub show_time: bool,
    pub warn_low: bool,
    // toggles
    pub toggle_set: String,
    // thermal
    pub show_fans: bool,
    pub show_controls: bool,
    // network
    pub units_bits: bool,
    pub show_address: bool,
    // lyrics
    pub lyrics_card: bool,
    pub lyrics_outline: bool,
    pub lyrics_two_lines: bool,
    // games
    pub games_by_name: bool,
    pub game_mode_on_launch: bool,
    // shortcuts
    pub shortcut_start: u32,
    // todo
    pub hide_done: bool,
    pub todo_items: Vec<TodoItem>,
    // palette
    pub show_hex: bool,
    // kdeconnect / phone
    pub show_share: bool,
    pub show_ring: bool,
    pub show_clipboard: bool,
    pub show_browse: bool,
    pub device_id: String,
    // timer
    pub presets: String,
    // photo
    pub photo_source: String,
    pub photo_every_mins: u32,
    pub photo_show_date: bool,
    // notes (user content: must round-trip verbatim)
    pub note_text: String,
    pub note_tint: String,
    pub note_edited_ms: u64,
    /// Option keys this build does not consume, kept verbatim so a
    /// save/load round-trip never drops saved user data.
    pub extra: serde_json::Map<String, Value>,
}

impl Default for WidgetOptions {
    fn default() -> Self {
        Self {
            tone: Tone::Auto,
            show_month_name: true,
            show_cpu: true,
            show_ram: true,
            show_disk: true,
            show_temp: false,
            show_gpu: false,
            interval_ms: 2000,
            art_tint: true,
            show_progress: true,
            scroll: true,
            density: Density::Normal,
            tint: VisualiserTint::Accent,
            frost: true,
            rounded: true,
            flip: false,
            idle_fade: true,
            hour_mode: HourMode::Auto,
            seconds: false,
            dot: true,
            show_date: true,
            shape: "cookie9".to_string(),
            zones: "eu".to_string(),
            months: true,
            user: String::new(),
            span: ProgressSpan::Day,
            show_time: true,
            warn_low: true,
            toggle_set: "connect".to_string(),
            show_fans: true,
            show_controls: true,
            units_bits: false,
            show_address: true,
            lyrics_card: true,
            lyrics_outline: true,
            lyrics_two_lines: true,
            games_by_name: false,
            game_mode_on_launch: false,
            shortcut_start: 0,
            hide_done: false,
            todo_items: Vec::new(),
            show_hex: true,
            show_share: true,
            show_ring: true,
            show_clipboard: true,
            show_browse: true,
            device_id: String::new(),
            presets: "1,5,10,25".to_string(),
            photo_source: "pictures".to_string(),
            photo_every_mins: 15,
            photo_show_date: true,
            note_text: String::new(),
            note_tint: String::new(),
            note_edited_ms: 0,
            extra: serde_json::Map::new(),
        }
    }
}

/// Option keys each kind consumes (plus `tone`, consumed for every kind).
/// Anything else in a saved `opts` object is preserved verbatim in
/// [`WidgetOptions::extra`].
pub fn known_option_keys(kind: WidgetKind) -> &'static [&'static str] {
    match kind {
        WidgetKind::Calendar => &["showMonthName"],
        WidgetKind::System => &["showCpu", "showRam", "showDisk", "showTemp", "showGpu", "interval"],
        WidgetKind::Media => &["artTint", "showProgress", "scroll"],
        WidgetKind::Visualiser => &["density", "tint", "frost", "rounded", "flip", "idleFade"],
        WidgetKind::Github => &["months", "user"],
        WidgetKind::Clock => &["hourMode", "seconds", "dot", "showDate", "shape", "zones"],
        WidgetKind::Progress => &["span"],
        WidgetKind::Battery => &["showTime", "warnLow"],
        WidgetKind::Toggles => &["set"],
        WidgetKind::Thermal => &["showFans", "showControls", "interval"],
        WidgetKind::Network => &["units", "showAddress", "interval"],
        WidgetKind::Lyrics => &["card", "outline", "lines", "idleFade"],
        WidgetKind::Games => &["order", "gameModeOnLaunch"],
        WidgetKind::Shortcuts => &["start"],
        WidgetKind::Notes => &["tint", "edited", "text"],
        WidgetKind::Todo => &["hideDone", "items"],
        WidgetKind::Palette => &["showHex"],
        WidgetKind::KdeConnect => &[
            "showShare",
            "showRing",
            "showClipboard",
            "showBrowse",
            "deviceId",
        ],
        WidgetKind::Timer => &["presets"],
        WidgetKind::Photo => &["source", "every", "shape", "showDate"],
        WidgetKind::Glance
        | WidgetKind::Search
        | WidgetKind::Weather
        | WidgetKind::Sun
        | WidgetKind::Fetch => &[],
    }
}

fn parse_interval_ms(value: &Value, fallback_ms: u32) -> u32 {
    let seconds = match value.get("interval") {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .unwrap_or(fallback_ms as f64 / 1000.0);
    let seconds = if seconds.is_finite() {
        seconds.clamp(0.25, 60.0)
    } else {
        fallback_ms as f64 / 1000.0
    };
    (seconds * 1000.0).round() as u32
}

fn interval_text(interval_ms: u32) -> String {
    let seconds = (interval_ms as f64 / 1000.0).clamp(0.25, 60.0);
    if (seconds - seconds.round()).abs() < 1e-6 {
        format!("{}", seconds.round() as i64)
    } else {
        format!("{seconds:.3}")
    }
}

impl WidgetOptions {
    pub fn opt_bool(opts: &Value, key: &str, fallback: bool) -> bool {
        opts.get(key).and_then(Value::as_bool).unwrap_or(fallback)
    }

    pub fn opt_text(opts: &Value, key: &str, fallback: &str, max_len: usize) -> String {
        opts.get(key)
            .and_then(Value::as_str)
            .map_or_else(|| fallback.to_string(), |s| bounded_text(s, max_len))
    }

    pub fn from_value(kind: WidgetKind, opts: Option<&Value>) -> Self {
        let mut out = Self::default();
        let Some(opts) = opts.and_then(Value::as_object) else {
            return out;
        };
        let value = Value::Object(opts.clone());
        if let Some(tone) = value.get("tone").and_then(Value::as_str) {
            out.tone = Tone::parse(tone);
        }
        match kind {
            WidgetKind::Calendar => {
                out.show_month_name = Self::opt_bool(&value, "showMonthName", true);
            }
            WidgetKind::System => {
                out.show_cpu = Self::opt_bool(&value, "showCpu", true);
                out.show_ram = Self::opt_bool(&value, "showRam", true);
                out.show_disk = Self::opt_bool(&value, "showDisk", true);
                out.show_temp = Self::opt_bool(&value, "showTemp", false);
                out.show_gpu = Self::opt_bool(&value, "showGpu", false);
                let seconds = match value.get("interval") {
                    Some(Value::Number(n)) => n.as_f64(),
                    Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
                    _ => None,
                }
                .unwrap_or(2.0);
                let seconds = if seconds.is_finite() {
                    seconds.clamp(0.25, 60.0)
                } else {
                    2.0
                };
                out.interval_ms = (seconds * 1000.0).round() as u32;
            }
            WidgetKind::Media => {
                out.art_tint = Self::opt_bool(&value, "artTint", true);
                out.show_progress = Self::opt_bool(&value, "showProgress", true);
                out.scroll = Self::opt_bool(&value, "scroll", true);
            }
            WidgetKind::Visualiser => {
                out.density = value
                    .get("density")
                    .and_then(Value::as_str)
                    .and_then(Density::parse)
                    .unwrap_or(Density::Normal);
                out.tint = value
                    .get("tint")
                    .and_then(Value::as_str)
                    .map(VisualiserTint::parse)
                    .unwrap_or(VisualiserTint::Accent);
                out.frost = Self::opt_bool(&value, "frost", true);
                out.rounded = Self::opt_bool(&value, "rounded", true);
                out.flip = Self::opt_bool(&value, "flip", false);
                out.idle_fade = Self::opt_bool(&value, "idleFade", true);
            }
            WidgetKind::Progress => {
                out.span = value
                    .get("span")
                    .and_then(Value::as_str)
                    .map(ProgressSpan::parse)
                    .unwrap_or_default();
            }
            WidgetKind::Battery => {
                out.show_time = Self::opt_bool(&value, "showTime", true);
                out.warn_low = Self::opt_bool(&value, "warnLow", true);
            }
            WidgetKind::Toggles => {
                out.toggle_set = Self::opt_text(&value, "set", "connect", 16);
            }
            WidgetKind::Thermal => {
                out.show_fans = Self::opt_bool(&value, "showFans", true);
                out.show_controls = Self::opt_bool(&value, "showControls", true);
                out.interval_ms = parse_interval_ms(&value, 2000);
            }
            WidgetKind::Network => {
                out.units_bits = Self::opt_text(&value, "units", "bytes", 8) == "bits";
                out.show_address = Self::opt_bool(&value, "showAddress", true);
                out.interval_ms = parse_interval_ms(&value, 1000);
            }
            WidgetKind::Lyrics => {
                out.lyrics_card = Self::opt_bool(&value, "card", true);
                out.lyrics_outline = Self::opt_bool(&value, "outline", true);
                out.lyrics_two_lines =
                    Self::opt_text(&value, "lines", "two", 8) != "one";
                out.idle_fade = Self::opt_bool(&value, "idleFade", true);
            }
            WidgetKind::Games => {
                out.games_by_name =
                    Self::opt_text(&value, "order", "recent", 16) == "name";
                out.game_mode_on_launch =
                    Self::opt_bool(&value, "gameModeOnLaunch", false);
            }
            WidgetKind::Shortcuts => {
                out.shortcut_start = Self::opt_text(&value, "start", "0", 8)
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(0)
                    .min(64);
            }
            WidgetKind::Weather | WidgetKind::Sun | WidgetKind::Search | WidgetKind::Fetch => {}
            WidgetKind::Notes => {
                out.note_tint = Self::opt_text(&value, "tint", "", 32);
                out.note_text = value
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|s| bounded_note_text(s, 16384))
                    .unwrap_or_default();
                out.note_edited_ms = match value.get("edited") {
                    Some(Value::Number(n)) => n
                        .as_f64()
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .map(|v| v as u64)
                        .unwrap_or(0),
                    Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
                    _ => 0,
                };
            }
            WidgetKind::Todo => {
                out.hide_done = Self::opt_bool(&value, "hideDone", false);
                let raw = match value.get("items") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => "[]".to_string(),
                };
                out.todo_items = parse_todo_items(&raw);
            }
            WidgetKind::Palette => {
                out.show_hex = Self::opt_bool(&value, "showHex", true);
            }
            WidgetKind::KdeConnect => {
                out.show_share = Self::opt_bool(&value, "showShare", true);
                out.show_ring = Self::opt_bool(&value, "showRing", true);
                out.show_clipboard = Self::opt_bool(&value, "showClipboard", true);
                out.show_browse = Self::opt_bool(&value, "showBrowse", true);
                out.device_id = Self::opt_text(&value, "deviceId", "", 64);
            }
            WidgetKind::Timer => {
                out.presets = Self::opt_text(&value, "presets", "1,5,10,25", 64);
            }
            WidgetKind::Photo => {
                out.photo_source = Self::opt_text(&value, "source", "pictures", 16);
                out.photo_every_mins = Self::opt_text(&value, "every", "15", 8)
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(15)
                    .min(24 * 60);
                out.shape = Self::opt_text(&value, "shape", "cookie12", 32);
                out.photo_show_date = Self::opt_bool(&value, "showDate", true);
            }
            WidgetKind::Glance => {}
            WidgetKind::Github => {
                out.months = Self::opt_bool(&value, "months", true);
                let raw_user = Self::opt_text(&value, "user", "", MAX_USERNAME_LEN);
                out.user = sanitize_github_user(&raw_user);
            }
            WidgetKind::Clock => {
                out.hour_mode = value
                    .get("hourMode")
                    .and_then(Value::as_str)
                    .map(HourMode::parse)
                    .unwrap_or(HourMode::Auto);
                out.seconds = Self::opt_bool(&value, "seconds", false);
                out.dot = Self::opt_bool(&value, "dot", true);
                out.show_date = Self::opt_bool(&value, "showDate", true);
                out.shape = Self::opt_text(&value, "shape", "cookie9", 32);
                out.zones = Self::opt_text(&value, "zones", "eu", 16);
            }
        }
        // Preserve any keys this build does not consume, verbatim.
        let known = known_option_keys(kind);
        for (key, val) in opts.iter() {
            if key != "tone" && !known.contains(&key.as_str()) {
                out.extra.insert(key.clone(), val.clone());
            }
        }
        out
    }

    /// Serialises the options in the same keyed shape Lucid's widgets.json uses.
    pub fn to_value(&self, kind: WidgetKind) -> Value {
        // Unconsumed saved keys first; known keys below overwrite them.
        let mut map = self.extra.clone();
        map.insert("tone".into(), Value::String(self.tone.as_str().into()));
        match kind {
            WidgetKind::Calendar => {
                map.insert("showMonthName".into(), Value::Bool(self.show_month_name));
            }
            WidgetKind::System => {
                map.insert("showCpu".into(), Value::Bool(self.show_cpu));
                map.insert("showRam".into(), Value::Bool(self.show_ram));
                map.insert("showDisk".into(), Value::Bool(self.show_disk));
                map.insert("showTemp".into(), Value::Bool(self.show_temp));
                map.insert("showGpu".into(), Value::Bool(self.show_gpu));
                let seconds = (self.interval_ms as f64 / 1000.0).clamp(0.25, 60.0);
                let text = if (seconds - seconds.round()).abs() < 1e-6 {
                    format!("{}", seconds.round() as i64)
                } else {
                    format!("{seconds:.3}")
                };
                map.insert("interval".into(), Value::String(text));
            }
            WidgetKind::Media => {
                map.insert("artTint".into(), Value::Bool(self.art_tint));
                map.insert("showProgress".into(), Value::Bool(self.show_progress));
                map.insert("scroll".into(), Value::Bool(self.scroll));
            }
            WidgetKind::Visualiser => {
                map.insert(
                    "density".into(),
                    Value::String(self.density.as_str().into()),
                );
                map.insert("tint".into(), Value::String(self.tint.as_str().into()));
                map.insert("frost".into(), Value::Bool(self.frost));
                map.insert("rounded".into(), Value::Bool(self.rounded));
                map.insert("flip".into(), Value::Bool(self.flip));
                map.insert("idleFade".into(), Value::Bool(self.idle_fade));
            }
            WidgetKind::Progress => {
                map.insert(
                    "span".into(),
                    Value::String(self.span.as_str().into()),
                );
            }
            WidgetKind::Battery => {
                map.insert("showTime".into(), Value::Bool(self.show_time));
                map.insert("warnLow".into(), Value::Bool(self.warn_low));
            }
            WidgetKind::Toggles => {
                map.insert(
                    "set".into(),
                    Value::String(self.toggle_set.clone()),
                );
            }
            WidgetKind::Thermal => {
                map.insert("showFans".into(), Value::Bool(self.show_fans));
                map.insert(
                    "showControls".into(),
                    Value::Bool(self.show_controls),
                );
                map.insert(
                    "interval".into(),
                    Value::String(interval_text(self.interval_ms)),
                );
            }
            WidgetKind::Network => {
                map.insert(
                    "units".into(),
                    Value::String(
                        if self.units_bits { "bits" } else { "bytes" }.into(),
                    ),
                );
                map.insert(
                    "showAddress".into(),
                    Value::Bool(self.show_address),
                );
                map.insert(
                    "interval".into(),
                    Value::String(interval_text(self.interval_ms)),
                );
            }
            WidgetKind::Lyrics => {
                map.insert("card".into(), Value::Bool(self.lyrics_card));
                map.insert("outline".into(), Value::Bool(self.lyrics_outline));
                map.insert(
                    "lines".into(),
                    Value::String(
                        if self.lyrics_two_lines {
                            "two"
                        } else {
                            "one"
                        }
                        .into(),
                    ),
                );
                map.insert("idleFade".into(), Value::Bool(self.idle_fade));
            }
            WidgetKind::Games => {
                map.insert(
                    "order".into(),
                    Value::String(
                        if self.games_by_name {
                            "name"
                        } else {
                            "recent"
                        }
                        .into(),
                    ),
                );
                map.insert(
                    "gameModeOnLaunch".into(),
                    Value::Bool(self.game_mode_on_launch),
                );
            }
            WidgetKind::Shortcuts => {
                map.insert(
                    "start".into(),
                    Value::String(self.shortcut_start.to_string()),
                );
            }
            WidgetKind::Weather | WidgetKind::Sun | WidgetKind::Search | WidgetKind::Fetch => {}
            WidgetKind::Notes => {
                map.insert("tint".into(), Value::String(self.note_tint.clone()));
                map.insert(
                    "edited".into(),
                    Value::Number(self.note_edited_ms.into()),
                );
                map.insert("text".into(), Value::String(self.note_text.clone()));
            }
            WidgetKind::Todo => {
                map.insert("hideDone".into(), Value::Bool(self.hide_done));
                map.insert(
                    "items".into(),
                    Value::String(todo_items_to_opt(&self.todo_items)),
                );
            }
            WidgetKind::Palette => {
                map.insert("showHex".into(), Value::Bool(self.show_hex));
            }
            WidgetKind::KdeConnect => {
                map.insert("showShare".into(), Value::Bool(self.show_share));
                map.insert("showRing".into(), Value::Bool(self.show_ring));
                map.insert(
                    "showClipboard".into(),
                    Value::Bool(self.show_clipboard),
                );
                map.insert("showBrowse".into(), Value::Bool(self.show_browse));
                map.insert(
                    "deviceId".into(),
                    Value::String(self.device_id.clone()),
                );
            }
            WidgetKind::Timer => {
                map.insert("presets".into(), Value::String(self.presets.clone()));
            }
            WidgetKind::Photo => {
                map.insert(
                    "source".into(),
                    Value::String(self.photo_source.clone()),
                );
                map.insert(
                    "every".into(),
                    Value::String(self.photo_every_mins.to_string()),
                );
                map.insert("shape".into(), Value::String(self.shape.clone()));
                map.insert(
                    "showDate".into(),
                    Value::Bool(self.photo_show_date),
                );
            }
            WidgetKind::Glance => {}
            WidgetKind::Github => {
                map.insert("months".into(), Value::Bool(self.months));
                map.insert("user".into(), Value::String(self.user.clone()));
            }
            WidgetKind::Clock => {
                map.insert(
                    "hourMode".into(),
                    Value::String(self.hour_mode.as_str().into()),
                );
                map.insert("seconds".into(), Value::Bool(self.seconds));
                map.insert("dot".into(), Value::Bool(self.dot));
                map.insert("showDate".into(), Value::Bool(self.show_date));
                map.insert("shape".into(), Value::String(self.shape.clone()));
                map.insert("zones".into(), Value::String(self.zones.clone()));
            }
        }
        Value::Object(map)
    }
}

/// Like [`bounded_text`] but keeps line breaks (note bodies).
pub fn bounded_note_text(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .take(max_chars)
        .collect()
}

pub fn bounded_text(value: &str, max_chars: usize) -> String {
    value
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect()
}

pub fn sanitize_github_user(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
        .take(MAX_USERNAME_LEN)
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetInstance {
    pub uid: String,
    pub kind: WidgetKind,
    pub variant: String,
    pub wx: f32,
    pub wy: f32,
    pub bw: f32,
    pub bh: f32,
    pub zoom: f32,
    pub z_order: i32,
    pub pinned: bool,
    pub screen_name: String,
    pub opts: WidgetOptions,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetBoard {
    pub board_full: bool,
    pub laid_scale: f32,
    pub instances: Vec<WidgetInstance>,
    /// Monotonic uid counter persisted as `nextId`.
    pub next_id: u32,
    pub preset: String,
    pub saved: Vec<Value>,
    pub last: Vec<Value>,
    pub stash: Vec<Value>,
    /// Instances whose `type` this build does not know, kept verbatim so a
    /// save round-trip never deletes a user's saved widgets.
    pub unknown_instances: Vec<Value>,
}

impl Default for WidgetBoard {
    fn default() -> Self {
        Self {
            board_full: false,
            laid_scale: DEFAULT_LAID_SCALE,
            instances: Vec::new(),
            next_id: 1,
            preset: String::new(),
            saved: Vec::new(),
            last: Vec::new(),
            stash: Vec::new(),
            unknown_instances: Vec::new(),
        }
    }
}

pub fn finite_f32(value: Option<&Value>, fallback: f32) -> f32 {
    value
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(fallback)
}

pub fn clamp_f32(value: f32, lo: f32, hi: f32) -> f32 {
    if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        lo
    }
}

