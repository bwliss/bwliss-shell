// SPDX-License-Identifier: MPL-2.0
//! Notification service polling, popup surface lifecycle and notification-center UI.

use super::*;

/// Whether popup expiry clocks should be frozen: only on the settled popup
/// stack, never while the shade owns the surface or the stack is closing.
/// Opening an inline reply clears `hover`, so the reply state pauses expiry
/// on its own and typed text cannot be lost to a timeout.
fn popup_expiry_pause(
    notifications_open: bool,
    closing: bool,
    input_settled: bool,
    has_hover: bool,
    reply_open: bool,
) -> bool {
    !notifications_open && !closing && input_settled && (has_hover || reply_open)
}

/// Whether the notification an inline reply targets is still retained
/// (active in history/popups). A closed/replaced notification must not keep
/// reply state alive and freeze popup expiry indefinitely.
fn reply_target_present(snapshot: &NotificationStoreSnapshot, id: u32) -> bool {
    snapshot
        .history
        .iter()
        .any(|notification| notification.id == id)
        || snapshot
            .popups
            .iter()
            .any(|notification| notification.id == id)
}

/// Popup and shade lifetime is independent from overlays stacked above it.
/// A screenshot or launcher only changes which surface receives input; it
/// does not make notification content unnecessary.
fn notification_overlay_needed(
    notifications_open: bool,
    control_centre_open: bool,
    has_popups: bool,
    has_exiting_popups: bool,
) -> bool {
    notifications_open || (!control_centre_open && (has_popups || has_exiting_popups))
}

/// A screenshot temporarily takes keyboard focus without dismissing the
/// notification shade or clearing an inline reply. Other focus loss keeps
/// the existing shade-dismiss and reply-clear behavior.
pub(super) fn should_close_notifications_on_focus_loss(
    screenshot_active: bool,
    closing: bool,
) -> bool {
    !screenshot_active && !closing
}

/// Hit-test the retained pointer position against the freshly built UI when
/// the surface entry animation finishes accepting input. Pointer events are
/// ignored for activation during entry, but their position is kept so a
/// stationary pointer still becomes a hover (and pauses popup expiry)
/// without needing another motion event.
fn settle_entry_hover_hit(
    pointer_pos: Option<(f32, f32)>,
    ui: Option<&NotificationsUi>,
) -> Option<NotifyHit> {
    let (x, y) = pointer_pos?;
    ui?.hit(x, y)
}

fn shade_scroll_spring(target: f32) -> glint::motion::Spring {
    glint::motion::Spring::new(
        target,
        glint::motion::SpringSpec {
            damping: 1.0,
            stiffness: 320.0,
        },
    )
}

fn place_reply_click(
    edit: &mut glint::text_input::TextEdit,
    x: f32,
    text_x: f32,
    max_w: f32,
    body_size: f32,
    extend: bool,
    select_word: bool,
) -> usize {
    let relative_x = (x - text_x).clamp(0.0, max_w);
    let index = edit.place_cursor_at_x(relative_x, extend, |text| {
        crate::render::paint::full_text_width(text, body_size, 0.0)
    });
    if select_word {
        edit.select_word_at(index);
    }
    index
}

impl App {
    pub(super) fn has_critical_unread_notification(&self) -> bool {
        self.notify_snapshot
            .history
            .iter()
            .take(self.notify_snapshot.unread_count as usize)
            .any(|item| item.urgency == bwliss_shell::notify::Urgency::Critical)
    }

    pub(super) fn notification_quiet_now(&self) -> bool {
        if !self.notification_prefs.quiet_hours {
            return false;
        }
        let now = self.clock_now();
        let minutes = u16::from(now.hour) * 60 + u16::from(now.minute);
        self.notification_prefs.quiet_window_active(minutes)
    }

