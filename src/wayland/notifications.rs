// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification service polling, popup surface lifecycle and notification-center UI.

use super::*;

impl App {

    pub(super) fn notification_quiet_now(&self) -> bool {
        if !self.notification_prefs.quiet_hours {
            return false;
        }
        let now = self.clock_now();
        let minutes = u16::from(now.hour) * 60 + u16::from(now.minute);
        self.notification_prefs.quiet_window_active(minutes)
    }

    pub(super) fn poll_windows(&mut self) {
        let Some(rx) = self.window_events.as_ref() else {
            return;
        };
        let mut latest = None;
        while let Ok(list) = rx.try_recv() {
            latest = Some(list);
        }
        if let Some(list) = latest {
            let fullscreen = list
                .iter()
                .any(|client| client.focused && client.fullscreen && !client.minimized);
            if fullscreen != self.fullscreen_active {
                self.fullscreen_active = fullscreen;
                if self.notification_prefs.dnd_fullscreen {
                    let silenced = self.notification_quiet_now()
                        || (self.notification_prefs.dnd_fullscreen && self.fullscreen_active);
                    self.notifications.set_silenced(silenced);
                }
            }
            self.kit_windows = list;
            self.launcher_state.set_kit_windows(&self.kit_windows);
            if self.launcher.is_some() {
                self.dirty_launcher = true;
            }
        }
    }

    pub(super) fn notify_popups_hover_paused(&self) -> bool {
        if self.notifications_open {
            return false;
        }
        self.notify_surface.as_ref().is_some_and(|surface| {
            surface.closing_at.is_none()
                && surface.state.hover.is_some()
                && surface.input_settled
        })
    }

    pub(super) fn note_popup_transitions(
        &mut self,
        old: &NotificationStoreSnapshot,
        new: &NotificationStoreSnapshot,
    ) {
        let now = Instant::now();
        let Some(surface) = self.notify_surface.as_mut() else {
            return;
        };
        let mut entering = Vec::new();
        for popup in &new.popups {
            let previous = old.popups.iter().find(|item| item.id == popup.id);
            let is_new = previous.is_none();
            let replaced = previous.is_some_and(|item| item != popup);
            if is_new || replaced {
                entering.push(popup.id);
                surface.popup_arrivals.insert(popup.id, now);
            }
        }
        if !entering.is_empty() {
            surface
                .popup_leaving
                .retain(|leaving| !entering.contains(&leaving.notification.id));
        }
        for leaving in &old.popups {
            if new.popups.iter().any(|item| item.id == leaving.id) {
                continue;
            }
            if surface
                .popup_leaving
                .iter()
                .any(|item| item.notification.id == leaving.id)
            {
                continue;
            }
            if let Some(rect) = surface
                .ui
                .as_ref()
                .and_then(|ui| ui.popup_rect(leaving.id))
            {
                surface.popup_leaving.push(PopupLeaving {
                    notification: leaving.clone(),
                    started: now,
                    y: rect.y,
                });
                if surface.popup_leaving.len() > crate::notify_ui::MAX_VISIBLE_POPUPS {
                    surface.popup_leaving.remove(0);
                }
            }
            surface.popup_arrivals.remove(&leaving.id);
        }
        if self.motion.reduced {
            surface.popup_arrivals.clear();
            surface.popup_leaving.clear();
            surface.state.popup_enter.clear();
        }
        if !surface.popup_arrivals.is_empty() || !surface.popup_leaving.is_empty() {
            self.dirty_notifications = true;
        }
    }

    pub(super) fn poll_notifications(&mut self) {
        if self.notify_tick_checked.elapsed() >= Duration::from_millis(200) {
            self.notify_tick_checked = Instant::now();
            let quiet = self.notification_quiet_now()
                || (self.notification_prefs.dnd_fullscreen && self.fullscreen_active);
            self.notifications.set_silenced(quiet);
            let now_ms = unix_now_secs().max(0) as u64 * 1000;
            if !self.notify_popups_hover_paused() {
                let _ = self.notifications.tick_expired(now_ms);
            }
        }
        if self.notify_time_checked.elapsed() >= Duration::from_secs(20)
            && self.notify_surface.is_some()
        {
            self.notify_time_checked = Instant::now();
            self.invalidate_notify_ui();
        }
        let mut changed = false;
        while let Ok(event) = self.notify_events.try_recv() {
            match event {
                NotifyEvent::StoreChanged(snapshot) => {
                    if *snapshot != *self.notify_snapshot {
                        let old = self.notify_snapshot.clone();
                        if snapshot.history.len() > old.history.len() {
                            eprintln!(
                                "Bwliss: notification arrived ({} stored)",
                                snapshot.history.len()
                            );
                        }
                        if !self.notifications_open {
                            self.note_popup_transitions(&old, &snapshot);
                        }
                        self.notify_snapshot = snapshot;
                        changed = true;
                    }
                }
                NotifyEvent::Error(message) => {
                    if self.notify_error.as_deref() != Some(message.as_str()) {
                        eprintln!("Bwliss: notifications: {message}");
                        self.notify_error = Some(message);
                    }
                }
                NotifyEvent::ActionInvoked { .. } | NotifyEvent::Closed { .. } => {}
            }
        }
        if changed {
            self.dirty_bar = true;
            self.invalidate_notify_ui();
            self.sync_notify_surface_lifecycle();
        }
        if self.notifications_open && !self.notify_snapshot.popups.is_empty() {
            // Popups are suspended while the shade owns the surface.
            self.notifications.hide_popups();
        }
    }

