// SPDX-License-Identifier: LicenseRef-Unknown
//! Polkit authentication prompt surface and input.

use super::*;

impl App {

    pub(super) fn poll_polkit(&mut self) {
        let mut changed = false;
        while self.polkit_events.try_recv().is_ok() {
            changed = true;
        }
        let next = self.polkit.snapshot();
        if next != self.polkit_snapshot {
            changed = true;
            let prev = std::mem::replace(&mut self.polkit_snapshot, next.clone());
            let now = Instant::now();
            if next.open && !prev.open {
                self.polkit_typed.clear();
                self.polkit_secret_visible = false;
                self.polkit_details_open = false;
                self.polkit_focus = true;
                self.polkit_shake_at = None;
                self.polkit_opened_at = Some(now);
                self.polkit_pressed = None;
                if self.polkit_surface.is_none() {
                    if let Err(err) = self.ensure_polkit_surface() {
                        self.polkit_error = Some(err.clone());
                        eprintln!("Bwliss: could not create polkit surface: {err}");
                    }
                }
                eprintln!("Bwliss: polkit authentication requested");
            }
            if next.open && next.prompting && !prev.prompting {
                self.polkit_typed.clear();
                self.polkit_focus = true;
            }
            if next.identity_index != prev.identity_index {
                self.polkit_typed.clear();
            }
            if !next.error_text.is_empty() && next.error_text != prev.error_text {
                self.polkit_typed.clear();
                self.polkit_shake_at = Some(now);
                self.polkit_focus = true;
            }
            if next.open && next.granted && !prev.granted {
                eprintln!("Bwliss: polkit authorised");
            }
            if !next.open {
                self.polkit_typed.clear();
                self.polkit_pressed = None;
                self.destroy_polkit_surface();
                self.polkit_opened_at = None;
                self.polkit_shake_at = None;
            } else if let Some(surface) = self.polkit_surface.as_mut() {
                surface.layer.set_keyboard_interactivity(if next.granted {
                    KeyboardInteractivity::None
                } else {
                    KeyboardInteractivity::Exclusive
                });
                surface.layer.commit();
                surface.ui = None;
            }
            if let Some(surface) = self.polkit_surface.as_mut() {
                surface.ui = None;
            }
        }
        if changed {
            self.dirty_polkit = true;
        }
    }

