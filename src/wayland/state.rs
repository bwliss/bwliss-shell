// SPDX-License-Identifier: MPL-2.0
//! Surface and state structs used by the Wayland shell process.

use super::*;

pub struct BarState {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub hover: Option<BarHit>,
    pub pressed: Option<BarHit>,

    pub tooltip: glint::widgets::TooltipTracker,
    pub tip_motion: Option<glint::widgets::TooltipMotion>,
    pub tip_app: Option<usize>,
    pub drag_app: Option<AppDrag>,
    pub media_play_hover: bool,
    pub media_play_pressed: bool,
    pub media_prev_hover: bool,
    pub media_prev_pressed: bool,
    pub media_next_hover: bool,
    pub media_next_pressed: bool,
    pub media_position_at: Instant,
    pub media_frame_at: Instant,
    pub media_rotation: f32,
    pub revealed: bool,
    pub hide_progress: f32,
    pub hide_from: f32,
    pub hide_to: f32,
    pub hide_elapsed: f32,
    pub hide_duration: f32,
    pub leave_at: Option<Instant>,
    pub enabled_spring: glint::motion::Spring,
}

pub struct SettingsPopupSurface {
    pub popup: Popup,
    pub target: Option<SurfaceTarget>,
    pub configured: bool,
    pub done: bool,
    pub failed: bool,
    pub dirty: bool,
    pub logical_w: u32,
    pub logical_h: u32,

    pub origin: (f32, f32),
}

pub struct SettingsState {
    pub window: Window,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub visible: bool,
    pub configured: bool,
    pub hover: Option<SettingsHit>,
    pub pressed: Option<SettingsHit>,

    pub pointer_pos: Option<(f32, f32)>,
    pub scroll: f32,
    pub scroll_target: f32,
    pub scroll_limit: f32,
    pub content_height: f32,
    pub hyprland_tab: bool,
    pub search_query: String,

    pub search_cursor: usize,
    pub search_anchor: usize,

    pub search_history: glint::text_input::TextEditHistory,

    pub font_filter_history: glint::text_input::TextEditHistory,
    pub search_focus: bool,
    pub sidebar_collapsed: bool,

    pub rail_scroll: Option<f32>,

    pub rail_scroll_current: f32,

    pub text_menu: Option<crate::render::paint::SettingsTextMenu>,
    pub text_menu_field: Option<SettingsTextField>,

    pub last_field_click: Option<(SettingsTextField, Instant)>,
    pub presented_page: Option<SettingsPage>,
    pub font_dropdown: Option<FontDropdownState>,
    pub open_section: Option<usize>,
    pub expanded_sections: Vec<usize>,

    pub bar_widget: Option<usize>,

    pub bar_widget_slides: glint::SlideView,

    pub bar_overview_scroll: f32,
    pub armed_reset: Option<Instant>,
    pub(super) reset_modal: Option<super::settings_modals::ResetModalState>,
    pub(super) tz_picker: Option<super::settings_modals::TimezonePickerState>,
    pub status_cards: Vec<(String, String)>,
    pub status_cards_page: Option<SettingsPage>,
    pub(super) colour: Option<super::surface_edit::SettingsColour>,
    pub font_focus_key: Option<&'static str>,
    pub focused_control: Option<SettingsHit>,

    pub font_scroll: Option<(f32, f32)>,
    pub font_pointer_navigation: bool,
    pub font_thumb_grab: Option<f32>,

