// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar surface geometry, auto-hide, model, spotlight input region and pointer handling.

use super::*;

impl App {

    pub(super) fn refresh_clock(&mut self) {
        self.clock.last_fetch = Instant::now();
        let tokens = run_date("+%H %M %S %Y %m %d %u");
        let next = tokens
            .as_deref()
            .and_then(|raw| format_clock_fields(raw, &self.look));
        let (time, date, clock) = next.unwrap_or_else(|| {
            (
                "--:--".to_owned(),
                String::new(),
                BarClock {
                    hour: "--".to_owned(),
                    minute: "--".to_owned(),
                    ampm: String::new(),
                    ..BarClock::default()
                },
            )
        });
        if time != self.clock.time || date != self.clock.date || clock != self.clock.clock {
            self.clock.time = time;
            self.clock.date = date;
            self.clock.clock = clock;
            self.dirty_bar = true;
        }
    }

    pub(super) fn tick_bar_auto_hide(&mut self, now: Instant, dt: f32) {
        if !self.look.bar.auto_hide {
            if self.bar.hide_progress != 0.0 || self.bar.hide_to != 0.0 {
                self.bar.hide_progress = 0.0;
                self.bar.hide_to = 0.0;
                self.bar.hide_from = 0.0;
                self.bar.hide_elapsed = 0.0;
                self.dirty_bar = true;
            }
            return;
        }
        let pointer_hold = self.bar.revealed
            || self.bar.hover.is_some()
            || self.bar.pressed.is_some()
            || self
                .bar
                .leave_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(450))
            || self.settings_is_visible()
            || self.launcher.is_some()
            || self.control_centre.is_some()
            || self.notifications_open
            || self.media_dialog.is_some()
            || self.clock_dialog.is_some()
            || self.tray_surface.is_some();
        let target = if pointer_hold { 0.0 } else { 1.0 };
        if (self.bar.hide_to - target).abs() > 0.001 {
            self.bar.hide_from = self.bar.hide_progress;
            self.bar.hide_to = target;
            self.bar.hide_elapsed = 0.0;
            self.bar.hide_duration = if target > 0.5 { 0.24 } else { 0.19 };
        }
        if (self.bar.hide_progress - self.bar.hide_to).abs() > 0.001 {
            if self.motion.reduced || self.bar.hide_duration <= 0.0 {
                self.bar.hide_progress = self.bar.hide_to;
                self.bar.hide_elapsed = self.bar.hide_duration;
            } else {
                self.bar.hide_elapsed =
                    (self.bar.hide_elapsed + dt.max(0.0)).min(self.bar.hide_duration);
                let t = (self.bar.hide_elapsed / self.bar.hide_duration).clamp(0.0, 1.0);
                let eased = if self.bar.hide_to > self.bar.hide_from {
                    crate::render::paint::cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15)
                } else {
                    crate::render::paint::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
                };
                self.bar.hide_progress =
                    self.bar.hide_from + (self.bar.hide_to - self.bar.hide_from) * eased;
                if t >= 1.0 {
                    self.bar.hide_progress = self.bar.hide_to;
                }
            }
            self.dirty_bar = true;
        }
    }

    pub(super) fn bar_hover_model(&self) -> BarModel {
        let mut model = BarModel::new(self.bar.logical_w as f32, self.prefs.compact_bar);
        model.workspaces = self.workspace_bar.clone();
        model.status = bar_status_from(&self.status);
        model.media = bar_media_from(&self.status);
        model.media_art = self.media_art_asset.clone();
        model.tray = self.tray_items.clone();
        model.notif_unread = self.notify_snapshot.unread_count;
        model.notif_critical = self
            .notify_snapshot
            .history
            .iter()
            .take(self.notify_snapshot.unread_count as usize)
            .any(|notification| notification.urgency == bwliss_shell::notify::Urgency::Critical);
        model.notif_dnd = self.notify_snapshot.dnd;
        model.clock = Some(self.clock.clock.clone());
        model.weather = self.weather.clone();
        model.keyboard_layout = self.keyboard_layout.clone();
        model.active_window = self
            .kit_windows
            .iter()
            .find(|client| client.focused && !client.minimized)
            .and_then(|client| client.title.clone())
            .map(|title| title.trim().to_owned())
            .filter(|title| !title.is_empty());
        model.privacy_active = self.recording.state.active()
            || self.screenshot.is_some()
            || self.screenshot_freeze.is_some();
        model
    }

    pub(super) fn bar_model(&self) -> BarModel {
        let mut model = self.bar_hover_model();
        model.hover = self.bar.hover;
        model.pressed = self.bar.pressed;
        model.time = self.clock.time.clone();
        model.date = self.clock.date.clone();
        model.mark_tint = self.motion.theme().logo_tint(self.prefs.logo_color);
        model
    }

    pub(super) fn bar_media(&self) -> Option<BarMedia> {
        bar_media_from(&self.status)
    }

    pub(super) fn adapter_label(&self) -> String {
        let summary = self.renderer.adapter_summary();
        format!("{} ({:?})", summary.name, summary.device_type)
    }

    /// The first output's integer scale factor, for seeding a surface's
    /// buffer scale before its `enter`/`preferred_buffer_scale` event
    /// arrives. Without this a HiDPI surface's first presented frame is a
    /// logical-size buffer the compositor must upscale.
    pub(super) fn screen_scale(&self) -> f64 {
        for output in self.output_state.outputs() {
            if let Some(info) = self.output_state.info(&output) {
                let scale = info.scale_factor.max(1) as f64;
                if scale.is_finite() && scale >= 1.0 {
                    return scale;
                }
            }
        }
        1.0
    }

    pub(super) fn screen_logical_size(&self) -> Option<(u32, u32)> {
        for output in self.output_state.outputs() {
            let Some(info) = self.output_state.info(&output) else {
                continue;
            };
            if let Some((w, h)) = info.logical_size {
                if w > 0 && h > 0 {
                    return Some((w as u32, h as u32));
                }
            }
            if let Some(mode) = info.modes.iter().find(|mode| mode.current) {
                let scale = info.scale_factor.max(1) as u32;
                let w = (mode.dimensions.0.max(1) as u32) / scale;
                let h = (mode.dimensions.1.max(1) as u32) / scale;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
        }
        None
    }

    /// Nominal 1180×800, shrunk to the output work area when the display is
    /// smaller; the 720×520 minimum stays the floor.
    pub(super) fn initial_settings_size(&self) -> (u32, u32) {
        let Some((screen_w, screen_h)) = self.screen_logical_size() else {
            return (SETTINGS_DEFAULT_W, SETTINGS_DEFAULT_H);
        };
        let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
        let bar_reserved = (metrics.top_margin + metrics.exclusive_zone).ceil() as u32;
        let decor = 40u32;
        let avail_w = screen_w.saturating_sub(24);
        let avail_h = screen_h.saturating_sub(bar_reserved + decor);
        let min_w = SETTINGS_MIN_W.min(screen_w.max(1));
        let min_h = SETTINGS_MIN_H.min(screen_h.max(1));
        let width = SETTINGS_DEFAULT_W.min(avail_w.max(1)).max(min_w);
        let height = SETTINGS_DEFAULT_H.min(avail_h.max(1)).max(min_h);
        (width, height)
    }

    pub(super) fn dispatch_workspace_view(&mut self, id: u32) {
        match self.workspaces.dispatch_view(id) {
            DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
            DispatchOutcome::Unavailable => {
                eprintln!("Bwliss: workspace {id} click ignored: Kit IPC is unavailable");
            }
            DispatchOutcome::Failed => {
                eprintln!("Bwliss: workspace {id} click ignored: could not start view worker");
            }
        }
    }

    pub(super) fn cycle_workspace(&mut self, direction: i32) {
        let count = full_workspace_slot_count(&self.workspace_bar, &self.look) as i32;
        if count <= 0 {
            return;
        }
        let current = self
            .workspace_bar
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map_or(1, |workspace| workspace.id as i32);
        let mut next = current + direction;
        if next < 1 {
            next = count;
        }
        if next > count {
            next = 1;
        }
        self.dispatch_workspace_view(next as u32);
    }

    pub(super) fn render_bar(&mut self) {
        // Layer surfaces must not attach a buffer until the configure that
        // follows the initial commit or any set_size commit has arrived.
        if !self.bar.configured {
            return;
        }
        let model = self.bar_model();
        let anim = self.motion.bar.snapshot();
        let base_scene =
            bar_scene_animated_with_look(&model, self.motion.theme(), &anim, &self.look);
        let scene = if self.look.bar.auto_hide && self.bar.hide_progress > 0.001 {
            let shift = self.bar.hide_progress * (self.bar.logical_h as f32);
            let shift_y = if self.look.bar.position == "bottom" {
                shift
            } else {
                -shift
            };
            let mut shifted = Scene::new([0.0; 4]);
            shifted.append_scaled_transformed(
                &base_scene,
                (0.0, 0.0),
                1.0,
                (0.0, shift_y),
                1.0 - 0.1 * self.bar.hide_progress,
            );
            shifted
        } else {
            base_scene
        };
        self.update_bar_input_region(&anim);
        let Some(target) = self.bar.target.as_mut() else {
            return;
        };
        match self.renderer.render(target, &scene) {
            Ok(RenderOutcome::Presented) => {
                self.dirty_bar = self.look.bar.auto_hide
                    && (self.bar.hide_progress - self.bar.hide_to).abs() > 0.001;
                self.bar_render_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => self.log_bar_render_error(err.to_string()),
        }
    }

    pub(super) fn log_bar_render_error(&mut self, message: String) {
        if self.bar_render_error.as_deref() != Some(message.as_str()) {
            eprintln!("Bwliss: bar render failed: {message}");
            self.bar_render_error = Some(message);
        }
    }

    /// Only the visible bar pills accept input; gaps between islands pass
    /// clicks to windows behind the bar.
    pub(super) fn update_bar_input_region(&mut self, anim: &BarAnim) {
        let model = self.bar_model();
        let rects = bar_input_rects_with_anim(&model, &self.look, anim);
        let Ok(region) = Region::new(&self.compositor_state) else {
            return;
        };
        let bar_bottom = self.look.bar.position == "bottom";
        let logical_h = self.bar.logical_h as f32;
        if self.look.bar.auto_hide && self.bar.hide_progress >= 0.99 {
            let trigger_h = self.look.dp(4.0).ceil().max(3.0) as i32;
            let w = self.bar.logical_w.max(1) as i32;
            let trigger_y = if bar_bottom {
                (self.bar.logical_h as i32 - trigger_h).max(0)
            } else {
                0
            };
            region.add(0, trigger_y, w, trigger_h);
            self.bar
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            return;
        }
        for rect in rects {
            let rect = if bar_bottom {
                Rect {
                    x: rect.x,
                    y: logical_h - (rect.y + rect.h),
                    w: rect.w,
                    h: rect.h,
                }
            } else {
                rect
            };
            let x = rect.x.floor() as i32;
            let y = rect.y.floor() as i32;
            let right = rect.right().ceil() as i32;
            let bottom = rect.bottom().ceil() as i32;
            let rect_w = right.saturating_sub(x).max(0);
            let rect_h = bottom.saturating_sub(y).max(0);
            if rect_w > 0 && rect_h > 0 {
                region.add(x, y, rect_w, rect_h);
            }
        }
        if self.look.bar.auto_hide {
            let w = self.bar.logical_w.max(1) as i32;
            let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
            let h = metrics.strip_height.ceil().max(1.0) as i32;
            let y = if bar_bottom {
                (self.bar.logical_h as i32 - h).max(0)
            } else {
                0
            };
            region.add(0, y, w, h);
        }
        self.bar
            .layer
            .wl_surface()
            .set_input_region(Some(region.wl_region()));
    }

    pub(super) fn set_bar_scale(&mut self, scale: f64) {
        if (self.bar.scale - scale).abs() < f64::EPSILON {
            return;
        }
        self.bar.scale = scale;
        let buffer_scale = scale.round().max(1.0) as i32;
        self.bar.layer.wl_surface().set_buffer_scale(buffer_scale);
        let (w, h) = (self.bar.logical_w, self.bar.logical_h);
        let device = self.renderer.device();
        if let Some(target) = self.bar.target.as_mut() {
            target.resize(device, w, h, scale);
        }
        self.dirty_bar = true;
    }

    pub(super) fn bar_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, raw_y) = (position.0 as f32, position.1 as f32);
        let y = if self.look.bar.position == "bottom" {
            self.bar.logical_h as f32 - raw_y
        } else {
            raw_y
        };
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if self.look.bar.auto_hide {
                    self.bar.revealed = true;
                    self.bar.leave_at = None;
                }
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                let play_hover = hit == Some(BarHit::Media) && self.media_bar_play_rect_hit(x, y);
                if hit != self.bar.hover || play_hover != self.bar.media_play_hover {
                    self.bar.hover = hit;
                    self.bar.media_play_hover = play_hover;
                    self.dirty_bar = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                let changed = self.bar.hover.take().is_some()
                    | self.bar.pressed.take().is_some()
                    | self.bar.media_play_hover
                    | self.bar.media_play_pressed;
                self.bar.media_play_hover = false;
                self.bar.media_play_pressed = false;
                if self.look.bar.auto_hide {
                    self.bar.revealed = false;
                    self.bar.leave_at = Some(Instant::now());
                    self.dirty_bar = true;
                }
                if changed {
                    self.dirty_bar = true;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                let play_hit = hit == Some(BarHit::Media) && self.media_bar_play_rect_hit(x, y);
                self.bar.hover = hit;
                self.bar.pressed = hit;
                self.bar.media_play_hover = play_hit;
                self.bar.media_play_pressed = play_hit;
                self.dirty_bar = true;
            }
            PointerEventKind::Press { button, .. }
                if *button == BTN_RIGHT || *button == BTN_MIDDLE =>
            {
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                self.bar.hover = hit;
                self.bar.pressed = hit;
                self.bar.media_play_pressed = false;
                self.dirty_bar = true;
                if let Some(BarHit::Tray(index)) = hit {
                    if *button == BTN_RIGHT {
                        self.tray_bar_right_click(index, x, y);
                    } else {
                        self.tray_bar_secondary(index, x, y);
                    }
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.bar.pressed.take();
                self.bar.media_play_pressed = false;
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                self.bar.hover = hit;
                self.bar.media_play_hover =
                    hit == Some(BarHit::Media) && self.media_bar_play_rect_hit(x, y);
                self.dirty_bar = true;
                if let (Some(pressed), Some(hit)) = (pressed, hit) {
                    if pressed == hit {
                        self.activate_bar_hit(hit, x, y);
                    }
                }
            }
            PointerEventKind::Release { button, .. }
                if *button == BTN_RIGHT || *button == BTN_MIDDLE =>
            {
                let pressed = self.bar.pressed.take();
                self.bar.media_play_pressed = false;
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                self.bar.hover = hit;
                self.bar.media_play_hover =
                    hit == Some(BarHit::Media) && self.media_bar_play_rect_hit(x, y);
                self.dirty_bar = true;
                if *button == BTN_RIGHT
                    && pressed == Some(BarHit::Notifications)
                    && hit == Some(BarHit::Notifications)
                {
                    let desired = !self.notify_snapshot.dnd;
                    self.save_notification_setting(
                        crate::render::paint::NotificationSetting::DoNotDisturb,
                        desired.into(),
                    );
                    eprintln!(
                        "Bwliss: notifications DND {}",
                        if desired { "on" } else { "off" }
                    );
                }
            }
            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } if self.look.bar_full() => {
                let vertical_delta = if vertical.value120 != 0 {
                    vertical.value120
                } else if vertical.discrete != 0 {
                    vertical.discrete * 120
                } else {
                    vertical.absolute.round() as i32
                };
                let horizontal_delta = if horizontal.value120 != 0 {
                    horizontal.value120
                } else if horizontal.discrete != 0 {
                    horizontal.discrete * 120
                } else {
                    horizontal.absolute.round() as i32
                };
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                if matches!(hit, Some(BarHit::Workspace(_) | BarHit::Workspaces))
                    && self.look.bar.workspaces_wheel
                    && vertical_delta != 0
                {
                    let now = Instant::now();
                    if self
                        .workspace_wheel_at
                        .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(350))
                    {
                        self.workspace_wheel_accum = 0;
                    }
                    self.workspace_wheel_at = Some(now);
                    self.workspace_wheel_accum =
                        self.workspace_wheel_accum.saturating_add(vertical_delta);
                    while self.workspace_wheel_accum >= 120 {
                        self.workspace_wheel_accum -= 120;
                        self.cycle_workspace(1);
                    }
                    while self.workspace_wheel_accum <= -120 {
                        self.workspace_wheel_accum += 120;
                        self.cycle_workspace(-1);
                    }
                } else if let Some(BarHit::Tray(index)) = hit {
                    if vertical_delta != 0 {
                        self.tray_bar_scroll(index, vertical_delta, false);
                    } else if horizontal_delta != 0 {
                        self.tray_bar_scroll(index, horizontal_delta, true);
                    }
                }
            }
            _ => {}
        }
    }
}
