// SPDX-License-Identifier: MPL-2.0
//! Session menu overlay and action execution.

use super::*;

impl App {
    // -----------------------------------------------------------------
    // Session / power menu
    // -----------------------------------------------------------------

    pub(super) fn session_env(&self) -> SessionEnv {
        SessionEnv {
            kit_socket: std::env::var("KIT_INSTANCE_SIGNATURE")
                .ok()
                .filter(|value| !value.is_empty()),
            uwsm: std::env::var_os("UWSM_FINALIZE_VARNAME").is_some()
                || std::env::var_os("UWSM_WAIT_VARNAME").is_some(),
        }
    }

    pub(super) fn open_session_menu(&mut self) {
        if self.lockscreen.is_some() {
            return;
        }
        self.close_control_centre();
        self.close_launcher();
        self.close_overview();
        self.close_switcher();
        self.destroy_screenshot_surface();
        if self.session_menu.is_none() {
            match self.create_full_overlay_surface("bwliss-session") {
                Ok(surface) => {
                    self.session_menu = Some(SessionOverlay {
                        surface,
                        state: SessionState::new(SessionMode::Fullscreen),
                        pressed: None,
                    });
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not create session menu: {err}");
                    return;
                }
            }
        }
        let now_ms = unix_millis_now();
        let env = self.session_env();
        let can_hibernate = session_can_hibernate();
        let uptime_secs = read_uptime_secs();
        let user = lock_user_from_env();
        let csv = self
            .prefs
            .extra
            .get("powerModuleActions")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("lock,suspend,hibernate,logout,reboot,shutdown");
        let actions = pill_actions_from_csv(csv, can_hibernate);
        let pill_grid = self
            .prefs
            .extra
            .get("sessionMenuGrid")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let confirm_pill = self
            .prefs
            .extra
            .get("powerModuleConfirm")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        if let Some(menu) = self.session_menu.as_mut() {
            menu.state.env = env;
            menu.state.can_hibernate = can_hibernate;
            menu.state.uptime_secs = uptime_secs;
            menu.state.display_name = user.display_name;
            menu.state.actions = actions;
            menu.state.pill_grid = pill_grid;
            menu.state.confirm_pill = confirm_pill;
            menu.state.open_at(SessionMode::Fullscreen, now_ms);
            menu.pressed = None;
        }
        self.dirty_session = true;
        atomical::log_prod!("Bwliss: session menu opened");
    }

    pub(super) fn close_session_menu(&mut self) {
        let now_ms = unix_millis_now();
        if let Some(menu) = self.session_menu.as_mut() {
            menu.state.hide(now_ms);
            menu.pressed = None;
        }
        self.dirty_session = true;
    }

    pub(super) fn destroy_session_menu(&mut self) {
        if let Some(menu) = self.session_menu.take() {
            Self::destroy_full_overlay(menu.surface);
        }
        self.dirty_session = false;
        self.session_error = None;
    }

    pub(super) fn toggle_session_menu(&mut self) {
        if self
            .session_menu
            .as_ref()
            .is_some_and(|menu| menu.state.open)
        {
            self.close_session_menu();
        } else {
            self.open_session_menu();
        }
    }

    pub(super) fn execute_session_action(&mut self, action: SessionAction) {
        if action == SessionAction::Lock {
            self.lock_session();
            return;
        }
        let env = self.session_env();
        if let Some(spec) = command_for(action, &env) {
            match spec.spawn_detached() {
                Ok(()) => atomical::log_prod!("Bwliss: session action {}", action.id()),
                Err(err) => {
                    atomical::log_error!("Bwliss: session action {} failed: {err}", action.id());
                    if self.session_menu.is_some() {
                        self.session_error =
                            Some(format!("Could not run {}: {err}", action.menu_label()));
                        self.dirty_session = true;
                    }
                }
            }
        }
    }

