// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar model types, status/clock/media state and layout metrics.

use super::*;

// ---------------------------------------------------------------------------
// Bar
// ---------------------------------------------------------------------------

pub fn bar_height(compact: bool) -> f32 {
    if compact {
        BAR_COMPACT_HEIGHT
    } else {
        BAR_HEIGHT
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarHit {
    Launcher,
    Configure,
    Media,
    Workspace(u32),
    /// The workspaces module's row background (not a specific cell).
    Workspaces,
    Notifications,
    System,
    KeyboardLayout,
    Clock,
    /// A visible system-tray item by index in the bar model's tray list.
    Tray(usize),
    Window,
    Apps,
    Privacy,
    Power,
}

/// Bluetooth presentation state encoded for the bar icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarBluetooth {
    Off,
    On,
    Connected,
}

/// Audio presentation tier shown by the bar volume icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAudio {
    Muted,
    Low,
    Normal,
}

/// Battery presentation tier shown by the bar battery icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarBattery {
    Charging,
    Full,
    High,
    Medium,
    Low,
}

/// Display-ready system status derived from a live snapshot in `wayland`.
/// `None` means the subsystem is unknown or its tool is unavailable, which the
/// bar paints as a faded icon rather than hiding the slot or faking a state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarStatus {
    pub network_connected: Option<bool>,
    pub network_signal: Option<u8>,
    pub bluetooth: Option<BarBluetooth>,
    pub audio: Option<BarAudio>,
    pub audio_percent: Option<u8>,
    /// Default capture-source percent; `None` when unknown.
    pub mic_percent: Option<u8>,
    /// Mic muted, counting a 0% capture volume as muted (Lucid).
    pub mic_muted: bool,
    pub battery: Option<BarBattery>,
    pub battery_percent: Option<u8>,
}

/// Split clock fields for Lucid's bar clock faces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarClock {
    /// Hour text, already formatted for 12/24h (`"3"` or `"15"`).
    pub hour: String,
    pub minute: String,
    pub second: String,
    /// Locale meridiem (`"AM"` / `"PM"`), shown when `clock24h` is off.
    pub ampm: String,
    /// Optional weekday prefix for non-numeric date formats.
    pub day: String,
    /// Formatted date (`"12/18/26"` for `clockDateFormat=numeric`).
    pub date: String,
    pub second_odd: bool,
}

/// Media metadata shown by the bar's media pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarMedia {
    pub player: String,
    pub status: PlaybackState,
    pub title: String,
    pub artist: String,
}

/// One resolved system-tray slot prepared by the shell. The icon asset is
/// already rasterized (SNI pixmap or themed icon lookup) for immediate drawing.
#[derive(Clone, Debug)]
pub struct BarTrayItem {
    pub key: String,
    pub title: String,
    pub detail: String,
    pub asset: Option<Arc<IconAsset>>,
    pub attention: bool,
    pub has_menu: bool,
    pub menu_open: bool,
}

impl PartialEq for BarTrayItem {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.title == other.title
            && self.detail == other.detail
            && self.attention == other.attention
            && self.has_menu == other.has_menu
            && self.menu_open == other.menu_open
            && match (&self.asset, &other.asset) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.key == b.key,
                _ => false,
            }
    }
}

#[derive(Clone, Debug)]
pub struct BarModel {
    /// Logical width of the layer surface (the output width).
    pub width: f32,
    pub compact: bool,
    pub hover: Option<BarHit>,
    pub pressed: Option<BarHit>,
    pub time: String,
    pub date: String,
    pub clock: Option<BarClock>,
    pub workspaces: WorkspaceBar,
    /// Resolved logo-colour tint for the compact glyph; `None` keeps on-surface.
    pub mark_tint: Option<[u8; 3]>,
    pub status: BarStatus,
    pub media: Option<BarMedia>,
    /// Decoded cover art for the current media item, when available.
    pub media_art: Option<Arc<IconAsset>>,
    pub media_progress: f32,
    pub media_rotation: f32,
    pub media_can_previous: bool,
    pub media_can_next: bool,
    /// System tray entries in display order (empty when no tray or disabled).
    pub tray: Vec<BarTrayItem>,
    /// Unread notification count for the bell badge (`0` hides the badge).
    pub notif_unread: u32,
    /// Whether any notification is critical (badge uses the error colour).
    pub notif_critical: bool,
    /// Do-not-disturb state (bell shows the silenced icon).
    pub notif_dnd: bool,
    pub weather: Option<WeatherInfo>,
    /// Active xkb layout label (`"US"`) from Kit, when available.
    pub keyboard_layout: Option<String>,
    /// Focused window title for the optional window module.
    pub active_window: Option<String>,
    /// Whether a privacy-sensitive device is active (screenshot/recording).
    pub privacy_active: bool,
    /// Animated tray tooltip frame (libglint `TooltipTracker` output);
    /// `None` when no tray tooltip is on screen.
    pub tip: Option<BarTip>,
}