    pub armed_action: Option<(&'static str, Instant)>,

    pub wallpaper_drag: Option<WallpaperStripDrag>,

    pub wallpaper_sb_drag: Option<WallpaperScrollbarDrag>,
    pub keybinds: crate::render::paint::KeybindsUiModel,
    pub health_checks: Vec<bwliss_shell::health::HealthCheck>,
    pub health_loading: bool,
    pub health_fixing: Option<bwliss_shell::health::HealthFix>,
    pub health_loaded: bool,
    pub health_rx: Option<
        std::sync::mpsc::Receiver<(
            Option<bwliss_shell::health::HealthFix>,
            Option<Result<String, String>>,
            Vec<bwliss_shell::health::HealthCheck>,
        )>,
    >,
    pub users_snapshot: Option<configure_system::users::UsersSnapshot>,
    pub users_selected_uid: Option<u32>,
    pub users_status: Option<(String, bool)>,
}

#[derive(Clone, Copy, Debug)]
pub struct WallpaperStripDrag {
    pub start_pos: f32,
    pub start_scroll: f32,
    pub moved: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct WallpaperScrollbarDrag {
    pub start_pos: f32,
    pub start_scroll: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTextField {

    RailSearch,

    SearchPage,

    FontFilter,
}

pub struct FontDropdownState {
    pub key: &'static str,
    pub families: std::sync::Arc<Vec<String>>,
    pub filter: String,

    pub filter_cursor: usize,
    pub filter_anchor: usize,
    pub highlighted: usize,
    pub first_visible: usize,
}

impl FontDropdownState {
    pub fn matches(&self) -> Vec<String> {
        bwliss_shell::prefs_schema::filter_font_families(&self.families, &self.filter)
    }

    pub fn ensure_highlight_visible(&mut self, total: usize) {
        const ROWS: usize = crate::render::paint::FONT_VISIBLE_ROWS;
        if total == 0 {
            self.highlighted = 0;
            self.first_visible = 0;
            return;
        }
        self.highlighted = self.highlighted.min(total - 1);
        if self.highlighted < self.first_visible {
            self.first_visible = self.highlighted;
        } else if self.highlighted >= self.first_visible + ROWS {
            self.first_visible = self.highlighted + 1 - ROWS;
        }
        self.first_visible = self.first_visible.min(total.saturating_sub(ROWS));
    }

    pub fn refilter(&mut self, current: &str) {
        let matches = self.matches();
        self.highlighted =
            bwliss_shell::prefs_schema::font_family_index(&matches, current).unwrap_or(0);
        self.first_visible = self
            .highlighted
            .saturating_sub(crate::render::paint::FONT_VISIBLE_ROWS / 2);
        let total = matches.len();
        self.ensure_highlight_visible(total);
    }

    pub fn scroll_to_first(&mut self, first: usize, visible_rows: usize, total: usize) {
        if total == 0 {
            self.highlighted = 0;
            self.first_visible = 0;
            return;
        }
        let rows = visible_rows.max(1);
        let max_first = total.saturating_sub(rows);
        self.first_visible = first.min(max_first);
        self.highlighted = self.highlighted.clamp(
            self.first_visible,
            (self.first_visible + rows - 1).min(total - 1),
        );
    }
}

pub struct ConfirmClearClipboardState {
    pub state: glint::modal::ConfirmDialogState,
    pub layout: glint::modal::ConfirmDialogLayout,
    pub closing: bool,
    pub progress: f32,
    pub last_tick: std::time::Instant,
}

pub struct LauncherSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub hover: Option<LauncherHit>,
    pub pressed: Option<LauncherHit>,

    pub pointer_pos: Option<(f32, f32)>,
    pub dock_origin: Option<(Rect, f32)>,
    /// The logo it opened from, when it opens there.
    pub anchor: Option<Rect>,
    pub closing: bool,
    pub confirm_clear_clipboard: Option<ConfirmClearClipboardState>,
}

impl LauncherSurface {
    /// Whether it unfolds from the dock or the logo instead of opening in the middle.
    pub fn grows_from_origin(&self) -> bool {
        self.dock_origin.is_some() || self.anchor.is_some()
    }

