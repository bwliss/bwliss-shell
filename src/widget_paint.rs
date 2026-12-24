// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for Bwliss's native Lucid desktop widgets.

use std::collections::VecDeque;

use crate::shapes::{morph_radial_outline, MaterialShape};
use crate::theme::ThemePalette;
use crate::widgets::{
    battery_level_glyph, clock_hour_text, clock_minute_text, clock_use_24h, days_from_civil,
    eased_second_angle_deg, fold_visualiser_levels, format_clock_minute, format_countdown_ms,
    format_network_rate, format_stopwatch_ms, games_ordered, local_utc_offset_minutes, month_cells,
    month_of_year_day, note_edited_ago, note_word_count, parse_iso_date, parse_timer_presets,
    photo_date_label, photo_pick, plural, progress_fraction, progress_of_text, progress_pct_floor,
    progress_remaining, progress_title, rgb_to_hex, sun_position, sun_span, toggle_label,
    toggle_set_keys, visualiser_bar_count, weather_kind, week_cells, wrap_minutes, year_day_index,
    AgendaEvent, BatteryInfo, BatteryState, DateTime, FetchInfo, GameInfo, GithubReport,
    GithubStatus, MediaInfo, PaletteRole, PhoneInfo, PhotoItem, ProgressSpan, ShortcutApp,
    SystemInfo, TodoItem, ToggleInfo, Tone, VisualiserTint, WeatherDay, WeatherInfo, WeatherKind,
    WidgetBoard, WidgetData, WidgetInstance, WidgetKind, WidgetLayout, WidgetOptions,
    PALETTE_SCHEME_STEPS, PALETTE_TONES,
};

mod calendar;
mod canvas;
mod clock;
mod extra;
mod github;
mod glance;
mod media;
mod system;
mod visualizer;

pub use calendar::*;
pub use canvas::*;
pub use clock::*;
pub use extra::*;
pub use github::*;
pub use glance::*;
pub use media::*;
pub use system::*;
pub use visualizer::*;

pub type Rgba = [f32; 4];

const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const CLEAR: Rgba = [0.0, 0.0, 0.0, 0.0];

const LINE_HEIGHT_FACTOR: f32 = 1.32;

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha.clamp(0.0, 1.0)]
}