/// Tray tooltip paint data for one frame (motion from the tracker).
#[derive(Clone, Debug)]
pub struct BarTip {
    pub title: String,
    pub detail: Option<String>,
    pub slot: Option<usize>,
    pub alpha: f32,
    pub scale: f32,
    pub y_offset: f32,
}

impl BarModel {
    pub fn new(width: f32, compact: bool) -> Self {
        Self {
            width,
            compact,
            hover: None,
            pressed: None,
            time: "--:--".to_owned(),
            date: String::new(),
            clock: None,
            workspaces: WorkspaceBar::default(),
            mark_tint: None,
            status: BarStatus::default(),
            media: None,
            media_art: None,
            media_progress: 0.0,
            media_rotation: 0.0,
            media_can_previous: false,
            media_can_next: false,
            tray: Vec::new(),
            notif_unread: 0,
            notif_critical: false,
            notif_dnd: false,
            weather: None,
            keyboard_layout: None,
            active_window: None,
            privacy_active: false,
            tip: None,
        }
    }
}

/// Layer-surface metrics derived from `LookConfig` (bar style and scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarSurfaceMetrics {
    /// Height of the layer surface. For `full` this includes the hanging
    /// bottom corner flares below the strip; for a notch whose modules meet
    /// the screen sides it includes the fillets hanging below them.
    pub layer_height: f32,
    /// Visible strip height (`Theme.dp(barHeight)` in every style).
    pub strip_height: f32,
    pub top_margin: f32,
    pub exclusive_zone: f32,
}

/// Computes the layer surface geometry Lucid uses for the supplied look.
/// `shell.qml` anchors the bar flush for full and notch (`effectiveBarTopMargin`
/// is 0), reserves `dp(barHeight) + shellGap` unless the bar auto-hides, is
/// disabled, or has no module switched on, and gives the surface room for
/// whatever hangs below the strip. The legacy Bwliss `compact` toggle no
/// longer selects a fixed height: `barHeight` through `dp()` governs every
/// style (the parameter stays for call-site compatibility).
pub fn bar_surface_metrics(look: &LookConfig, _compact: bool) -> BarSurfaceMetrics {
    let strip = look.full_strip_height();
    let exclusive_zone =
        if !look.bar.enabled || look.bar.auto_hide || !look.bar.any_module_enabled() {
            0.0
        } else {
            (strip + look.shell_gap).max(0.0)
        };
    if look.bar_full() {
        BarSurfaceMetrics {
            layer_height: strip + look.full_corner_px(),
            strip_height: strip,
            top_margin: 0.0,
            exclusive_zone,
        }
    } else {
        let extra = if look.bar.style == "notch" && look.bar.notch_edge {
            look.dp(look.bar.notch_flare)
        } else {
            0.0
        };
        BarSurfaceMetrics {
            layer_height: strip + extra,
            strip_height: strip,
            top_margin: look.bar_top_margin_px(),
            exclusive_zone,
        }
    }
}

// ---------------------------------------------------------------------------
// Lucid bar layout: one settings-driven engine for full, island and notch
// ---------------------------------------------------------------------------

/// Text advance estimate tuned for the bundled Google Sans Flex at bar sizes.
/// Tracking follows `LText` (label roles add 0.2 px/char).
pub fn full_text_width(text: &str, size: f32, tracking: f32) -> f32 {
    let mut width = 0.0;
    for ch in text.chars() {
        let factor = match ch {
            ' ' => 0.28,
            'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '|' | '\'' => 0.28,
            'm' | 'w' | 'M' | 'W' => 0.82,
            'f' | 't' | 'r' | 'j' => 0.36,
            '°' => 0.36,
            c if c.is_ascii_digit() => 0.62,
            c if c.is_uppercase() => 0.67,
            _ => 0.54,
        };
        width += factor;
    }
    (width * size + tracking * text.chars().count() as f32).max(0.0)
}

