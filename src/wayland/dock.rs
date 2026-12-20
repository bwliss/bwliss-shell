// SPDX-License-Identifier: LicenseRef-Unknown
//! Dock surface, pin preferences, icon cache, menu and pointer handling.

use super::*;

impl App {

    pub(super) fn create_dock_surface(&mut self) -> Result<(), String> {
        if !self.look.dock.enabled {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Top,
            Some("bwliss-dock"),
            None,
        );
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, DOCK_SURFACE_HEIGHT as u32);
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
            .create_target(
                wgpu_surface,
                true,
                logical_w,
                DOCK_SURFACE_HEIGHT as u32,
                1.0,
            )
            .map_err(|err| err.to_string())?;
        self.dock_surface = Some(DockSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h: DOCK_SURFACE_HEIGHT as u32,
            scale: 1.0,
            configured: false,
            pointer: DockPointerState::default(),
            pointer_x: None,
            input_rects: None,
            revealed: true,
            hide_progress: 0.0,
            hide_from: 0.0,
            hide_to: 0.0,
            hide_elapsed: 0.0,
            hide_duration: 0.19,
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
        self.dock_visualiser_surface = Some(DockVisualiserSurface::new(
            layer, target, logical_w, height,
        ));
        self.dirty_dock_visualiser = true;
        eprintln!("Bwliss: dock visualiser strip shown ({}px)", height);
        Ok(())
    }

    pub(super) fn destroy_dock_visualiser_surface(&mut self) {
        if let Some(mut strip) = self.dock_visualiser_surface.take() {
            strip.sampler.stop();
            drop(strip.target.take());
            drop(strip.layer);
            self.dirty_dock_visualiser = false;
            eprintln!("Bwliss: dock visualiser strip hidden");
        }
    }