    pub(super) fn apply_kit_windows(&mut self, list: Vec<bwliss_shell::kit::KitClient>) {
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

    pub(super) fn poll_windows(&mut self) {
        let Some(rx) = self.window_events.as_ref() else {
            return;
        };
        let mut latest = None;
        while let Ok(list) = rx.try_recv() {
            latest = Some(list);
        }
        if !self.atomical_shm_live {
            if let Some(list) = latest {
                self.apply_kit_windows(list);
            }
        }
    }

    pub(super) fn notify_popups_hover_paused(&self) -> bool {
        let Some(surface) = self.notify_surface.as_ref() else {
            return false;
        };
        popup_expiry_pause(
            self.notifications_open,
            surface.closing_at.is_some(),
            surface.input_settled,
            surface.state.hover.is_some(),
            surface.state.reply_open.is_some(),
        )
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
            if is_new {
                entering.push(popup.id);
                surface.popup_arrivals.insert(popup.id, now);
                surface.state.popup_enter.insert(popup.id, 0.0);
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
                .popup_rects
                .iter()
                .find_map(|(id, rect)| (*id == leaving.id).then_some(*rect))
            {
                let start_dy = match surface.state.drag_card {
                    Some((id, _, dy)) if id == leaving.id => dy,
                    _ => 0.0,
                };
                surface.popup_leaving.push(PopupLeaving {
                    notification: leaving.clone(),
                    started: now,
                    y: rect.y,
                    start_dy,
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

    pub(super) fn note_shade_transitions(
        &mut self,
        old: &NotificationStoreSnapshot,
        new: &NotificationStoreSnapshot,
        stagger_exit: bool,
    ) {
        let now = Instant::now();
        let Some(surface) = self.notify_surface.as_mut() else {
            return;
        };
        if self.motion.reduced {
            surface.shade_arrivals.clear();
            surface.shade_leaving.clear();
            surface.state.shade_enter.clear();
            return;
        }
        let mut entering = Vec::new();
        for item in &new.history {
            if !old.history.iter().any(|prev| prev.id == item.id) {
                entering.push(item.id);
                surface.shade_arrivals.insert(item.id, now);
                surface.state.shade_enter.insert(item.id, 0.0);
            }
        }
        if !entering.is_empty() {
            surface
                .shade_leaving
                .retain(|leaving| !entering.contains(&leaving.notification.id));
        }
        let mut exit_idx = 0usize;
        for leaving in &old.history {
            if new.history.iter().any(|item| item.id == leaving.id) {
                continue;
            }
            if surface
                .shade_leaving
                .iter()
                .any(|item| item.notification.id == leaving.id)
            {
                continue;
            }
            if let Some(rect) = surface
                .shade_rects
                .iter()
                .find_map(|(id, rect)| (*id == leaving.id).then_some(*rect))
            {
                let start_dx = match surface.state.drag_card {
                    Some((id, dx, _)) if id == leaving.id => dx,
                    _ => 0.0,
                };
                let delay_s = if stagger_exit {
                    (exit_idx.min(6) as f32) * 0.03
                } else {
                    0.0
                };
                exit_idx += 1;
                surface.shade_leaving.push(ShadeLeaving {
                    notification: leaving.clone(),
                    started: now,
                    delay_s,
                    y: rect.y,
                    height: rect.h,
                    start_dx,
                });
                if surface.shade_leaving.len() > 16 {
                    surface.shade_leaving.remove(0);
                }
            }
            surface.shade_arrivals.remove(&leaving.id);
            surface.state.shade_enter.remove(&leaving.id);
        }
        if !surface.shade_arrivals.is_empty() || !surface.shade_leaving.is_empty() {
            self.dirty_notifications = true;
        }
    }

    pub(super) fn poll_notifications(&mut self) {
        if self.notify_tick_checked.poll() {
            let quiet = self.notification_quiet_now()
                || (self.notification_prefs.dnd_fullscreen && self.fullscreen_active);
            self.notifications.set_silenced(quiet);
            let now_ms = unix_millis_now();
            let paused = self.notify_popups_hover_paused();
            if paused != self.notify_expiry_paused {
                self.notify_expiry_paused = paused;
                self.notifications.set_popup_expiry_paused(paused, now_ms);
            }
            if !paused {
                let _ = self.notifications.tick_expired(now_ms);
            }
        }
        if self.notify_surface.is_some() && self.notify_time_checked.poll() {
            self.invalidate_notify_ui();
        }
        let mut changed = false;
        while let Ok(event) = self.notify_events.try_recv() {
            match event {
                NotifyEvent::StoreChanged(snapshot) => {
                    if *snapshot != *self.notify_snapshot {
                        let old = self.notify_snapshot.clone();
                        if snapshot.history.len() > old.history.len() {
                            atomical::log_prod!(
                                "Bwliss: notification arrived ({} stored)",
                                snapshot.history.len()
                            );
                        }
                        if self.notifications_open {
                            self.note_shade_transitions(&old, &snapshot, false);
                        } else {
                            self.note_popup_transitions(&old, &snapshot);
                        }
                        self.notify_snapshot = snapshot;
                        changed = true;
                    }
                }
                NotifyEvent::Error(message) => {
                    if self.notify_error.as_deref() != Some(message.as_str()) {
                        atomical::log_prod!("Bwliss: notifications: {message}");
                        self.notify_error = Some(message);
                    }
                }
                NotifyEvent::ActionInvoked { .. } | NotifyEvent::Closed { .. } => {}
            }
        }
        if changed {
            self.prune_notify_reply_state();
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
            || self.notify_surface.as_ref().is_some_and(|surface| {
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
        // The screenshot is another Overlay surface, created after this one.
        // Keep notifications mapped underneath it so the frozen capture sees
        // the current shell state and closing capture restores live popups.
        let has_exiting_popups = !self.motion.reduced
            && self.notification_prefs.toast_enabled
            && self.notify_surface.as_ref().is_some_and(|surface| {
                surface.closing_at.is_none() && !surface.popup_leaving.is_empty()
            });
        let needed = notification_overlay_needed(
            self.notifications_open,
            self.control_centre.is_some(),
            !self.notify_snapshot.popups.is_empty(),
            has_exiting_popups,
        );
        if needed && self.notify_surface.is_none() {
            if let Err(err) = self.ensure_notify_surface() {
                atomical::log_error!("Bwliss: could not create notification overlay: {err}");
            } else if !self.notifications_open && !self.motion.reduced {
                if let Some(surface) = self.notify_surface.as_mut() {
                    let now = Instant::now();
                    for popup in &self.notify_snapshot.popups {
                        surface.popup_arrivals.insert(popup.id, now);
                        surface.state.popup_enter.insert(popup.id, 0.0);
                    }
                }
            }
        }
        if needed {
            if let Some(surface) = self.notify_surface.as_mut() {
                if self.notifications_open && surface.closing_at.is_some() {
                    surface.closing_at = None;
                    surface.ui_stale = true;
                    surface.input_settled = false;
                    surface.pointer_pos = None;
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
            surface.ui_stale = true;
        }
        self.dirty_notifications = true;
    }

    pub(super) fn tick_notify_animations(&mut self, dt: f32) {
        let look_ms_arrive = self.look.bar_ms(260.0) / 1000.0;
        let look_ms_leave = self.look.bar_ms(200.0) / 1000.0;
        let look_ms_shade_arrive = self.look.bar_ms(300.0) / 1000.0;
        let look_ms_shade_leave = self.look.bar_ms(240.0) / 1000.0;
        let reduced = self.motion.reduced;
        let dnd = self.notify_snapshot.dnd;
        let look = self.look.clone();
        let time_scale = (look.motion_scale * bwliss_shell::look::MOTION_BASELINE).max(0.0);
        let now = Instant::now();
        let mut rebuild = false;
        let mut redraw = false;
        let mut finished_popups = false;
        if let Some(surface) = self.notify_surface.as_mut() {
            let step = if reduced {
                1.0
            } else {
                let seconds = (look.bar_ms(180.0) / 1000.0).max(0.001);
                1.0 - (-dt.max(0.0) * 5.0 / seconds).exp()
            };
            let ripple_dt = now
                .saturating_duration_since(surface.ripple_last)
                .as_secs_f32()
                .min(0.1);
            surface.ripple_last = now;
            if dnd != surface.dnd_last {
                surface.dnd_last = dnd;
                if !reduced {
                    surface.state.dnd_pulse = 1.0;
                    surface.state.dnd_animating = true;
                }
            }
            rebuild |= surface.state.advance_control_anims(dt, dnd, &look, reduced);
            rebuild |= surface.state.advance_ripple(ripple_dt, reduced);
            surface.state.row_offsets.retain(|_, offset| {
                *offset *= 1.0 - step;
                rebuild = true;
                offset.abs() > 0.1
            });
            if let Some((id, dx, dy)) = surface.drag_snapback {
                if reduced {
                    surface.drag_snapback = None;
                    if surface
                        .state
                        .drag_card
                        .is_some_and(|(cur, _, _)| cur == id)
                    {
                        surface.state.drag_card = None;
                    }
                    rebuild = true;
                } else {
                    let decay = 1.0 - (-dt.max(0.0) * 18.0).exp();
                    let next_dx = dx * (1.0 - decay);
                    let next_dy = dy * (1.0 - decay);
                    if next_dx.abs() < 0.35 && next_dy.abs() < 0.35 {
                        surface.drag_snapback = None;
                        surface.state.drag_card = None;
                    } else {
                        surface.drag_snapback = Some((id, next_dx, next_dy));
                        surface.state.drag_card = Some((id, next_dx, next_dy));
                    }
                    rebuild = true;
                }
            }
            if surface.state.reply_open.is_some()
                && surface.state.reply_history.tick_blink(unix_millis_now())
            {
                rebuild = true;
            }
            let sb_alpha_target = if surface.sb_hover || surface.sb_dragging {
                1.0
            } else {
                surface
                    .scroll_at
                    .map(|at| {
                        let elapsed = now.saturating_duration_since(at).as_secs_f32();
                        if elapsed < 1.0 {
                            1.0
                        } else {
                            (1.0 - (elapsed - 1.0) / 0.6).clamp(0.0, 1.0)
                        }
                    })
                    .unwrap_or(0.0)
            };
            if (surface.state.scrollbar_alpha - sb_alpha_target).abs() > 0.004 {
                surface.state.scrollbar_alpha = if reduced {
                    sb_alpha_target
                } else {
                    surface.state.scrollbar_alpha
                        + (sb_alpha_target - surface.state.scrollbar_alpha)
                            * (1.0 - (-dt.max(0.0) * 16.0).exp())
                };
                rebuild = true;
            } else if surface.state.scrollbar_alpha != sb_alpha_target {
                surface.state.scrollbar_alpha = sb_alpha_target;
                rebuild = true;
            } else if sb_alpha_target > 0.0 && sb_alpha_target < 1.0 {
                rebuild = true;
            }
            let sb_hover_tgt = f32::from(surface.sb_hover || surface.sb_dragging);
            if (surface.sb_hover_t - sb_hover_tgt).abs() > 0.005 {
                surface.sb_hover_t = if reduced {
                    sb_hover_tgt
                } else {
                    surface.sb_hover_t + (sb_hover_tgt - surface.sb_hover_t) * 0.22
                };
                surface.state.scrollbar_hover_t = surface.sb_hover_t;
                rebuild = true;
            } else if surface.state.scrollbar_hover_t != sb_hover_tgt {
                surface.sb_hover_t = sb_hover_tgt;
                surface.state.scrollbar_hover_t = sb_hover_tgt;
                rebuild = true;
            }
            let sb_drag_tgt = f32::from(surface.sb_dragging);
            if (surface.sb_drag_t - sb_drag_tgt).abs() > 0.005 {
                surface.sb_drag_t = if reduced {
                    sb_drag_tgt
                } else {
                    surface.sb_drag_t + (sb_drag_tgt - surface.sb_drag_t) * 0.24
                };
                surface.state.scrollbar_drag_t = surface.sb_drag_t;
                rebuild = true;
            } else if surface.state.scrollbar_drag_t != sb_drag_tgt {
                surface.sb_drag_t = sb_drag_tgt;
                surface.state.scrollbar_drag_t = sb_drag_tgt;
                rebuild = true;
            }
            if reduced {
                if !surface.popup_arrivals.is_empty()
                    || !surface.popup_leaving.is_empty()
                    || !surface.state.popup_enter.is_empty()
                    || !surface.shade_arrivals.is_empty()
                    || !surface.shade_leaving.is_empty()
                    || !surface.state.shade_enter.is_empty()
                    || !surface.group_anims.is_empty()
                    || !surface.state.group_progress.is_empty()
                {
                    finished_popups = !surface.popup_leaving.is_empty();
                    surface.popup_arrivals.clear();
                    surface.popup_leaving.clear();
                    surface.state.popup_enter.clear();
                    surface.shade_arrivals.clear();
                    surface.shade_leaving.clear();
                    surface.state.shade_enter.clear();
                    surface.group_anims.clear();
                    surface.state.group_progress.clear();
                    rebuild = true;
                }
                if (surface.state.scroll_px - surface.scroll_target).abs() > 0.01 {
                    surface.scroll_spring.retarget(surface.scroll_target);
                    surface.scroll_spring.snap();
                    surface.state.scroll_px = surface.scroll_target;
                    rebuild = true;
                }
            } else {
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
                    let t = now.saturating_duration_since(leaving.started).as_secs_f32()
                        / look_ms_leave.max(0.001);
                    t < 1.0
                });
                if surface.popup_leaving.len() != before {
                    rebuild = true;
                    finished_popups = surface.popup_leaving.is_empty();
                }
                let shade_ids: Vec<u32> = surface.shade_arrivals.keys().copied().collect();
                for id in shade_ids {
                    let Some(start) = surface.shade_arrivals.get(&id).copied() else {
                        continue;
                    };
                    let t = (now.saturating_duration_since(start).as_secs_f32()
                        / look_ms_shade_arrive.max(0.001))
                    .clamp(0.0, 1.0);
                    if t >= 1.0 {
                        surface.shade_arrivals.remove(&id);
                        surface.state.shade_enter.remove(&id);
                    } else {
                        surface.state.shade_enter.insert(id, t);
                    }
                    rebuild = true;
                }
                let before_shade_leave = surface.shade_leaving.len();
                surface.shade_leaving.retain(|leaving| {
                    let elapsed =
                        now.saturating_duration_since(leaving.started).as_secs_f32() - leaving.delay_s;
                    elapsed < look_ms_shade_leave.max(0.001)
                });
                if surface.shade_leaving.len() != before_shade_leave {
                    rebuild = true;
                }
                let group_keys: Vec<String> = surface.group_anims.keys().cloned().collect();
                for key in group_keys {
                    let Some(anim) = surface.group_anims.get(&key).copied() else {
                        continue;
                    };
                    let t = (now.saturating_duration_since(anim.started).as_secs_f32()
                        / anim.duration_s.max(0.001))
                    .clamp(0.0, 1.0);
                    if t >= 1.0 {
                        surface.group_anims.remove(&key);
                        surface.state.group_progress.remove(&key);
                    } else {
                        let eased =
                            crate::render::paint::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0);
                        let val = anim.from + (anim.to - anim.from) * eased;
                        surface.state.group_progress.insert(key, val.clamp(0.0, 1.0));
                    }
                    rebuild = true;
                }
                if !surface.shade_leaving.is_empty() {
                    rebuild = true;
                }
                surface.scroll_spring.retarget(surface.scroll_target);
                if !surface.scroll_spring.is_settled() {
                    let scaled = dt.max(0.0) * time_scale;
                    if scaled > 0.0 {
                        surface.scroll_spring.step(scaled);
                    }
                    let next = surface.scroll_spring.value;
                    if (next - surface.state.scroll_px).abs() > 0.01
                        || surface.scroll_spring.is_settled()
                    {
                        surface.state.scroll_px = if surface.scroll_spring.is_settled() {
                            surface.scroll_target
                        } else {
                            next
                        };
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
        if finished_popups {
            self.sync_notify_surface_lifecycle();
        }
        if rebuild {
            if let Some(surface) = self.notify_surface.as_mut() {
                surface.ui_stale = true;
            }
            self.dirty_notifications = true;
        } else if redraw {
            self.dirty_notifications = true;
        }
    }

    pub(super) fn notify_top_offset(&self) -> f32 {
        let metrics = bar_surface_metrics(&self.look);
        metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px()
    }

    pub(super) fn ensure_notify_surface(&mut self) -> Result<(), String> {
        if self.notify_surface.is_some() {
            return Ok(());
        }
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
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
            shade_motion: Default::default(),
            row_targets: HashMap::new(),
            popup_rects: Vec::new(),
            shade_rects: Vec::new(),
            ui_stale: true,
            closing_at: None,
            keyboard_exclusive: false,
            input_settled: false,
            state: NotifyUiState {
                dnd_t: f32::from(self.notify_snapshot.dnd),
                ..NotifyUiState::default()
            },
            scroll_target: 0.0,
            scroll_spring: shade_scroll_spring(0.0),
            scroll_at: None,
            sb_hover: false,
            sb_dragging: false,
            sb_hover_t: 0.0,
            sb_drag_t: 0.0,
            ripple_last: Instant::now(),
            drag_snapback: None,
            group_anims: HashMap::new(),
            shade_arrivals: HashMap::new(),
            shade_leaving: Vec::new(),
            dnd_last: self.notify_snapshot.dnd,
            popup_arrivals: HashMap::new(),
            popup_leaving: Vec::new(),
            drag: None,
            reply_drag: false,
            reply_last_click: None,
            reply_input_rect: None,
            pointer_pos: None,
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
        if !self.notifications_open {
            self.destroy_notify_surface();
            return;
        }
        self.notifications_open = false;
        if let Some(surface) = self.notify_surface.as_mut() {
            if surface.closing_at.is_none() {
                surface.closing_at = Some(Instant::now());
                surface.state.hover = None;
                surface.state.pressed = None;
                surface.state.clear_reply();
                surface.drag = None;
                surface.pointer_pos = None;
                surface.keyboard_exclusive = false;
                surface
                    .layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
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
            surface.state.clear_reply();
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
        atomical::log_prod!("Bwliss: notification centre closed");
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
                if surface.closing_at.is_none() {
                    surface.state.scroll_px = 0.0;
                    surface.scroll_target = 0.0;
                    surface.scroll_spring = shade_scroll_spring(0.0);
                }
                surface.scroll_at = Some(Instant::now());
                surface.sb_hover = false;
                surface.sb_dragging = false;
                surface.sb_hover_t = 0.0;
                surface.sb_drag_t = 0.0;
                surface.drag_snapback = None;
                surface.state.drag_card = None;
                surface.state.ripple = None;
                surface.state.dnd_t = f32::from(self.notify_snapshot.dnd);
                surface.state.dnd_animating = false;
                surface.state.dnd_pulse = 0.0;
                surface.dnd_last = self.notify_snapshot.dnd;
                surface.group_anims.clear();
                surface.state.group_progress.clear();
                surface.shade_arrivals.clear();
                surface.state.shade_enter.clear();
                surface.shade_leaving.clear();
                surface.shade_rects.clear();
                surface.state.clear_reply();
                surface.state.hover = None;
                surface.state.pressed = None;
                surface.row_targets.clear();
                surface.state.row_offsets.clear();
                surface.popup_arrivals.clear();
                surface.state.popup_enter.clear();
                surface.popup_leaving.clear();
                surface.popup_rects.clear();
                surface.closing_at = None;
            }
            atomical::log_prod!("Bwliss: notification centre opened");
        }
        self.dirty_bar = true;
        self.invalidate_notify_ui();
        self.sync_notify_surface_lifecycle();
    }

    pub(super) fn refresh_notify_snapshot(&mut self) {
        self.refresh_notify_snapshot_with_stagger(false);
    }

    pub(super) fn refresh_notify_snapshot_with_stagger(&mut self, stagger_exit: bool) {
        let snapshot = Arc::new(self.notifications.snapshot());
        if *snapshot != *self.notify_snapshot {
            let old = self.notify_snapshot.clone();
            if self.notifications_open {
                self.note_shade_transitions(&old, &snapshot, stagger_exit);
            } else {
                self.note_popup_transitions(&old, &snapshot);
            }
            self.notify_snapshot = snapshot;
            self.prune_notify_reply_state();
            self.dirty_bar = true;
            self.invalidate_notify_ui();
            self.sync_notify_surface_lifecycle();
        }
    }

    /// Drop inline-reply state when its notification is no longer retained
    /// by the store (dismissed from another surface, closed via D-Bus, or
    /// replaced/trimmed), so reply_open cannot freeze popup expiry forever.
    fn prune_notify_reply_state(&mut self) {
        let Some(reply_id) = self
            .notify_surface
            .as_ref()
            .and_then(|surface| surface.state.reply_open)
        else {
            return;
        };
        if reply_target_present(&self.notify_snapshot, reply_id) {
            return;
        }
        let mut cleared = false;
        if let Some(surface) = self.notify_surface.as_mut() {
            if surface.state.reply_open == Some(reply_id) {
                surface.state.clear_reply();
                cleared = true;
            }
        }
        if cleared {
            self.sync_notify_keyboard_interactivity();
            self.invalidate_notify_ui();
        }
    }

    #[allow(dead_code)]
    pub(super) fn save_notification_extra(&mut self, key: &'static str, value: serde_json::Value) {
        let mut prefs = self.prefs.clone();
        prefs.extra.insert(key.to_owned(), value);
        if let Err(err) = prefs.save() {
            atomical::log_error!("Bwliss: could not save notification preference {key}: {err}");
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
            | NotifyHit::ReplyInput(id)
            | NotifyHit::Invoke(id, _) => Some(id),
            _ => None,
        }
    }

    pub(super) fn activate_notify_hit(&mut self, hit: NotifyHit) {
        match hit {
            NotifyHit::Close(id) => {
                if self.notifications.close(id) {
                    atomical::log_prod!("Bwliss: notification {id} dismissed");
                }
                self.refresh_notify_snapshot();
            }
            NotifyHit::Invoke(id, key) => {
                if !self.notifications.invoke_action(id, &key) {
                    atomical::log_warn_i!("Bwliss: notification action ignored for {id}:{key}");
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
                            atomical::log_warn_i!("Bwliss: notification default action ignored for {id}");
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
                self.refresh_notify_snapshot_with_stagger(true);
            }
            NotifyHit::ToggleDnd => {
                self.save_notification_setting(
                    crate::render::paint::NotificationSetting::DoNotDisturb,
                    (!self.notify_snapshot.dnd).into(),
                );
            }
            NotifyHit::ToggleGroup(key) => {
                let now = Instant::now();
                let reduced = self.motion.reduced;
                let unfold_s = (self.look.bar_ms(320.0) / 1000.0).max(0.05);
                let fold_s = (self.look.bar_ms(240.0) / 1000.0).max(0.05);
                if let Some(surface) = self.notify_surface.as_mut() {
                    let was_expanded = surface.state.expanded_groups.contains(&key);
                    let cur = surface.state.group_progress_for(&key, was_expanded);
                    let next_expanded = if was_expanded {
                        surface.state.expanded_groups.remove(&key);
                        false
                    } else {
                        surface.state.expanded_groups.insert(key.clone());
                        true
                    };
                    if reduced {
                        surface.group_anims.remove(&key);
                        surface.state.group_progress.remove(&key);
                    } else {
                        let to = f32::from(next_expanded);
                        surface.state.group_progress.insert(key.clone(), cur);
                        surface.group_anims.insert(
                            key,
                            GroupAnim {
                                from: cur,
                                to,
                                started: now,
                                duration_s: if next_expanded { unfold_s } else { fold_s },
                            },
                        );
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
                    surface.group_anims.remove(&key);
                    surface.state.group_progress.remove(&key);
                }
                self.refresh_notify_snapshot_with_stagger(true);
            }
            NotifyHit::ExpandAll => {
                let now = Instant::now();
                let reduced = self.motion.reduced;
                let unfold_s = (self.look.bar_ms(320.0) / 1000.0).max(0.05);
                let fold_s = (self.look.bar_ms(240.0) / 1000.0).max(0.05);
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
                    for key in multi {
                        let was_expanded = surface.state.expanded_groups.contains(&key);
                        let cur = surface.state.group_progress_for(&key, was_expanded);
                        if expand {
                            surface.state.expanded_groups.insert(key.clone());
                        } else {
                            surface.state.expanded_groups.remove(&key);
                        }
                        if reduced {
                            surface.group_anims.remove(&key);
                            surface.state.group_progress.remove(&key);
                        } else if (cur - f32::from(expand)).abs() > 0.002 {
                            surface.state.group_progress.insert(key.clone(), cur);
                            surface.group_anims.insert(
                                key,
                                GroupAnim {
                                    from: cur,
                                    to: f32::from(expand),
                                    started: now,
                                    duration_s: if expand { unfold_s } else { fold_s },
                                },
                            );
                        }
                    }
                }
                self.invalidate_notify_ui();
            }
            NotifyHit::ReplyOpen(id) => {
                let now_ms = unix_millis_now();
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = Some(id);
                    surface.state.reply_text.clear();
                    surface.state.reply_cursor = 0;
                    surface.state.reply_anchor = 0;
                    surface.state.reply_history = glint::text_input::TextEditHistory::default();
                    surface.state.reset_reply_blink(now_ms);
                    surface.state.hover = None;
                    surface.state.pressed = None;
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
            NotifyHit::ReplyCancel => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.clear_reply();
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
                    atomical::log_prod!("Bwliss: notification {id} replied");
                }
                self.notifications.drop_popup(id);
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.clear_reply();
                }
                self.sync_notify_keyboard_interactivity();
                self.refresh_notify_snapshot();
            }
            NotifyHit::ReplyInput(_) | NotifyHit::Noop => {}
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
                    surface.state.clear_reply();
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(id) = reply_open {
                    self.activate_notify_hit(NotifyHit::ReplySend(id));
                }
            }
            _ => {
                let Some(mut edit) = self
                    .notify_surface
                    .as_ref()
                    .map(|surface| surface.state.reply_edit())
                else {
                    return;
                };
                let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(1024))
                else {
                    return;
                };
                let now_ms = unix_millis_now();
                let mut changed = false;
                let mut handled = false;
                if let Some(surface) = self.notify_surface.as_mut() {
                    changed = surface.state.store_reply_edit(edit);
                    if outcome.handled {
                        surface.state.reset_reply_blink(now_ms);
                        handled = true;
                    }
                }
                if changed || handled {
                    self.invalidate_notify_ui();
                }
            }
        }
    }

    fn notify_reply_text_geometry(
        &self,
        id: u32,
    ) -> Option<(crate::notify_ui::HitBox, f32, f32, f32)> {
        let surface = self.notify_surface.as_ref()?;
        if surface.state.reply_open != Some(id) {
            return None;
        }
        let rect = surface
            .ui
            .as_ref()
            .and_then(|ui| ui.hit_box(&crate::notify_ui::NotifyHit::ReplyInput(id)))
            .or(surface.reply_input_rect)?;
        let text_x = rect.x + crate::notify_ui::reply_input_pad_x(&self.look);
        let max_w = (rect.w - crate::notify_ui::reply_input_pad_x(&self.look) * 2.0).max(10.0);
        let body_size = crate::notify_ui::reply_body_size(&self.look);
        Some((rect, text_x, max_w, body_size))
    }

    fn notify_reply_place_caret(&mut self, id: u32, x: f32, extend: bool, select_word: bool) {
        let Some((rect, text_x, max_w, body_size)) = self.notify_reply_text_geometry(id) else {
            return;
        };
        let mut edit = self
            .notify_surface
            .as_ref()
            .map(|surface| surface.state.reply_edit())
            .unwrap_or_default();
        let _ = place_reply_click(&mut edit, x, text_x, max_w, body_size, extend, select_word);
        let now_ms = unix_millis_now();
        if let Some(surface) = self.notify_surface.as_mut() {
            surface.state.store_reply_edit(edit);
            surface.state.reset_reply_blink(now_ms);
            surface.reply_drag = true;
            surface.reply_input_rect = Some(rect);
        }
        self.invalidate_notify_ui();
    }

    fn notify_reply_double_clicked(&self) -> bool {
        self.notify_surface
            .as_ref()
            .and_then(|surface| surface.reply_last_click)
            .is_some_and(|at| at.elapsed() < Duration::from_millis(400))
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
        // Retain pointer position even during the surface entry animation
        // (when input is ignored) so settling can re-hit-test it.
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.pointer_pos = Some((x, y));
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.pointer_pos = None;
                }
            }
            _ => {}
        }
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if !input_settled {
                    return;
                }
                let reply_drag = self
                    .notify_surface
                    .as_ref()
                    .is_some_and(|surface| surface.reply_drag);
                if reply_drag {
                    if let Some(id) = self
                        .notify_surface
                        .as_ref()
                        .and_then(|surface| surface.state.reply_open)
                    {
                        self.notify_reply_place_caret(id, x, true, false);
                    }
                    return;
                }
                let sb_dragging = self
                    .notify_surface
                    .as_ref()
                    .is_some_and(|surface| surface.sb_dragging);
                if sb_dragging {
                    let sb_target = self
                        .notify_surface
                        .as_ref()
                        .and_then(|surface| surface.ui.as_ref())
                        .and_then(|ui| {
                            let track = ui.scrollbar_track?;
                            let frac = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
                            Some(frac * ui.max_scroll.max(0.0))
                        });
                    if let (Some(surface), Some(target)) =
                        (self.notify_surface.as_mut(), sb_target)
                    {
                        surface.scroll_target = target;
                        surface.scroll_spring.retarget(target);
                        surface.scroll_at = Some(Instant::now());
                        if self.motion.reduced {
                            surface.scroll_spring.snap();
                            surface.state.scroll_px = target;
                        }
                        surface.ui_stale = true;
                        self.dirty_notifications = true;
                    }
                    return;
                }
                let (hit, over_sb) = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .map(|ui| {
                        (
                            ui.hit(x, y),
                            self.notifications_open
                                && ui.scrollbar_track.is_some_and(|track| track.contains(x, y)),
                        )
                    })
                    .unwrap_or((None, false));
                let mut dirty = false;
                if let Some(surface) = self.notify_surface.as_mut() {
                    if surface.sb_hover != over_sb {
                        surface.sb_hover = over_sb;
                        if over_sb {
                            surface.scroll_at = Some(Instant::now());
                        }
                        dirty = true;
                    }
                    if let Some(drag) = surface.drag.as_mut() {
                        let dx = x - drag.start.0;
                        let dy = y - drag.start.1;
                        if dx.abs() > 4.0 || dy.abs() > 4.0 {
                            drag.moved = true;
                        }
                        if drag.moved {
                            if let Some(id) = drag.card_id {
                                surface.drag_snapback = None;
                                surface.state.drag_card = Some((id, dx, dy));
                                dirty = true;
                            }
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
                    surface.reply_drag = false;
                    surface.sb_hover = false;
                    surface.sb_dragging = false;
                    if let Some((id, dx, dy)) = surface.state.drag_card {
                        surface.drag_snapback = Some((id, dx, dy));
                    }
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
                let sb_press = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .and_then(|ui| {
                        let track = ui.scrollbar_track?;
                        (self.notifications_open && track.contains(x, y)).then(|| {
                            let frac = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
                            frac * ui.max_scroll.max(0.0)
                        })
                    });
                if let Some(target) = sb_press {
                    if let Some(surface) = self.notify_surface.as_mut() {
                        surface.sb_dragging = true;
                        surface.sb_hover = true;
                        surface.scroll_target = target;
                        surface.scroll_spring.retarget(target);
                        surface.scroll_at = Some(Instant::now());
                        if self.motion.reduced {
                            surface.scroll_spring.snap();
                            surface.state.scroll_px = target;
                        }
                        surface.state.hover = None;
                        surface.state.pressed = None;
                        surface.drag = None;
                    }
                    self.invalidate_notify_ui();
                    return;
                }
                let (hit, hit_rect) = self
                    .notify_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .map(|ui| {
                        let hit = ui.hit(x, y);
                        let rect = hit.as_ref().and_then(|h| ui.hit_box(h));
                        (hit, rect)
                    })
                    .unwrap_or((None, None));
                if let Some(NotifyHit::ReplyInput(id)) = hit.clone() {
                    let double = self.notify_reply_double_clicked();
                    if let Some(surface) = self.notify_surface.as_mut() {
                        surface.state.hover = Some(NotifyHit::ReplyInput(id));
                        surface.state.pressed = None;
                        surface.drag = None;
                        surface.reply_last_click = if double { None } else { Some(Instant::now()) };
                    }
                    self.notify_reply_place_caret(id, x, false, double);
                    return;
                }
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.reply_drag = false;
                }
                let card_id = self.notify_card_at(x, y);
                let ripple_scale = self.look.ms(1000.0) / 1000.0;
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.hover = hit.clone();
                    surface.state.pressed = hit.clone();
                    if let (Some(h), Some(rect)) = (hit, hit_rect) {
                        if h.supports_ripple() {
                            surface.state.start_ripple(
                                h,
                                (x - rect.x, y - rect.y),
                                self.motion.reduced,
                                ripple_scale,
                            );
                            surface.ripple_last = Instant::now();
                        }
                    }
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
                if self
                    .notify_surface
                    .as_ref()
                    .is_some_and(|surface| surface.sb_dragging)
                {
                    if let Some(surface) = self.notify_surface.as_mut() {
                        surface.sb_dragging = false;
                        surface.scroll_at = Some(Instant::now());
                    }
                    self.invalidate_notify_ui();
                    return;
                }
                if self
                    .notify_surface
                    .as_ref()
                    .is_some_and(|surface| surface.reply_drag)
                {
                    if let Some(surface) = self.notify_surface.as_mut() {
                        surface.reply_drag = false;
                    }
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
                    }
                    if let Some(surface) = self.notify_surface.as_mut() {
                        surface.state.drag_card = None;
                        surface.drag_snapback = None;
                    }
                    if should_dismiss {
                        return;
                    }
                }
                if drag.as_ref().is_some_and(|drag| drag.moved) {
                    if let Some(surface) = self.notify_surface.as_mut() {
                        if let Some((id, dx, dy)) = surface.state.drag_card {
                            if self.motion.reduced {
                                surface.state.drag_card = None;
                                surface.drag_snapback = None;
                            } else {
                                surface.drag_snapback = Some((id, dx, dy));
                            }
                        }
                    }
                    return;
                }
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.drag_card = None;
                    surface.drag_snapback = None;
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
                let (px, max_scroll) = {
                    let Some(surface) = self.notify_surface.as_ref() else {
                        return;
                    };
                    let Some(ui) = surface.ui.as_ref() else {
                        return;
                    };
                    let Some(area) = ui.history_area else {
                        return;
                    };
                    if !area.contains(x, y) {
                        return;
                    }
                    let notches = glint::scroll::axis_notches(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                    );
                    (glint::scroll::scroll_px(notches, area.h), ui.max_scroll)
                };
                if let Some(surface) = self.notify_surface.as_mut() {
                    let target = (surface.scroll_target + px).clamp(0.0, max_scroll.max(0.0));
                    surface.scroll_at = Some(Instant::now());
                    if (target - surface.scroll_target).abs() > 0.01 {
                        surface.scroll_target = target;
                        surface.scroll_spring.retarget(target);
                        surface.state.hover = None;
                        surface.state.pressed = None;
                        if self.motion.reduced {
                            surface.scroll_spring.snap();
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
                surface.ui_stale,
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
        let build_open = open
            || self
                .notify_surface
                .as_ref()
                .is_some_and(|s| s.closing_at.is_some());
        if needs_build {
            let snap = self.notify_snapshot.clone();
            let prefs = self.notification_prefs.clone();
            let mut state_clone = self
                .notify_surface
                .as_ref()
                .map(|surface| surface.state.clone())
                .unwrap_or_default();
            let leave_secs = (self.look.bar_ms(200.0) / 1000.0).max(0.001);
            let shade_leave_secs = (self.look.bar_ms(240.0) / 1000.0).max(0.001);
            state_clone.leaving = self
                .notify_surface
                .as_ref()
                .map(|surface| {
                    surface
                        .popup_leaving
                        .iter()
                        .filter_map(|leaving| {
                            let progress =
                                now.saturating_duration_since(leaving.started).as_secs_f32()
                                    / leave_secs;
                            (progress < 1.0).then(|| LeavingPopup {
                                notification: leaving.notification.clone(),
                                progress: progress.clamp(0.0, 1.0),
                                y: leaving.y,
                                start_dy: leaving.start_dy,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            state_clone.shade_leaving = self
                .notify_surface
                .as_ref()
                .map(|surface| {
                    surface
                        .shade_leaving
                        .iter()
                        .filter_map(|leaving| {
                            let elapsed = (now
                                .saturating_duration_since(leaving.started)
                                .as_secs_f32()
                                - leaving.delay_s)
                                .max(0.0);
                            let progress = elapsed / shade_leave_secs;
                            (progress < 1.0).then(|| crate::notify_ui::LeavingShadeCard {
                                notification: leaving.notification.clone(),
                                progress: progress.clamp(0.0, 1.0),
                                y: leaving.y,
                                height: leaving.height,
                                start_dx: leaving.start_dx,
                                show_app_name: true,
                                show_avatar: true,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut icons: std::collections::HashMap<u32, Arc<IconAsset>> =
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
                .chain(
                    self.notify_surface
                        .as_ref()
                        .into_iter()
                        .flat_map(|surface| surface.shade_leaving.iter().map(|l| &l.notification)),
                )
            {
                if let Some(asset) = resolve_notification_icon(&mut self.icons, notification) {
                    icons.insert(notification.id, asset);
                }
            }
            let quiet = self.notification_quiet_now();
            let top_offset = self.notify_top_offset();
            let build = |state: &NotifyUiState| {
                build_notifications_ui_animated(
                    &snap,
                    &prefs,
                    build_open,
                    self.motion.theme(),
                    &self.look,
                    width,
                    height,
                    top_offset,
                    &icons,
                    state,
                    unix_millis_now(),
                    quiet,
                )
            };
            let mut ui = build(&state_clone);
            let max_scroll = ui.max_scroll;
            if let Some(surface) = self.notify_surface.as_mut() {
                let mut retargeted = false;
                if !self.motion.reduced
                    && surface.closing_at.is_none()
                    && surface.group_anims.is_empty()
                {
                    surface
                        .state
                        .row_offsets
                        .retain(|key, _| ui.row_targets.contains_key(key));
                    for (key, target) in &ui.row_targets {
                        if let Some(old) = surface.row_targets.get(key) {
                            let displacement = old - target;
                            if displacement.abs() > 0.1 {
                                *surface.state.row_offsets.entry(key.clone()).or_default() +=
                                    displacement;
                                retargeted = true;
                            }
                        }
                    }
                }
                if retargeted {
                    state_clone
                        .row_offsets
                        .clone_from(&surface.state.row_offsets);
                    ui = build(&state_clone);
                }
                surface.row_targets.clone_from(&ui.row_targets);
                surface.shade_rects.clone_from(&ui.shade_rects);
                surface.state.scroll_px = surface.state.scroll_px.clamp(0.0, max_scroll);
                surface.scroll_target = surface.scroll_target.clamp(0.0, max_scroll);
                surface.scroll_spring.retarget(surface.scroll_target);
                if max_scroll <= 0.5 {
                    surface.scroll_at = None;
                }
                surface.ui = Some(ui);
                surface.ui_stale = false;
            }
        }

        let default_anchor = HitBox {
            x: (width - self.look.dp(50.0)).max(0.0),
            y: self.look.dp(4.0),
            w: self.look.dp(30.0),
            h: self.look.dp(28.0),
        };
        let anchor = self.notify_anchor().unwrap_or(default_anchor);

        let closing = self
            .notify_surface
            .as_ref()
            .is_some_and(|surface| surface.closing_at.is_some());
        let Some(surface) = self.notify_surface.as_ref() else {
            return;
        };
        let mut shade_motion = surface.shade_motion.clone();
        let (transition_frame, done) = surface
            .ui
            .as_ref()
            .and_then(|ui| ui.background.as_ref())
            .map(|background| {
                shade_motion.frame(
                    background,
                    anchor,
                    closing,
                    now,
                    &self.look,
                    self.motion.reduced,
                )
            })
            .unwrap_or((None, closing));
        if done {
            self.destroy_notify_surface();
            self.sync_notify_surface_lifecycle();
            return;
        }
        let rects: Vec<[f32; 4]> = {
            let Some(surface) = self.notify_surface.as_ref() else {
                return;
            };
            let Some(ui) = surface.ui.as_ref() else {
                return;
            };
            if closing {
                Vec::new()
            } else if open {
                vec![[0.0, 0.0, width, height]]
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
        let entering = transition_frame.is_some();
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
            match (&transition_frame, &ui.background, &ui.content, &ui.chrome) {
                (Some((face, morph)), _, Some(content), Some(chrome)) => {
                    let rect = morph.rect;
                    let panel = HitBox {
                        x: rect.x,
                        y: rect.y,
                        w: rect.w,
                        h: rect.h,
                    };
                    let clip = crate::render::BlurClip {
                        rect: [rect.x, rect.y, rect.w, rect.h],
                        radius: morph.radius,
                        feather: 0.0,
                    };
                    let fade = |source: &Scene, scissor: HitBox| {
                        let mut layer = Scene::new([0.0; 4]);
                        layer.append_transformed(source, (0.0, 0.0), morph.content_alpha);
                        layer.clip = Some([scissor.x, scissor.y, scissor.w, scissor.h]);
                        layer.clipped_rounded(morph.blur, clip)
                    };
                    if morph.content_alpha <= 0.0 {
                        self.renderer.render(target, face)
                    } else {
                        let chrome = fade(chrome, panel);
                        if let Some(history) = ui
                            .content_clip
                            .and_then(|viewport| viewport.intersect(panel))
                        {
                            let content = fade(content, history);
                            self.renderer
                                .render_layers(target, &[face, &content, &chrome])
                        } else {
                            self.renderer.render_layers(target, &[face, &chrome])
                        }
                    }
                }
                (_, Some(background), Some(content), Some(chrome)) => {
                    let mut background = background.clone();
                    if let Some(face) = background.rects.first_mut() {
                        face.radii = self.look.bar_panel_radii(
                            face.radii[0],
                            (face.x, face.x + face.w),
                            Some((anchor.x, anchor.x + anchor.w)),
                        );
                    }
                    self.renderer
                        .render_layers(target, &[&background, content, chrome])
                }
                _ => self.renderer.render(target, &ui.scene),
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.notify_error = None;
                let mut keep_dirty = entering;
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.shade_motion = shade_motion;
                    surface.input_settled = !entering;
                    if !open && !closing {
                        if let Some(ui) = &surface.ui {
                            surface.popup_rects.clone_from(&ui.popup_rects);
                        }
                    }
                    if !surface.input_settled {
                        surface.state.pressed = None;
                    }
                    keep_dirty |= !surface.popup_arrivals.is_empty()
                        || !surface.popup_leaving.is_empty()
                        || !surface.shade_arrivals.is_empty()
                        || !surface.shade_leaving.is_empty()
                        || !surface.group_anims.is_empty()
                        || !surface.state.row_offsets.is_empty()
                        || surface.state.ripple_active()
                        || surface.state.control_anims.values().any(|a| a.is_animating())
                        || surface.state.card_hover.values().any(|&v| v > 0.004 && v < 0.996)
                        || surface.state.dnd_animating
                        || (surface.state.dnd_t - f32::from(self.notify_snapshot.dnd)).abs() > 0.004
                        || (surface.sb_hover_t - f32::from(surface.sb_hover || surface.sb_dragging)).abs() > 0.005
                        || (surface.sb_drag_t - f32::from(surface.sb_dragging)).abs() > 0.005
                        || surface.drag_snapback.is_some()
                        || surface.scroll_at.is_some_and(|at| {
                            now.saturating_duration_since(at) < Duration::from_millis(1650)
                        })
                        || !surface.scroll_spring.is_settled()
                        || (surface.state.scroll_px - surface.scroll_target).abs() > 0.01;
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        atomical::log_prod!("Bwliss: notification overlay presented");
                    }
                }
                // Reflow and arrival can move a hit under a stationary pointer.
                if !entering && !closing {
                    let hit = {
                        let surface = self.notify_surface.as_ref();
                        settle_entry_hover_hit(
                            surface.and_then(|surface| surface.pointer_pos),
                            surface.and_then(|surface| surface.ui.as_ref()),
                        )
                    };
                    let mut changed = false;
                    if let Some(surface) = self.notify_surface.as_mut() {
                        if surface.state.hover != hit {
                            surface.state.hover = hit;
                            changed = true;
                        }
                    }
                    if changed {
                        if let Some(surface) = self.notify_surface.as_mut() {
                            surface.ui_stale = true;
                        }
                        keep_dirty = true;
                    }
                }
                self.dirty_notifications = keep_dirty;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.notify_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: notifications render failed: {message}");
                    self.notify_error = Some(message);
                }
                self.dirty_notifications = false;
            }
        }
    }

    pub(super) fn set_notifications_scale(&mut self, scale: f64) {
        if let Some(surface) = self.notify_surface.as_mut() {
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
            surface.ui_stale = true;
            self.dirty_notifications = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_expiry_pauses_for_hover_and_inline_reply_only_when_settled() {
        // Hover pauses the popup stack.
        assert!(popup_expiry_pause(false, false, true, true, false));
        // Opening a reply clears hover; reply state must pause on its own.
        assert!(popup_expiry_pause(false, false, true, false, true));
        assert!(popup_expiry_pause(false, false, true, true, true));
        // No interaction or not yet settled -> clocks keep running.
        assert!(!popup_expiry_pause(false, false, true, false, false));
        assert!(!popup_expiry_pause(false, false, false, false, true));
        // The shade owns the surface and closing stack must not hold timers.
        assert!(!popup_expiry_pause(true, false, true, true, true));
        assert!(!popup_expiry_pause(false, true, true, true, true));
    }

    #[test]
    fn popup_surface_remains_needed_under_other_overlay_surfaces() {
        assert!(notification_overlay_needed(false, false, true, false));
        assert!(notification_overlay_needed(true, true, false, false));
        assert!(!notification_overlay_needed(false, true, true, false));
        assert!(!notification_overlay_needed(false, false, false, false));
    }

    #[test]
    fn final_popup_keeps_layer_alive_only_during_its_exit() {
        assert!(notification_overlay_needed(false, false, false, true));
        assert!(!notification_overlay_needed(false, false, false, false));
        assert!(!notification_overlay_needed(false, true, false, true));
    }

    #[test]
    fn screenshot_focus_preserves_notification_shade_and_reply_state() {
        assert!(!should_close_notifications_on_focus_loss(true, false));
        assert!(!should_close_notifications_on_focus_loss(true, true));
        assert!(should_close_notifications_on_focus_loss(false, false));
        assert!(!should_close_notifications_on_focus_loss(false, true));
    }

    #[test]
    fn reply_target_presence_tracks_history_and_popups() {
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: Vec::new(),
            unread_count: 0,
            dnd: false,
        };
        assert!(!reply_target_present(&snapshot, 7));
        let notification = bwliss_shell::notify::Notification {
            id: 7,
            app_name: "app".to_owned(),
            app_icon: None,
            summary: "title".to_owned(),
            body: "body".to_owned(),
            actions: Vec::new(),
            urgency: bwliss_shell::notify::Urgency::Normal,
            timeout_ms: 0,
            timestamp_ms: 0,
            sequence: 1,
            popup: false,
            desktop_entry: None,
            category: None,
            transient: false,
            resident: false,
            image: None,
            image_path: None,
            progress: None,
        };
        let snapshot = NotificationStoreSnapshot {
            popups: Vec::new(),
            history: vec![notification],
            unread_count: 1,
            dnd: false,
        };
        assert!(reply_target_present(&snapshot, 7));
        assert!(!reply_target_present(&snapshot, 8));
    }

    #[test]
    fn settling_entry_re_hits_stored_pointer_and_pauses_hover() {
        let notification = bwliss_shell::notify::Notification {
            id: 7,
            app_name: "app".to_owned(),
            app_icon: None,
            summary: "title".to_owned(),
            body: "body".to_owned(),
            actions: Vec::new(),
            urgency: bwliss_shell::notify::Urgency::Normal,
            timeout_ms: 1_000,
            timestamp_ms: 0,
            sequence: 1,
            popup: true,
            desktop_entry: None,
            category: None,
            transient: false,
            resident: false,
            image: None,
            image_path: None,
            progress: None,
        };
        let snapshot = NotificationStoreSnapshot {
            popups: vec![notification.clone()],
            history: vec![notification],
            unread_count: 1,
            dnd: false,
        };
        let ui = build_notifications_ui_animated(
            &snapshot,
            &NotificationPrefs::default(),
            false,
            &ThemePalette::default(),
            &LookConfig::default(),
            960.0,
            600.0,
            46.0,
            &HashMap::new(),
            &NotifyUiState::default(),
            0,
            false,
        );
        let card = ui.popup_rect(7).expect("popup card rect");
        let inside = (card.x + card.w * 0.5, card.y + card.h * 0.5);
        let hit = settle_entry_hover_hit(Some(inside), Some(&ui));
        assert!(hit.is_some(), "stored pointer over settled card must hit");
        assert!(popup_expiry_pause(false, false, true, hit.is_some(), false));
        // Pointer left during entry (stored cleared) or is outside the card.
        assert_eq!(settle_entry_hover_hit(None, Some(&ui)), None);
        assert_eq!(
            settle_entry_hover_hit(Some((card.x - 30.0, card.y - 30.0)), Some(&ui)),
            None
        );
        assert_eq!(settle_entry_hover_hit(Some(inside), None), None);
    }

    #[test]
    fn reply_click_places_caret_extends_selection_and_double_click_selects_word() {
        let size = 12.0;
        let text_x = 40.0;
        let max_w = 300.0;
        let mut edit = glint::text_input::TextEdit::with_text("hello world");
        let world_start = text_x + crate::render::paint::full_text_width("hello ", size, 0.0);
        // Click at the start of "world" without a double click places the caret.
        place_reply_click(&mut edit, world_start, text_x, max_w, size, false, false);
        assert!(!edit.has_selection());
        assert_eq!(edit.cursor(), 6);
        // Dragging extends the selection from the original anchor.
        let end_x = text_x + crate::render::paint::full_text_width("hello world", size, 0.0);
        place_reply_click(&mut edit, end_x, text_x, max_w, size, true, false);
        assert_eq!(edit.selected_text(), "world");
        // Double click selects the word under the pointer.
        let mut doubled = glint::text_input::TextEdit::with_text("hello world");
        place_reply_click(
            &mut doubled,
            world_start + 2.0,
            text_x,
            max_w,
            size,
            false,
            true,
        );
        assert_eq!(doubled.selected_text(), "world");
        // Clicks outside the text clamp to the start/end and keep the selection.
        let mut clamped = glint::text_input::TextEdit::with_text("abc");
        place_reply_click(&mut clamped, -50.0, text_x, max_w, size, false, false);
        assert_eq!(clamped.cursor(), 0);
        place_reply_click(&mut clamped, 9999.0, text_x, max_w, size, false, false);
        assert_eq!(clamped.cursor(), 3);
    }
}
