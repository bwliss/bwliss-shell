// SPDX-License-Identifier: MPL-2.0
//! On-screen display surface, audio feedback and drag-to-seek.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OsdArrival {
    Show,
    Queue,
}

fn osd_is_event(kind: OsdKind) -> bool {
    matches!(kind, OsdKind::Bluetooth | OsdKind::Wifi)
}

/// Decides how an incoming OSD interacts with the currently active one.
/// Connection events (Bluetooth/Wi-Fi) preempt a control OSD such as volume
/// or brightness that happened to be showing when the event settled, while
/// control changes wait behind an active event and events queue in order.
fn osd_arrival(active: bool, current: Option<OsdModel>, incoming: OsdModel) -> OsdArrival {
    if !active {
        return OsdArrival::Show;
    }
    let Some(current) = current else {
        return OsdArrival::Show;
    };
    let same_event = current.kind == incoming.kind
        && current.custom_label() == incoming.custom_label()
        && current.icon_name() == incoming.icon_name();
    if same_event {
        return OsdArrival::Show;
    }
    let incoming_event = osd_is_event(incoming.kind);
    let current_event = osd_is_event(current.kind);
    if incoming_event && !current_event {
        return OsdArrival::Show;
    }
    if incoming_event || current_event {
        return OsdArrival::Queue;
    }
    OsdArrival::Show
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LauncherOsdRestack {
    NoOsd,
    DropIdle,
    RecreateActive,
}

fn launcher_osd_restack(active: Option<bool>) -> LauncherOsdRestack {
    match active {
        None => LauncherOsdRestack::NoOsd,
        Some(false) => LauncherOsdRestack::DropIdle,
        Some(true) => LauncherOsdRestack::RecreateActive,
    }
}

impl App {
    pub(super) fn precreate_osd_surface(&mut self) -> Result<(), String> {
        if self.osd.is_some() {
            return Ok(());
        }
        self.ensure_osd_surface(
            OsdModel::new(OsdKind::Volume, 0.0, false),
            Instant::now(),
            false,
        )
    }

    pub(super) fn poll_osd_locks(&mut self, now: Instant) {
        if now.duration_since(self.osd_locks_checked) < Duration::from_millis(400) {
            return;
        }
        self.osd_locks_checked = now;
        let (caps, num) = read_lock_leds();
        if let Some(model) = self.osd_tracker.observe_locks(caps, num) {
            self.show_osd(model);
        }
        let next = crate::osd::read_kbd_backlight();
        if let (Some(next), Some(previous)) = (next.as_ref(), self.kbd_backlight.as_ref()) {
            if next.level != previous.level && next.max == previous.max {
                let percent = if next.max > 0 {
                    (f32::from(next.level) / f32::from(next.max) * 100.0).round()
                } else {
                    0.0
                };
                self.show_osd(
                    OsdModel::new(OsdKind::KbdBacklight, percent, next.level == 0)
                        .with_kbd_max(next.max),
                );
            }
        }
        self.kbd_backlight = next;
    }

    pub(super) fn show_osd(&mut self, model: OsdModel) {
        // Connection events preempt a volume/brightness OSD (a headphone
        // connect often flips the default sink and volume at the same time);
        // once an event is showing, later control changes queue behind it.
        if let Some(surface) = self.osd.as_ref() {
            if surface.active && osd_arrival(true, Some(surface.model), model) == OsdArrival::Queue
            {
                self.osd_queue
                    .retain(|queued| queued.custom_label() != model.custom_label());
                if self.osd_queue.len() < 4 {
                    self.osd_queue.push_back(model);
                }
                self.dirty_osd = true;
                return;
            }
        }
        // Never let a stale status/brightness feedback echo cancel an active
        // drag or overwrite the value the user is scrubbing right now.
        if let Some(surface) = self.osd.as_ref() {
            if surface.active
                && surface.drag.is_some()
                && surface.model.kind == model.kind
                && !osd_is_event(model.kind)
            {
                return;
            }
        }
        let now = Instant::now();
        if self.osd.is_none() {
            if let Err(err) = self.ensure_osd_surface(model, now, true) {
                eprintln!("Bwliss: could not create OSD surface: {err}");
                return;
            }
        } else {
            let (was_active, same_kind) = self.osd.as_ref().map_or((false, false), |surface| {
                (surface.active, surface.model.kind == model.kind)
            });
            let started = if was_active && same_kind {
                osd_hold_start(now, &self.look)
            } else {
                now
            };
            if let Some(surface) = self.osd.as_mut() {
                let target_value = model.value;
                surface.model = model;
                surface.active = true;
                surface.cleared_idle = false;
                if was_active && same_kind && !self.motion.reduced && surface.drag.is_none() {
                    surface.value_from = surface.display_value;
                    surface.value_to = target_value;
                    surface.value_elapsed = 0.0;
                    surface.pulse_elapsed = 0.0;
                } else {
                    surface.display_value = target_value;
                    surface.value_from = target_value;
                    surface.value_to = target_value;
                    surface.value_elapsed = 0.14;
                    surface.pulse_elapsed = if was_active { 0.0 } else { 0.30 };
                    surface.visual.badge_active_t = if model.toggle_active() { 1.0 } else { 0.0 };
                }
                surface.started = started;
                surface.drag = None;
            }
        }
        self.dirty_osd = true;
    }

    /// Keep an active OSD above a launcher that has just been mapped.
    /// KitWM draws surfaces in creation order within the Overlay band, so
    /// remapping the OSD puts it back above the new launcher. An idle OSD is
    /// discarded; its next trigger creates it at the correct stack position.
    pub(super) fn raise_osd_above_launcher(&mut self) {
        let action = launcher_osd_restack(self.osd.as_ref().map(|surface| surface.active));
        if action == LauncherOsdRestack::NoOsd {
            return;
        }
        let Some(mut old) = self.osd.take() else {
            return;
        };
        if action == LauncherOsdRestack::DropIdle {
            drop(old.target.take());
            drop(old.layer);
            self.dirty_osd = false;
            return;
        }

        let model = old.model;
        let started = old.started;
        let display_value = old.display_value;
        let value_from = old.value_from;
        let value_to = old.value_to;
        let value_elapsed = old.value_elapsed;
        let visual = old.visual;
        let pulse_elapsed = old.pulse_elapsed;
        let hover = old.hover;
        let drag = old.drag.take();
        drop(old.target.take());
        drop(old.layer);

        if let Err(err) = self.ensure_osd_surface(model, started, true) {
            eprintln!("Bwliss: could not raise OSD above launcher: {err}");
            self.dirty_osd = false;
            return;
        }
        if let Some(surface) = self.osd.as_mut() {
            surface.display_value = display_value;
            surface.value_from = value_from;
            surface.value_to = value_to;
            surface.value_elapsed = value_elapsed;
            surface.visual = visual;
            surface.pulse_elapsed = pulse_elapsed;
            surface.hover = hover;
            surface.drag = drag;
            // The new surface starts with an empty input region. Let the
            // next render install the current OSD hit rectangle.
            surface.input_rect = None;
        }
        self.dirty_osd = true;
    }

    pub(super) fn ensure_osd_surface(
        &mut self,
        model: OsdModel,
        started: Instant,
        active: bool,
    ) -> Result<(), String> {
        if self.osd.is_some() {
            return Ok(());
        }
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty OSD input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-osd"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer
            .wl_surface()
            .set_input_region(Some(input_region.wl_region()));
        drop(input_region);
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
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        self.osd = Some(OsdSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            active,
            cleared_idle: !active,
            hover: false,
            display_value: model.value,
            value_from: model.value,
            value_to: model.value,
            value_elapsed: 0.14,
            visual: OsdVisualState {
                badge_active_t: if model.toggle_active() { 1.0 } else { 0.0 },
                ..OsdVisualState::default()
            },
            pulse_elapsed: 0.30,
            model,
            started,
            drag: None,
            input_rect: None,
        });
        self.dirty_osd = active;
        Ok(())
    }

    pub(super) fn hide_osd(&mut self) {
        if let Some(surface) = self.osd.as_mut() {
            surface.active = false;
            surface.drag = None;
            surface.hover = false;
            surface.visual.hover_t = 0.0;
            surface.visual.drag_t = 0.0;
            if surface.input_rect.take().is_some() {
                if let Ok(region) = Region::new(&self.compositor_state) {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            if !surface.cleared_idle {
                surface.cleared_idle = true;
                if let Some(target) = surface.target.as_mut() {
                    let _ = self.renderer.render(target, &Scene::new([0.0; 4]));
                }
            }
        }
        self.dirty_osd = false;
        self.osd_error = None;
        if let Some(next) = self.osd_queue.pop_front() {
            self.show_osd(next);
        }
    }

    pub(super) fn tick_osd(&mut self, now: Instant, dt: f32) {
        let Some(surface) = self.osd.as_mut() else {
            self.dirty_osd = false;
            return;
        };
        if !surface.configured || !surface.active {
            return;
        }
        if surface.hover || surface.drag.is_some() {
            surface.started = osd_hold_start(now, &self.look);
        }
        let elapsed = now.saturating_duration_since(surface.started).as_secs_f32();
        if elapsed >= OsdTiming::for_look(&self.look).total() {
            self.hide_osd();
            return;
        }
        let glide_secs = (self.look.ms(140.0) / 1000.0).max(0.0);
        if surface.drag.is_some() || glide_secs <= 0.0 || self.motion.reduced {
            surface.display_value = surface.model.value;
            surface.value_from = surface.model.value;
            surface.value_to = surface.model.value;
            surface.value_elapsed = glide_secs;
        } else if (surface.display_value - surface.value_to).abs() > 0.01
            || surface.value_elapsed < glide_secs
        {
            surface.value_elapsed = (surface.value_elapsed + dt.max(0.0)).min(glide_secs);
            let t = (surface.value_elapsed / glide_secs).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            surface.display_value =
                surface.value_from + (surface.value_to - surface.value_from) * eased;
        } else {
            surface.display_value = surface.value_to;
        }
        let hover_target = if surface.hover || surface.drag.is_some() {
            1.0
        } else {
            0.0
        };
        let drag_target = if surface.drag.is_some() { 1.0 } else { 0.0 };
        let badge_target = if surface.model.toggle_active() {
            1.0
        } else {
            0.0
        };
        let step = if self.motion.reduced {
            1.0
        } else {
            (dt.max(0.0) * 14.0).clamp(0.0, 1.0)
        };
        surface.visual.hover_t += (hover_target - surface.visual.hover_t) * step;
        surface.visual.drag_t += (drag_target - surface.visual.drag_t) * step;
        surface.visual.badge_active_t += (badge_target - surface.visual.badge_active_t) * step;
        let pulse_dur = (self.look.ms(280.0) / 1000.0).max(0.05);
        if !self.motion.reduced && surface.pulse_elapsed < pulse_dur {
            surface.pulse_elapsed = (surface.pulse_elapsed + dt.max(0.0)).min(pulse_dur);
            let p = surface.pulse_elapsed / pulse_dur;
            let wave = if p < 0.35 {
                p / 0.35
            } else {
                1.0 - ((p - 0.35) / 0.65)
            };
            surface.visual.pulse_scale = 1.0 + 0.12 * wave.clamp(0.0, 1.0);
        } else {
            surface.visual.pulse_scale = 1.0;
        }
        self.dirty_osd = true;
    }

    pub(super) fn render_osd(&mut self) {
        let Some(surface) = self.osd.as_ref() else {
            self.dirty_osd = false;
            return;
        };
        if !surface.configured {
            return;
        }
        if !surface.active {
            if !surface.cleared_idle {
                self.hide_osd();
            } else {
                self.dirty_osd = false;
            }
            return;
        }
        let elapsed = Instant::now()
            .saturating_duration_since(surface.started)
            .as_secs_f32();
        if elapsed >= OsdTiming::for_look(&self.look).total() {
            self.hide_osd();
            return;
        }
        let width = surface.logical_w as f32;
        let height = surface.logical_h as f32;
        let model = OsdModel {
            value: surface.display_value,
            ..surface.model
        };
        let visual = surface.visual;
        let Some(scene) = osd_scene_with_state(
            &model,
            self.motion.theme(),
            &self.look,
            elapsed,
            width,
            height,
            &visual,
        ) else {
            self.hide_osd();
            return;
        };
        let desired_input = if model.kind.is_settable() {
            let card = osd_card_rect_for(model.kind, width, height, &self.look);
            let x = card.x.floor() as i32;
            let y = card.y.floor() as i32;
            let right = card.right().ceil() as i32;
            let bottom = card.bottom().ceil() as i32;
            let w = right.saturating_sub(x);
            let h = bottom.saturating_sub(y);
            (w > 0 && h > 0).then_some([x, y, w, h])
        } else {
            None
        };
        let needs_input_update = self
            .osd
            .as_ref()
            .is_some_and(|surface| surface.input_rect != desired_input);
        if needs_input_update {
            if let Ok(region) = Region::new(&self.compositor_state) {
                if let Some([x, y, w, h]) = desired_input {
                    region.add(x, y, w, h);
                }
                if let Some(surface) = self.osd.as_mut() {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                    surface.input_rect = desired_input;
                }
            }
        }
        let outcome = {
            let Some(surface) = self.osd.as_mut() else {
                self.dirty_osd = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_osd = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_osd = false;
                self.osd_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.osd_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: OSD render failed: {message}");
                    self.osd_error = Some(message);
                }
                self.dirty_osd = false;
            }
        }
    }

    pub(super) fn set_osd_scale(&mut self, scale: f64) {
        if let Some(surface) = self.osd.as_mut() {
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
            self.dirty_osd = true;
        }
    }

    pub(super) fn send_osd_audio(&mut self, kind: OsdKind, value: u8, unmute: bool) {
        let target = match kind {
            OsdKind::Volume => status::AudioTarget::Sink,
            OsdKind::Microphone => status::AudioTarget::Source,
            OsdKind::Brightness => {
                if !send_brightness_percent(value) {
                    eprintln!("Bwliss: OSD: could not start brightnessctl");
                }
                return;
            }
            OsdKind::KbdBacklight => {
                if let Some(state) = self.kbd_backlight.as_mut() {
                    let level = crate::osd::kbd_level_for_percent(value.min(100), state.max);
                    if crate::osd::write_kbd_backlight(&state.path, level) {
                        state.level = level;
                    } else {
                        eprintln!("Bwliss: OSD: could not write keyboard backlight");
                    }
                }
                return;
            }
            OsdKind::CapsLock
            | OsdKind::NumLock
            | OsdKind::KeyboardLayout
            | OsdKind::Bluetooth
            | OsdKind::Wifi => return,
        };
        let percent = value.min(100);
        if !enqueue_osd_audio_command(target, percent, unmute) {
            eprintln!(
                "Bwliss: OSD: could not start wpctl for {}",
                kind.label().to_lowercase()
            );
        }
    }

    pub(super) fn show_audio_osd(&mut self, kind: OsdKind, percent: u8, muted: bool) {
        let percent = percent.min(100);
        self.osd_tracker.record_audio(kind, percent, muted);
        self.show_osd(OsdModel::new(kind, f32::from(percent), muted));
    }

    pub(super) fn apply_atomical_osd_events(&mut self, events: &[atomical::OsdEvent]) {
        use atomical::osd_event_kind as k;
        let has_bright_delta = events.iter().any(|ev| ev.kind == k::BRIGHTNESS_DELTA);
        let has_vol_delta = events.iter().any(|ev| ev.kind == k::VOLUME_DELTA);
        for ev in events {
            match ev.kind {
                k::VOLUME_DELTA => {
                    let (cur, muted) = self
                        .osd_tracker
                        .current_audio(OsdKind::Volume)
                        .unwrap_or((50, false));
                    let next = (i32::from(cur) + i32::from(ev.delta)).clamp(0, 100) as u8;
                    let next_muted = if ev.delta > 0 { false } else { muted };
                    self.show_audio_osd(OsdKind::Volume, next, next_muted);
                }
                k::VOLUME_MUTE_TOGGLE => {
                    let (cur, muted) = self
                        .osd_tracker
                        .current_audio(OsdKind::Volume)
                        .unwrap_or((50, false));
                    self.show_audio_osd(OsdKind::Volume, cur, !muted);
                }
                k::MIC_MUTE_TOGGLE => {
                    let (cur, muted) = self
                        .osd_tracker
                        .current_audio(OsdKind::Microphone)
                        .unwrap_or((50, false));
                    self.show_audio_osd(OsdKind::Microphone, cur, !muted);
                }
                k::BRIGHTNESS_DELTA => {
                    let cur = self
                        .osd_tracker
                        .current_audio(OsdKind::Brightness)
                        .map(|(p, _)| p)
                        .or_else(|| {
                            let root = std::path::Path::new("/sys/class/backlight");
                            systematics::parse::read_brightness(root)
                        })
                        .unwrap_or(50);
                    let next = (i32::from(cur) + i32::from(ev.delta)).clamp(0, 100) as u8;
                    self.osd_tracker.note_brightness_delta();
                    self.osd_tracker.suppress_brightness(next);
                    self.show_audio_osd(OsdKind::Brightness, next, false);
                }
                k::BRIGHTNESS_PERCENT => {
                    if has_bright_delta
                        || self
                            .osd_tracker
                            .brightness_delta_recent(Duration::from_millis(500))
                    {
                        continue;
                    }
                    let pct = ev.value.min(100);
                    self.osd_tracker.suppress_brightness(pct);
                    self.osd_tracker.record_audio(OsdKind::Brightness, pct, false);
                    if let Some(surface) = self.osd.as_mut() {
                        if surface.active
                            && surface.model.kind == OsdKind::Brightness
                            && surface.drag.is_none()
                            && (f32::from(pct) - surface.value_to).abs() >= 1.5
                        {
                            surface.model.value = f32::from(pct);
                            surface.value_to = f32::from(pct);
                            self.dirty_osd = true;
                        }
                    }
                }
                k::VOLUME_PERCENT => {
                    if has_vol_delta {
                        continue;
                    }
                    let pct = ev.value.min(100);
                    let muted = (ev.flags & 1) != 0;
                    self.osd_tracker.record_audio(OsdKind::Volume, pct, muted);
                    if let Some(surface) = self.osd.as_mut() {
                        if surface.active && surface.model.kind == OsdKind::Volume && surface.drag.is_none() {
                            surface.model.value = f32::from(pct);
                            surface.model.muted = muted;
                            surface.value_to = f32::from(pct);
                            self.dirty_osd = true;
                        }
                    }
                }
                k::VOLUME_SET_MUTE => {
                    let muted = (ev.flags & 1) != 0;
                    let (cur, _) = self
                        .osd_tracker
                        .current_audio(OsdKind::Volume)
                        .unwrap_or((50, false));
                    self.show_audio_osd(OsdKind::Volume, cur, muted);
                }
                k::MIC_SET_MUTE => {
                    let muted = (ev.flags & 1) != 0;
                    let (cur, _) = self
                        .osd_tracker
                        .current_audio(OsdKind::Microphone)
                        .unwrap_or((50, false));
                    self.show_audio_osd(OsdKind::Microphone, cur, muted);
                }
                _ => {}
            }
        }
    }

    pub(super) fn osd_drag_to(
        &mut self,
        kind: OsdKind,
        x: f32,
        logical_w: f32,
        logical_h: f32,
        now: Instant,
    ) {
        let raw_value = osd_track_value_at(x, logical_w, logical_h, &self.look);
        let value = if kind == OsdKind::KbdBacklight {
            let max = self
                .kbd_backlight
                .as_ref()
                .map_or(1, |state| state.max.max(1));
            let level = crate::osd::kbd_level_for_percent(raw_value, max);
            ((f32::from(level) / f32::from(max)) * 100.0)
                .round()
                .min(100.0) as u8
        } else {
            raw_value
        };
        let started = osd_hold_start(now, &self.look);
        let mut send = false;
        if let Some(surface) = self.osd.as_mut() {
            let current = surface.model.value.round().clamp(0.0, 100.0) as u8;
            if current == value && !surface.model.muted {
                return;
            }
            surface.model.value = f32::from(value);
            surface.display_value = f32::from(value);
            surface.value_from = f32::from(value);
            surface.value_to = f32::from(value);
            surface.model.muted = false;
            surface.started = started;
            if let Some(drag) = surface.drag.as_mut() {
                if drag.sent_value != value {
                    drag.sent_value = value;
                    drag.sent_at = now;
                    send = true;
                }
            }
        }
        self.osd_tracker.record_audio(kind, value, false);
        if send {
            // Applying stays on the coalescing background workers
            // (wpctl / brightnessctl); the widget itself updates here
            // from the model, with no process work on this thread.
            self.send_osd_audio(kind, value, false);
        }
        // No synchronous render: pointer frames can carry many motion
        // events, and rendering per event starves dispatch so the
        // thumb trails the cursor. dirty_osd renders once per tick
        // (after the dispatch batch) with the latest value.
        self.dirty_osd = true;
    }

    pub(super) fn osd_pointer(&mut self, event: &PointerEventKind, position: (f64, f64)) {
        let Some(surface) = self.osd.as_ref() else {
            return;
        };
        if !surface.configured {
            return;
        }
        let model_kind = surface.model.kind;
        let logical_w = surface.logical_w as f32;
        let logical_h = surface.logical_h as f32;
        let (x, y) = (position.0 as f32, position.1 as f32);
        let card = osd_card_rect_for(model_kind, logical_w, logical_h, &self.look);
        let now = Instant::now();
        match event {
            PointerEventKind::Enter { .. } => {
                if let Some(surface) = self.osd.as_mut() {
                    surface.hover = card.contains(x, y);
                }
                self.dirty_osd = true;
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if !model_kind.is_settable() || !card.contains(x, y) {
                    return;
                }
                let raw_value = osd_track_value_at(x, logical_w, logical_h, &self.look);
                let value = if model_kind == OsdKind::KbdBacklight {
                    let max = self
                        .kbd_backlight
                        .as_ref()
                        .map_or(1, |state| state.max.max(1));
                    let level = crate::osd::kbd_level_for_percent(raw_value, max);
                    ((f32::from(level) / f32::from(max)) * 100.0)
                        .round()
                        .min(100.0) as u8
                } else {
                    raw_value
                };
                let was_muted = self.osd.as_ref().is_some_and(|surface| surface.model.muted);
                let started = osd_hold_start(now, &self.look);
                if let Some(surface) = self.osd.as_mut() {
                    surface.model.value = f32::from(value);
                    surface.display_value = f32::from(value);
                    surface.model.muted = false;
                    surface.started = started;
                    surface.hover = true;
                    surface.drag = Some(OsdDragState {
                        kind: model_kind,
                        sent_value: value,
                        sent_at: now,
                    });
                }
                self.osd_tracker.record_audio(model_kind, value, false);
                self.send_osd_audio(model_kind, value, was_muted);
                self.dirty_osd = true;
            }
            PointerEventKind::Motion { .. } => {
                let hovering = card.contains(x, y);
                let mut changed = false;
                if let Some(surface) = self.osd.as_mut() {
                    changed = surface.hover != hovering;
                    surface.hover = hovering;
                }
                let drag_kind = self
                    .osd
                    .as_ref()
                    .and_then(|surface| surface.drag.as_ref().map(|drag| drag.kind));
                if let Some(kind) = drag_kind {
                    self.osd_drag_to(kind, x, logical_w, logical_h, now);
                } else if changed {
                    self.dirty_osd = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let Some(drag) = self.osd.as_mut().and_then(|surface| surface.drag.take()) else {
                    return;
                };
                let raw_value = osd_track_value_at(x, logical_w, logical_h, &self.look);
                let value = if drag.kind == OsdKind::KbdBacklight {
                    let max = self
                        .kbd_backlight
                        .as_ref()
                        .map_or(1, |state| state.max.max(1));
                    let level = crate::osd::kbd_level_for_percent(raw_value, max);
                    ((f32::from(level) / f32::from(max)) * 100.0)
                        .round()
                        .min(100.0) as u8
                } else {
                    raw_value
                };
                let started = osd_hold_start(now, &self.look);
                if let Some(surface) = self.osd.as_mut() {
                    surface.model.value = f32::from(value);
                    surface.display_value = f32::from(value);
                    surface.model.muted = false;
                    surface.started = started;
                }
                self.osd_tracker.record_audio(drag.kind, value, false);
                if drag.sent_value != value {
                    self.send_osd_audio(drag.kind, value, false);
                }
                self.dirty_osd = true;
            }
            PointerEventKind::Leave { .. } => {
                if let Some(surface) = self.osd.as_mut() {
                    surface.hover = false;
                }
                self.dirty_osd = true;
            }
            _ => {}
        }
    }
}

fn enqueue_osd_audio_command(target: status::AudioTarget, percent: u8, unmute: bool) -> bool {
    use std::sync::{mpsc, Arc, Mutex, OnceLock};

    struct AudioSliderWorker {
        pending: Arc<Mutex<Option<(status::AudioTarget, u8, bool)>>>,
        wake: mpsc::SyncSender<()>,
    }

    static WORKER: OnceLock<Option<AudioSliderWorker>> = OnceLock::new();
    let Some(worker) = WORKER
        .get_or_init(|| {
            let (wake, wake_rx) = mpsc::sync_channel::<()>(1);
            let pending: Arc<Mutex<Option<(status::AudioTarget, u8, bool)>>> =
                Arc::new(Mutex::new(None));
            let thread_pending = Arc::clone(&pending);
            std::thread::Builder::new()
                .name("bwliss-osd-audio".to_owned())
                .spawn(move || {
                    while wake_rx.recv().is_ok() {
                        loop {
                            let next = {
                                let mut guard = thread_pending
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                                guard.take()
                            };
                            let Some((target, percent, unmute)) = next else {
                                break;
                            };
                            let vol_args =
                                status::AudioCommand::SetVolume { target, percent }.args();
                            let vol_refs: Vec<&str> = vol_args.iter().map(String::as_str).collect();
                            let _ = std::process::Command::new("wpctl")
                                .args(&vol_refs)
                                .stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status();
                            if matches!(target, status::AudioTarget::Sink) {
                                let pct_arg = format!("{}%", percent.min(100));
                                let _ = std::process::Command::new("pactl")
                                    .args(["set-sink-volume", "easyeffects_sink", pct_arg.as_str()])
                                    .stdin(std::process::Stdio::null())
                                    .stdout(std::process::Stdio::null())
                                    .stderr(std::process::Stdio::null())
                                    .status();
                            }
                            if unmute {
                                let mute_args = status::AudioCommand::SetMute {
                                    target,
                                    muted: false,
                                }
                                .args();
                                let mute_refs: Vec<&str> =
                                    mute_args.iter().map(String::as_str).collect();
                                let _ = std::process::Command::new("wpctl")
                                    .args(&mute_refs)
                                    .stdin(std::process::Stdio::null())
                                    .stdout(std::process::Stdio::null())
                                    .stderr(std::process::Stdio::null())
                                    .status();
                                if matches!(target, status::AudioTarget::Sink) {
                                    let _ = std::process::Command::new("pactl")
                                        .args(["set-sink-mute", "easyeffects_sink", "0"])
                                        .stdin(std::process::Stdio::null())
                                        .stdout(std::process::Stdio::null())
                                        .stderr(std::process::Stdio::null())
                                        .status();
                                }
                            }
                        }
                    }
                })
                .ok()?;
            Some(AudioSliderWorker { pending, wake })
        })
        .as_ref()
    else {
        return false;
    };

    {
        let mut guard = worker
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let pending_unmute = guard.is_some_and(|(_, _, u)| u) || unmute;
        *guard = Some((target, percent, pending_unmute));
    }
    match worker.wake.try_send(()) {
        Ok(()) | Err(mpsc::TrySendError::Full(())) => true,
        Err(mpsc::TrySendError::Disconnected(())) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_events_preempt_control_osds() {
        let volume = OsdModel::new(OsdKind::Volume, 40.0, false);
        let mic = OsdModel::new(OsdKind::Microphone, 50.0, false);
        let bt = OsdModel::new(OsdKind::Bluetooth, 100.0, false).with_custom_label("Headphones");
        let bt2 = OsdModel::new(OsdKind::Bluetooth, 100.0, false).with_custom_label("Phone");
        let wifi = OsdModel::new(OsdKind::Wifi, 100.0, false).with_custom_label("Home");

        // An incoming connection event takes over from a volume/mic OSD.
        assert_eq!(
            osd_arrival(true, Some(volume), bt),
            OsdArrival::Show,
            "Bluetooth connect must preempt an active volume OSD"
        );
        assert_eq!(osd_arrival(true, Some(mic), bt), OsdArrival::Show);
        // Later control changes wait behind a showing event.
        assert_eq!(osd_arrival(true, Some(bt), volume), OsdArrival::Queue);
        // Multiple connection events queue in order.
        assert_eq!(osd_arrival(true, Some(bt), bt2), OsdArrival::Queue);
        assert_eq!(osd_arrival(true, Some(bt), wifi), OsdArrival::Queue);
        // The same event refreshes in place, and no active OSD shows directly.
        assert_eq!(osd_arrival(true, Some(bt), bt), OsdArrival::Show);
        assert_eq!(osd_arrival(false, Some(volume), bt), OsdArrival::Show);
        // Ordinary control updates still replace each other immediately.
        assert_eq!(osd_arrival(true, Some(volume), mic), OsdArrival::Show);
    }

    #[test]
    fn launcher_mapping_recreates_only_an_active_osd() {
        assert_eq!(launcher_osd_restack(None), LauncherOsdRestack::NoOsd);
        assert_eq!(
            launcher_osd_restack(Some(false)),
            LauncherOsdRestack::DropIdle
        );
        assert_eq!(
            launcher_osd_restack(Some(true)),
            LauncherOsdRestack::RecreateActive
        );
    }
}
