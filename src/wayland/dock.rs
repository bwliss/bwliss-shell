// SPDX-License-Identifier: MPL-2.0
//! Dock surface, pin preferences, icon cache, menu and pointer handling.

use super::*;

/// Dock strip visibility decision: the strip shows only when its pref is
/// on AND no desktop visualiser widget owns the bottom edge. Pure so the
/// lifecycle wiring (`sync_dock_visualiser` call sites) is testable
/// without a live App.
pub(super) fn dock_visualiser_should_show(enabled: bool, has_desktop_widget: bool) -> bool {
    enabled && !has_desktop_widget
}

/// Lucid `DockItem.qml` tooltip detail / dock-menu subtitle: the item's
/// window count with singular/plural ("1 window" / "N windows"), `None`
/// when the app has no windows.
pub(super) fn dock_window_count_detail(window_count: usize) -> Option<String> {
    match window_count {
        0 => None,
        1 => Some("1 window".to_owned()),
        count => Some(format!("{count} windows")),
    }
}

/// Lucid `DockItem.qml` tooltip delay (450 ms hover timer), scaled by the
/// motion preference; reduced motion shows the tooltip immediately.
pub(super) fn dock_tooltip_delay_ms(look: &LookConfig, reduced: bool) -> f32 {
    if reduced {
        0.0
    } else {
        look.ms(450.0)
    }
}

/// Whether the tooltip delay has elapsed for a hover that started
/// `elapsed_ms` ago.
pub(super) fn dock_tooltip_delay_ready(elapsed_ms: f32, delay_ms: f32) -> bool {
    elapsed_ms >= delay_ms.max(0.0)
}

/// Remap the generic tracker scale ramp (0.75 -> 1) onto Lucid
/// `DockTooltip.qml`'s 0.92 -> 1 about the bottom edge, no overshoot.
pub(super) fn dock_tooltip_scale(tracker_scale: f32) -> f32 {
    let t = ((tracker_scale - 0.75) / 0.25).clamp(0.0, 1.0);
    0.92 + 0.08 * t
}

/// Lucid `DockTooltip.qml` lift: `dp(4)` while hovered, settling back as
/// the tooltip fades out (driven by the tracker alpha here).
pub(super) fn dock_tooltip_lift_px(look: &LookConfig, alpha: f32) -> f32 {
    look.dp(4.0) * alpha.clamp(0.0, 1.0)
}

/// Lucid `ContextMenu.qml` `actionGlyph` for a `.desktop` action name.
pub(super) fn dock_desktop_action_glyph(name: &str) -> &'static str {
    let lowered = name.to_lowercase();
    if lowered.contains("settings") || lowered.contains("preferences") {
        "settings"
    } else if lowered.contains("new") || lowered.contains("window") {
        "open_in_new"
    } else {
        "play_arrow"
    }
}

/// Finds the `AppIndex` entry for a dock item: by desktop id (`.desktop`
/// suffix-insensitive, case-insensitive) against the candidate ids (item
/// key, live window app id, pin app id), falling back to the display name.
pub(super) fn dock_desktop_entry_index(
    index: &bwliss_shell::apps::AppIndex,
    candidates: &[String],
    name: &str,
) -> Option<usize> {
    let base = |id: &str| {
        id.trim()
            .to_lowercase()
            .trim_end_matches(".desktop")
            .to_owned()
    };
    let wanted: Vec<String> = candidates
        .iter()
        .map(|candidate| base(candidate))
        .filter(|candidate| !candidate.is_empty() && !candidate.starts_with("client:"))
        .collect();
    if !wanted.is_empty() {
        if let Some(found) = index
            .entries
            .iter()
            .position(|entry| wanted.iter().any(|candidate| candidate == &base(&entry.id)))
        {
            return Some(found);
        }
    }
    let name = name.trim();
    if !name.is_empty() {
        return index
            .entries
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(name));
    }
    None
}

/// Lucid dock context-menu enter duration (`Theme.durEnter`, motion-scaled).
pub(super) fn dock_menu_enter_ms(look: &LookConfig) -> f32 {
    look.ms(320.0)
}

/// Lucid dock context-menu exit duration (`Theme.durExit`, motion-scaled).
pub(super) fn dock_menu_exit_ms(look: &LookConfig) -> f32 {
    look.ms(190.0)
}

/// Scale a fully closed Lucid `ContextMenu.qml` card rests at.
pub(super) const DOCK_MENU_CLOSED_SCALE: f32 = 0.9;

/// One reversible menu segment: interpolate `(alpha, scale)` from the
/// segment's start values toward the open `(1, 1)` or closed `(0, 0.9)`
/// state at time-normalized `t`, on Lucid's emphasized decel (enter) /
/// accel (exit) bezier curves. Starting a segment from the current values
/// makes mid-flight reversals continuous, like QML `Behavior` retargeting.
pub(super) fn dock_menu_segment_transform(
    from_alpha: f32,
    from_scale: f32,
    opening: bool,
    t: f32,
) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let eased = if opening {
        crate::render::paint::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
    } else {
        crate::render::paint::cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15)
    };
    let (target_alpha, target_scale) = if opening {
        (1.0, 1.0)
    } else {
        (0.0, DOCK_MENU_CLOSED_SCALE)
    };
    (
        from_alpha + (target_alpha - from_alpha) * eased,
        from_scale + (target_scale - from_scale) * eased,
    )
}