    pub fn dock_rect(&self) -> Option<Rect> {
        self.dock_origin.map(|(mut panel, surface_height)| {
            panel.y += self.logical_h as f32 - surface_height;
            panel
        })
    }
}

#[derive(Clone, Debug)]
pub struct CachedDockIcon {
    pub name: Option<String>,
    pub asset: Option<Arc<IconAsset>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPointerEvent {
    Pointer(Option<usize>),
    Leave,
    PressLeft(Option<usize>),
    ReleaseLeft(Option<usize>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockPointerState {
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockPointerOutcome {
    pub changed: bool,
    pub activate: Option<usize>,
}

pub fn apply_dock_pointer(
    state: &mut DockPointerState,
    event: DockPointerEvent,
) -> DockPointerOutcome {
    let previous = *state;
    let mut activate = None;
    match event {
        DockPointerEvent::Pointer(hit) => {
            state.hover = hit;
        }
        DockPointerEvent::Leave => {
            state.hover = None;
            state.pressed = None;
        }
        DockPointerEvent::PressLeft(hit) => {
            state.hover = hit;
            state.pressed = hit;
        }
        DockPointerEvent::ReleaseLeft(hit) => {
            let pressed = state.pressed.take();
            state.hover = hit;
            if pressed.is_some() && pressed == hit {
                activate = hit;
            }
        }
    }
    DockPointerOutcome {
        changed: previous != *state,
        activate,
    }
}

#[derive(Clone, Debug)]
/// An app being dragged in the dock or the bar.
pub struct AppDrag {
    pub key: String,
    pub start_x: f32,
    pub current_x: f32,
    pub active: bool,
}

impl AppDrag {
    /// How far the pointer travels before a press becomes a drag.
    const THRESHOLD: f32 = 8.0;

    pub fn new(key: String, x: f32) -> Self {
        Self {
            key,
            start_x: x,
            current_x: x,
            active: false,
        }
    }

    pub fn follow(&mut self, x: f32) {
        self.current_x = x;
        self.active |= (x - self.start_x).abs() > Self::THRESHOLD;
    }
}

pub struct DockMenuSurface {
    pub surface: FullOverlaySurface,
    pub options: Vec<DockMenuChoice>,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    pub anchor: (f32, f32),

    pub item_key: String,

    pub title: Option<(String, String)>,

    pub anim_from_alpha: f32,
    pub anim_from_scale: f32,
    pub anim_started_at: Instant,
    pub anim_duration: Duration,

    pub closing: bool,
}

#[derive(Clone, Debug)]
pub struct DockMenuChoice {
    pub label: String,
    pub action: DockMenuAction,
    pub danger: bool,

    pub icon: &'static str,

    pub divider_before: bool,
}

#[derive(Clone, Debug)]
pub enum DockMenuAction {
    OpenLauncher,
    Pin {
        item_index: usize,
    },
    Unpin(String),
    NewWindow(Vec<String>),
    CloseWindow(u64),
    CloseAll(Vec<u64>),

    DesktopAction {
        name: String,
        command: String,
        terminal: bool,
    },
    OpenSettings,

    TogglePref(&'static str),
    OpenBarSettings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockExtraPin {
    pub key: String,
    pub name: String,
    pub app_id: String,
    pub icon: String,
    pub command: Vec<String>,
}

pub struct DockSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub pointer: DockPointerState,

    pub tooltip: glint::widgets::TooltipTracker,
    pub tip_motion: Option<glint::widgets::TooltipMotion>,
    pub tip_index: Option<usize>,

    pub tip_hover: Option<(usize, String, Instant)>,

    pub pointer_x: Option<f32>,
    pub input_rects: Option<Vec<[i32; 4]>>,
    pub revealed: bool,
    pub hide_progress: f32,
    pub hide_from: f32,
    pub hide_to: f32,
    pub hide_elapsed: f32,
    pub hide_duration: f32,
    pub enabled_spring: glint::motion::Spring,
    pub dynamic_wanted: bool,
    pub dynamic_wanted_at: Option<Instant>,
    pub dynamic_hidden: bool,
    pub leave_at: Option<Instant>,
    pub drag_app: Option<AppDrag>,
}

pub struct WidgetRuntime {
    pub board: WidgetBoard,
    pub data: WidgetData,
    pub adapter: WidgetAdapter,
    pub animator: MediaAnimator,
    pub poll: WidgetPollState,
    pub sampler: SystemSampler,
    pub scene: Scene,
    pub toolbar_scene: Scene,
    pub overlay_scene: Scene,

    pub panel_pages_scene: Scene,

    pub panel_top_scene: Scene,

    pub popup_scene: Scene,

    pub selection_scene: Scene,
    pub surface_sheet_chrome: Scene,
    pub surface_sheet_body: Scene,
    pub surface_sheet_popup: Scene,
    pub scene_valid: bool,

    pub hidden: bool,
}

pub struct DockVisualiserSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub sampler: crate::widget_layer::VisualiserSampler,
    pub levels: Vec<f32>,
    pub active: bool,
    pub fade: f32,
    pub render_error: Option<String>,
}

impl DockVisualiserSurface {
    pub fn new(layer: LayerSurface, target: SurfaceTarget, logical_w: u32, logical_h: u32) -> Self {
        Self {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            sampler: crate::widget_layer::VisualiserSampler::default(),
            levels: Vec::new(),
            active: false,
            fade: 0.0,
            render_error: None,
        }
    }

    pub fn animating(&self) -> bool {
        self.active || self.fade > 0.001
    }
}

pub struct WidgetSurface {
    pub lifted: bool,
    pub lift_target: bool,
    pub keyboard_focused: bool,
    pub keyboard_mode: KeyboardInteractivity,

    pub focus_nudge: bool,
    pub input_rects: Vec<[i32; 4]>,
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
}

pub struct NotificationSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub ui: Option<NotificationsUi>,
    pub shade_motion: crate::notify_ui::ShadeMotion,
    pub row_targets: HashMap<crate::notify_ui::NotifyRow, f32>,
    pub popup_rects: Vec<(u32, crate::notify_ui::HitBox)>,
    pub shade_rects: Vec<(u32, crate::notify_ui::HitBox)>,
    pub ui_stale: bool,
    pub closing_at: Option<Instant>,
    pub keyboard_exclusive: bool,
    pub input_settled: bool,
    pub state: NotifyUiState,
    pub scroll_target: f32,
    pub scroll_spring: glint::motion::Spring,
    pub scroll_at: Option<Instant>,
    pub sb_hover: bool,
    pub sb_dragging: bool,
    pub sb_hover_t: f32,
    pub sb_drag_t: f32,
    pub ripple_last: Instant,
    pub drag_snapback: Option<(u32, f32, f32)>,
    pub group_anims: HashMap<String, GroupAnim>,
    pub shade_arrivals: HashMap<u32, Instant>,
    pub shade_leaving: Vec<ShadeLeaving>,
    pub dnd_last: bool,
    pub popup_arrivals: HashMap<u32, Instant>,
    pub popup_leaving: Vec<PopupLeaving>,
    pub drag: Option<NotifyDrag>,

    pub reply_drag: bool,
    pub reply_last_click: Option<Instant>,

    pub reply_input_rect: Option<crate::notify_ui::HitBox>,

    pub pointer_pos: Option<(f32, f32)>,
    pub presented_logged: bool,
}

#[derive(Clone, Debug)]
pub struct PopupLeaving {
    pub notification: Notification,
    pub started: Instant,
    pub y: f32,
    pub start_dy: f32,
}

#[derive(Clone, Debug)]
pub struct ShadeLeaving {
    pub notification: Notification,
    pub started: Instant,
    pub delay_s: f32,
    pub y: f32,
    pub height: f32,
    pub start_dx: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct GroupAnim {
    pub from: f32,
    pub to: f32,
    pub started: Instant,
    pub duration_s: f32,
}

#[derive(Clone, Debug)]
pub struct NotifyDrag {
    pub card_id: Option<u32>,
    pub start: (f32, f32),
    pub moved: bool,
}

pub struct TraySurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub ui: Option<TrayUi>,
    pub presented_logged: bool,
    pub shown_at: Instant,
    pub closing_at: Option<Instant>,
}

pub struct MediaDialogSurface {
    pub scrub: Option<f32>,
    pub wave_start: Instant,
    pub record_angle: f32,
    pub record_tick: Instant,
    pub closing_at: Option<Instant>,
    pub anim: MediaDialogAnim,
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub hover: Option<MediaDialogAction>,
    pub pressed: Option<MediaDialogAction>,
    pub hover_extra: Option<MediaDialogExtraAction>,
    pub pressed_extra: Option<MediaDialogExtraAction>,
    pub position_base_ms: u64,
    pub position_base_at: Instant,
    pub page: MediaDialogPage,

    pub page_slides: glint::SlideView,
    pub players: Vec<status::PlayerSummary>,
    pub active_player: Option<String>,
    pub queue: Option<status::QueueModel>,
    pub wheel: status::MediaWheelAccumulator,
    pub volume_percent: Option<(u8, Instant)>,
    pub seek_preview_ms: Option<(u64, Instant)>,
    pub lyrics: Option<status::LyricsState>,
    pub lyrics_track_key: String,
    pub lyrics_scroll_lines: usize,

    pub lyrics_wheel_accum: f32,
    pub lyrics_manual_px: Option<f32>,
    pub lyrics_scroll_at: Option<Instant>,
    pub lyrics_sb_hover: bool,
    pub lyrics_sb_dragging: bool,
    pub lyrics_sb_hover_t: f32,
    pub lyrics_sb_drag_t: f32,
    pub presented_logged: bool,
    pub ripple: Option<(MediaRippleHit, (f32, f32), glint::widgets::RippleTween)>,
    pub ripple_last: Instant,
    pub controls_worker: Option<status::media_controls::MediaControlsWorker>,
    pub controls: status::MediaControls,
    pub controls_instance: Option<String>,
    pub vol_scrub: Option<f64>,
    pub unmute_volume: f64,
    pub show_remaining: bool,
    pub last_position_ms: Option<u64>,
    pub last_track_key: String,
    pub seek_glide: bool,

    pub seek_guard_until: Option<Instant>,

    pub wave_hover_x: Option<f32>,

    pub viz_hover: bool,
    pub viz_hover_t: f32,
    pub last_viz_click: Option<Instant>,

    pub lyrics_line_active_t: std::collections::HashMap<usize, f32>,

    pub cover_open_with: Option<CoverOpenWithState>,

    pub eq_sheet_open: bool,
    pub eq_sheet_t: f32,

    pub eq_display_bands: [f32; status::equalizer::EQ_BANDS],
    pub eq_display_preamp: f32,
    pub eq_band_hover_t: [f32; status::equalizer::EQ_BANDS],
    pub eq_band_drag_t: [f32; status::equalizer::EQ_BANDS],
    pub eq_preamp_hover_t: f32,
    pub eq_preamp_drag_t: f32,
    pub eq_enabled_t: f32,
    pub eq_intro_t: f32,
    pub eq_dragging_band: Option<usize>,
    pub eq_dragging_preamp: bool,
    pub last_eq_band_click: Option<(usize, Instant)>,
    pub marquee_start: Instant,

    pub track_snapshot: Option<TrackSnapshot>,
}

#[derive(Clone)]
pub enum CoverOpenWithTarget {
    LaunchDesktop {
        argv: Vec<String>,
        desktop_id: String,
    },
}

#[derive(Clone)]
pub struct CoverOpenWithItem {
    pub id: String,
    pub name: String,
    pub icon: Option<std::sync::Arc<glint::icons::IconAsset>>,
    pub glyph: &'static str,
    pub default: bool,
    pub target: CoverOpenWithTarget,
}

pub struct CoverOpenWithState {
    pub items: Vec<CoverOpenWithItem>,
    pub cover_path: std::path::PathBuf,
    pub ui: glint::modal::OpenWithState,
    pub layout: glint::modal::OpenWithLayout,
    pub scroll_target: f32,
    pub progress: f32,
    pub last_tick: Instant,
    pub closing: bool,
}

pub struct ClockDialogSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub shown_at: Instant,
    pub closing_at: Option<Instant>,
    pub ui: Option<ClockUi>,
}

pub struct PolkitSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub ui: Option<PolkitUi>,
    pub presented_logged: bool,
}

pub struct ControlCentreSurface {
    pub shown_at: Instant,
    pub closing_at: Option<Instant>,
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub state: ControlCentreModel,
    pub drag_slider: Option<ControlCentreSlider>,
    pub drag_sent_value: Option<u8>,
    pub drag_sent_at: Instant,
    pub volume_override: Option<TimedAudioOverride>,
    pub mic_override: Option<TimedAudioOverride>,
    pub wifi_override: Option<(bool, Instant)>,
    pub bluetooth_override: Option<(bool, Instant)>,

