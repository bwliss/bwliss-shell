// SPDX-License-Identifier: MPL-2.0
//! Window switcher overlay, stepping and input.

use super::*;

impl App {

    pub(super) fn switcher_windows_now(&self) -> Vec<SwitcherWindow> {
        let active_workspace = self
            .workspace_bar
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map(|workspace| workspace.id);
        self.kit_windows
            .iter()
            .enumerate()
            .map(|(index, client)| SwitcherWindow {
                id: client.id,
                title: client.title.clone().unwrap_or_default(),
                app_id: client.app_id.clone().unwrap_or_default(),
                app_name: crate::switcher::prettify_app_id(
                    client.app_id.as_deref().unwrap_or("Window"),
                ),
                icon: None,
                workspace: client
                    .tags
                    .first()
                    .copied()
                    .filter(|tag| *tag > 0)
                    .or(active_workspace),
                workspace_name: None,
                monitor: client.monitor.clone(),
                focused: client.focused,
                focus_history: index as u64,
                aspect: if client.height > 0 {
                    client.width as f32 / client.height as f32
                } else {
                    1.6
                },
            })
            .collect()
    }

    pub(super) fn step_switcher(&mut self, delta: i32) {
        if self.hand_over(if delta < 0 {
            Command::SwitcherPrev
        } else {
            Command::SwitcherNext
        }) {
            return;
        }
        if self.lockscreen.is_some() {
            return;
        }
        let windows = self.switcher_windows_now();
        if windows.is_empty() {
            atomical::log_warn_i!("Bwliss: switcher ignored: no open windows");
            return;
        }
        if self.switcher_overlay.is_none() {
            match self.create_full_overlay_surface("bwliss-switcher") {
                Ok(surface) => {
                    self.switcher_overlay = Some(SwitcherOverlay {
                        surface,
                        state: SwitcherState::new(),
                    });
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not create window switcher: {err}");
                    return;
                }
            }
        }
        let active_workspace = self
            .workspace_bar
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map(|workspace| workspace.id);
        let now_ms = unix_millis_now();
        if let Some(overlay) = self.switcher_overlay.as_mut() {
            overlay
                .state
                .step(&windows, delta, active_workspace, now_ms);
        }
        self.dirty_switcher = true;
    }

    pub(super) fn close_switcher(&mut self) {
        let now_ms = unix_millis_now();
        if let Some(overlay) = self.switcher_overlay.as_mut() {
            if overlay.state.open {
                overlay.state.hide(now_ms);
            }
        }
        self.dirty_switcher = true;
    }

    pub(super) fn destroy_switcher(&mut self) {
        if let Some(overlay) = self.switcher_overlay.take() {
            Self::destroy_full_overlay(overlay.surface);
        }
        self.dirty_switcher = false;
        self.switcher_error = None;
    }

    pub(super) fn handle_switcher_event(&mut self, event: SwitcherEvent) {
        match event {
            SwitcherEvent::Focus(id) => {
                self.dispatch_kit_focus_window(id);
                self.dirty_switcher = true;
            }
            SwitcherEvent::Close(id) => {
                self.dispatch_kit_close_window(id);
                self.dirty_switcher = true;
            }
            SwitcherEvent::Cancelled => {
                self.dirty_switcher = true;
            }
        }
    }

