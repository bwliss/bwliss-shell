// SPDX-License-Identifier: MPL-2.0
//! Native Wayland shell process: layer-shell bar, overlays.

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
use bwliss_shell::env_fonts;
use bwliss_shell::icons::{IconAsset, IconCache};
use bwliss_shell::ipc::{Command, Server};
use bwliss_shell::kit::{GenieDone, GenieTarget};
use bwliss_shell::launcher::{
    load_clipboard_default, load_emoji_default, ClipboardEntry, EmojiEntry, Launcher,
    LauncherAction, LauncherMode, LauncherRowMetrics, LauncherUsage, PowerAction,
};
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
use calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction};
use calloop_wayland_source::WaylandSource;
use glint::widgets::FoldTween;
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState, Region},
    data_device_manager::{data_device::DataDevice, DataDeviceManagerState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgPositioner, XdgShell, XdgSurface as _,
        },
        WaylandSurface,
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, Proxy, QueueHandle,
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::ExtIdleNotificationV1,
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1;

use crate::clock_dialog::{
    build_clock_dialog, clock_entrance_frame, ClockDialogState, ClockHit, ClockTab, ClockUi,
};
use crate::control_centre::{
    control_centre_layout, control_centre_scene_morph, describe_command, hit_control_centre_target,
    ripple_rect_candidates, spawn_control_centre_command, AudioSink, AudioStream,
    AudioVolumeTarget, BluetoothDevice, ControlCentreAnim, ControlCentreCommand, ControlCentreHit,
    ControlCentreKey, ControlCentreLayout, ControlCentreModel, ControlCentreQuery,
    NightLightSchedule, ControlCentreSlider, ControlCentreTarget, ControlCentreView, ControlTile, NetworkStats,
    PowerProfile, QuickAction, WeatherDay, WeatherHour, WeatherReport, WifiNetwork,
};
use crate::idle::{IdleAction, IdleCapabilities, IdleConfig, IdleState};
use crate::lockscreen::{
    build_lockscreen_ui, LockAction, LockField, LockKey, LockMedia, LockMediaAction,
    LockNotification, LockStatusChips, LockUser, LockWeather, LockscreenState, LockscreenTarget,
    PamAuth,
};
use crate::media_dialog::{
    full_bar_media_play_rect, hit_media_dialog_extras, hit_media_dialog_with_controls,
    lyrics_scroll_target_for, media_dialog_layout, media_dialog_scene_with_slide,
    MediaDialogAction, MediaDialogAnim, MediaDialogExtraAction, MediaDialogExtras,
    MediaDialogModel, MediaDialogPage, MediaRippleHit, TrackSnapshot,
};
use crate::notify_ui::{
    build_notifications_ui_animated, HitBox, LeavingPopup, NotificationsUi, NotifyHit,
    NotifyUiState,
};
use crate::osd::{
    osd_card_rect_for, osd_scene_with_state, osd_track_value_at, read_lock_leds,
    send_brightness_percent, OsdKind, OsdModel, OsdStatusTracker, OsdTiming, OsdVisualState,
};
use crate::part::{self, Part};
use crate::overview::{
    build_overview_ui, model_from_windows, DragOutcome, OverviewHit,
    OverviewMonitor, OverviewOutcome, OverviewPictures, OverviewState, OverviewWindow,
};
use crate::polkit::{PolkitEvent, PolkitHandle, PolkitSnapshot};
use crate::polkit_ui::{
    build_polkit_ui_with_field, polkit_modal_scene, polkit_shake_duration_ms, polkit_shake_offset,
    PolkitUi, PolkitUiHit,
};
#[cfg(test)]
use crate::render::paint::dock_layout_animated;
use crate::render::paint::{
    bar_hit_with_look, bar_input_rects_with_anim, bar_scene_animated_with_look,
    bar_surface_metrics, dock_hit, dock_input_rects, dock_layout_animated_rows,
    dock_scene_animated_rows_with_look, dock_surface_height, docked_launcher_offset,
    anchored_launcher_scene, docked_launcher_scene, full_bar_layout, full_workspace_slot_count, launcher_animated_mode_tabs,
    launcher_hit_animated_look, launcher_layout_for_model, launcher_layout_look,
    launcher_list_viewport_height, launcher_scene_animated_with_look, settings_hit_scrolled,
    settings_rail_target_t, settings_scene_layers, BarAnim, BarAudio, BarBattery, BarBluetooth,
    BarClock, BarHit, BarMedia, BarModel, BarMotion, BarStatus, BarTip, BarTrayItem, DockAnim,
    DockEntry, DockHit, DockLayout, DockModel, DockMotion, DockTip, LauncherHit, LauncherModel,
    LauncherMotion, LauncherRow, Rect, SettingsHit, SettingsModel, SettingsMotion, SettingsPage,
    dock_exclusive_zone, DOCK_SURFACE_HEIGHT, SETTINGS_DEFAULT_H, SETTINGS_DEFAULT_W,
    SETTINGS_MIN_H, SETTINGS_MIN_W,
};
use crate::render::{text_vcenter, FontFamily, RenderOutcome, Renderer, Scene, SurfaceTarget};
use crate::screenshot_view::{overlay_scene as screenshot_overlay_scene, shot_items_scene};
use crate::session::{
    build_session_ui, command_for, pill_actions_from_csv, SessionAction, SessionEnv, SessionEvent,
    SessionHit, SessionKey, SessionMode, SessionState,
};
use crate::switcher::{
    build_switcher_ui, SwitcherEvent, SwitcherHit, SwitcherKey, SwitcherState, SwitcherWindow,
};
use crate::tray_ui::{
    build_tray_menu_card, build_tray_panel, TrayBox, TrayHit, TrayUi, TrayUiState,
};
use crate::widget_layer::{
    battery_from_status, has_visible_draws, load_cached_github_for_board, media_from_status,
    network_from_status, replace_if_changed, shortcuts_from_pinned, toggles_from_status,
    unix_now_secs, MediaAnimator, WeatherFetcher, WeatherLocation, WidgetAdapter, WidgetPollState,
    WidgetWeatherStamp, WIDGET_LAYER_NAMESPACE, WIDGET_SHEETS_LAYER_NAMESPACE,
};