    pub(super) fn ensure_polkit_surface(&mut self) -> Result<(), String> {
        if self.polkit_surface.is_some() {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-polkit"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(
            if self.polkit_snapshot.open && !self.polkit_snapshot.granted {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            },
        );
        layer.commit();

        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let wgpu_surface = self
            .renderer
            .create_surface(display_handle, window_handle)
            .map_err(|err| err.to_string())?;
        let switched = self
            .renderer
            .ensure_adapter_for_surface(&wgpu_surface)
            .map_err(|err| err.to_string())?;
        if switched {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1280, 800));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        self.polkit_surface = Some(PolkitSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            ui: None,
            presented_logged: false,
        });
        self.polkit_error = None;
        self.dirty_polkit = true;
        Ok(())
    }

    pub(super) fn destroy_polkit_surface(&mut self) {
        if let Some(mut surface) = self.polkit_surface.take() {
            drop(surface.target.take());
            drop(surface.layer);
        }
        self.dirty_polkit = false;
        self.polkit_error = None;
    }

    pub(super) fn set_polkit_scale(&mut self, scale: f64) {
        if let Some(surface) = self.polkit_surface.as_mut() {
            if (surface.scale - scale).abs() < f64::EPSILON {
                return;
            }
            surface.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            surface
                .layer
                .wl_surface()
                .set_buffer_scale(buffer_scale);
            let (w, h) = (surface.logical_w, surface.logical_h);
            let device = self.renderer.device();
            if let Some(target) = surface.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            surface.ui = None;
            self.dirty_polkit = true;
        }
    }

    pub(super) fn polkit_key(&mut self, event: &KeyEvent) {
        if !self.polkit_snapshot.open || self.polkit_snapshot.granted {
            return;
        }
        match event.keysym {
            Keysym::Escape => {
                self.polkit.cancel();
                self.polkit_typed.clear();
                self.polkit_pressed = None;
            }
            Keysym::Return | Keysym::KP_Enter => {
                if !self.polkit_snapshot.busy && !self.polkit_typed.is_empty() {
                    self.polkit.submit(self.polkit_typed.clone());
                    self.polkit_typed.clear();
                    self.polkit_focus = true;
                }
            }
            Keysym::BackSpace => {
                self.polkit_typed.pop();
            }
            Keysym::Tab => {
                let count = self.polkit_snapshot.identities.len();
                if count > 1 && !self.polkit_snapshot.busy {
                    let next = (self.polkit_snapshot.identity_index + 1) % count;
                    self.polkit.pick_identity(next);
                    self.polkit_typed.clear();
                }
            }
            _ => {
                if self.polkit_snapshot.busy {
                    return;
                }
                if let Some(text) = event.utf8.as_deref() {
                    if !text.chars().any(char::is_control) && self.polkit_typed.len() + text.len() <= 512 {
                        self.polkit_typed.push_str(text);
                    }
                }
            }
        }
        if let Some(surface) = self.polkit_surface.as_mut() {
            surface.ui = None;
        }
        self.dirty_polkit = true;
    }

    pub(super) fn activate_polkit_hit(&mut self, hit: PolkitUiHit) {
        match hit {
            PolkitUiHit::Submit => {
                if !self.polkit_snapshot.busy && !self.polkit_typed.is_empty() {
                    self.polkit.submit(self.polkit_typed.clone());
                    self.polkit_typed.clear();
                    self.polkit_focus = true;
                }
            }
            PolkitUiHit::Cancel => {
                self.polkit.cancel();
                self.polkit_typed.clear();
            }
            PolkitUiHit::ToggleSecret => {
                self.polkit_secret_visible = !self.polkit_secret_visible;
                self.polkit_focus = true;
            }
            PolkitUiHit::PickIdentity(index) => {
                self.polkit.pick_identity(index);
                self.polkit_typed.clear();
                self.polkit_focus = true;
            }
            PolkitUiHit::ToggleDetails => {
                self.polkit_details_open = !self.polkit_details_open;
            }
            PolkitUiHit::KeyChar(ch) => {
                if !self.polkit_snapshot.busy && !ch.is_control() && self.polkit_typed.len() < 512 {
                    self.polkit_typed.push(ch);
                }
            }
            PolkitUiHit::Backspace => {
                self.polkit_typed.pop();
            }
            PolkitUiHit::Noop => {}
        }
        if let Some(surface) = self.polkit_surface.as_mut() {
            surface.ui = None;
        }
        self.dirty_polkit = true;
    }

    pub(super) fn polkit_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(surface) = self.polkit_surface.as_ref() else {
            return;
        };
        if !surface.configured {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let hit = surface
            .ui
            .as_ref()
            .and_then(|ui| ui.hit(x, y))
            .unwrap_or(PolkitUiHit::Noop);
        match kind {
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                self.polkit_pressed = Some(hit);
                self.polkit_focus = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.polkit_pressed.take();
                if pressed.is_some() && pressed == Some(hit.clone()) {
                    self.activate_polkit_hit(hit);
                }
            }
            PointerEventKind::Leave { .. } => {
                self.polkit_pressed = None;
            }
            _ => {}
        }
    }

    pub(super) fn render_polkit(&mut self) {
        let (configured, width, height, open) = match self.polkit_surface.as_ref() {
            Some(surface) => (
                surface.configured,
                surface.logical_w as f32,
                surface.logical_h as f32,
                self.polkit_snapshot.open,
            ),
            None => {
                self.dirty_polkit = false;
                return;
            }
        };
        if !open {
            self.destroy_polkit_surface();
            return;
        }
        if !configured {
            return;
        }
        let now = Instant::now();
        let shake_elapsed_ms = self
            .polkit_shake_at
            .map(|at| now.saturating_duration_since(at).as_secs_f32() * 1000.0);
        let shake_ms = polkit_shake_duration_ms(&self.look);
        let shake_active = shake_elapsed_ms.is_some_and(|elapsed| elapsed < shake_ms);
        let shake = if shake_active {
            polkit_shake_offset(shake_elapsed_ms.unwrap_or(0.0), &self.look)
        } else {
            0.0
        };
        let ui = build_polkit_ui(
            &self.polkit_snapshot,
            &self.polkit_typed,
            self.polkit_focus,
            shake,
            self.polkit_details_open,
            self.polkit_secret_visible,
            self.motion.theme(),
            &self.look,
            width,
            height,
        );
        let entrance_ms = self.look.ms(300.0).max(1.0);
        let elapsed_ms = self
            .polkit_opened_at
            .map_or(entrance_ms, |at| {
                now.saturating_duration_since(at).as_secs_f32() * 1000.0
            });
        let progress = if self.motion.reduced {
            1.0
        } else {
            (elapsed_ms / entrance_ms).clamp(0.0, 1.0)
        };
        let entrance_active = self.polkit_opened_at.is_some()
            && !self.motion.reduced
            && progress < 1.0;
        let scene = polkit_entrance_scene(&ui, progress, &self.look);
        if let Some(surface) = self.polkit_surface.as_mut() {
            surface.ui = Some(ui);
        }
        let outcome = {
            let Some(surface) = self.polkit_surface.as_mut() else {
                self.dirty_polkit = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_polkit = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_polkit = entrance_active || shake_active;
                self.polkit_error = None;
                if let Some(surface) = self.polkit_surface.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        eprintln!("Bwliss: polkit surface presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.polkit_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: polkit render failed: {message}");
                    self.polkit_error = Some(message);
                }
                self.dirty_polkit = false;
            }
        }
    }
}