    /// Live-reload sync for the strip (mirrors `sync_dock_visibility`):
    /// create/destroy on the enable toggle, resize on height change. A
    /// strip created after the dock would stack *above* it in the Top
    /// band, so creation while a dock surface exists remaps the dock
    /// afterwards to restore strip-below-dock order.
    pub(super) fn sync_dock_visualiser(&mut self) {
        let enabled = self.look.dock.visualiser.enabled;
        if enabled && self.dock_visualiser_surface.is_none() {
            let dock_mapped = self.dock_surface.is_some();
            if let Err(err) = self.create_dock_visualiser_surface() {
                eprintln!("Bwliss: could not create dock visualiser surface: {err}");
                return;
            }
            if dock_mapped && self.dock_visualiser_surface.is_some() {
                if let Some(mut dock) = self.dock_surface.take() {
                    drop(dock.target.take());
                    drop(dock.layer);
                    self.dirty_dock = false;
                }
                if let Err(err) = self.create_dock_surface() {
                    eprintln!("Bwliss: could not recreate dock surface: {err}");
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
                DockUpdate::Snapshot(items) => self.apply_dock_snapshot(items),
                DockUpdate::Error(message) => self.log_dock_error(message),
            }
        }
        for outcome in self.dock.poll_focus_results() {
            if let Err(err) = outcome.result {
                self.log_dock_error(format!("focus client {} failed: {err}", outcome.id));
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
        let insert = if from < to { to.min(pinned_keys.len()) } else { to.min(pinned_keys.len()) };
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
        if self.dock_items.iter().any(|item| item.key == key && item.pinned) {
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
            eprintln!(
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
                eprintln!("Bwliss: {summary}");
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
                    icon: self
                        .dock_icons
                        .get(&item.key)
                        .and_then(|cached| cached.asset.clone()),
                }),
        );
        Some(DockModel {
            width: dock.logical_w as f32,
            height: dock.logical_h as f32,
            entries,
            hover: dock.pointer.hover,
            pressed: dock.pointer.pressed,
            pointer_x: dock.pointer_x,
        })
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
                    eprintln!("Bwliss: dock visualiser render failed: {message}");
                    if let Some(strip) = self.dock_visualiser_surface.as_mut() {
                        strip.render_error = Some(message);
                    }
                }
            }
        }
    }

    pub(super) fn render_dock(&mut self) {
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
        let scene = if self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.configured && launcher.dock_origin.is_some())
        {
            Scene::new([0.0; 4])
        } else {
            let base = dock_scene_animated_rows_with_look(
                &model,
                self.motion.theme(),
                &anim,
                rows,
                &self.look,
            );
            if hide_progress > 0.001 {
                let shift_y = hide_progress * (layout.panel.h + self.look.dp(16.0));
                let mut shifted = Scene::new([0.0; 4]);
                shifted.append_scaled_transformed(
                    &base,
                    (0.0, 0.0),
                    1.0,
                    (0.0, shift_y),
                    1.0 - 0.15 * hide_progress,
                );
                shifted
            } else {
                base
            }
        };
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
                    eprintln!("Bwliss: dock render failed: {message}");
                    self.dock_render_error = Some(message);
                }
            }
        }
    }

    pub(super) fn dock_window_obstructs(&self, dock_x: f32, dock_w: f32, dock_y: f32, dock_h: f32) -> bool {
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
        let quantized: Vec<[i32; 4]> = if self.look.dock.auto_hide && hide_progress >= 0.99 {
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
            eprintln!("Bwliss: dock: {message}");
            self.dock_error_log = Some(message);
        }
    }

    pub(super) fn dock_menu_layout(&self) -> Option<(Rect, Vec<Rect>)> {
        let menu = self.dock_menu.as_ref()?;
        let screen_w = menu.surface.logical_w as f32;
        let screen_h = menu.surface.logical_h as f32;
        let pad = self.look.dp(6.0);
        let row_h = self.look.dp(36.0);
        let label_size = self.look.fs(13.0).max(10.0);
        let max_text = menu
            .options
            .iter()
            .map(|option| option.label.chars().count() as f32 * label_size * 0.56)
            .fold(0.0_f32, f32::max);
        let card_w = (max_text + self.look.dp(40.0))
            .max(self.look.dp(160.0))
            .min(screen_w - self.look.dp(16.0));
        let card_h = pad * 2.0 + row_h * menu.options.len() as f32;
        let x = (menu.anchor.0 - card_w * 0.5)
            .clamp(self.look.dp(8.0), (screen_w - card_w - self.look.dp(8.0)).max(0.0));
        let y_above = menu.anchor.1 - card_h - self.look.dp(10.0);
        let y = if y_above >= self.look.dp(8.0) {
            y_above
        } else {
            (menu.anchor.1 + self.look.dp(18.0))
                .clamp(self.look.dp(8.0), (screen_h - card_h - self.look.dp(8.0)).max(0.0))
        };
        let card = Rect {
            x,
            y,
            w: card_w,
            h: card_h,
        };
        let rows = (0..menu.options.len())
            .map(|index| Rect {
                x: card.x + pad,
                y: card.y + pad + index as f32 * row_h,
                w: card.w - pad * 2.0,
                h: row_h,
            })
            .collect();
        Some((card, rows))
    }

    pub(super) fn destroy_dock_menu(&mut self) {
        if let Some(menu) = self.dock_menu.take() {
            Self::destroy_full_overlay(menu.surface);
        }
        self.dirty_dock_menu = false;
        self.dock_menu_error = None;
    }

    pub(super) fn close_dock_menu(&mut self) {
        self.destroy_dock_menu();
    }

    pub(super) fn open_dock_menu(&mut self, display_index: usize, x: f32, y: f32) {
        let options = if !self.look.dock.hide_launcher && display_index == 0 {
            vec![
                DockMenuChoice {
                    label: "Open Launcher".to_owned(),
                    action: DockMenuAction::OpenLauncher,
                    danger: false,
                },
                DockMenuChoice {
                    label: "Dock Settings".to_owned(),
                    action: DockMenuAction::OpenSettings,
                    danger: false,
                },
            ]
        } else {
            let item_index = display_index.saturating_sub(usize::from(!self.look.dock.hide_launcher));
            let Some(item) = self
                .dock_items
                .iter()
                .filter(|item| item.pinned || self.look.dock.show_running)
                .nth(item_index)
                .cloned()
            else {
                return;
            };
            let mut options = Vec::new();
            if item.pinned {
                options.push(DockMenuChoice {
                    label: "Unpin from Dock".to_owned(),
                    action: DockMenuAction::Unpin(item.key.clone()),
                    danger: false,
                });
            } else {
                options.push(DockMenuChoice {
                    label: "Pin to Dock".to_owned(),
                    action: DockMenuAction::Pin { item_index },
                    danger: false,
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
                });
            }
            options.push(DockMenuChoice {
                label: "Dock Settings".to_owned(),
                action: DockMenuAction::OpenSettings,
                danger: false,
            });
            options
        };
        if self.dock_menu.is_none() {
            match self.create_pointer_overlay_surface("bwliss-dock-menu") {
                Ok(surface) => {
                    self.dock_menu = Some(DockMenuSurface {
                        surface,
                        options,
                        hover: None,
                        pressed: None,
                        anchor: (x, y),
                    });
                }
                Err(err) => {
                    self.log_dock_error(format!("could not open context menu: {err}"));
                    return;
                }
            }
        } else if let Some(menu) = self.dock_menu.as_mut() {
            menu.options = options;
            menu.hover = None;
            menu.pressed = None;
            menu.anchor = (x, y);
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
            DockMenuAction::CloseWindow(id) => self.dispatch_kit_close_window(id),
            DockMenuAction::OpenSettings => self.open_settings(Some("dock")),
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
        let theme = self.motion.theme().clone();
        let look = &self.look;
        let mut scene = Scene::new([0.0; 4]);
        scene.outlined_round_rect(
            card.x,
            card.y,
            card.w,
            card.h,
            look.rad(16.0).max(8.0),
            1.0,
            theme_rgba(theme.surface_container_high, 0.96),
            theme_rgba(theme.outline_variant, 0.45),
        );
        let label_size = look.fs(13.0).max(10.0);
        for (index, option) in menu.options.iter().enumerate() {
            let row = rows[index];
            if menu.pressed == Some(index) {
                scene.round_rect(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    look.rad(10.0).max(6.0),
                    theme_rgba(theme.on_surface, 0.12),
                );
            } else if menu.hover == Some(index) {
                scene.round_rect(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    look.rad(10.0).max(6.0),
                    theme_rgba(theme.on_surface, 0.07),
                );
            }
            let ink = if option.danger {
                theme.error
            } else {
                theme.on_surface
            };
            scene.text(
                row.x + look.dp(12.0),
                text_vcenter(row.cy(), label_size),
                option.label.clone(),
                label_size,
                500,
                theme_rgba(ink, 1.0),
                FontFamily::Sans,
            );
        }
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
                self.dirty_dock_menu = false;
                self.dock_menu_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.dock_menu_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: dock menu render failed: {message}");
                    self.dock_menu_error = Some(message);
                }
                self.dirty_dock_menu = false;
            }
        }
    }

    pub(super) fn dock_menu_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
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
                self.open_dock_menu(index, x, y);
            }
            return;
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
                        eprintln!("Bwliss: launched {} (pid {})", item.name, child.id());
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
        let Some(action) = self.dock.action_for(&item.key) else {
            self.log_dock_error(format!("{} has no dock action", item.name));
            return;
        };
        match action {
            DockAction::Focus(id) => match self.dock.focus_client(id) {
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
            },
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
                        eprintln!(
                            "Bwliss: dock refused legacy Quickshell/Lumen launch for {}",
                            item.key
                        );
                        self.dock_legacy_logged = true;
                    }
                    return;
                }
                match Self::spawn_application(&argv, false) {
                    Ok(child) => {
                        eprintln!("Bwliss: launched {} (pid {})", item.name, child.id());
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
                if let Err(err) = self.create_dock_surface() {
                    eprintln!("Bwliss: could not create dock surface: {err}");
                    return;
                }
                if self.dock_surface.is_some() {
                    eprintln!("Bwliss: dock shown (dockEnabled is on)");
                }
            } else {
                self.dirty_dock = true;
            }
        } else if let Some(mut dock) = self.dock_surface.take() {
            drop(dock.target.take());
            drop(dock.layer);
            self.dirty_dock = false;
            eprintln!("Bwliss: dock hidden (dockEnabled is off)");
        }
    }

    pub(super) fn set_dock_scale(&mut self, scale: f64) {
        if let Some(dock) = self.dock_surface.as_mut() {
            if (dock.scale - scale).abs() < f64::EPSILON {
                return;
            }
            dock.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            dock.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (dock.logical_w, dock.logical_h);
            let device = self.renderer.device();
            if let Some(target) = dock.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_dock = true;
        }
    }

    pub(super) fn set_dock_visualiser_scale(&mut self, scale: f64) {
        if let Some(strip) = self.dock_visualiser_surface.as_mut() {
            if (strip.scale - scale).abs() < f64::EPSILON {
                return;
            }
            strip.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            strip.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (strip.logical_w, strip.logical_h);
            let device = self.renderer.device();
            if let Some(target) = strip.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_dock_visualiser = true;
        }
    }
}
