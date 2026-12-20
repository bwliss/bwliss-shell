// SPDX-License-Identifier: LicenseRef-Unknown
//! Native Wayland shell process: layer-shell bar, overlays, Configure System and IPC.

use std::collections::HashMap;
mod files;
use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bwliss_shell::apps::AppIndex;
use bwliss_shell::design::{effects, lerp_theme, reduced_motion_requested};
use bwliss_shell::dock::{DockAction, DockItem, DockService, DockUpdate, PinnedApp};
use bwliss_shell::icons::{IconAsset, IconCache};
use bwliss_shell::ipc::{Command, Server};
use bwliss_shell::launcher::{
    load_clipboard_default, load_emoji_default, ClipboardEntry, EmojiEntry, Launcher,
    LauncherAction, LauncherMode, LauncherRowMetrics, LauncherUsage, PowerAction,
};
use bwliss_shell::env_fonts;
use bwliss_shell::look::LookConfig;
use bwliss_shell::media_art::MediaArtResolver;
use bwliss_shell::motion::{MotionRole, Spring};
use bwliss_shell::notify::{
    Notification, NotificationHandle, NotificationPrefs, NotificationService,
    NotificationStoreSnapshot, NotifyEvent,
};
use bwliss_shell::preferences::Preferences;
use bwliss_shell::screenshot;
use bwliss_shell::status::{self, StatusService, SystemStatus};
use bwliss_shell::theme::{LogoColor, ThemePalette};
use bwliss_shell::tray::{
    ordered_tray_items, TrayEvent, TrayItem, TrayMenuEntry, TrayService, TraySnapshot,
};
use bwliss_shell::wallpaper::{self, SetMode, WallpaperJob, WallpaperService, WallpaperSnapshot};
use bwliss_shell::widgets::{
    self, SystemInfo, SystemSampler, WeatherInfo, WeatherKind, WidgetBoard, WidgetData, WidgetKind,
};
use bwliss_shell::workspaces::{
    query_keyboard_layout, select_workspaces, switch_keyboard_layout, DispatchOutcome,
    WorkspaceBar, WorkspaceService, WorkspaceUpdate,
};
use calloop::EventLoop;
use calloop_wayland_source::WaylandSource;
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::clock_dialog::{
    build_clock_dialog, clock_entrance_frame, ClockDialogState, ClockHit, ClockTab, ClockUi,
};
use crate::control_centre::{
    control_centre_layout, control_centre_scene_morph, describe_command,
    hit_control_centre_target, ripple_rect_for_target, run_control_centre_query,
    spawn_control_centre_command, AudioSink,
    AudioStream, AudioVolumeTarget, BluetoothDevice, ControlCentreAnim, ControlCentreCommand,
    ControlCentreHit, ControlCentreKey, ControlCentreLayout, ControlCentreModel,
    ControlCentreQuery, ControlCentreSlider, ControlCentreTarget, ControlCentreView, ControlTile,
    NetworkStats, PowerProfile, QuickAction, WeatherDay, WeatherHour, WeatherReport, WifiNetwork,
};
use crate::idle::{IdleAction, IdleCapabilities, IdleConfig, IdleState};
use crate::lockscreen::{
    build_lockscreen_ui, LockAction, LockKey, LockMedia, LockMediaAction, LockNotification,
    LockStatusChips, LockUser, LockWeather, LockscreenState, LockscreenTarget, PamAuth,
};
use crate::overview::{
    build_overview_ui, model_from_windows, DragOutcome, OverviewMonitor, OverviewOutcome,
    OverviewState, OverviewWindow,
};
use crate::session::{
    build_session_ui, command_for, pill_actions_from_csv, SessionAction, SessionEnv, SessionEvent,
    SessionHit, SessionKey, SessionMode, SessionState,
};
use crate::switcher::{
    build_switcher_ui, SwitcherEvent, SwitcherHit, SwitcherKey, SwitcherState, SwitcherWindow,
};
use crate::media_dialog::{
    full_bar_media_play_rect, hit_media_dialog, hit_media_dialog_extras, media_dialog_layout,
    media_dialog_scene_with_slide, MediaDialogAction,
    MediaDialogAnim, MediaDialogExtraAction,
    MediaDialogExtras, MediaDialogModel, MediaDialogPage,
};
use crate::notify_ui::{
    build_notifications_ui_animated, HitBox, LeavingPopup, NotificationsUi, NotifyHit, NotifyUiState,
};
use crate::osd::{
    osd_card_rect_for, osd_scene_with_state, osd_track_value_at, read_lock_leds,
    send_brightness_percent, OsdKind, OsdModel, OsdStatusTracker, OsdTiming, OsdVisualState,
};
use crate::polkit::{PolkitEvent, PolkitHandle, PolkitSnapshot};
use crate::polkit_ui::{
    build_polkit_ui, polkit_entrance_scene, polkit_shake_duration_ms, polkit_shake_offset,
    PolkitUi, PolkitUiHit,
};
#[cfg(test)]
use crate::render::paint::dock_layout_animated;
use crate::render::paint::{
    bar_hit_with_look, bar_input_rects_with_anim, bar_scene_animated_with_look,
    bar_surface_metrics, dock_hit, dock_input_rects, dock_layout_animated_rows,
    dock_scene_animated_rows_with_look, docked_launcher_offset, docked_launcher_scene,
    full_bar_layout, full_workspace_slot_count, launcher_hit_look, launcher_layout_look,
    launcher_list_viewport_height, launcher_scene_animated_with_look, settings_hit_scrolled,
    settings_rail_target_t,
    settings_scene_scrolled, BarAnim, BarAudio, BarBattery, BarBluetooth, BarClock, BarHit,
    BarMedia, BarModel, BarMotion, BarStatus, BarTrayItem, DockEntry, DockHit, DockLayout,
    DockModel, DockMotion, LauncherHit, LauncherModel, LauncherMotion, LauncherRow,
    Rect, SettingsHit, SettingsModel, SettingsMotion, SettingsPage,
    DOCK_EXCLUSIVE_ZONE, DOCK_SURFACE_HEIGHT, SETTINGS_DEFAULT_H, SETTINGS_DEFAULT_W,
    SETTINGS_MIN_H, SETTINGS_MIN_W,
};
use crate::render::{
    rgb as render_rgb, text_vcenter, FontFamily, MaterialRipple, RenderOutcome, Renderer, Scene,
    SurfaceTarget,
};
use crate::screenshot_view::{overlay_scene as screenshot_overlay_scene, shot_items_scene};
use crate::tray_ui::{
    build_tray_menu_card, build_tray_panel, TrayBox, TrayHit, TrayUi, TrayUiState,
};
use crate::widget_layer::{
    battery_from_status, has_visible_draws, load_cached_github_for_board, media_from_status,
    network_from_status, replace_if_changed, shortcuts_from_pinned, toggles_from_status,
    unix_now_secs, MediaAnimator, WidgetAdapter, WidgetPollState, WidgetWeatherStamp,
    WIDGET_LAYER_NAMESPACE,
};

mod app_helpers;
mod protocols;
mod state;
mod util;
// responsibility modules for the App impl
mod core;
mod capture;
mod launcher;
mod dock;
mod widget_ui;
mod settings;
mod bar;
mod tray;
mod notifications;
mod polkit;
mod media_dialog;
mod clock_dialog;
mod control_centre;
mod osd;
mod overlays;
mod session;
mod overview;
mod switcher;
mod lockscreen;
mod wallpaper_ui;

