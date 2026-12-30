// SPDX-License-Identifier: MPL-2.0
//! Bar surface geometry, auto-hide, model, spotlight input region.

use super::dock::dock_window_count_detail;
use super::*;
use crate::render::paint::{nearest_app_slot, BarApp, BarAppDrag};
use bwliss_shell::shell_prefs;

impl App {
    pub(super) fn refresh_clock(&mut self) {
        self.clock.last_fetch.reset();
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
        let enabled_target = f32::from(self.look.bar.enabled);
        if (self.bar.enabled_spring.target() - enabled_target).abs() > 0.001 {
            self.bar.enabled_spring.retarget(enabled_target);
        }
        if !self.bar.enabled_spring.is_settled() {
            if self.motion.reduced {
                self.bar.enabled_spring.snap();
            } else {
                self.bar.enabled_spring.step(dt);
            }
            self.dirty_bar = true;
            if self.surface_edit_active() {
                self.mark_widgets_dirty();
            }
        }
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
        let pointer_hold = self.surface_edit_active()
            || self.bar.revealed
            || self.bar.hover.is_some()
            || self.bar.pressed.is_some()
            || self
                .bar
                .leave_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(450))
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
            let style = glint::motion::active_style();
            self.bar.hide_duration = style.scaled_secs(if target > 0.5 { 0.24 } else { 0.19 });
        }
        if (self.bar.hide_progress - self.bar.hide_to).abs() > 0.001 {
            if self.motion.reduced || self.bar.hide_duration <= 0.0 {
                self.bar.hide_progress = self.bar.hide_to;
                self.bar.hide_elapsed = self.bar.hide_duration;
            } else {
                self.bar.hide_elapsed =
                    (self.bar.hide_elapsed + dt.max(0.0)).min(self.bar.hide_duration);
                let t = (self.bar.hide_elapsed / self.bar.hide_duration).clamp(0.0, 1.0);
                let style = glint::motion::active_style();
                let eased = if self.bar.hide_to > self.bar.hide_from {
                    style.emphasized_accel_curve(t)
                } else {
                    style.emphasized_decel_curve(t)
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
        let mut model = BarModel::new(self.bar.logical_w as f32);
        model.workspaces = self.workspace_bar.clone();
        model.status = bar_status_from(&self.status);
        model.media = bar_media_from(&self.status);
        model.media_art = self.media_art_asset.clone();
        if let Some(media) = self.status.media.as_ref() {
            let base = media.position_ms.unwrap_or(0);
            let elapsed = if media.status == status::PlaybackState::Playing {
                self.bar.media_position_at.elapsed().as_millis() as u64
            } else {
                0
            };
            model.media_progress = media.length_ms.filter(|&len| len > 0).map_or(0.0, |len| {
                (base.saturating_add(elapsed) as f32 / len as f32).clamp(0.0, 1.0)
            });
            model.media_rotation = self.bar.media_rotation;
            model.media_can_previous = self
                .media_dialog
                .as_ref()
                .is_none_or(|d| d.controls.can_go_previous_now());
            model.media_can_next = self
                .media_dialog
                .as_ref()
                .is_none_or(|d| d.controls.can_go_next_now());
        }
        model.tray = self.tray_items.clone();
        model.corner_radius = shell_prefs::bar_radius(&self.prefs.extra);
        model.apps = self.bar_apps();
        model.notif_unread = self.notify_snapshot.unread_count;
        model.notif_critical = self.has_critical_unread_notification();
        model.notif_dnd = self.notify_snapshot.dnd;
        model.clock = Some(self.clock.clock.clone());
        model.weather = self.weather.clone();
        model.keyboard_layout = self.keyboard_layout.clone();
        let atomical_snap = self.atomical_reader.as_ref().map(|r| r.read());
        let focused_client = self
            .kit_windows
            .iter()
            .find(|client| client.focused && !client.minimized);
        let compositor_alive = atomical_snap
            .as_ref()
            .is_some_and(|s| s.is_compositor_alive());
        let live_atomical = atomical_snap
            .filter(|s| s.is_compositor_alive() && s.focused_window_id != 0);
        if let Some(snap) = live_atomical {
            let atom_title = snap.focused_title_str().trim();
            let atom_app_id = snap.focused_app_id_str().trim();
            let fallback_client = self
                .kit_windows
                .iter()
                .find(|c| c.id == snap.focused_window_id)
                .or(focused_client);
            model.active_window = if !atom_title.is_empty() {
                Some(atom_title.to_owned())
            } else {
                fallback_client
                    .and_then(|c| c.title.clone())
                    .map(|t| t.trim().to_owned())
                    .filter(|t| !t.is_empty())
            };
            model.active_window_icon = self
                .dock_items
                .iter()
                .find(|item| {
                    item.windows.iter().any(|w| w.id == snap.focused_window_id)
                        || (!atom_app_id.is_empty() && item.key.eq_ignore_ascii_case(atom_app_id))
                })
                .and_then(|item| {
                    self.dock_icons
                        .get(&item.key)
                        .and_then(|cached| cached.asset.clone())
                });
        } else if compositor_alive {

            model.active_window = None;
            model.active_window_icon = None;
        } else {
            model.active_window = focused_client
                .and_then(|client| client.title.clone())
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty());
            model.active_window_icon = focused_client.and_then(|client| {
                self.dock_items
                    .iter()
                    .find(|item| item.windows.iter().any(|w| w.id == client.id))
                    .and_then(|item| {
                        self.dock_icons
                            .get(&item.key)
                            .and_then(|cached| cached.asset.clone())
                    })
            });
        }
        model.privacy_active = self.screen_is_captured();
        model
    }

    fn bar_apps(&self) -> Vec<BarApp> {
        if !self.look.bar.show_apps
            || shell_prefs::bar_apps_style(&self.prefs.extra) != shell_prefs::BAR_APPS_ICONS
        {
            return Vec::new();
        }
        self.visible_dock_items()
            .map(|item| BarApp {
                name: item.name.clone(),
                icon: self
                    .dock_icons
                    .get(&item.key)
                    .and_then(|cached| cached.asset.clone()),
                running: item.running,
                focused: item.focused,
            })
            .collect()
    }

    fn bar_app_slot_at(&self, model: &BarModel, x: f32) -> Option<usize> {
        nearest_app_slot(&full_bar_layout(model, &self.look, 0.0, None).apps_slots, x)
    }

    /// Shows the dragged app in the slot it would land in.
    fn apply_bar_app_drag(&self, model: &mut BarModel) {
        let Some(drag) = self.bar.drag_app.as_ref().filter(|drag| drag.active) else {
            return;
        };
        let Some(from) = self
            .visible_dock_items()
            .position(|item| item.key == drag.key)
            .filter(|from| *from < model.apps.len())
        else {
            return;
        };
        let index = self
            .bar_app_slot_at(model, drag.current_x)
            .and_then(|to| self.plan_app_move(&drag.key, to))
            .map_or(from, |(_, plan)| plan.to);
        let app = model.apps.remove(from);
        model.apps.insert(index, app);
        model.app_drag = Some(BarAppDrag {
            index,
            x: drag.current_x,
        });
        model.hover = Some(BarHit::App(index));
        model.pressed = model.hover;
    }

    /// Tracks a press on an app until it is released. Returns whether the
    /// event belonged to a drag and needs no further handling.
    fn bar_app_drag_event(&mut self, kind: &PointerEventKind, x: f32, y: f32) -> bool {
        match kind {
            PointerEventKind::Press { button, .. } => {
                self.bar.drag_app = None;
                if *button == BTN_LEFT {
                    let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                    if let Some(BarHit::App(index)) = hit {
                        let key = self
                            .visible_dock_items()
                            .nth(index)
                            .map(|item| item.key.clone());
                        self.bar.drag_app = key.map(|key| AppDrag::new(key, x));
                    }
                }
                false
            }
            PointerEventKind::Motion { .. } => {
                let Some(drag) = self.bar.drag_app.as_mut() else {
                    return false;
                };
                drag.follow(x);
                self.dirty_bar |= drag.active;
                drag.active
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let Some(drag) = self.bar.drag_app.take().filter(|drag| drag.active) else {
                    return false;
                };
                let model = self.bar_hover_model();
                if let Some(to) = self.bar_app_slot_at(&model, x) {
                    self.move_dock_app(&drag.key, to);
                }
                self.bar.pressed = None;
                self.bar.hover = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                self.dirty_bar = true;
                true
            }
            PointerEventKind::Leave { .. } => {
                self.bar.drag_app = None;
                false
            }
            _ => false,
        }
    }

    pub(super) fn activate_bar_app(&mut self, index: usize) {
        let item = self.visible_dock_items().nth(index).cloned();
        if let Some(item) = item {
            self.activate_dock_app(item, None);
        }
    }

    fn open_bar_app_menu(&mut self, index: usize, x: f32) {
        let anchor_y = self.bar_menu_anchor_y();
        self.open_dock_app_menu(index, x, anchor_y);
    }

    fn bar_menu_anchor_y(&self) -> f32 {
        if self.look.bar.position == "bottom" {
            self.screen_logical_size().map_or(0.0, |(_, h)| h as f32) - self.look.dp(8.0)
        } else {
            self.tray_bar_offset()
        }
    }

    pub(super) fn bar_model(&self) -> BarModel {
        let mut model = self.bar_hover_model();
        model.hover = self.bar.hover;
        model.pressed = self.bar.pressed;
        self.apply_bar_app_drag(&mut model);
        model.time = self.clock.time.clone();
        model.date = self.clock.date.clone();
        model.mark_tint = self.motion.theme().logo_tint(self.prefs.logo_color);
        model.tray = self
            .tray_items
            .iter()
            .map(|item| {
                let mut item = item.clone();
                item.menu_open = self.tray_menu_item.as_deref() == Some(item.key.as_str());
                item
            })
            .collect();
        model.tip = self.bar.tip_motion.and_then(|motion| {
            self.bar.tooltip.current().map(|(label, detail)| BarTip {
                title: label.to_owned(),
                detail: detail.map(str::to_owned),
                slot: match self.bar.hover {
                    Some(BarHit::Tray(index)) if index != usize::MAX => Some(index),
                    _ => None,
                },
                app: self.bar.tip_app,
                alpha: motion.alpha,
                scale: motion.scale,
                y_offset: motion.y_offset,
            })
        });
        model
    }

    pub(super) fn sync_bar_tooltip(&mut self, now: Instant) {
        let tip_info: Option<(String, Option<String>)> = if self.look.bar_full() {
            match self.bar.hover {
                Some(BarHit::Tray(index)) => {
                    let item = if index == usize::MAX {
                        self.tray_items.first().or_else(|| self.tray_items.last())
                    } else {
                        self.tray_items.get(index)
                    };
                    item.filter(|item| !item.menu_open && !item.title.trim().is_empty())
                        .map(|item| {
                            let detail = if !item.detail.trim().is_empty() {
                                Some(item.detail.trim().to_owned())
                            } else if item.attention {
                                Some("Wants your attention".to_owned())
                            } else {
                                None
                            };
                            (item.title.clone(), detail)
                        })
                }
                Some(BarHit::App(index))
                    if self.look.dock.show_tooltips
                        && !self.bar.drag_app.as_ref().is_some_and(|drag| drag.active) => self
                    .visible_dock_items()
                    .nth(index)
                    .map(|item| (item.name.clone(), dock_window_count_detail(item.windows.len()))),
                _ => None,
            }
        } else {
            None
        };
        // Keep the last anchor while the tooltip fades out.
        if tip_info.is_some() {
            self.bar.tip_app = match self.bar.hover {
                Some(BarHit::App(index)) => Some(index),
                _ => None,
            };
        }
        let (enter_ms, exit_ms) = tooltip_timing(&self.look);
        let shift = self.look.bar_dp(8.0);
        self.bar.tip_motion = self.bar.tooltip.update(
            tip_info
                .as_ref()
                .map(|(title, detail)| (title.as_str(), detail.as_deref())),
            now,
            enter_ms,
            exit_ms,
            shift,
        );
    }

    pub(super) fn bar_media(&self) -> Option<BarMedia> {
        bar_media_from(&self.status)
    }

    pub(super) fn adapter_label(&self) -> String {
        let summary = self.renderer.adapter_summary();
        format!("{} ({:?})", summary.name, summary.device_type)
    }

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

    pub(super) fn initial_settings_size(&self) -> (u32, u32) {
        let Some((screen_w, screen_h)) = self.screen_logical_size() else {
            return (SETTINGS_DEFAULT_W, SETTINGS_DEFAULT_H);
        };
        let metrics = bar_surface_metrics(&self.look);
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

    pub(super) fn focused_workspace(&self) -> Option<u32> {
        self.workspace_bar
            .workspaces
            .iter()
            .find(|workspace| workspace.focused)
            .map(|workspace| workspace.id)
    }

    pub(super) fn dispatch_workspace_view(&mut self, id: u32) {
        if (1..=31).contains(&id) && self.send_shm_command(atomical::ShmCommand::view_tag(id)) {
            return;
        }
        match self.workspaces.dispatch_view(id) {
            DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
            DispatchOutcome::Unavailable => {
                atomical::log_error!("Bwliss: workspace {id} click ignored: Kit IPC is unavailable");
            }
            DispatchOutcome::Failed => {
                atomical::log_error!("Bwliss: workspace {id} click ignored: could not start view worker");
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
        if !part::owns(Part::Bar) {
            self.dirty_bar = false;
            return;
        }
        if self.surface_edit_active() {
            self.mark_widgets_dirty();
        }

        if !self.bar.configured && (self.look.bar.enabled || !self.bar_presented_once) {
            return;
        }
        let enabled_val = self.bar.enabled_spring.value.clamp(0.0, 1.0);
        let sliding_out = !self.look.bar.enabled && enabled_val > 0.005;
        let model = self.bar_model();
        self.motion.bar.update_window_marquee(&model, &self.look);
        let anim = self.motion.bar.snapshot();
        let base_scene = if sliding_out {
            let mut look = self.look.clone();
            look.bar.enabled = true;
            bar_scene_animated_with_look(&model, self.motion.theme(), &anim, &look)
        } else {
            bar_scene_animated_with_look(&model, self.motion.theme(), &anim, &self.look)
        };
        let auto_slide = if self.look.bar.auto_hide {
            self.bar.hide_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let enable_slide = 1.0 - enabled_val;
        let combined_slide = auto_slide.max(enable_slide);
        let scene = if combined_slide > 0.001 {
            let slide_dist = self.bar.logical_h as f32 + self.look.bar_top_margin_px();
            let shift_y = if self.look.bar.position == "bottom" {
                combined_slide * slide_dist
            } else {
                -combined_slide * slide_dist
            };
            let mut shifted = Scene::new([0.0; 4]);
            shifted.append_scaled_transformed(
                &base_scene,
                (0.0, 0.0),
                1.0,
                (0.0, shift_y),
                (1.0 - 0.1 * auto_slide).min(1.0),
            );
            shifted
        } else {
            base_scene
        };
        self.bar_scene_cache = Some(scene.clone());
        self.update_bar_input_region(&anim);
        let Some(target) = self.bar.target.as_mut() else {
            return;
        };
        match self.renderer.render(target, &scene) {
            Ok(RenderOutcome::Presented) => {
                self.bar_presented_once = true;
                self.dirty_bar = !self.bar.enabled_spring.is_settled()
                    || (self.look.bar.auto_hide
                        && (self.bar.hide_progress - self.bar.hide_to).abs() > 0.001);
                self.bar_render_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => self.log_bar_render_error(err.to_string()),
        }
    }

    pub(super) fn log_bar_render_error(&mut self, message: String) {
        if self.bar_render_error.as_deref() != Some(message.as_str()) {
            atomical::log_error!("Bwliss: bar render failed: {message}");
            self.bar_render_error = Some(message);
        }
    }

    pub(super) fn update_bar_input_region(&mut self, anim: &BarAnim) {
        let Ok(region) = Region::new(&self.compositor_state) else {
            return;
        };
        if !self.look.bar.enabled {
            self.bar
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            return;
        }
        let model = self.bar_model();
        let rects = bar_input_rects_with_anim(&model, &self.look, anim);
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
            let metrics = bar_surface_metrics(&self.look);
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
        let (w, h) = (self.bar.logical_w, self.bar.logical_h);
        if (self.bar.scale - scale).abs() < f64::EPSILON
            && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, self.bar.layer.wl_surface(), w, h)
        {
            return;
        }
        self.bar.scale = scale;
        apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, self.bar.layer.wl_surface(), w, h, scale);
        let device = self.renderer.device();
        if let Some(target) = self.bar.target.as_mut() {
            target.resize(device, w, h, scale);
        }
        self.dirty_bar = true;
    }

    pub(super) fn open_bar_menu(&mut self, x: f32) {
        let toggle =
            |label: &str, key: &'static str, on: bool, divider_before: bool| DockMenuChoice {
                label: label.to_owned(),
                action: DockMenuAction::TogglePref(key),
                danger: false,
                icon: if on { "toggle_on" } else { "toggle_off" },
                divider_before,
            };
        let bar = &self.look.bar;
        let options = vec![
            toggle("Start", "showStart", bar.show_start, false),
            toggle("Workspaces", "showWorkspaces", bar.show_workspaces, false),
            toggle("Media", "showMedia", bar.show_media, false),
            toggle("Clock", "showClock", bar.show_clock, false),
            toggle(
                "Notifications",
                "showNotifications",
                bar.show_notifications,
                false,
            ),
            toggle("System", "showSystem", bar.show_system, false),
            toggle("Tray icons", "showTray", bar.show_tray, false),
            toggle("Window title", "showWindow", bar.show_window, false),
            toggle("Apps", "showApps", bar.show_apps, false),
            toggle("Privacy", "showPrivacy", bar.show_privacy, false),
            toggle("Power", "showPower", bar.show_power, false),
            toggle("Floating bar", "barPopupMode", bar.popup_mode, true),
            DockMenuChoice {
                label: "Bar Settings".to_owned(),
                action: DockMenuAction::OpenBarSettings,
                danger: false,
                icon: "settings",
                divider_before: true,
            },
        ];
        let anchor_y = self.bar_menu_anchor_y();
        self.present_dock_menu(options, None, "bar".to_owned(), x, anchor_y);
    }

    pub(super) fn bar_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, raw_y) = (position.0 as f32, position.1 as f32);
        let y = if self.look.bar.position == "bottom" {
            self.bar.logical_h as f32 - raw_y
        } else {
            raw_y
        };
        if self.bar_app_drag_event(kind, x, y) {
            return;
        }
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if self.look.bar.auto_hide {
                    self.bar.revealed = true;
                    self.bar.leave_at = None;
                }
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                let ctrl = if hit == Some(BarHit::Media) {
                    self.media_bar_control_at(x, y)
                } else {
                    None
                };
                let play_hover = ctrl == Some("play-pause");
                let prev_hover = ctrl == Some("previous");
                let next_hover = ctrl == Some("next");
                if hit != self.bar.hover
                    || play_hover != self.bar.media_play_hover
                    || prev_hover != self.bar.media_prev_hover
                    || next_hover != self.bar.media_next_hover
                {
                    self.bar.hover = hit;
                    self.bar.media_play_hover = play_hover;
                    self.bar.media_prev_hover = prev_hover;
                    self.bar.media_next_hover = next_hover;
                    self.dirty_bar = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                let changed = self.bar.hover.take().is_some()
                    | self.bar.pressed.take().is_some()
                    | self.bar.media_play_hover
                    | self.bar.media_play_pressed
                    | self.bar.media_prev_hover
                    | self.bar.media_prev_pressed
                    | self.bar.media_next_hover
                    | self.bar.media_next_pressed;
                self.bar.media_play_hover = false;
                self.bar.media_play_pressed = false;
                self.bar.media_prev_hover = false;
                self.bar.media_prev_pressed = false;
                self.bar.media_next_hover = false;
                self.bar.media_next_pressed = false;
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
                let ctrl = if hit == Some(BarHit::Media) {
                    self.media_bar_control_at(x, y)
                } else {
                    None
                };
                self.bar.hover = hit;
                self.bar.pressed = hit;
                self.bar.media_play_hover = ctrl == Some("play-pause");
                self.bar.media_play_pressed = ctrl == Some("play-pause");
                self.bar.media_prev_hover = ctrl == Some("previous");
                self.bar.media_prev_pressed = ctrl == Some("previous");
                self.bar.media_next_hover = ctrl == Some("next");
                self.bar.media_next_pressed = ctrl == Some("next");
                self.dirty_bar = true;
            }
            PointerEventKind::Press { button, .. }
                if *button == BTN_RIGHT || *button == BTN_MIDDLE =>
            {
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                self.bar.hover = hit;
                self.bar.pressed = hit;
                self.bar.media_play_pressed = false;
                self.bar.media_prev_pressed = false;
                self.bar.media_next_pressed = false;
                self.dirty_bar = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.bar.pressed.take();
                self.bar.media_play_pressed = false;
                self.bar.media_prev_pressed = false;
                self.bar.media_next_pressed = false;
                let hit = bar_hit_with_look(&self.bar_hover_model(), x, y, &self.look);
                let ctrl = if hit == Some(BarHit::Media) {
                    self.media_bar_control_at(x, y)
                } else {
                    None
                };
                self.bar.hover = hit;
                self.bar.media_play_hover = ctrl == Some("play-pause");
                self.bar.media_prev_hover = ctrl == Some("previous");
                self.bar.media_next_hover = ctrl == Some("next");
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
                    && matches!(hit, None | Some(BarHit::Workspaces | BarHit::Workspace(_)))
                {
                    self.open_bar_menu(x);
                } else if let (Some(pressed), Some(hit)) = (pressed, hit) {
                    if pressed == hit {
                        if let BarHit::Tray(index) = hit {
                            if *button == BTN_RIGHT {
                                self.tray_bar_right_click(index, x, y);
                            } else {
                                self.tray_bar_secondary(index, x, y);
                            }
                        } else if let (BTN_RIGHT, BarHit::App(index)) = (*button, hit) {
                            self.open_bar_app_menu(index, x);
                        } else if let (BTN_MIDDLE, BarHit::Workspace(id)) = (*button, hit) {
                            self.dispatch_workspace_view(id);
                        } else if *button == BTN_RIGHT && hit == BarHit::Notifications {
                            let desired = !self.notify_snapshot.dnd;
                            self.save_notification_setting(
                                crate::render::paint::NotificationSetting::DoNotDisturb,
                                desired.into(),
                            );
                            atomical::log_prod!(
                                "Bwliss: notifications DND {}",
                                if desired { "on" } else { "off" }
                            );
                        }
                    }
                }
            }

            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } => {

                let vertical_delta = (glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                ) * 120.0)
                    .round() as i32;
                let horizontal_delta = (glint::scroll::axis_notches(
                    horizontal.absolute,
                    horizontal.discrete,
                    horizontal.value120,
                ) * 120.0)
                    .round() as i32;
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
