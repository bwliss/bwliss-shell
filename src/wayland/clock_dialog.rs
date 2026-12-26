// SPDX-License-Identifier: MPL-2.0
//! Clock dialog surface, tabs and input.

use super::*;

impl App {
    pub(super) fn clock_dialog_anchor(&self) -> Option<Rect> {
        let model = self.bar_hover_model();
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        if let Some(rect) = layout.clock {
            return Some(self.bar_rect_to_screen(rect));
        }
        let metrics = bar_surface_metrics(&self.look);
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
        // Pomodoro lengths/auto-start come from prefs each open so
        // settings changes apply without a shell restart.
        let pomo_focus_min = bwliss_shell::prefs_schema::current_number_with(
            &self.look,
            &self.prefs.extra,
            "pomodoroFocus",
        )
        .unwrap_or(25.0)
        .clamp(5.0, 90.0);
        let pomo_break_min = bwliss_shell::prefs_schema::current_number_with(
            &self.look,
            &self.prefs.extra,
            "pomodoroBreak",
        )
        .unwrap_or(5.0)
        .clamp(1.0, 30.0);
        self.clock_state.pomo_focus_secs = pomo_focus_min * 60.0;
        self.clock_state.pomo_break_secs = pomo_break_min * 60.0;
        self.clock_state.pomo_auto_start = bwliss_shell::prefs_schema::current_bool_with(
            &self.look,
            &self.prefs.extra,
            "clockPomodoroAutoStart",
        )
        .unwrap_or(false);
        if !self.clock_state.pomo_running {
            self.clock_state.pomo_remaining_secs = if self.clock_state.pomo_focus {
                self.clock_state.pomo_focus_secs
            } else if self.clock_state.pomo_round >= self.clock_state.pomo_rounds {
                self.clock_state.pomo_break_secs * 3.0
            } else {
                self.clock_state.pomo_break_secs
            };
        }
        self.clock_state.reset_on_open(self.clock_now());
        if let Some(surface) = self.clock_dialog.as_mut() {
            surface.closing_at = None;
            surface.shown_at = Instant::now();
            self.dirty_clock_dialog = true;
            return;
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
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
                atomical::log_error!("Bwliss: could not create clock dialog surface: {err}");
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
                    atomical::log_error!("Bwliss: could not create clock dialog target: {err}");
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
        });
        self.dirty_clock_dialog = true;
        atomical::log_prod!("Bwliss: clock dialog opened");
    }

    pub(super) fn destroy_clock_dialog(&mut self) {
        if let Some(mut surface) = self.clock_dialog.take() {
            drop(surface.target.take());
            drop(surface.layer);
            atomical::log_prod!("Bwliss: clock dialog closed");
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
        let caret_changed = self.clock_state.update_caret_blink();
        let changed = self
            .clock_state
            .tick(dt, now, &self.look, self.motion.reduced)
            || caret_changed;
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
        let metrics = bar_surface_metrics(&self.look);
        let bar_offset = metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px();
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
        let panel_face = ui.panel;
        let anchor = popup_morph_origin(anchor, panel_face, &self.look);
        let base_scene = ui.scene.clone();
        let sliding_content = ui.sliding_content.clone();
        let under_content = ui.under_content.clone();
        if let Some(surface) = self.clock_dialog.as_mut() {
            surface.ui = Some(ui);
        }
        let (scene, animating, finished_close) = clock_entrance_frame(
            base_scene.clone(),
            panel_face,
            anchor,
            shown_at,
            closing_at,
            Instant::now(),
            &self.look,
            self.motion.reduced,
        );
        let (scene, animating) = if animating {
            if let Some(content) = sliding_content.as_ref() {
                let mut combined = base_scene;
                // Saved under-layer first, then the chooser layer (entrance
                // compositing is single-scene, so painter order between
                // layers is only approximate for the 320ms entrance).
                if let Some(under) = under_content.as_ref() {
                    combined.append_transformed(under, (0.0, 0.0), 1.0);
                }
                combined.append_transformed(content, (0.0, 0.0), 1.0);
                // `append_transformed` drops the source clip; restore it so
                // the entrance transform below carries a transformed
                // viewport clip instead of letting the page layer spill.
                combined.clip = content.clip;
                let (combined, animating, _) = clock_entrance_frame(
                    combined,
                    panel_face,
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
        // Ripples are baked into the painted content (parent-bound), so no
        // overlay pass here; `is_animating` keeps frames coming while the
        // tween runs.
        let outcome = self.clock_dialog.as_mut().and_then(|surface| {
            surface.target.as_mut().map(|target| {
                if let Some(content) = sliding_content.as_ref().filter(|_| !animating) {
                    // Base panel, saved under-layer, chooser layer — painter
                    // order across layers, each clipped to the viewport.
                    match under_content.as_ref() {
                        Some(under) => self
                            .renderer
                            .render_layers(target, &[&scene, under, content]),
                        None => self.renderer.render_layers(target, &[&scene, content]),
                    }
                } else {
                    self.renderer.render(target, &scene)
                }
            })
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_clock_dialog = animating || self.clock_state.is_animating();
                self.clock_dialog_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.clock_dialog_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: clock dialog render failed: {message}");
                    self.clock_dialog_error = Some(message);
                }
                self.dirty_clock_dialog = false;
            }
        }
    }

    pub(super) fn set_clock_dialog_scale(&mut self, scale: f64) {
        if let Some(surface) = self.clock_dialog.as_mut() {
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
            self.dirty_clock_dialog = true;
        }
    }

    pub(super) fn clock_dialog_key(&mut self, event: &KeyEvent) {
        if event.keysym == Keysym::Escape {
            // Escape first slides the World chooser back down, as in Lucid;
            // dismissal waits for the slide to finish.
            if self.clock_state.tab == ClockTab::World && self.clock_state.world_open {
                self.clock_state.activate(
                    ClockHit::WorldCloseSearch,
                    self.clock_now(),
                    self.motion.reduced,
                );
                self.dirty_clock_dialog = true;
                return;
            }
            if self.clock_state.tab == ClockTab::World && self.clock_state.world_searching {
                // Already leaving: swallow Escape so the exit plays out.
                self.dirty_clock_dialog = true;
                return;
            }
            self.close_clock_dialog();
            return;
        }
        if self.clock_state.tab == ClockTab::World && self.clock_state.world_open {
            match event.keysym {
                Keysym::Return | Keysym::KP_Enter => {
                    if let Some(tz) = self.clock_state.world_results(1).into_iter().next() {
                        if let Some(zones_csv) = self.clock_state.activate(
                            ClockHit::WorldAddZone(tz),
                            self.clock_now(),
                            self.motion.reduced,
                        ) {
                            self.save_look_preference(
                                "clockWorldZones",
                                serde_json::Value::String(zones_csv),
                            );
                        }
                        self.dirty_clock_dialog = true;
                    }
                }
                _ => {
                    let mut edit = self.clock_state.world_edit();
                    if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(48)) {
                        let changed = self.clock_state.store_world_edit(edit);
                        if outcome.handled {
                            self.clock_state.reset_caret_blink();
                        }
                        if changed || outcome.handled {
                            self.dirty_clock_dialog = true;
                        }
                    }
                }
            }
            return;
        }
        if self.clock_state.tab == ClockTab::World
            && event.keysym == Keysym::N
            && !self.ctrl_pressed
            && !self.alt_pressed
        {
            self.clock_state.activate(
                ClockHit::WorldToggleSearch,
                self.clock_now(),
                self.motion.reduced,
            );
            self.dirty_clock_dialog = true;
            return;
        }
        if self.clock_state.tab == ClockTab::Calendar {
            match event.keysym {
                Keysym::Return | Keysym::KP_Enter => {
                    if self.clock_state.add_reminder() {
                        self.dirty_clock_dialog = true;
                    }
                }
                _ => {
                    let mut edit = self.clock_state.draft_edit();
                    if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(80)) {
                        let changed = self.clock_state.store_draft_edit(edit);
                        if outcome.handled {
                            self.clock_state.draft_focused = true;
                            self.clock_state.reset_caret_blink();
                        }
                        if changed || outcome.handled {
                            self.dirty_clock_dialog = true;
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
                if self.clock_state.tab == ClockTab::World
                    && self.clock_state.update_world_drag(x, self.motion.reduced)
                {
                    self.dirty_clock_dialog = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                self.clock_state.hover = None;
                self.clock_state.pressed = None;
                self.clock_state.cancel_world_drag(self.motion.reduced);
                self.dirty_clock_dialog = true;
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                self.clock_state.hover = Some(hit.clone());
                self.clock_state.pressed = Some(hit.clone());
                if self.clock_state.tab == ClockTab::World
                    && matches!(hit, ClockHit::WorldAddZone(_) | ClockHit::WorldGrid)
                {
                    let page_w = self
                        .clock_dialog
                        .as_ref()
                        .and_then(|s| s.ui.as_ref())
                        .map_or(0.0, |ui| ui.vp.w);
                    self.clock_state.begin_world_drag(x, page_w);
                }
                // Baked ripple: capture hit + local press point; paint
                // draws it into the parent element every frame.
                let entry = self
                    .clock_dialog
                    .as_ref()
                    .and_then(|s| s.ui.as_ref())
                    .and_then(|ui| ui.hit_entry(x, y));
                if let Some((rect, ripple_hit)) = entry {
                    if !matches!(ripple_hit, ClockHit::Outside | ClockHit::Panel) {
                        self.clock_state.start_ripple(
                            ripple_hit,
                            (x - rect.x, y - rect.y),
                            self.motion.reduced,
                            self.look.ms(1000.0) / 1000.0,
                        );
                    }
                }
                self.dirty_clock_dialog = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.clock_state.pressed.take();
                // A moved paging drag suppresses the press/release click so
                // dragging over a chip never adds that zone.
                if self.clock_state.world_pager.drag_offset().abs() > self.look.dp(6.0) {
                    let page_w = self
                        .clock_dialog
                        .as_ref()
                        .and_then(|s| s.ui.as_ref())
                        .map_or(0.0, |ui| ui.vp.w);
                    if self.clock_state.end_world_drag(
                        self.look.dp(48.0),
                        page_w,
                        self.motion.reduced,
                    ) {
                        self.dirty_clock_dialog = true;
                    }
                    self.clock_state.cancel_world_drag(self.motion.reduced);
                    self.dirty_clock_dialog = true;
                    return;
                }
                self.clock_state.cancel_world_drag(self.motion.reduced);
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
                let notches = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                let now = Instant::now();
                if self
                    .step_wheel_at
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(350))
                {
                    self.step_wheel_accum = 0.0;
                }
                self.step_wheel_at = Some(now);
                let (steps, remainder) =
                    glint::scroll::accumulate_steps(self.step_wheel_accum, notches);
                self.step_wheel_accum = remainder;
                if steps != 0 && self.clock_state.tab == ClockTab::Calendar {
                    self.clock_state.page_month(steps, self.motion.reduced);
                    self.dirty_clock_dialog = true;
                } else if steps != 0
                    && self.clock_state.tab == ClockTab::Timer
                    && self.clock_state.focused_timer.is_none()
                {
                    let step = if self.clock_state.timer_setup_secs >= 600 {
                        60
                    } else {
                        30
                    };
                    self.clock_state.activate(
                        ClockHit::TimerSetupDelta(-(steps.signum() as i64) * step),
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