    pub bluetooth_action_at: Option<Instant>,
    pub brightness_override: Option<(u8, Instant)>,
    pub dnd_override: Option<(bool, Instant)>,
    pub power_armed_until: Option<Instant>,
    pub query_rx: Option<Receiver<(ControlCentreQuery, Option<String>)>>,
    pub query_inflight: Option<ControlCentreQuery>,
    pub last_query: Option<ControlCentreQuery>,
    pub next_query_at: Instant,
    pub net_sample: Option<(String, u64, u64, Instant)>,
    pub weather_checked: atomical::PeriodicTimer,
    pub anim: Option<ControlCentreAnim>,
    pub presented_logged: bool,

    pub caret_blink_at: Instant,
    pub caret_visible: bool,
    pub password_text_drag: bool,
    pub last_password_click: Option<Instant>,
    pub tile_scrollbar_drag: bool,
}

pub struct FullOverlaySurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct RevealWindowMeta {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radii: [f32; 4],
    pub shadow_blur: f32,
    pub shadow_offset: [f32; 2],
    pub shadow_color: [f32; 3],
    pub shadow_opacity: f32,
    pub opaque: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitExportTarget {
    Reveal,
    Overview { client_id: u64 },
}

#[derive(Clone, Debug)]
pub struct OverviewCapturedWindow {
    pub asset: std::sync::Arc<bwliss_shell::icons::IconAsset>,
    pub meta: RevealWindowMeta,
    pub updated_at: Instant,
}

pub struct OverviewCompositeResult {
    pub workspace: u32,
    pub gen: u64,
    pub image: Option<bwliss_shell::icons::IconAsset>,
}

pub struct RevealCapturedWindow {
    pub client: bwliss_shell::kit::KitClient,
    pub toplevel_key: wayland_client::backend::ObjectId,
    pub asset: Option<std::sync::Arc<bwliss_shell::icons::IconAsset>>,
    pub meta: Option<RevealWindowMeta>,
    pub done: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct RevealWindowRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct RevealWindowCapture {
    pub started_at: Instant,
    pub windows: Vec<RevealCapturedWindow>,
}

pub struct LoadingOverlay {
    pub surface: FullOverlaySurface,
    pub state: crate::loading::LoadingState,

