// SPDX-License-Identifier: LicenseRef-Unknown
//! Clock dialog surface, tabs and input.

use super::*;

impl App {

    pub(super) fn clock_dialog_anchor(&self) -> Option<Rect> {
        let model = self.bar_hover_model();
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        if let Some(rect) = layout.clock {
            return Some(self.bar_rect_to_screen(rect));
        }
        let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
        Some(self.bar_rect_to_screen(Rect {
            x: (model.width - 140.0) * 0.5,
            y: 0.0,
            w: 140.0,
            h: metrics.strip_height.min(metrics.layer_height),
        }))
    }

    pub(super) fn clock_now(&self) -> widgets::DateTime {
        let unix = unix_now_secs();
        widgets::DateTime::from_unix(unix, widgets::local_utc_offset_minutes(unix))
    }

    pub(super) fn toggle_clock_dialog(&mut self) {
        if self
            .clock_dialog
            .as_ref()
            .is_some_and(|s| s.closing_at.is_none())
        {
            self.close_clock_dialog();
        } else {
            self.open_clock_dialog();
        }
    }

    pub(super) fn open_clock_dialog(&mut self) {
        self.close_control_centre();
        self.close_media_dialog();
        self.close_tray_overlay();
        self.close_launcher();
        self.destroy_screenshot_surface();
        self.clock_state.sync_zones(&self.look.clock_world_zones);
        self.clock_state.reset_on_open(self.clock_now());
        if let Some(surface) = self.clock_dialog.as_mut() {
            surface.closing_at = None;
            surface.shown_at = Instant::now();
            self.dirty_clock_dialog = true;
            return;
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-clock"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let wgpu_surface = match self.renderer.create_surface(display_handle, window_handle) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("Bwliss: could not create clock dialog surface: {err}");
                return;
            }
        };
        if let Ok(true) = self.renderer.ensure_adapter_for_surface(&wgpu_surface) {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1280, 800));
        let target =
            match self
                .renderer
                .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            {
                Ok(t) => t,
                Err(err) => {
                    eprintln!("Bwliss: could not create clock dialog target: {err}");
                    return;
                }
            };
        self.clock_dialog = Some(ClockDialogSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            shown_at: Instant::now(),
            closing_at: None,
            ui: None,
            ripple: None,
        });
        self.dirty_clock_dialog = true;
        eprintln!("Bwliss: clock dialog opened");
    }

    pub(super) fn destroy_clock_dialog(&mut self) {
        if let Some(mut surface) = self.clock_dialog.take() {
            drop(surface.target.take());
            drop(surface.layer);
            eprintln!("Bwliss: clock dialog closed");
        }
        self.dirty_clock_dialog = false;
        self.clock_dialog_error = None;
    }

    pub(super) fn close_clock_dialog(&mut self) {
        if self.motion.reduced {
            self.destroy_clock_dialog();
            return;
        }
        if let Some(surface) = self.clock_dialog.as_mut() {
            if surface.closing_at.is_none() {
                surface.closing_at = Some(Instant::now());
                surface
                    .layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
                if let Ok(region) = Region::new(&self.compositor_state) {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            self.dirty_clock_dialog = true;
        } else {
            self.dirty_clock_dialog = false;
        }
    }

    pub(super) fn tick_clock_dialog(&mut self, dt: f32) {
        let now = self.clock_now();
        let active = self.clock_dialog.is_some();
        let changed = self
            .clock_state
            .tick(dt, now, &self.look, self.motion.reduced);
        if active
            && (changed
                || self
                    .clock_dialog
                    .as_ref()
                    .is_some_and(|s| s.closing_at.is_some()))
        {
            self.dirty_clock_dialog = true;
        }
    }

    pub(super) fn render_clock_dialog(&mut self) {
        let (configured, width, height, shown_at, closing_at) = match self.clock_dialog.as_ref() {
            Some(s) => (
                s.configured,
                s.logical_w as f32,
                s.logical_h as f32,
                s.shown_at,
                s.closing_at,
            ),
            None => {
                self.dirty_clock_dialog = false;
                return;
            }
        };
        if !configured {
            return;
        }
        let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
        let bar_offset =
            metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px();
        let anchor = self.clock_dialog_anchor();
        let ui = build_clock_dialog(
            &self.clock_state,
            self.clock_now(),
            self.weather.as_ref(),
            self.motion.theme(),
            &self.look,
            width,
            height,
            anchor,
            bar_offset,
        );
        let base_scene = ui.scene.clone();
        let mut sliding_content = ui.sliding_content.clone();
        if let Some(surface) = self.clock_dialog.as_mut() {
            surface.ui = Some(ui);
        }
        let (scene, animating, finished_close) = clock_entrance_frame(
            base_scene.clone(),
            anchor,
            shown_at,
            closing_at,
            Instant::now(),
            &self.look,
            self.motion.reduced,
        );
        let (mut scene, animating) = if animating {
            if let Some(content) = sliding_content.as_ref() {
                let mut combined = base_scene;
                combined.append_transformed(content, (0.0, 0.0), 1.0);
                let (combined, animating, _) = clock_entrance_frame(
                    combined,
                    anchor,
                    shown_at,
                    closing_at,
                    Instant::now(),
                    &self.look,
                    self.motion.reduced,
                );
                (combined, animating)
            } else {
                (scene, animating)
            }
        } else {
            (scene, animating)
        };
        if finished_close {
            self.destroy_clock_dialog();
            return;
        }
        let mut ripple_active = false;
        if !self.motion.reduced && !animating {
            if let Some(ripple) = self.clock_dialog.as_ref().and_then(|surface| surface.ripple) {
                let tint = render_rgb(self.motion.theme().on_surface, 1.0);
                ripple_active = if let Some(content) = sliding_content.as_mut() {
                    ripple.draw(content, tint, &self.look)
                } else {
                    ripple.draw(&mut scene, tint, &self.look)
                };
            }
        }
        let outcome = self.clock_dialog.as_mut().and_then(|surface| {
            surface.target.as_mut().map(|target| {
                if let Some(content) = sliding_content.as_ref().filter(|_| !animating) {
                    self.renderer.render_layers(target, &[&scene, content])
                } else {
                    self.renderer.render(target, &scene)
                }
            })
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_clock_dialog = animating || ripple_active || self.clock_state.is_animating();
                self.clock_dialog_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.clock_dialog_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: clock dialog render failed: {message}");
                    self.clock_dialog_error = Some(message);
                }
                self.dirty_clock_dialog = false;
            }
        }
    }

    pub(super) fn set_clock_dialog_scale(&mut self, scale: f64) {
        if let Some(surface) = self.clock_dialog.as_mut() {
            if (surface.scale - scale).abs() < f64::EPSILON {
                return;
            }
            surface.scale = scale;
            surface
                .layer
                .wl_surface()
                .set_buffer_scale(scale.round().max(1.0) as i32);
            let (w, h) = (surface.logical_w, surface.logical_h);
            let device = self.renderer.device();
            if let Some(target) = surface.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_clock_dialog = true;
        }
    }

    pub(super) fn clock_dialog_key(&mut self, event: &KeyEvent) {
        if event.keysym == Keysym::Escape {
            self.close_clock_dialog();
            return;
        }
        if self.clock_state.tab == ClockTab::Calendar {
            match event.keysym {
                Keysym::BackSpace => {
                    self.clock_state.draft_title.pop();
                    self.dirty_clock_dialog = true;
                }
                Keysym::Return => {
                    if self.clock_state.add_reminder() {
                        self.dirty_clock_dialog = true;
                    }
                }
                _ => {
                    if let Some(text) = event.utf8.as_deref() {
                        if !self.ctrl_pressed && !self.alt_pressed {
                            let mut added = false;
                            for ch in text.chars() {
                                if !ch.is_control()
                                    && self.clock_state.draft_title.chars().count() < 80
                                {
                                    self.clock_state.draft_title.push(ch);
                                    added = true;
                                }
                            }
                            if added {
                                self.dirty_clock_dialog = true;
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn clock_dialog_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        if self
            .clock_dialog
            .as_ref()
            .is_some_and(|s| s.closing_at.is_some())
        {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let hit = self
            .clock_dialog
            .as_ref()
            .and_then(|s| s.ui.as_ref())
            .map_or(ClockHit::Outside, |ui| ui.hit(x, y));
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let next = Some(hit);
                if self.clock_state.hover != next {
                    self.clock_state.hover = next;
                    self.dirty_clock_dialog = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                self.clock_state.hover = None;
                self.clock_state.pressed = None;
                self.dirty_clock_dialog = true;
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                self.clock_state.hover = Some(hit.clone());
                self.clock_state.pressed = Some(hit);
                if let Some(surface) = self.clock_dialog.as_mut() {
                    surface.ripple = surface.ui.as_ref().and_then(|ui| ui.ripple_at(x, y, &self.look));
                }
                self.dirty_clock_dialog = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.clock_state.pressed.take();
                if pressed.as_ref() == Some(&hit) {
                    if hit == ClockHit::Outside {
                        self.close_clock_dialog();
                    } else if let Some(zones_csv) =
                        self.clock_state
                            .activate(hit, self.clock_now(), self.motion.reduced)
                    {
                        self.save_look_preference(
                            "clockWorldZones",
                            serde_json::Value::String(zones_csv),
                        );
                    }
                }
                self.dirty_clock_dialog = true;
            }
            PointerEventKind::Axis { vertical, .. } => {
                let delta = if vertical.discrete != 0 {
                    vertical.discrete
                } else if vertical.value120 != 0 {
                    vertical.value120 / 120
                } else if vertical.absolute.abs() > 1.0 {
                    vertical.absolute.signum() as i32
                } else {
                    0
                };
                if delta != 0 && self.clock_state.tab == ClockTab::Calendar {
                    self.clock_state
                        .page_month(delta.signum(), self.motion.reduced);
                    self.dirty_clock_dialog = true;
                } else if delta != 0
                    && self.clock_state.tab == ClockTab::Timer
                    && self.clock_state.focused_timer.is_none()
                {
                    let step = if self.clock_state.timer_setup_secs >= 600 {
                        60
                    } else {
                        30
                    };
                    self.clock_state.activate(
                        ClockHit::TimerSetupDelta(-(delta.signum() as i64) * step),
                        self.clock_now(),
                        self.motion.reduced,
                    );
                    self.dirty_clock_dialog = true;
                }
            }
            _ => {}
        }
    }
}
