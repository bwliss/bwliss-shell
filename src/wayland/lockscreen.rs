// SPDX-License-Identifier: MPL-2.0
//! Session lock, lockscreen overlay and idle handling.

use super::*;

pub(super) fn expected_kit_pid() -> Option<u32> {
    let raw = std::env::var("KIT_INSTANCE_SIGNATURE").ok()?;
    let name = std::path::Path::new(&raw).file_name()?.to_str()?;
    name.strip_prefix("kit-")?.strip_suffix(".sock")?.parse().ok()
}

pub(super) fn open_atomical_reader() -> Option<atomical::SharedStateReader> {
    let expected = expected_kit_pid();
    let matches_compositor = |reader: &atomical::SharedStateReader| {
        let snap = reader.read();
        snap.is_compositor_alive() && expected.is_none_or(|pid| snap.compositor_pid == pid)
    };
    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        if let Some(reader) = atomical::SharedStateReader::open_for_display(&display) {
            if matches_compositor(&reader) {
                return Some(reader);
            }
        }
    }
    let reader = atomical::SharedStateReader::open_default()?;
    matches_compositor(&reader).then_some(reader)
}

pub(super) fn open_atomical_ctl() -> Option<atomical::ControlChannel> {
    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        let has_scoped = atomical::state_path_for(&display).is_some_and(|p| p.exists())
            || atomical::control_path_for(&display).is_some_and(|p| p.exists());
        if has_scoped {
            return atomical::ControlChannel::open_or_create_for_display(&display);
        }
    }
    atomical::ControlChannel::open_or_create_default()
}

fn load_lockscreen_avatar() -> Option<Arc<IconAsset>> {
    let mut username = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_default();
    let mut home = std::env::var("HOME").unwrap_or_default();
    if username.is_empty() || home.is_empty() {
        if let Ok(snap) = configure_system::users::snapshot() {
            if let Some(me) = snap.users.iter().find(|u| u.is_me) {
                if username.is_empty() {
                    username = me.name.clone();
                }
                if home.is_empty() {
                    home = me.home.clone();
                }
            }
        }
    }
    let path_str = configure_system::users::avatar_for(&username, &home)?;
    let path = Path::new(&path_str);
    let img = image::open(path).ok()?;
    let side = img.width().min(img.height());
    let cropped = if img.width() != img.height() {
        let ox = (img.width() - side) / 2;
        let oy = (img.height() - side) / 2;
        img.crop_imm(ox, oy, side, side)
    } else {
        img
    };
    let scaled = if side > 256 {
        cropped.resize_exact(256, 256, image::imageops::FilterType::Triangle)
    } else {
        cropped
    };
    let rgba = scaled.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mtime_ns = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Some(Arc::new(IconAsset {
        key: glint::icons::IconKey {
            path: path.to_path_buf(),
            size: w,
            mtime_ns,
            hash: 0xB715_A7A7,
        },
        width: w,
        height: h,
        pixels: Arc::from(rgba.into_raw()),
    }))
}

impl App {