    pub(super) fn sync_notify_keyboard_interactivity(&mut self) {
        let exclusive = self.notifications_open
            || self
                .notify_surface
                .as_ref()
                .is_some_and(|surface| {
                    surface.closing_at.is_none() && surface.state.reply_open.is_some()
                });
        if let Some(surface) = self.notify_surface.as_mut() {
            if surface.closing_at.is_some() {
                return;
            }
            // Re-committing the same interactivity can churn keyboard
            // focus (leave/enter) on some compositors; only send changes.
            if surface.keyboard_exclusive == exclusive {
                return;
            }
            surface.keyboard_exclusive = exclusive;
            surface.layer.set_keyboard_interactivity(if exclusive {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            });
            surface.layer.commit();
        }
    }

    pub(super) fn sync_notify_surface_lifecycle(&mut self) {
        let needed = self.notifications_open
            || (self.control_centre.is_none() && !self.notify_snapshot.popups.is_empty());
        if needed && self.notify_surface.is_none() {
            if let Err(err) = self.ensure_notify_surface() {
                eprintln!("Bwliss: could not create notification overlay: {err}");
            }
        }
        if needed {
            if let Some(surface) = self.notify_surface.as_mut() {
                if surface.closing_at.is_some() {
                    surface.closing_at = None;
                    surface.closing_shade = false;
                    surface.entry = None;
                    surface.ui = None;
                    surface.input_settled = false;
                }
            }
            self.sync_notify_keyboard_interactivity();
            self.dirty_notifications = true;
        } else if self.notify_surface.is_some() {
            let already_closing = self
                .notify_surface
                .as_ref()
                .is_some_and(|surface| surface.closing_at.is_some());
            if !already_closing {
                self.close_notify_surface();
            }
            if self.notify_surface.is_some() {
                self.dirty_notifications = true;
            }
        } else {
            self.dirty_notifications = false;
        }
    }

    pub(super) fn invalidate_notify_ui(&mut self) {
        if let Some(surface) = self.notify_surface.as_mut() {
            surface.ui = None;
        }
        self.dirty_notifications = true;
    }

    pub(super) fn tick_notify_animations(&mut self, dt: f32) {
        let look_ms_arrive = self.look.bar_ms(260.0) / 1000.0;
        let look_ms_leave = self.look.bar_ms(190.0) / 1000.0;
        let reduced = self.motion.reduced;
        let mut rebuild = false;
        let mut redraw = false;
        if let Some(surface) = self.notify_surface.as_mut() {
            if reduced {
                if !surface.popup_arrivals.is_empty()
                    || !surface.popup_leaving.is_empty()
                    || !surface.state.popup_enter.is_empty()
                {
                    surface.popup_arrivals.clear();
                    surface.popup_leaving.clear();
                    surface.state.popup_enter.clear();
                    rebuild = true;
                }
                if (surface.state.scroll_px - surface.scroll_target).abs() > 0.01 {
                    surface.state.scroll_px = surface.scroll_target;
                    rebuild = true;
                }
            } else {
                let now = Instant::now();
                let ids: Vec<u32> = surface.popup_arrivals.keys().copied().collect();
                for id in ids {
                    let Some(start) = surface.popup_arrivals.get(&id).copied() else {
                        continue;
                    };
                    let t = (now.saturating_duration_since(start).as_secs_f32()
                        / look_ms_arrive.max(0.001))
                    .clamp(0.0, 1.0);
                    if t >= 1.0 {
                        surface.popup_arrivals.remove(&id);
                        surface.state.popup_enter.remove(&id);
                    } else {
                        surface.state.popup_enter.insert(id, t);
                    }
                    rebuild = true;
                }
                let before = surface.popup_leaving.len();
                surface.popup_leaving.retain(|leaving| {
                    let t = now
                        .saturating_duration_since(leaving.started)
                        .as_secs_f32()
                        / look_ms_leave.max(0.001);
                    t < 1.0
                });
                if surface.popup_leaving.len() != before {
                    rebuild = true;
                }
                if surface.state.scroll_px != surface.scroll_target {
                    let diff = surface.scroll_target - surface.state.scroll_px;
                    let step = (dt * 18.0).clamp(0.0, 1.0);
                    let next = if diff.abs() <= 0.35 || step >= 1.0 {
                        surface.scroll_target
                    } else {
                        surface.state.scroll_px + diff * step
                    };
                    if (next - surface.state.scroll_px).abs() > 0.01 {
                        surface.state.scroll_px = next;
                        rebuild = true;
                    }
                }
            }
            if !surface.popup_leaving.is_empty() {
                rebuild = true;
            }
            if surface.closing_at.is_some() {
                redraw = true;
            }
        }
        if rebuild {
            if let Some(surface) = self.notify_surface.as_mut() {
                surface.ui = None;
            }
            self.dirty_notifications = true;
        } else if redraw {
            self.dirty_notifications = true;
        }
    }