    pub black_presented: bool,

    pub reveal_capture: Option<RevealWindowCapture>,

    pub reveal_window_rects: Vec<RevealWindowRect>,

    pub reveal_blur: glint::render::RevealBlurConfig,

    pub bake_started_at: Option<Instant>,

    pub reveal: Option<glint::render::DesktopReveal>,

    pub reveal_from_wall: Option<std::sync::Arc<IconAsset>>,

    pub pending_lock_unlock: bool,

    pub onboarding: Option<crate::onboarding::OnboardingState>,
    pub onboarding_done: bool,
}

pub struct SessionOverlay {
    pub surface: FullOverlaySurface,
    pub state: SessionState,
    pub pressed: Option<SessionHit>,
}

pub struct OverviewOverlay {
    pub surface: FullOverlaySurface,
    pub state: OverviewState,
}

pub struct SwitcherOverlay {
    pub surface: FullOverlaySurface,
    pub state: SwitcherState,
}

pub struct ProtocolLockSurface {
    pub lock_surface: Option<SessionLockSurface>,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
}

pub enum LockscreenSurface {
    Layer(FullOverlaySurface),
    Protocol(ProtocolLockSurface),
}

impl LockscreenSurface {
    pub fn matches_wl(&self, surface: &wl_surface::WlSurface) -> bool {
        match self {
            Self::Layer(layer) => layer.layer.wl_surface() == surface,
            Self::Protocol(protocol) => protocol
                .lock_surface
                .as_ref()
                .is_some_and(|lock_surface| lock_surface.wl_surface() == surface),
        }
    }

    pub fn matches_layer(&self, layer: &LayerSurface) -> bool {
        matches!(self, Self::Layer(surface) if surface.layer.wl_surface() == layer.wl_surface())
    }

    pub fn is_configured(&self) -> bool {
        match self {
            Self::Layer(surface) => surface.configured,
            Self::Protocol(surface) => surface.configured,
        }
    }

    pub fn logical_size(&self) -> (u32, u32) {
        match self {
            Self::Layer(surface) => (surface.logical_w, surface.logical_h),
            Self::Protocol(surface) => (surface.logical_w, surface.logical_h),
        }
    }

    pub fn target_mut(&mut self) -> Option<&mut SurfaceTarget> {
        match self {
            Self::Layer(surface) => surface.target.as_mut(),
            Self::Protocol(surface) => surface.target.as_mut(),
        }
    }

    pub fn wl_surface_clone(&self) -> Option<wl_surface::WlSurface> {
        match self {
            Self::Layer(surface) => Some(surface.layer.wl_surface().clone()),
            Self::Protocol(surface) => surface
                .lock_surface
                .as_ref()
                .map(|lock_surface| lock_surface.wl_surface().clone()),
        }
    }

    pub fn set_scale(
        &mut self,
        renderer: &Renderer,
        scale: f64,
    ) -> Option<(wl_surface::WlSurface, (u32, u32), f64)> {
        match self {
            Self::Layer(surface) => {
                if (surface.scale - scale).abs() < f64::EPSILON {
                    return None;
                }
                surface.scale = scale;
                let (w, h) = (surface.logical_w, surface.logical_h);
                let device = renderer.device();
                if let Some(target) = surface.target.as_mut() {
                    target.resize(device, w, h, scale);
                }
                Some((surface.layer.wl_surface().clone(), (w, h), scale))
            }
            Self::Protocol(surface) => {
                if (surface.scale - scale).abs() < f64::EPSILON {
                    return None;
                }
                surface.scale = scale;
                let (w, h) = (surface.logical_w, surface.logical_h);
                let device = renderer.device();
                if let Some(target) = surface.target.as_mut() {
                    target.resize(device, w, h, scale);
                }
                surface
                    .lock_surface
                    .as_ref()
                    .map(|lock_surface| (lock_surface.wl_surface().clone(), (w, h), scale))
            }
        }
    }