    pub(super) fn handle_session_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::Disarmed => {
                atomical::log_prod!("Bwliss: session confirmation cleared");
                self.dirty_session = true;
            }
            SessionEvent::Closed => {
                atomical::log_prod!("Bwliss: session menu closing");
                self.dirty_session = true;
            }
            SessionEvent::Run(action) => self.execute_session_action(action),
        }
    }

    pub(super) fn tick_session_menu(&mut self, now_ms: u64) {
        let look = self.look.clone();
        let reduced = self.motion.reduced;
        let events = match self.session_menu.as_mut() {
            Some(menu) => {
                let events = menu.state.tick(now_ms);
                menu.state.advance_icon_fills(now_ms, &look, reduced);
                events
            }
            None => return,
        };
        for event in events {
            self.handle_session_event(event);
        }
        let destroy = self.session_menu.as_ref().is_some_and(|menu| {
            !menu.state.open
                && menu.state.close_started_ms.is_some()
                && !menu.state.has_pending()
                && menu.state.reveal_at(now_ms, &self.look) <= 0.001
        });
        if destroy {
            self.destroy_session_menu();
            return;
        }
        if self.session_menu.as_ref().is_some_and(|menu| {
            menu.state.open
                || menu.state.close_started_ms.is_some()
                || menu.state.has_pending()
                || menu.state.armed.is_some()
        }) {
            self.dirty_session = true;
        }
    }

    pub(super) fn render_session_menu(&mut self) {
        let Some(menu) = self.session_menu.as_ref() else {
            self.dirty_session = false;
            return;
        };
        if !menu.surface.configured {
            return;
        }
        let now_ms = unix_millis_now();
        let width = menu.surface.logical_w as f32;
        let height = menu.surface.logical_h as f32;
        let ui = build_session_ui(
            &menu.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let outcome = {
            let Some(menu) = self.session_menu.as_mut() else {
                self.dirty_session = false;
                return;
            };
            let Some(target) = menu.surface.target.as_mut() else {
                self.dirty_session = false;
                return;
            };
            self.renderer.render(target, &ui.scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_session = self
                    .session_menu
                    .as_ref()
                    .is_some_and(|menu| menu.state.open || menu.state.close_started_ms.is_some());
                self.session_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.session_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: session menu render failed: {message}");
                    self.session_error = Some(message);
                }
                self.dirty_session = false;
            }
        }
    }

    pub(super) fn session_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(menu) = self.session_menu.as_ref() else {
            return;
        };
        if !menu.surface.configured {
            return;
        }
        let now_ms = unix_millis_now();
        let width = menu.surface.logical_w as f32;
        let height = menu.surface.logical_h as f32;
        let ui = build_session_ui(
            &menu.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let hit = ui.hit_test(position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(menu) = self.session_menu.as_mut() {
                    let hover = match hit {
                        SessionHit::Action(index) => Some(index),
                        _ => None,
                    };
                    if menu.state.hover != hover {
                        menu.state.hover_action(hover);
                        self.dirty_session = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(menu) = self.session_menu.as_mut() {
                    if menu.state.hover.take().is_some() {
                        self.dirty_session = true;
                    }
                    menu.pressed = None;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(menu) = self.session_menu.as_mut() {
                    menu.pressed = Some(hit);
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self
                    .session_menu
                    .as_mut()
                    .and_then(|menu| menu.pressed.take());
                if pressed != Some(hit) {
                    return;
                }
                let now_ms = unix_millis_now();
                let event = match hit {
                    SessionHit::Action(index) => self
                        .session_menu
                        .as_mut()
                        .and_then(|menu| menu.state.click_action(index, now_ms)),
                    SessionHit::Backdrop => self
                        .session_menu
                        .as_mut()
                        .and_then(|menu| menu.state.click_backdrop(now_ms)),
                    SessionHit::Panel => None,
                };
                if let Some(event) = event {
                    self.handle_session_event(event);
                }
                self.dirty_session = true;
            }
            _ => {}
        }
    }

    pub(super) fn session_key(&mut self, event: &KeyEvent) {
        let now_ms = unix_millis_now();
        let shift = self.shift_pressed;
        let key = match event.keysym {
            Keysym::Escape => SessionKey::Escape,
            Keysym::Left => SessionKey::Left,
            Keysym::Right => SessionKey::Right,
            Keysym::Tab => {
                if shift {
                    SessionKey::BackTab
                } else {
                    SessionKey::Tab
                }
            }
            Keysym::ISO_Left_Tab => SessionKey::BackTab,
            Keysym::Return | Keysym::KP_Enter => SessionKey::Enter,
            Keysym::space => SessionKey::Space,
            _ => {
                if let Some(text) = event.utf8.as_deref() {
                    let mut chars = text.chars();
                    match (chars.next(), chars.next()) {
                        (Some(ch), None) if !ch.is_control() => SessionKey::Shortcut(ch),
                        _ => return,
                    }
                } else {
                    return;
                }
            }
        };
        let event = self
            .session_menu
            .as_mut()
            .and_then(|menu| menu.state.handle_key(key, now_ms));
        self.dirty_session = true;
        if let Some(event) = event {
            self.handle_session_event(event);
        }
    }
}