    pub(super) fn tick_switcher(&mut self, now_ms: u64) {
        let open = self
            .switcher_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.open);
        if open {
            let live: std::collections::HashSet<u64> =
                self.kit_windows.iter().map(|client| client.id).collect();
            let windows = self.switcher_windows_now();
            if let Some(overlay) = self.switcher_overlay.as_mut() {
                overlay.state.prune(&live);
                if overlay.state.open {
                    let live_set: std::collections::HashSet<u64> =
                        windows.iter().map(|window| window.id).collect();
                    overlay.state.windows = windows
                        .into_iter()
                        .filter(|window| live_set.contains(&window.id))
                        .collect();
                    overlay.state.rows.retain(|id| live_set.contains(id));
                    if let Some(id) = overlay.state.selected_id() {
                        overlay.state.rows = overlay
                            .state
                            .ranked_ids(&overlay.state.windows)
                            .into_iter()
                            .filter(|candidate| *candidate == id || live_set.contains(candidate))
                            .collect();
                        if let Some(pos) = overlay
                            .state
                            .rows
                            .iter()
                            .position(|candidate| *candidate == id)
                        {
                            overlay.state.index = pos;
                        } else if !overlay.state.rows.is_empty() {
                            overlay.state.index =
                                overlay.state.index.min(overlay.state.rows.len() - 1);
                        }
                    }
                }
            }
            self.dirty_switcher = true;
        }
        let visible = self
            .switcher_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.is_visible(now_ms, &self.look));
        if !open && visible {
            self.dirty_switcher = true;
        } else if !open && !visible && self.switcher_overlay.is_some() {
            self.destroy_switcher();
        }
    }

    pub(super) fn render_switcher(&mut self) {
        let Some(overlay) = self.switcher_overlay.as_ref() else {
            self.dirty_switcher = false;
            return;
        };
        if !overlay.surface.configured {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let ui = build_switcher_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let outcome = {
            let Some(overlay) = self.switcher_overlay.as_mut() else {
                self.dirty_switcher = false;
                return;
            };
            let Some(target) = overlay.surface.target.as_mut() else {
                self.dirty_switcher = false;
                return;
            };
            self.renderer.render(target, &ui.scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_switcher = self
                    .switcher_overlay
                    .as_ref()
                    .is_some_and(|overlay| overlay.state.is_visible(now_ms, &self.look));
                self.switcher_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.switcher_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: switcher render failed: {message}");
                    self.switcher_error = Some(message);
                }
                self.dirty_switcher = false;
            }
        }
    }

    pub(super) fn switcher_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(overlay) = self.switcher_overlay.as_ref() else {
            return;
        };
        if !overlay.surface.configured || !overlay.state.open {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let ui = build_switcher_ui(
            &overlay.state,
            self.motion.theme(),
            &self.look,
            width,
            height,
            now_ms,
        );
        let hit = ui.hit_test(position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let SwitcherHit::Tile(index) = hit {
                    if let Some(overlay) = self.switcher_overlay.as_mut() {
                        let before = overlay.state.index;
                        overlay
                            .state
                            .pointer_hover(index, position.0 as f32, position.1 as f32);
                        if overlay.state.index != before {
                            self.dirty_switcher = true;
                        }
                    }
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let event = match hit {
                    SwitcherHit::Tile(index) => self
                        .switcher_overlay
                        .as_mut()
                        .and_then(|overlay| overlay.state.click(index, now_ms)),
                    SwitcherHit::Close(index) => self
                        .switcher_overlay
                        .as_mut()
                        .and_then(|overlay| overlay.state.close_at(Some(index))),
                    SwitcherHit::Backdrop => self
                        .switcher_overlay
                        .as_mut()
                        .and_then(|overlay| overlay.state.cancel(now_ms)),
                    SwitcherHit::Card => None,
                };
                if let Some(event) = event {
                    self.handle_switcher_event(event);
                }
                self.dirty_switcher = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_MIDDLE => {
                if let SwitcherHit::Tile(index) = hit {
                    let event = self
                        .switcher_overlay
                        .as_mut()
                        .and_then(|overlay| overlay.state.middle_click(index));
                    if let Some(event) = event {
                        self.handle_switcher_event(event);
                    }
                    self.dirty_switcher = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn switcher_key(&mut self, event: &KeyEvent) {
        let Some(overlay) = self.switcher_overlay.as_ref() else {
            return;
        };
        if !overlay.state.open {
            return;
        }
        let now_ms = unix_millis_now();
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let layout =
            crate::switcher::switcher_layout(&overlay.state, &self.look, width, height, now_ms);
        let key = match event.keysym {
            Keysym::Escape => SwitcherKey::Escape,
            Keysym::Tab => {
                if self.shift_pressed {
                    SwitcherKey::BackTab
                } else {
                    SwitcherKey::Tab
                }
            }
            Keysym::ISO_Left_Tab => SwitcherKey::BackTab,
            Keysym::Left => SwitcherKey::Left,
            Keysym::Right => SwitcherKey::Right,
            Keysym::Up => SwitcherKey::Up,
            Keysym::Down => SwitcherKey::Down,
            Keysym::Home => SwitcherKey::Home,
            Keysym::End => SwitcherKey::End,
            Keysym::Return | Keysym::KP_Enter => SwitcherKey::Enter,
            Keysym::space => SwitcherKey::Space,
            Keysym::Delete => SwitcherKey::Delete,
            _ => return,
        };
        let event = self
            .switcher_overlay
            .as_mut()
            .and_then(|overlay| overlay.state.handle_key(key, layout.cols(), now_ms));
        if let Some(event) = event {
            self.handle_switcher_event(event);
        }
        self.dirty_switcher = true;
    }
}