pub use app_helpers::*;
#[allow(unused_imports)]
pub use protocols::*;
pub use state::*;
pub use util::*;

/// Preference keys that feed the environment font payload.
const FONT_PREFERENCE_KEYS: &[&str] = &[
    "fontFamily",
    "envFontSync",
    "envAppFont",
    "envAppFontSize",
    "envDocumentFont",
    "envDocumentFontSize",
    "envMonoFont",
    "envMonoFontSize",
    "envApplyGtk",
    "envApplyQt",
];

/// Run envtool's font apply for the resolved settings through the
/// serialized latest-wins queue, as Lucid's single restarted `applyProc`
/// does: rapid saves coalesce and an older snapshot can never land
/// after a newer one. Does nothing without a HOME to write the GTK/Qt
/// files under.
fn spawn_env_font_apply(look: &LookConfig, extra: &serde_json::Map<String, serde_json::Value>) {
    let Some(home) = env_fonts::home_dir() else {
        return;
    };
    static QUEUE: std::sync::OnceLock<env_fonts::FontApplyQueue> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        env_fonts::FontApplyQueue::spawn(|job| {
            let _ = env_fonts::apply_font_settings_real(&job.settings, job.scopes, &job.home);
        })
    });
    queue.submit(
        env_fonts::resolved_settings(look, extra),
        env_fonts::scopes_for(look, extra),
        home,
    );
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let conn =
        Connection::connect_to_env().map_err(|err| format!("cannot connect to Wayland: {err}"))?;
    let (globals, event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no wlr-layer-shell support: {err}"))?;
    let xdg_shell = XdgShell::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no xdg-shell support: {err}"))?;
    let seat_state = SeatState::new(&globals, &qh);
    let output_state = OutputState::new(&globals, &qh);
    let registry_state = RegistryState::new(&globals);
    let activation = ActivationState::bind(&globals, &qh).ok();
    let session_lock_state = SessionLockState::new(&globals, &qh);

    let mut prefs_load_failed = false;
    let mut prefs = match Preferences::load() {
        Ok(prefs) => prefs,
        Err(err) => {
            eprintln!(
                "Bwliss: preferences unreadable ({err}); running with defaults and leaving the file untouched"
            );
            prefs_load_failed = true;
            Preferences::default()
        }
    };
    let ipc = Server::bind()?;
    let theme = ThemePalette::load();
    let mut look = LookConfig::load_with_extra(&prefs.extra);
    if !prefs_load_failed {
        if env_fonts::is_adopted(&prefs.extra) {
            // Lucid applies the adopted environment once on startup
            // (Env.apply after the probe); the font slice goes on a
            // thread, as envtool's apply is fire-and-forget there too.
            spawn_env_font_apply(&look, &prefs.extra);
        } else if env_fonts::adopt_fonts_in_prefs(&mut prefs, &look.font_family) {
            // First run (or a reset that cleared envAdopted): adopt the
            // machine's fonts into preferences and write nothing back
            // out, exactly as Env.adopt suppresses its own apply.
            match prefs.save() {
                Ok(()) => look = LookConfig::load_with_extra(&prefs.extra),
                Err(err) => {
                    eprintln!("Bwliss: could not save adopted environment fonts: {err}")
                }
            }
        }
    }
    let world_zones_init = look.clock_world_zones.clone();
    let weather = WeatherInfo::load_default();
    let initial_prefs_stamp = preferences_file_stamp();
    let workspaces = WorkspaceService::from_env();
    let wallpaper = WallpaperService::from_env();
    let wallpaper_snapshot = wallpaper.snapshot().clone();
    let dock = DockService::from_env();
    let status_service = StatusService::from_env();
    let (tray, tray_events) = TrayService::spawn();
    let notification_prefs = NotificationPrefs::from_preferences(&prefs);
    let (notifications, notify_events) = NotificationService::spawn_with_prefs(&notification_prefs);
    let initial_notify_snapshot = Arc::new(notifications.snapshot());
    let (polkit, polkit_events) = PolkitHandle::spawn();
    let initial_polkit_snapshot = polkit.snapshot();
    let media_art = MediaArtResolver::new(256);
    let icons = IconCache::new(vec![
        "MacTahoe-dark".to_owned(),
        "MacTahoe".to_owned(),
        "hicolor".to_owned(),
        "Adwaita".to_owned(),
    ]);

    let wl_surface = compositor_state.create_surface(&qh);
    let layer =
        layer_shell.create_layer_surface(&qh, wl_surface, Layer::Top, Some("bwliss-bar"), None);
    let initial_metrics = bar_surface_metrics(&look, prefs.compact_bar);
    let initial_height = initial_metrics.layer_height;
    let bar_bottom = look.bar.position == "bottom";
    layer.set_anchor(if bar_bottom {
        Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT
    } else {
        Anchor::TOP | Anchor::LEFT | Anchor::RIGHT
    });
    layer.set_size(0, initial_height as u32);
    if bar_bottom {
        layer.set_margin(0, 0, initial_metrics.top_margin as i32, 0);
    } else {
        layer.set_margin(initial_metrics.top_margin as i32, 0, 0, 0);
    }
    layer.set_exclusive_zone(initial_metrics.exclusive_zone as i32);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.commit();

    let mut renderer = Renderer::new().map_err(|err| err.to_string())?;
    renderer.set_font_family(&look.font_family);
    renderer.set_mono_family(&look.mono_font);
    renderer.set_type_scale(look.type_scale);
    let (display_handle, window_handle) = raw_handles(&conn, layer.wl_surface());
    let bar_surface = renderer
        .create_surface(display_handle, window_handle)
        .map_err(|err| err.to_string())?;
    renderer
        .ensure_adapter_for_surface(&bar_surface)
        .map_err(|err| err.to_string())?;
    let bar_target = renderer
        .create_target(bar_surface, true, 1, 1, 1.0)
        .map_err(|err| err.to_string())?;

    let now = Instant::now();
    let punched_theme = theme.with_accent_punch(look.accent_punch);
    let motion = MotionState::new(prefs.compact_bar, &punched_theme, reduced_motion_requested());
    let prefs_extra_for_capture = prefs.extra.clone();
    let idle_config = IdleConfig::load(&prefs.extra);
    let idle_caps = probe_idle_capabilities();
    let idle_now_ms = unix_millis_now();
    let mut app = App {
        registry_state,
        seat_state,
        output_state,
        compositor_state,
        _layer_shell: layer_shell,
        xdg_shell,
        qh,
        conn: conn.clone(),
        renderer,
        prefs,
        look,
        ipc,
        running: true,
        bar: BarState {
            layer,
            target: Some(bar_target),
            logical_w: 1280,
            logical_h: initial_height as u32,
            scale: 1.0,
            configured: false,
            hover: None,
            pressed: None,
            media_play_hover: false,
            media_play_pressed: false,
            revealed: true,
            hide_progress: 0.0,
            hide_from: 0.0,
            hide_to: 0.0,
            hide_elapsed: 0.0,
            hide_duration: 0.19,
            leave_at: None,
        },
        settings: None,
        activation,
        page: SettingsPage::General,
        seat: None,
        keyboard: None,
        pointer: None,
        dirty_bar: true,
        dirty_settings: false,
        motion,
        last_tick: now,
        clock: ClockState {
            time: "--:--".to_owned(),
            date: String::new(),
            clock: BarClock::default(),
            last_fetch: now.checked_sub(CLOCK_INTERVAL).unwrap_or(now),
        },
        weather,
        weather_checked: now,
        keyboard_layout: None,
        keyboard_layout_rx: None,
        keyboard_layout_checked: now.checked_sub(KEYBOARD_LAYOUT_INTERVAL).unwrap_or(now),
        settings_focus: false,
        shift_pressed: false,
        theme,
        theme_checked: now,
        prefs_checked: now,
        prefs_stamp: initial_prefs_stamp,
        user_display: {
            let (display, _, _) = user_card_info();
            display
        },
        user_subtitle: {
            let (_, subtitle, _) = user_card_info();
            subtitle
        },
        user_initials: {
            let (_, _, initials) = user_card_info();
            initials
        },
        user_avatar: load_user_avatar(),
        wallpaper,
        wallpaper_snapshot,
        wallpaper_checked: now,
        wallpaper_error: None,
        wallpaper_jobs: Vec::new(),
        status_service,
        status: SystemStatus::default(),
        status_log: None,
        tray,
        tray_events,
        tray_snapshot: Arc::new(TraySnapshot::default()),
        tray_generation: 0,
        tray_items: Vec::new(),
        tray_error: None,
        tray_surface: None,
        tray_panel_open: false,
        tray_menu_item: None,
        tray_anchor: None,
        tray_ui_state: TrayUiState::default(),
        tray_row_target: 0.0,
        tray_menu_slide_elapsed: 0.0,
        dirty_tray: false,
        tray_render_error: None,
        media_art,
        media_art_asset: None,
        workspaces,
        workspace_bar: WorkspaceBar::default(),
        workspace_log: None,
        bar_render_error: None,
        settings_render_error: None,
        launcher: None,
        launcher_state: Launcher::new(),
        launcher_apps: None,
        launcher_wallpapers_rx: None,
        launcher_clipboard_rx: None,
        launcher_emoji_rx: None,
        launcher_seen_mode: LauncherMode::Apps,
        launcher_power_armed_until: None,
        launcher_focus: false,
        dirty_launcher: false,
        launcher_render_error: None,
        dock,
        icons,
        dock_items: Vec::new(),
        dock_icons: HashMap::new(),
        dock_surface: None,
        dirty_dock: false,
        dock_visualiser_surface: None,
        dirty_dock_visualiser: false,
        dock_error_log: None,
        dock_snapshot_log: None,
        dock_legacy_logged: false,
        dock_render_error: None,
        dock_menu: None,
        dirty_dock_menu: false,
        dock_menu_error: None,
        notifications,
        notification_prefs,
        notify_events,
        notify_snapshot: initial_notify_snapshot,
        notify_surface: None,
        notifications_open: false,
        dirty_notifications: false,
        notify_error: None,
        notify_tick_checked: Instant::now(),
        notify_time_checked: Instant::now(),
        polkit,
        polkit_events,
        polkit_snapshot: initial_polkit_snapshot,
        polkit_typed: String::new(),
        polkit_secret_visible: false,
        polkit_details_open: false,
        polkit_focus: true,
        polkit_shake_at: None,
        polkit_opened_at: None,
        polkit_pressed: None,
        polkit_surface: None,
        dirty_polkit: false,
        polkit_error: None,
        space_pressed: false,
        window_events: start_window_poller(),
        kit_windows: Vec::new(),
        fullscreen_active: false,
        media_dialog: None,
        dirty_media_dialog: false,
        media_dialog_error: None,
        media_dialog_progress_at: now,
        control_centre: None,
        dirty_control_centre: false,
        control_centre_error: None,
        session_menu: None,
        dirty_session: false,
        session_error: None,
        overview_overlay: None,
        dirty_overview: false,
        overview_error: None,
        switcher_overlay: None,
        dirty_switcher: false,
        switcher_error: None,
        lockscreen: None,
        session_lock_state,
        protocol_lock: None,
        dirty_lockscreen: false,
        lockscreen_error: None,
        idle: IdleState::new(idle_config, idle_caps, idle_now_ms),
        idle_checked: now,
        idle_restore_brightness: None,
        control_sampler: SystemSampler::new(),
        control_system: SystemInfo::default(),
        control_system_at: now,
        clock_dialog: None,
        clock_state: ClockDialogState::new(
            widgets::DateTime::from_unix(
                unix_now_secs(),
                widgets::local_utc_offset_minutes(unix_now_secs()),
            ),
            &world_zones_init,
        ),
        dirty_clock_dialog: false,
        clock_dialog_error: None,
        osd: None,
        osd_tracker: OsdStatusTracker::default(),
        osd_locks_checked: now.checked_sub(Duration::from_millis(400)).unwrap_or(now),
        dirty_osd: false,
        osd_error: None,
        screenshot: None,
        shot_card: None,
        dirty_shot_card: false,
        launch_bounce: None,
        dirty_launch_bounce: false,
        last_pointer: None,
        screenshot_freeze: None,
        pending_screenshot_mode: None,
        dirty_screenshot: false,
        screenshot_error: None,
        screenshot_settings: screenshot::CaptureSettings::from_prefs_json(
            &serde_json::to_vec(&serde_json::Value::Object(prefs_extra_for_capture.clone()))
                .unwrap_or_default(),
        ),
        recording: screenshot::RecordingController::new(),
        recording_checked: now,
        pin_board: screenshot::PinBoard::load(
            &pin_state_path().unwrap_or_else(|| PathBuf::from("/nonexistent/bwliss-pins.json")),
        ),
        pin_state_path: pin_state_path(),
        pin_surface: None,
        dirty_pins: true,
        pin_drag: None,
        pin_error: None,
        brightness: None,
        brightness_checked: now.checked_sub(BRIGHTNESS_POLL_INTERVAL).unwrap_or(now),
        kbd_backlight: None,
        widgets: None,
        widget_surface: None,
        dirty_widgets: false,
        widgets_presented_logged: false,
        widget_render_error: None,
        ctrl_pressed: false,
        alt_pressed: false,
        workspace_wheel_accum: 0,
        workspace_wheel_at: None,
        launched_children: Vec::new(),
    };
    // The dock visualiser strip maps before the dock so the dock stacks
    // directly above it in the Top band (Kit layer glass then frosts the
    // bars behind the dock panel).
    if app.look.dock.visualiser.enabled {
        if let Err(err) = app.create_dock_visualiser_surface() {
            eprintln!("Bwliss: could not create dock visualiser surface: {err}");
        }
    }
    if app.look.dock.enabled {
        if let Err(err) = app.create_dock_surface() {
            eprintln!("Bwliss: could not create dock surface: {err}");
        }
    }
    if let Err(err) = app.precreate_osd_surface() {
        eprintln!("Bwliss: could not pre-create OSD surface: {err}");
    }
    app.init_widgets();

    if let Ok(path) = std::env::var("WAYLAND_DISPLAY") {
        eprintln!("Bwliss: Wayland display {path}");
    }
    eprintln!("Bwliss: IPC socket {}", app.ipc.path().display());
    eprintln!(
        "Bwliss: status polling started ({}s cadence; unknown until first snapshot)",
        status::DEFAULT_POLL_INTERVAL.as_secs()
    );
    if app.wallpaper_snapshot.current.is_some() {
        eprintln!(
            "Bwliss: wallpaper from Lucid cache: {}",
            wallpaper_label(&app.wallpaper_snapshot)
        );
    }

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    WaylandSource::new(conn, event_queue).insert(handle)?;

    while app.running {
        let timeout = tick_delay(
            app.motion.is_animating()
                || app.dirty_bar
                || app.dirty_settings
                || app.dirty_launcher
                || app.dirty_dock
                || app.dirty_dock_visualiser
                || app
                    .dock_visualiser_surface
                    .as_ref()
                    .is_some_and(|strip| strip.animating())
                || app.dirty_dock_menu
                || app.dirty_widgets
                || app.widgets.as_ref().is_some_and(|widgets| {
                    widgets.animator.is_animating()
                        || widgets.adapter.input.animating()
                        || widgets.adapter.calendar.animating()
                })
                || app.dirty_notifications
                || app.dirty_tray
                || app.dirty_media_dialog
                || app
                    .media_dialog
                    .as_ref()
                    .is_some_and(|dialog| {
                dialog.anim.is_animating()
                    || (dialog.page_pos - dialog.page.index() as f32).abs() > 0.001
            })
                || app.dirty_control_centre
                || app.dirty_session
                || app.dirty_overview
                || app.dirty_switcher
                || app.dirty_lockscreen
                || app.dirty_clock_dialog
                || app.clock_dialog.is_some() && app.clock_state.is_animating()
                || app.dirty_osd
                || app.osd.as_ref().is_some_and(|osd| osd.active)
                || app.dirty_screenshot
                || app.dirty_shot_card
                || app.shot_card.is_some()
                || app.dirty_launch_bounce
                || app.launch_bounce.is_some()
                || app.dirty_pins
                || app.recording.state.active()
                || app
                    .screenshot
                    .as_ref()
                    .is_some_and(|surface| surface.state.countdown_remaining.is_some())
                || app.dirty_polkit
                || app.screenshot_freeze.is_some(),
        );
        if let Err(err) = event_loop.dispatch(Some(timeout), &mut app) {
            eprintln!("Bwliss: event loop stopped: {err}");
            break;
        }
        app.tick();
    }
    Ok(())
}