mod anr;
pub(crate) mod app_helpers;
mod dock_preview;
mod export_protocol;
mod protocols;
mod state;
mod util;

mod bar;
mod capture;
mod clock_dialog;
mod control_centre;
mod core;
mod display;
mod outputs;
mod pacer;
mod dnd;
mod dock;
mod emoji;
mod launcher;
mod keybinds;
mod loading;
mod onboarding;
mod lockscreen;
mod media_dialog;
mod notifications;
mod osd;
mod overlays;
mod overview;
mod parts;
mod polkit;
mod session;
mod settings;
mod settings_modals;
mod settings_popup;
mod surface_edit;
mod switcher;
mod text_input;
mod tray;
mod wallpaper_ui;
mod widget_ui;

pub use app_helpers::*;
pub use dock_preview::*;
#[allow(unused_imports)]
pub use protocols::*;
pub use state::*;
pub use util::*;

/// How long a power button waits for the second click.
const POWER_CONFIRM_TIME: Duration = Duration::from_secs(5);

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
    "envThemeMode",
];

fn spawn_env_font_apply(look: &LookConfig, extra: &serde_json::Map<String, serde_json::Value>) {
    if !part::owns(Part::Settings) {
        return;
    }
    let Some(home) = env_fonts::home_dir() else {
        return;
    };
    static QUEUE: std::sync::OnceLock<env_fonts::FontApplyQueue> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        env_fonts::FontApplyQueue::spawn(|job| {
            let _ = env_fonts::apply_font_settings_real(&job.settings, job.scopes, &job.home);
            let _ = env_fonts::apply_theme_settings_real(&job.theme, job.scopes, &job.home);
        })
    });
    queue.submit(
        env_fonts::resolved_settings(look, extra),
        env_fonts::resolved_theme_settings(extra, &home),
        env_fonts::scopes_for(look, extra),
        home,
    );
}

fn spawn_bwliss_file_portal_activation() {
    let _ = atomical::spawn_named("bwliss-portal-init", || {
        let Some(home) = env_fonts::home_dir() else {
            return;
        };
        let conf_path = home.join(".config/xdg-desktop-portal/portals.conf");
        let portal_path = home.join(".local/share/xdg-desktop-portal/portals/bwliss.portal");
        let already_active = std::fs::read_to_string(&conf_path)
            .is_ok_and(|c| c.contains("org.freedesktop.impl.portal.FileChooser=bwliss"))
            && std::fs::read_to_string(&portal_path).is_ok_and(|p| p.contains("UseIn=Kit;"));
        let exe = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("bwliss-files"))
            .filter(|p| p.is_file())
            .or_else(|| {
                let p = home.join(".local/bin/bwliss-files");
                p.is_file().then_some(p)
            })
            .unwrap_or_else(|| PathBuf::from("bwliss-files"));
        match std::process::Command::new(&exe).arg("--portal").output() {
            Ok(out) if out.status.success() => {
                if !already_active {
                    let _ = std::process::Command::new("systemctl")
                        .args(["--user", "restart", "xdg-desktop-portal"])
                        .status();
                }
                atomical::log_prod!(
                    "portal: forced bwliss-files as runtime FileChooser backend"
                );
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                atomical::log_error!(
                    "portal: bwliss-files --portal exited {}: {}",
                    out.status,
                    stderr.trim()
                );
            }
            Err(err) => {
                atomical::log_error!("portal: could not run {}: {err}", exe.display());
            }
        }
    });
}

static EMBEDDED_EXIT: AtomicBool = AtomicBool::new(false);

pub(crate) fn request_exit() {
    EMBEDDED_EXIT.store(true, Ordering::Release);
}

pub fn run_with_onboarding(force_onboarding: bool) -> Result<(), Box<dyn Error>> {
    run_with_shared_vulkan(force_onboarding, None)
}