    pub fn resize(&mut self, renderer: &Renderer, new_size: (u32, u32)) -> (u32, u32) {
        match self {
            Self::Layer(surface) => {
                let (new_w, new_h) = new_size;
                surface.logical_w = if new_w > 0 {
                    new_w
                } else {
                    surface.logical_w.max(1)
                };
                surface.logical_h = if new_h > 0 {
                    new_h
                } else {
                    surface.logical_h.max(1)
                };
                surface.configured = true;
                let scale = surface.scale;
                let device = renderer.device();
                if let Some(target) = surface.target.as_mut() {
                    target.resize(device, surface.logical_w, surface.logical_h, scale);
                }
                (surface.logical_w, surface.logical_h)
            }
            Self::Protocol(surface) => {
                let (new_w, new_h) = new_size;
                surface.logical_w = if new_w > 0 {
                    new_w
                } else {
                    surface.logical_w.max(1)
                };
                surface.logical_h = if new_h > 0 {
                    new_h
                } else {
                    surface.logical_h.max(1)
                };
                surface.configured = true;
                let scale = surface.scale;
                let device = renderer.device();
                if let Some(target) = surface.target.as_mut() {
                    target.resize(device, surface.logical_w, surface.logical_h, scale);
                }
                (surface.logical_w, surface.logical_h)
            }
        }
    }
}

pub struct LockscreenOverlay {
    pub surface: LockscreenSurface,
    pub state: LockscreenState,
    pub pam: PamAuth,
    pub pressed: Option<LockscreenTarget>,

    pub wallpaper_art: Option<Arc<IconAsset>>,
    pub wallpaper_path: Option<String>,
    pub wallpaper_rx: Option<std::sync::mpsc::Receiver<Option<Arc<IconAsset>>>>,
    pub avatar_art: Option<Arc<IconAsset>>,
}

#[derive(Clone, Copy)]
pub struct TimedAudioOverride {
    pub percent: u8,
    pub muted: bool,
    pub at: Instant,
}

pub struct OsdSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub active: bool,
    pub cleared_idle: bool,
    pub hover: bool,
    pub model: OsdModel,
    pub display_value: f32,
    pub value_from: f32,
    pub value_to: f32,
    pub value_elapsed: f32,
    pub visual: OsdVisualState,
    pub pulse_elapsed: f32,
    pub started: Instant,
    pub drag: Option<OsdDragState>,
    pub input_rect: Option<[i32; 4]>,
}

pub struct OsdDragState {
    pub kind: OsdKind,
    pub sent_value: u8,
    pub sent_at: Instant,
}

pub struct PendingScreenshot {
    pub rx: Receiver<Result<screenshot::FrozenImage, String>>,
    pub path: PathBuf,
    pub mode: Option<screenshot::OverlayMode>,
}

pub struct LaunchBounceSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
}

pub struct LaunchBounceState {
    pub surface: LaunchBounceSurface,
    pub tokens: Vec<String>,
    pub name: String,
    pub asset: Option<Arc<IconAsset>>,
    pub started_at: Instant,
    pub bouncing: bool,
    pub fade_started_at: Option<Instant>,

    pub frozen_elapsed_ms: Option<f32>,
    pub cursor: (f32, f32),
    pub cursor_known: bool,
    pub baseline_ids: Vec<u64>,
    pub baseline_focused: Option<u64>,
    pub watch_stop: Option<Arc<AtomicBool>>,
    pub watch_rx: Option<Receiver<(f32, f32)>>,
    pub watch_handle: Option<thread::JoinHandle<()>>,
}

pub struct ScreenshotSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub state: screenshot::OverlayState,
    pub image: screenshot::FrozenImage,
    pub hover: Option<screenshot::OverlayHit>,
    pub pressed: Option<screenshot::OverlayHit>,
    pub hud_hover: Option<screenshot::RecordingAction>,
    pub hud_pressed: Option<screenshot::RecordingAction>,
    pub layout: Option<screenshot::OverlayLayout>,
    pub recording_hud: bool,
    pub last_tick_secs: u64,
    pub presented_logged: bool,
    pub temp_path: PathBuf,
    pub copy_temp_path: PathBuf,
    pub toolbar_flip_from: f32,
    pub toolbar_flip_to: f32,
    pub toolbar_flip_elapsed: f32,
    pub toolbar_flip_tick: Option<Instant>,
}

pub struct ShotCardSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub entry: screenshot::ShotCardEntry,
    pub shown_at: Instant,
    pub deadline: Instant,
    pub hover_since: Option<Instant>,
    pub remaining_on_hover: Option<Duration>,
    pub hover: Option<screenshot::ShotCardHit>,
    pub pressed: Option<screenshot::ShotCardHit>,
    pub armed_delete: bool,
    pub armed_at: Instant,
    pub hits: Vec<(screenshot::Rect, screenshot::ShotCardHit)>,
    pub thumb_rect: screenshot::Rect,
    pub presented_logged: bool,
}

pub struct PinSurface {
    pub layer: LayerSurface,
    pub target: Option<SurfaceTarget>,
    pub logical_w: u32,
    pub logical_h: u32,
    pub scale: f64,
    pub configured: bool,
    pub input_rects: Vec<[i32; 4]>,
    pub presented_logged: bool,
}

pub fn osd_hold_start(now: Instant, look: &LookConfig) -> Instant {
    let enter = OsdTiming::for_look(look).enter.clamp(0.0, 10.0);
    now.checked_sub(Duration::from_secs_f32(enter))
        .unwrap_or(now)
}

pub struct ClockState {
    pub time: String,
    pub date: String,
    pub clock: BarClock,
    pub last_fetch: atomical::PeriodicTimer,
}

pub struct MotionState {
    pub bar: BarMotion,
    pub settings: SettingsMotion,
    pub launcher: LauncherMotion,
    pub dock: DockMotion,
    pub theme_mix: Spring,
    pub theme_from: ThemePalette,
    pub theme_to: ThemePalette,
    pub display_theme: ThemePalette,
    pub reduced: bool,
}

impl MotionState {
    pub fn new(theme: &ThemePalette, reduced: bool) -> Self {
        let mut theme_mix = effects(1.0, MotionRole::DefaultEffects);
        theme_mix.snap();
        Self {
            bar: BarMotion::new(),
            settings: SettingsMotion::new(),
            launcher: LauncherMotion::new(),
            dock: DockMotion::new(),
            theme_mix,
            theme_from: *theme,
            theme_to: *theme,
            display_theme: *theme,
            reduced,
        }
    }