impl App {
    pub(super) fn create_dock_surface(&mut self, animate_in: bool) -> Result<(), String> {
        if !self.look.dock.enabled {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Top,
            Some("bwliss-dock"),
            None,
        );
        let surface_h = dock_surface_height(&self.look) as u32;
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, surface_h);
        layer.set_margin(0, 0, 0, 0);
        layer.set_exclusive_zone(if self.look.dock.auto_hide {
            0
        } else {
            DOCK_EXCLUSIVE_ZONE as i32
        });
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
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
        let logical_w = self
            .screen_logical_size()
            .map_or(1280, |(width, _)| width.max(1));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, surface_h, 1.0)
            .map_err(|err| err.to_string())?;
        self.dock_surface = Some(DockSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h: surface_h,
            scale: 1.0,
            configured: false,
            pointer: DockPointerState::default(),
            tooltip: glint::widgets::TooltipTracker::new(),
            tip_motion: None,
            tip_index: None,
            tip_hover: None,
            pointer_x: None,
            input_rects: None,
            revealed: true,
            hide_progress: 0.0,
            hide_from: 0.0,
            hide_to: 0.0,
            hide_elapsed: 0.0,
            hide_duration: 0.19,
            enabled_spring: {
                let start = if animate_in && !self.motion.reduced {
                    0.0
                } else {
                    1.0
                };
                glint::motion::Spring::new(
                    start,
                    glint::motion::SpringSpec {
                        stiffness: 520.0,
                        damping: 0.94,
                    },
                )
                .with_target(1.0)
            },
            dynamic_wanted: false,
            dynamic_wanted_at: None,
            dynamic_hidden: false,
            leave_at: None,
            drag_pin: None,
        });
        self.dirty_dock = false;
        Ok(())
    }

    /// Strip height in surface logical pixels for the current look.
    pub(super) fn dock_visualiser_height_px(&self) -> u32 {
        self.look
            .dp(self.look.dock.visualiser.height)
            .round()
            .max(1.0) as u32
    }

    pub(super) fn create_dock_visualiser_surface(&mut self) -> Result<(), String> {
        if self.dock_visualiser_surface.is_some() {
            return Ok(());
        }
        let height = self.dock_visualiser_height_px();
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty visualiser input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        // Top band, mapped before the dock: same-band stacking puts the
        // strip directly beneath the dock panel, so Kit's layer glass
        // captures these bars as the dock's frosted backdrop.
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Top,
            Some("bwliss-dock-visualiser"),
            None,
        );
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, height);
        layer.set_margin(0, 0, 0, 0);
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
        let logical_w = self
            .screen_logical_size()
            .map_or(1280, |(width, _)| width.max(1));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, height, 1.0)
            .map_err(|err| err.to_string())?;
        self.dock_visualiser_surface =
            Some(DockVisualiserSurface::new(layer, target, logical_w, height));
        self.dirty_dock_visualiser = true;
        atomical::log_prod!("Bwliss: dock visualiser strip shown ({}px)", height);
        Ok(())
    }

    pub(super) fn destroy_dock_visualiser_surface(&mut self) {
        if let Some(mut strip) = self.dock_visualiser_surface.take() {
            strip.sampler.stop();
            drop(strip.target.take());
            drop(strip.layer);
            self.dirty_dock_visualiser = false;
            atomical::log_prod!("Bwliss: dock visualiser strip hidden");
        }
    }

    /// Live-reload sync for the strip (mirrors `sync_dock_visibility`):
    /// create/destroy on the enable toggle, resize on height change. A
    /// strip created after the dock would stack *above* it in the Top
    /// band, so creation while a dock surface exists remaps the dock
    /// afterwards to restore strip-below-dock order.
    /// Whether a desktop visualiser widget instance is on the board. Its
    /// bars own the bottom edge, so the dock strip must not draw too:
    /// with both live, the wide widget bars and the fine strip bars
    /// merge into one doubled-up visualiser (seen in live captures).
    pub(super) fn has_desktop_visualiser_widget(&self) -> bool {
        self.widgets.as_ref().is_some_and(|widgets| {
            widgets
                .board
                .instances
                .iter()
                .any(|instance| instance.kind == widgets::WidgetKind::Visualiser)
        })
    }

    pub(super) fn sync_dock_visualiser(&mut self) {
        let enabled = dock_visualiser_should_show(
            self.look.dock.visualiser.enabled,
            self.has_desktop_visualiser_widget(),
        );
        if enabled && self.dock_visualiser_surface.is_none() {
            let dock_mapped = self.dock_surface.is_some();
            if let Err(err) = self.create_dock_visualiser_surface() {
                atomical::log_error!("Bwliss: could not create dock visualiser surface: {err}");
                return;
            }
            if dock_mapped && self.dock_visualiser_surface.is_some() {
                if let Some(mut dock) = self.dock_surface.take() {
                    drop(dock.target.take());
                    drop(dock.layer);
                    self.dirty_dock = false;
                }
                if let Err(err) = self.create_dock_surface(false) {
                    atomical::log_error!("Bwliss: could not recreate dock surface: {err}");
                } else {
                    self.dirty_dock = true;
                }
            }
        } else if enabled {
            let want_h = self.dock_visualiser_height_px();
            if let Some(strip) = self.dock_visualiser_surface.as_mut() {
                if strip.logical_h != want_h {
                    strip.logical_h = want_h;
                    strip.layer.set_size(0, want_h);
                    strip.layer.commit();
                    self.dirty_dock_visualiser = true;
                }
            }
        } else if self.dock_visualiser_surface.is_some() {
            self.destroy_dock_visualiser_surface();
        }
    }

    /// Drives the dock visualiser strip sampler and idle fade. Runs every
    /// tick while the strip exists; a fresh cava frame (or fade motion)
    /// marks the strip dirty. Silence stops commits entirely once faded.
    pub(super) fn poll_dock_visualiser(&mut self, dt: f32) {
        // Strip/widget exclusivity is lifecycle-driven, not polled here:
        // `sync_dock_visualiser` runs on look reloads, once after widget
        // init, and on every `RouteResult::board_changed` (widget
        // add/remove), so this loop only drives the sampler and fade.
        let (width, density) = {
            let Some(strip) = self.dock_visualiser_surface.as_ref() else {
                return;
            };
            let density = widgets::Density::parse(&self.look.dock.visualiser.density)
                .unwrap_or(widgets::Density::Fine);
            (strip.logical_w.max(1) as f32, density)
        };
        let bands = widgets::visualiser_bar_count(width, density);
        let now = Instant::now();
        let mut changed = false;
        if let Some(strip) = self.dock_visualiser_surface.as_mut() {
            if strip.sampler.ensure_running(bands) {
                // Running at demand (or just spawned); drain below.
            }
            if let Some(frame) = strip.sampler.poll(now) {
                if !frame.levels.is_empty() {
                    strip.levels = frame.levels;
                }
                // Expiry frames carry cleared levels + active=false; keep
                // the last levels so the fade can dissolve them.
                strip.active = frame.active;
                changed = true;
            }
            let before = strip.fade;
            strip.fade = bwliss_shell::render::paint::dock_visualiser_fade_step(
                strip.fade,
                strip.active,
                dt,
            );
            if (strip.fade - before).abs() > 0.0005 {
                changed = true;
            }
            if strip.fade <= 0.001 && !strip.active {
                strip.levels.clear();
            }
        }
        if changed {
            self.dirty_dock_visualiser = true;
        }
    }

    pub(super) fn poll_dock(&mut self) {
        while let Some(update) = self.dock.try_next_update() {
            match update {
                DockUpdate::Snapshot(items) => {
                    if !self.atomical_shm_live {
                        self.apply_dock_snapshot(items);
                    }
                }
                DockUpdate::Error(message) => {
                    if !self.atomical_shm_live {
                        self.log_dock_error(message);
                    }
                }
                DockUpdate::GenieDone(done) => {
                    if !self.atomical_shm_live {
                        self.handle_genie_done(&done);
                    }
                }
            }
        }
        for outcome in self.dock.poll_focus_results() {
            if let Err(err) = outcome.result {
                self.log_dock_error(format!("focus client {} failed: {err}", outcome.id));
            }
        }
        for outcome in self.dock.poll_restore_results() {
            if let Err(err) = outcome.result {
                self.log_dock_error(format!("genie restore client {} failed: {err}", outcome.id));
            }
        }
        self.tick_dock_restore_fallback();
        self.tick_genie_targets_periodic();
    }

    /// The `app_id` KitWM matches genie flights by, for one dock item:
    /// a live window's app id first, then its pin (extra pin or service
    /// pinned config), then the item key itself.
    pub(super) fn dock_genie_app_id(&self, item: &DockItem) -> Option<String> {
        if let Some(app_id) = item.windows.iter().find_map(|window| {
            window
                .app_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        }) {
            return Some(app_id);
        }
        if let Some(pin) = self
            .dock_extra_pins_pref()
            .iter()
            .find(|pin| pin.key == item.key)
        {
            let app_id = pin.app_id.trim();
            if !app_id.is_empty() {
                return Some(app_id.to_owned());
            }
        }
        if let Some(pin) = self
            .dock
            .pinned()
            .iter()
            .find(|pin| pin.id == item.key || pin.app_id == item.key)
        {
            let app_id = pin.app_id.trim();
            if !app_id.is_empty() {
                return Some(app_id.to_owned());
            }
        }
        let key = item.key.trim();
        (!key.is_empty() && !key.starts_with("client:")).then(|| key.to_owned())
    }

    /// Top-left corner of the dock's output in global compositor
    /// coordinates. Bwliss binds one dock surface (the first output), so
    /// genie targets are published for that output only.
    fn dock_output_origin(&self) -> (i32, i32) {
        for output in self.output_state.outputs() {
            if let Some(info) = self.output_state.info(&output) {
                return info.location;
            }
        }
        (0, 0)
    }

    /// Whether the dock icons are actually on screen right now: surface
    /// exists and configured, dock enabled, not slid away, and not covered
    /// by the launcher growing out of it.
    fn dock_genie_visible(&self) -> bool {
        if !self.look.dock.enabled {
            return false;
        }
        let Some(dock) = self.dock_surface.as_ref() else {
            return false;
        };
        if !dock.configured || dock.hide_progress.clamp(0.0, 1.0) >= 0.99 {
            return false;
        }
        if self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.configured && launcher.dock_origin.is_some())
        {
            return false;
        }
        true
    }

    /// Visible icon rects in global compositor coordinates for the current
    /// layout, mirroring the painter's per-icon box (magnification, hover
    /// swell/lift, launch bounce, genie pulse) plus the hide slide, then
    /// clipped to the dock output. One entry per app id.
    fn collect_genie_targets(
        &self,
        model: &DockModel,
        layout: &DockLayout,
        anim: &DockAnim,
        hide_progress: f32,
    ) -> Vec<GenieTarget> {
        let Some((screen_w, screen_h)) = self.screen_logical_size() else {
            return Vec::new();
        };
        let Some(dock_h) = self.dock_surface.as_ref().map(|dock| dock.logical_h) else {
            return Vec::new();
        };
        let (out_x, out_y) = self.dock_output_origin();
        let surface_origin_y = out_y + screen_h as i32 - dock_h as i32;
        // Mirror render_dock's hide transform: content scales toward the
        // top-left origin while translating down out of the surface.
        let progress = hide_progress.clamp(0.0, 1.0);
        let y_scale = 1.0 - 0.15 * progress;
        let shift_y = if progress > 0.001 {
            progress * (layout.panel.h + self.look.dp(16.0))
        } else {
            0.0
        };
        let out_right = (out_x + screen_w as i32) as f32;
        let out_bottom = (out_y + screen_h as i32) as f32;

        let mut targets: Vec<GenieTarget> = Vec::new();
        for slot in &layout.slots {
            let Some(entry) = model.entries.get(slot.index) else {
                continue;
            };
            if entry.key == DOCK_LAUNCHER_KEY {
                continue;
            }
            let Some(item) = self.dock_items.iter().find(|item| item.key == entry.key) else {
                continue;
            };
            let Some(app_id) = self.dock_genie_app_id(item) else {
                continue;
            };
            if targets
                .iter()
                .any(|target: &GenieTarget| target.app_id.eq_ignore_ascii_case(&app_id))
            {
                continue;
            }
            let item_anim = anim.item_at(model, slot.index);
            let hover = item_anim.hover * (1.0 - item_anim.press);
            let factor =
                1.0 + self.look.dock_hover_swell(entry.running) * hover - 0.06 * item_anim.press;
            let lift = self.look.dock_hover_lift(entry.running) * hover
                + self.look.dock_press_offset() * item_anim.press;
            let size = slot.icon.w * factor * item_anim.genie_pulse.max(0.05);
            let bottom = slot.icon.bottom() - lift + item_anim.bounce;
            let local_x = slot.icon.cx() - size * 0.5;
            let local_y = (bottom - size) * y_scale + shift_y;
            let global_x = out_x as f32 + local_x;
            let global_y = surface_origin_y as f32 + local_y;
            let left = global_x.max(out_x as f32);
            let top = global_y.max(out_y as f32);
            let right = (global_x + size).min(out_right);
            let bottom_edge = (global_y + size * y_scale).min(out_bottom);
            let x = left.round() as i32;
            let y = top.round() as i32;
            let width = (right.round() as i32).saturating_sub(x);
            let height = (bottom_edge.round() as i32).saturating_sub(y);
            if width < 1 || height < 1 {
                continue;
            }
            targets.push(GenieTarget {
                app_id,
                x,
                y,
                width: width as u32,
                height: height as u32,
            });
        }
        targets
    }

    /// Recomputes the visible target batch from a laid-out model, caches it
    /// for restore lookups, and hands changes to the dock service for IPC
    /// publication. A hidden dock publishes an empty batch (nothing sent;
    /// restores fall back to KitWM's captured icon).
    fn update_genie_targets(&mut self, model: &DockModel, layout: &DockLayout, anim: &DockAnim) {
        let hide_progress = self
            .dock_surface
            .as_ref()
            .map_or(1.0, |dock| dock.hide_progress.clamp(0.0, 1.0));
        let targets = if self.dock_genie_visible() {
            self.collect_genie_targets(model, layout, anim, hide_progress)
        } else {
            Vec::new()
        };
        self.dock_genie_targets = targets.clone();
        if targets != self.dock_genie_published {
            let prev = std::mem::replace(&mut self.dock_genie_published, targets.clone());
            if self.atomical_shm_live {
                if targets.is_empty() {
                    let _ = self.send_shm_command(atomical::ShmCommand::genie_targets_clear());
                } else {
                    for target in &targets {
                        let unchanged = prev.iter().any(|p| p == target);
                        if !unchanged && target.width > 0 && target.height > 0 {
                            let _ = self.send_shm_command(atomical::ShmCommand::genie_target_upsert(
                                &target.app_id,
                                [target.x, target.y, target.width as i32, target.height as i32],
                            ));
                        }
                    }
                }
            } else {
                self.dock.set_genie_targets(targets);
            }
        }
        self.dock_genie_published_at = Some(Instant::now());
    }

    /// Periodic (500 ms, like Lucid) target refresh for the frames where
    /// the dock is idle and render_dock does not run.
    fn tick_genie_targets_periodic(&mut self) {
        let due = self
            .dock_genie_published_at
            .is_none_or(|at| at.elapsed() >= Duration::from_millis(500));
        if !due {
            return;
        }
        match self.dock_model() {
            Some(model) => {
                let rows = self.motion.dock_row_energies();
                let anim = self.motion.dock.snapshot();
                let layout = dock_layout_animated_rows(
                    model.width,
                    model.height,
                    &model.entries,
                    &self.look,
                    model.pointer_x,
                    rows,
                );
                self.update_genie_targets(&model, &layout, &anim);
            }
            None => {
                self.dock_genie_targets.clear();
                if !self.dock_genie_published.is_empty() {
                    self.dock_genie_published.clear();
                    if self.atomical_shm_live {
                        let _ = self.send_shm_command(atomical::ShmCommand::genie_targets_clear());
                    } else {
                        self.dock.set_genie_targets(Vec::new());
                    }
                }
                self.dock_genie_published_at = Some(Instant::now());
            }
        }
    }

    /// Restores a minimized client through the genie, targeted at its
    /// currently published icon rect when one is known and bare otherwise
    /// (KitWM then uses the icon captured at minimize time). Arms the
    /// 700 ms fallback: if no done event lands and the window is still
    /// minimized, a bare restore is re-issued once, since a plain focus
    /// would leave it minimized.
    pub(super) fn request_genie_restore(&mut self, id: u64, app_id: Option<&str>) {
        let target = app_id.and_then(|want| {
            self.dock_genie_targets
                .iter()
                .find(|target| target.app_id.eq_ignore_ascii_case(want))
                .cloned()
        });
        atomical::log_prod!(
            "Bwliss: genie restore client {id} app {} target {:?}",
            app_id.unwrap_or(""),
            target
                .as_ref()
                .map(|target| (target.x, target.y, target.width, target.height))
        );
        let shm_rect = target
            .as_ref()
            .filter(|t| t.width > 0 && t.height > 0)
            .map(|t| [t.x, t.y, t.width as i32, t.height as i32]);
        if self.send_shm_command(atomical::ShmCommand::restore_client(id, shm_rect)) {
            self.dock_restore_pending = Some((id, Instant::now()));
            return;
        }
        match self.dock.restore_client(id, target) {
            DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {
                self.dock_restore_pending = Some((id, Instant::now()));
            }
            DispatchOutcome::Unavailable => {
                self.log_dock_error(format!(
                    "genie restore client {id} failed: Kit IPC is unavailable"
                ));
            }
            DispatchOutcome::Failed => {
                self.log_dock_error(format!(
                    "genie restore client {id} failed: could not start restore worker"
                ));
            }
        }
    }

    fn tick_dock_restore_fallback(&mut self) {
        let Some((id, at)) = self.dock_restore_pending else {
            return;
        };
        if at.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.dock_restore_pending = None;
        let minimized = self
            .dock_items
            .iter()
            .flat_map(|item| item.windows.iter())
            .find(|window| window.id == id)
            .map(|window| window.minimized);
        match minimized {
            Some(true) => {
                if self.send_shm_command(atomical::ShmCommand::restore_client(id, None)) {
                    return;
                }
                match self.dock.restore_client(id, None) {
                    DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
                    outcome => {
                        self.log_dock_error(format!(
                            "genie restore retry for client {id} failed: {outcome:?}"
                        ));
                    }
                }
            }
            Some(false) => {
                if self.send_shm_command(atomical::ShmCommand::focus_client(id)) {
                    return;
                }
                match self.dock.focus_client(id) {
                    DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
                    outcome => {
                        self.log_dock_error(format!(
                            "focus client {id} after genie fallback failed: {outcome:?}"
                        ));
                    }
                }
            }
            None => {}
        }
    }

    /// A genie flight landed: pulse the app's dock icon, and for a restore
    /// clear the fallback and focus the window (KitWM's finalize already
    /// unminimizes and focuses; the focus dispatch also reveals its
    /// workspace, which a bare unminimize would not).
    pub(super) fn handle_genie_done(&mut self, done: &GenieDone) {
        atomical::log_prod!(
            "Bwliss: genie done client {} app {} restore {}",
            done.id, done.app_id, done.restore
        );
        if !done.app_id.is_empty() {
            let key = self
                .dock_items
                .iter()
                .find(|item| {
                    item.key.eq_ignore_ascii_case(&done.app_id)
                        || self
                            .dock_genie_app_id(item)
                            .is_some_and(|app_id| app_id.eq_ignore_ascii_case(&done.app_id))
                })
                .map(|item| item.key.clone());
            if let Some(key) = key {
                if self.motion.pulse_dock(&key) {
                    self.dirty_dock = true;
                }
            }
        }
        if done.restore {
            if self
                .dock_restore_pending
                .is_some_and(|(id, _)| id == done.id)
            {
                self.dock_restore_pending = None;
            }
            if self.send_shm_command(atomical::ShmCommand::focus_client(done.id)) {
                return;
            }
            match self.dock.focus_client(done.id) {
                DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
                DispatchOutcome::Unavailable => {
                    self.log_dock_error(format!(
                        "focus client {} after genie restore failed: Kit IPC is unavailable",
                        done.id
                    ));
                }
                DispatchOutcome::Failed => {
                    self.log_dock_error(format!(
                        "focus client {} after genie restore failed: could not start focus worker",
                        done.id
                    ));
                }
            }
        }
    }

    pub(super) fn dock_pinned_order_pref(&self) -> Vec<String> {
        self.prefs
            .extra
            .get("dockPinnedOrder")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn dock_unpinned_pref(&self) -> Vec<String> {
        self.prefs
            .extra
            .get("dockUnpinned")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn dock_extra_pins_pref(&self) -> Vec<DockExtraPin> {
        let Some(items) = self
            .prefs
            .extra
            .get("dockExtraPins")
            .and_then(serde_json::Value::as_array)
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            let Some(object) = item.as_object() else {
                continue;
            };
            let key = object
                .get("key")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if key.is_empty() || out.iter().any(|pin: &DockExtraPin| pin.key == key) {
                continue;
            }
            let name = object
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(key)
                .trim()
                .to_owned();
            let app_id = object
                .get("app_id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(key)
                .trim()
                .to_owned();
            let icon = object
                .get("icon")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            let command: Vec<String> = object
                .get("command")
                .and_then(serde_json::Value::as_array)
                .map(|args| {
                    args.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            out.push(DockExtraPin {
                key: key.to_owned(),
                name,
                app_id,
                icon,
                command,
            });
        }
        out
    }

    pub(super) fn save_dock_extra_pins(&mut self, pins: &[DockExtraPin]) {
        let value: Vec<serde_json::Value> = pins
            .iter()
            .map(|pin| {
                serde_json::json!({
                    "key": pin.key,
                    "name": pin.name,
                    "app_id": pin.app_id,
                    "icon": pin.icon,
                    "command": pin.command,
                })
            })
            .collect();
        self.save_look_preference("dockExtraPins", serde_json::Value::Array(value));
    }

    pub(super) fn dock_item_app_id(item: &DockItem) -> String {
        item.windows
            .iter()
            .find_map(|window| {
                window
                    .app_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
            })
            .or_else(|| {
                let key = item.key.trim();
                (!key.is_empty() && !key.starts_with("client:")).then(|| key.to_owned())
            })
            .unwrap_or_default()
    }

    pub(super) fn dock_item_matches_pin(item: &DockItem, pin: &DockExtraPin) -> bool {
        if item.key == pin.key {
            return true;
        }
        let target = pin.app_id.trim().to_lowercase();
        if target.is_empty() {
            return false;
        }
        if item.key.trim().to_lowercase() == target {
            return true;
        }
        item.windows.iter().any(|window| {
            window
                .app_id
                .as_deref()
                .map(str::trim)
                .is_some_and(|id| id.to_lowercase() == target)
        })
    }

    pub(super) fn apply_dock_pin_preferences(&self, mut items: Vec<DockItem>) -> Vec<DockItem> {
        let unpinned = self.dock_unpinned_pref();
        let extra_pins = self.dock_extra_pins_pref();
        let mut adjusted = Vec::with_capacity(items.len() + extra_pins.len());
        for mut item in items.drain(..) {
            if item.pinned && unpinned.iter().any(|key| key == &item.key) {
                if item.running {
                    item.pinned = false;
                } else {
                    continue;
                }
            }
            if !item.pinned {
                if let Some(pin) = extra_pins
                    .iter()
                    .find(|pin| Self::dock_item_matches_pin(&item, pin))
                {
                    item.pinned = true;
                    if !pin.name.is_empty() {
                        item.name = pin.name.clone();
                    }
                    if !pin.icon.is_empty() {
                        item.icon = Some(pin.icon.clone());
                    }
                }
            }
            adjusted.push(item);
        }
        for pin in &extra_pins {
            if !adjusted
                .iter()
                .any(|item| item.pinned && Self::dock_item_matches_pin(item, pin))
            {
                adjusted.push(DockItem {
                    key: pin.key.clone(),
                    name: if pin.name.is_empty() {
                        pin.app_id.clone()
                    } else {
                        pin.name.clone()
                    },
                    icon: (!pin.icon.is_empty()).then(|| pin.icon.clone()),
                    pinned: true,
                    running: false,
                    focused: false,
                    windows: Vec::new(),
                });
            }
        }
        let order = self.dock_pinned_order_pref();
        let mut indexed: Vec<(usize, DockItem)> = adjusted.into_iter().enumerate().collect();
        indexed.sort_by_key(|(index, item)| {
            if item.pinned {
                (
                    0usize,
                    order
                        .iter()
                        .position(|key| key == &item.key)
                        .unwrap_or(order.len() + *index),
                )
            } else {
                (1usize, *index)
            }
        });
        indexed.into_iter().map(|(_, item)| item).collect()
    }

    pub(super) fn dock_reorder_pinned(&mut self, dragged_key: &str, target_key: Option<&str>) {
        let mut pinned_keys: Vec<String> = self
            .dock_items
            .iter()
            .filter(|item| item.pinned)
            .map(|item| item.key.clone())
            .collect();
        let Some(from) = pinned_keys.iter().position(|key| key == dragged_key) else {
            return;
        };
        let to = target_key
            .and_then(|key| pinned_keys.iter().position(|candidate| candidate == key))
            .unwrap_or_else(|| pinned_keys.len().saturating_sub(1));
        if from == to {
            return;
        }
        let key = pinned_keys.remove(from);
        let insert = if from < to {
            to.min(pinned_keys.len())
        } else {
            to.min(pinned_keys.len())
        };
        pinned_keys.insert(insert, key);
        self.save_look_preference(
            "dockPinnedOrder",
            serde_json::Value::Array(
                pinned_keys
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect(),
            ),
        );
        // Reflect the new order immediately in the current snapshot.
        let mut pinned_items: Vec<DockItem> = Vec::new();
        let mut rest: Vec<DockItem> = Vec::new();
        for item in self.dock_items.drain(..) {
            if item.pinned {
                pinned_items.push(item);
            } else {
                rest.push(item);
            }
        }
        let mut ordered = Vec::with_capacity(pinned_items.len());
        for key in &pinned_keys {
            if let Some(pos) = pinned_items.iter().position(|item| &item.key == key) {
                ordered.push(pinned_items.remove(pos));
            }
        }
        ordered.extend(pinned_items);
        ordered.extend(rest);
        self.dock_items = ordered;
        self.motion.dock.pulse(dragged_key);
        if let Some(dock) = self.dock_surface.as_mut() {
            dock.pointer.hover = None;
            dock.pointer.pressed = None;
            dock.drag_pin = None;
        }
        self.dirty_dock = true;
    }

    pub(super) fn dock_unpin_key(&mut self, key: &str) {
        let mut extra = self.dock_extra_pins_pref();
        let before_extra = extra.len();
        extra.retain(|pin| pin.key != key && pin.app_id != key);
        if extra.len() != before_extra {
            self.save_dock_extra_pins(&extra);
        }
        let mut unpinned = self.dock_unpinned_pref();
        if self
            .dock_items
            .iter()
            .any(|item| item.key == key && item.pinned)
        {
            if !unpinned.iter().any(|candidate| candidate == key) {
                unpinned.push(key.to_owned());
                self.save_look_preference(
                    "dockUnpinned",
                    serde_json::Value::Array(
                        unpinned
                            .iter()
                            .cloned()
                            .map(serde_json::Value::String)
                            .collect(),
                    ),
                );
            }
        }
        let mut changed = false;
        if let Some(item) = self.dock_items.iter_mut().find(|item| item.key == key) {
            if item.running {
                item.pinned = false;
                changed = true;
            }
        }
        if !changed {
            if let Some(pos) = self
                .dock_items
                .iter()
                .position(|item| item.key == key && !item.running && item.pinned)
            {
                self.dock_items.remove(pos);
                changed = true;
            }
        }
        if changed {
            self.sync_dock_icons();
            if let Some(dock) = self.dock_surface.as_mut() {
                dock.pointer.hover = None;
                dock.pointer.pressed = None;
            }
            self.dirty_dock = true;
        }
    }

    pub(super) fn dock_pin_item(&mut self, item_index: usize) {
        let Some(item) = self.dock_items.get(item_index).cloned() else {
            return;
        };
        let mut unpinned = self.dock_unpinned_pref();
        let before = unpinned.len();
        unpinned.retain(|key| key != &item.key);
        if unpinned.len() != before {
            self.save_look_preference(
                "dockUnpinned",
                serde_json::Value::Array(
                    unpinned
                        .iter()
                        .cloned()
                        .map(serde_json::Value::String)
                        .collect(),
                ),
            );
            if let Some(entry) = self.dock_items.get_mut(item_index) {
                entry.pinned = true;
            }
            self.sync_dock_icons();
            self.dirty_dock = true;
            return;
        }
        let app_id = Self::dock_item_app_id(&item);
        let mut command: Vec<String> = Vec::new();
        let mut icon_name = item.icon.clone().unwrap_or_default();
        let mut name = item.name.clone();
        if let Some(index) = self.launcher_state.index.as_ref() {
            let normalized = app_id.trim_end_matches(".desktop").to_lowercase();
            if let Some(entry) = index.entries.iter().find(|entry| {
                let id = entry.id.trim_end_matches(".desktop").to_lowercase();
                id == normalized || entry.name.eq_ignore_ascii_case(&item.name)
            }) {
                if let Ok(argv) = entry.launch_argv() {
                    command = argv;
                }
                if icon_name.trim().is_empty() {
                    icon_name = entry.icon.clone();
                }
                if entry.name.trim().len() > 1 {
                    name = entry.name.clone();
                }
            }
        }
        if command.is_empty() {
            let fallback = app_id.trim();
            if fallback.is_empty() || fallback.starts_with("client:") {
                self.log_dock_error(format!("cannot pin {}: no desktop entry found", item.name));
                return;
            }
            command.push(fallback.to_owned());
        }
        let key = if item.key.trim().is_empty() {
            format!("bwliss-pin-{}", app_id)
        } else {
            item.key.clone()
        };
        let mut extra = self.dock_extra_pins_pref();
        extra.retain(|pin| pin.key != key);
        extra.push(DockExtraPin {
            key: key.clone(),
            name: name.clone(),
            app_id,
            icon: icon_name.clone(),
            command,
        });
        self.save_dock_extra_pins(&extra);
        if let Some(entry) = self.dock_items.get_mut(item_index) {
            entry.pinned = true;
            entry.name = name;
            if !icon_name.is_empty() {
                entry.icon = Some(icon_name);
            }
        }
        self.sync_dock_icons();
        self.dirty_dock = true;
    }

    pub(super) fn apply_dock_snapshot(&mut self, items: Vec<DockItem>) {
        let mut skipped = Vec::new();
        let filtered: Vec<DockItem> = {
            let pinned = self.dock.pinned();
            items
                .into_iter()
                .filter(|item| {
                    if is_legacy_dock_item(item, pinned) {
                        skipped.push(item.key.clone());
                        false
                    } else {
                        true
                    }
                })
                .collect()
        };
        let filtered = self.apply_dock_pin_preferences(filtered);
        if !skipped.is_empty() && !self.dock_legacy_logged {
            atomical::log_prod!(
                "Bwliss: dock skipped legacy Quickshell/Lumen pinned entries: {}",
                skipped.join(", ")
            );
            self.dock_legacy_logged = true;
        }
        let visual_changed = !dock_visually_same(&self.dock_items, &filtered);
        let len = filtered.len() + usize::from(!self.look.dock.hide_launcher);
        self.dock_items = filtered;
        self.dock_error_log = None;
        if visual_changed {
            self.sync_dock_icons();
            if let Some(dock) = self.dock_surface.as_mut() {
                if dock.pointer.hover.is_some_and(|index| index >= len) {
                    dock.pointer.hover = None;
                }
                if dock.pointer.pressed.is_some_and(|index| index >= len) {
                    dock.pointer.pressed = None;
                }
            }
            self.dirty_dock = true;
            let summary = dock_snapshot_summary(&self.dock_items);
            if self.dock_snapshot_log.as_deref() != Some(summary.as_str()) {
                atomical::log_prod!("Bwliss: {summary}");
                self.dock_snapshot_log = Some(summary);
            }
        }
    }

    pub(super) fn dock_icon_raster(&self) -> u32 {
        let size = self.look.dock_slot_size() * self.look.dock.magnify_scale.max(1.0);
        (size.ceil() as u32).clamp(24, 512)
    }

    pub(super) fn sync_dock_icons(&mut self) {
        let raster = self.dock_icon_raster();
        let mut desired: Vec<(String, Option<String>)> = Vec::new();
        if !self.look.dock.hide_launcher {
            desired.push((
                DOCK_LAUNCHER_KEY.to_owned(),
                Some("view-app-grid-symbolic".to_owned()),
            ));
        }
        desired.extend(
            self.dock_items
                .iter()
                .map(|item| (item.key.clone(), item.icon.clone())),
        );
        self.dock_icons
            .retain(|key, _| desired.iter().any(|(wanted, _)| wanted == key));
        for (key, name) in desired {
            let needs_load = match self.dock_icons.get(&key) {
                Some(cached) => cached.name != name,
                None => true,
            };
            if !needs_load {
                continue;
            }
            let asset = name.as_deref().and_then(|name| {
                let name = name.trim();
                if name.is_empty() {
                    None
                } else {
                    self.icons.load(name, raster)
                }
            });
            self.dock_icons.insert(key, CachedDockIcon { name, asset });
        }
    }

    pub(super) fn dock_model(&self) -> Option<DockModel> {
        let dock = self.dock_surface.as_ref()?;
        let mut entries = Vec::new();
        if !self.look.dock.hide_launcher {
            entries.push(DockEntry {
                key: DOCK_LAUNCHER_KEY.to_owned(),
                name: "Launcher".to_owned(),
                pinned: true,
                running: false,
                focused: false,
                window_count: 0,
                icon: self
                    .dock_icons
                    .get(DOCK_LAUNCHER_KEY)
                    .and_then(|cached| cached.asset.clone()),
            });
        }
        entries.extend(
            self.dock_items
                .iter()
                .filter(|item| item.pinned || self.look.dock.show_running)
                .map(|item| DockEntry {
                    key: item.key.clone(),
                    name: item.name.clone(),
                    pinned: item.pinned,
                    running: item.running,
                    focused: item.focused,
                    window_count: item.windows.len(),
                    icon: self
                        .dock_icons
                        .get(&item.key)
                        .and_then(|cached| cached.asset.clone()),
                }),
        );
        let tip = dock.tip_motion.and_then(|motion| {
            dock.tooltip
                .current()
                .zip(dock.tip_index)
                .map(|((label, detail), index)| DockTip {
                    index,
                    label: label.to_owned(),
                    detail: detail.map(str::to_owned),
                    alpha: motion.alpha,
                    // Lucid `DockTooltip.qml` scales 0.92 -> 1 about the bottom
                    // edge (the tracker authors the generic 0.75 -> 1 ramp).
                    scale: dock_tooltip_scale(motion.scale),
                    // Lucid lift: `dp(4)` while hovered, animated with the fade.
                    y_offset: motion.y_offset - dock_tooltip_lift_px(&self.look, motion.alpha),
                })
        });
        Some(DockModel {
            width: dock.logical_w as f32,
            height: dock.logical_h as f32,
            entries,
            hover: dock.pointer.hover,
            pressed: dock.pointer.pressed,
            tip,
            pointer_x: dock.pointer_x,
        })
    }

    /// Window count for a dock model entry index (0 for the launcher
    /// entry), mirroring `dock_model`'s entry filter.
    pub(super) fn dock_window_count_for_entry(&self, index: usize) -> usize {
        let offset = usize::from(!self.look.dock.hide_launcher);
        if index < offset {
            return 0;
        }
        self.dock_items
            .iter()
            .filter(|item| item.pinned || self.look.dock.show_running)
            .nth(index - offset)
            .map_or(0, |item| item.windows.len())
    }

    /// Advance the dock tooltip tracker from the current hover
    /// target once per tick. Mirrors Lucid `DockItem.qml`: the tooltip
    /// only opens after a 450 ms hover delay (restarted per entry, cleared
    /// on leave), its detail is the window count ("1 window" /
    /// "N windows"), fade/scale come from the tracker (durShort enter /
    /// durQuick exit, motion-scaled; snapped under reduced motion), and
    /// the lift is applied in `dock_model`.
    pub(super) fn sync_dock_tooltip(&mut self, now: Instant) {
        if !self.look.dock.show_tooltips {
            if let Some(dock) = self.dock_surface.as_mut() {
                dock.tooltip = glint::widgets::TooltipTracker::new();
                dock.tip_motion = None;
                dock.tip_index = None;
                dock.tip_hover = None;
            }
            return;
        }
        let Some(model) = self.dock_model() else {
            return;
        };
        let target: Option<(usize, String, Option<String>)> = model.hover.and_then(|index| {
            let entry = model.entries.get(index)?;
            if self.dock_window_count_for_entry(index) > 1 {
                return None;
            }
            let detail = dock_window_count_detail(self.dock_window_count_for_entry(index));
            Some((index, entry.name.clone(), detail))
        });
        let reduced = self.motion.reduced;
        let delay_ms = dock_tooltip_delay_ms(&self.look, reduced);
        let Some(dock) = self.dock_surface.as_mut() else {
            return;
        };
        let ready_target: Option<&(usize, String, Option<String>)> = match &target {
            Some(candidate) => {
                let (index, label, _) = candidate;
                let same_hover = matches!(&dock.tip_hover, Some((h_index, h_label, _))
                    if h_index == index && h_label == label);
                if !same_hover {
                    dock.tip_hover = Some((*index, label.clone(), now));
                }
                let since = dock.tip_hover.as_ref().map_or(now, |(_, _, at)| *at);
                let elapsed_ms = now.saturating_duration_since(since).as_secs_f32() * 1000.0;
                dock_tooltip_delay_ready(elapsed_ms, delay_ms).then_some(candidate)
            }
            None => {
                dock.tip_hover = None;
                None
            }
        };
        let (enter_ms, exit_ms) = if reduced {
            (1.0, 1.0)
        } else {
            tooltip_timing(&self.look)
        };
        let motion = dock.tooltip.update(
            ready_target.map(|(_, label, detail)| (label.as_str(), detail.as_deref())),
            now,
            enter_ms,
            exit_ms,
            0.0,
        );
        dock.tip_motion = motion;
        if let Some((index, _, _)) = ready_target {
            dock.tip_index = Some(*index);
        }
    }

    pub(super) fn render_dock_visualiser(&mut self) {
        let (width, height, levels, fade, configured) = {
            let Some(strip) = self.dock_visualiser_surface.as_ref() else {
                self.dirty_dock_visualiser = false;
                return;
            };
            (
                strip.logical_w as f32,
                strip.logical_h as f32,
                strip.levels.clone(),
                strip.fade,
                strip.configured,
            )
        };
        if !configured {
            return;
        }
        let scene = bwliss_shell::render::paint::dock_visualiser_scene(
            width,
            height,
            &levels,
            fade,
            &self.look,
            &self.motion.theme(),
        );
        let outcome = self.dock_visualiser_surface.as_mut().and_then(|strip| {
            strip
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, &scene))
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_dock_visualiser = false;
                if let Some(strip) = self.dock_visualiser_surface.as_mut() {
                    strip.render_error = None;
                }
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                let known = self
                    .dock_visualiser_surface
                    .as_ref()
                    .is_some_and(|strip| strip.render_error.as_deref() == Some(message.as_str()));
                if !known {
                    atomical::log_error!("Bwliss: dock visualiser render failed: {message}");
                    if let Some(strip) = self.dock_visualiser_surface.as_mut() {
                        strip.render_error = Some(message);
                    }
                }
            }
        }
    }

    pub(super) fn render_dock(&mut self) {
        let dragging_dock = matches!(
            self.surface_edit.drag,
            Some(super::surface_edit::Drag::Dock { .. })
        );
        if self.surface_edit_active() && !dragging_dock {
            self.mark_widgets_dirty();
        }
        let Some(dock) = self.dock_surface.as_ref() else {
            self.dirty_dock = false;
            return;
        };
        if !dock.configured {
            return;
        }
        let Some(model) = self.dock_model() else {
            return;
        };
        let rows = self.motion.dock_row_energies();
        let anim = self.motion.dock.snapshot();
        let layout = dock_layout_animated_rows(
            model.width,
            model.height,
            &model.entries,
            &self.look,
            model.pointer_x,
            rows,
        );
        let hide_progress = self
            .dock_surface
            .as_ref()
            .map_or(0.0, |dock| dock.hide_progress.clamp(0.0, 1.0));
        let enabled_slide = self
            .dock_surface
            .as_ref()
            .map_or(0.0, |dock| 1.0 - dock.enabled_spring.value.clamp(0.0, 1.0));
        // Publish the icons exactly as painted this frame (magnification,
        // bounce, pulse and hide slide included) for KitWM genie flights.
        self.update_genie_targets(&model, &layout, &anim);
        let scene = if self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.configured && launcher.dock_origin.is_some())
        {
            Scene::new([0.0; 4])
        } else {
            let active_drag = self
                .dock_surface
                .as_ref()
                .and_then(|d| d.drag_pin.as_ref())
                .filter(|d| d.active);
            let mut render_model = model.clone();
            let mut dragged_entry_idx: Option<usize> = None;
            let mut dragged_orig_y = layout.panel.y + self.look.dp(8.0);
            if let Some(drag) = active_drag {
                if let Some(from_idx) = render_model
                    .entries
                    .iter()
                    .position(|e| e.key == drag.key && e.pinned)
                {
                    if let Some(orig) = layout.slots.iter().find(|s| s.index == from_idx) {
                        dragged_orig_y = orig.icon.y;
                    }
                    let pinned_positions: Vec<usize> = render_model
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.pinned)
                        .map(|(i, _)| i)
                        .collect();
                    let target_idx = layout
                        .slots
                        .iter()
                        .filter(|s| {
                            render_model
                                .entries
                                .get(s.index)
                                .is_some_and(|e| e.pinned)
                        })
                        .min_by(|a, b| {
                            (a.icon.cx() - drag.current_x)
                                .abs()
                                .partial_cmp(&(b.icon.cx() - drag.current_x).abs())
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .map(|s| s.index)
                        .filter(|idx| pinned_positions.contains(idx))
                        .unwrap_or(from_idx);
                    if target_idx != from_idx {
                        let entry = render_model.entries.remove(from_idx);
                        let insert_at = target_idx.min(render_model.entries.len());
                        render_model.entries.insert(insert_at, entry);
                        dragged_entry_idx = Some(insert_at);
                    } else {
                        dragged_entry_idx = Some(from_idx);
                    }
                }
            }
            // Omit the dragged slot from the row so it moves as one item
            // without leaving a copy or a monogram fallback behind.
            let saved_drag_icon = dragged_entry_idx
                .and_then(|idx| render_model.entries.get(idx))
                .and_then(|e| e.icon.clone());
            let mut base = bwliss_shell::render::paint::dock_scene_animated_rows_dragging_with_look(
                &render_model,
                self.motion.theme(),
                &anim,
                rows,
                &self.look,
                dragged_entry_idx,
            );
            if let (Some(drag), Some(_)) = (active_drag, dragged_entry_idx) {
                let lifted_s = (layout.icon_size * 1.08).max(24.0);
                let lifted_x = drag.current_x - lifted_s * 0.5;
                let lifted_y =
                    dragged_orig_y - self.look.dp(6.0) - (lifted_s - layout.icon_size) * 0.5;
                let r = self.look.dock_item_radius() * 1.08;
                if let Some(asset) = saved_drag_icon
                    .or_else(|| self.dock_icons.get(&drag.key).and_then(|c| c.asset.clone()))
                {
                    base.image_rounded(lifted_x, lifted_y, lifted_s, lifted_s, r, asset, 1.0);
                    if self.look.dock.icon_tint_master && self.look.dock.icon_tint {
                        let tint_color =
                            bwliss_shell::render::paint::dock_icon_tint_color_for_theme(
                                self.motion.theme(),
                                &self.look,
                            );
                        base.tint_last_image(
                            tint_color,
                            self.look.dock.icon_tint_amount,
                            self.look.dock.icon_tint_mono,
                        );
                    }
                }
            }
            let slide = hide_progress.max(enabled_slide);
            if slide > 0.001 {
                let shift_y = slide
                    * (layout.panel.h + self.look.dp(24.0) + self.look.dock_bottom_margin_px());
                let mut shifted = Scene::new([0.0; 4]);
                shifted.append_scaled_transformed(
                    &base,
                    (0.0, 0.0),
                    1.0,
                    (0.0, shift_y),
                    1.0 - 0.12 * hide_progress,
                );
                shifted
            } else {
                base
            }
        };
        self.dock_scene_cache = Some(scene.clone());
        self.update_dock_input_region(&layout);
        let outcome = self.dock_surface.as_mut().and_then(|dock| {
            dock.target
                .as_mut()
                .map(|target| self.renderer.render(target, &scene))
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_dock = false;
                self.dock_render_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.dock_render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: dock render failed: {message}");
                    self.dock_render_error = Some(message);
                }
            }
        }
    }

    pub(super) fn dock_window_obstructs(
        &self,
        dock_x: f32,
        dock_w: f32,
        dock_y: f32,
        dock_h: f32,
    ) -> bool {
        let active_tag = self
            .workspace_bar
            .workspaces
            .iter()
            .find(|ws| ws.focused)
            .map(|ws| ws.id);
        for item in &self.dock_items {
            for win in &item.windows {
                if win.minimized {
                    continue;
                }
                if let Some(active) = active_tag {
                    if !win.tags.is_empty() && !win.tags.contains(&active) {
                        continue;
                    }
                }
                if !win.floating || win.fullscreen {
                    return true;
                }
                let wx = win.x as f32;
                let wy = win.y as f32;
                let ww = win.width as f32;
                let wh = win.height as f32;
                if ww > 0.0
                    && wh > 0.0
                    && wx < dock_x + dock_w
                    && wx + ww > dock_x
                    && wy < dock_y + dock_h
                    && wy + wh > dock_y
                {
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn update_dock_input_region(&mut self, layout: &DockLayout) {
        let hide_progress = self
            .dock_surface
            .as_ref()
            .map_or(0.0, |dock| dock.hide_progress);
        let quantized: Vec<[i32; 4]> = if !self.look.dock.enabled {
            Vec::new()
        } else if self.look.dock.auto_hide && hide_progress >= 0.99 {
            // Keep a slim 4dp bottom-edge trigger strip interactive while hidden.
            let trigger_h = self.look.dp(4.0).ceil().max(3.0) as i32;
            let surface_h = layout.surface.h.ceil() as i32;
            let x = layout.panel.x.floor() as i32;
            let w = (layout.panel.right().ceil() as i32)
                .saturating_sub(x)
                .max(1);
            vec![[x, (surface_h - trigger_h).max(0), w, trigger_h]]
        } else {
            let mut rects = dock_input_rects(layout)
                .into_iter()
                .filter_map(|rect| {
                    let x = rect.x.floor() as i32;
                    let y = rect.y.floor() as i32;
                    let right = rect.right().ceil() as i32;
                    let bottom = rect.bottom().ceil() as i32;
                    let w = right.saturating_sub(x).max(0);
                    let h = bottom.saturating_sub(y).max(0);
                    (w > 0 && h > 0).then_some([x, y, w, h])
                })
                .collect::<Vec<_>>();
            if self.look.dock.auto_hide && hide_progress < 0.99 {
                // Keep the bottom margin trigger gap interactive while the dock
                // is revealed or sliding so a stationary pointer at the screen
                // edge never receives a spurious Leave and retracts the dock.
                let x = layout.panel.x.floor() as i32;
                let y = layout.panel.bottom().floor() as i32;
                let right = layout.panel.right().ceil() as i32;
                let surface_h = layout.surface.h.ceil() as i32;
                let w = right.saturating_sub(x).max(0);
                let h = surface_h.saturating_sub(y).max(0);
                if w > 0 && h > 0 {
                    rects.push([x, y, w, h]);
                }
            }
            rects
        };
        let unchanged = self
            .dock_surface
            .as_ref()
            .is_some_and(|dock| dock.input_rects.as_deref() == Some(quantized.as_slice()));
        if unchanged {
            return;
        }
        let Ok(region) = Region::new(&self.compositor_state) else {
            return;
        };
        for [x, y, w, h] in &quantized {
            region.add(*x, *y, *w, *h);
        }
        if let Some(dock) = self.dock_surface.as_mut() {
            dock.layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            dock.input_rects = Some(quantized);
        }
    }

    pub(super) fn log_dock_error(&mut self, message: String) {
        if self.dock_error_log.as_deref() != Some(message.as_str()) {
            atomical::log_prod!("Bwliss: dock: {message}");
            self.dock_error_log = Some(message);
        }
    }

    pub(super) fn dock_menu_layout(&self) -> Option<(Rect, Vec<Rect>)> {
        let menu = self.dock_menu.as_ref()?;
        let screen_w = menu.surface.logical_w as f32;
        let screen_h = menu.surface.logical_h as f32;
        // Lucid ContextMenu geometry: prefs card min-width/rows, dp8 margins.
        let pad = self.look.dp(8.0);
        let row_h = self.look.dp(self.look.context_menu.row_height);
        let divider_h = self.look.dp(9.0);
        let header_h = if menu.title.is_some() {
            self.look.dp(48.0)
        } else {
            0.0
        };
        let label_size = self.look.fs(12.5).max(10.0);
        let max_text = menu
            .options
            .iter()
            .map(|option| option.label.chars().count() as f32 * label_size * 0.56)
            .fold(0.0_f32, f32::max);
        let want_w = max_text + self.look.dp(18.0) + self.look.dp(12.0) + self.look.dp(20.0);
        let card_w = want_w
            .max(self.look.dp(self.look.context_menu.min_width))
            .min((screen_w - self.look.dp(16.0)).max(self.look.dp(160.0)));
        let mut card_h = pad * 2.0 + header_h;
        for option in &menu.options {
            if option.divider_before {
                card_h += divider_h;
            }
            card_h += row_h;
        }
        let x = (menu.anchor.0 - card_w * 0.5).clamp(
            self.look.dp(8.0),
            (screen_w - card_w - self.look.dp(8.0)).max(0.0),
        );
        let y_above = menu.anchor.1 - card_h - self.look.dp(10.0);
        let y = if y_above >= self.look.dp(8.0) {
            y_above
        } else {
            (menu.anchor.1 + self.look.dp(18.0)).clamp(
                self.look.dp(8.0),
                (screen_h - card_h - self.look.dp(8.0)).max(0.0),
            )
        };
        let card = Rect {
            x,
            y,
            w: card_w,
            h: card_h,
        };
        let mut rows = Vec::with_capacity(menu.options.len());
        let mut cursor = card.y + pad + header_h;
        for option in &menu.options {
            if option.divider_before {
                cursor += divider_h;
            }
            rows.push(Rect {
                x: card.x + pad,
                y: cursor,
                w: card.w - pad * 2.0,
                h: row_h,
            });
            cursor += row_h;
        }
        Some((card, rows))
    }

    pub(super) fn destroy_dock_menu(&mut self) {
        if let Some(menu) = self.dock_menu.take() {
            Self::destroy_full_overlay(menu.surface);
        }
        self.dirty_dock_menu = false;
        self.dock_menu_error = None;
    }

    /// Current `(alpha, scale)` of a dock menu's animation segment, whether
    /// it is still animating, and whether a closing segment has finished
    /// (the surface should be destroyed then). Reduced motion and zero
    /// durations settle instantly.
    pub(super) fn dock_menu_transform(
        menu: &DockMenuSurface,
        now: Instant,
        reduced: bool,
    ) -> ((f32, f32), bool, bool) {
        if reduced || menu.anim_duration.is_zero() {
            return if menu.closing {
                ((0.0, DOCK_MENU_CLOSED_SCALE), false, true)
            } else {
                ((1.0, 1.0), false, false)
            };
        }
        let t = now
            .saturating_duration_since(menu.anim_started_at)
            .as_secs_f32()
            / menu.anim_duration.as_secs_f32().max(0.001);
        if t >= 1.0 {
            return if menu.closing {
                ((0.0, DOCK_MENU_CLOSED_SCALE), false, true)
            } else {
                ((1.0, 1.0), false, false)
            };
        }
        (
            dock_menu_segment_transform(
                menu.anim_from_alpha,
                menu.anim_from_scale,
                !menu.closing,
                t,
            ),
            true,
            false,
        )
    }

    /// Starts the Lucid `ContextMenu.qml` exit segment (190 ms emphasized
    /// accel, scale -> 0.9, about the card's bottom-center origin) from the
    /// menu's current animated values, so closing mid-enter reverses
    /// smoothly. Input is disabled immediately (empty input region, clicks
    /// fall through) and the surface is destroyed by `render_dock_menu`
    /// when the segment completes. Reduced motion / zero motion scale
    /// destroys the surface at once. Idempotent while already closing.
    pub(super) fn close_dock_menu(&mut self) {
        let exit_ms = dock_menu_exit_ms(&self.look);
        if self.motion.reduced || exit_ms <= 0.0 {
            self.destroy_dock_menu();
            return;
        }
        let now = Instant::now();
        let Some(menu) = self.dock_menu.as_mut() else {
            self.dirty_dock_menu = false;
            return;
        };
        if menu.closing {
            self.dirty_dock_menu = true;
            return;
        }
        let ((alpha, scale), _, _) = Self::dock_menu_transform(menu, now, false);
        menu.closing = true;
        menu.anim_from_alpha = alpha;
        menu.anim_from_scale = scale;
        menu.anim_started_at = now;
        menu.anim_duration = Duration::from_millis(exit_ms as u64);
        menu.hover = None;
        menu.pressed = None;
        if let Ok(region) = Region::new(&self.compositor_state) {
            menu.surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        self.dirty_dock_menu = true;
    }

    /// `.desktop` actions for a dock item from the launcher `AppIndex`,
    /// gated by `launcher.app_actions` (mirrors the launcher's own gate).
    pub(super) fn dock_desktop_actions(
        &self,
        item: &DockItem,
    ) -> Vec<bwliss_shell::launcher::DesktopAction> {
        if !self.look.launcher.app_actions {
            return Vec::new();
        }
        let Some(index) = self.launcher_state.index.as_ref() else {
            return Vec::new();
        };
        let mut candidates = vec![item.key.clone()];
        let app_id = Self::dock_item_app_id(item);
        if !app_id.is_empty() {
            candidates.push(app_id);
        }
        if let Some(icon) = &item.icon {
            candidates.push(icon.clone());
        }
        for pin in self.dock.pinned().iter().filter(|pin| pin.id == item.key) {
            candidates.push(pin.app_id.clone());
        }
        for pin in self
            .dock_extra_pins_pref()
            .iter()
            .filter(|pin| Self::dock_item_matches_pin(item, pin))
        {
            candidates.push(pin.app_id.clone());
            candidates.push(pin.key.clone());
        }
        let Some(entry_index) = dock_desktop_entry_index(index, &candidates, &item.name) else {
            return Vec::new();
        };
        self.launcher_state.actions_for_entry(entry_index).to_vec()
    }

    pub(super) fn open_dock_menu(&mut self, display_index: usize, x: f32, y: f32) {
        let screen_h = self.screen_logical_size().map_or(0.0, |(_, h)| h as f32);
        let dock_h = self
            .dock_surface
            .as_ref()
            .map_or(DOCK_SURFACE_HEIGHT, |dock| dock.logical_h as f32);
        let anchor_y = if screen_h > dock_h {
            (screen_h - dock_h) + y
        } else {
            y
        };
        let mut menu_title: Option<(String, String)> = None;
        let menu_key;
        let options = if !self.look.dock.hide_launcher && display_index == 0 {
            menu_key = DOCK_LAUNCHER_KEY.to_owned();
            // Inline dock editing (Lucid): common dock prefs toggle
            // right here instead of directing to the Settings window.
            let toggle = |label: &str,
                          key: &'static str,
                          on: bool,
                          divider_before: bool|
             -> DockMenuChoice {
                DockMenuChoice {
                    label: label.to_owned(),
                    action: DockMenuAction::TogglePref(key),
                    danger: false,
                    icon: if on { "toggle_on" } else { "toggle_off" },
                    divider_before,
                }
            };
            vec![
                DockMenuChoice {
                    label: "Open Launcher".to_owned(),
                    action: DockMenuAction::OpenLauncher,
                    danger: false,
                    icon: "apps",
                    divider_before: false,
                },
                toggle(
                    "Running apps",
                    "dockShowRunning",
                    self.look.dock.show_running,
                    true,
                ),
                toggle(
                    "Run indicators",
                    "dockShowIndicators",
                    self.look.dock.show_indicators,
                    false,
                ),
                toggle(
                    "Tooltips",
                    "dockShowTooltips",
                    self.look.dock.show_tooltips,
                    false,
                ),
                toggle(
                    "Magnify on hover",
                    "dockMagnify",
                    self.look.dock.magnify,
                    false,
                ),
                DockMenuChoice {
                    label: "Dock Settings".to_owned(),
                    action: DockMenuAction::OpenSettings,
                    danger: false,
                    icon: "settings",
                    divider_before: true,
                },
            ]
        } else {
            let item_index =
                display_index.saturating_sub(usize::from(!self.look.dock.hide_launcher));
            let Some(item) = self
                .dock_items
                .iter()
                .filter(|item| item.pinned || self.look.dock.show_running)
                .nth(item_index)
                .cloned()
            else {
                return;
            };
            menu_key = item.key.clone();
            // Header subtitle: window count instead of a bare "Running".
            let window_count = item.windows.len();
            if let Some(subtitle) = dock_window_count_detail(window_count) {
                menu_title = Some((item.name.clone(), subtitle));
            }
            let mut options = Vec::new();
            if item.pinned {
                options.push(DockMenuChoice {
                    label: "Unpin from Dock".to_owned(),
                    action: DockMenuAction::Unpin(item.key.clone()),
                    danger: false,
                    icon: "keep_off",
                    divider_before: false,
                });
            } else {
                options.push(DockMenuChoice {
                    label: "Pin to Dock".to_owned(),
                    action: DockMenuAction::Pin { item_index },
                    danger: false,
                    icon: "keep",
                    divider_before: false,
                });
            }
            // New Window when the pin has a launch command (Lucid).
            let command = self
                .dock
                .pinned()
                .iter()
                .find(|pin| pin.id == item.key && !pin.command.is_empty())
                .map(|pin| pin.command.clone());
            if let Some(command) = command {
                options.push(DockMenuChoice {
                    label: "New Window".to_owned(),
                    action: DockMenuAction::NewWindow(command),
                    danger: false,
                    icon: "open_in_new",
                    divider_before: false,
                });
            }
            if let Some(window) = item
                .windows
                .iter()
                .find(|window| window.focused)
                .or_else(|| item.windows.first())
            {
                options.push(DockMenuChoice {
                    label: "Close Window".to_owned(),
                    action: DockMenuAction::CloseWindow(window.id),
                    danger: true,
                    icon: "close",
                    divider_before: true,
                });
            }
            if window_count > 1 {
                options.push(DockMenuChoice {
                    label: format!("Close All ({window_count})"),
                    action: DockMenuAction::CloseAll(item.windows.iter().map(|w| w.id).collect()),
                    danger: true,
                    icon: "close",
                    divider_before: false,
                });
            }
            // The app's own `.desktop` actions (Lucid `ContextMenu.qml`
            // appends them after the window controls), gated by
            // `launcher.app_actions` exactly like the launcher results.
            if self.look.launcher.app_actions {
                for (action_index, action) in self.dock_desktop_actions(&item).iter().enumerate() {
                    options.push(DockMenuChoice {
                        label: action.name.clone(),
                        action: DockMenuAction::DesktopAction {
                            name: action.name.clone(),
                            command: action.command.clone(),
                            terminal: action.terminal,
                        },
                        danger: false,
                        icon: dock_desktop_action_glyph(&action.name),
                        // Lucid: divider above the first desktop action only
                        // when there are no window controls above it.
                        divider_before: action_index == 0 && window_count == 0,
                    });
                }
            }
            options.push(DockMenuChoice {
                label: "Dock Settings".to_owned(),
                action: DockMenuAction::OpenSettings,
                danger: false,
                icon: "settings",
                divider_before: false,
            });
            options
        };
        self.present_dock_menu(options, menu_title, menu_key, x, anchor_y);
    }

    /// Shows (or re-targets) the shared context-menu surface with the
    /// given choices. Used by the dock item/launcher menus and the
    /// inline bar editor (right-click on empty bar space).
    pub(super) fn present_dock_menu(
        &mut self,
        options: Vec<DockMenuChoice>,
        menu_title: Option<(String, String)>,
        menu_key: String,
        x: f32,
        anchor_y: f32,
    ) {
        // Lucid `openAt` toggles: a second open for the same app while the
        // menu is showing closes it (animated) instead of restarting it.
        let toggle_close = self
            .dock_menu
            .as_ref()
            .is_some_and(|menu| !menu.closing && !menu_key.is_empty() && menu.item_key == menu_key);
        if toggle_close {
            self.close_dock_menu();
            return;
        }
        let now = Instant::now();
        let enter_ms = dock_menu_enter_ms(&self.look);
        let enter_duration = if self.motion.reduced || enter_ms <= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_millis(enter_ms as u64)
        };
        if self.dock_menu.is_none() {
            match self.create_pointer_overlay_surface("bwliss-dock-menu") {
                Ok(surface) => {
                    self.dock_menu = Some(DockMenuSurface {
                        surface,
                        options,
                        hover: None,
                        pressed: None,
                        anchor: (x, anchor_y),
                        item_key: menu_key.clone(),
                        title: menu_title.clone(),
                        anim_from_alpha: 0.0,
                        anim_from_scale: DOCK_MENU_CLOSED_SCALE,
                        anim_started_at: now,
                        anim_duration: enter_duration,
                        closing: false,
                    });
                }
                Err(err) => {
                    self.log_dock_error(format!("could not open context menu: {err}"));
                    return;
                }
            }
        } else if let Some(menu) = self.dock_menu.as_mut() {
            // Re-open (new target, or reversing a closing menu): start the
            // enter segment from the `current` animated values and restore
            // input, which the closing segment disabled.
            let ((alpha, scale), _, _) = Self::dock_menu_transform(menu, now, self.motion.reduced);
            menu.options = options;
            menu.hover = None;
            menu.pressed = None;
            menu.anchor = (x, anchor_y);
            menu.item_key = menu_key.clone();
            menu.title = menu_title.clone();
            menu.closing = false;
            menu.anim_from_alpha = alpha;
            menu.anim_from_scale = scale;
            menu.anim_started_at = now;
            menu.anim_duration = enter_duration;
            menu.surface.layer.wl_surface().set_input_region(None);
        }
        self.dirty_dock_menu = true;
    }

    pub(super) fn execute_dock_menu_action(&mut self, action: DockMenuAction) {
        self.close_dock_menu();
        match action {
            DockMenuAction::OpenLauncher => {
                if self.launcher_is_visible() {
                    self.close_launcher();
                } else {
                    self.open_launcher();
                }
            }
            DockMenuAction::Pin { item_index } => self.dock_pin_item(item_index),
            DockMenuAction::Unpin(key) => self.dock_unpin_key(&key),
            DockMenuAction::NewWindow(argv) => {
                if let Err(err) = Self::spawn_application(&argv, false) {
                    self.log_dock_error(format!("could not open new window: {err}"));
                }
            }
            DockMenuAction::CloseWindow(id) => self.dispatch_kit_close_window(id),
            DockMenuAction::CloseAll(ids) => {
                for id in ids {
                    self.dispatch_kit_close_window(id);
                }
            }
            DockMenuAction::DesktopAction {
                name,
                command,
                terminal,
            } => {
                atomical::log_prod!("Bwliss: dock desktop action {name}");
                self.launcher_run_command(&command, terminal);
            }
            DockMenuAction::OpenSettings => self.open_settings(Some("dock")),
            DockMenuAction::OpenBarSettings => self.open_settings(Some("bar")),
            DockMenuAction::TogglePref(key) => {
                let current = match key {
                    "dockEnabled" => self.look.dock.enabled,
                    "dockShowRunning" => self.look.dock.show_running,
                    "dockShowIndicators" => self.look.dock.show_indicators,
                    "dockShowTooltips" => self.look.dock.show_tooltips,
                    "dockMagnify" => self.look.dock.magnify,
                    "dockVisualiserEnabled" => self.look.dock.visualiser.enabled,
                    "showStart" => self.look.bar.show_start,
                    "showWindow" => self.look.bar.show_window,
                    "showApps" => self.look.bar.show_apps,
                    "showPrivacy" => self.look.bar.show_privacy,
                    "showPower" => self.look.bar.show_power,
                    "showWorkspaces" => self.look.bar.show_workspaces,
                    "showMedia" => self.look.bar.show_media,
                    "showClock" => self.look.bar.show_clock,
                    "showNotifications" => self.look.bar.show_notifications,
                    "showSystem" => self.look.bar.show_system,
                    "showTray" => self.look.bar.show_tray,
                    "barPopupMode" => self.look.bar.popup_mode,
                    _ => false,
                };
                self.save_look_preference(key, serde_json::Value::Bool(!current));
                self.dirty_dock = true;
            }
        }
    }

    pub(super) fn render_dock_menu(&mut self) {
        let Some(menu) = self.dock_menu.as_ref() else {
            self.dirty_dock_menu = false;
            return;
        };
        if !menu.surface.configured {
            return;
        }
        let Some((card, rows)) = self.dock_menu_layout() else {
            return;
        };
        let theme = if self.look.context_menu.follow_theme {
            self.motion.theme().clone()
        } else {
            ThemePalette::default()
        };
        let look = &self.look;
        let cm = &look.context_menu;
        let (card_radius, fill_alpha) = if cm.styled {
            (look.rad(cm.radius), cm.opacity)
        } else {
            (0.0, 1.0)
        };
        let mut scene = Scene::new([0.0; 4]);
        scene.outlined_round_rect(
            card.x,
            card.y,
            card.w,
            card.h,
            card_radius,
            1.0,
            theme_rgba(theme.surface_container_high, fill_alpha),
            theme_rgba(theme.outline_variant, 0.45 * fill_alpha),
        );
        // Header: app name + window-count subtitle.
        if let Some((name, subtitle)) = &menu.title {
            let name_size = look.fs(13.0).max(10.0);
            let sub_size = look.fs(10.5).max(9.0);
            let name_lh = name_size * 1.3;
            let head_x = card.x + look.dp(8.0) + look.dp(10.0);
            let head_top = card.y + look.dp(8.0);
            scene.text(
                head_x,
                text_vcenter(head_top + name_lh * 0.5, name_size),
                name.clone(),
                name_size,
                600,
                theme_rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
            );
            scene.text(
                head_x,
                text_vcenter(head_top + name_lh + sub_size * 1.3 * 0.5, sub_size),
                subtitle.clone(),
                sub_size,
                500,
                theme_rgba(theme.on_surface_variant, 1.0),
                FontFamily::Sans,
            );
        }
        let label_size = look.fs(12.5).max(10.0);
        for (index, option) in menu.options.iter().enumerate() {
            let row = rows[index];
            if option.divider_before {
                scene.rect(
                    row.x + look.dp(8.0),
                    row.y - look.dp(4.0),
                    row.w - look.dp(16.0),
                    1.0,
                    theme_rgba(theme.outline_variant, 0.6),
                );
            }
            if menu.pressed == Some(index) {
                scene.round_rect(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    if cm.styled {
                        look.rad(cm.pill_radius)
                    } else {
                        0.0
                    },
                    theme_rgba(theme.on_surface, 0.12),
                );
            } else if menu.hover == Some(index) {
                scene.round_rect(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    if cm.styled {
                        look.rad(cm.pill_radius)
                    } else {
                        0.0
                    },
                    theme_rgba(theme.on_surface, 0.07),
                );
            }
            let ink = if option.danger {
                theme.error
            } else {
                theme.on_surface
            };
            // Word-based glyph (Lucid DockIcons), danger in error red.
            let glyph_size = look.dp(18.0).max(12.0);
            let glyph_cx = row.x + look.dp(10.0) + glyph_size * 0.5;
            scene.text_anchored(
                glyph_cx,
                crate::render::icon_vcenter(row.cy(), glyph_size),
                option.icon,
                glyph_size,
                400,
                theme_rgba(
                    if option.danger {
                        theme.error
                    } else {
                        theme.on_surface_variant
                    },
                    1.0,
                ),
                FontFamily::Icons,
                crate::render::TextAnchor::Center,
            );
            scene.text(
                glyph_cx + glyph_size * 0.5 + look.dp(12.0),
                text_vcenter(row.cy(), label_size),
                option.label.clone(),
                label_size,
                600,
                theme_rgba(ink, 1.0),
                FontFamily::Sans,
            );
        }
        // Lucid `ContextMenu.qml` reversible segment: enter 320 ms
        // emphasized-decel scale 0.9->1 + fade, exit 190 ms emphasized-
        // accel back to 0.9/0, both about the card's bottom-center origin
        // (motion-scaled durations; settled instantly under reduced motion).
        let ((anim_alpha, anim_scale), animating, done_closing) =
            Self::dock_menu_transform(menu, Instant::now(), self.motion.reduced);
        if done_closing {
            self.destroy_dock_menu();
            return;
        }
        let scene = if animating {
            let origin = (card.cx(), card.bottom());
            let mut out = Scene::new([0.0; 4]);
            out.append_scaled_transformed(&scene, origin, anim_scale, (0.0, 0.0), anim_alpha);
            out
        } else {
            scene
        };
        let outcome = {
            let Some(menu) = self.dock_menu.as_mut() else {
                self.dirty_dock_menu = false;
                return;
            };
            let Some(target) = menu.surface.target.as_mut() else {
                self.dirty_dock_menu = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_dock_menu = animating;
                self.dock_menu_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.dock_menu_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: dock menu render failed: {message}");
                    self.dock_menu_error = Some(message);
                }
                self.dirty_dock_menu = false;
            }
        }
    }

    pub(super) fn dock_menu_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        // Input is disabled while the exit segment runs (empty input region
        // on the surface; this guard covers events already in flight).
        if self.dock_menu.as_ref().is_some_and(|menu| menu.closing) {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let Some((card, rows)) = self.dock_menu_layout() else {
            return;
        };
        let hit = rows.iter().position(|row| row.contains(x, y));
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(menu) = self.dock_menu.as_mut() {
                    if menu.hover != hit {
                        menu.hover = hit;
                        self.dirty_dock_menu = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(menu) = self.dock_menu.as_mut() {
                    if menu.hover.take().is_some() || menu.pressed.take().is_some() {
                        self.dirty_dock_menu = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(menu) = self.dock_menu.as_mut() {
                    menu.pressed = hit;
                    menu.hover = hit;
                }
                self.dirty_dock_menu = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.dock_menu.as_mut().and_then(|menu| menu.pressed.take());
                self.dirty_dock_menu = true;
                if pressed.is_some() && pressed == hit {
                    let action = self
                        .dock_menu
                        .as_ref()
                        .and_then(|menu| hit.and_then(|index| menu.options.get(index)))
                        .map(|choice| choice.action.clone());
                    if let Some(action) = action {
                        self.execute_dock_menu_action(action);
                    }
                } else if !card.contains(x, y) {
                    self.close_dock_menu();
                }
            }
            _ => {}
        }
    }

    pub(super) fn dock_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        let leaves = matches!(kind, PointerEventKind::Leave { .. });
        let rows = self.motion.dock_row_energies();
        let pointer_x = self.dock_surface.as_ref().and_then(|dock| dock.pointer_x);
        let hide_progress = self
            .dock_surface
            .as_ref()
            .map_or(0.0, |dock| dock.hide_progress);
        // While the dock is still sliding in from the bottom edge, hold off
        // hover and magnification until the icons have risen into pointer
        // range; otherwise the lobe snaps under a stationary trigger pointer.
        let sliding = self.look.dock.auto_hide && hide_progress > 0.15;
        let current_x = if leaves || sliding {
            pointer_x
        } else {
            Some(x)
        };
        let hit = if sliding && !leaves {
            None
        } else {
            self.dock_model().and_then(|model| {
                let layout = dock_layout_animated_rows(
                    model.width,
                    model.height,
                    &model.entries,
                    &self.look,
                    current_x,
                    rows,
                );
                dock_hit(&layout, x, y).map(|DockHit::Item(index)| index)
            })
        };
        if matches!(kind, PointerEventKind::Press { button, .. } if *button == BTN_RIGHT) {
            if let Some(index) = hit {
                self.dismiss_dock_preview_for_menu(Some(index));
                let anchor_y = self
                    .dock_model()
                    .and_then(|model| {
                        let layout = dock_layout_animated_rows(
                            model.width,
                            model.height,
                            &model.entries,
                            &self.look,
                            current_x,
                            rows,
                        );
                        // Anchor to the panel top, not the (possibly
                        // magnified) icon top: Lucid anchors the menu to
                        // the item's rest top, so magnification must not
                        // float the menu higher.
                        layout
                            .slots
                            .iter()
                            .find(|slot| slot.index == index)
                            .map(|_| layout.panel.y)
                    })
                    .unwrap_or(y);
                self.open_dock_menu(index, x, anchor_y);
            }
            return;
        }
        if matches!(kind, PointerEventKind::Press { button, .. } if *button == BTN_LEFT) {
            self.dismiss_dock_preview_for_dock_click(hit);
        }
        // Drag-to-reorder pinned dock items.
        if matches!(kind, PointerEventKind::Press { button, .. } if *button == BTN_LEFT) {
            let launcher_offset = usize::from(!self.look.dock.hide_launcher);
            if let Some(display_index) = hit {
                if display_index >= launcher_offset {
                    if let Some(item) = self
                        .dock_items
                        .iter()
                        .filter(|item| item.pinned || self.look.dock.show_running)
                        .nth(display_index - launcher_offset)
                    {
                        if item.pinned {
                            if let Some(dock) = self.dock_surface.as_mut() {
                                dock.drag_pin = Some(DockPinDrag {
                                    key: item.key.clone(),
                                    start_x: x,
                                    current_x: x,
                                    active: false,
                                });
                            }
                        }
                    }
                }
            }
        }
        if matches!(kind, PointerEventKind::Motion { .. }) {
            if let Some(dock) = self.dock_surface.as_mut() {
                if let Some(drag) = dock.drag_pin.as_mut() {
                    drag.current_x = x;
                    if !drag.active && (x - drag.start_x).abs() > 8.0 {
                        drag.active = true;
                    }
                    if drag.active {
                        self.dirty_dock = true;
                    }
                }
            }
        }
        let event = match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                DockPointerEvent::Pointer(hit)
            }
            PointerEventKind::Leave { .. } => DockPointerEvent::Leave,
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                DockPointerEvent::PressLeft(hit)
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                DockPointerEvent::ReleaseLeft(hit)
            }
            _ => return,
        };
        let mut drag_finish: Option<(String, Option<String>)> = None;
        let dragged = if matches!(kind, PointerEventKind::Release { .. }) {
            self.dock_surface
                .as_mut()
                .and_then(|dock| dock.drag_pin.take())
        } else {
            None
        };
        if let Some(drag) = dragged {
            if drag.active {
                let target_key = self.dock_model().and_then(|model| {
                    let layout = dock_layout_animated_rows(
                        model.width,
                        model.height,
                        &model.entries,
                        &self.look,
                        Some(drag.current_x),
                        self.motion.dock_row_energies(),
                    );
                    layout
                        .slots
                        .iter()
                        .min_by(|a, b| {
                            let da = (a.icon.cx() - drag.current_x).abs();
                            let db = (b.icon.cx() - drag.current_x).abs();
                            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .and_then(|slot| model.entries.get(slot.index))
                        .map(|entry| entry.key.clone())
                });
                drag_finish = Some((drag.key.clone(), target_key));
            }
        }
        let previous_x = self.dock_surface.as_ref().and_then(|dock| dock.pointer_x);
        let mut moved = false;
        let mut activation = None;
        if let Some(dock) = self.dock_surface.as_mut() {
            if !leaves {
                if !sliding {
                    dock.pointer_x = Some(x);
                    moved = previous_x != Some(x);
                }
                dock.revealed = true;
                dock.leave_at = None;
            } else {
                dock.revealed = false;
                dock.leave_at = Some(Instant::now());
                dock.drag_pin = None;
            }
            let outcome = apply_dock_pointer(&mut dock.pointer, event);
            if outcome.changed || moved {
                self.dirty_dock = true;
            }
            if drag_finish.is_none() {
                activation = outcome.activate;
            }
        }
        if let Some((key, target)) = drag_finish {
            self.dock_reorder_pinned(&key, target.as_deref());
        } else if let Some(index) = activation {
            self.activate_dock_item(index);
        }
    }

    pub(super) fn activate_dock_item(&mut self, index: usize) {
        if !self.look.dock.hide_launcher && index == 0 {
            if self.launcher_is_visible() {
                self.close_launcher();
            } else {
                self.open_launcher();
            }
            return;
        }
        let item_index = index.saturating_sub(usize::from(!self.look.dock.hide_launcher));
        let Some(item) = self
            .dock_items
            .iter()
            .filter(|item| item.pinned || self.look.dock.show_running)
            .nth(item_index)
            .cloned()
        else {
            return;
        };
        if item.windows.is_empty() && item.pinned {
            if let Some(pin) = self
                .dock_extra_pins_pref()
                .into_iter()
                .find(|pin| pin.key == item.key)
            {
                if pin.command.is_empty() {
                    self.log_dock_error(format!("{} has no launch command", item.name));
                    return;
                }
                match Self::spawn_application(&pin.command, false) {
                    Ok(child) => {
                        atomical::log_prod!("Bwliss: launched {} (pid {})", item.name, child.id());
                        self.launched_children.push(child);
                        self.motion.bounce_dock(&item.key);
                        self.start_launch_bounce(
                            &item.key,
                            item.icon.as_deref().unwrap_or(""),
                            &item.name,
                        );
                        self.dirty_dock = true;
                    }
                    Err(err) => self.log_dock_error(err),
                }
                return;
            }
        }
        // Multiple running instances follow `dockMultiClick` (`"previews"` by
        // default; `"cycle"` walks through each window instance in order).
        if item.windows.len() > 1 {
            let mode = self
                .prefs
                .extra
                .get("dockMultiClick")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("previews");
            if mode == "cycle" {
                let next_idx = item
                    .windows
                    .iter()
                    .position(|w| w.focused)
                    .map_or(0, |i| (i + 1) % item.windows.len());
                let target = &item.windows[next_idx];
                if target.minimized {
                    let app_id = self.dock_genie_app_id(&item);
                    self.request_genie_restore(target.id, app_id.as_deref());
                } else {
                    self.dispatch_kit_focus_window(target.id);
                }
            } else {
                self.open_dock_preview(index, item.key.clone());
            }
            return;
        }
        // A minimized window rides the genie back out of its icon: the
        // most recent one (last in client order) first, repeated clicks
        // walking back the rest. A plain focus would leave it minimized.
        if let Some(window) = item.windows.iter().rev().find(|window| window.minimized) {
            let app_id = self.dock_genie_app_id(&item);
            let id = window.id;
            self.request_genie_restore(id, app_id.as_deref());
            return;
        }
        let Some(action) = self.dock.action_for(&item.key) else {
            self.log_dock_error(format!("{} has no dock action", item.name));
            return;
        };
        match action {
            DockAction::Focus(id) => {
                if self.send_shm_command(atomical::ShmCommand::focus_client(id)) {
                    return;
                }
                match self.dock.focus_client(id) {
                    DispatchOutcome::Queued | DispatchOutcome::AlreadyPending => {}
                    DispatchOutcome::Unavailable => {
                        self.log_dock_error(format!(
                            "focus client {id} failed: Kit IPC is unavailable"
                        ));
                    }
                    DispatchOutcome::Failed => {
                        self.log_dock_error(format!(
                            "focus client {id} failed: could not start focus worker"
                        ));
                    }
                }
            }
            DockAction::Launch(argv) => {
                if item.key == files::APP_ID {
                    self.start_launch_bounce(
                        &item.key,
                        item.icon.as_deref().unwrap_or(""),
                        &item.name,
                    );
                    self.handle_command(Command::FilesOpen);
                    self.motion.bounce_dock(&item.key);
                    return;
                }
                if is_legacy_command(&argv) {
                    if !self.dock_legacy_logged {
                        atomical::log_prod!(
                            "Bwliss: dock refused legacy Quickshell/Lumen launch for {}",
                            item.key
                        );
                        self.dock_legacy_logged = true;
                    }
                    return;
                }
                match Self::spawn_application(&argv, false) {
                    Ok(child) => {
                        atomical::log_prod!("Bwliss: launched {} (pid {})", item.name, child.id());
                        self.launched_children.push(child);
                        self.motion.bounce_dock(&item.key);
                        self.start_launch_bounce(
                            &item.key,
                            item.icon.as_deref().unwrap_or(""),
                            &item.name,
                        );
                        self.dirty_dock = true;
                    }
                    Err(err) => {
                        self.log_dock_error(format!("launch {} failed: {err}", item.name));
                    }
                }
            }
        }
    }

    pub(super) fn sync_dock_visibility(&mut self) {
        if self.look.dock.enabled {
            if self.dock_surface.is_none() {
                if let Err(err) = self.create_dock_surface(self.loading.is_none()) {
                    atomical::log_error!("Bwliss: could not create dock surface: {err}");
                    return;
                }
                if self.dock_surface.is_some() {
                    atomical::log_prod!("Bwliss: dock shown (dockEnabled is on)");
                }
            } else if let Some(dock) = self.dock_surface.as_mut() {
                dock.enabled_spring.retarget(1.0);
                if self.motion.reduced {
                    dock.enabled_spring.snap();
                }
                let want_h = dock_surface_height(&self.look) as u32;
                if dock.logical_h != want_h {
                    dock.logical_h = want_h;
                    dock.layer.set_size(0, want_h);
                    let device = self.renderer.device();
                    let (w, h, scale) = (dock.logical_w, dock.logical_h, dock.scale);
                    if let Some(target) = dock.target.as_mut() {
                        target.resize(device, w, h, scale);
                    }
                    self.dirty_dock = true;
                }
                dock.layer.set_exclusive_zone(if self.look.dock.auto_hide {
                    0
                } else {
                    DOCK_EXCLUSIVE_ZONE as i32
                });
                dock.layer.commit();
                self.dirty_dock = true;
            }
        } else if let Some(dock) = self.dock_surface.as_mut() {
            if self.motion.reduced {
                let mut dock = self.dock_surface.take().unwrap();
                drop(dock.target.take());
                drop(dock.layer);
                self.dirty_dock = false;
                atomical::log_prod!("Bwliss: dock hidden (dockEnabled is off)");
            } else {
                dock.enabled_spring.retarget(0.0);
                dock.layer.set_exclusive_zone(0);
                dock.layer.commit();
                self.dirty_dock = true;
            }
        }
    }

    pub(super) fn set_dock_scale(&mut self, scale: f64) {
        if let Some(dock) = self.dock_surface.as_mut() {
            let (w, h) = (dock.logical_w, dock.logical_h);
            if (dock.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, dock.layer.wl_surface(), w, h)
            {
                return;
            }
            dock.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, dock.layer.wl_surface(), w, h, scale);
            let device = self.renderer.device();
            if let Some(target) = dock.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_dock = true;
        }
    }

    pub(super) fn set_dock_visualiser_scale(&mut self, scale: f64) {
        if let Some(strip) = self.dock_visualiser_surface.as_mut() {
            let (w, h) = (strip.logical_w, strip.logical_h);
            if (strip.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, strip.layer.wl_surface(), w, h)
            {
                return;
            }
            strip.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, strip.layer.wl_surface(), w, h, scale);
            let device = self.renderer.device();
            if let Some(target) = strip.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_dock_visualiser = true;
        }
    }
}

#[cfg(test)]
mod dock_visualiser_gate_tests {
    use super::dock_visualiser_should_show;

    #[test]
    fn strip_shows_only_when_enabled_and_no_desktop_widget() {
        // Pref on, no desktop visualiser widget: strip owns the edge.
        assert!(dock_visualiser_should_show(true, false));
        // Widget added (board_changed lifecycle sync): strip suppressed
        // so the two bar styles never composite into one.
        assert!(!dock_visualiser_should_show(true, true));
        // Pref off: never shown, whichever widgets exist. Widget removal
        // (board_changed) with the pref off must not resurrect it.
        assert!(!dock_visualiser_should_show(false, false));
        assert!(!dock_visualiser_should_show(false, true));
    }
}

#[cfg(test)]
mod dock_tooltip_menu_tests {
    use super::{
        dock_desktop_action_glyph, dock_desktop_entry_index, dock_menu_enter_ms, dock_menu_exit_ms,
        dock_menu_segment_transform, dock_tooltip_delay_ms, dock_tooltip_delay_ready,
        dock_tooltip_lift_px, dock_tooltip_scale, dock_window_count_detail, DOCK_MENU_CLOSED_SCALE,
    };
    use bwliss_shell::apps::{AppIndex, DesktopEntry};
    use bwliss_shell::look::LookConfig;
    use std::path::PathBuf;

    fn entry(id: &str, name: &str) -> DesktopEntry {
        DesktopEntry {
            id: id.to_owned(),
            name: name.to_owned(),
            comment: String::new(),
            icon: String::new(),
            exec: vec![name.to_owned()],
            terminal: false,
            path: PathBuf::from(format!("/tmp/{id}")),
            try_exec: None,
            categories: Vec::new(),
            keywords: Vec::new(),
        }
    }

    #[test]
    fn window_count_detail_is_singular_and_plural() {
        assert_eq!(dock_window_count_detail(0), None);
        assert_eq!(dock_window_count_detail(1).as_deref(), Some("1 window"));
        assert_eq!(dock_window_count_detail(2).as_deref(), Some("2 windows"));
        assert_eq!(dock_window_count_detail(7).as_deref(), Some("7 windows"));
    }

    #[test]
    fn tooltip_delay_is_motion_scaled_and_ready_after_delay() {
        let look = LookConfig::default();
        assert_eq!(dock_tooltip_delay_ms(&look, false), look.ms(450.0));
        assert_eq!(dock_tooltip_delay_ms(&look, true), 0.0);
        assert!(!dock_tooltip_delay_ready(449.0, 450.0));
        assert!(dock_tooltip_delay_ready(450.0, 450.0));
        assert!(dock_tooltip_delay_ready(0.0, 0.0));
    }

    #[test]
    fn tooltip_scale_remaps_to_lucid_092_and_lift_is_dp4() {
        assert!((dock_tooltip_scale(0.75) - 0.92).abs() < 1e-6);
        assert!((dock_tooltip_scale(1.0) - 1.0).abs() < 1e-6);
        let mid = dock_tooltip_scale(0.875);
        assert!(mid > 0.92 && mid < 1.0, "{mid}");
        // Out-of-range tracker values clamp instead of overshooting.
        assert!((dock_tooltip_scale(0.0) - 0.92).abs() < 1e-6);
        assert!((dock_tooltip_scale(2.0) - 1.0).abs() < 1e-6);
        let look = LookConfig::default();
        assert_eq!(dock_tooltip_lift_px(&look, 1.0), look.dp(4.0));
        assert_eq!(dock_tooltip_lift_px(&look, 0.0), 0.0);
        assert_eq!(dock_tooltip_lift_px(&look, 0.5), look.dp(4.0) * 0.5);
    }

    #[test]
    fn menu_segment_enter_and_exit_hit_lucid_endpoints() {
        // Enter: closed (0, 0.9) -> open (1, 1), monotonic.
        let (a0, s0) = dock_menu_segment_transform(0.0, DOCK_MENU_CLOSED_SCALE, true, 0.0);
        assert_eq!((a0, s0), (0.0, DOCK_MENU_CLOSED_SCALE));
        let (a1, s1) = dock_menu_segment_transform(0.0, DOCK_MENU_CLOSED_SCALE, true, 1.0);
        assert_eq!((a1, s1), (1.0, 1.0));
        let (am, sm) = dock_menu_segment_transform(0.0, DOCK_MENU_CLOSED_SCALE, true, 0.5);
        assert!(am > 0.0 && am < 1.0 && sm > DOCK_MENU_CLOSED_SCALE && sm < 1.0);
        // Exit: open -> closed, no overshoot past either end.
        let (a1, s1) = dock_menu_segment_transform(1.0, 1.0, false, 1.0);
        assert_eq!((a1, s1), (0.0, DOCK_MENU_CLOSED_SCALE));
        let (am, sm) = dock_menu_segment_transform(1.0, 1.0, false, 0.5);
        assert!(am > 0.0 && am < 1.0 && sm > DOCK_MENU_CLOSED_SCALE && sm < 1.0);
    }

    #[test]
    fn menu_segment_reversal_starts_from_current_values() {
        // Closing mid-enter (half-faded) starts where the enter segment
        // currently is and still lands exactly on the closed state.
        let (from_alpha, from_scale) =
            dock_menu_segment_transform(0.0, DOCK_MENU_CLOSED_SCALE, true, 0.4);
        let (a0, s0) = dock_menu_segment_transform(from_alpha, from_scale, false, 0.0);
        assert_eq!((a0, s0), (from_alpha, from_scale));
        let (a1, s1) = dock_menu_segment_transform(from_alpha, from_scale, false, 1.0);
        assert_eq!((a1, s1), (0.0, DOCK_MENU_CLOSED_SCALE));
        // Re-opening mid-exit likewise lands on the open state.
        let (a1, s1) = dock_menu_segment_transform(from_alpha, from_scale, true, 1.0);
        assert_eq!((a1, s1), (1.0, 1.0));
    }

    #[test]
    fn menu_durations_follow_motion_preferences() {
        let look = LookConfig::default();
        assert_eq!(dock_menu_enter_ms(&look), look.ms(320.0));
        assert_eq!(dock_menu_exit_ms(&look), look.ms(190.0));
        assert!(dock_menu_exit_ms(&look) < dock_menu_enter_ms(&look));
    }

    #[test]
    fn desktop_entry_index_matches_by_id_then_name() {
        let index = AppIndex::from_entries(vec![
            entry("org.example.Zen.desktop", "Zen Browser"),
            entry("com.mitchellh.ghostty.desktop", "Ghostty"),
        ]);
        let zen = index
            .entries
            .iter()
            .position(|e| e.id == "org.example.Zen.desktop")
            .unwrap();
        // Candidate ids: dock key / window app id / pin app id / icon name.
        assert_eq!(
            dock_desktop_entry_index(&index, &["org.example.zen".to_owned()], "Other"),
            Some(zen)
        );
        assert_eq!(
            dock_desktop_entry_index(&index, &["zen-browser".to_owned()], "Zen Browser"),
            Some(zen)
        );
        assert_eq!(
            dock_desktop_entry_index(&index, &["nope".to_owned()], "Missing"),
            None
        );
        // `client:<id>` keys never match an entry id.
        assert_eq!(
            dock_desktop_entry_index(&index, &["client:3".to_owned()], "Missing"),
            None
        );
    }

    #[test]
    fn desktop_action_glyph_follows_lucid_rules() {
        assert_eq!(dock_desktop_action_glyph("Open Settings"), "settings");
        assert_eq!(dock_desktop_action_glyph("Preferences"), "settings");
        assert_eq!(dock_desktop_action_glyph("New Window"), "open_in_new");
        assert_eq!(dock_desktop_action_glyph("Open New Tab"), "open_in_new");
        assert_eq!(dock_desktop_action_glyph("Play Mix"), "play_arrow");
    }
}
