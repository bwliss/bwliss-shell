// SPDX-License-Identifier: MPL-2.0
//! Tray service polling, surface lifecycle, menu, animations and overlay rendering.

use super::*;

impl App {
    pub(super) fn poll_tray(&mut self) {
        let mut latest: Option<Arc<TraySnapshot>> = None;
        while let Ok(event) = self.tray_events.try_recv() {
            if let TrayEvent::Snapshot(snapshot) = event {
                if snapshot.generation != self.tray_generation
                    && latest
                        .as_ref()
                        .is_none_or(|current| snapshot.generation > current.generation)
                {
                    latest = Some(snapshot);
                }
            }
        }
        if let Some(snapshot) = latest {
            self.apply_tray_snapshot(snapshot);
        }
        let snapshot = self.tray.snapshot();
        if snapshot.generation != self.tray_generation
            || snapshot.host_registered != self.tray_snapshot.host_registered
        {
            self.apply_tray_snapshot(snapshot);
        }
        if let Some(error) = self.tray_snapshot.error.as_deref() {
            if self.tray_error.as_deref() != Some(error) {
                atomical::log_error!("Bwliss: tray: {error}");
                self.tray_error = Some(error.to_owned());
            }
        } else {
            self.tray_error = None;
        }
    }

    pub(super) fn apply_tray_snapshot(&mut self, snapshot: Arc<TraySnapshot>) {
        self.tray_generation = snapshot.generation;
        self.tray_snapshot = snapshot;
        self.rebuild_tray_items();
        if let Some(key) = self.tray_ui_state.open_row.clone() {
            let still_present = self
                .tray_snapshot
                .items
                .iter()
                .any(|item| item.key == key && item.has_menu());
            if !still_present {
                self.tray_ui_state.open_row = None;
                self.tray_ui_state.menu_path.clear();
                self.tray_ui_state.scroll = 0.0;
            }
        }
        if let Some(key) = self.tray_menu_item.clone() {
            if !self.tray_snapshot.items.iter().any(|item| item.key == key) {
                self.close_tray_overlay();
                return;
            }
        }
        if self.tray_panel_open && self.tray_snapshot.items.is_empty() {
            self.close_tray_overlay();
            return;
        }
        self.invalidate_tray_ui();
    }

    pub(super) fn rebuild_tray_items(&mut self) {
        let ordered = ordered_tray_items(&self.tray_snapshot.items);
        let mut items = Vec::with_capacity(ordered.len());
        for item in ordered {
            let title = bwliss_shell::tray::tray_item_name(item);
            let detail = bwliss_shell::tray::tray_item_detail(item);
            let has_menu = item.has_menu();
            let menu_open = self.tray_menu_item.as_deref() == Some(item.key.as_str());
            let pixmap_asset = item.display_icon_pixmap().and_then(|pixmap| {
                IconAsset::from_premultiplied_rgba(
                    pixmap.width,
                    pixmap.height,
                    pixmap.premultiplied_rgba.clone(),
                )
                .ok()
                .map(Arc::new)
            });
            let asset = pixmap_asset.or_else(|| {
                let name = item.display_icon_name()?;
                let name = bwliss_shell::tray::tray_icon_source(name);
                if name.is_empty() {
                    None
                } else {
                    self.icons.load(&name, 48)
                }
            });
            items.push(BarTrayItem {
                key: item.key.clone(),
                title,
                detail,
                asset,
                attention: item.attention,
                has_menu,
                menu_open,
            });
        }
        if items != self.tray_items {
            self.tray_items = items;
            self.dirty_bar = true;
        }
    }

    pub(super) fn ordered_tray_item(&self, index: usize) -> Option<TrayItem> {
        let key = self.tray_items.get(index)?.key.as_str();
        self.tray_snapshot
            .items
            .iter()
            .find(|item| item.key == key)
            .cloned()
    }

    pub(super) fn tray_bar_anchor(&self, slot: Option<usize>) -> Option<TrayBox> {
        // The tray module's placed rect (and slot) in every style, in screen
        // coordinates so a bottom bar anchors its panel above the bar.
        let model = self.bar_hover_model();
        let anim = self.motion.bar.snapshot();
        let layout = full_bar_layout(&model, &self.look, anim.row_hover, anim.grow_slot);
        if let Some(slot) = slot {
            if let Some(rect) = layout.tray_slots.get(slot) {
                let rect = self.bar_rect_to_screen(*rect);
                return Some(TrayBox::new(rect.x, rect.y, rect.w, rect.h));
            }
        }
        layout.tray.map(|rect| {
            let rect = self.bar_rect_to_screen(rect);
            TrayBox::new(rect.x, rect.y, rect.w, rect.h)
        })
    }