pub fn run_with_shared_vulkan(
    force_onboarding: bool,
    shared_vk: Option<&glint::shared_vk::SharedVulkanDesc>,
) -> Result<(), Box<dyn Error>> {
    EMBEDDED_EXIT.store(false, Ordering::Release);
    let conn =
        Connection::connect_to_env().map_err(|err| format!("cannot connect to Wayland: {err}"))?;
    let (globals, mut event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no wlr-layer-shell support: {err}"))?;
    let xdg_shell = XdgShell::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no xdg-shell support: {err}"))?;
    let seat_state = SeatState::new(&globals, &qh);
    let data_device_manager = DataDeviceManagerState::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no wl_data_device_manager: {err}"))?;
    let output_state = OutputState::new(&globals, &qh);
    let registry_state = RegistryState::new(&globals);
    let activation = ActivationState::bind(&globals, &qh).ok();
    let session_lock_state = SessionLockState::new(&globals, &qh);
    let shm = Shm::bind(&globals, &qh)
        .map_err(|err| format!("compositor has no wl_shm support: {err}"))?;
    let export_manager: Option<
        export_protocol::export_gen::hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1,
    > = globals
        .bind(&qh, 1..=2, ExportManagerData)
        .ok();
    let kit_export_manager: Option<
        export_protocol::kit_export_gen::kit_window_export_manager_v1::KitWindowExportManagerV1,
    > = globals.bind(&qh, 1..=1, KitExportManagerData).ok();
    let wlr_manager: Option<zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1> =
        globals.bind(&qh, 1..=3, ForeignToplevelManagerData).ok();

    let fractional_mgr: Option<WpFractionalScaleManagerV1> =
        globals.bind(&qh, 1..=1, ()).ok();
    let viewporter: Option<WpViewporter> = globals.bind(&qh, 1..=1, ()).ok();
    let idle_notifier: Option<ExtIdleNotifierV1> = globals.bind(&qh, 1..=1, ()).ok();
    let outputs = outputs::OutputControl::bind(&globals, &qh);
    let shortcuts_inhibit_manager: Option<ZwpKeyboardShortcutsInhibitManagerV1> =
        globals.bind(&qh, 1..=1, ()).ok();
    let cursor_shape_manager: Option<
        wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    > = globals.bind(&qh, 1..=2, ()).ok();
    let idle_epoch = Arc::new(atomical::IdleEpoch::new(atomical::monotonic_now_ns()));
    let atomical_reader = lockscreen::open_atomical_reader();
    let atomical_initial_snap = atomical_reader
        .as_ref()
        .map(|r| r.read())
        .filter(|s| s.is_compositor_alive());
    let atomical_shm_live = atomical_initial_snap.is_some();
    let atomical_last_osd_seq = atomical_initial_snap.as_ref().map_or(0, |s| s.osd_event_seq);
    let atomical_last_genie_seq = atomical_initial_snap.as_ref().map_or(0, |s| s.genie_done_seq);
    let atomical_last_compositor_pid = atomical_initial_snap.as_ref().map_or(0, |s| s.compositor_pid);
    let atomical_ctl = lockscreen::open_atomical_ctl();
    let atomical_pool = atomical::WorkerPool::new(atomical::WorkerPoolConfig {
        name: "bwliss-pool".to_owned(),
        threads: 2,
        max_queue: 64,
    });
    let idle_qh = qh.clone();

    let mut prefs_load_failed = false;
    let mut prefs = match Preferences::load() {
        Ok(prefs) => prefs,
        Err(err) => {
            atomical::log_prod!(
                "Bwliss: preferences unreadable ({err}); running with defaults and leaving the file untouched"
            );
            prefs_load_failed = true;
            Preferences::default()
        }
    };
    let ipc = part::bind_ipc()?;
    if part::owns(Part::Settings) {
        spawn_bwliss_file_portal_activation();
    }
    let theme = ThemePalette::load();
    if !prefs_load_failed {
        if let Some(home) = env_fonts::home_dir() {

            configure_system::kit_apply::seed_live_defaults(&home, &mut prefs.extra);
        }
    }
    let mut look = LookConfig::load_with_extra(&prefs.extra);
    if !prefs_load_failed && part::owns(Part::Settings) {
        if std::env::var_os("BWLISS_PACKAGED_SESSION").is_some() || env_fonts::is_adopted(&prefs.extra) {

            spawn_env_font_apply(&look, &prefs.extra);
        } else if env_fonts::adopt_fonts_in_prefs(&mut prefs, &look.font_family) {

            match prefs.save() {
                Ok(()) => look = LookConfig::load_with_extra(&prefs.extra),
                Err(err) => {
                    atomical::log_error!("Bwliss: could not save adopted environment fonts: {err}")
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
    let (tray, tray_events) = if part::owns(Part::Bar) {
        TrayService::spawn()
    } else {
        TrayService::idle()
    };
    let notification_prefs = NotificationPrefs::from_preferences(&prefs);
    let (notifications, notify_events) = if part::owns(Part::Bar) {
        NotificationService::spawn_with_prefs(&notification_prefs)
    } else {
        NotificationService::idle(&notification_prefs)
    };
    let initial_notify_snapshot = Arc::new(notifications.snapshot());
    let (polkit, polkit_events) = if part::owns(Part::Overlays) {
        PolkitHandle::spawn()
    } else {
        PolkitHandle::idle()
    };
    let initial_polkit_snapshot = polkit.snapshot();
    let media_art = MediaArtResolver::new(640);
    let icons = IconCache::new(env_fonts::preferred_icon_themes(&prefs.extra));

    let pacer = pacer::Pacer::new(&compositor_state, &layer_shell, &qh);
    let wl_surface = compositor_state.create_surface(&qh);
    let layer =
        layer_shell.create_layer_surface(&qh, wl_surface, Layer::Top, Some("bwliss-bar"), None);

    let surface_frac: HashMap<wayland_client::backend::ObjectId, f64> = HashMap::new();
    let mut surface_viewports: HashMap<wayland_client::backend::ObjectId, WpViewport> = HashMap::new();
    if let Some(manager) = &fractional_mgr {
        let _ = manager.get_fractional_scale(
            layer.wl_surface(),
            &qh,
            layer.wl_surface().clone(),
        );
    }
    if let Some(viewporter) = &viewporter {
        surface_viewports.insert(
            layer.wl_surface().id(),
            viewporter.get_viewport(layer.wl_surface(), &qh, ()),
        );
    }
    let initial_metrics = bar_surface_metrics(&look);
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
    // Without this first commit the bar never appears.
    if part::owns(Part::Bar) {
        layer.commit();
    }

    let mut renderer = if let Some(desc) = shared_vk {
        match Renderer::new_with_shared_vulkan(desc) {
            Ok(renderer) => renderer,
            Err(err) => {
                atomical::log_warn_ii!(
                    "bwliss: shared Vulkan init failed ({err}); falling back to standalone context"
                );
                Renderer::new().map_err(|err| err.to_string())?
            }
        }
    } else {
        Renderer::new().map_err(|err| err.to_string())?
    };
    renderer.set_font_family(&look.font_family);
    glint::motion::set_active_style(look.animation_style());
    renderer.set_mono_family(&look.mono_font);
    renderer.set_type_scale(look.type_scale);
    renderer.set_image_supersample(
        prefs
            .extra
            .get("dockIconSupersample")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
    );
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
    let punched_theme = theme
        .with_accent_punch(look.accent_punch)
        .with_surface_tint_and_darkness(look.surface_tint, look.surface_darkness);
    let motion = MotionState::new(&punched_theme, reduced_motion_requested());
    let prefs_extra_for_capture = prefs.extra.clone();
    let idle_config = IdleConfig::load(&prefs.extra);
    let idle_caps = probe_idle_capabilities();
    let idle_now_ms = unix_millis_now();
    let initial_bar_enabled = look.bar.enabled;
    let mut app = App {
        fractional_mgr,
        viewporter,
        surface_frac,
        surface_viewports,
        viewport_applied: HashMap::new(),
        registry_state,
        seat_state,
        data_device_manager,
        data_device: None,
        dnd_preview: None,
        dnd_drop_rx: None,
        dnd_preview_rx: None,
        dnd_preview_loaded: false,
        dnd_pending_offer: None,
        output_state,
        compositor_state,
        shm,
        _layer_shell: layer_shell,
        xdg_shell,
        qh,
        conn: conn.clone(),
        renderer,
        prefs,
        corner_target: look.corner_scale,
        corner_reset_dt: false,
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
            tooltip: glint::widgets::TooltipTracker::new(),
            tip_motion: None,
            tip_app: None,
            drag_app: None,
            media_play_hover: false,
            media_play_pressed: false,
            media_prev_hover: false,
            media_prev_pressed: false,
            media_next_hover: false,
            media_next_pressed: false,
            media_position_at: now,
            media_frame_at: now,
            media_rotation: 0.0,
            revealed: false,
            hide_progress: 0.0,
            hide_from: 0.0,
            hide_to: 0.0,
            hide_elapsed: 0.0,
            hide_duration: 0.19,
            leave_at: None,
            enabled_spring: glint::motion::Spring::styled(
                f32::from(initial_bar_enabled),
                glint::motion::MotionRole::DefaultSpatial,
            ),
        },
        settings: None,
        settings_renderer: None,
        uses_shared_vk: shared_vk.is_some(),
        settings_popup: None,
        activation,
        page: SettingsPage::General,
        seat: None,
        keyboard: None,
        pointer: None,
        dirty_bar: true,
        dirty_settings: false,
        motion,
        last_tick: now,
        pacer,
        caret_blink: glint::widgets::CaretBlink::new(),
        clock: ClockState {
            time: "--:--".to_owned(),
            date: String::new(),
            clock: BarClock::default(),
            last_fetch: atomical::PeriodicTimer::every_ready(CLOCK_INTERVAL),
        },
        weather,
        weather_checked: atomical::PeriodicTimer::every(WEATHER_INTERVAL),
        weather_fetcher: WeatherFetcher::default(),
        lyrics_fetcher: status::LyricsFetcher::default(),
        lyrics_resolved: None,
        keyboard_layout: None,
        keyboard_layout_rx: None,
        keyboard_layout_checked: atomical::PeriodicTimer::every_ready(KEYBOARD_LAYOUT_INTERVAL),
        settings_focus: false,
        shift_pressed: false,
        theme,
        theme_checked: atomical::PeriodicTimer::every(WATCH_INTERVAL),
        prefs_checked: atomical::PeriodicTimer::every(WATCH_INTERVAL),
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
        wallpaper_checked: atomical::PeriodicTimer::every(WATCH_INTERVAL),
        wallpaper_error: None,
        wallpaper_jobs: Vec::new(),
        wallpaper_candidates: Vec::new(),
        wallpaper_thumbs: bwliss_shell::wallpaper::new_wallpaper_thumb_cache(),
        wallpaper_thumb_worker: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        wallpaper_thumb_seen: 0,
        status_service,
        eq_worker: if part::owns(Part::Bar) {
            status::equalizer::EqWorker::spawn()
        } else {
            status::equalizer::EqWorker::idle()
        },
        eq_state: status::equalizer::EqState::default(),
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
        media_accent_rgb: None,
        media_art_seen_url: None,
        media_art_seen_track: None,
        media_art_hold_until: now,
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
        launcher_clipboard_last_poll: Instant::now(),
        launcher_emoji_rx: None,
        net_prefetch_rx: None,
        net_prefetch_cache: HashMap::new(),
        bt_warmup_done: false,
        launcher_seen_mode: LauncherMode::Apps,
        launcher_power_armed_until: None,
        launcher_focus: false,
        launcher_text_drag: false,
        launcher_picker_drag: None,
        launcher_last_click: None,
        dirty_launcher: false,
        launcher_render_error: None,
        emoji_surface: None,
        emoji_state: bwliss_shell::emoji::EmojiPickerState::load_default(),
        dirty_emoji: false,
        emoji_render_error: None,
        dock,
        icons,
        dock_items: Vec::new(),
        dock_genie_targets: Vec::new(),
        dock_genie_published: Vec::new(),
        dock_genie_published_at: None,
        dock_restore_pending: None,
        dock_icons: HashMap::new(),
        dock_surface: None,
        surface_edit: surface_edit::SurfaceEdit::default(),
        dirty_dock: false,
        dock_visualiser_surface: None,
        dirty_dock_visualiser: false,
        dock_error_log: None,
        dock_snapshot_log: None,
        dock_running_order: Vec::new(),
        display: display::DisplayRuntime::default(),
        outputs,
        shortcuts_inhibit_manager,
        shortcuts_inhibitor: None,
        dock_legacy_logged: false,
        dock_render_error: None,
        dock_menu: None,
        dirty_dock_menu: false,
        dock_menu_error: None,
        dock_preview: DockPreviewRuntime::new(export_manager, kit_export_manager, wlr_manager),
        dirty_dock_preview: false,
        notifications,
        notification_prefs,
        notify_events,
        notify_snapshot: initial_notify_snapshot,
        notify_surface: None,
        notifications_open: false,
        dirty_notifications: false,
        notify_error: None,
        notify_tick_checked: atomical::PeriodicTimer::every(Duration::from_millis(100)),
        notify_time_checked: atomical::PeriodicTimer::every(Duration::from_secs(20)),
        notify_expiry_paused: false,
        polkit,
        polkit_events,
        polkit_snapshot: initial_polkit_snapshot,
        polkit_typed: String::new(),
        polkit_cursor: 0,
        polkit_anchor: 0,
        polkit_history: glint::text_input::TextEditHistory::default(),
        polkit_field: LockField::default(),
        polkit_secret_visible: false,
        polkit_details_open: FoldTween::new(false),
        polkit_focus: true,
        polkit_shake_at: None,
        polkit_progress: 0.0,
        polkit_closing: None,
        polkit_last_frame: None,
        polkit_pressed: None,
        polkit_surface: None,
        dirty_polkit: false,
        polkit_error: None,
        anr_surface: None,
        anr_state: crate::anr_ui::AnrState::default(),
        anr_last_seq: 0,
        dirty_anr: false,
        space_pressed: false,
        window_events: if atomical_shm_live {
            None
        } else {
            start_window_poller()
        },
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
        overview_moving: false,
        overview_error: None,
        overview_window_captures: HashMap::new(),
        overview_window_assets: HashMap::new(),
        overview_decodes: Vec::new(),
        overview_wallpaper: (None, None),
        overview_wallpaper_rx: None,
        overview_icons: HashMap::new(),
        overview_seen_windows: Vec::new(),
        overview_cells: HashMap::new(),
        overview_cells_rx: None,
        overview_last_prefetch_at: None,
        overview_prefetch_inflight: std::collections::HashSet::new(),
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
        idle_notifier,
        idle_notifications: Vec::new(),
        idle_notify_sig: None,
        idle_epoch,
        idle_qh,
        atomical_reader,
        atomical_ctl,
        atomical_pool,
        atomical_last_seq_version: u64::MAX,
        atomical_last_activity_ns: 0,
        atomical_last_client_rev: u64::MAX,
        atomical_last_workspace_rev: u64::MAX,
        atomical_last_osd_seq,
        atomical_last_genie_seq,
        atomical_last_compositor_pid,
        atomical_alive_checked: now,
        atomical_reopen_at: now,
        atomical_shm_live,
        cursor_shape_manager,
        cursor_shape_device: None,
        current_cursor_shape: None,
        last_pointer_serial: 0,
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
        osd_queue: std::collections::VecDeque::new(),
        osd_locks_checked: now.checked_sub(Duration::from_millis(400)).unwrap_or(now),
        dirty_osd: false,
        osd_error: None,
        loading: None,
        dirty_loading: false,
        loading_presented_once: false,
        pending_wallpaper_restore: None,
        bar_presented_once: false,
        bar_scene_cache: None,
        dock_scene_cache: None,
        screenshot: None,
        shot_card: None,
        dirty_shot_card: false,
        launch_bounce: None,
        dirty_launch_bounce: false,
        last_pointer: None,
        screenshot_freeze: None,
        pending_screenshot_mode: None,
        ocr_rx: None,
        pending_colour_pick: None,
        dirty_screenshot: false,
        screenshot_error: None,
        screenshot_settings: screenshot::CaptureSettings::from_prefs_json(
            &serde_json::to_vec(&serde_json::Value::Object(prefs_extra_for_capture.clone()))
                .unwrap_or_default(),
        ),
        recording: screenshot::RecordingController::new(),
        recording_checked: now,
        part_flag: false,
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
        widget_sheets_surface: None,
        dirty_widgets: false,
        widgets_presented_logged: false,
        widget_render_error: None,
        ctrl_pressed: false,
        alt_pressed: false,
        super_pressed: false,
        workspace_wheel_accum: 0,
        workspace_wheel_at: None,
        step_wheel_accum: 0.0,
        step_wheel_at: None,
        launcher_wheel_accum: 0.0,
        launched_children: Vec::new(),
        force_onboarding,
        onboarding_thumbs_rx: None,
        onboarding_palette_rx: None,
        onboarding_fix_rx: None,
        onboarding_folder_rx: None,
        onboarding_gen: 0,
    };
    if app.atomical_shm_live {
        app.workspaces.set_paused(true);
        app.dock.set_paused(true);
        app.poll_atomical_activity();
    }

    if part::owns(Part::Settings) {
        app.repair_keybinds();
    }
    if part::separate() {
        // Learn about the screens before creating anything on them.
        event_queue.roundtrip(&mut app)?;
    }
    let loading = part::owns(Part::Desktop)
        .then(|| app.create_full_overlay_surface("bwliss-loading"));
    match loading {
        None => {}
        Some(Ok(surface)) => {
            surface
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            surface.layer.wl_surface().set_input_region(None);
            surface.layer.commit();
            app.loading = Some(LoadingOverlay {
                surface,
                state: crate::loading::LoadingState::new(unix_millis_now()),
                black_presented: false,
                reveal_capture: None,
                reveal_window_rects: Vec::new(),
                reveal_blur: glint::render::RevealBlurConfig::default(),
                bake_started_at: None,
                reveal: None,
                reveal_from_wall: None,
                pending_lock_unlock: false,
                onboarding: None,
                onboarding_done: false,
            });
            app.dirty_loading = true;

            if event_queue.roundtrip(&mut app).is_ok() {
                app.render_loading();
            }
        }
        Some(Err(err)) => {
            atomical::log_error!("Bwliss: could not create loading surface: {err}");
        }
    }

    if app.look.dock.visualiser.enabled {
        if let Err(err) = app.create_dock_visualiser_surface() {
            atomical::log_error!("Bwliss: could not create dock visualiser surface: {err}");
        }
    }
    if app.look.dock.enabled {
        if let Err(err) = app.create_dock_surface(false) {
            atomical::log_error!("Bwliss: could not create dock surface: {err}");
        }
    }
    app.init_widgets();

    app.sync_dock_visualiser();

    app.apply_kit_preferences(false);

    app.spawn_app_discovery();

    if part::owns(Part::Launcher) {
        app.spawn_launcher_clipboard();
        app.spawn_launcher_wallpapers();
    }
    if part::owns(Part::Bar) {
        app.spawn_net_prefetch();
    }
    if part::separate() && part::owns(Part::Lock) && part::flag(part::LOCKED) {
        atomical::log_prod!("Bwliss: the lock screen stopped while locked; locking again");
        app.lock_session();
    }
    if part::separate() && part::owns(Part::Overlays) {
        part::set_flag(part::CAPTURING, false);
    }

    if let Ok(path) = std::env::var("WAYLAND_DISPLAY") {
        atomical::log_prod!("Bwliss: Wayland display {path}");
    }
    atomical::log_prod!("Bwliss: IPC socket {}", app.ipc.path().display());
    atomical::log_warn_i!(
        "Bwliss: status polling started ({}s cadence; unknown until first snapshot)",
        status::DEFAULT_POLL_INTERVAL.as_secs()
    );
    let wallpaper = app.wallpaper_snapshot.current.clone();
    if let Some(current) = wallpaper.filter(|_| part::owns(Part::Desktop)) {
        atomical::log_prod!(
            "Bwliss: wallpaper from Lucid cache: {}",
            wallpaper_label(&app.wallpaper_snapshot)
        );
        if app.loading.is_some() && !app.loading_presented_once {
            app.pending_wallpaper_restore = Some(current);
        } else {
            wallpaper::spawn_wallpaper_restore(current);
        }
    }

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    WaylandSource::new(conn, event_queue).insert(handle.clone())?;
    // Commands are read in `tick`; this only ends the wait as soon as one arrives.
    match app.ipc.try_clone_socket() {
        Ok(socket) => {
            let source = Generic::new(socket, Interest::READ, Mode::Edge);
            handle
                .insert_source(source, |_, _, _| Ok(PostAction::Continue))
                .map_err(|err| err.error)?;
        }
        Err(err) => atomical::log_warn_ii!("Bwliss: commands will be polled: {err}"),
    }

    while app.running && !EMBEDDED_EXIT.load(Ordering::Acquire) {
        let animating = app.motion.is_animating()
                || !app.bar.enabled_spring.is_settled()
                || app
                    .dock_surface
                    .as_ref()
                    .is_some_and(|dock| !dock.enabled_spring.is_settled())
                || app.surface_sheet_animating()
                || app.look.corner_scale != app.corner_target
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
                || app.dirty_dock_preview
                || app.dock_preview_animating()
                || app.dirty_widgets
                || app.widgets.as_ref().is_some_and(|widgets| {
                    widgets.animator.is_animating()
                        || widgets.adapter.input.animating()
                        || widgets.adapter.calendar.animating()
                })
                || app.dirty_notifications
                || app.dirty_tray
                || app.dirty_media_dialog
                || app.media_dialog.as_ref().is_some_and(|dialog| {
                    dialog.anim.is_animating() || dialog.page_slides.is_animating()
                })
                || app.dirty_control_centre
                || app.dirty_session
                || app.dirty_overview
                || app.overview_moving
                || !app.overview_decodes.is_empty()
                || app.overview_wallpaper_rx.is_some()
                || app.overview_cells_rx.is_some()
                || app.dirty_switcher
                || app.dirty_lockscreen
                || app.dirty_clock_dialog
                || app.clock_dialog.is_some() && app.clock_state.is_animating()
                || app.dirty_osd
                || app.loading.is_some()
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
                || app.dirty_anr
                || app.anr_state.animating()
                || app.screenshot_freeze.is_some();
        if let Err(err) = wait_for_next_tick(&mut event_loop, &mut app, animating) {
            atomical::log_error!("Bwliss: event loop stopped: {err}");
            break;
        }
        app.tick();
    }

    app.release_gpu_surfaces();
    Ok(())
}

/// Handle events until it is time to update the shell again: once per screen refresh while
/// something animates, otherwise as soon as something happens.
fn wait_for_next_tick(
    event_loop: &mut EventLoop<App>,
    app: &mut App,
    animating: bool,
) -> Result<(), Box<dyn Error>> {
    let qh = app.qh.clone();
    app.pacer.listen(&qh);
    if !animating {
        event_loop.dispatch(Some(tick_delay(false)), app)?;
        // A fast mouse sends far more events than the screen can show.
        while let Some(left) = MIN_TICK
            .checked_sub(app.last_tick.elapsed())
            .filter(|left| !left.is_zero())
        {
            event_loop.dispatch(Some(left), app)?;
        }
        return Ok(());
    }
    app.pacer.request_frame(&qh);
    event_loop.dispatch(Some(Duration::ZERO), app)?;
    while app.running && !EMBEDDED_EXIT.load(Ordering::Acquire) {
        let Some(left) = app.pacer.wait(app.last_tick) else {
            break;
        };
        event_loop.dispatch(Some(left), app)?;
    }
    // Asked for before drawing, so that the pace does not depend on how long drawing takes.
    app.pacer.request_frame(&qh);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::wayland) enum ColourPickTarget {
    SettingsColour,
    BarEdit,
}

pub struct App {

    fractional_mgr: Option<WpFractionalScaleManagerV1>,

    viewporter: Option<WpViewporter>,

    surface_frac: HashMap<wayland_client::backend::ObjectId, f64>,

    surface_viewports: HashMap<wayland_client::backend::ObjectId, WpViewport>,

    viewport_applied: HashMap<wayland_client::backend::ObjectId, (u32, u32)>,
    registry_state: RegistryState,
    seat_state: SeatState,
    data_device_manager: DataDeviceManagerState,
    data_device: Option<DataDevice>,
    dnd_preview: Option<(f32, f32)>,
    dnd_drop_rx: Option<(Receiver<String>, f32, f32, bool)>,
    dnd_preview_rx: Option<Receiver<Vec<PathBuf>>>,
    dnd_preview_loaded: bool,
    dnd_pending_offer: Option<smithay_client_toolkit::data_device_manager::data_offer::DragOffer>,
    output_state: OutputState,
    compositor_state: CompositorState,
    shm: Shm,
    _layer_shell: LayerShell,
    xdg_shell: XdgShell,
    qh: QueueHandle<App>,
    renderer: Renderer,
    settings_renderer: Option<Renderer>,
    uses_shared_vk: bool,
    prefs: Preferences,
    look: LookConfig,

    corner_target: f32,

    corner_reset_dt: bool,
    ipc: Server,
    running: bool,
    bar: BarState,
    settings: Option<SettingsState>,
    settings_popup: Option<SettingsPopupSurface>,
    activation: Option<ActivationState>,
    page: SettingsPage,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    dirty_bar: bool,
    dirty_settings: bool,
    motion: MotionState,
    last_tick: Instant,
    pacer: pacer::Pacer,
    caret_blink: glint::widgets::CaretBlink,
    clock: ClockState,
    settings_focus: bool,
    shift_pressed: bool,
    theme: ThemePalette,
    theme_checked: atomical::PeriodicTimer,
    prefs_checked: atomical::PeriodicTimer,
    prefs_stamp: Option<FileStamp>,
    wallpaper: WallpaperService,
    wallpaper_snapshot: WallpaperSnapshot,
    wallpaper_checked: atomical::PeriodicTimer,
    wallpaper_error: Option<String>,
    wallpaper_jobs: Vec<Box<dyn WallpaperJob>>,

    wallpaper_candidates: Vec<PathBuf>,
    wallpaper_thumbs: bwliss_shell::wallpaper::WallpaperThumbCache,
    wallpaper_thumb_worker: std::sync::Arc<std::sync::atomic::AtomicBool>,
    wallpaper_thumb_seen: usize,
    status_service: StatusService,
    eq_worker: status::equalizer::EqWorker,
    eq_state: status::equalizer::EqState,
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
    media_accent_rgb: Option<[u8; 3]>,
    media_art_seen_url: Option<String>,
    media_art_seen_track: Option<String>,
    media_art_hold_until: Instant,
    weather: Option<WeatherInfo>,
    weather_checked: atomical::PeriodicTimer,
    weather_fetcher: WeatherFetcher,

    lyrics_fetcher: status::LyricsFetcher,

    lyrics_resolved: Option<(String, Option<status::Lyrics>)>,
    keyboard_layout: Option<String>,
    keyboard_layout_rx: Option<Receiver<Option<String>>>,
    keyboard_layout_checked: atomical::PeriodicTimer,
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
    launcher_clipboard_last_poll: Instant,
    launcher_emoji_rx: Option<Receiver<Result<Vec<EmojiEntry>, String>>>,

    net_prefetch_rx: Option<Receiver<(ControlCentreQuery, Option<String>)>>,
    net_prefetch_cache: HashMap<ControlCentreQuery, (String, Instant)>,

    bt_warmup_done: bool,
    launcher_seen_mode: LauncherMode,
    launcher_power_armed_until: Option<Instant>,
    launcher_focus: bool,
    launcher_text_drag: bool,

    launcher_picker_drag: Option<(f32, bool, bool)>,
    launcher_last_click: Option<Instant>,
    dirty_launcher: bool,
    launcher_render_error: Option<String>,
    emoji_surface: Option<emoji::EmojiSurface>,
    emoji_state: bwliss_shell::emoji::EmojiPickerState,
    dirty_emoji: bool,
    emoji_render_error: Option<String>,
    dock: DockService,
    icons: IconCache,
    dock_items: Vec<DockItem>,

    dock_genie_targets: Vec<GenieTarget>,

    dock_genie_published: Vec<GenieTarget>,
    dock_genie_published_at: Option<Instant>,

    dock_restore_pending: Option<(u64, Instant)>,
    dock_icons: HashMap<String, CachedDockIcon>,
    dock_surface: Option<DockSurface>,
    surface_edit: surface_edit::SurfaceEdit,
    dirty_dock: bool,
    dock_visualiser_surface: Option<DockVisualiserSurface>,
    dirty_dock_visualiser: bool,
    dock_error_log: Option<String>,
    dock_snapshot_log: Option<String>,
    /// Dragged order of apps that are running but not pinned.
    dock_running_order: Vec<String>,
    display: display::DisplayRuntime,
    outputs: outputs::OutputControl,
    shortcuts_inhibit_manager: Option<ZwpKeyboardShortcutsInhibitManagerV1>,
    /// Held while Settings waits for a new shortcut.
    shortcuts_inhibitor: Option<ZwpKeyboardShortcutsInhibitorV1>,
    dock_legacy_logged: bool,
    dock_render_error: Option<String>,
    dock_menu: Option<DockMenuSurface>,
    dirty_dock_menu: bool,
    dock_menu_error: Option<String>,
    dock_preview: DockPreviewRuntime,
    dirty_dock_preview: bool,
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
    notify_tick_checked: atomical::PeriodicTimer,
    notify_time_checked: atomical::PeriodicTimer,
    notify_expiry_paused: bool,
    polkit: PolkitHandle,
    polkit_events: Receiver<PolkitEvent>,
    polkit_snapshot: PolkitSnapshot,
    polkit_typed: String,
    polkit_cursor: usize,
    polkit_anchor: usize,
    polkit_history: glint::text_input::TextEditHistory,
    polkit_field: LockField,
    polkit_secret_visible: bool,
    polkit_details_open: FoldTween,
    polkit_focus: bool,
    polkit_shake_at: Option<Instant>,
    polkit_progress: f32,
    polkit_closing: Option<PolkitSnapshot>,

    polkit_last_frame: Option<Instant>,
    polkit_pressed: Option<PolkitUiHit>,
    polkit_surface: Option<PolkitSurface>,
    dirty_polkit: bool,
    polkit_error: Option<String>,
    anr_surface: Option<FullOverlaySurface>,
    anr_state: crate::anr_ui::AnrState,
    anr_last_seq: u64,
    dirty_anr: bool,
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
    /// Whether something in the workspace panel is on its way somewhere.
    overview_moving: bool,
    overview_error: Option<String>,
    overview_window_captures: HashMap<u64, OverviewCapturedWindow>,
    overview_window_assets: HashMap<u64, Arc<IconAsset>>,
    overview_decodes: Vec<(u64, RevealWindowMeta, mpsc::Receiver<Result<IconAsset, String>>)>,
    overview_wallpaper: (Option<String>, Option<Arc<IconAsset>>),
    overview_wallpaper_rx: Option<mpsc::Receiver<Option<Arc<IconAsset>>>>,
    overview_icons: HashMap<u64, Arc<IconAsset>>,
    overview_seen_windows: Vec<bwliss_shell::kit::KitClient>,
    /// Where each window sits on its own workspace.
    overview_cells: HashMap<u64, [i32; 4]>,
    overview_cells_rx: Option<mpsc::Receiver<HashMap<u64, [i32; 4]>>>,
    overview_last_prefetch_at: Option<Instant>,
    overview_prefetch_inflight: std::collections::HashSet<u64>,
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
    idle_notifier: Option<ExtIdleNotifierV1>,
    idle_notifications: Vec<ExtIdleNotificationV1>,
    idle_notify_sig: Option<(bool, bool, bool, bool, bool, u32, u32, u32, u32)>,
    idle_epoch: Arc<atomical::IdleEpoch>,
    idle_qh: QueueHandle<App>,
    atomical_reader: Option<atomical::SharedStateReader>,
    atomical_ctl: Option<atomical::ControlChannel>,
    atomical_pool: atomical::WorkerPool,
    atomical_last_seq_version: u64,
    atomical_last_activity_ns: u64,
    atomical_last_client_rev: u64,
    atomical_last_workspace_rev: u64,
    atomical_last_osd_seq: u64,
    atomical_last_genie_seq: u64,
    atomical_last_compositor_pid: u32,
    atomical_alive_checked: Instant,
    atomical_reopen_at: Instant,
    atomical_shm_live: bool,
    cursor_shape_manager: Option<
        wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    >,
    cursor_shape_device: Option<
        wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    >,
    current_cursor_shape: Option<
        wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape,
    >,
    last_pointer_serial: u32,
    control_system: SystemInfo,
    control_system_at: Instant,
    clock_dialog: Option<ClockDialogSurface>,
    clock_state: ClockDialogState,
    dirty_clock_dialog: bool,
    clock_dialog_error: Option<String>,
    osd: Option<OsdSurface>,
    osd_tracker: OsdStatusTracker,
    osd_queue: std::collections::VecDeque<OsdModel>,
    osd_locks_checked: Instant,
    dirty_osd: bool,
    osd_error: Option<String>,
    loading: Option<LoadingOverlay>,
    dirty_loading: bool,
    loading_presented_once: bool,
    pending_wallpaper_restore: Option<PathBuf>,
    bar_presented_once: bool,

    bar_scene_cache: Option<Scene>,
    dock_scene_cache: Option<Scene>,
    screenshot: Option<ScreenshotSurface>,
    shot_card: Option<ShotCardSurface>,
    dirty_shot_card: bool,
    launch_bounce: Option<LaunchBounceState>,
    dirty_launch_bounce: bool,
    last_pointer: Option<(f32, f32)>,
    screenshot_freeze: Option<PendingScreenshot>,
    pending_screenshot_mode: Option<screenshot::OverlayMode>,
    ocr_rx: Option<mpsc::Receiver<screenshot::OcrResult>>,
    pending_colour_pick: Option<ColourPickTarget>,
    dirty_screenshot: bool,
    screenshot_error: Option<String>,
    screenshot_settings: screenshot::CaptureSettings,
    recording: screenshot::RecordingController,
    recording_checked: Instant,
    /// The flag this part last published, or last read from another part.
    part_flag: bool,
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
    widget_sheets_surface: Option<WidgetSurface>,
    dirty_widgets: bool,
    widgets_presented_logged: bool,
    widget_render_error: Option<String>,
    ctrl_pressed: bool,
    alt_pressed: bool,
    super_pressed: bool,
    workspace_wheel_accum: i32,
    workspace_wheel_at: Option<Instant>,

    step_wheel_accum: f32,
    step_wheel_at: Option<Instant>,

    launcher_wheel_accum: f32,
    launched_children: Vec<Child>,
    force_onboarding: bool,
    onboarding_thumbs_rx: Option<Receiver<(usize, Arc<IconAsset>)>>,
    onboarding_palette_rx: Option<Receiver<(u64, bwliss_shell::theme::ThemePalette)>>,
    onboarding_folder_rx: Option<Receiver<Option<String>>>,
    onboarding_fix_rx: Option<
        Receiver<(
            bwliss_shell::health::HealthFix,
            Result<String, String>,
            Vec<bwliss_shell::health::HealthCheck>,
            bool,
        )>,
    >,
    onboarding_gen: u64,

    conn: Connection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Bar,
    Settings,
    Launcher,
    Emoji,
    Dock,
    DockVisualiser,
    DockMenu,
    DockPreview,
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
    Anr,
    Screenshot,
    ShotCard,
    Pins,
    Widgets,
    WidgetsSheets,
    LaunchBounce,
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
                devices: Vec::new(),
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
                window_count: usize::from(index == 0),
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
            tip: None,
            pointer_x: None,
        };
        let mut motion = MotionState::new(&theme, false);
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

        model.hover = None;
        motion.sync_dock(&model, &look);
        assert!(motion.is_animating());
        assert_eq!(motion.dock.pointer_x(), Some(pointer_x));
        motion.advance_dock(duration * 0.5);
        assert!((motion.dock_energy() - 0.5).abs() < 1e-4);
        motion.advance_dock(duration * 0.5);
        assert!(motion.dock_energy().abs() < 1e-4);
        assert!(!motion.dock.is_animating());

        let mut reduced = MotionState::new(&theme, true);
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
        let mut motion = MotionState::new(&theme, false);
        let workspaces = WorkspaceBar::default();
        motion.sync_bar(&workspaces, None, None);
        motion.sync_settings(
            1180.0,
            800.0,
            SettingsPage::General,
            None,
            None,
            LogoColor::Accent,
            1.0,
            0.45,
            None,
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
    }

    #[test]
    fn launch_bounce_tokens_and_phase_match_lucid() {
        let tokens = bounce_tokens("org.example.My-App.desktop", "myapp", "My App");
        assert!(tokens.contains(&"org.example.my-app".to_owned()));
        assert!(tokens.contains(&"my-app".to_owned()));
        assert!(bounce_client_matches(&tokens, "org.example.My-App"));
        assert!(bounce_client_matches(&tokens, "myapp"));
        assert!(!bounce_client_matches(&tokens, "unrelated"));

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
        let mut motion = MotionState::new(&theme, false);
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
        let mut motion = MotionState::new(&theme, true);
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
            LogoColor::Accent,
            0.0,
            0.45,
            None,
        );
        assert!(!motion.is_animating());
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
            devices: Vec::new(),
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
            devices: Vec::new(),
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
