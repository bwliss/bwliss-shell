// SPDX-License-Identifier: MPL-2.0
//! Polkit authentication prompt surface and input.

use super::*;

impl App {
    pub(super) fn clear_polkit_input(&mut self) {
        self.polkit_typed.clear();
        self.polkit_cursor = 0;
        self.polkit_anchor = 0;
        self.polkit_history = glint::text_input::TextEditHistory::default();
        self.polkit_field.clear();
        self.polkit_field.reveal = false;
        self.polkit_field.sync_beads(unix_millis_now());
        self.reset_polkit_caret_blink();
    }

    /// Keeps the shared password-echo field in sync with the byte-indexed
    /// text-edit state owned by the Wayland input path.
    fn sync_polkit_field(&mut self, now_ms: u64) {
        let text = self.polkit_typed.clone();
        let byte_at = |mut byte: usize| {
            byte = byte.min(text.len());
            while byte > 0 && !text.is_char_boundary(byte) {
                byte -= 1;
            }
            byte
        };
        let cursor = text[..byte_at(self.polkit_cursor)].chars().count();
        let anchor = text[..byte_at(self.polkit_anchor)].chars().count();
        let secret = self.polkit_snapshot.secret;
        let reveal = self.polkit_secret_visible;
        let field = &mut self.polkit_field;
        field.text = text;
        field.cursor = cursor;
        field.selection_anchor = (anchor != cursor).then_some(anchor);
        field.secret = secret;
        field.reveal = reveal;
        field.sync_beads(now_ms);
    }

    fn polkit_edit(&self) -> glint::text_input::TextEdit {
        glint::text_input::TextEdit::from_parts_with_history(
            self.polkit_typed.clone(),
            self.polkit_cursor,
            self.polkit_anchor,
            self.polkit_history.clone(),
        )
    }