fn mul_alpha(color: Rgba, factor: f32) -> Rgba {
    with_alpha(color, color[3] * factor.clamp(0.0, 1.0))
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn clamp01(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_FACTOR
}

// Display-list commands live in `glint::desktop_widgets` (shared with
// other Glint hosts); Bwliss painters keep using them via this path.
pub use glint::desktop_widgets::{DrawItem, TextAnchor, WidgetBounds};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControl {
    Raise,
    Toggle,
    Previous,
    Next,
    Seek,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaTarget {
    pub action: MediaControl,
    pub bounds: WidgetBounds,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonMotion {
    pub scale_delta: f32,
    pub morph: f32,
    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarAction {
    Card,
    Prev,
    Next,
    Reset,
    Day {
        year: i32,
        month: u8,
        day: u8,
        today: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarTarget {
    pub action: CalendarAction,
    pub bounds: WidgetBounds,
}

/// Per-tile / per-widget actions wired for pointer hit regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemMetric {
    Cpu,
    Ram,
    Disk,
    Temp,
    Gpu,
}

impl SystemMetric {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Ram => "ram",
            Self::Disk => "disk",
            Self::Temp => "temp",
            Self::Gpu => "gpu",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "cpu" => Some(Self::Cpu),
            "ram" => Some(Self::Ram),
            "disk" => Some(Self::Disk),
            "temp" => Some(Self::Temp),
            "gpu" => Some(Self::Gpu),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetAction {
    /// Whole-card press area (drag/select in edit mode, hover in normal mode).
    Card,
    /// Clock widget: open the shell clock dialog.
    Clock,
    /// Glance context row / whole At-a-glance card.
    Glance,
    /// Weather portion of the Glance widget: refresh/open weather.
    Weather,
    /// One system tile/column: open the matching system detail.
    SystemMetric(SystemMetric),
    /// GitHub graph/username: open the profile in a browser.
    GithubProfile,
    /// GitHub username header: begin editing the username.
    GithubEditUser,
    /// One GitHub contribution cell, matching Lucid's hover day footer.
    GithubDay {
        year: i32,
        month: u8,
        day: u8,
    },
    /// Quick-toggle switch (`wifi`, `dnd`, ...).
    Toggle(&'static str),
    /// Todo row checkbox (index into the full item list).
    TodoToggle(usize),
    /// Todo "later" (push the item to the back of the list).
    TodoLater(usize),
    /// Launch the games-library entry at this ordered index.
    GameLaunch(usize),
    /// Launch the dock app at this pinned index.
    ShortcutLaunch(usize),
    /// Open the launcher in a mode (`emoji`, `clipboard`, ...; `""` plain).
    SearchMode(&'static str),
    /// Copy a palette colour to the clipboard (role/stop id).
    PaletteCopy(usize),
    OpenPalette,
    /// Phone quick action (`share`, `ring`, `clipboard`, `browse`).
    PhoneAction(&'static str),
    /// Start a countdown preset (minutes).
    TimerPreset(u32),
    /// Stopwatch control (`lap`, `reset`).
    TimerControl(&'static str),
    /// Advance the photo frame.
    PhotoNext,
    /// Notes body: begin inline text editing (Lucid `TextEdit` grab area).
    NotesEdit,
    /// Todo adder pill: begin drafting a new item.
    TodoAdd,
    /// Todo row delete button (index into the full item list).
    TodoDelete(usize),
    /// Up next spatial carousel: previous open task.
    TodoFocusPrev,
    /// Up next spatial carousel: next open task.
    TodoFocusNext,
    /// Up next spatial carousel: horizontal click-drag track area.
    TodoFocusTrack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetTarget {
    pub action: WidgetAction,
    pub bounds: WidgetBounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarView {
    pub month_offset: i32,
    pub slide_x: f32,
    pub slide_opacity: f32,
    pub hovered: bool,
    pub hover_prev: bool,
    pub hover_next: bool,
    pub hover_reset: bool,
    pub today_scale: f32,
    pub today_rotation: f32,
    pub selected_day: Option<(i32, u8, u8)>,
}

impl Default for CalendarView {
    fn default() -> Self {
        Self {
            month_offset: 0,
            slide_x: 0.0,
            slide_opacity: 1.0,
            hovered: false,
            hover_prev: false,
            hover_next: false,
            hover_reset: false,
            today_scale: 1.0,
            today_rotation: 0.0,
            selected_day: None,
        }
    }
}

pub fn shift_year_month(year: i32, month: u8, offset: i32) -> (i32, u8) {
    let total = year as i64 * 12 + (month.clamp(1, 12) as i64 - 1) + offset as i64;
    (
        total.div_euclid(12) as i32,
        (total.rem_euclid(12) + 1) as u8,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetDrawList {
    pub uid: String,
    pub kind: WidgetKind,
    pub variant: String,
    pub screen_name: String,
    pub bounds: WidgetBounds,
    pub radius: f32,
    pub bare: bool,
    pub z_order: i32,
    pub visible: bool,
    pub targets: Vec<MediaTarget>,
    pub calendar_targets: Vec<CalendarTarget>,
    pub widget_targets: Vec<WidgetTarget>,
    pub items: Vec<DrawItem>,
}

/// Inputs shared by every widget in one board paint.
pub(crate) fn clamp_text_index(text: &str, index: usize) -> usize {
    let mut i = index.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Caret x coordinate for an inline widget edit buffer using the same width
/// estimator as the widget text painter.
pub(crate) fn inline_caret_x(
    text: &str,
    cursor: usize,
    origin_x: f32,
    size: f32,
    weight: u16,
) -> f32 {
    let i = clamp_text_index(text, cursor);
    origin_x + text_width(&text[..i], size, weight)
}

/// Selection band `(x, width)` for an inline widget edit buffer.
pub(crate) fn inline_selection_band(
    text: &str,
    cursor: usize,
    anchor: usize,
    origin_x: f32,
    max_w: f32,
    size: f32,
    weight: u16,
) -> Option<(f32, f32)> {
    let cursor = clamp_text_index(text, cursor);
    let anchor = clamp_text_index(text, anchor);
    let start = cursor.min(anchor);
    let end = cursor.max(anchor);
    if start == end || text.is_empty() {
        return None;
    }
    let sx = origin_x + text_width(&text[..start], size, weight);
    let ex = (origin_x + text_width(&text[..end], size, weight)).min(origin_x + max_w);
    (ex - sx > 0.5).then_some((sx, ex - sx))
}

/// Animated per-task visual snapshot for the To-do list painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TodoTaskPaint {
    pub index: usize,
    pub enter: f32,
    pub strike: f32,
    pub hover: f32,
    pub checkbox: glint::checkbox::CheckboxState,
}

/// Snapshot of a task playing its exit animation after deletion.
#[derive(Clone, Debug, PartialEq)]
pub struct TodoExitingTask {
    pub text: String,
    pub done: bool,
    pub enter: f32,
    pub strike: f32,
}

/// Animated state snapshot for one To-do / Up next widget instance.
#[derive(Clone, Debug, PartialEq)]
pub struct TodoPaintState {
    pub tasks: Vec<TodoTaskPaint>,
    pub exiting: Vec<TodoExitingTask>,
    pub ring: f32,
    pub focus_index: usize,
    pub focus_offset: f32,
    pub focus_dragging: bool,
    pub pulse: f32,
}

pub struct PaintContext<'a> {
    pub theme: &'a ThemePalette,
    pub data: &'a WidgetData,
    pub screen_width: f32,
    pub screen_height: f32,
    /// Opacity of the Material container fill. Lucid's `withBlur` uses the
    /// compositor blur; native paint defaults to a mostly opaque glass card.
    pub surface_alpha: f32,
    pub corner_scale: f32,
    /// Screen whose config bucket is being painted (`""` is the primary).
    pub screen_name: &'a str,
    pub primary_screen: bool,
    /// Per-frame media motion (interpolated position, shape/play morph and
    /// wave flow). `None` paints the static snapshot from [`WidgetData`].
    pub media_animation: Option<MediaAnimation>,
    pub buttons: &'a [(String, MediaControl, ButtonMotion)],
    pub calendar: CalendarView,
    /// Uid currently under the pointer (for smooth card/tile hover states).
    pub hovered_uid: Option<&'a str>,
    /// Action within `hovered_uid` under the pointer, if any.
    pub hovered_action: Option<WidgetAction>,
    /// Eased 0..1 hover amount applied to `hovered_uid`.
    pub hover_progress: f32,
    /// Per-toggle `0..=1` spring progress for smooth shape/color morphs.
    pub toggle_morphs: Vec<(String, f32)>,
    /// Animated To-do / Up next widget snapshots keyed by instance uid.
    pub todo_states: Vec<(String, TodoPaintState)>,
    /// Loading-indicator phase in shape steps (650ms per step).
    pub loading_t: f32,
    /// Edit mode overlay state (selection outline, resize grips, snap guides).
    pub edit_active: bool,
    pub edit_selected: Option<&'a str>,
    pub edit_guides: Option<(Option<f32>, Option<f32>)>,
    /// Uid whose options sheet is open (card tint + hot outline).
    pub edit_menu_uid: Option<&'a str>,
    /// Uid being dragged or resized right now (card tint + hot outline).
    pub edit_drag_uid: Option<&'a str>,
    /// The widget panel is up: every card carries its remove badge.
    pub edit_panel_open: bool,
    /// Uid under the remove badge, for its error hover fill.
    pub badge_hover_uid: Option<&'a str>,
    /// `widgetLockAll`: every card counts as locked for chrome and input.
    pub lock_all: bool,
    /// Marquee multi-selection (Lucid `Widgets.selection`).
    pub edit_selection: &'a [String],
    /// Card the widget panel's list is pointing at (spot outline).
    pub spot_uid: Option<&'a str>,
    /// Live inline field edit `(uid, text)` while a field has focus; the
    /// painter draws the typed text instead of the stored value.
    pub editing_user: Option<(&'a str, &'a str)>,
    /// Caret/anchor byte indices into the live inline field buffer.
    pub editing_cursor: usize,
    pub editing_anchor: usize,
    /// Per-widget photo frame overrides `(uid, index)` from PhotoNext
    /// clicks (session state; Lucid keeps the frame index in the widget).
    pub photo_overrides: &'a [(String, usize)],
    /// Whether the configured sans family is Lucid's bundled Flex brand.
    /// `Canvas::shadow_text` (Lucid `ShadowText.qml`) resolves authored
    /// weights through `Theme.axes` only for Flex; the live wiring sets
    /// this from the persisted `fontFamily` (see `widget_layer`).
    pub shadow_text_flex: bool,
    /// Raw `surfaceTint` preference (-1 = unset); `Style::resolve` applies
    /// Lucid's resolution (light schemes default to 0.7, dark to 0).
    pub surface_tint: f32,
    /// Continuous paint clock in seconds (rotating shapes, pulses).
    pub frame_seconds: f32,
    /// Reduced-motion preference: step eases (analog-clock hands/dots,
    /// shape turns) snap straight to their rest values. Defaults from
    /// `glint::motion::reduced_motion_requested` in [`Self::new`]; the
    /// live adapter may override it from the shell's motion state.
    pub reduced_motion: bool,
    /// Raw `surfaceDarkness` preference (-1 = unset = 0 in Lucid).
    pub pill_darkness: f32,
    /// `accentPunch` preference (1 = the palette primary untouched).
    pub accent_punch: f32,
}

impl<'a> PaintContext<'a> {
    /// Returns the eased `0..=1` morph progress for toggle `key`, falling back
    /// to its settled `on` endpoint when no animation state is supplied.
    pub fn todo_state(&self, uid: &str) -> Option<&TodoPaintState> {
        self.todo_states
            .iter()
            .find(|(k, _)| k == uid)
            .map(|(_, v)| v)
    }

    pub fn toggle_morph(&self, key: &str, on: bool) -> f32 {
        self.toggle_morphs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| *v)
            .unwrap_or(if on { 1.0 } else { 0.0 })
    }
    pub fn new(
        theme: &'a ThemePalette,
        data: &'a WidgetData,
        screen_width: f32,
        screen_height: f32,
    ) -> Self {
        Self {
            theme,
            data,
            screen_width,
            screen_height,
            surface_alpha: 0.86,
            corner_scale: 1.0,
            screen_name: "",
            primary_screen: true,
            media_animation: None,
            buttons: &[],
            calendar: CalendarView::default(),
            hovered_uid: None,
            hovered_action: None,
            hover_progress: 0.0,
            toggle_morphs: Vec::new(),
            todo_states: Vec::new(),
            loading_t: 0.0,
            frame_seconds: 0.0,
            reduced_motion: glint::motion::reduced_motion_requested(),
            edit_active: false,
            edit_selected: None,
            edit_guides: None,
            edit_menu_uid: None,
            edit_drag_uid: None,
            edit_panel_open: false,
            badge_hover_uid: None,
            lock_all: false,
            edit_selection: &[],
            spot_uid: None,
            editing_user: None,
            editing_cursor: 0,
            editing_anchor: 0,
            photo_overrides: &[],
            shadow_text_flex: false,
            surface_tint: -1.0,
            pill_darkness: -1.0,
            accent_punch: 1.0,
        }
    }

    pub fn includes(&self, instance: &WidgetInstance) -> bool {
        if instance.screen_name.is_empty() {
            self.primary_screen
        } else {
            !self.screen_name.is_empty() && instance.screen_name == self.screen_name
        }
    }
}

/// Material shapes Lucid's media widget cycles through as tracks change.
/// The order is significant: the track hash indexes this list.
pub const MEDIA_TRACK_SHAPES: [MaterialShape; 8] = [
    MaterialShape::Cookie9Sided,
    MaterialShape::Clover4Leaf,
    MaterialShape::Sunny,
    MaterialShape::Flower,
    MaterialShape::Pentagon,
    MaterialShape::SoftBurst,
    MaterialShape::Cookie12Sided,
    MaterialShape::Clover8Leaf,
];

/// The exact `title + "\u0001" + artist` key Lucid hashes for a track shape.
pub fn media_track_key(media: Option<&MediaInfo>) -> String {
    let (title, artist) = match media {
        Some(media) => {
            let title = if media.title.is_empty() {
                "Unknown track"
            } else {
                media.title.as_str()
            };
            (title, media.artist.as_str())
        }
        None => ("Nothing playing", "Start something and it lands here"),
    };
    format!("{title}\u{0001}{artist}")
}

/// DJB2 over UTF-16 code units, matching Lucid's JavaScript hash.
pub fn media_shape_index(key: &str) -> usize {
    let mut h: u32 = 5381;
    for unit in key.encode_utf16() {
        h = h.wrapping_mul(33) ^ u32::from(unit);
    }
    (h as usize) % MEDIA_TRACK_SHAPES.len()
}

/// The cover shape a track always gets, derived only from its title/artist.
pub fn media_track_shape(key: &str) -> MaterialShape {
    MEDIA_TRACK_SHAPES[media_shape_index(key)]
}

/// Convenience wrapper over [`media_track_key`] and [`media_track_shape`].
pub fn media_track_shape_for(media: Option<&MediaInfo>) -> MaterialShape {
    media_track_shape(&media_track_key(media))
}

/// Frame-driven media motion blended into the widget painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaAnimation {
    /// Interpolated playback position in seconds, including any eased seek jump.
    pub live_position_secs: f64,
    /// Shape the cover is morphing away from.
    pub shape_from: MaterialShape,
    /// Shape the cover is morphing toward.
    pub shape_to: MaterialShape,
    /// Eased morph progress in `0..=1`.
    pub shape_morph: f32,
    /// Eased play-button morph in `0..=1` (circle to square).
    pub play_morph: f32,
    /// Continuous time used by the flowing wave indicators.
    pub wave_time_secs: f32,
}

impl MediaAnimation {
    /// Static snapshot with no transition in flight.
    pub fn at_rest(media: Option<&MediaInfo>) -> Self {
        let shape = media_track_shape_for(media);
        Self {
            live_position_secs: media.map_or(0.0, |media| media.position_secs),
            shape_from: shape,
            shape_to: shape,
            shape_morph: 0.0,
            play_morph: if media.is_some_and(|media| media.playing) {
                1.0
            } else {
                0.0
            },
            wave_time_secs: 0.0,
        }
    }
}

/// Paints every widget belonging to the context's screen in z-order.
pub fn paint_board(board: &WidgetBoard, ctx: &PaintContext<'_>) -> Vec<WidgetDrawList> {
    let layouts = board.layouts(ctx.screen_width, ctx.screen_height, ctx.corner_scale);
    let mut out = Vec::new();
    for layout in layouts {
        let Some(instance) = board.instance(&layout.uid) else {
            continue;
        };
        if !ctx.includes(instance) {
            continue;
        }
        out.push(paint_with_layout(instance, &layout, board.laid_scale, ctx));
    }
    if ctx.edit_active {
        if let Some((guide_x, guide_y)) = ctx.edit_guides {
            let accent = rgba(ctx.theme.primary, 0.65);
            let mut items = Vec::new();
            if let Some(x) = guide_x.filter(|v| v.is_finite()) {
                items.push(DrawItem::Rect {
                    x,
                    y: 0.0,
                    w: 1.0,
                    h: ctx.screen_height.max(1.0),
                    radii: [0.0; 4],
                    fill: accent,
                    border: None,
                });
            }
            if let Some(y) = guide_y.filter(|v| v.is_finite()) {
                items.push(DrawItem::Rect {
                    x: 0.0,
                    y,
                    w: ctx.screen_width.max(1.0),
                    h: 1.0,
                    radii: [0.0; 4],
                    fill: accent,
                    border: None,
                });
            }
            if !items.is_empty() {
                out.push(WidgetDrawList {
                    uid: "__edit_guides".to_string(),
                    kind: WidgetKind::Glance,
                    variant: "line".to_string(),
                    screen_name: ctx.screen_name.to_string(),
                    bounds: WidgetBounds {
                        x: 0.0,
                        y: 0.0,
                        w: ctx.screen_width,
                        h: ctx.screen_height,
                    },
                    radius: 0.0,
                    bare: true,
                    z_order: i32::MAX,
                    visible: true,
                    targets: Vec::new(),
                    calendar_targets: Vec::new(),
                    widget_targets: Vec::new(),
                    items,
                });
            }
        }
    }
    out
}

/// Paints one widget using its board geometry.
pub fn paint_widget(
    instance: &WidgetInstance,
    board: &WidgetBoard,
    ctx: &PaintContext<'_>,
) -> WidgetDrawList {
    let layout = board.layout_of(
        instance,
        ctx.screen_width,
        ctx.screen_height,
        ctx.corner_scale,
    );
    paint_with_layout(instance, &layout, board.laid_scale, ctx)
}

/// Paints one widget into a caller-supplied layout (menu style tiles,
/// panel gallery previews, drag ghosts). The layout's `body_w`/`body_h`
/// are the card's natural size and `effective_zoom()` the fit into the
/// thumbnail, exactly as Lucid's `WidgetPreview` scales a live card.
pub fn paint_preview_with_layout(
    instance: &WidgetInstance,
    layout: &WidgetLayout,
    laid_scale: f32,
    ctx: &PaintContext<'_>,
) -> WidgetDrawList {
    paint_with_layout(instance, layout, laid_scale, ctx)
}

fn paint_with_layout(
    instance: &WidgetInstance,
    layout: &WidgetLayout,
    laid_scale: f32,
    ctx: &PaintContext<'_>,
) -> WidgetDrawList {
    let seed = ctx.data.media.as_ref().and_then(|m| m.accent_rgb);
    let tinted_widget = match instance.kind {
        WidgetKind::Media => instance.opts.art_tint,
        WidgetKind::Lyrics => true,
        _ => false,
    };
    let art_palette = if ctx.data.media_art_tint && tinted_widget {
        seed.map(|seed| crate::media_art::media_palette(ctx.theme, seed))
    } else {
        None
    };
    let theme = art_palette.as_ref().unwrap_or(ctx.theme);
    let style = Style::resolve(
        instance,
        theme,
        ctx.surface_alpha,
        ctx.surface_tint,
        ctx.pill_darkness,
        ctx.accent_punch,
    );
    // Lyrics without its card draws straight on the wallpaper (Lucid
    // `bare: !cardOn`), on top of the catalogue bare variants.
    let effective_bare =
        layout.bare || (instance.kind == WidgetKind::Lyrics && !instance.opts.lyrics_card);
    let mut draw = WidgetDrawList {
        uid: instance.uid.clone(),
        kind: instance.kind,
        variant: instance.variant.clone(),
        screen_name: instance.screen_name.clone(),
        bounds: WidgetBounds {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        },
        radius: layout.radius,
        bare: effective_bare,
        z_order: layout.z_order,
        visible: true,
        targets: Vec::new(),
        calendar_targets: Vec::new(),
        widget_targets: vec![WidgetTarget {
            action: WidgetAction::Card,
            bounds: WidgetBounds {
                x: layout.x,
                y: layout.y,
                w: layout.w,
                h: layout.h,
            },
        }],
        items: Vec::new(),
    };

    if !effective_bare {
        draw.items.push(DrawItem::Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
            radii: [layout.radius; 4],
            fill: style.card_fill,
            border: None,
        });
    }

    // The visualiser can fade out completely when the speakers are silent.
    if instance.kind == WidgetKind::Visualiser
        && instance.opts.idle_fade
        && !ctx.data.visualiser.active
        && !ctx.data.visualiser.fresh
    {
        draw.visible = false;
        return draw;
    }

    // Lyrics fade out entirely when there is nothing to show (Lucid
    // `hidden: idleFade && !showing`).
    if instance.kind == WidgetKind::Lyrics
        && instance.opts.idle_fade
        && !lyrics_showing(ctx, &instance.variant)
    {
        draw.visible = false;
        return draw;
    }

    let zoom_now = layout.effective_zoom();
    let mut canvas = Canvas {
        w: layout.body_w,
        h: layout.body_h,
        radius: if zoom_now > 0.0 {
            layout.radius / zoom_now
        } else {
            0.0
        },
        scale: if laid_scale > 0.0 { laid_scale } else { 1.0 },
        shadow_flex: ctx.shadow_text_flex,
        frame_seconds: ctx.frame_seconds,
        reduced_motion: ctx.reduced_motion,
        targets: Vec::new(),
        calendar_targets: Vec::new(),
        widget_targets: Vec::new(),
        items: Vec::new(),
    };
    let body = match instance.kind {
        WidgetKind::Calendar => paint_calendar(&mut canvas, instance, &style, ctx),
        WidgetKind::System => paint_system(&mut canvas, instance, &style, ctx),
        WidgetKind::Media => paint_media(&mut canvas, instance, &style, ctx),
        WidgetKind::Visualiser => paint_visualiser(&mut canvas, instance, &style, ctx),
        WidgetKind::Glance => paint_glance(&mut canvas, instance, &style, ctx),
        WidgetKind::Github => paint_github(&mut canvas, instance, &style, ctx),
        WidgetKind::Clock => paint_clock(&mut canvas, instance, &style, ctx),
        WidgetKind::Progress => paint_progress(&mut canvas, instance, &style, ctx),
        WidgetKind::Thermal => paint_thermal(&mut canvas, instance, &style, ctx),
        WidgetKind::Network => paint_network(&mut canvas, instance, &style, ctx),
        WidgetKind::Battery => paint_battery(&mut canvas, instance, &style, ctx),
        WidgetKind::Toggles => paint_toggles(&mut canvas, instance, &style, ctx),
        WidgetKind::Lyrics => paint_lyrics(&mut canvas, instance, &style, ctx),
        WidgetKind::Games => paint_games(&mut canvas, instance, &style, ctx),
        WidgetKind::Shortcuts => paint_shortcuts(&mut canvas, instance, &style, ctx),
        WidgetKind::Search => paint_search(&mut canvas, instance, &style, ctx),
        WidgetKind::Weather => paint_weather(&mut canvas, instance, &style, ctx),
        WidgetKind::Sun => paint_sun(&mut canvas, instance, &style, ctx),
        WidgetKind::Notes => paint_notes(&mut canvas, instance, &style, ctx),
        WidgetKind::Todo => paint_todo(&mut canvas, instance, &style, ctx),
        WidgetKind::Palette => paint_palette(&mut canvas, instance, &style, ctx),
        WidgetKind::KdeConnect => paint_kdeconnect(&mut canvas, instance, &style, ctx),
        WidgetKind::Timer => paint_timer(&mut canvas, instance, &style, ctx),
        WidgetKind::Photo => paint_photo(&mut canvas, instance, &style, ctx),
        WidgetKind::Fetch => paint_fetch(&mut canvas, instance, &style, ctx),
    };
    let _ = body;
    let zoom = layout.effective_zoom();
    for mut target in canvas.targets {
        let b = &mut target.bounds;
        b.x = layout.x + b.x * zoom;
        b.y = layout.y + b.y * zoom;
        b.w *= zoom;
        b.h *= zoom;
        draw.targets.push(target);
    }
    for mut target in canvas.calendar_targets {
        let b = &mut target.bounds;
        b.x = layout.x + b.x * zoom;
        b.y = layout.y + b.y * zoom;
        b.w *= zoom;
        b.h *= zoom;
        draw.calendar_targets.push(target);
    }
    for mut target in canvas.widget_targets {
        let b = &mut target.bounds;
        b.x = layout.x + b.x * zoom;
        b.y = layout.y + b.y * zoom;
        b.w *= zoom;
        b.h *= zoom;
        draw.widget_targets.push(target);
    }
    for item in &canvas.items {
        draw.items
            .push(transform_item(item, layout.x, layout.y, zoom));
    }
    let hovered_here = ctx.hovered_uid == Some(instance.uid.as_str());
    let hover = if hovered_here {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    };
    // Lucid card chrome: a faint tint while hovered, dragged or showing
    // its sheet (never on a locked card), the marquee/spot overlay, the
    // edit outline with corner dots, and the panel's remove badge.
    let locked = instance.pinned || ctx.lock_all;
    let dragging_here = ctx.edit_drag_uid == Some(instance.uid.as_str());
    let menu_here = ctx.edit_menu_uid == Some(instance.uid.as_str());
    let active_here = hovered_here || dragging_here || menu_here;
    if !locked && (dragging_here || menu_here || hover > 0.01) {
        let alpha = if dragging_here {
            0.07
        } else if menu_here {
            0.035
        } else {
            0.035 * hover
        };
        draw.items.push(DrawItem::Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
            radii: [layout.radius; 4],
            fill: [1.0, 1.0, 1.0, alpha],
            border: None,
        });
    }
    let selected_here = ctx.edit_selected == Some(instance.uid.as_str())
        || ctx
            .edit_selection
            .iter()
            .any(|entry| entry.as_str() == instance.uid.as_str());
    let spotted_here = ctx.spot_uid == Some(instance.uid.as_str());
    if selected_here || spotted_here {
        draw.items.push(DrawItem::Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
            radii: [layout.radius; 4],
            fill: with_alpha(style.accent, 0.1),
            border: Some((2.0, style.accent)),
        });
    }
    let resizable = instance.kind.is_resizable_variant(&instance.variant);
    let outline_visible = ctx.edit_active || (resizable && !locked && active_here);
    if outline_visible {
        let hot = ctx.edit_active && !locked && active_here;
        let (width, color) = if hot {
            (2.0, style.accent)
        } else if ctx.edit_active && locked {
            (1.0, with_alpha(style.ink, 0.3))
        } else {
            (1.0, with_alpha(style.accent, 0.55))
        };
        draw.items.push(DrawItem::Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
            radii: [layout.radius; 4],
            fill: CLEAR,
            border: Some((width, color)),
        });
        if resizable && !locked {
            let dot = 6.0f32.min(layout.w.min(layout.h) * 0.2).max(1.0);
            for (cx, cy) in [
                (layout.x, layout.y),
                (layout.x + layout.w, layout.y),
                (layout.x + layout.w, layout.y + layout.h),
                (layout.x, layout.y + layout.h),
            ] {
                draw.items.push(DrawItem::Rect {
                    x: cx - dot * 0.5,
                    y: cy - dot * 0.5,
                    w: dot,
                    h: dot,
                    radii: [dot * 0.5; 4],
                    fill: style.accent,
                    border: None,
                });
            }
        }
    }
    if ctx.edit_panel_open && !dragging_here {
        let (bx, by, size) = crate::widgets::remove_badge_rect(layout.x, layout.y);
        let badge_hot = ctx.badge_hover_uid == Some(instance.uid.as_str());
        let fill = if badge_hot {
            rgba(ctx.theme.error, 1.0)
        } else {
            rgba(ctx.theme.surface_container_highest, 1.0)
        };
        draw.items.push(DrawItem::Rect {
            x: bx,
            y: by,
            w: size,
            h: size,
            radii: [size * 0.5; 4],
            fill,
            border: Some((1.0, with_alpha(style.ink, 0.12))),
        });
        draw.items.push(DrawItem::Icon {
            name: "remove",
            x: bx + size * 0.5 - 9.0,
            y: by + size * 0.5 - 9.0,
            size: 18.0,
            color: if badge_hot {
                rgba(ctx.theme.on_error, 1.0)
            } else {
                style.ink
            },
            alpha: 1.0,
        });
    }
    draw
}

fn canvas_u(value: f32, scale: f32) -> f32 {
    (value * if scale > 0.0 { scale } else { 1.0 })
        .round()
        .max(1.0)
}

fn transform_point(point: (f32, f32), ox: f32, oy: f32, zoom: f32) -> (f32, f32) {
    (ox + point.0 * zoom, oy + point.1 * zoom)
}

fn transform_item(item: &DrawItem, ox: f32, oy: f32, zoom: f32) -> DrawItem {
    let sx = |v: f32| ox + v * zoom;
    let sy = |v: f32| oy + v * zoom;
    match item {
        DrawItem::LoadingIndicator {
            cx,
            cy,
            size,
            t,
            color,
            container,
        } => DrawItem::LoadingIndicator {
            cx: sx(*cx),
            cy: sy(*cy),
            size: size * zoom,
            t: *t,
            color: *color,
            container: *container,
        },
        DrawItem::Checkbox {
            cx,
            cy,
            size,
            state,
            accent,
            on_accent,
            outline,
        } => DrawItem::Checkbox {
            cx: sx(*cx),
            cy: sy(*cy),
            size: size * zoom,
            state: *state,
            accent: *accent,
            on_accent: *on_accent,
            outline: *outline,
        },
        DrawItem::TileFill {
            bounds,
            radius,
            fraction,
            fill,
        } => DrawItem::TileFill {
            bounds: WidgetBounds {
                x: sx(bounds.x),
                y: sy(bounds.y),
                w: bounds.w * zoom,
                h: bounds.h * zoom,
            },
            radius: radius * zoom,
            fraction: *fraction,
            fill: *fill,
        },
        DrawItem::Rect {
            x,
            y,
            w,
            h,
            radii,
            fill,
            border,
        } => DrawItem::Rect {
            x: sx(*x),
            y: sy(*y),
            w: w * zoom,
            h: h * zoom,
            radii: radii.map(|r| r * zoom),
            fill: *fill,
            border: border.map(|(width, color)| (width * zoom, color)),
        },
        DrawItem::Text {
            x,
            y,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            shadow_text,
            tabular,
            tracking_em,
            glow,
        } => DrawItem::Text {
            x: sx(*x),
            y: sy(*y),
            text: text.clone(),
            size: size * zoom,
            weight: *weight,
            color: *color,
            anchor: *anchor,
            max_width: max_width.map(|v| v * zoom),
            shadow_text: *shadow_text,
            tabular: *tabular,
            tracking_em: *tracking_em,
            glow: glow.map(|glow| glint::render::TextGlow {
                color: glow.color,
                radius: glow.radius * zoom,
                intensity: glow.intensity,
            }),
        },
        DrawItem::Icon {
            name,
            x,
            y,
            size,
            color,
            alpha,
        } => DrawItem::Icon {
            name,
            x: sx(*x),
            y: sy(*y),
            size: size * zoom,
            color: *color,
            alpha: *alpha,
        },
        DrawItem::Image {
            x,
            y,
            w,
            h,
            source,
            shape,
            corner,
            alpha,
        } => DrawItem::Image {
            x: sx(*x),
            y: sy(*y),
            w: w * zoom,
            h: h * zoom,
            source: source.clone(),
            shape: shape.clone(),
            corner: corner * zoom,
            alpha: *alpha,
        },
        DrawItem::MorphImage {
            x,
            y,
            w,
            h,
            source,
            shape_from,
            shape_to,
            morph,
            alpha,
        } => DrawItem::MorphImage {
            x: sx(*x),
            y: sy(*y),
            w: w * zoom,
            h: h * zoom,
            source: source.clone(),
            shape_from: shape_from.clone(),
            shape_to: shape_to.clone(),
            morph: *morph,
            alpha: *alpha,
        },
        DrawItem::Polygon {
            points,
            fill,
            fallback,
        } => DrawItem::Polygon {
            points: points
                .iter()
                .map(|p| transform_point(*p, ox, oy, zoom))
                .collect(),
            fill: *fill,
            fallback: fallback
                .as_ref()
                .map(|item| Box::new(transform_item(item, ox, oy, zoom))),
        },
        DrawItem::Polyline {
            points,
            width,
            color,
            closed,
            fill,
            fallback,
        } => DrawItem::Polyline {
            points: points
                .iter()
                .map(|p| transform_point(*p, ox, oy, zoom))
                .collect(),
            width: width * zoom,
            color: *color,
            closed: *closed,
            fill: *fill,
            fallback: fallback
                .as_ref()
                .map(|item| Box::new(transform_item(item, ox, oy, zoom))),
        },
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_catalogue;