pub fn full_capped_text(text: &str, max_width: f32, size: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if full_text_width(text, size, 0.0) <= max_width {
        return text.to_owned();
    }
    let ellipsis = '…';
    let ellipsis_w = full_text_width("…", size, 0.0);
    let mut out = String::new();
    let mut width = 0.0;
    for ch in text.chars() {
        let w = full_text_width(&ch.to_string(), size, 0.0);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push(ellipsis);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FullWorkspaceMetrics {
    pub compact_height: f32,
    pub cell_size: f32,
    pub cell_height: f32,
    pub cell_inset: f32,
    pub horizontal_padding: f32,
    pub lit_grow: f32,
    pub dot_gap: f32,
}

/// Lucid `Workspaces.qml` cell geometry.
pub fn full_workspace_metrics(look: &LookConfig) -> FullWorkspaceMetrics {
    let compact_height = look.full_strip_height();
    let cell_inset = look.bar_dp(4.0);
    let cell_room = look.dp(16.0).max(compact_height - look.dp(8.0));
    let cell_size = js_round(look.dp(27.0).min(cell_room) * look.bar_content_scale);
    let cell_height = cell_size.min(cell_room);
    FullWorkspaceMetrics {
        compact_height,
        cell_size,
        cell_height,
        cell_inset,
        horizontal_padding: cell_inset,
        lit_grow: look.bar_dp(14.0),
        dot_gap: 0.0,
    }
}

/// `barCount = Math.max(Prefs.workspacesShown, highestWorkspaceId)`.
/// Kit reports every defined tag, empty ones included, so the
/// highest id only counts workspaces that are occupied or focused:
/// empty trailing tags must not inflate the pill past the user's
/// configured count, while occupied/focused ones always stay visible.
pub fn full_workspace_slot_count(workspaces: &WorkspaceBar, look: &LookConfig) -> usize {
    let highest = workspaces
        .workspaces
        .iter()
        .filter(|workspace| workspace.occupied || workspace.focused)
        .map(|workspace| workspace.id as usize)
        .max()
        .unwrap_or(0);
    look.bar.workspaces_shown.max(highest).max(1)
}

pub fn workspace_at(workspaces: &WorkspaceBar, index: usize) -> Option<BarWorkspace> {
    let id = index as u32 + 1;
    workspaces
        .workspaces
        .iter()
        .find(|workspace| workspace.id == id)
        .copied()
}

pub fn focused_slot(workspaces: &WorkspaceBar, slot_count: usize) -> Option<usize> {
    workspaces
        .workspaces
        .iter()
        .find(|workspace| workspace.focused)
        .and_then(|workspace| {
            let index = workspace.id.checked_sub(1)? as usize;
            (index < slot_count).then_some(index)
        })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FullWorkspaceSlot {
    pub id: u32,
    pub index: usize,
    pub focused: bool,
    pub occupied: bool,
    /// Animated slot cell `(x, row_y, slot_width, cell_height)`.
    pub slot: Rect,
    /// Full-height module hit area for this slot.
    pub hit: Rect,
    /// `cellSize × cellSize` form box inside the (possibly grown) slot.
    pub form: Rect,
    pub mark_size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SystemPartKind {
    KeyboardLayout,
    Wifi {
        connected: Option<bool>,
        signal: Option<u8>,
    },
    Bluetooth {
        state: BarBluetooth,
    },
    Volume {
        state: Option<BarAudio>,
    },
    VolumeLevel {
        percent: u8,
    },
    Mic,
    Battery {
        percent: u8,
        charging: bool,
        low: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SystemPart {
    pub kind: SystemPartKind,
    pub rect: Rect,
    /// Group rect for the volume icon + optional level text.
    pub group: Rect,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct FullBarLayout {
    pub width: f32,
    pub surface_height: f32,
    pub height: f32,
    pub side_margin: f32,
    pub spacing: f32,
    pub zone_gap: f32,
    /// Every present module's placement, in zone order. The per-module
    /// rects below are filled from these, whichever zone a module sits in.
    pub placements: Vec<ModulePlacement>,
    /// Notch side flares (empty unless the style is `notch`).
    pub notch_flares: Vec<BarFlareSpec>,
    /// Fillets where a notch module curves into a screen side.
    pub edge_fillets: Vec<BarFlareSpec>,
    /// Margin fills between an edge-meeting module and the screen side.
    pub edge_bridges: Vec<BarBridgeSpec>,
    pub start: Option<Rect>,
    pub workspaces: Option<Rect>,
    pub media: Option<Rect>,
    pub tray: Option<Rect>,
    pub tray_slots: Vec<Rect>,
    pub clock: Option<Rect>,
    pub notifications: Option<Rect>,
    pub system: Option<Rect>,
    pub window: Option<Rect>,
    pub apps: Option<Rect>,
    pub privacy: Option<Rect>,
    pub power: Option<Rect>,
    pub metrics: FullWorkspaceMetrics,
    pub slots: Vec<FullWorkspaceSlot>,
    pub dot_origin: (f32, f32),
    pub dots_width: f32,
    pub system_parts: Vec<SystemPart>,
}

#[derive(Clone, Debug)]
pub struct FullMediaSpec {
    pub cover: bool,
    pub controls: bool,
    pub progress_pill: bool,
    pub disc: bool,
    pub skip_w: f32,
    pub skip_gap: f32,
    pub icon_size: f32,
    pub icon_radius: f32,
    pub ring_size: f32,
    pub title: String,
    pub title_size: f32,
    pub title_w: f32,
    pub show_title: bool,
    pub show_play: bool,
    pub button_w: f32,
    pub button_h: f32,
    pub row_w: f32,
    pub module_w: f32,
    pub spacing: f32,
}

pub fn media_display_text(look: &LookConfig, media: &BarMedia) -> String {
    let title = media.title.trim();
    let artist = media.artist.trim();
    if look.bar.media_artist && !artist.is_empty() && !title.is_empty() {
        format!("{artist}  -  {title}")
    } else if !title.is_empty() {
        title.to_owned()
    } else if !artist.is_empty() {
        artist.to_owned()
    } else {
        let player = media.player.trim();
        if player.is_empty() {
            "Unknown".to_owned()
        } else {
            player.to_owned()
        }
    }
}

/// Extra weight for the bar's rounded display text. `FontFamily::Display`
/// follows the configured family, falling back to the bundled rounded face.
pub const BAR_ROUNDED_TEXT_WEIGHT: u16 = 800;

/// The bar media title is bold in Lucid; the rounded face makes it
/// extra-bold where the loaded font supports that weight.
pub const BAR_MEDIA_TITLE_WEIGHT: u16 = BAR_ROUNDED_TEXT_WEIGHT;

/// Real advance measure for the bar media title, shared with the desktop
/// media widget (`glint::desktop_widgets::text_width`). The generic
/// `full_text_width` estimate under-measures this text by ~10% at weight
/// 700, which let glyphs run into the play button (the cramped spacing
/// in the live captures).
pub fn media_text_width(text: &str, size: f32) -> f32 {
    glint::desktop_widgets::text_width(text, size, BAR_MEDIA_TITLE_WEIGHT)
}

pub fn media_capped_text(text: &str, max_width: f32, size: f32) -> String {
    if max_width <= 0.0 || size <= 0.0 {
        return String::new();
    }
    if media_text_width(text, size) <= max_width {
        return text.to_owned();
    }
    let ellipsis = '…';
    let ellipsis_w = media_text_width("…", size);
    let mut out = String::new();
    let mut width = 0.0;
    for ch in text.chars() {
        let w = media_text_width(&ch.to_string(), size);
        if width + w + ellipsis_w > max_width {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push(ellipsis);
    out
}

pub fn full_media_spec(look: &LookConfig, media: &BarMedia) -> FullMediaSpec {
    let style = look.bar.media_style.as_str();
    let cover = style == "cover";
    let compact_face = style == "compact";
    let controls = style == "controls";
    let progress_pill = style == "progress";
    let disc = style == "disc";
    let icon_size = if controls {
        0.0
    } else if cover {
        look.bar_dp(22.0)
    } else {
        look.bar_dp(26.0)
    };
    let icon_radius = if cover { look.bar_dp(6.0) } else { 0.0 };
    let ring_size = icon_size;
    let title = media_display_text(look, media);
    let title_size = look.bar_fs(13.0);
    let title_max = look.bar_dp(look.bar.media_title_width);
    let title_min = look.bar_dp(60.0);
    let natural = media_text_width(&title, title_size);
    let show_title = !compact_face;
    // Pixel-snapped like the rest of the bar layout: a fractional title
    // width would leave sub-pixel gaps between joined modules.
    let title_w = if show_title {
        js_round(title_max.min(title_min.max(natural)))
    } else {
        0.0
    };
    let show_play = look.bar.media_play_button && !controls;
    let button_w = js_round(look.bar_dp(24.0) * 1.3);
    let button_h = look.bar_dp(24.0);
    let spacing = look.bar_dp(8.0);
    let skip_w = look.bar_dp(24.0);
    let skip_gap = look.bar_dp(2.0);
    let lead_w = if controls {
        button_w + 2.0 * (skip_w + skip_gap)
    } else {
        icon_size
    };
    let row_w = lead_w
        + if show_title { spacing + title_w } else { 0.0 }
        + if show_play { spacing + button_w } else { 0.0 };
    FullMediaSpec {
        cover,
        controls,
        progress_pill,
        disc,
        skip_w,
        skip_gap,
        icon_size,
        icon_radius,
        ring_size,
        title,
        title_size,
        title_w,
        show_title,
        show_play,
        button_w,
        button_h,
        row_w,
        module_w: row_w + look.bar_dp(20.0),
        spacing,
    }
}