    pub fn theme(&self) -> &ThemePalette {
        &self.display_theme
    }

    #[allow(dead_code)]
    pub fn sync_bar(
        &mut self,
        workspaces: &WorkspaceBar,
        hover: Option<BarHit>,
        pressed: Option<BarHit>,
    ) {
        self.sync_bar_with_look(workspaces, hover, pressed, &LookConfig::default());
    }

    pub fn sync_bar_with_look(
        &mut self,
        workspaces: &WorkspaceBar,
        hover: Option<BarHit>,
        pressed: Option<BarHit>,
        look: &LookConfig,
    ) {
        self.bar.sync_with_look(workspaces, hover, pressed, look);
        if self.reduced {
            self.bar.snap();
        }
    }

    pub fn sync_bar_media_play(&mut self, hovered: bool, pressed: bool, look: &LookConfig) {
        self.bar.sync_media_play(hovered, pressed, look);
        if self.reduced {
            self.bar.snap();
        }
    }

    pub fn sync_bar_media_skips(
        &mut self,
        prev_hovered: bool,
        prev_pressed: bool,
        next_hovered: bool,
        next_pressed: bool,
        look: &LookConfig,
    ) {
        self.bar
            .sync_media_skips(prev_hovered, prev_pressed, next_hovered, next_pressed, look);
        if self.reduced {
            self.bar.snap();
        }
    }

    pub fn sync_bar_media(&mut self, media: Option<&BarMedia>, look: &LookConfig) {
        self.bar.sync_media(media, look);
        if self.reduced {
            self.bar.snap();
        }
    }