    pub(super) fn current_wallpaper_path(&self) -> Option<String> {
        let raw = self
            .wallpaper_snapshot
            .current
            .as_ref()
            .or(self.wallpaper_snapshot.live_frame.as_ref())?;
        if raw.is_absolute() {
            return Some(raw.display().to_string());
        }
        let mut bases = vec![PathBuf::from(&self.look.wallpaper_folder)];
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            bases.push(home.join("Pictures/Wallpapers"));
            bases.push(home.join("Pictures/wallpapers"));
        }
        bases.push(self.wallpaper.cache().to_path_buf());
        for base in bases {
            let candidate = base.join(raw);
            if candidate.is_file() {
                return Some(candidate.display().to_string());
            }
        }
        Some(raw.display().to_string())
    }

    pub(super) fn populate_lockscreen_state(&mut self, state: &mut LockscreenState) {
        let show_media = bwliss_shell::prefs_schema::current_bool_with(
            &self.look,
            &self.prefs.extra,
            "lockMedia",
        )
        .unwrap_or(true);
        let show_notifications = bwliss_shell::prefs_schema::current_bool_with(
            &self.look,
            &self.prefs.extra,
            "lockNotifications",
        )
        .unwrap_or(true);
        state.blur_enabled = bwliss_shell::prefs_schema::current_bool_with(
            &self.look,
            &self.prefs.extra,
            "lockBlur",
        )
        .unwrap_or(true);
        state.deny_after = bwliss_shell::prefs_schema::current_number_with(
            &self.look,
            &self.prefs.extra,
            "lockDenyAfter",
        )
        .map(|value| value.round().clamp(1.0, 10.0) as u32)
        .unwrap_or(3);
        state.unlock_after_secs = bwliss_shell::prefs_schema::current_number_with(
            &self.look,
            &self.prefs.extra,
            "lockUnlockSeconds",
        )
        .map(|value| value.round().clamp(0.0, 3600.0) as u32)
        .unwrap_or(600);
        let media = if show_media {
            self.status.media.as_ref().map(|media| {
                let mut out = LockMedia::new(media.title.clone(), media.artist.clone());
                out.playing = media.status == status::PlaybackState::Playing;
                out.position_secs = media.position_ms.unwrap_or(0) as f32 / 1000.0;
                out.length_secs = media.length_ms.unwrap_or(0) as f32 / 1000.0;
                if self.pref_bool("lockMediaArt", true) {
                    out.art = self.media_art_asset.clone();
                }
                out
            })
        } else {
            None
        };
        let mut notifications: Vec<LockNotification> = if show_notifications {
            self.notify_snapshot
                .history
                .iter()
                .take(4)
                .map(|notification| {
                    let age_ms = unix_millis_now().saturating_sub(notification.timestamp_ms);
                    let time = if age_ms < 60_000 {
                        "now".to_owned()
                    } else {
                        format!("{}m", age_ms / 60_000)
                    };
                    LockNotification {
                        app: notification.app_name.clone(),
                        title: if self.pref_bool("lockNotificationPreviews", false) {
                            notification.summary.clone()
                        } else {
                            "New notification".to_owned()
                        },
                        body: if self.pref_bool("lockNotificationPreviews", false) {
                            notification.body.clone()
                        } else {
                            String::new()
                        },
                        time,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        if notifications.is_empty() {
            notifications.clear();
        }
        let wifi_hide_name = self
            .prefs
            .extra
            .get("wifiHideName")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let network = self.status.network.as_ref();
        let network_connected = network.is_some_and(|network| network.connected);
        let ethernet = network.is_some_and(|network| {
            network.connected && network.kind == status::NetworkKind::Ethernet
        });
        let network_label = lockscreen_network_label(network, wifi_hide_name);
        let chips = LockStatusChips {
            battery_percent: self
                .status
                .battery
                .as_ref()
                .filter(|battery| battery.present)
                .map(|battery| battery.percent),
            charging: self
                .status
                .battery
                .as_ref()
                .is_some_and(|battery| battery.present && battery.charging),
            network_label,
            network_up: network_connected,
            ethernet,
            bluetooth: self.status.bluetooth.as_ref().map(|bluetooth| {
                crate::lockscreen::LockBluetooth {
                    enabled: bluetooth.powered,
                    connected_names: Vec::new(),
                }
            }),
            dnd: self.notify_snapshot.dnd,
        };
        let weather = self.weather.as_ref().map(lock_weather_from_info);
        let wallpaper = self.current_wallpaper_path();
        let metric = self.look.units_is_metric();
        let _ = metric;
        state.media = media;
        state.notifications = notifications;
        state.show_notifications = show_notifications;
        state.status_chips = chips;
        state.weather = weather;
        state.wallpaper = wallpaper;
    }

    pub(super) fn lock_session(&mut self) {
        if self.hand_over(Command::Lock) {
            return;
        }
        if self
            .lockscreen
            .as_ref()
            .is_some_and(|screen| screen.state.locked)
        {
            return;
        }
        self.close_control_centre();
        self.close_launcher();
        self.close_session_menu();
        self.close_overview();
        self.close_switcher();
        self.destroy_screenshot_surface();
        if self.lockscreen.is_none() {
            let surface = match self.session_lock_state.lock(&self.qh) {
                Ok(lock) => {
                    self.protocol_lock = Some(lock);
                    let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
                    LockscreenSurface::Protocol(ProtocolLockSurface {
                        lock_surface: None,
                        target: None,
                        logical_w,
                        logical_h,
                        scale: 1.0,
                        configured: false,
                    })
                }
                Err(_) => match self.create_full_overlay_surface("bwliss-lock") {
                    Ok(surface) => LockscreenSurface::Layer(surface),
                    Err(err) => {
                        atomical::log_error!("Bwliss: could not create lock surface: {err}");
                        return;
                    }
                },
            };
            let mut state = LockscreenState::new(lock_user_from_env());
            state.clock_24h = self.look.bar.clock_24h;
            state.utc_offset_secs = local_utc_offset_secs();
            state.pam_service = std::env::var("BWLISS_PAM_SERVICE")
                .ok()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| crate::lockscreen::PAM_SERVICE_DEFAULT.to_owned());
            self.populate_lockscreen_state(&mut state);
            let now_ms = unix_millis_now();
            state.lock_now(now_ms);
            let pam_service = state.pam_service.clone();
            self.lockscreen = Some(LockscreenOverlay {
                surface,
                state,
                pam: PamAuth::detected_with_service(&pam_service),
                pressed: None,
                wallpaper_art: None,
                wallpaper_path: None,
                wallpaper_rx: None,
                avatar_art: load_lockscreen_avatar(),
            });
        } else if let Some(screen) = self.lockscreen.as_mut() {
            let now_ms = unix_millis_now();
            let user = lock_user_from_env();
            screen.state.user = user;
            screen.avatar_art = load_lockscreen_avatar();
            screen.state.clock_24h = self.look.bar.clock_24h;
            screen.state.utc_offset_secs = local_utc_offset_secs();
            screen.state.lock_now(now_ms);
        }
        let mut state = self.lockscreen.as_ref().map(|screen| screen.state.clone());
        if let Some(state) = state.as_mut() {
            self.populate_lockscreen_state(state);
        }
        if let (Some(screen), Some(state)) = (self.lockscreen.as_mut(), state) {
            screen.state = state;
        }
        self.idle.set_locked(true);
        self.dirty_lockscreen = true;
        atomical::log_prod!("Bwliss: lockscreen locked");
    }

    pub(super) fn destroy_lockscreen(&mut self) {
        if self.loading.as_ref().is_some_and(|o| o.pending_lock_unlock) {
            return;
        }
        let mut wall_art: Option<std::sync::Arc<IconAsset>> = None;
        let mut was_leaving = false;
        if let Some(screen) = self.lockscreen.as_ref() {
            wall_art = screen.wallpaper_art.clone();
            was_leaving = screen.state.leaving;
        }

        if was_leaving && !self.motion.reduced && self.loading.is_none() {
            match self.create_full_overlay_surface("bwliss-loading") {
                Ok(surface) => {
                    surface
                        .layer
                        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                    surface.layer.wl_surface().set_input_region(None);
                    surface.layer.commit();
                    let mut state = crate::loading::LoadingState::new(0);
                    state.mark_ready(0);
                    self.loading = Some(LoadingOverlay {
                        surface,
                        state,
                        black_presented: true,
                        reveal_capture: None,
                        reveal_window_rects: Vec::new(),
                        reveal_blur: glint::render::RevealBlurConfig::default(),
                        bake_started_at: None,
                        reveal: None,
                        reveal_from_wall: wall_art,
                        pending_lock_unlock: true,
                        onboarding: None,
                        onboarding_done: true,
                    });
                    self.dirty_loading = true;
                    return;
                }
                Err(err) => {
                    atomical::log_prod!("Bwliss: unlock reveal overlay skipped: {err}");
                }
            }
        }
        if let Some(mut screen) = self.lockscreen.take() {
            screen.pam.abort();
            if let LockscreenSurface::Layer(surface) = screen.surface {
                Self::destroy_full_overlay(surface);
            }
        }
        if let Some(lock) = self.protocol_lock.take() {
            lock.unlock();
            let _ = self.conn.roundtrip();
        }
        self.dirty_lockscreen = false;
        self.lockscreen_error = None;
        self.idle.set_locked(false);
    }

    pub(super) fn handle_lock_action(&mut self, action: LockAction, now_ms: u64) {
        match action {
            LockAction::None => {}
            LockAction::Changed | LockAction::Disengaged => {
                self.dirty_lockscreen = true;
            }
            LockAction::Submit => {
                let request = self
                    .lockscreen
                    .as_mut()
                    .and_then(|screen| screen.state.take_auth_request());
                if let Some(request) = request {
                    if let Some(screen) = self.lockscreen.as_mut() {
                        if screen.pam.submit(request).is_none() {
                            screen.state.error("Authentication is unavailable", now_ms);
                        }
                    }
                }
                self.dirty_lockscreen = true;
            }
            LockAction::Media(action) => {
                let command = match action {
                    LockMediaAction::Previous => "previous",
                    LockMediaAction::PlayPause => "play-pause",
                    LockMediaAction::Next => "next",
                };
                let _ = self.send_active_media_command(command);
                self.dirty_lockscreen = true;
            }
            LockAction::Power(action) => {
                if action == SessionAction::Lock {
                    self.dirty_lockscreen = true;
                } else {
                    self.execute_session_action(action);
                    self.dirty_lockscreen = true;
                }
            }
        }
    }

    pub(super) fn sync_lockscreen_wallpaper(&mut self) {
        let Some(screen) = self.lockscreen.as_mut() else {
            return;
        };
        let mut arrived = false;
        if let Some(rx) = &screen.wallpaper_rx {
            match rx.try_recv() {
                Ok(Some(art)) => {
                    screen.wallpaper_art = Some(art);
                    screen.wallpaper_rx = None;
                    arrived = true;
                }
                Ok(None) => {
                    screen.wallpaper_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    screen.wallpaper_rx = None;
                }
            }
        }
        let desired = screen.state.wallpaper.clone();
        if desired != screen.wallpaper_path {
            screen.wallpaper_path = desired.clone();
            screen.wallpaper_art = None;
            screen.wallpaper_rx = desired.map(spawn_lockscreen_wallpaper);
        }
        if arrived {
            self.dirty_lockscreen = true;
        }
    }

    pub(super) fn tick_lockscreen(&mut self, now_ms: u64) {
        self.sync_lockscreen_wallpaper();
        let Some(screen) = self.lockscreen.as_mut() else {
            return;
        };
        let mut changed = false;
        while let Some((_id, result)) = screen.pam.poll() {
            screen.state.apply_auth_result(result, now_ms);
            changed = true;
        }
        let caret_before = screen.state.caret_visible;
        let tick = screen.state.tick(now_ms, &self.look);
        let caret_changed = screen.state.caret_visible != caret_before;
        changed |= tick.changed;
        if tick.released {
            self.destroy_lockscreen();
            atomical::log_prod!("Bwliss: lockscreen released");
            return;
        }
        if changed || caret_changed {
            self.dirty_lockscreen = true;
        }
        if let Some(screen) = self.lockscreen.as_mut() {
            let animated = screen.state.locked
                && (screen.state.leaving
                    || screen.state.phase == crate::lockscreen::LockPhase::Checking
                    || screen.state.power_pending.is_some()
                    || screen.state.lockout_until_ms.is_some()
                    || screen.state.shake_active(now_ms, &self.look)
                    || screen.state.focus_animating(now_ms, &self.look)
                    || screen.state.beads_animating(now_ms, &self.look)
                    || screen.state.frame_at(now_ms, &self.look).enter_t < 1.0);
            if animated {
                self.dirty_lockscreen = true;
            }
        }
        if changed
            || self
                .lockscreen
                .as_ref()
                .is_some_and(|screen| screen.state.locked)
        {
            let mut state = self.lockscreen.as_ref().map(|screen| screen.state.clone());
            if let Some(state) = state.as_mut() {
                self.populate_lockscreen_state(state);
            }
            if let (Some(screen), Some(state)) = (self.lockscreen.as_mut(), state) {
                self.dirty_lockscreen |= screen.state.media != state.media
                    || screen.state.notifications != state.notifications
                    || screen.state.show_notifications != state.show_notifications;
                screen.state = state;
            }
        }
    }

    pub(super) fn render_lockscreen(&mut self) {
        let Some(screen) = self.lockscreen.as_ref() else {
            self.dirty_lockscreen = false;
            return;
        };
        if !screen.surface.is_configured() {
            return;
        }
        let now_ms = unix_millis_now();
        let (logical_w, logical_h) = screen.surface.logical_size();
        let width = logical_w as f32;
        let height = logical_h as f32;
        let wallpaper_tone = screen
            .wallpaper_art
            .as_ref()
            .map(|art| glint::backdrop::ImageTone::from_asset(art));
        let ui = crate::lockscreen::build_lockscreen_ui_with_assets(
            &screen.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
            wallpaper_tone,
            screen.avatar_art.as_ref(),
        );

        let backdrop_scene = screen.wallpaper_art.clone().map(|art| {

            let mut art_scene = Scene::new([0.0; 4]);
            art_scene.image_rounded(0.0, 0.0, width, height, 0.0, art, 1.0);
            art_scene.cover_crop_last_image();
            let mut scaled = Scene::new([0.0; 4]);
            scaled.append_scaled_transformed(
                &art_scene,
                (width * 0.5, height * 0.5),
                ui.frame.backdrop_scale,
                (0.0, 0.0),
                1.0,
            );
            if ui.frame.blur_radius > 0.5 {
                scaled.blurred(ui.frame.blur_radius)
            } else {
                scaled
            }
        });
        let final_scene = if backdrop_scene.is_some() {
            ui.scene.clone()
        } else {
            let scrim = self.motion.theme().scrim;
            let mut base = Scene::new([0.0; 4]);
            base.rect(
                0.0,
                0.0,
                width,
                height,
                [
                    f32::from(scrim[0]) / 255.0,
                    f32::from(scrim[1]) / 255.0,
                    f32::from(scrim[2]) / 255.0,
                    1.0,
                ],
            );
            base.append_transformed(&ui.scene, (0.0, 0.0), 1.0);
            base
        };
        let outcome = {
            let Some(screen) = self.lockscreen.as_mut() else {
                self.dirty_lockscreen = false;
                return;
            };
            let Some(target) = screen.surface.target_mut() else {
                self.dirty_lockscreen = false;
                return;
            };
            match &backdrop_scene {
                Some(backdrop) => self
                    .renderer
                    .render_layers(target, &[backdrop, &final_scene]),
                None => self.renderer.render(target, &final_scene),
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_lockscreen = self.lockscreen.as_ref().is_some_and(|screen| {
                    screen.state.locked
                        && (screen.state.leaving
                            || screen.state.phase == crate::lockscreen::LockPhase::Granted
                            || screen.state.phase == crate::lockscreen::LockPhase::Checking
                            || screen.state.power_pending.is_some()
                            || screen.state.lockout_until_ms.is_some()
                            || screen.state.shake_active(now_ms, &self.look)
                            || screen.state.focus_animating(now_ms, &self.look)
                            || screen.state.beads_animating(now_ms, &self.look)
                            || screen.state.hover_animating(now_ms, &self.look)
                            || screen.state.power_animating(now_ms, &self.look)
                            || screen.state.frame_at(now_ms, &self.look).enter_t < 1.0)
                });
                self.lockscreen_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.lockscreen_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: lockscreen render failed: {message}");
                    self.lockscreen_error = Some(message);
                }
                self.dirty_lockscreen = false;
            }
        }
    }

    pub(super) fn lockscreen_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(screen) = self.lockscreen.as_ref() else {
            return;
        };
        if !screen.surface.is_configured() || !screen.state.locked {
            return;
        }
        let now_ms = unix_millis_now();
        let (x, y) = (position.0 as f32, position.1 as f32);
        let (logical_w, logical_h) = screen.surface.logical_size();
        let ui = build_lockscreen_ui(
            &screen.state,
            self.motion.theme(),
            &self.look,
            logical_w as f32,
            logical_h as f32,
            now_ms,
        );
        let hit = ui.hit_test(x, y);
        match kind {
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(screen) = self.lockscreen.as_mut() {
                    screen.pressed = hit;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self
                    .lockscreen
                    .as_mut()
                    .and_then(|screen| screen.pressed.take());
                if pressed != hit || hit.is_none() {
                    return;
                }
                let now_ms = unix_millis_now();
                let action = self
                    .lockscreen
                    .as_mut()
                    .map(|screen| screen.state.click(hit.unwrap(), now_ms))
                    .unwrap_or(LockAction::None);
                self.handle_lock_action(action, now_ms);
            }
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(screen) = self.lockscreen.as_mut() {
                    if screen.state.set_hover(hit, now_ms) {
                        self.dirty_lockscreen = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(screen) = self.lockscreen.as_mut() {
                    screen.pressed = None;
                    if screen.state.set_hover(None, now_ms) {
                        self.dirty_lockscreen = true;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn lockscreen_key(&mut self, event: &KeyEvent) {
        let Some(screen) = self.lockscreen.as_ref() else {
            return;
        };
        if !screen.state.locked || screen.state.leaving {
            return;
        }
        let ctrl = self.ctrl_pressed && !self.alt_pressed;
        let key = match event.keysym {
            Keysym::Escape => LockKey::Escape,
            Keysym::Return | Keysym::KP_Enter => LockKey::Enter,
            Keysym::BackSpace if ctrl => LockKey::WordBackspace,
            Keysym::BackSpace => LockKey::Backspace,
            Keysym::Delete if ctrl => LockKey::WordDelete,
            Keysym::Delete => LockKey::Delete,
            Keysym::Left if ctrl => {
                if self.shift_pressed {
                    LockKey::WordLeftShift
                } else {
                    LockKey::WordLeft
                }
            }
            Keysym::Left => {
                if self.shift_pressed {
                    LockKey::LeftShift
                } else {
                    LockKey::Left
                }
            }
            Keysym::Right if ctrl => {
                if self.shift_pressed {
                    LockKey::WordRightShift
                } else {
                    LockKey::WordRight
                }
            }
            Keysym::Right => {
                if self.shift_pressed {
                    LockKey::RightShift
                } else {
                    LockKey::Right
                }
            }
            Keysym::Home => {
                if self.shift_pressed {
                    LockKey::HomeShift
                } else {
                    LockKey::Home
                }
            }
            Keysym::End => {
                if self.shift_pressed {
                    LockKey::EndShift
                } else {
                    LockKey::End
                }
            }
            _ => {
                if ctrl {
                    if let Some(glint::text_input::TextInputKey::Insert(shortcut)) =
                        super::text_input::text_input_key(event, true, false)
                    {
                        if shortcut.eq_ignore_ascii_case("a") {
                            LockKey::SelectAll
                        } else {
                            return;
                        }
                    } else {
                        return;
                    }
                } else {
                    let Some(text) = event.utf8.as_deref() else {
                        return;
                    };
                    let Some(ch) = text.chars().next() else {
                        return;
                    };
                    if text.chars().count() != 1 || ch.is_control() {
                        return;
                    }
                    LockKey::Char(ch)
                }
            }
        };
        let now_ms = unix_millis_now();
        let action = self
            .lockscreen
            .as_mut()
            .map(|screen| screen.state.handle_key(key, now_ms))
            .unwrap_or(LockAction::None);
        self.handle_lock_action(action, now_ms);
    }

    pub(super) fn execute_idle_actions(&mut self, actions: Vec<IdleAction>) {
        if !part::owns(Part::Lock) {
            return;
        }
        for action in actions {
            match action {
                IdleAction::Dim => {
                    if self.brightness.is_some() || self.idle.caps.has_backlight {
                        if self.idle_restore_brightness.is_none() {
                            self.idle_restore_brightness = Some(self.brightness.unwrap_or(100));
                        }
                        let target = self.idle.dim_level_percent();
                        if send_brightness_percent(target) {
                            self.brightness = Some(target);

                            self.osd_tracker.suppress_brightness(target);
                        }
                    }
                }
                IdleAction::Undim => {
                    let restore = self.idle_restore_brightness.take().unwrap_or(100);
                    if send_brightness_percent(restore) {
                        self.brightness = Some(restore);
                        self.osd_tracker.suppress_brightness(restore);
                    }
                }
                IdleAction::Lock => self.lock_session(),
                IdleAction::DpmsOff => self.run_idle_dpms(true),
                IdleAction::DpmsOn => self.run_idle_dpms(false),
                IdleAction::Suspend => {
                    if !status::send_system_power_action(status::SystemPowerAction::Suspend) {
                        atomical::log_error!("Bwliss: idle suspend could not start systemctl");
                    }
                }
                IdleAction::Notify => {
                    if let Some(notice) = self.idle.last_notice.clone() {
                        atomical::log_prod!("Bwliss: idle: {notice}");
                    }
                }
            }
        }
    }

    pub(super) fn run_idle_dpms(&mut self, off: bool) {
        let dispatcher = if off {
            "sleep_monitor,120"
        } else {
            "wakeup_monitor,0"
        };
        let child = if let Ok(socket) = std::env::var("KIT_INSTANCE_SIGNATURE") {
            if !socket.is_empty() {
                ProcessCommand::new("talkit")
                    .args(["dispatch", dispatcher])
                    .env("KIT_INSTANCE_SIGNATURE", socket)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            } else {
                ProcessCommand::new("mmsg")
                    .args(["dispatch", dispatcher])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            }
        } else {
            ProcessCommand::new("mmsg")
                .args(["dispatch", dispatcher])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        };
        if let Ok(child) = child {
            self.launched_children.push(child);
        }
    }

    pub(super) fn sync_idle_notifications(&mut self) {
        if !part::owns(Part::Lock) {
            return;
        }
        let Some(notifier) = self.idle_notifier.as_ref() else {
            return;
        };
        let Some(seat) = self.seat.as_ref() else {
            return;
        };
        let cfg = &self.idle.config;
        let sig = (
            cfg.enabled,
            cfg.dim,
            cfg.lock,
            cfg.screen_off,
            cfg.suspend,
            cfg.dim_after_secs,
            cfg.lock_after_secs,
            cfg.screen_off_after_secs,
            cfg.suspend_after_secs,
        );
        if self.idle_notify_sig == Some(sig) && !self.idle_notifications.is_empty() {
            return;
        }
        for notif in self.idle_notifications.drain(..) {
            notif.destroy();
        }
        self.idle_notify_sig = Some(sig);
        if !cfg.enabled {
            return;
        }
        let mut timeouts = Vec::with_capacity(4);
        if cfg.dim && self.idle.caps.has_backlight {
            timeouts.push(cfg.dim_after_secs);
        }
        if cfg.lock {
            timeouts.push(cfg.lock_after_secs);
        }
        if cfg.screen_off {
            timeouts.push(cfg.screen_off_after_secs);
        }
        if cfg.suspend {
            timeouts.push(cfg.suspend_after_secs);
        }
        timeouts.sort_unstable();
        timeouts.dedup();
        for secs in timeouts {
            let ms = secs.saturating_mul(1_000);
            let notif = notifier.get_idle_notification(ms, seat, &self.idle_qh, ());
            self.idle_notifications.push(notif);
        }
    }

    pub(super) fn ensure_atomical_reader(&mut self, now: Instant) {
        if self.atomical_reader.is_some() {
            return;
        }
        if now.saturating_duration_since(self.atomical_reopen_at) < Duration::from_secs(1) {
            return;
        }
        self.atomical_reopen_at = now;
        if let Some(reader) = open_atomical_reader() {
            let snap = reader.read();
            if snap.is_compositor_alive() {
                self.atomical_reader = Some(reader);
                self.atomical_ctl = open_atomical_ctl();
                self.atomical_last_seq_version = u64::MAX;
                self.atomical_last_workspace_rev = u64::MAX;
                self.atomical_last_client_rev = u64::MAX;
                self.atomical_last_osd_seq = snap.osd_event_seq;
                self.atomical_last_genie_seq = snap.genie_done_seq;
                self.atomical_last_compositor_pid = snap.compositor_pid;
                self.atomical_shm_live = true;
                self.workspaces.set_paused(true);
                self.dock.set_paused(true);
            }
        }
    }

    pub(super) fn send_shm_command(&mut self, cmd: atomical::ShmCommand) -> bool {
        if !self.atomical_shm_live {
            return false;
        }
        if self.atomical_ctl.is_none() {
            self.atomical_ctl = open_atomical_ctl();
        }
        self.atomical_ctl
            .as_ref()
            .is_some_and(|ctl| ctl.push(cmd))
    }

    pub(super) fn try_send_shm_command(&self, cmd: atomical::ShmCommand) -> bool {
        self.atomical_shm_live
            && self
                .atomical_ctl
                .as_ref()
                .is_some_and(|ctl| ctl.push(cmd))
    }

    pub(super) fn poll_atomical_activity(&mut self) {
        let Some(reader) = self.atomical_reader.as_ref() else {
            return;
        };
        let now = Instant::now();
        let current_ver = reader.version();
        if current_ver == self.atomical_last_seq_version {
            if now.saturating_duration_since(self.atomical_alive_checked) >= Duration::from_secs(2)
            {
                self.atomical_alive_checked = now;
                let snap = reader.read();
                if !snap.is_compositor_alive() {
                    self.disconnect_atomical_shm();
                }
            }
            return;
        }
        let Some((ver, snap)) = reader.read_if_newer(self.atomical_last_seq_version) else {
            return;
        };
        if !snap.is_compositor_alive() {
            self.disconnect_atomical_shm();
            return;
        }
        self.atomical_last_seq_version = ver;
        self.atomical_alive_checked = now;
        if !self.atomical_shm_live {
            self.atomical_shm_live = true;
            self.workspaces.set_paused(true);
            self.dock.set_paused(true);
        }
        if snap.compositor_pid != self.atomical_last_compositor_pid {
            self.atomical_last_compositor_pid = snap.compositor_pid;
            self.atomical_ctl = open_atomical_ctl();
            self.atomical_last_workspace_rev = u64::MAX;
            self.atomical_last_client_rev = u64::MAX;
            self.atomical_last_osd_seq = snap.osd_event_seq;
            self.atomical_last_genie_seq = snap.genie_done_seq;
        }

        if snap.workspace_rev != self.atomical_last_workspace_rev
            || snap.client_rev != self.atomical_last_client_rev
        {
            self.atomical_last_workspace_rev = snap.workspace_rev;
            self.atomical_last_client_rev = snap.client_rev;
            let monitors = shm_workspaces_to_monitors(&snap);
            self.apply_workspace_update(WorkspaceUpdate::Snapshot(monitors));
            let clients = shm_clients_to_kit_clients(&snap);
            self.apply_kit_windows(clients);
            let dock_items =
                bwliss_shell::dock::build_dock_items(self.dock.pinned(), &self.kit_windows);
            self.dock.sync_items(dock_items.clone());
            self.apply_dock_snapshot(dock_items);
            self.dirty_bar = true;
        }

        let kb_raw = snap.kb_layout_str();
        if !kb_raw.is_empty() {
            let layout = Some(kb_raw.to_owned());
            if layout != self.keyboard_layout {
                let show_osd = self.keyboard_layout.is_some();
                self.keyboard_layout = layout.clone();
                self.dirty_bar = true;
                if show_osd {
                    if let Some(label) = layout.as_deref() {
                        self.show_osd(OsdModel::keyboard_layout(label));
                    }
                }
            }
        }

        if snap.genie_done_seq > self.atomical_last_genie_seq {
            let done_events = snap.genie_done_since(self.atomical_last_genie_seq);
            self.atomical_last_genie_seq = snap.genie_done_seq;
            for ev in done_events {
                let done = GenieDone {
                    id: ev.client_id,
                    app_id: ev.app_id_str().to_owned(),
                    restore: ev.restore != 0,
                };
                self.handle_genie_done(&done);
            }
        }

        if snap.osd_event_seq > self.atomical_last_osd_seq {
            let events = snap.osd_events_since(self.atomical_last_osd_seq);
            self.atomical_last_osd_seq = snap.osd_event_seq;
            self.apply_atomical_osd_events(&events);
        }

        let active_tags = snap.active_tags_mask;
        let mut anr_clients: Vec<crate::anr_ui::AnrPromptData> = Vec::new();
        for c in snap.clients_slice() {
            if (c.flags & atomical::client_flags::UNRESPONSIVE) == 0 {
                continue;
            }
            if (c.flags & atomical::client_flags::MINIMIZED) != 0 {
                continue;
            }
            if c.tags_mask != 0 && (c.tags_mask & active_tags) == 0 {
                continue;
            }
            let app_id = c.app_id_str().to_owned();
            let title = c.title_str().to_owned();
            let app_name = crate::wayland::anr::display_app_name(&app_id, &title);
            let window_rect = (c.width > 0 && c.height > 0).then_some((
                c.x as f32,
                c.y as f32,
                c.width as f32,
                c.height as f32,
            ));
            let elapsed_secs = if snap.anr.active != 0 && snap.anr.client_id == c.id {
                snap.anr.elapsed_secs
            } else {
                0
            };
            anr_clients.push(crate::anr_ui::AnrPromptData {
                client_id: c.id,
                pid: c.pid,
                elapsed_secs,
                title,
                app_id,
                app_name,
                window_rect,
            });
        }
        if anr_clients.is_empty() && snap.anr.active != 0 {
            let app_id = snap.anr.app_id_str().to_owned();
            let title = snap.anr.title_str().to_owned();
            let app_name = crate::wayland::anr::display_app_name(&app_id, &title);
            let window_rect = snap
                .clients_slice()
                .iter()
                .find(|c| c.id == snap.anr.client_id && c.width > 0 && c.height > 0)
                .map(|c| (c.x as f32, c.y as f32, c.width as f32, c.height as f32));
            anr_clients.push(crate::anr_ui::AnrPromptData {
                client_id: snap.anr.client_id,
                pid: snap.anr.pid,
                elapsed_secs: snap.anr.elapsed_secs,
                title,
                app_id,
                app_name,
                window_rect,
            });
        }
        if !anr_clients.is_empty() || self.anr_state.has_open() || snap.anr.seq != self.anr_last_seq {
            self.anr_last_seq = snap.anr.seq;
            self.handle_atomical_anr_clients(anr_clients);
        }
        if snap.activity_ns > self.atomical_last_activity_ns {
            self.atomical_last_activity_ns = snap.activity_ns;
            let (undim, wake) = self.idle_epoch.merge_external_activity(snap.activity_ns);
            let mut actions = self.idle.activity(unix_millis_now(), &self.look);
            if undim && !actions.contains(&IdleAction::Undim) && self.idle_restore_brightness.is_some() {
                actions.push(IdleAction::Undim);
            }
            if wake && !actions.contains(&IdleAction::DpmsOn) {
                actions.push(IdleAction::DpmsOn);
            }
            if !actions.is_empty() {
                self.execute_idle_actions(actions);
            }
        }
    }

    fn disconnect_atomical_shm(&mut self) {
        self.atomical_reader = None;
        self.atomical_ctl = None;
        self.atomical_shm_live = false;
        self.atomical_last_seq_version = u64::MAX;
        self.workspaces.set_paused(false);
        self.dock.set_paused(false);
        if self.window_events.is_none() {
            self.window_events = start_window_poller();
        }
    }

    pub(super) fn on_global_idle_resumed(&mut self) {
        let now_ns = atomical::monotonic_now_ns();
        self.atomical_last_activity_ns = self.atomical_last_activity_ns.max(now_ns);
        let (undim, wake) = self.idle_epoch.record_activity(now_ns);
        let now_ms = unix_millis_now();
        let mut actions = if self.idle.suspended {
            self.idle.wake_from_suspend(now_ms, &self.look)
        } else {
            self.idle.activity(now_ms, &self.look)
        };
        if undim && !actions.contains(&IdleAction::Undim) && self.idle_restore_brightness.is_some() {
            actions.push(IdleAction::Undim);
        }
        if wake && !actions.contains(&IdleAction::DpmsOn) {
            actions.push(IdleAction::DpmsOn);
        }
        if !actions.is_empty() {
            self.execute_idle_actions(actions);
        }
    }

    pub(super) fn note_idle_activity(&mut self) {
        self.idle_epoch.record_activity(atomical::monotonic_now_ns());
        if self.idle.suspended {
            let now_ms = unix_millis_now();
            let actions = self.idle.wake_from_suspend(now_ms, &self.look);
            self.execute_idle_actions(actions);
            return;
        }
        let now_ms = unix_millis_now();
        let actions = self.idle.activity(now_ms, &self.look);
        if !actions.is_empty() {
            self.execute_idle_actions(actions);
        }
    }

    pub(super) fn tick_idle_now(&mut self) {
        self.idle_checked = Instant::now();
        let now_ms = unix_millis_now();
        let playing = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        self.idle.set_media_playing(playing);
        self.idle.set_fullscreen(self.fullscreen_active, now_ms);
        self.idle.set_locked(
            self.lockscreen
                .as_ref()
                .is_some_and(|screen| screen.state.locked),
        );
        let actions = self.idle.tick(now_ms, &self.look);
        for action in &actions {
            match action {
                IdleAction::Dim => self.idle_epoch.set_dimmed(true),
                IdleAction::Undim => self.idle_epoch.set_dimmed(false),
                IdleAction::DpmsOff => self.idle_epoch.set_dpms_off(true),
                IdleAction::DpmsOn => self.idle_epoch.set_dpms_off(false),
                _ => {}
            }
        }
        if !actions.is_empty() {
            self.execute_idle_actions(actions);
        }
    }

    pub(super) fn tick_idle(&mut self, now: Instant) {
        if !part::owns(Part::Lock) {
            return;
        }
        self.ensure_atomical_reader(now);

        self.poll_atomical_activity();
        self.sync_idle_notifications();
        if now.saturating_duration_since(self.idle_checked) < Duration::from_millis(250) {
            return;
        }
        self.tick_idle_now();
    }
}

pub(super) fn lockscreen_network_label(
    network: Option<&status::NetworkStatus>,
    wifi_hide_name: bool,
) -> String {
    let Some(network) = network.filter(|network| network.connected) else {
        return "Offline".to_owned();
    };
    if network.kind == status::NetworkKind::Wifi && wifi_hide_name {
        "Connected".to_owned()
    } else {
        network.label.clone()
    }
}

pub(super) fn shm_workspaces_to_monitors(
    snap: &atomical::CompositorSnapshot,
) -> Vec<bwliss_shell::kit::MonitorWorkspaces> {
    let count = snap.tag_count.clamp(1, 31);
    let mut workspaces = Vec::with_capacity(count as usize);
    for id in 1..=count {
        let bit = 1u32 << (id - 1);
        workspaces.push(bwliss_shell::kit::Workspace {
            id,
            focused: (snap.active_tags_mask & bit) != 0,
            occupied: (snap.occupied_tags_mask & bit) != 0,
        });
    }
    let monitor = {
        let raw = snap.monitor_name_str();
        if raw.is_empty() {
            "primary".to_owned()
        } else {
            raw.to_owned()
        }
    };
    vec![bwliss_shell::kit::MonitorWorkspaces {
        monitor,
        workspaces,
    }]
}

pub(super) fn shm_clients_to_kit_clients(
    snap: &atomical::CompositorSnapshot,
) -> Vec<bwliss_shell::kit::KitClient> {
    let tag_count = snap.tag_count.clamp(1, 31);
    snap.clients_slice()
        .iter()
        .map(|c| {
            let mut tags = Vec::new();
            if c.is_scratchpad() {
                tags.push(0);
            } else {
                for id in 1..=tag_count {
                    if (c.tags_mask & (1u32 << (id - 1))) != 0 {
                        tags.push(id);
                    }
                }
            }
            let app_id = c.app_id_str();
            let title = c.title_str();
            let monitor = c.monitor_str();
            bwliss_shell::kit::KitClient {
                id: c.id,
                app_id: (!app_id.is_empty()).then(|| app_id.to_owned()),
                title: (!title.is_empty()).then(|| title.to_owned()),
                pid: (c.pid != 0).then_some(c.pid),
                minimized: c.is_minimized(),
                focused: c.is_focused(),
                floating: c.is_floating(),
                fullscreen: c.is_fullscreen(),
                monitor: (!monitor.is_empty()).then(|| monitor.to_owned()),
                tags,
                x: c.x,
                y: c.y,
                width: c.width,
                height: c.height,
                z_order: Some(c.z_order),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockscreen_network_label_respects_wifi_hide_name() {
        let wifi = status::NetworkStatus {
            connected: true,
            label: "Home Wi-Fi".into(),
            kind: status::NetworkKind::Wifi,
            signal: 80,
        };
        assert_eq!(lockscreen_network_label(Some(&wifi), true), "Connected");
        assert_eq!(lockscreen_network_label(Some(&wifi), false), "Home Wi-Fi");
        let ethernet = status::NetworkStatus {
            connected: true,
            label: "Ethernet".into(),
            kind: status::NetworkKind::Ethernet,
            signal: 100,
        };
        assert_eq!(lockscreen_network_label(Some(&ethernet), true), "Ethernet");
        assert_eq!(lockscreen_network_label(None, true), "Offline");
        let offline = status::NetworkStatus {
            connected: false,
            label: "Home Wi-Fi".into(),
            kind: status::NetworkKind::Wifi,
            signal: 0,
        };
        assert_eq!(lockscreen_network_label(Some(&offline), false), "Offline");
    }
}

pub(super) fn spawn_lockscreen_wallpaper(
    path: String,
) -> std::sync::mpsc::Receiver<Option<Arc<IconAsset>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("bwliss-lock-wallpaper".into())
        .spawn(move || {
            let decoded = std::fs::read(&path)
                .ok()
                .filter(|bytes| bytes.len() <= 32 * 1024 * 1024)
                .and_then(|bytes| bwliss_shell::icons::decode_backdrop_asset(&bytes, 1280).ok())
                .map(Arc::new);
            let _ = tx.send(decoded);
        })
        .ok();
    rx
}