    fn store_polkit_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let changed = text != self.polkit_typed;
        self.polkit_typed = text;
        self.polkit_cursor = cursor;
        self.polkit_anchor = anchor;
        self.polkit_history = history;
        changed
    }

    fn reset_polkit_caret_blink(&mut self) {
        self.polkit_field.reset_caret_blink(unix_millis_now());
    }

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
                self.clear_polkit_input();
                self.polkit_secret_visible = false;
                self.polkit_details_open = FoldTween::new(false);
                self.polkit_focus = true;
                self.polkit_shake_at = None;
                self.polkit_closing = None;
                self.polkit_last_frame = None;
                self.polkit_pressed = None;
                if self.polkit_surface.is_none() {
                    if let Err(err) = self.ensure_polkit_surface() {
                        self.polkit_error = Some(err.clone());
                        atomical::log_error!("Bwliss: could not create polkit surface: {err}");
                    }
                }
                atomical::log_prod!("Bwliss: polkit authentication requested");
            }
            if next.open && next.prompting && !prev.prompting {
                self.clear_polkit_input();
                self.polkit_focus = true;
            }
            if next.identity_index != prev.identity_index {
                self.clear_polkit_input();
            }
            if !next.error_text.is_empty() && next.error_text != prev.error_text {
                self.clear_polkit_input();
                self.polkit_shake_at = Some(now);
                self.polkit_focus = true;
            }
            if next.open && next.granted && !prev.granted {
                atomical::log_prod!("Bwliss: polkit authorised");
            }
            if !next.open && prev.open {
                self.clear_polkit_input();
                self.polkit_secret_visible = false;
                self.polkit_pressed = None;
                self.polkit_closing = Some(prev);
                self.polkit_last_frame = Some(now);
                self.polkit_shake_at = None;
            }
            if let Some(surface) = self.polkit_surface.as_mut() {
                surface
                    .layer
                    .set_keyboard_interactivity(if !next.open || next.granted {
                        KeyboardInteractivity::None
                    } else {
                        KeyboardInteractivity::Exclusive
                    });
                surface.layer.commit();
                surface.ui = None;
            }
        }
        let editing = self.polkit_snapshot.open
            && !self.polkit_snapshot.granted
            && !self.polkit_snapshot.busy
            && self.polkit_focus;
        if editing && self.polkit_field.tick_caret(unix_millis_now()) {
            changed = true;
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
        self.track_fractional_surface(&wl_surface);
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
        self.polkit_progress = 0.0;
        self.polkit_closing = None;
        self.dirty_polkit = false;
        self.polkit_error = None;
        self.polkit_last_frame = None;
    }

    /// Keep the Details fold tween's motion scale and reduced-motion flag in
    /// sync with the live look/preferences.
    fn sync_polkit_details_motion(&mut self) {
        let scale = self.look.motion_scale;
        self.polkit_details_open.scale = if scale.is_finite() {
            scale.max(0.01)
        } else {
            1.0
        };
        self.polkit_details_open.reduced_motion =
            self.motion.reduced || !scale.is_finite() || scale <= 0.01;
    }

    pub(super) fn set_polkit_scale(&mut self, scale: f64) {
        if let Some(surface) = self.polkit_surface.as_mut() {
            let (w, h) = (surface.logical_w, surface.logical_h);
            if (surface.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, surface.layer.wl_surface(), w, h)
            {
                return;
            }
            surface.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, surface.layer.wl_surface(), w, h, scale);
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
                self.clear_polkit_input();
                self.polkit_pressed = None;
            }
            Keysym::Return | Keysym::KP_Enter => {
                if !self.polkit_snapshot.busy && !self.polkit_typed.is_empty() {
                    self.polkit.submit(self.polkit_typed.clone());
                    self.clear_polkit_input();
                    self.polkit_focus = true;
                }
            }
            Keysym::Tab => {
                let count = self.polkit_snapshot.identities.len();
                if count > 1 && !self.polkit_snapshot.busy {
                    let next = (self.polkit_snapshot.identity_index + 1) % count;
                    self.polkit.pick_identity(next);
                    self.clear_polkit_input();
                    self.polkit_focus = true;
                }
            }
            _ => {
                if self.polkit_snapshot.busy {
                    return;
                }
                let mut edit = self.polkit_edit();
                if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(512)) {
                    self.store_polkit_edit(edit);
                    if outcome.handled {
                        self.reset_polkit_caret_blink();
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
                    self.clear_polkit_input();
                    self.polkit_focus = true;
                }
            }
            PolkitUiHit::Cancel => {
                self.polkit.cancel();
                self.clear_polkit_input();
            }
            PolkitUiHit::ToggleSecret => {
                self.polkit_secret_visible = !self.polkit_secret_visible;
                self.polkit_focus = true;
            }
            PolkitUiHit::PickIdentity(index) => {
                self.polkit.pick_identity(index);
                self.clear_polkit_input();
                self.polkit_focus = true;
            }
            PolkitUiHit::ToggleDetails => {
                self.sync_polkit_details_motion();
                self.polkit_details_open.toggle();
                // Measure the next frame from the toggle so idling before a
                // toggle never turns into a large first-step jump.
                self.polkit_last_frame = Some(Instant::now());
            }
            PolkitUiHit::KeyChar(ch) => {
                if !self.polkit_snapshot.busy && !ch.is_control() {
                    let mut edit = self.polkit_edit();
                    if let Some(outcome) = self.apply_text_input_event(
                        &mut edit,
                        &KeyEvent {
                            time: 0,
                            raw_code: 0,
                            keysym: Keysym::NoSymbol,
                            utf8: Some(ch.to_string()),
                        },
                        Some(512),
                    ) {
                        self.store_polkit_edit(edit);
                        if outcome.handled {
                            self.reset_polkit_caret_blink();
                        }
                    }
                }
            }
            PolkitUiHit::Backspace => {
                let mut edit = self.polkit_edit();
                if let Some(outcome) = self.apply_text_input_event(
                    &mut edit,
                    &KeyEvent {
                        time: 0,
                        raw_code: 0,
                        keysym: Keysym::BackSpace,
                        utf8: None,
                    },
                    Some(512),
                ) {
                    self.store_polkit_edit(edit);
                    if outcome.handled {
                        self.reset_polkit_caret_blink();
                    }
                }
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
        if !surface.configured || !self.polkit_snapshot.open {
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
                self.reset_polkit_caret_blink();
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
        if !configured {
            return;
        }
        let now = Instant::now();
        let dt = self.polkit_last_frame.map_or(0.0, |at| {
            now.saturating_duration_since(at)
                .as_secs_f32()
                .clamp(0.0, 0.1)
        });
        self.polkit_last_frame = Some(now);
        let modal_dt = glint::modal::modal_dt(dt, self.look.motion_scale, self.motion.reduced);
        self.polkit_progress = glint::modal::advance_modal(self.polkit_progress, open, modal_dt);
        if !open && self.polkit_progress == 0.0 {
            self.destroy_polkit_surface();
            return;
        }
        let frame = glint::modal::ModalFrame::new(self.polkit_progress);
        let modal_active = self.polkit_progress != if open { 1.0 } else { 0.0 };
        self.sync_polkit_details_motion();
        let details_active = self.polkit_details_open.advance(dt);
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
        let now_ms = unix_millis_now();
        self.sync_polkit_field(now_ms);
        let field_active = self
            .polkit_field
            .animating(now_ms, &crate::lockscreen::auth_field_metrics(&self.look));
        let snapshot = self
            .polkit_closing
            .as_ref()
            .unwrap_or(&self.polkit_snapshot);
        let mut ui = build_polkit_ui_with_field(
            snapshot,
            &self.polkit_field,
            now_ms,
            self.polkit_focus,
            shake,
            self.polkit_details_open.eased(),
            self.motion.theme(),
            &self.look,
            width,
            height,
        );
        // Success morph (icon slide + "Authenticated") runs inside the
        // grant-hold window; keep repainting until it settles.
        let success_active = self.polkit_snapshot.granted
            && self
                .polkit_snapshot
                .granted_at_ms
                .is_some_and(|at| now_ms.saturating_sub(at) < 700);
        let scene = polkit_modal_scene(&mut ui, frame);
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
                self.dirty_polkit = modal_active
                    || shake_active
                    || details_active
                    || field_active
                    || success_active;
                self.polkit_error = None;
                if let Some(surface) = self.polkit_surface.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        atomical::log_prod!("Bwliss: polkit surface presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.polkit_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: polkit render failed: {message}");
                    self.polkit_error = Some(message);
                }
                self.dirty_polkit = false;
            }
        }
    }
}