    pub fn sync_bar_battery(
        &mut self,
        battery: Option<BarBattery>,
        percent: Option<u8>,
        look: &LookConfig,
    ) {
        self.bar.sync_battery(battery, percent, look);
        if self.reduced {
            self.bar.snap();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_settings(
        &mut self,
        width: f32,
        height: f32,
        page: SettingsPage,
        hover: Option<&SettingsHit>,
        pressed: Option<&SettingsHit>,
        logo_color: LogoColor,
        rail_target: f32,
        rail_duration: f32,
        rail_scroll: Option<f32>,
    ) {
        self.settings.sync_rail(rail_target, rail_duration);
        self.settings.sync_with_rail_scroll(
            width,
            height,
            page,
            hover,
            pressed,
            logo_color,
            rail_scroll,
        );
        if self.reduced {
            self.settings.snap();
        }
    }

    pub fn sync_launcher(&mut self, model: &LauncherModel, look: &LookConfig) {
        self.launcher.sync(model, look);
        if self.reduced {
            self.launcher.snap();
        }
    }

    /// `grows_from` is whether the launcher unfolds from the dock or the logo.
    /// Only then does its content have to wait until there is room for it.
    pub fn start_open_launcher(&mut self, look: &LookConfig, grows_from: bool) {
        let (morph, delay, fade, close_rate) = if grows_from {
            (480.0, 190.0, 200.0, 1.0)
        } else {
            (440.0, 0.0, 150.0, 3.0)
        };
        self.launcher.set_morph_timings(
            look.ms(morph) / 1000.0,
            look.ms(delay) / 1000.0,
            look.ms(fade) / 1000.0,
        );
        self.launcher.set_close_rate(close_rate);
        self.launcher.start_open();
        if self.reduced {
            self.launcher.snap();
        }
    }

    pub fn start_close_launcher(&mut self) {
        self.launcher.start_close();
        if self.reduced {
            self.launcher.reset();
        }
    }

    pub fn launcher_close_finished(&self) -> bool {
        self.launcher.close_finished()
    }

    pub fn reset_launcher(&mut self) {
        self.launcher.reset();
    }

    pub fn sync_dock(&mut self, model: &DockModel, look: &LookConfig) {
        self.dock.sync_with_look(model, look);
        if self.reduced {
            self.dock.snap();
        }
    }

    pub fn advance_dock(&mut self, dt: f32) -> bool {
        if self.reduced {
            return false;
        }
        self.dock.advance(dt)
    }

    #[allow(dead_code)]
    pub fn dock_energy(&self) -> f32 {
        self.dock.energy()
    }

    pub fn dock_row_energies(&self) -> [f32; 2] {
        self.dock.row_energies()
    }

    pub fn bounce_dock(&mut self, key: &str) -> bool {
        if self.reduced {
            return false;
        }
        self.dock.bounce(key)
    }

    pub fn pulse_dock(&mut self, key: &str) -> bool {
        if self.reduced {
            return false;
        }
        self.dock.pulse(key)
    }

    pub fn change_settings_page(&mut self, from: SettingsPage, to: SettingsPage) {
        self.settings.change_page(from, to);
        if self.reduced {
            self.settings.snap();
        }
    }

    pub fn start_settings_enter(&mut self, direction: f32) {
        self.settings.start_page_enter(direction);
        if self.reduced {
            self.settings.snap();
        }
    }

    pub fn start_theme(&mut self, next: ThemePalette) {
        self.theme_from = self.display_theme;
        self.theme_to = next;
        self.theme_mix.value = 0.0;
        self.theme_mix.velocity = 0.0;
        self.theme_mix.retarget(1.0);
        if self.reduced {
            self.theme_mix.snap();
            self.display_theme = next;
        }
    }

    pub fn advance_bar(&mut self, dt: f32) -> bool {
        if self.reduced {
            return false;
        }
        self.bar.advance(dt)
    }

    pub fn advance_settings(&mut self, dt: f32) -> bool {
        if self.reduced {
            return false;
        }
        self.settings.advance(dt)
    }

    pub fn advance_launcher(&mut self, dt: f32) -> bool {
        if self.reduced {
            return false;
        }
        self.launcher.advance(dt)
    }

    pub fn advance_theme(&mut self, dt: f32) -> bool {
        if self.theme_mix.is_settled() {
            return false;
        }
        let t = self.theme_mix.step(dt);
        if self.theme_mix.is_settled() {
            self.display_theme = self.theme_to;
        } else {
            self.display_theme = lerp_theme(&self.theme_from, &self.theme_to, t);
        }
        true
    }

    pub fn is_animating(&self) -> bool {
        self.bar.is_animating()
            || self.settings.is_animating()
            || self.launcher.is_animating()
            || self.dock.is_animating()
            || !self.theme_mix.is_settled()
    }
}

impl App {

    pub(super) fn release_gpu_surfaces(&mut self) {
        self.bar.target = None;
        if let Some(popup) = self.settings_popup.as_mut() {
            popup.target = None;
        }
        if let Some(surface) = self.settings.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.launcher.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.dock_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.dock_visualiser_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.dock_menu.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.dock_preview.surface.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.notify_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.tray_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.media_dialog.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.clock_dialog.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.control_centre.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.polkit_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.anr_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.session_menu.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.overview_overlay.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.switcher_overlay.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.lockscreen.as_mut() {
            match &mut surface.surface {
                LockscreenSurface::Layer(layer) => layer.target = None,
                LockscreenSurface::Protocol(protocol) => protocol.target = None,
            }
        }
        if let Some(surface) = self.osd.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.screenshot.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.shot_card.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.launch_bounce.as_mut() {
            surface.surface.target = None;
        }
        if let Some(surface) = self.pin_surface.as_mut() {
            surface.target = None;
        }
        if let Some(surface) = self.widget_surface.as_mut() {
            surface.target = None;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.release_gpu_surfaces();
    }
}

#[cfg(test)]
mod font_dropdown_tests {
    use super::FontDropdownState;

    fn dropdown(highlighted: usize, first_visible: usize) -> FontDropdownState {
        FontDropdownState {
            key: "fontFamily",
            families: std::sync::Arc::new(
                (0..20).map(|index| format!("Font {index:02}")).collect(),
            ),
            filter: String::new(),
            filter_cursor: 0,
            filter_anchor: 0,
            highlighted,
            first_visible,
        }
    }

    #[test]
    fn scrollbar_window_pulls_highlight_inside_it() {
        let mut state = dropdown(0, 0);
        state.scroll_to_first(14, 6, 20);
        assert_eq!(state.first_visible, 14);
        assert_eq!(state.highlighted, 14);

        let mut state = dropdown(10, 8);
        state.scroll_to_first(0, 6, 20);
        assert_eq!(state.first_visible, 0);
        assert_eq!(state.highlighted, 5);

        let mut state = dropdown(0, 0);
        state.scroll_to_first(99, 6, 20);
        assert_eq!(state.first_visible, 14);
        assert_eq!(state.highlighted, 14);

        let mut empty = dropdown(0, 0);
        empty.families = std::sync::Arc::new(Vec::new());
        empty.scroll_to_first(3, 6, 0);
        assert_eq!((empty.highlighted, empty.first_visible), (0, 0));
    }
}