    pub(super) fn tray_bar_offset(&self) -> f32 {
        let metrics = bar_surface_metrics(&self.look);
        metrics.top_margin + metrics.strip_height + self.look.bar_popup_gap_px()
    }

    pub(super) fn invalidate_tray_ui(&mut self) {
        if let Some(surface) = self.tray_surface.as_mut() {
            surface.ui = None;
        }
        if self.tray_surface.is_some() {
            self.dirty_tray = true;
        }
    }

    pub(super) fn sync_tray_surface_lifecycle(&mut self) {
        let needed = self.tray_panel_open || self.tray_menu_item.is_some();
        if needed && self.tray_surface.is_none() {
            if let Err(err) = self.ensure_tray_surface() {
                atomical::log_error!("Bwliss: could not create tray overlay: {err}");
                self.tray_panel_open = false;
                self.tray_menu_item = None;
                self.dirty_tray = false;
                return;
            }
        } else if !needed && self.tray_surface.is_some() {
            let already_closing = self
                .tray_surface
                .as_ref()
                .is_some_and(|surface| surface.closing_at.is_some());
            if !already_closing {
                self.close_tray_overlay();
            }
            return;
        }
        self.dirty_tray = needed;
    }

    pub(super) fn ensure_tray_surface(&mut self) -> Result<(), String> {
        if self.tray_surface.is_some() {
            return Ok(());
        }
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty tray input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-tray"),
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
        self.tray_surface = Some(TraySurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            ui: None,
            presented_logged: false,
            shown_at: Instant::now(),
            closing_at: None,
        });
        self.dirty_tray = true;
        Ok(())
    }

    pub(super) fn close_tray_surface(&mut self) {
        if let Some(mut surface) = self.tray_surface.take() {
            drop(surface.target.take());
            drop(surface.layer);
        }
        self.tray_panel_open = false;
        self.tray_menu_item = None;
        self.tray_anchor = None;
        self.tray_ui_state = TrayUiState::default();
        self.tray_row_target = 0.0;
        self.tray_menu_slide_elapsed = 0.0;
        self.dirty_tray = false;
        self.dirty_bar = true;
    }

    pub(super) fn close_tray_overlay(&mut self) {
        let had_menu = self.tray_menu_item.is_some();
        self.tray_panel_open = false;
        self.tray_menu_item = None;
        self.tray_anchor = None;
        self.tray_ui_state.hover = None;
        self.tray_ui_state.pressed = None;
        if had_menu {
            self.dirty_bar = true;
        }
        if self.motion.reduced {
            self.close_tray_surface();
            return;
        }
        if let Some(surface) = self.tray_surface.as_mut() {
            if surface.closing_at.is_none() {
                surface.closing_at = Some(Instant::now());
                // Pass clicks through immediately while the tray animates out.
                if let Ok(region) = Region::new(&self.compositor_state) {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            self.dirty_tray = true;
        } else {
            self.tray_ui_state = TrayUiState::default();
            self.tray_row_target = 0.0;
            self.dirty_tray = false;
        }
    }

    pub(super) fn clear_bar_tray_state(&mut self) {
        if self
            .bar
            .pressed
            .is_some_and(|hit| matches!(hit, BarHit::Tray(_)))
        {
            self.bar.pressed = None;
            self.dirty_bar = true;
        }
        if self
            .bar
            .hover
            .is_some_and(|hit| matches!(hit, BarHit::Tray(_)))
        {
            self.bar.hover = None;
            self.dirty_bar = true;
        }
    }

    pub(super) fn open_tray_panel(&mut self) {
        self.close_control_centre();
        self.close_clock_dialog();
        self.destroy_screenshot_surface();
        self.clear_bar_tray_state();
        if self.tray_panel_open && self.tray_menu_item.is_none() {
            self.close_tray_overlay();
            atomical::log_prod!("Bwliss: tray panel closed");
            return;
        }
        self.tray_panel_open = true;
        self.tray_menu_item = None;
        self.tray_anchor = self.tray_bar_anchor(None);
        self.tray_ui_state = TrayUiState::default();
        self.tray_row_target = 0.0;
        self.tray_menu_slide_elapsed = 0.0;
        self.invalidate_tray_ui();
        self.sync_tray_surface_lifecycle();
        if let Some(surface) = self.tray_surface.as_mut() {
            surface.closing_at = None;
            surface.shown_at = Instant::now();
        }
        atomical::log_prod!("Bwliss: tray panel opened");
    }

    pub(super) fn open_tray_menu(&mut self, item_key: &str, anchor: TrayBox) {
        self.destroy_screenshot_surface();
        self.clear_bar_tray_state();
        if self.tray_menu_item.as_deref() == Some(item_key) && !self.tray_panel_open {
            self.close_tray_overlay();
            atomical::log_prod!("Bwliss: tray menu closed");
            return;
        }
        self.tray_panel_open = false;
        self.tray_menu_item = Some(item_key.to_owned());
        self.tray_anchor = Some(anchor);
        self.tray_ui_state = TrayUiState::default();
        self.tray_row_target = 0.0;
        self.tray_menu_slide_elapsed = 0.0;
        if !self.tray.menu_about_to_show(item_key) {
            atomical::log_warn_i!("Bwliss: tray menu request ignored for {item_key}");
        }
        self.invalidate_tray_ui();
        self.sync_tray_surface_lifecycle();
        if let Some(surface) = self.tray_surface.as_mut() {
            surface.closing_at = None;
            surface.shown_at = Instant::now();
        }
        self.dirty_bar = true;
        atomical::log_prod!("Bwliss: tray menu opened for {item_key}");
    }

    pub(super) fn toggle_tray_row(&mut self, item_key: &str) {
        if self.tray_ui_state.open_row.as_deref() == Some(item_key) && self.tray_row_target > 0.5 {
            self.tray_row_target = 0.0;
            if self.motion.reduced {
                self.tray_ui_state.row_reveal = 0.0;
                self.tray_ui_state.open_row = None;
                self.tray_ui_state.menu_path.clear();
                self.tray_ui_state.prev_menu_path = None;
            }
        } else {
            let switching = self.tray_ui_state.open_row.as_deref() != Some(item_key);
            self.tray_ui_state.open_row = Some(item_key.to_owned());
            if switching {
                self.tray_ui_state.row_reveal = if self.motion.reduced { 1.0 } else { 0.01 };
            }
            self.tray_row_target = 1.0;
            self.tray_ui_state.menu_path.clear();
            self.tray_ui_state.prev_menu_path = None;
            self.tray_ui_state.menu_slide = 1.0;
            self.tray_ui_state.scroll = 0.0;
            if !self.tray.menu_about_to_show(item_key) {
                atomical::log_warn_i!("Bwliss: tray menu request ignored for {item_key}");
            }
        }
        self.tray_ui_state.hover = None;
        self.tray_ui_state.pressed = None;
        self.invalidate_tray_ui();
    }

    pub(super) fn tick_tray_animations(&mut self, dt: f32) {
        if self.tray_surface.is_none() {
            return;
        }
        if self
            .tray_surface
            .as_ref()
            .is_some_and(|surface| surface.closing_at.is_some())
        {
            self.dirty_tray = true;
            return;
        }
        let mut changed = false;
        let reveal_diff = self.tray_row_target - self.tray_ui_state.row_reveal;
        if reveal_diff.abs() > 0.002 {
            let dur = if self.motion.reduced {
                0.0
            } else if self.tray_row_target > self.tray_ui_state.row_reveal {
                (self.look.ms(280.0) / 1000.0).max(0.05)
            } else {
                (self.look.ms(180.0) / 1000.0).max(0.05)
            };
            if dur <= 0.0 {
                self.tray_ui_state.row_reveal = self.tray_row_target;
            } else {
                let step = (dt.max(0.0) / dur).clamp(0.0, 1.0);
                let next = self.tray_ui_state.row_reveal
                    + reveal_diff * (1.0 - (1.0 - step).powi(2)).max(step * 2.4).min(1.0);
                self.tray_ui_state.row_reveal = if (self.tray_row_target - next).abs() < 0.01 {
                    self.tray_row_target
                } else {
                    next
                };
            }
            if self.tray_ui_state.row_reveal <= 0.002 && self.tray_row_target <= 0.001 {
                self.tray_ui_state.row_reveal = 0.0;
                self.tray_ui_state.open_row = None;
                self.tray_ui_state.menu_path.clear();
                self.tray_ui_state.prev_menu_path = None;
            }
            changed = true;
        }
        if self.tray_ui_state.prev_menu_path.is_some() {
            let slide_dur = if self.motion.reduced {
                0.0
            } else {
                (self.look.bar_ms(320.0) / 1000.0).max(0.05)
            };
            if slide_dur <= 0.0 {
                self.tray_ui_state.menu_slide = 1.0;
                self.tray_ui_state.prev_menu_path = None;
            } else {
                self.tray_menu_slide_elapsed += dt.max(0.0);
                let raw = (self.tray_menu_slide_elapsed / slide_dur).clamp(0.0, 1.0);
                self.tray_ui_state.menu_slide =
                    crate::render::paint::cubic_bezier_ease(raw, 0.05, 0.7, 0.1, 1.0);
                if raw >= 1.0 {
                    self.tray_ui_state.menu_slide = 1.0;
                    self.tray_ui_state.prev_menu_path = None;
                }
            }
            changed = true;
        }
        if changed {
            self.invalidate_tray_ui();
        }
    }

    pub(super) fn tray_bar_left_click(&mut self, index: usize, x: f32, y: f32) {
        if self.look.bar.tray_style == "icons" && index != usize::MAX {
            let Some(item) = self.ordered_tray_item(index) else {
                self.open_tray_panel();
                return;
            };
            if item.only_menu() && item.has_menu() {
                let anchor = self
                    .tray_bar_anchor(Some(index))
                    .unwrap_or_else(|| TrayBox::new(x, y, 1.0, 1.0));
                self.open_tray_menu(&item.key, anchor);
                return;
            }
            if self.tray_panel_open || self.tray_menu_item.is_some() {
                self.close_tray_overlay();
            }
            if !self
                .tray
                .activate(&item.key, x.round() as i32, y.round() as i32)
            {
                atomical::log_warn_i!("Bwliss: tray activation ignored for {}", item.key);
            }
            return;
        }
        self.open_tray_panel();
    }

    pub(super) fn tray_bar_right_click(&mut self, index: usize, x: f32, y: f32) {
        if self.look.bar.tray_style != "icons" {
            self.open_tray_panel();
            return;
        }
        if index == usize::MAX {
            self.open_settings(Some("bar-layout"));
            return;
        }
        let Some(item) = self.ordered_tray_item(index) else {
            return;
        };
        if item.has_menu() {
            let anchor = self
                .tray_bar_anchor(Some(index))
                .unwrap_or_else(|| TrayBox::new(x, y, 1.0, 1.0));
            self.open_tray_menu(&item.key, anchor);
        } else if !self
            .tray
            .context_menu(&item.key, x.round() as i32, y.round() as i32)
        {
            atomical::log_warn_i!("Bwliss: tray context menu ignored for {}", item.key);
        }
    }

    pub(super) fn tray_bar_secondary(&mut self, index: usize, x: f32, y: f32) {
        let item = if index == usize::MAX {
            self.ordered_tray_item(0)
        } else {
            self.ordered_tray_item(index)
        };
        let Some(item) = item else {
            return;
        };
        if !self
            .tray
            .secondary_activate(&item.key, x.round() as i32, y.round() as i32)
        {
            atomical::log_warn_i!("Bwliss: tray secondary activation ignored for {}", item.key);
        }
    }

    pub(super) fn tray_bar_scroll(&mut self, index: usize, delta: i32, horizontal: bool) {
        let item = if index == usize::MAX {
            self.ordered_tray_item(0)
        } else {
            self.ordered_tray_item(index)
        };
        let Some(item) = item else {
            return;
        };
        let sent = if horizontal {
            self.tray.scroll_horizontal(&item.key, delta)
        } else {
            self.tray.scroll(&item.key, delta)
        };
        if !sent {
            atomical::log_warn_i!("Bwliss: tray scroll ignored for {}", item.key);
        }
    }

    pub(super) fn apply_tray_hit(&mut self, hit: TrayHit, button: u32, x: f32, y: f32) {
        let xi = x.round() as i32;
        let yi = y.round() as i32;
        match hit {
            TrayHit::Close => self.close_tray_overlay(),
            TrayHit::Panel | TrayHit::Noop => {}
            TrayHit::Settings => {
                self.close_tray_overlay();
                self.open_settings(Some("bar"));
            }
            TrayHit::Row { item_key } => {
                let Some(item) = self
                    .tray_snapshot
                    .items
                    .iter()
                    .find(|item| item.key == item_key)
                    .cloned()
                else {
                    return;
                };
                if button == BTN_MIDDLE {
                    if !self.tray.secondary_activate(&item_key, xi, yi) {
                        atomical::log_warn_i!("Bwliss: tray secondary activation ignored for {item_key}");
                    }
                } else if button == BTN_RIGHT {
                    if item.has_menu() {
                        self.toggle_tray_row(&item_key);
                    } else if !self.tray.context_menu(&item_key, xi, yi) {
                        atomical::log_warn_i!("Bwliss: tray context menu ignored for {item_key}");
                    }
                } else if item.only_menu() {
                    self.toggle_tray_row(&item_key);
                } else {
                    let sent = self.tray.activate(&item_key, xi, yi);
                    self.close_tray_overlay();
                    if !sent {
                        atomical::log_warn_i!("Bwliss: tray activation ignored for {item_key}");
                    }
                }
            }
            TrayHit::More { item_key } => {
                if button == BTN_LEFT || button == BTN_RIGHT {
                    self.toggle_tray_row(&item_key);
                }
            }
            TrayHit::RowMenuEntry {
                item_key,
                entry_id,
                has_children,
            } => {
                if button != BTN_LEFT {
                    return;
                }
                if has_children {
                    self.tray_ui_state.prev_menu_path = Some(self.tray_ui_state.menu_path.clone());
                    self.tray_ui_state.menu_path.push(entry_id);
                    self.tray_ui_state.menu_slide = if self.motion.reduced { 1.0 } else { 0.0 };
                    self.tray_ui_state.menu_slide_dir = 1.0;
                    self.tray_menu_slide_elapsed = 0.0;
                    self.tray_ui_state.scroll = 0.0;
                    self.tray_ui_state.hover = None;
                    self.tray_ui_state.pressed = None;
                    self.invalidate_tray_ui();
                } else {
                    if !self.tray.menu_activate(&item_key, entry_id) {
                        atomical::log_warn_i!("Bwliss: tray menu item ignored for {item_key}:{entry_id}");
                    }
                    self.close_tray_overlay();
                }
            }
            TrayHit::RowMenuBack => {
                if button != BTN_LEFT {
                    return;
                }
                self.tray_ui_state.prev_menu_path = Some(self.tray_ui_state.menu_path.clone());
                self.tray_ui_state.menu_path.pop();
                self.tray_ui_state.menu_slide = if self.motion.reduced { 1.0 } else { 0.0 };
                self.tray_ui_state.menu_slide_dir = -1.0;
                self.tray_menu_slide_elapsed = 0.0;
                self.tray_ui_state.scroll = 0.0;
                self.tray_ui_state.hover = None;
                self.tray_ui_state.pressed = None;
                self.invalidate_tray_ui();
            }
            TrayHit::RowMenuBareOpen { item_key } => {
                let sent = self.tray.activate(&item_key, xi, yi);
                self.close_tray_overlay();
                if !sent {
                    atomical::log_warn_i!("Bwliss: tray activation ignored for {item_key}");
                }
            }
            TrayHit::MenuEntry {
                item_key,
                entry_id,
                has_children,
            } => {
                if button != BTN_LEFT {
                    return;
                }
                if has_children {
                    self.tray_ui_state.prev_menu_path = Some(self.tray_ui_state.menu_path.clone());
                    self.tray_ui_state.menu_path.push(entry_id);
                    self.tray_ui_state.menu_slide = if self.motion.reduced { 1.0 } else { 0.0 };
                    self.tray_ui_state.menu_slide_dir = 1.0;
                    self.tray_menu_slide_elapsed = 0.0;
                    self.tray_ui_state.scroll = 0.0;
                    self.tray_ui_state.hover = None;
                    self.tray_ui_state.pressed = None;
                    self.invalidate_tray_ui();
                } else {
                    if !self.tray.menu_activate(&item_key, entry_id) {
                        atomical::log_warn_i!("Bwliss: tray menu item ignored for {item_key}:{entry_id}");
                    }
                    self.close_tray_overlay();
                }
            }
            TrayHit::MenuBack => {
                if button != BTN_LEFT {
                    return;
                }
                self.tray_ui_state.prev_menu_path = Some(self.tray_ui_state.menu_path.clone());
                self.tray_ui_state.menu_path.pop();
                self.tray_ui_state.menu_slide = if self.motion.reduced { 1.0 } else { 0.0 };
                self.tray_ui_state.menu_slide_dir = -1.0;
                self.tray_menu_slide_elapsed = 0.0;
                self.tray_ui_state.scroll = 0.0;
                self.tray_ui_state.hover = None;
                self.tray_ui_state.pressed = None;
                self.invalidate_tray_ui();
            }
            TrayHit::MenuBareOpen { item_key } => {
                let sent = self.tray.activate(&item_key, xi, yi);
                self.close_tray_overlay();
                if !sent {
                    atomical::log_warn_i!("Bwliss: tray activation ignored for {item_key}");
                }
            }
        }
    }

    pub(super) fn tray_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        // Ignore input while closing or entering, matching the
        // notification surface's `input_settled` gate.
        if self.tray_surface.as_ref().is_some_and(|surface| {
            !panel_pointer_settled(
                surface.shown_at,
                surface.closing_at,
                Instant::now(),
                &self.look,
                self.motion.reduced,
            )
        }) {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let hit = self
            .tray_surface
            .as_ref()
            .and_then(|surface| surface.ui.as_ref())
            .and_then(|ui| ui.hit(x, y));
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if self.tray_ui_state.hover != hit {
                    self.tray_ui_state.hover = hit;
                    self.invalidate_tray_ui();
                }
            }
            PointerEventKind::Leave { .. } => {
                let changed = self.tray_ui_state.hover.take().is_some()
                    | self.tray_ui_state.pressed.take().is_some();
                if changed {
                    self.invalidate_tray_ui();
                }
            }
            PointerEventKind::Press { button, .. }
                if *button == BTN_LEFT || *button == BTN_RIGHT || *button == BTN_MIDDLE =>
            {
                self.tray_ui_state.hover = hit.clone();
                self.tray_ui_state.pressed = hit;
                self.invalidate_tray_ui();
            }
            PointerEventKind::Release { button, .. }
                if *button == BTN_LEFT || *button == BTN_RIGHT || *button == BTN_MIDDLE =>
            {
                let pressed = self.tray_ui_state.pressed.take();
                let released = self
                    .tray_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .and_then(|ui| ui.hit(x, y));
                self.tray_ui_state.hover = released.clone();
                self.invalidate_tray_ui();
                if let (Some(pressed), Some(released)) = (pressed, released) {
                    if pressed == released {
                        self.apply_tray_hit(released, *button, x, y);
                    }
                }
            }
            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } => {
                let notches_v = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                let notches_h = glint::scroll::axis_notches(
                    horizontal.absolute,
                    horizontal.discrete,
                    horizontal.value120,
                );
                let viewport_h = self
                    .tray_surface
                    .as_ref()
                    .map_or(600.0, |surface| surface.logical_h as f32);
                let vertical_delta = glint::scroll::scroll_px(notches_v, viewport_h);
                let max_scroll = self
                    .tray_surface
                    .as_ref()
                    .and_then(|surface| surface.ui.as_ref())
                    .map_or(0.0, |ui| ui.max_scroll);
                if max_scroll > 0.0 && vertical_delta != 0.0 {
                    let next = (self.tray_ui_state.scroll + vertical_delta).clamp(0.0, max_scroll);
                    if next != self.tray_ui_state.scroll {
                        self.tray_ui_state.scroll = next;
                        self.tray_ui_state.hover = None;
                        self.tray_ui_state.pressed = None;
                        self.invalidate_tray_ui();
                    }
                } else if let Some(hit) = hit {
                    let item_key = match hit {
                        TrayHit::Row { item_key } | TrayHit::More { item_key } => Some(item_key),
                        _ => None,
                    };
                    if let Some(item_key) = item_key {
                        let horizontal_axis = notches_v == 0.0 && notches_h != 0.0;
                        let source = if horizontal_axis {
                            notches_h
                        } else {
                            notches_v
                        };
                        let (delta, remainder) =
                            glint::scroll::accumulate_steps(self.tray_ui_state.axis_accum, source);
                        self.tray_ui_state.axis_accum = remainder;
                        if delta != 0 {
                            let sent = if horizontal_axis {
                                self.tray.scroll_horizontal(&item_key, delta)
                            } else {
                                self.tray.scroll(&item_key, delta)
                            };
                            if !sent {
                                atomical::log_warn_i!("Bwliss: tray scroll ignored for {item_key}");
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn render_tray_overlay(&mut self) {
        let (configured, width, height) = match self.tray_surface.as_ref() {
            Some(surface) => (
                surface.configured,
                surface.logical_w as f32,
                surface.logical_h as f32,
            ),
            None => {
                self.dirty_tray = false;
                return;
            }
        };
        if !configured {
            return;
        }
        let needs_build = self
            .tray_surface
            .as_ref()
            .is_some_and(|surface| surface.ui.is_none());
        if needs_build {
            if self.tray_menu_item.is_some() {
                let key = self.tray_menu_item.clone().unwrap_or_default();
                let item = self
                    .tray_snapshot
                    .items
                    .iter()
                    .find(|item| item.key == key)
                    .cloned();
                let Some(item) = item else {
                    self.close_tray_overlay();
                    return;
                };
                let mut item_icons: HashMap<String, Arc<IconAsset>> = HashMap::new();
                for bar_item in &self.tray_items {
                    if let Some(asset) = bar_item.asset.as_ref() {
                        item_icons.insert(bar_item.key.clone(), Arc::clone(asset));
                    }
                }
                let mut menu_icons: HashMap<String, Arc<IconAsset>> = HashMap::new();
                let mut names = Vec::new();
                if let Some(menu) = item.menu.as_ref() {
                    collect_tray_menu_icon_names(&menu.entries, &mut names);
                }
                for name in names {
                    if let Some(asset) = self.icons.load(&name, 32) {
                        menu_icons.insert(name, asset);
                    }
                }
                let anchor = self.tray_anchor;
                let bar_offset = self.tray_bar_offset();
                let ui = build_tray_menu_card(
                    &item,
                    item_icons.get(&item.key),
                    &menu_icons,
                    &self.tray_ui_state,
                    self.motion.theme(),
                    &self.look,
                    width,
                    height,
                    anchor,
                    bar_offset,
                );
                let applied_scroll = ui.scroll;
                if let Some(surface) = self.tray_surface.as_mut() {
                    surface.ui = Some(ui);
                }
                self.tray_ui_state.scroll = applied_scroll;
            } else {
                let mut item_icons: HashMap<String, Arc<IconAsset>> = HashMap::new();
                for bar_item in &self.tray_items {
                    if let Some(asset) = bar_item.asset.as_ref() {
                        item_icons.insert(bar_item.key.clone(), Arc::clone(asset));
                    }
                }
                let mut menu_icons: HashMap<String, Arc<IconAsset>> = HashMap::new();
                if let Some(key) = self.tray_ui_state.open_row.clone() {
                    let mut names = Vec::new();
                    if let Some(item) = self.tray_snapshot.items.iter().find(|item| item.key == key)
                    {
                        if let Some(menu) = item.menu.as_ref() {
                            collect_tray_menu_icon_names(&menu.entries, &mut names);
                        }
                    }
                    for name in names {
                        if let Some(asset) = self.icons.load(&name, 32) {
                            menu_icons.insert(name, asset);
                        }
                    }
                }
                let anchor = self.tray_bar_anchor(None);
                let bar_offset = self.tray_bar_offset();
                let ui = build_tray_panel(
                    &self.tray_snapshot.items,
                    &item_icons,
                    &menu_icons,
                    &self.tray_ui_state,
                    self.motion.theme(),
                    &self.look,
                    width,
                    height,
                    anchor,
                    bar_offset,
                );
                let applied_scroll = ui.scroll;
                if let Some(surface) = self.tray_surface.as_mut() {
                    surface.ui = Some(ui);
                }
                self.tray_ui_state.scroll = applied_scroll;
            }
        }
        let now = Instant::now();
        let (animated_scene, animating, done_closing) = {
            let Some(surface) = self.tray_surface.as_ref() else {
                self.dirty_tray = false;
                return;
            };
            let Some(ui) = surface.ui.as_ref() else {
                self.dirty_tray = false;
                return;
            };
            // Panel and menu card share the notification-shade
            // enter/exit motion via `panel_transition_params`
            // (320ms morph, delayed fade, 220ms accel exit).
            let face = ui.card.or(ui.panel);
            let anchor_rect = self
                .tray_anchor
                .filter(|anchor| anchor.w > 0.0 && anchor.h > 0.0)
                .map(|anchor| Rect {
                    x: anchor.x,
                    y: anchor.y,
                    w: anchor.w,
                    h: anchor.h,
                })
                .or_else(|| {
                    face.map(|face| Rect {
                        x: face.x,
                        y: face.y,
                        w: face.w,
                        h: face.h,
                    })
                });
            // Control-centre-style rect morph: panel rect grows from
            // the tray pill (right edge pinned), content unscaled.
            let face_rect = face.map(|face| Rect {
                x: face.x,
                y: face.y,
                w: face.w,
                h: face.h,
            });
            let face_radius = if ui.card.is_some() {
                self.look.rad(20.0)
            } else {
                self.look.rad(28.0)
            };
            let morph = face_rect.map(|face_rect| {
                panel_rect_morph(
                    face_rect,
                    face_radius,
                    anchor_rect,
                    surface.shown_at,
                    surface.closing_at,
                    now,
                    &self.look,
                    self.motion.reduced,
                    true,
                )
            });
            if morph.is_some_and(|morph| morph.done) {
                (None, false, true)
            } else if let (Some(face_rect), Some(morph)) =
                (face_rect, morph.filter(|m| m.animating))
            {
                if surface.closing_at.is_none() {
                    // Clip input to the morphing panel while entering;
                    // closing already emptied the region at close time.
                    if let Ok(region) = Region::new(&self.compositor_state) {
                        let x = morph.rect.x.floor() as i32;
                        let y = morph.rect.y.floor() as i32;
                        let right = morph.rect.right().ceil() as i32;
                        let bottom = morph.rect.bottom().ceil() as i32;
                        region.add(x, y, (right - x).max(0), (bottom - y).max(0));
                        surface
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                }
                let (scene, blur, _, _) = panel_rect_morph_content(
                    ui.scene.clone(),
                    face_rect,
                    face_radius,
                    anchor_rect,
                    surface.shown_at,
                    surface.closing_at,
                    now,
                    &self.look,
                    self.motion.reduced,
                    true,
                );
                let scene = if blur > 0.05 {
                    scene.blurred(blur)
                } else {
                    scene
                };
                (Some(scene), true, false)
            } else {
                if surface.closing_at.is_none() {
                    if let Ok(region) = Region::new(&self.compositor_state) {
                        let w = width.ceil().max(1.0) as i32;
                        let h = height.ceil().max(1.0) as i32;
                        region.add(0, 0, w, h);
                        surface
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                }
                (None, false, false)
            }
        };
        if done_closing {
            self.close_tray_surface();
            return;
        }
        let outcome = {
            let Some(surface) = self.tray_surface.as_mut() else {
                self.dirty_tray = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_tray = false;
                return;
            };
            let Some(ui) = surface.ui.as_ref() else {
                self.dirty_tray = false;
                return;
            };
            let scene = animated_scene.as_ref().unwrap_or(&ui.scene);
            self.renderer.render(target, scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_tray = animating;
                self.tray_render_error = None;
                let log_first = self
                    .tray_surface
                    .as_ref()
                    .is_some_and(|surface| !surface.presented_logged);
                if log_first {
                    if let Some(surface) = self.tray_surface.as_mut() {
                        surface.presented_logged = true;
                    }
                    atomical::log_prod!("Bwliss: tray overlay presented");
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.tray_render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: tray overlay render failed: {message}");
                    self.tray_render_error = Some(message);
                }
                self.dirty_tray = false;
            }
        }
    }

    pub(super) fn set_tray_scale(&mut self, scale: f64) {
        if let Some(surface) = self.tray_surface.as_mut() {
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
            self.dirty_tray = true;
        }
    }
}