    pub(super) fn notify_top_offset(&self) -> f32 {
        let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
        metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px()
    }

    pub(super) fn ensure_notify_surface(&mut self) -> Result<(), String> {
        if self.notify_surface.is_some() {
            return Ok(());
        }
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-notifications"),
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
        self.notify_surface = Some(NotificationSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            ui: None,
            entry: None,
            closing_at: None,
            closing_shade: false,
            keyboard_exclusive: false,
            input_settled: false,
            state: NotifyUiState::default(),
            scroll_target: 0.0,
            popup_arrivals: HashMap::new(),
            popup_leaving: Vec::new(),
            drag: None,
            presented_logged: false,
        });
        self.dirty_notifications = true;
        Ok(())
    }

    pub(super) fn destroy_notify_surface(&mut self) {
        if let Some(mut surface) = self.notify_surface.take() {
            drop(surface.target.take());
            drop(surface.layer);
        }
        self.notifications_open = false;
        self.dirty_notifications = false;
    }

    pub(super) fn close_notify_surface(&mut self) {
        if self.motion.reduced {
            self.notifications_open = false;
            self.destroy_notify_surface();
            return;
        }
        // Capture shade-vs-popup before clearing `notifications_open`:
        // the cached UI may already be invalidated (a fast outside click
        // press/release, a scroll tick, a store change), in which case the
        // exit frame is rebuilt from this flag in `render_notifications`.
        // The entry mode is the fallback for a surface whose UI was never
        // cached as the shade.
        let closing_shade = self.notifications_open
            || self
                .notify_surface
                .as_ref()
                .and_then(|surface| surface.entry)
                .is_some_and(|(shade, _)| shade)
            || self
                .notify_surface
                .as_ref()
                .and_then(|surface| surface.ui.as_ref())
                .is_some_and(|ui| ui.history_area.is_some());
        self.notifications_open = false;
        if let Some(surface) = self.notify_surface.as_mut() {
            if surface.closing_at.is_none() {
                surface.closing_at = Some(Instant::now());
                surface.closing_shade = closing_shade;
                surface.state.hover = None;
                surface.state.pressed = None;
                surface.state.reply_open = None;
                surface.drag = None;
                surface.keyboard_exclusive = false;
                surface.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                // Pass input through while the blur-out animation runs.
                if let Ok(region) = Region::new(&self.compositor_state) {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            self.dirty_notifications = true;
        } else {
            self.dirty_notifications = false;
        }
    }

    pub(super) fn toggle_notifications_center(&mut self) {
        if self.notifications_open {
            self.close_notifications_center();
            return;
        }
        self.open_notifications_center();
    }

    pub(super) fn close_notifications_center(&mut self) {
        let was_open = self.notifications_open;
        self.notifications.hide_popups();
        self.notify_snapshot = Arc::new(self.notifications.snapshot());
        if let Some(surface) = self.notify_surface.as_mut() {
            surface.state.hover = None;
            surface.state.pressed = None;
            surface.state.reply_open = None;
            surface.state.reply_text.clear();
        }
        if was_open && self.notify_surface.is_some() {
            // `close_notify_surface` clears `notifications_open` after
            // capturing the shade exit mode from it.
            self.close_notify_surface();
        } else {
            self.notifications_open = false;
            self.sync_notify_surface_lifecycle();
        }
        self.dirty_bar = true;
        eprintln!("Bwliss: notification centre closed");
    }

    pub(super) fn open_notifications_center(&mut self) {
        self.close_control_centre();
        self.destroy_screenshot_surface();
        let was_open = self.notifications_open;
        self.notifications.mark_seen();
        self.notifications.hide_popups();
        self.notify_snapshot = Arc::new(self.notifications.snapshot());
        self.notifications_open = true;
        if !was_open {
            if let Some(surface) = self.notify_surface.as_mut() {
                surface.state.scroll_px = 0.0;
                surface.scroll_target = 0.0;
                surface.state.reply_open = None;
                surface.state.reply_text.clear();
                surface.state.hover = None;
                surface.state.pressed = None;
                surface.entry = None;
                surface.closing_at = None;
                surface.closing_shade = false;
            }
            eprintln!("Bwliss: notification centre opened");
        }
        self.dirty_bar = true;
        self.invalidate_notify_ui();
        self.sync_notify_surface_lifecycle();
    }

    pub(super) fn refresh_notify_snapshot(&mut self) {
        let snapshot = Arc::new(self.notifications.snapshot());
        if *snapshot != *self.notify_snapshot {
            let old = self.notify_snapshot.clone();
            if !self.notifications_open {
                self.note_popup_transitions(&old, &snapshot);
            }
            self.notify_snapshot = snapshot;
            self.dirty_bar = true;
            self.invalidate_notify_ui();
            self.sync_notify_surface_lifecycle();
        }
    }

    #[allow(dead_code)]
    pub(super) fn save_notification_extra(&mut self, key: &'static str, value: serde_json::Value) {
        let mut prefs = self.prefs.clone();
        prefs.extra.insert(key.to_owned(), value);
        if let Err(err) = prefs.save() {
            eprintln!("Bwliss: could not save notification preference {key}: {err}");
            return;
        }
        self.prefs = prefs;
        self.refresh_prefs_after_save();
        self.apply_notification_preferences();
        self.dirty_settings = true;
    }

    pub(super) fn notify_card_at(&self, x: f32, y: f32) -> Option<u32> {
        let surface = self.notify_surface.as_ref()?;
        let ui = surface.ui.as_ref()?;
        if !self.notifications_open {
            return ui
                .popup_rects
                .iter()
                .find(|(_, rect)| rect.contains(x, y))
                .map(|(id, _)| *id);
        }
        match ui.hit(x, y)? {
            NotifyHit::Close(id)
            | NotifyHit::Default(id)
            | NotifyHit::ReplyOpen(id)
            | NotifyHit::ReplySend(id)
            | NotifyHit::Invoke(id, _) => Some(id),
            _ => None,
        }
    }

    pub(super) fn activate_notify_hit(&mut self, hit: NotifyHit) {
        match hit {
            NotifyHit::Close(id) => {
                if self.notifications.close(id) {
                    eprintln!("Bwliss: notification {id} dismissed");
                }
                self.refresh_notify_snapshot();
            }
            NotifyHit::Invoke(id, key) => {
                if !self.notifications.invoke_action(id, &key) {
                    eprintln!("Bwliss: notification action ignored for {id}:{key}");
                }
            }
            NotifyHit::Default(id) => {
                let key = self
                    .notify_snapshot
                    .history
                    .iter()
                    .chain(self.notify_snapshot.popups.iter())
                    .find(|notification| notification.id == id)
                    .and_then(|notification| {
                        notification
                            .actions
                            .iter()
                            .find(|action| action.key == "default")
                            .map(|action| action.key.clone())
                    });
                match key {
                    Some(key) => {
                        if !self.notifications.invoke_action(id, &key) {
                            eprintln!("Bwliss: notification default action ignored for {id}");
                        }
                        self.notifications.drop_popup(id);
                        self.refresh_notify_snapshot();
                    }
                    None => self.open_notifications_center(),
                }
            }
            NotifyHit::OpenCenter => self.open_notifications_center(),
            NotifyHit::OpenSettings => {
                if self.notifications_open {
                    self.close_notifications_center();
                }
                self.open_settings(Some("notifications"));
            }
            NotifyHit::ClosePanel => {
                if self.notifications_open {
                    self.close_notifications_center();
                }
            }
            NotifyHit::ClearAll => {
                self.notifications.clear();
                self.refresh_notify_snapshot();
            }
            NotifyHit::ToggleDnd => {
                self.save_notification_setting(
                    crate::render::paint::NotificationSetting::DoNotDisturb,
                    (!self.notify_snapshot.dnd).into(),
                );
            }
            NotifyHit::ToggleGroup(key) => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    if !surface.state.expanded_groups.remove(&key) {
                        surface.state.expanded_groups.insert(key);
                    }
                }
                self.invalidate_notify_ui();
            }
            NotifyHit::ClearGroup(key) => {
                let closed = self.notifications.close_app(&key);
                if closed == 0 {
                    // Fall back to closing items whose app matches case-insensitively.
                    let ids: Vec<u32> = self
                        .notify_snapshot
                        .history
                        .iter()
                        .filter(|n| {
                            let app = n.app_name.trim();
                            let app = if app.is_empty() { "Unknown" } else { app };
                            app.to_lowercase() == key
                        })
                        .map(|n| n.id)
                        .collect();
                    for id in ids {
                        self.notifications.close(id);
                    }
                }
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.expanded_groups.remove(&key);
                }
                self.refresh_notify_snapshot();
            }
            NotifyHit::ExpandAll => {
                let mut groups: HashMap<String, usize> = HashMap::new();
                for notification in &self.notify_snapshot.history {
                    let app = notification.app_name.trim();
                    let key = if app.is_empty() {
                        notification
                            .desktop_entry
                            .clone()
                            .unwrap_or_else(|| "Unknown".to_owned())
                            .to_lowercase()
                    } else {
                        app.to_lowercase()
                    };
                    *groups.entry(key).or_default() += 1;
                }
                let multi: Vec<String> = groups
                    .into_iter()
                    .filter(|(_, count)| *count > 1)
                    .map(|(key, _)| key)
                    .collect();
                if let Some(surface) = self.notify_surface.as_mut() {
                    let expand = multi
                        .iter()
                        .any(|key| !surface.state.expanded_groups.contains(key));
                    if expand {
                        for key in multi {
                            surface.state.expanded_groups.insert(key);
                        }
                    } else {
                        for key in &multi {
                            surface.state.expanded_groups.remove(key);
                        }
                    }
                }
                self.invalidate_notify_ui();
            }
            NotifyHit::ReplyOpen(id) => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = Some(id);
                    surface.state.reply_text.clear();
                    surface.state.hover = None;
                    surface.state.pressed = None;
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
            NotifyHit::ReplyCancel => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = None;
                    surface.state.reply_text.clear();
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
            NotifyHit::ReplySend(id) => {
                let text = self
                    .notify_surface
                    .as_ref()
                    .map_or_else(String::new, |surface| surface.state.reply_text.clone());
                if text.trim().is_empty() {
                    return;
                }
                if self.notifications.reply(id, &text) {
                    eprintln!("Bwliss: notification {id} replied");
                }
                self.notifications.drop_popup(id);
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = None;
                    surface.state.reply_text.clear();
                }
                self.sync_notify_keyboard_interactivity();
                self.refresh_notify_snapshot();
            }
            NotifyHit::Noop => {}
        }
    }

    pub(super) fn notifications_key(&mut self, event: &KeyEvent) {
        let Some(reply_open) = self
            .notify_surface
            .as_ref()
            .map(|surface| surface.state.reply_open)
        else {
            return;
        };
        if reply_open.is_none() {
            if event.keysym == Keysym::Escape && self.notifications_open {
                self.close_notifications_center();
            }
            return;
        }
        match event.keysym {
            Keysym::Escape => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = None;
                    surface.state.reply_text.clear();
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(id) = reply_open {
                    self.activate_notify_hit(NotifyHit::ReplySend(id));
                }
            }
            Keysym::BackSpace => {
                let changed = self
                    .notify_surface
                    .as_mut()
                    .is_some_and(|surface| surface.state.reply_text.pop().is_some());
                if changed {
                    self.invalidate_notify_ui();
                }
            }
            _ => {
                if let Some(text) = event.utf8.as_deref() {
                    if !text.chars().any(char::is_control) {
                        let mut changed = false;
                        if let Some(surface) = self.notify_surface.as_mut() {
                            if surface.state.reply_text.len() + text.len() <= 1024 {
                                surface.state.reply_text.push_str(text);
                                changed = true;
                            }
                        }
                        if changed {
                            self.invalidate_notify_ui();
                        }
                    }
                }
            }
        }
    }

    pub(super) fn notifications_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(surface) = self.notify_surface.as_ref() else {
            return;
        };
        if surface.closing_at.is_some() || !surface.configured {
            return;
        }
        let input_settled = surface.input_settled;
        let (x, y) = (position.0 as f32, position.1 as f32);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if !input_settled {
                    return;
                }
                let hit = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .and_then(|ui| ui.hit(x, y));
                let mut dirty = false;
                if let Some(surface) = self.notify_surface.as_mut() {
                    if let Some(drag) = surface.drag.as_mut() {
                        let dx = x - drag.start.0;
                        let dy = y - drag.start.1;
                        if dx.abs() > 4.0 || dy.abs() > 4.0 {
                            drag.moved = true;
                        }
                    }
                    if surface.state.hover != hit {
                        surface.state.hover = hit;
                        dirty = true;
                    }
                }
                if dirty {
                    self.invalidate_notify_ui();
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    let changed = surface.state.hover.take().is_some()
                        | surface.state.pressed.take().is_some()
                        | surface.drag.take().is_some();
                    if changed {
                        self.invalidate_notify_ui();
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if !input_settled {
                    return;
                }
                let hit = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .and_then(|ui| ui.hit(x, y));
                let card_id = self.notify_card_at(x, y);
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.hover = hit.clone();
                    surface.state.pressed = hit;
                    surface.drag = Some(NotifyDrag {
                        card_id,
                        start: (x, y),
                        moved: false,
                    });
                }
                self.invalidate_notify_ui();
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if !input_settled {
                    return;
                }
                let mut hit = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .and_then(|ui| ui.hit(x, y));
                let mut pressed = None;
                let mut drag = None;
                if let Some(surface) = self.notify_surface.as_mut() {
                    pressed = surface.state.pressed.take();
                    drag = surface.drag.take();
                    if hit.is_none() && surface.ui.is_none() {
                        // Press invalidates the cached UI; a fast click can
                        // release before the next frame rebuilds it.
                        hit = pressed.clone();
                    }
                    surface.state.hover = hit.clone();
                }
                self.invalidate_notify_ui();
                let look_strength = self.look.dp(34.0).max(24.0);
                let shade_strength = self.look.dp(84.0).max(56.0);
                let swiped_id = drag.as_ref().and_then(|drag| {
                    if !drag.moved {
                        return None;
                    }
                    let dx = x - drag.start.0;
                    let dy = y - drag.start.1;
                    let id = drag.card_id?;
                    if self.notifications_open {
                        (dx.abs() > shade_strength).then_some((id, dx < 0.0))
                    } else {
                        (dy < -look_strength).then_some((id, true))
                    }
                });
                if let Some((id, should_dismiss)) = swiped_id {
                    if should_dismiss {
                        self.notifications.close(id);
                        self.refresh_notify_snapshot();
                        return;
                    }
                }
                if drag.as_ref().is_some_and(|drag| drag.moved) {
                    return;
                }
                if let (Some(pressed), Some(released)) = (pressed, hit) {
                    if pressed == released {
                        self.activate_notify_hit(released);
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => {
                let card_id = self.notify_card_at(x, y);
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.drag = Some(NotifyDrag {
                        card_id,
                        start: (x, y),
                        moved: false,
                    });
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_RIGHT => {
                let drag = self
                    .notify_surface
                    .as_mut()
                    .and_then(|surface| surface.drag.take());
                if let Some(drag) = drag {
                    if let Some(id) = drag.card_id {
                        if self.notify_card_at(x, y) == Some(id) {
                            self.notifications.close(id);
                            self.refresh_notify_snapshot();
                        }
                    }
                }
            }
            PointerEventKind::Axis { vertical, .. } if self.notifications_open => {
                let (amount, max_scroll) = {
                    let Some(surface) = self.notify_surface.as_ref() else {
                        return;
                    };
                    let Some(ui) = surface.ui.as_ref() else {
                        return;
                    };
                    if !ui
                        .history_area
                        .is_some_and(|area| area.contains(x, y))
                    {
                        return;
                    }
                    let amount = if vertical.value120 != 0 {
                        vertical.value120 as f32 / 120.0
                    } else if vertical.discrete != 0 {
                        vertical.discrete as f32
                    } else {
                        vertical.absolute as f32 / 32.0
                    };
                    (amount, ui.max_scroll)
                };
                if let Some(surface) = self.notify_surface.as_mut() {
                    let step = self.look.dp(90.0).max(24.0);
                    let target = (surface.scroll_target + amount * step)
                        .clamp(0.0, max_scroll.max(0.0));
                    if (target - surface.scroll_target).abs() > 0.01 {
                        surface.scroll_target = target;
                        surface.state.hover = None;
                        surface.state.pressed = None;
                        if self.motion.reduced {
                            surface.state.scroll_px = target;
                        }
                    }
                }
                self.dirty_notifications = true;
            }
            _ => {}
        }
    }

    pub(super) fn notify_anchor(&self) -> Option<HitBox> {
        let model = self.bar_hover_model();
        let anim = self.motion.bar.snapshot();
        let layout = full_bar_layout(&model, &self.look, anim.row_hover, anim.grow_slot);
        layout
            .notifications
            .or(layout.clock)
            .or(layout.system)
            .map(|rect| {
                let rect = self.bar_rect_to_screen(rect);
                HitBox {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                }
            })
    }

    pub(super) fn render_notifications(&mut self) {
        let (configured, width, height, needs_build) = match self.notify_surface.as_ref() {
            Some(surface) => (
                surface.configured,
                surface.logical_w as f32,
                surface.logical_h as f32,
                surface.ui.is_none(),
            ),
            None => {
                self.dirty_notifications = false;
                return;
            }
        };
        if !configured {
            return;
        }
        let now = Instant::now();
        let open = self.notifications_open;
        // While closing, `notifications_open` is already false, but an
        // invalidated UI cache must rebuild the mode that is exiting
        // (shade vs popup stack), not the settled popup mode. Rebuilding
        // as popups after the shade suspended them yields an empty scene
        // whose exit frame is `None`, snapping the surface shut.
        let build_open = match self.notify_surface.as_ref() {
            Some(surface) if surface.closing_at.is_some() => surface.closing_shade,
            _ => open,
        };
        if needs_build {
            let snap = self.notify_snapshot.clone();
            let prefs = self.notification_prefs.clone();
            let mut state_clone = self
                .notify_surface
                .as_ref()
                .map(|surface| surface.state.clone())
                .unwrap_or_default();
            let leave_secs = (self.look.bar_ms(190.0) / 1000.0).max(0.001);
            state_clone.leaving = self
                .notify_surface
                .as_ref()
                .map(|surface| {
                    surface
                        .popup_leaving
                        .iter()
                        .filter_map(|leaving| {
                            let progress = now
                                .saturating_duration_since(leaving.started)
                                .as_secs_f32()
                                / leave_secs;
                            (progress < 1.0).then(|| LeavingPopup {
                                notification: leaving.notification.clone(),
                                progress: progress.clamp(0.0, 1.0),
                                y: leaving.y,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut icons: std::collections::HashMap<u32, Arc<IconAsset>> =
                std::collections::HashMap::new();
            let mut thumbnails: std::collections::HashMap<u32, Arc<IconAsset>> =
                std::collections::HashMap::new();
            for notification in snap
                .history
                .iter()
                .chain(snap.popups.iter())
                .chain(
                    self.notify_surface
                        .as_ref()
                        .into_iter()
                        .flat_map(|surface| surface.popup_leaving.iter().map(|l| &l.notification)),
                )
            {
                if let Some(asset) = resolve_notification_icon(&mut self.icons, notification) {
                    icons.insert(notification.id, asset);
                }
                if let Some(asset) =
                    resolve_notification_thumbnail(&mut self.icons, notification)
                {
                    thumbnails.insert(notification.id, asset);
                }
            }
            state_clone.thumbnails = thumbnails;
            let quiet = self.notification_quiet_now();
            let ui = build_notifications_ui_animated(
                &snap,
                &prefs,
                build_open,
                self.motion.theme(),
                &self.look,
                width,
                height,
                self.notify_top_offset(),
                &icons,
                &state_clone,
                unix_now_secs().max(0) as u64 * 1000,
                quiet,
            );
            let max_scroll = ui.max_scroll;
            if let Some(surface) = self.notify_surface.as_mut() {
                surface.state.scroll_px = surface.state.scroll_px.clamp(0.0, max_scroll);
                surface.scroll_target = surface.scroll_target.clamp(0.0, max_scroll);
                surface.ui = Some(ui);
            }
        }

        let default_anchor = HitBox {
            x: (width - self.look.dp(50.0)).max(0.0),
            y: self.look.dp(4.0),
            w: self.look.dp(30.0),
            h: self.look.dp(28.0),
        };
        let anchor = self.notify_anchor().unwrap_or(default_anchor);

        let closing_at = self
            .notify_surface
            .as_ref()
            .and_then(|surface| surface.closing_at);
        if let Some(closing_at) = closing_at {
            let elapsed = now.saturating_duration_since(closing_at).as_secs_f32() * 1000.0;
            let closing_shade = self
                .notify_surface
                .as_ref()
                .is_some_and(|surface| surface.closing_shade);
            let exit_frame = self.notify_surface.as_ref().and_then(|surface| {
                surface
                    .ui
                    .as_ref()
                    .and_then(|ui| ui.exit_frame(anchor, closing_shade, elapsed, &self.look))
            });
            let Some(frame) = exit_frame else {
                self.destroy_notify_surface();
                return;
            };
            let outcome = {
                let Some(surface) = self.notify_surface.as_mut() else {
                    self.dirty_notifications = false;
                    return;
                };
                let Some(target) = surface.target.as_mut() else {
                    self.dirty_notifications = false;
                    return;
                };
                self.renderer.render(target, &frame)
            };
            match outcome {
                Ok(RenderOutcome::Presented) => {
                    self.dirty_notifications = true;
                    self.notify_error = None;
                }
                Ok(RenderOutcome::Deferred) => {}
                Err(err) => {
                    let message = err.to_string();
                    if self.notify_error.as_deref() != Some(message.as_str()) {
                        eprintln!("Bwliss: notifications render failed: {message}");
                        self.notify_error = Some(message);
                    }
                    self.destroy_notify_surface();
                }
            }
            return;
        }

        let entry_frame = (!self.motion.reduced).then(|| {
            let surface = self.notify_surface.as_mut()?;
            let ui = surface.ui.as_ref()?;
            if surface.entry.is_none_or(|(shade, _)| shade != open) {
                surface.entry = Some((open, Instant::now()));
            }
            let (_, start) = surface.entry?;
            let elapsed = start.elapsed().as_secs_f32() * 1000.0;
            ui.entry_frame(anchor, open, elapsed, &self.look)
        }).flatten();
        let rects: Vec<[f32; 4]> = {
            let Some(surface) = self.notify_surface.as_ref() else {
                return;
            };
            let Some(ui) = surface.ui.as_ref() else {
                return;
            };
            if open {
                vec![[0.0, 0.0, width, height]]
            } else if let Some(frame) = &entry_frame {
                frame
                    .rects
                    .first()
                    .map(|rect| [rect.x, rect.y, rect.w, rect.h])
                    .into_iter()
                    .collect()
            } else {
                ui.hit_boxes()
                    .map(|(rect, _)| [rect.x, rect.y, rect.w, rect.h])
                    .collect()
            }
        };
        if let Ok(region) = Region::new(&self.compositor_state) {
            for rect in rects {
                let x = rect[0].floor() as i32;
                let y = rect[1].floor() as i32;
                let right = (rect[0] + rect[2]).ceil() as i32;
                let bottom = (rect[1] + rect[3]).ceil() as i32;
                let w = right.saturating_sub(x).max(0);
                let h = bottom.saturating_sub(y).max(0);
                if w > 0 && h > 0 {
                    region.add(x, y, w, h);
                }
            }
            if let Some(surface) = self.notify_surface.as_ref() {
                surface
                    .layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        }
        let entering = entry_frame.is_some();
        let entry_frame = entry_frame.map(|scene| {
            let elapsed = self
                .notify_surface
                .as_ref()
                .and_then(|surface| surface.entry)
                .map_or(0., |(_, start)| start.elapsed().as_secs_f32() * 1000.);
            scene.blurred((1. - elapsed / self.look.ms(240.).max(1.)).max(0.) * self.look.dp(26.))
        });
        let outcome = {
            let Some(surface) = self.notify_surface.as_mut() else {
                self.dirty_notifications = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_notifications = false;
                return;
            };
            let Some(ui) = surface.ui.as_ref() else {
                self.dirty_notifications = false;
                return;
            };
            self.renderer
                .render(target, entry_frame.as_ref().unwrap_or(&ui.scene))
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.notify_error = None;
                let mut keep_dirty = entering;
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.input_settled = !entering;
                    if !surface.input_settled {
                        surface.state.pressed = None;
                    }
                    keep_dirty |= !surface.popup_arrivals.is_empty()
                        || !surface.popup_leaving.is_empty()
                        || (surface.state.scroll_px - surface.scroll_target).abs() > 0.01;
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        eprintln!("Bwliss: notification overlay presented");
                    }
                }
                self.dirty_notifications = keep_dirty;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.notify_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: notifications render failed: {message}");
                    self.notify_error = Some(message);
                }
                self.dirty_notifications = false;
            }
        }
    }

    pub(super) fn set_notifications_scale(&mut self, scale: f64) {
        if let Some(surface) = self.notify_surface.as_mut() {
            if (surface.scale - scale).abs() < f64::EPSILON {
                return;
            }
            surface.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            surface.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (surface.logical_w, surface.logical_h);
            let device = self.renderer.device();
            if let Some(target) = surface.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            surface.ui = None;
            self.dirty_notifications = true;
        }
    }
}