pub struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor_state: CompositorState,
    _layer_shell: LayerShell,
    xdg_shell: XdgShell,
    qh: QueueHandle<App>,
    conn: Connection,
    renderer: Renderer,
    prefs: Preferences,
    look: LookConfig,
    ipc: Server,
    running: bool,
    bar: BarState,
    settings: Option<SettingsState>,
    activation: Option<ActivationState>,
    page: SettingsPage,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    dirty_bar: bool,
    dirty_settings: bool,
    motion: MotionState,
    last_tick: Instant,
    clock: ClockState,
    settings_focus: bool,
    shift_pressed: bool,
    theme: ThemePalette,
    theme_checked: Instant,
    prefs_checked: Instant,
    prefs_stamp: Option<FileStamp>,
    wallpaper: WallpaperService,
    wallpaper_snapshot: WallpaperSnapshot,
    wallpaper_checked: Instant,
    wallpaper_error: Option<String>,
    wallpaper_jobs: Vec<Box<dyn WallpaperJob>>,
    status_service: StatusService,
    status: SystemStatus,
    status_log: Option<String>,
    tray: TrayService,
    tray_events: Receiver<TrayEvent>,
    tray_snapshot: Arc<TraySnapshot>,
    tray_generation: u64,
    tray_items: Vec<BarTrayItem>,
    tray_error: Option<String>,
    tray_surface: Option<TraySurface>,
    tray_panel_open: bool,
    tray_menu_item: Option<String>,
    tray_anchor: Option<TrayBox>,
    tray_ui_state: TrayUiState,
    tray_row_target: f32,
    tray_menu_slide_elapsed: f32,
    dirty_tray: bool,
    tray_render_error: Option<String>,
    media_art: MediaArtResolver,
    media_art_asset: Option<Arc<IconAsset>>,
    weather: Option<WeatherInfo>,
    weather_checked: Instant,
    keyboard_layout: Option<String>,
    keyboard_layout_rx: Option<Receiver<Option<String>>>,
    keyboard_layout_checked: Instant,
    workspaces: WorkspaceService,
    workspace_bar: WorkspaceBar,
    workspace_log: Option<String>,
    bar_render_error: Option<String>,
    settings_render_error: Option<String>,
    launcher: Option<LauncherSurface>,
    launcher_state: Launcher,
    launcher_apps: Option<Receiver<Result<AppIndex, String>>>,
    launcher_wallpapers_rx: Option<Receiver<Vec<PathBuf>>>,
    launcher_clipboard_rx: Option<Receiver<Result<Vec<ClipboardEntry>, String>>>,
    launcher_emoji_rx: Option<Receiver<Result<Vec<EmojiEntry>, String>>>,
    launcher_seen_mode: LauncherMode,
    launcher_power_armed_until: Option<Instant>,
    launcher_focus: bool,
    dirty_launcher: bool,
    launcher_render_error: Option<String>,
    dock: DockService,
    icons: IconCache,
    dock_items: Vec<DockItem>,
    dock_icons: HashMap<String, CachedDockIcon>,
    dock_surface: Option<DockSurface>,
    dirty_dock: bool,
    dock_visualiser_surface: Option<DockVisualiserSurface>,
    dirty_dock_visualiser: bool,
    dock_error_log: Option<String>,
    dock_snapshot_log: Option<String>,
    dock_legacy_logged: bool,
    dock_render_error: Option<String>,
    dock_menu: Option<DockMenuSurface>,
    dirty_dock_menu: bool,
    dock_menu_error: Option<String>,
    notifications: NotificationHandle,
    notification_prefs: NotificationPrefs,
    user_display: String,
    user_subtitle: String,
    user_initials: String,
    user_avatar: Option<std::sync::Arc<bwliss_shell::icons::IconAsset>>,
    notify_events: Receiver<NotifyEvent>,
    notify_snapshot: Arc<NotificationStoreSnapshot>,
    notify_surface: Option<NotificationSurface>,
    notifications_open: bool,
    dirty_notifications: bool,
    notify_error: Option<String>,
    notify_tick_checked: Instant,
    notify_time_checked: Instant,
    polkit: PolkitHandle,
    polkit_events: Receiver<PolkitEvent>,
    polkit_snapshot: PolkitSnapshot,
    polkit_typed: String,
    polkit_secret_visible: bool,
    polkit_details_open: bool,
    polkit_focus: bool,
    polkit_shake_at: Option<Instant>,
    polkit_opened_at: Option<Instant>,
    polkit_pressed: Option<PolkitUiHit>,
    polkit_surface: Option<PolkitSurface>,
    dirty_polkit: bool,
    polkit_error: Option<String>,
    space_pressed: bool,
    window_events: Option<Receiver<Vec<bwliss_shell::kit::KitClient>>>,
    kit_windows: Vec<bwliss_shell::kit::KitClient>,
    fullscreen_active: bool,
    media_dialog: Option<MediaDialogSurface>,
    dirty_media_dialog: bool,
    media_dialog_error: Option<String>,
    media_dialog_progress_at: Instant,
    control_centre: Option<ControlCentreSurface>,
    dirty_control_centre: bool,
    control_centre_error: Option<String>,
    session_menu: Option<SessionOverlay>,
    dirty_session: bool,
    session_error: Option<String>,
    overview_overlay: Option<OverviewOverlay>,
    dirty_overview: bool,
    overview_error: Option<String>,
    switcher_overlay: Option<SwitcherOverlay>,
    dirty_switcher: bool,
    switcher_error: Option<String>,
    lockscreen: Option<LockscreenOverlay>,
    session_lock_state: SessionLockState,
    protocol_lock: Option<SessionLock>,
    dirty_lockscreen: bool,
    lockscreen_error: Option<String>,
    idle: IdleState,
    idle_checked: Instant,
    idle_restore_brightness: Option<u8>,
    control_sampler: SystemSampler,
    control_system: SystemInfo,
    control_system_at: Instant,
    clock_dialog: Option<ClockDialogSurface>,
    clock_state: ClockDialogState,
    dirty_clock_dialog: bool,
    clock_dialog_error: Option<String>,
    osd: Option<OsdSurface>,
    osd_tracker: OsdStatusTracker,
    osd_locks_checked: Instant,
    dirty_osd: bool,
    osd_error: Option<String>,
    screenshot: Option<ScreenshotSurface>,
    shot_card: Option<ShotCardSurface>,
    dirty_shot_card: bool,
    launch_bounce: Option<LaunchBounceState>,
    dirty_launch_bounce: bool,
    last_pointer: Option<(f32, f32)>,
    screenshot_freeze: Option<PendingScreenshot>,
    pending_screenshot_mode: Option<screenshot::OverlayMode>,
    dirty_screenshot: bool,
    screenshot_error: Option<String>,
    screenshot_settings: screenshot::CaptureSettings,
    recording: screenshot::RecordingController,
    #[allow(dead_code)]
    recording_checked: Instant,
    pin_board: screenshot::PinBoard,
    pin_state_path: Option<PathBuf>,
    pin_surface: Option<PinSurface>,
    dirty_pins: bool,
    pin_drag: Option<(u64, (f32, f32))>,
    pin_error: Option<String>,
    brightness: Option<u8>,
    brightness_checked: Instant,
    kbd_backlight: Option<crate::osd::KbdBacklight>,
    widgets: Option<WidgetRuntime>,
    widget_surface: Option<WidgetSurface>,
    dirty_widgets: bool,
    widgets_presented_logged: bool,
    widget_render_error: Option<String>,
    ctrl_pressed: bool,
    alt_pressed: bool,
    workspace_wheel_accum: i32,
    workspace_wheel_at: Option<Instant>,
    launched_children: Vec<Child>,
}


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Bar,
    Settings,
    Launcher,
    Dock,
    DockVisualiser,
    DockMenu,
    Notifications,
    Tray,
    MediaDialog,
    ClockDialog,
    ControlCentre,
    Session,
    Overview,
    Switcher,
    Lockscreen,
    Osd,
    Polkit,
    Screenshot,
    ShotCard,
    Pins,
    Widgets,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::status::{
        AudioStatus, BatteryStatus, BluetoothStatus, MediaStatus, NetworkKind, NetworkStatus,
        PlaybackState,
    };

    #[test]
    fn lock_weather_kind_follows_shared_mapping() {
        let kind_for = |code: u16, is_day: bool| {
            let info = WeatherInfo::parse_cache(
                format!(r#"{{"tempC":8,"code":{code},"isDay":{is_day}}}"#).as_bytes(),
            )
            .unwrap();
            lock_weather_from_info(&info).kind
        };
        assert_eq!(kind_for(0, true), "clear");
        assert_eq!(kind_for(1, false), "partly");
        assert_eq!(kind_for(3, false), "partly");
        assert_eq!(kind_for(45, true), "fog");
        assert_eq!(kind_for(53, true), "rain");
        assert_eq!(kind_for(75, true), "snow");
        assert_eq!(kind_for(96, true), "storm");
        assert_eq!(kind_for(100, true), "cloud");
        // Descriptions use the same Lucid threshold bands.
        let desc_for = |code: u16| {
            let info = WeatherInfo::parse_cache(
                format!(r#"{{"tempC":8,"code":{code},"isDay":true}}"#).as_bytes(),
            )
            .unwrap();
            lock_weather_from_info(&info).description
        };
        assert_eq!(desc_for(3), "Overcast");
        assert_eq!(desc_for(49), "Drizzle");
        assert_eq!(desc_for(87), "Thunderstorm");
        assert_eq!(desc_for(100), "Cloudy");
    }

    fn sample_status() -> SystemStatus {
        SystemStatus {
            audio: Some(AudioStatus {
                volume_percent: 20,
                muted: false,
            }),
            network: Some(NetworkStatus {
                connected: true,
                label: "Home".to_owned(),
                kind: NetworkKind::Wifi,
                signal: 75,
            }),
            mic: None,
            wifi_enabled: Some(true),
            bluetooth: Some(BluetoothStatus {
                powered: true,
                connected: 1,
            }),
            battery: Some(BatteryStatus {
                percent: 42,
                charging: false,
                present: true,
            }),
            media: Some(MediaStatus {
                player: "Spotify".to_owned(),
                status: PlaybackState::Playing,
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                art_url: None,
                position_ms: None,
                length_ms: None,
            }),
        }
    }

    #[test]
    fn wallpaper_label_uses_basename_and_handles_missing_selection() {
        let snapshot = WallpaperSnapshot {
            current: Some(PathBuf::from("/home/user/Pictures/Wallpapers/forest.png")),
            ..WallpaperSnapshot::default()
        };
        assert_eq!(wallpaper_label(&snapshot), "forest.png");
        assert_eq!(
            wallpaper_label(&WallpaperSnapshot::default()),
            "No wallpaper selected"
        );
    }

    #[test]
    fn wallpaper_candidate_walks_both_directions() {
        let candidates: Vec<PathBuf> = ["a.png", "b.png", "c.png"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(
            wallpaper_candidate(Some(Path::new("b.png")), &candidates, 1),
            Some(PathBuf::from("c.png"))
        );
        assert_eq!(
            wallpaper_candidate(Some(Path::new("b.png")), &candidates, -1),
            Some(PathBuf::from("a.png"))
        );
        assert_eq!(wallpaper_candidate(None, &[], 1), None);
        assert_eq!(wallpaper_candidate(None, &[], -1), None);
    }

    #[test]
    fn unavailable_script_message_is_compact_and_explicit() {
        assert!(wallpaper_script_unavailable_message(Path::new("")).contains("unavailable"));
        let message = wallpaper_script_unavailable_message(Path::new(
            "/home/user/.config/hypr/scripts/wallpaper/set-wallpaper.sh",
        ));
        assert!(message.contains("unavailable"));
        assert!(message.contains("set-wallpaper.sh"));
        assert!(!message.contains("/home/user"));
        assert!(message.len() <= 64);
    }

    #[test]
    fn snapshot_logging_only_reports_current_changes() {
        let first = WallpaperSnapshot {
            current: Some(PathBuf::from("/img/a.png")),
            theme: "matugen".to_owned(),
            ..WallpaperSnapshot::default()
        };
        let live_only = WallpaperSnapshot {
            live_video: Some(PathBuf::from("/vid/a.mp4")),
            ..first.clone()
        };
        assert_eq!(first.current, live_only.current);
        assert_ne!(first, live_only);
        let changed = WallpaperSnapshot {
            current: Some(PathBuf::from("/img/b.png")),
            ..first.clone()
        };
        assert_ne!(first.current, changed.current);
    }

    #[test]
    fn dock_energy_is_in_motion_scheduler_and_fades_anchored_on_leave() {
        let look = LookConfig::from_json(
            br#"{"uiScale":0.85,"cornerScale":1.25,"fontScale":1.05,"dockMagnify":true,"dockMagnifyScale":1.55,"dockMagnifyWidth":2.25,"dockHoverEffect":0.7,"dockIconSize":49,"dockSpacing":17,"dockRadius":13,"dockHideLauncher":true,"dockStyle":"notch"}"#,
            Some(br#"{"value":0.8}"#),
        );
        let theme = ThemePalette::default();
        let entries: Vec<DockEntry> = (0..5)
            .map(|index| DockEntry {
                key: format!("app-{index}"),
                name: format!("App {index}"),
                pinned: true,
                running: index == 0,
                focused: index == 0,
                icon: None,
            })
            .collect();
        let rest = dock_layout_animated(1280.0, DOCK_SURFACE_HEIGHT, &entries, &look, None, 0.0);
        let pointer_x = rest.slots[2].icon.cx();
        let mut model = DockModel {
            width: 1280.0,
            height: DOCK_SURFACE_HEIGHT,
            entries,
            hover: None,
            pressed: None,
            pointer_x: None,
        };
        let mut motion = MotionState::new(false, &theme, false);
        motion.sync_dock(&model, &look);
        assert!(!motion.is_animating());
        assert_eq!(tick_delay(motion.is_animating()), IDLE_TICK);

        model.hover = Some(0);
        model.pointer_x = Some(pointer_x);
        motion.sync_dock(&model, &look);
        assert!(motion.is_animating());
        assert_eq!(
            tick_delay(motion.is_animating()),
            ANIM_TICK,
            "magnification energy must schedule ~120Hz redraws"
        );
        let duration =
            look.ms(bwliss_shell::render::paint::DOCK_MAGNIFY_ENERGY_SECS * 1000.0) / 1000.0;
        assert!(motion.advance_dock(duration * 0.5));
        assert!((motion.dock_energy() - 0.5).abs() < 1e-4);
        motion.advance_dock(duration * 0.5);
        assert!((motion.dock_energy() - 1.0).abs() < 1e-4);
        let mut steps = 0;
        while motion.is_animating() && steps < 1200 {
            motion.advance_dock(1.0 / 120.0);
            steps += 1;
        }
        assert!(!motion.is_animating());
        assert_eq!(tick_delay(motion.is_animating()), IDLE_TICK);

        // Leaving keeps the last pointer coordinate as the fade anchor; the
        // energy tween keeps the animation scheduler awake until it settles.
        model.hover = None;
        motion.sync_dock(&model, &look);
        assert!(motion.is_animating());
        assert_eq!(motion.dock.pointer_x(), Some(pointer_x));
        motion.advance_dock(duration * 0.5);
        assert!((motion.dock_energy() - 0.5).abs() < 1e-4);
        motion.advance_dock(duration * 0.5);
        assert!(motion.dock_energy().abs() < 1e-4);
        assert!(!motion.dock.is_animating());

        // Reduced motion snaps the energy instead of scheduling frames.
        let mut reduced = MotionState::new(false, &theme, true);
        model.hover = Some(0);
        reduced.sync_dock(&model, &look);
        assert!((reduced.dock_energy() - 1.0).abs() < 1e-5);
        assert!(!reduced.is_animating());
        assert_eq!(tick_delay(reduced.is_animating()), IDLE_TICK);
    }

    #[test]
    fn scheduler_uses_120hz_while_animating_and_idle_cadence_when_settled() {
        assert_eq!(tick_delay(false), IDLE_TICK);
        assert_eq!(tick_delay(true), ANIM_TICK);
        assert!(ANIM_TICK <= Duration::from_millis(9));
        assert!(IDLE_TICK >= Duration::from_millis(33));
        assert!(IDLE_TICK > ANIM_TICK);

        let theme = ThemePalette::default();
        let mut motion = MotionState::new(false, &theme, false);
        let workspaces = WorkspaceBar::default();
        motion.sync_bar(&workspaces, None, None);
        motion.sync_settings(
            1180.0,
            800.0,
            SettingsPage::General,
            None,
            None,
            false,
            LogoColor::Accent,
            1.0,
            0.45,
        );
        assert!(!motion.is_animating());
        assert_eq!(
            tick_delay(motion.is_animating()),
            IDLE_TICK,
            "settled shell must return to the low idle cadence"
        );

        motion.sync_bar(&workspaces, Some(BarHit::Launcher), None);
        assert!(motion.is_animating());
        assert_eq!(tick_delay(motion.is_animating()), ANIM_TICK);
        for _ in 0..600 {
            if !motion.bar.is_animating() {
                break;
            }
            motion.advance_bar(1.0 / 120.0);
        }
        assert!(!motion.bar.is_animating());
        assert!(!motion.is_animating());

        // Compact switch springs settle on their animated targets.
        motion.sync_settings(
            1180.0,
            800.0,
            SettingsPage::General,
            None,
            None,
            true,
            LogoColor::Accent,
            1.0,
            0.45,
        );
        assert!(motion.settings.is_animating());
        assert_eq!(tick_delay(motion.is_animating()), ANIM_TICK);
        for _ in 0..600 {
            if !motion.settings.is_animating() {
                break;
            }
            motion.advance_settings(1.0 / 120.0);
        }
        assert!(!motion.settings.is_animating());
        let settled = motion.settings.snapshot();
        assert!(settled.switch_pos > 0.99 && settled.switch_pos < 1.01);
        assert!((settled.switch_color - 1.0).abs() < 1e-4);
        assert!(!motion.is_animating());
        assert_eq!(tick_delay(motion.is_animating()), IDLE_TICK);
    }

    #[test]
    fn launch_bounce_tokens_and_phase_match_lucid() {
        let tokens = bounce_tokens("org.example.My-App.desktop", "myapp", "My App");
        assert!(tokens.contains(&"org.example.my-app".to_owned()));
        assert!(tokens.contains(&"my-app".to_owned()));
        assert!(bounce_client_matches(&tokens, "org.example.My-App"));
        assert!(bounce_client_matches(&tokens, "myapp"));
        assert!(!bounce_client_matches(&tokens, "unrelated"));
        // Rest -> apex -> rest over one 500ms hop.
        let (rest_y, _) = bounce_phase_shape(0.0);
        let (apex_y, _) = bounce_phase_shape(0.5);
        let (end_y, _) = bounce_phase_shape(0.999);
        assert!((rest_y - 8.0).abs() < 0.01);
        assert!((apex_y + 16.0).abs() < 0.01);
        assert!((end_y - 8.0).abs() < 1.0);
        let (_, squeeze_at_quarter) = bounce_phase_shape(0.25);
        assert!((squeeze_at_quarter - 12.0).abs() < 0.01);
    }

    #[test]
    fn motion_state_theme_transition_interpolates_and_settles() {
        let theme = ThemePalette::default();
        let next = theme.overlay(&serde_json::json!({ "surface": "#405060" }));
        let mut motion = MotionState::new(false, &theme, false);
        motion.start_theme(next);
        assert!(motion.is_animating());
        motion.advance_theme(1.0 / 120.0);
        assert_ne!(*motion.theme(), theme);
        assert_ne!(*motion.theme(), next);
        let mut steps = 0;
        while motion.is_animating() && steps < 600 {
            motion.advance_theme(1.0 / 120.0);
            steps += 1;
        }
        assert!(!motion.is_animating());
        assert_eq!(*motion.theme(), next);
    }

    #[test]
    fn reduced_motion_snaps_to_targets_without_animation() {
        let theme = ThemePalette::default();
        let mut motion = MotionState::new(false, &theme, true);
        motion.sync_bar(
            &WorkspaceBar::default(),
            Some(BarHit::Launcher),
            Some(BarHit::Launcher),
        );
        assert!(!motion.is_animating());
        let bar = motion.bar.snapshot();
        assert_eq!(bar.launcher.layer, bwliss_shell::design::STATE_PRESSED);
        assert_eq!(bar.launcher.press, 1.0);
        motion.sync_settings(
            1180.0,
            800.0,
            SettingsPage::General,
            None,
            None,
            true,
            LogoColor::Accent,
            0.0,
            0.45,
        );
        assert!(!motion.is_animating());
        assert_eq!(motion.settings.snapshot().switch_pos, 1.0);
        assert_eq!(motion.settings.snapshot().rail_t, 0.0);
        motion.start_settings_enter(1.0);
        assert!(!motion.is_animating());
        let settings = motion.settings.snapshot();
        assert_eq!(settings.page_alpha, 1.0);
        assert_eq!(settings.page_offset, 0.0);
    }

    #[test]
    fn legacy_quickshell_pinned_entries_are_skipped_and_native_apps_preserved() {
        let pinned = vec![
            PinnedApp {
                id: "zen".to_owned(),
                app_id: "zen".to_owned(),
                name: "Zen".to_owned(),
                icon: "zen".to_owned(),
                command: vec!["zen-browser".to_owned()],
            },
            PinnedApp {
                id: "lucid.lumen".to_owned(),
                app_id: "lucid.lumen".to_owned(),
                name: "Lucid Lumen".to_owned(),
                icon: "lucid.lumen".to_owned(),
                command: vec!["/home/miles/.config/quickshell/lucidlumen/lumen".to_owned()],
            },
            PinnedApp {
                id: "discord".to_owned(),
                app_id: "discord".to_owned(),
                name: "Discord".to_owned(),
                icon: "discord".to_owned(),
                command: vec!["discord".to_owned()],
            },
            PinnedApp {
                id: "legacy.qs".to_owned(),
                app_id: "legacy.qs".to_owned(),
                name: "Legacy QS".to_owned(),
                icon: "legacy".to_owned(),
                command: vec!["quickshell".to_owned(), "-c".to_owned(), "dock".to_owned()],
            },
            PinnedApp {
                id: "ghostty".to_owned(),
                app_id: "com.mitchellh.ghostty".to_owned(),
                name: "Ghostty".to_owned(),
                icon: "com.mitchellh.ghostty".to_owned(),
                command: vec!["ghostty".to_owned()],
            },
            PinnedApp {
                id: "zed".to_owned(),
                app_id: "dev.zed.Zed".to_owned(),
                name: "Zed".to_owned(),
                icon: "zed".to_owned(),
                command: vec!["zeditor".to_owned()],
            },
        ];
        let items = bwliss_shell::dock::build_dock_items(&pinned, &[]);
        let kept: Vec<String> = items
            .iter()
            .filter(|item| !is_legacy_dock_item(item, &pinned))
            .map(|item| item.key.clone())
            .collect();
        assert_eq!(kept, vec!["zen", "discord", "ghostty", "zed"]);
        assert!(is_legacy_command(&["lucid.lumen".to_owned()]));
        assert!(!is_legacy_command(&["zen-browser".to_owned()]));
        assert_eq!(
            dock_snapshot_summary(&items),
            "dock items: 6 total (6 pinned, 0 running-only)"
        );
    }

    #[test]
    fn dock_pointer_simulation_tracks_hover_press_and_left_click() {
        let mut state = DockPointerState::default();
        let enter = apply_dock_pointer(&mut state, DockPointerEvent::Pointer(Some(1)));
        assert!(enter.changed);
        assert_eq!(state.hover, Some(1));
        assert_eq!(state.pressed, None);
        let motion = apply_dock_pointer(&mut state, DockPointerEvent::Pointer(Some(1)));
        assert!(!motion.changed);

        let press = apply_dock_pointer(&mut state, DockPointerEvent::PressLeft(Some(1)));
        assert!(press.changed);
        assert_eq!(state.hover, Some(1));
        assert_eq!(state.pressed, Some(1));

        // Dragging across icons keeps the original press target.
        let drag = apply_dock_pointer(&mut state, DockPointerEvent::Pointer(Some(2)));
        assert!(drag.changed);
        assert_eq!(state.hover, Some(2));
        assert_eq!(state.pressed, Some(1));
        let mismatch = apply_dock_pointer(&mut state, DockPointerEvent::ReleaseLeft(Some(2)));
        assert!(mismatch.changed);
        assert_eq!(mismatch.activate, None);
        assert_eq!(state.hover, Some(2));
        assert_eq!(state.pressed, None);

        let press = apply_dock_pointer(&mut state, DockPointerEvent::PressLeft(Some(2)));
        assert!(press.changed);
        let release = apply_dock_pointer(&mut state, DockPointerEvent::ReleaseLeft(Some(2)));
        assert_eq!(release.activate, Some(2));
        assert!(release.changed);
        assert_eq!(state.hover, Some(2));
        assert_eq!(state.pressed, None);

        let leave = apply_dock_pointer(&mut state, DockPointerEvent::Leave);
        assert!(leave.changed);
        assert_eq!(state.hover, None);
        assert_eq!(state.pressed, None);
        let again = apply_dock_pointer(&mut state, DockPointerEvent::Leave);
        assert!(!again.changed);
    }

    #[test]
    fn status_snapshot_maps_to_display_states_and_graceful_unknowns() {
        let unknown = bar_status_from(&SystemStatus::default());
        assert_eq!(unknown, BarStatus::default());
        assert!(bar_media_from(&SystemStatus::default()).is_none());

        let snapshot = sample_status();
        let mapped = bar_status_from(&snapshot);
        assert_eq!(mapped.network_connected, Some(true));
        assert_eq!(mapped.network_signal, Some(75));
        assert_eq!(mapped.bluetooth, Some(BarBluetooth::Connected));
        assert_eq!(mapped.audio, Some(BarAudio::Low));
        assert_eq!(mapped.audio_percent, Some(20));
        assert_eq!(mapped.battery, Some(BarBattery::Medium));
        assert_eq!(mapped.battery_percent, Some(42));
        let media = bar_media_from(&snapshot).unwrap();
        assert_eq!(media.player, "Spotify");
        assert_eq!(media.status, PlaybackState::Playing);
        assert_eq!(media.title, "Song");
        assert_eq!(media.artist, "Artist");

        let mut variant = snapshot;
        variant.audio = Some(AudioStatus {
            volume_percent: 70,
            muted: true,
        });
        variant.bluetooth = Some(BluetoothStatus {
            powered: true,
            connected: 0,
        });
        variant.battery = Some(BatteryStatus {
            percent: 10,
            charging: true,
            present: true,
        });
        let mapped = bar_status_from(&variant);
        assert_eq!(mapped.audio, Some(BarAudio::Muted));
        assert_eq!(mapped.bluetooth, Some(BarBluetooth::On));
        assert_eq!(mapped.battery, Some(BarBattery::Charging));

        variant.audio = Some(AudioStatus {
            volume_percent: 50,
            muted: false,
        });
        variant.bluetooth = Some(BluetoothStatus {
            powered: false,
            connected: 2,
        });
        variant.battery = Some(BatteryStatus {
            percent: 100,
            charging: false,
            present: false,
        });
        let mapped = bar_status_from(&variant);
        assert_eq!(mapped.audio, Some(BarAudio::Normal));
        assert_eq!(mapped.bluetooth, Some(BarBluetooth::Off));
        assert_eq!(mapped.battery, None);

        for (percent, expected) in [
            (95, BarBattery::Full),
            (70, BarBattery::High),
            (30, BarBattery::Medium),
            (10, BarBattery::Low),
        ] {
            variant.battery = Some(BatteryStatus {
                percent,
                charging: false,
                present: true,
            });
            assert_eq!(bar_status_from(&variant).battery, Some(expected));
        }
        variant.network = Some(NetworkStatus {
            connected: false,
            label: String::new(),
            kind: NetworkKind::Other,
            signal: 0,
        });
        assert_eq!(bar_status_from(&variant).network_connected, Some(false));
    }

    #[test]
    fn status_log_summary_ignores_percent_steps_and_tracks_transitions() {
        let base = sample_status();
        let baseline = status_log_key(&base);
        assert!(baseline.contains("network=connected"));
        assert!(baseline.contains("audio=on"));
        assert!(baseline.contains("bluetooth=connected"));
        assert!(baseline.contains("battery=discharging"));
        assert!(baseline.contains("media=playing (Song · Artist)"));

        let mut volume = base.clone();
        volume.audio.as_mut().unwrap().volume_percent = 85;
        assert_eq!(
            status_log_key(&volume),
            baseline,
            "volume steps must not log"
        );
        let mut percent = base.clone();
        percent.battery.as_mut().unwrap().percent = 41;
        assert_eq!(
            status_log_key(&percent),
            baseline,
            "battery steps must not log"
        );

        let mut charging = base.clone();
        charging.battery.as_mut().unwrap().charging = true;
        assert_ne!(status_log_key(&charging), baseline);
        let mut muted = base.clone();
        muted.audio.as_mut().unwrap().muted = true;
        assert_ne!(status_log_key(&muted), baseline);
        let mut paused = base.clone();
        paused.media.as_mut().unwrap().status = PlaybackState::Paused;
        assert_ne!(status_log_key(&paused), baseline);
        let mut next_track = base.clone();
        next_track.media.as_mut().unwrap().title = "Next".to_owned();
        assert_ne!(status_log_key(&next_track), baseline);
        assert_ne!(status_log_key(&SystemStatus::default()), baseline);
    }

    #[test]
    fn clock_formatting_matches_live_full_bar_faces() {
        let look = LookConfig::from_json(
            br#"{"uiScale":0.85,"barStyle":"full","barHeight":36,"clockStyle":"stacked","clockDateFormat":"numeric","clock24h":false}"#,
            None,
        );
        let (time, date, clock) = format_clock_fields("15 09 05 2026 12 18 5", &look).unwrap();
        assert_eq!(time, "15:09");
        assert_eq!(date, "Fri 18 Dec");
        assert_eq!(clock.hour, "3");
        assert_eq!(clock.minute, "09");
        assert_eq!(clock.second, "05");
        assert_eq!(clock.ampm, "PM");
        assert!(clock.day.is_empty());
        assert_eq!(clock.date, "12/18/26");
        assert!(clock.second_odd);

        let midnight = format_clock_fields("00 07 00 2026 01 02 5", &look)
            .unwrap()
            .2;
        assert_eq!(midnight.hour, "12");
        assert_eq!(midnight.minute, "07");
        assert_eq!(midnight.ampm, "AM");
        assert!(!midnight.second_odd);
        assert_eq!(midnight.date, "1/2/26");

        let look_24 = LookConfig::from_json(
            br#"{"clockStyle":"inline","clockDateFormat":"long","clock24h":true,"clockShowSeconds":true}"#,
            None,
        );
        let (_, _, clock24) = format_clock_fields("15 09 05 2026 12 18 5", &look_24).unwrap();
        assert_eq!(clock24.hour, "15");
        assert_eq!(clock24.second, "05");
        assert_eq!(clock24.day, "Fri");
        assert_eq!(clock24.date, "18 Dec");
        assert!(format_clock_fields("bad", &look).is_none());
    }

    #[test]
    fn media_display_dirtiness_tracks_visible_fields_only() {
        let base = bar_media_from(&sample_status()).unwrap();
        let renamed = BarMedia {
            player: "VLC".to_owned(),
            ..base.clone()
        };
        assert!(!media_display_changed(Some(&base), Some(&renamed)));
        let retitled = BarMedia {
            title: "Other".to_owned(),
            ..base.clone()
        };
        assert!(media_display_changed(Some(&base), Some(&retitled)));
        let paused = BarMedia {
            status: PlaybackState::Paused,
            ..base.clone()
        };
        assert!(media_display_changed(Some(&base), Some(&paused)));
        assert!(media_display_changed(None, Some(&base)));
        assert!(media_display_changed(Some(&base), None));
        assert!(!media_display_changed(None, None));

        let blank = BarMedia {
            player: "A".to_owned(),
            title: String::new(),
            artist: String::new(),
            ..base
        };
        let blank_renamed = BarMedia {
            player: "B".to_owned(),
            ..blank.clone()
        };
        assert!(media_display_changed(Some(&blank), Some(&blank_renamed)));
    }

    #[test]
    fn screenshot_temp_paths_stay_bounded_and_under_runtime_or_temp_base() {
        let base = Path::new("/run/user/1000");
        let path = screenshot_temp_path_in(base, 123, 0xabcdef, 7);
        assert_eq!(path.parent(), Some(base));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("bwliss-screenshot-123-"));
        assert!(name.ends_with(".png"));
        assert!(name.len() <= 96);
        let copy = screenshot_copy_path(&path);
        assert_eq!(copy.parent(), Some(base));
        assert!(copy.to_string_lossy().ends_with(".copy.png"));
        assert_eq!(
            screenshot_temp_base_from(Some(OsStr::new("/run/user/1000")), Path::new("/tmp")),
            PathBuf::from("/run/user/1000")
        );
        assert_eq!(
            screenshot_temp_base_from(Some(OsStr::new("relative")), Path::new("/tmp")),
            PathBuf::from("/tmp")
        );
        assert_eq!(
            screenshot_temp_base_from(None, Path::new("/tmp")),
            PathBuf::from("/tmp")
        );
    }
}
