// SPDX-License-Identifier: LicenseRef-Unknown
//! Session lock, lockscreen overlay and idle handling.

use super::*;

impl App {

    // -----------------------------------------------------------------
    // Lock screen, PAM and idle daemon
    // -----------------------------------------------------------------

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
                    title: notification.summary.clone(),
                    body: notification.body.clone(),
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
            network_label: self
                .status
                .network
                .as_ref()
                .filter(|network| network.connected)
                .map(|network| network.label.clone())
                .unwrap_or_else(|| "Offline".to_owned()),
            network_up: self
                .status
                .network
                .as_ref()
                .is_some_and(|network| network.connected),
            ethernet: self.status.network.as_ref().is_some_and(|network| {
                network.connected && network.kind == status::NetworkKind::Ethernet
            }),
            bluetooth: self.status.bluetooth.as_ref().map(|bluetooth| {
                crate::lockscreen::LockBluetooth {
                    enabled: bluetooth.powered,
                    connected_names: Vec::new(),
                }
            }),
            dnd: self.notify_snapshot.dnd,
        };
        let weather = self.weather.as_ref().map(lock_weather_from_info);
        let wallpaper = self
            .wallpaper_snapshot
            .current
            .as_ref()
            .map(|path| path.display().to_string());
        let metric = self.look.units_is_metric();
        let _ = metric;
        state.media = media;
        state.notifications = notifications;
        state.status_chips = chips;
        state.weather = weather;
        state.wallpaper = wallpaper;
    }

    pub(super) fn lock_session(&mut self) {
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
                        eprintln!("Bwliss: could not create lock surface: {err}");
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
            self.lockscreen = Some(LockscreenOverlay {
                surface,
                state,
                pam: PamAuth::detected(),
                pressed: None,
            });
        } else if let Some(screen) = self.lockscreen.as_mut() {
            let now_ms = unix_millis_now();
            let user = lock_user_from_env();
            screen.state.user = user;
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
        eprintln!("Bwliss: lockscreen locked");
    }

    pub(super) fn destroy_lockscreen(&mut self) {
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
                            screen
                                .state
                                .error("Authentication is unavailable", now_ms);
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

    pub(super) fn tick_lockscreen(&mut self, now_ms: u64) {
        let Some(screen) = self.lockscreen.as_mut() else {
            return;
        };
        let mut changed = false;
        while let Some((_id, result)) = screen.pam.poll() {
            screen.state.apply_auth_result(result, now_ms);
            changed = true;
        }
        let tick = screen.state.tick(now_ms, &self.look);
        changed |= tick.changed;
        if tick.released {
            self.destroy_lockscreen();
            eprintln!("Bwliss: lockscreen released");
            return;
        }
        if changed {
            self.dirty_lockscreen = true;
        }
        if let Some(screen) = self.lockscreen.as_mut() {
            let animated = screen.state.locked
                && (screen.state.leaving
                    || screen.state.phase == crate::lockscreen::LockPhase::Checking
                    || screen.state.power_pending.is_some()
                    || screen.state.lockout_until_ms.is_some()
                    || screen.state.shake_active(now_ms, &self.look)
                    || screen.state.frame_at(now_ms, &self.look).enter_t < 1.0);
            if animated {
                self.dirty_lockscreen = true;
            }
        }
        if changed || self.lockscreen.as_ref().is_some_and(|screen| screen.state.locked) {
            let mut state = self.lockscreen.as_ref().map(|screen| screen.state.clone());
            if let Some(state) = state.as_mut() {
                self.populate_lockscreen_state(state);
            }
            if let (Some(screen), Some(state)) = (self.lockscreen.as_mut(), state) {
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
        let ui = build_lockscreen_ui(
            &screen.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let outcome = {
            let Some(screen) = self.lockscreen.as_mut() else {
                self.dirty_lockscreen = false;
                return;
            };
            let Some(target) = screen.surface.target_mut() else {
                self.dirty_lockscreen = false;
                return;
            };
            self.renderer.render(target, &ui.scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_lockscreen = self.lockscreen.as_ref().is_some_and(|screen| {
                    screen.state.locked
                        && (screen.state.leaving
                            || screen.state.phase == crate::lockscreen::LockPhase::Checking
                            || screen.state.power_pending.is_some()
                            || screen.state.lockout_until_ms.is_some()
                            || screen.state.shake_active(now_ms, &self.look)
                            || screen.state.frame_at(now_ms, &self.look).enter_t < 1.0)
                });
                self.lockscreen_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.lockscreen_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: lockscreen render failed: {message}");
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
            PointerEventKind::Leave { .. } => {
                if let Some(screen) = self.lockscreen.as_mut() {
                    screen.pressed = None;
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
        let key = match event.keysym {
            Keysym::Escape => LockKey::Escape,
            Keysym::Return | Keysym::KP_Enter => LockKey::Enter,
            Keysym::BackSpace => LockKey::Backspace,
            Keysym::Delete => LockKey::Delete,
            Keysym::Left => {
                if self.shift_pressed {
                    LockKey::LeftShift
                } else {
                    LockKey::Left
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
                let Some(text) = event.utf8.as_deref() else {
                    return;
                };
                if self.ctrl_pressed && text.eq_ignore_ascii_case("a") {
                    if let Some(screen) = self.lockscreen.as_mut() {
                        screen.state.field.select_all();
                    }
                    self.dirty_lockscreen = true;
                    return;
                }
                let Some(ch) = text.chars().next() else {
                    return;
                };
                if text.chars().count() != 1 || ch.is_control() {
                    return;
                }
                LockKey::Char(ch)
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
        for action in actions {
            match action {
                IdleAction::Dim => {
                    if self.brightness.is_some() || self.idle.caps.has_backlight {
                        if self.idle_restore_brightness.is_none() {
                            self.idle_restore_brightness =
                                Some(self.brightness.unwrap_or(100));
                        }
                        let target = self.idle.dim_level_percent();
                        if send_brightness_percent(target) {
                            self.brightness = Some(target);
                        }
                    }
                }
                IdleAction::Undim => {
                    let restore = self.idle_restore_brightness.take().unwrap_or(100);
                    if send_brightness_percent(restore) {
                        self.brightness = Some(restore);
                    }
                }
                IdleAction::Lock => self.lock_session(),
                IdleAction::DpmsOff => self.run_idle_dpms(true),
                IdleAction::DpmsOn => self.run_idle_dpms(false),
                IdleAction::Suspend => {
                    if !status::send_system_power_action(status::SystemPowerAction::Suspend) {
                        eprintln!("Bwliss: idle suspend could not start systemctl");
                    }
                }
                IdleAction::Notify => {
                    if let Some(notice) = self.idle.last_notice.clone() {
                        eprintln!("Bwliss: idle: {notice}");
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

    pub(super) fn note_idle_activity(&mut self) {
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

    pub(super) fn tick_idle(&mut self, now: Instant) {
        if now.saturating_duration_since(self.idle_checked) < Duration::from_millis(250) {
            return;
        }
        self.idle_checked = now;
        let now_ms = unix_millis_now();
        let playing = self
            .status
            .media
            .as_ref()
            .is_some_and(|media| media.status == status::PlaybackState::Playing);
        self.idle.set_media_playing(playing);
        self.idle.set_fullscreen(self.fullscreen_active, now_ms);
        self.idle
            .set_locked(self.lockscreen.as_ref().is_some_and(|screen| screen.state.locked));
        let actions = self.idle.tick(now_ms, &self.look);
        if !actions.is_empty() {
            self.execute_idle_actions(actions);
        }
    }
}
