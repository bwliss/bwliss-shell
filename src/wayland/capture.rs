// SPDX-License-Identifier: MPL-2.0
//! Screenshot capture: overlay surface, countdown card, launch bounce, recording, pins and OCR.

use super::*;

impl App {
    pub(super) fn screenshot_output_name(&self) -> Option<String> {
        for output in self.output_state.outputs() {
            let Some(info) = self.output_state.info(&output) else {
                continue;
            };
            if let Some(name) = info.name.as_deref().filter(|name| !name.is_empty()) {
                return Some(name.to_owned());
            }
        }
        None
    }

    pub(super) fn log_screenshot_error(&mut self, message: String) {
        if self.screenshot_error.as_deref() != Some(message.as_str()) {
            atomical::log_prod!("Bwliss: screenshot: {message}");
            self.screenshot_error = Some(message);
        }
    }

    pub(super) fn open_screenshot(&mut self) {
        if self.screenshot.is_some() || self.screenshot_freeze.is_some() {
            self.log_screenshot_error("capture already in progress".to_owned());
            return;
        }
        self.screenshot_error = None;

        let path = screenshot_temp_path();
        let output_name = self.screenshot_output_name();
        let (tx, rx) = mpsc::channel();
        let worker_path = path.clone();
        let spawned = atomical::spawn_named("bwliss-screenshot-freeze".to_owned(), move || {
                let result = screenshot::freeze_screen(
                    &screenshot::SystemCommandRunner,
                    output_name.as_deref(),
                    &worker_path,
                )
                .map_err(|err| err.to_string());
                if tx.send(result).is_err() {
                    let _ = fs::remove_file(&worker_path);
                }
            });
        match spawned {
            Ok(_) => {
                self.screenshot_freeze = Some(PendingScreenshot {
                    rx,
                    path,
                    mode: self.pending_screenshot_mode.take(),
                });
            }
            Err(err) => {
                let _ = fs::remove_file(&path);
                self.log_screenshot_error(format!("could not start capture: {err}"));
            }
        }
    }

    pub(super) fn poll_screenshot_freeze(&mut self) {
        let Some(pending) = self.screenshot_freeze.as_ref() else {
            return;
        };
        let outcome = match pending.rx.try_recv() {
            Ok(result) => Some(Ok(result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("capture worker stopped".to_owned())),
        };
        let Some(outcome) = outcome else {
            return;
        };
        let Some(pending) = self.screenshot_freeze.take() else {
            return;
        };
        match outcome {
            Ok(Ok(image)) => {
                if let Err(err) =
                    self.ensure_screenshot_surface(image, pending.path.clone(), pending.mode, false)
                {
                    let _ = fs::remove_file(&pending.path);
                    self.log_screenshot_error(format!("could not create overlay: {err}"));
                }
            }
            Ok(Err(err)) => {
                let _ = fs::remove_file(&pending.path);
                self.log_screenshot_error(err);
            }
            Err(err) => {
                let _ = fs::remove_file(&pending.path);
                self.log_screenshot_error(err);
            }
        }
    }

    pub(super) fn ensure_screenshot_surface(
        &mut self,
        image: screenshot::FrozenImage,
        temp_path: PathBuf,
        mode: Option<screenshot::OverlayMode>,
        preview: bool,
    ) -> Result<(), String> {
        if self.screenshot.is_some() {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-screenshot"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        // Seed the known output scale so even the first presented frame is
        // rendered at full buffer resolution on scaled outputs.
        let scale = self.screen_scale();
        layer
            .wl_surface()
            .set_buffer_scale(scale.round().max(1.0) as i32);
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
        let (logical_w, logical_h) = self
            .screen_logical_size()
            .unwrap_or((image.width.max(1), image.height.max(1)));
        let mut target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, scale)
            .map_err(|err| err.to_string())?;
        self.renderer.set_backdrop(
            &mut target,
            image.width,
            image.height,
            &crate::screenshot_view::frozen_pixels(&image),
        )?;
        let copy_temp_path = screenshot_copy_path(&temp_path);
        let settings = screenshot::CaptureSettings::from_prefs_json(
            &serde_json::to_vec(&serde_json::Value::Object(self.prefs.extra.clone()))
                .unwrap_or_default(),
        );
        self.screenshot_settings = settings.clone();
        let mut state = screenshot::OverlayState::new(
            &temp_path,
            image.width,
            image.height,
            logical_w as f32,
            logical_h as f32,
        );
        state.apply_settings(&self.screenshot_settings);
        if let Some(mode) = mode {
            state.mode = mode;
        }
        if preview {
            state.preview = true;
            state.enter_markup();
            state.phase = screenshot::OverlayPhase::Selected;
            let vw = state.viewport_width.max(1.0);
            let vh = state.viewport_height.max(1.0);
            let avail_w = vw * 0.86;
            let avail_h = vh * 0.82;
            let aspect = image.width.max(1) as f32 / image.height.max(1) as f32;
            let (w, h) = if avail_w / avail_h > aspect {
                (avail_h * aspect, avail_h)
            } else {
                (avail_w, avail_w / aspect)
            };
            state.selection = screenshot::Selection {
                x: ((vw - w) * 0.5).round(),
                y: ((vh - h) * 0.5).round(),
                w: w.round(),
                h: h.round(),
            };
        }
        state.set_theme_primary(self.motion.theme().primary);
        state.snap_radius = self.look.dp(10.0);
        state.snap_icon_fills();
        let titlebar_extra = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|home| configure_system::kit_apply::load_titlebar_state(&home))
            .filter(|state| state.enabled)
            .map(|state| {
                let gap = if state.attached {
                    0
                } else {
                    state.gap.max(0)
                };
                (state.tb_height.max(0) + gap) as f32
            })
            .unwrap_or(0.0);
        let mut windows: Vec<screenshot::CaptureWindow> = self
            .kit_windows
            .iter()
            .filter(|client| !client.minimized && client.width > 0 && client.height > 0)
            .map(|client| {
                let pad_top = if client.fullscreen {
                    0.0
                } else {
                    titlebar_extra
                };
                let raw_y = client.y as f32;
                let top = (raw_y - pad_top).max(0.0);
                let added = (raw_y - top).max(0.0);
                screenshot::CaptureWindow {
                    id: client.id,
                    title: client.title.clone().unwrap_or_default(),
                    class: client.app_id.clone().unwrap_or_default(),
                    monitor: client.monitor.clone(),
                    x: client.x as f32,
                    y: top,
                    width: client.width as f32,
                    height: client.height as f32 + added,
                    floating: client.floating,
                    fullscreen: client.fullscreen,
                    focused: client.focused,
                    minimized: client.minimized,
                    tags: client.tags.clone(),
                }
            })
            .collect();
        screenshot::sort_capture_windows(&mut windows);
        state.set_windows(windows);
        self.screenshot = Some(ScreenshotSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale,
            configured: false,
            state,
            image,
            hover: None,
            pressed: None,
            hud_hover: None,
            hud_pressed: None,
            layout: None,
            recording_hud: false,
            last_tick_secs: 0,
            presented_logged: false,
            temp_path,
            copy_temp_path,
            toolbar_flip_from: 0.0,
            toolbar_flip_to: 0.0,
            toolbar_flip_elapsed: 1.0,
            toolbar_flip_tick: None,
        });
        self.dirty_screenshot = true;
        atomical::log_prod!("Bwliss: screenshot overlay opened");
        Ok(())
    }

    pub(super) fn destroy_screenshot_surface(&mut self) {
        if let Some(mut surface) = self.screenshot.take() {
            drop(surface.target.take());
            drop(surface.layer);
            if !surface.recording_hud {
                let _ = fs::remove_file(&surface.temp_path);
            }
            let _ = fs::remove_file(&surface.copy_temp_path);
        }
        if let Some(pending) = self.screenshot_freeze.take() {
            let _ = fs::remove_file(&pending.path);
        }
        self.dirty_screenshot = false;
    }

    pub(super) fn shot_card_timeout(&self) -> Duration {
        // (see below)
        let secs = self
            .prefs
            .extra
            .get("shotPreviewSeconds")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(6.0)
            .clamp(3.0, 30.0);
        Duration::from_secs_f64(secs)
    }

    pub(super) fn ensure_shot_card_surface(
        &mut self,
        entry: screenshot::ShotCardEntry,
    ) -> Result<(), String> {
        let timeout = self.shot_card_timeout();
        if self.shot_card.is_none() {
            let wl_surface = self.compositor_state.create_surface(&self.qh);
            self.track_fractional_surface(&wl_surface);
            let layer = self._layer_shell.create_layer_surface(
                &self.qh,
                wl_surface,
                Layer::Overlay,
                Some("bwliss-shot-card"),
                None,
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            if let Ok(region) = Region::new(&self.compositor_state) {
                layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
            let scale = self.screen_scale();
            layer
                .wl_surface()
                .set_buffer_scale(scale.round().max(1.0) as i32);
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
                .create_target(wgpu_surface, true, logical_w, logical_h, scale)
                .map_err(|err| err.to_string())?;
            let now = Instant::now();
            self.shot_card = Some(ShotCardSurface {
                layer,
                target: Some(target),
                logical_w,
                logical_h,
                scale,
                configured: false,
                entry,
                shown_at: now,
                deadline: now + timeout,
                hover_since: None,
                remaining_on_hover: None,
                hover: None,
                pressed: None,
                armed_delete: false,
                armed_at: now,
                hits: Vec::new(),
                thumb_rect: screenshot::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                },
                presented_logged: false,
            });
        } else if let Some(card) = self.shot_card.as_mut() {
            card.entry = entry;
            card.shown_at = Instant::now();
            card.deadline = Instant::now() + timeout;
            card.hover = None;
            card.pressed = None;
            card.armed_delete = false;
            card.hover_since = None;
            card.remaining_on_hover = None;
        }
        self.dirty_shot_card = true;
        Ok(())
    }

    pub(super) fn show_shot_card(&mut self, entry: screenshot::ShotCardEntry) {
        if let Err(err) = self.ensure_shot_card_surface(entry) {
            atomical::log_error!("Bwliss: could not create shot card: {err}");
        }
    }

    pub(super) fn dismiss_shot_card(&mut self) {
        self.dismiss_shot_card_inner(true);
    }

    pub(super) fn dismiss_shot_card_inner(&mut self, remove_temp: bool) {
        if let Some(mut card) = self.shot_card.take() {
            drop(card.target.take());
            drop(card.layer);
            if remove_temp && !card.entry.saved {
                let _ = fs::remove_file(&card.entry.path);
            }
        }
        self.dirty_shot_card = false;
    }

    pub(super) fn shot_card_life(&self, card: &ShotCardSurface, now: Instant) -> f32 {
        let total = self.shot_card_timeout().as_secs_f32().max(0.001);
        let remaining = match card.remaining_on_hover {
            Some(remaining) => remaining.as_secs_f32(),
            None => card.deadline.saturating_duration_since(now).as_secs_f32(),
        };
        (remaining / total).clamp(0.0, 1.0)
    }

    pub(super) fn tick_shot_card(&mut self) {
        let Some(card) = self.shot_card.as_ref() else {
            return;
        };
        let now = Instant::now();
        if card.configured {
            self.dirty_shot_card = true;
        }
        let armed_expired = card.armed_delete
            && now.saturating_duration_since(card.armed_at) >= Duration::from_secs(3);
        if armed_expired {
            if let Some(card) = self.shot_card.as_mut() {
                card.armed_delete = false;
            }
            self.dirty_shot_card = true;
            return;
        }
        if card.hover_since.is_none() && now >= card.deadline {
            self.dismiss_shot_card();
        }
    }

    pub(super) fn render_shot_card(&mut self) {
        let Some(card) = self.shot_card.as_ref() else {
            self.dirty_shot_card = false;
            return;
        };
        if !card.configured {
            return;
        }
        let now = Instant::now();
        let life = self.shot_card_life(card, now);
        let ui = screenshot::build_shot_card_ui(
            &card.entry,
            self.motion.theme(),
            &self.look,
            card.logical_w as f32,
            card.logical_h as f32,
            life,
            card.armed_delete,
            card.hover,
            card.pressed,
        );
        let hits = ui.hits.clone();
        let card_rect = ui.layout.card;
        let thumb_rect = ui.layout.thumb;
        if let Ok(region) = Region::new(&self.compositor_state) {
            let rx = card_rect.x.floor() as i32;
            let ry = card_rect.y.floor() as i32;
            let rw = (card_rect.x + card_rect.w).ceil() as i32 - rx;
            let rh = (card_rect.y + card_rect.h).ceil() as i32 - ry;
            if rw > 0 && rh > 0 {
                region.add(rx, ry, rw, rh);
            }
            if let Some(card) = self.shot_card.as_ref() {
                card.layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        }
        let elapsed = now.saturating_duration_since(card.shown_at).as_secs_f32();
        let enter_t = (elapsed / 0.3).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - enter_t).powi(3);
        let base = crate::screenshot_view::shot_card_items_scene(&ui.items);
        let scene = if enter_t < 1.0 {
            let mut frame = Scene::new([0.0; 4]);
            frame.append_transformed(&base, (0.0, (1.0 - ease) * self.look.dp(16.0)), ease);
            frame
        } else {
            base
        };
        if let Some(card) = self.shot_card.as_mut() {
            card.hits = hits;
            card.thumb_rect = thumb_rect;
        }
        let outcome = {
            let Some(card) = self.shot_card.as_mut() else {
                self.dirty_shot_card = false;
                return;
            };
            let Some(target) = card.target.as_mut() else {
                self.dirty_shot_card = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                if let Some(card) = self.shot_card.as_mut() {
                    if !card.presented_logged {
                        card.presented_logged = true;
                        atomical::log_prod!("Bwliss: shot card presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                atomical::log_error!("Bwliss: shot card render failed: {message}");
                self.dirty_shot_card = false;
            }
        }
    }

    pub(super) fn shot_card_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(card) = self.shot_card.as_ref() else {
            return;
        };
        if !card.configured {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let hit = card
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit);
        let now = Instant::now();
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let changed = self.shot_card.as_ref().is_some_and(|c| c.hover != hit);
                if changed {
                    if let Some(card) = self.shot_card.as_mut() {
                        if hit.is_some() {
                            if card.hover_since.is_none() {
                                card.remaining_on_hover =
                                    Some(card.deadline.saturating_duration_since(now));
                                card.hover_since = Some(now);
                            }
                        } else if let Some(remaining) = card.remaining_on_hover.take() {
                            card.deadline = now + remaining;
                            card.hover_since = None;
                        }
                        card.hover = hit;
                    }
                    self.dirty_shot_card = true;
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(card) = self.shot_card.as_mut() {
                    if let Some(remaining) = card.remaining_on_hover.take() {
                        card.deadline = now + remaining;
                        card.hover_since = None;
                    }
                    card.hover = None;
                    card.pressed = None;
                }
                self.dirty_shot_card = true;
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(card) = self.shot_card.as_mut() {
                    card.hover = hit;
                    card.pressed = hit;
                }
                self.dirty_shot_card = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self.shot_card.as_mut().and_then(|card| {
                    let pressed = card.pressed.take();
                    card.hover = hit;
                    pressed
                });
                self.dirty_shot_card = true;
                if pressed.is_some() && pressed == hit {
                    if let Some(hit) = hit {
                        self.activate_shot_card(hit);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn activate_shot_card(&mut self, hit: screenshot::ShotCardHit) {
        use screenshot::ShotCardHit;
        let Some(entry) = self.shot_card.as_ref().map(|card| card.entry.clone()) else {
            return;
        };
        match hit {
            ShotCardHit::Markup => {
                self.dismiss_shot_card_inner(false);
                self.open_shot_markup(&entry.path);
            }
            ShotCardHit::Copy => {
                let runner = screenshot::SystemCommandRunner;
                let _ = screenshot::CommandRunner::copy_png(&runner, &entry.path);
            }
            ShotCardHit::Pin => {
                let thumb = self
                    .shot_card
                    .as_ref()
                    .map(|card| card.thumb_rect)
                    .unwrap_or(screenshot::Rect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.0,
                        h: 0.0,
                    });
                let screen = self.primary_screen_name();
                if self
                    .pin_board
                    .add(
                        entry.path.clone(),
                        screen,
                        thumb.x,
                        thumb.y,
                        thumb.w.max(1.0),
                        thumb.h.max(1.0),
                    )
                    .is_some()
                {
                    self.persist_pin_board();
                    self.dirty_pins = true;
                }
            }
            ShotCardHit::Ocr => {
                self.dismiss_shot_card_inner(false);
                if self.open_shot_markup(&entry.path) {
                    self.ocr_screenshot();
                }
            }
            ShotCardHit::Save => {
                if entry.saved {
                    return;
                }
                match screenshot::FrozenImage::load_png(&entry.path) {
                    Ok(image) => {
                        let now_secs = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        match screenshot::save_image_to_home(&image, now_secs) {
                            Ok(path) => {
                                let _ = fs::remove_file(&entry.path);
                                if let Some(card) = self.shot_card.as_mut() {
                                    card.entry.path = path;
                                    card.entry.saved = true;
                                }
                                self.dirty_shot_card = true;
                            }
                            Err(err) => atomical::log_error!("Bwliss: shot card save failed: {err}"),
                        }
                    }
                    Err(err) => atomical::log_error!("Bwliss: shot card save failed: {err}"),
                }
            }
            ShotCardHit::Folder => {
                if let Some(dir) = entry.path.parent().map(|p| p.to_path_buf()) {
                    spawn_detached_path("xdg-open", &dir);
                }
            }
            ShotCardHit::Open => {
                spawn_detached_path("xdg-open", &entry.path);
            }
            ShotCardHit::Delete => {
                let armed = self
                    .shot_card
                    .as_ref()
                    .is_some_and(|card| card.armed_delete);
                if !armed {
                    if let Some(card) = self.shot_card.as_mut() {
                        card.armed_delete = true;
                        card.armed_at = Instant::now();
                    }
                    self.dirty_shot_card = true;
                    return;
                }
                let trashed = ProcessCommand::new("gio")
                    .args(["trash", "--", &entry.path.to_string_lossy()])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !trashed {
                    let _ = fs::remove_file(&entry.path);
                }
                self.dismiss_shot_card_inner(false);
            }
            ShotCardHit::Close => {
                self.dismiss_shot_card();
            }
        }
    }

    pub(super) fn open_shot_markup(&mut self, path: &Path) -> bool {
        let image = match screenshot::FrozenImage::load_png(path) {
            Ok(image) => image,
            Err(err) => {
                atomical::log_error!("Bwliss: markup preview failed: {err}");
                return false;
            }
        };
        match self.ensure_screenshot_surface(
            image,
            path.to_path_buf(),
            Some(screenshot::OverlayMode::Screenshot),
            true,
        ) {
            Ok(()) => true,
            Err(err) => {
                atomical::log_error!("Bwliss: markup preview failed: {err}");
                false
            }
        }
    }

    pub(super) fn launch_bounce_enabled(&self) -> bool {
        self.prefs
            .extra
            .get("launchBounce")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    pub(super) fn bounce_icon_asset(&mut self, icon: &str) -> Option<Arc<IconAsset>> {
        let icon = icon.trim();
        if icon.is_empty() {
            return None;
        }
        let path = Path::new(icon);
        if path.is_file() {
            if let Ok(bytes) = fs::read(path) {
                if let Ok(asset) = bwliss_shell::icons::decode_raster_asset(&bytes, 256) {
                    return Some(Arc::new(asset));
                }
            }
        }
        self.icons.load(icon, 256)
    }

    /// Supersampled render scale for the launch-bounce overlay:
    /// never below 2x, so the hopping icon is rasterized at twice
    /// the logical size and downsampled by the compositor instead
    /// of being upscaled from a 1x buffer (the pixelated/jaggy
    /// look during the jump). Native output scale wins when higher.
    pub(super) fn set_launch_bounce_scale(&mut self, scale: f64) {
        let effective = scale.max(2.0);
        if let Some(state) = self.launch_bounce.as_mut() {
            let (w, h) = (state.surface.logical_w, state.surface.logical_h);
            if (state.surface.scale - effective).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, state.surface.layer.wl_surface(), w, h)
            {
                return;
            }
            state.surface.scale = effective;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, state.surface.layer.wl_surface(), w, h, effective);
            let device = self.renderer.device();
            if let Some(target) = state.surface.target.as_mut() {
                target.resize(device, w, h, effective);
            }
            self.dirty_launch_bounce = true;
        }
    }

    pub(super) fn start_launch_bounce(&mut self, app_id: &str, icon: &str, name: &str) {
        if !self.launch_bounce_enabled() {
            return;
        }
        let tokens = bounce_tokens(app_id, icon, name);
        if tokens.is_empty() && icon.trim().is_empty() && name.trim().is_empty() {
            return;
        }
        self.destroy_launch_bounce();
        let asset = self.bounce_icon_asset(icon);
        let baseline_ids: Vec<u64> = self.kit_windows.iter().map(|c| c.id).collect();
        let baseline_focused = self.kit_windows.iter().find(|c| c.focused).map(|c| c.id);
        let shm_pointer = self
            .atomical_reader
            .as_ref()
            .map(|r| r.read())
            .filter(|s| s.is_compositor_alive());
        let cursor = match shm_pointer {
            Some(snap) => ((snap.pointer_x, snap.pointer_y), true),
            None => match self.last_pointer {
                Some(pos) => (pos, true),
                None => {
                    let (w, h) = self.screen_logical_size().unwrap_or((1920, 1080));
                    (((w as f32 * 0.5), (h as f32 * 0.5)), true)
                }
            },
        };
        let (cursor_pos, cursor_known) = cursor;
        let (watch_stop, watch_rx, watch_handle) = if shm_pointer.is_some() {
            (None, None, None)
        } else {
            let Some((stop, rx, handle)) = spawn_pointer_watch() else {
                return;
            };
            (Some(stop), Some(rx), Some(handle))
        };
        // Overlay surface (click-through, above everything like Lucid's).
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-launch-bounce"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Supersample from the first frame (see set_launch_bounce_scale).
        layer.wl_surface().set_buffer_scale(2);
        if let Ok(region) = Region::new(&self.compositor_state) {
            layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        layer.commit();
        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let Ok(wgpu_surface) = self.renderer.create_surface(display_handle, window_handle) else {
            if let Some(stop) = watch_stop {
                stop.store(true, Ordering::Relaxed);
            }
            if let Some(handle) = watch_handle {
                let _ = handle.join();
            }
            return;
        };
        if self
            .renderer
            .ensure_adapter_for_surface(&wgpu_surface)
            .unwrap_or(false)
        {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1920, 1080));
        let Ok(target) = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 2.0)
        else {
            if let Some(stop) = watch_stop {
                stop.store(true, Ordering::Relaxed);
            }
            if let Some(handle) = watch_handle {
                let _ = handle.join();
            }
            return;
        };
        atomical::log_prod!("Bwliss: launch bounce started: {}", name.trim());
        self.launch_bounce = Some(LaunchBounceState {
            surface: LaunchBounceSurface {
                layer,
                target: Some(target),
                logical_w,
                logical_h,
                scale: 2.0,
                configured: false,
            },
            tokens,
            name: name.trim().to_owned(),
            asset,
            started_at: Instant::now(),
            bouncing: true,
            fade_started_at: None,
            frozen_elapsed_ms: None,
            cursor: cursor_pos,
            cursor_known,
            baseline_ids,
            baseline_focused,
            watch_stop,
            watch_rx,
            watch_handle,
        });
        self.dirty_launch_bounce = true;
    }

    pub(super) fn destroy_launch_bounce(&mut self) {
        if let Some(mut state) = self.launch_bounce.take() {
            atomical::log_prod!("Bwliss: launch bounce ended");
            if let Some(stop) = state.watch_stop.as_ref() {
                stop.store(true, Ordering::Relaxed);
            }
            if let Some(handle) = state.watch_handle.take() {
                let _ = handle.join();
            }
            drop(state.surface.target.take());
            drop(state.surface.layer);
        }
        self.dirty_launch_bounce = false;
    }

    pub(super) fn tick_launch_bounce(&mut self) {
        let shm_pos = self
            .atomical_reader
            .as_ref()
            .map(|r| r.read())
            .filter(|s| s.is_compositor_alive())
            .map(|s| (s.pointer_x, s.pointer_y));
        let Some(state) = self.launch_bounce.as_mut() else {
            return;
        };
        let mut cursor = shm_pos;
        if let Some(rx) = state.watch_rx.as_ref() {
            while let Ok(pos) = rx.try_recv() {
                cursor = Some(pos);
            }
        }
        if let Some(pos) = cursor {
            state.cursor = pos;
            state.cursor_known = true;
        }
        let now = Instant::now();
        if state.bouncing {
            let held = now.saturating_duration_since(state.started_at) >= Duration::from_secs(5);
            let launched = if held {
                true
            } else {
                let tokens = state.tokens.clone();
                let baseline = state.baseline_ids.clone();
                let baseline_focused = state.baseline_focused;
                let elapsed = now.saturating_duration_since(state.started_at);
                self.kit_windows.iter().any(|client| {
                    let new_window = !baseline.contains(&client.id);
                    let matching = client
                        .app_id
                        .as_deref()
                        .is_some_and(|app_id| bounce_client_matches(&tokens, app_id));
                    // Already-open case: the matching window was the
                    // focused one at baseline and still is (re-clicking
                    // its dock icon) — the old new/focused-change test
                    // never fired and the icon hopped for the full 5s
                    // hold even though the window was already open.
                    let already_open =
                        matching && client.focused && Some(client.id) == baseline_focused;
                    let matched_launch = matching
                        && (new_window || (client.focused && Some(client.id) != baseline_focused));
                    // Token-mismatch backstop: after a grace period,
                    // any freshly focused new window ends the bounce
                    // instead of hopping until the 5s hold expires.
                    let grace_launch =
                        elapsed >= Duration::from_millis(1500) && new_window && client.focused;
                    already_open || matched_launch || grace_launch
                })
            };
            if launched {
                if let Some(state) = self.launch_bounce.as_mut() {
                    state.bouncing = false;
                    state.fade_started_at = Some(now);
                    state.frozen_elapsed_ms = Some(
                        now.saturating_duration_since(state.started_at)
                            .as_secs_f32()
                            * 1000.0,
                    );
                }
            }
        }
        let finished = self.launch_bounce.as_ref().is_some_and(|state| {
            !state.bouncing
                && state.fade_started_at.is_some_and(|fade| {
                    now.saturating_duration_since(fade) >= Duration::from_millis(200)
                })
        });
        if finished {
            self.destroy_launch_bounce();
            return;
        }
        if self
            .launch_bounce
            .as_ref()
            .is_some_and(|state| state.surface.configured)
        {
            self.dirty_launch_bounce = true;
        }
    }

    pub(super) fn render_launch_bounce(&mut self) {
        let Some(state) = self.launch_bounce.as_ref() else {
            self.dirty_launch_bounce = false;
            return;
        };
        if !state.surface.configured {
            return;
        }
        let now = Instant::now();
        let elapsed_ms = state.frozen_elapsed_ms.unwrap_or_else(|| {
            now.saturating_duration_since(state.started_at)
                .as_secs_f32()
                * 1000.0
        });
        let phase = (elapsed_ms % 500.0) / 500.0;
        let (bounce_y_raw, squeeze) = bounce_phase_shape(phase);
        let cursor_size = self
            .prefs
            .extra
            .get("cursorSize")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(24.0)
            .clamp(8.0, 96.0) as f32;
        let icon_size = (cursor_size / 1.5).round().max(12.0);
        let icon_px = self.look.dp(icon_size);
        let offset_raw = if cursor_size <= 16.0 {
            15.0
        } else if cursor_size <= 32.0 {
            23.0
        } else if cursor_size <= 48.0 {
            31.0
        } else {
            39.0
        };
        let offset = self.look.dp(offset_raw);
        let margin = offset / 4.0;
        let logical_w = state.surface.logical_w as f32;
        let logical_h = state.surface.logical_h as f32;
        let max_x = (logical_w - margin - icon_px).max(margin);
        let max_y = (logical_h - margin - icon_px).max(margin);
        let base_x = (state.cursor.0 + offset).clamp(margin, max_x);
        let base_y = (state.cursor.1 + offset).clamp(margin, max_y);
        let final_y = (base_y + self.look.dp(bounce_y_raw)).clamp(margin, max_y);

        let (alpha, fade_scale) = if state.bouncing {
            (1.0, 1.0)
        } else {
            let fade_t = state
                .fade_started_at
                .map(|fade| {
                    (now.saturating_duration_since(fade).as_secs_f32() * 1000.0 / 180.0)
                        .clamp(0.0, 1.0)
                })
                .unwrap_or(1.0);
            // Lucid Behaviors: opacity/scale ease OutCubic over fadeMs to
            // 0 / 0.78 from the frozen hop pose.
            let eased = 1.0 - (1.0 - fade_t).powi(3);
            ((1.0 - eased).max(0.0), 1.0 - 0.22 * eased)
        };

        let theme = *self.motion.theme();
        let mut scene = Scene::new([0.0; 4]);
        let draw_w = icon_px * (64.0 + squeeze) / 64.0 * fade_scale;
        let draw_h = icon_px * (64.0 - squeeze) / 64.0 * fade_scale;
        let cx = base_x + icon_px * 0.5;
        let cy = final_y + icon_px * 0.5;
        let x = cx - draw_w * 0.5;
        let y = cy - draw_h * 0.5;
        if let Some(asset) = state.asset.as_ref() {
            scene.image_rounded(
                x,
                y,
                draw_w,
                draw_h,
                icon_px * 0.25,
                Arc::clone(asset),
                alpha,
            );
            let tint_bounce = self
                .prefs
                .extra
                .get("launchBounceTint")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            if tint_bounce && self.look.dock.icon_tint_master {
                let tint = crate::render::rgb(theme.primary, 1.0);
                scene.tint_last_image(
                    tint,
                    self.look.dock.icon_tint_amount,
                    self.look.dock.icon_tint_mono,
                );
            }
        } else {
            let fill =
                crate::render::with_alpha(crate::render::rgb(theme.primary_container, 1.0), alpha);
            scene.round_rect(x, y, draw_w, draw_h, icon_px * 0.25, fill);
            let glyph = state
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_else(|| "\u{2022}".to_owned());
            let glyph_size = (icon_px * 0.52).max(8.0);
            scene.text_anchored(
                cx,
                crate::render::text_vcenter(cy, glyph_size),
                &glyph,
                glyph_size,
                700,
                crate::render::with_alpha(
                    crate::render::rgb(theme.on_primary_container, 1.0),
                    alpha,
                ),
                FontFamily::Sans,
                crate::render::TextAnchor::Center,
            );
        }
        let outcome = {
            let Some(state) = self.launch_bounce.as_mut() else {
                self.dirty_launch_bounce = false;
                return;
            };
            let Some(target) = state.surface.target.as_mut() else {
                self.dirty_launch_bounce = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_launch_bounce = true;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                atomical::log_error!("Bwliss: launch bounce render failed: {err}");
                self.dirty_launch_bounce = false;
            }
        }
    }

    pub(super) fn note_pointer_position(
        &mut self,
        kind: SurfaceKind,
        event_kind: &PointerEventKind,
        position: (f64, f64),
    ) {
        if !matches!(
            event_kind,
            PointerEventKind::Enter { .. }
                | PointerEventKind::Motion { .. }
                | PointerEventKind::Press { .. }
                | PointerEventKind::Release { .. }
        ) {
            return;
        }
        if matches!(
            kind,
            SurfaceKind::Settings | SurfaceKind::DockMenu | SurfaceKind::Other
        ) {
            return;
        }
        let (sw, sh) = self.screen_logical_size().unwrap_or((1920, 1080));
        let (x, y) = position;
        let global = match kind {
            SurfaceKind::Bar if self.look.bar.position == "bottom" => {
                (x, sh as f64 - self.bar.logical_h as f64 + y)
            }
            SurfaceKind::Dock => {
                let dock_h = self
                    .dock_surface
                    .as_ref()
                    .map(|dock| dock.logical_h)
                    .unwrap_or(80) as f64;
                (x, sh as f64 - dock_h + y)
            }
            _ => (x, y),
        };
        let _ = sw;
        self.last_pointer = Some((global.0 as f32, global.1 as f32));
    }

    pub(super) fn cancel_screenshot(&mut self) {
        let had_capture = self.screenshot.is_some() || self.screenshot_freeze.is_some();
        if self.recording.state.active() {
            self.recording.stop();
        }
        self.destroy_screenshot_surface();
        if had_capture {
            atomical::log_prod!("Bwliss: screenshot cancelled");
        }
    }

    pub(super) fn screenshot_modifiers(&self) -> screenshot::OverlayModifiers {
        screenshot::OverlayModifiers {
            shift: self.shift_pressed,
            alt: self.alt_pressed,
            ctrl: self.ctrl_pressed,
            space: self.space_pressed,
        }
    }

    pub(super) fn handle_screenshot_action(&mut self, action: screenshot::OverlayAction) {
        use screenshot::OverlayAction;
        let look = self.look.clone();
        let primary = {
            let Some(surface) = self.screenshot.as_mut() else {
                return;
            };
            if matches!(action, OverlayAction::Confirm) {
                if surface.state.mode == screenshot::OverlayMode::Record {
                    self.start_screenshot_recording();
                    return;
                }
                Some(screenshot::ToolbarAction::Save)
            } else {
                surface.state.handle_action(action, &look)
            }
        };
        match action {
            OverlayAction::Pin => {
                self.pin_screenshot();
                return;
            }
            OverlayAction::ReadText => {
                self.ocr_screenshot();
                return;
            }
            OverlayAction::Settings => {
                self.destroy_screenshot_surface();
                self.open_settings(Some("capture"));
                return;
            }
            _ => {}
        }
        if let Some(action) = primary {
            self.activate_screenshot_action(action);
        }
        self.dirty_screenshot = true;
    }

    pub(super) fn start_screenshot_recording(&mut self) {
        let Some(surface) = self.screenshot.as_mut() else {
            return;
        };
        if self.recording.state.active() {
            return;
        }
        let options = screenshot::recording_options_from_state(
            &surface.state,
            None,
            Some(&self.screenshot_settings),
        );
        if !self.recording.arm(options) {
            surface.state.notify_error("Could not arm the recorder");
            self.dirty_screenshot = true;
            return;
        }
        let countdown = self.recording.countdown;
        surface.recording_hud = true;
        surface.last_tick_secs = unix_now_secs().max(0) as u64;
        surface.state.recording_active = true;
        let _ = countdown;
        self.dirty_screenshot = true;
    }

    pub(super) fn recording_folder(&self) -> PathBuf {
        let home = std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        self.screenshot_settings.record_folder_for(&home)
    }

    pub(super) fn tick_recording(&mut self) {
        let now_secs = unix_now_secs().max(0) as u64;
        let Some(surface) = self.screenshot.as_mut() else {
            return;
        };
        if !surface.recording_hud {
            if let Some(remaining) = surface.state.countdown_remaining {
                if now_secs > surface.last_tick_secs {
                    surface.last_tick_secs = now_secs;
                    let _ = remaining;
                    let _ = surface.state.tick_countdown();
                    if surface.state.timer_fired {
                        if surface.state.mode == screenshot::OverlayMode::Record {
                            self.start_screenshot_recording();
                        } else {
                            self.save_screenshot();
                        }
                    }
                    self.dirty_screenshot = true;
                }
            }
            return;
        }
        let _ = surface;
        if self.recording.state == screenshot::RecorderState::Countdown
            && now_secs
                > self
                    .screenshot
                    .as_ref()
                    .map_or(now_secs, |s| s.last_tick_secs)
        {
            if let Some(surface) = self.screenshot.as_mut() {
                surface.last_tick_secs = now_secs;
            }
            if self.recording.tick_countdown() {
                let folder = self.recording_folder();
                let origin = (0.0, 0.0);
                match self.recording.start(&folder, now_secs as i64, origin, None) {
                    Ok(path) => {
                        atomical::log_prod!("Bwliss: recording started: {}", path.display());
                        if let Some(surface) = self.screenshot.as_mut() {
                            if let Some(target) = surface.target.as_mut() {
                                self.renderer.clear_backdrop(target);
                            }
                            surface.recording_hud = true;
                        }
                    }
                    Err(err) => {
                        atomical::log_error!("Bwliss: recording failed: {err}");
                        self.destroy_screenshot_surface();
                    }
                }
            }
        }
        if self.recording.state.active() {
            self.recording.update_clock(Instant::now());
            if self.recording.poll() {
                self.dirty_screenshot = true;
            }
            if let Some(err) = self.recording.take_error() {
                atomical::log_prod!("Bwliss: recording: {err}");
            }
            if matches!(
                self.recording.state,
                screenshot::RecorderState::Recording
                    | screenshot::RecorderState::Paused
                    | screenshot::RecorderState::Saving
                    | screenshot::RecorderState::Countdown
            ) {
                if self
                    .screenshot
                    .as_ref()
                    .is_some_and(|surface| surface.last_tick_secs != now_secs)
                {
                    if let Some(surface) = self.screenshot.as_mut() {
                        surface.last_tick_secs = now_secs;
                    }
                    self.dirty_screenshot = true;
                }
            }
            if self.recording.state == screenshot::RecorderState::Idle
                && self.recording.child_pid().is_none()
            {
                if let Some(surface) = self.screenshot.as_ref() {
                    if surface.recording_hud {
                        if let Some(path) = self.recording.file.as_ref() {
                            atomical::log_prod!("Bwliss: recording saved: {}", path.display());
                        }
                        self.destroy_screenshot_surface();
                    }
                }
            }
        }
    }

    pub(super) fn pin_screenshot(&mut self) {
        let Some(surface) = self.screenshot.as_ref() else {
            return;
        };
        let crop = match screenshot::crop_selection(&surface.image, &surface.state) {
            Ok(crop) => crop,
            Err(err) => {
                self.log_screenshot_error(format!("pin failed: {err}"));
                return;
            }
        };
        let dir = match pin_image_dir() {
            Some(dir) => dir,
            None => return,
        };
        if let Err(err) = fs::create_dir_all(&dir) {
            self.log_screenshot_error(format!("pin folder failed: {err}"));
            return;
        }
        let serial = self.pin_board.serial + 1;
        let path = dir.join(format!(
            "pin-{}-{:x}-{serial}.png",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        ));
        if let Err(err) = crop.write_png(&path) {
            self.log_screenshot_error(format!("pin save failed: {err}"));
            return;
        }
        let rect = if surface.state.has_selection() {
            surface.state.selection
        } else {
            screenshot::Selection {
                x: 0.0,
                y: 0.0,
                w: surface.state.viewport_width,
                h: surface.state.viewport_height,
            }
        };
        let screen = self.primary_screen_name();
        if self
            .pin_board
            .add(
                path,
                screen,
                rect.x,
                rect.y,
                rect.w.max(1.0),
                rect.h.max(1.0),
            )
            .is_some()
        {
            self.persist_pin_board();
            self.dirty_pins = true;
            self.destroy_screenshot_surface();
            atomical::log_prod!("Bwliss: screenshot pinned");
        }
    }

    pub(super) fn persist_pin_board(&mut self) {
        if let Some(path) = self.pin_state_path.clone() {
            if let Err(err) = self.pin_board.save(&path) {
                if self.pin_error.as_deref() != Some(err.to_string().as_str()) {
                    self.pin_error = Some(err.to_string());
                    atomical::log_error!("Bwliss: pin board save failed: {err}");
                }
            }
        }
    }

    pub(super) fn ocr_screenshot(&mut self) {
        let Some(surface) = self.screenshot.as_mut() else {
            return;
        };
        if self.ocr_rx.is_some() {
            return;
        }
        let rect = surface.state.capture_pixels();
        let crop = match surface.image.crop(rect.x, rect.y, rect.w, rect.h) {
            Ok(crop) => crop,
            Err(_) => {
                surface.state.notify_error("Could not read the text");
                self.dirty_screenshot = true;
                return;
            }
        };
        let lang = self.screenshot_settings.shot_ocr_lang.clone();
        let (tx, rx) = mpsc::channel();
        surface
            .state
            .set_toast("Reading text…", "document_scanner", false);
        self.dirty_screenshot = true;
        if atomical::spawn_named("bwliss-ocr".to_owned(), move || {
                let result = screenshot::extract_text(&crop, &lang);
                if result.is_ok() {
                    let _ = screenshot::copy_ocr_result(&result);
                }
                let _ = tx.send(result);
            })
            .is_ok()
        {
            self.ocr_rx = Some(rx);
        } else {
            surface.state.notify_error("Could not read the text");
            self.dirty_screenshot = true;
        }
    }

    pub(super) fn poll_ocr_result(&mut self, dt: f32) {
        if let Some(surface) = self.screenshot.as_mut() {
            if surface.state.advance_toast(dt) {
                self.dirty_screenshot = true;
            }
        }
        let Some(rx) = self.ocr_rx.as_ref() else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => {
                self.ocr_rx = None;
                result
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.ocr_rx = None;
                return;
            }
        };
        let Some(surface) = self.screenshot.as_mut() else {
            return;
        };
        match result.status {
            screenshot::OcrStatus::Ok => {
                surface.state.notify_copied_text(&result.text);
                atomical::log_prod!("Bwliss: OCR copied text");
            }
            screenshot::OcrStatus::NoTool => {
                surface.state.notify_error("OCR needs tesseract installed");
            }
            screenshot::OcrStatus::Empty => {
                surface.state.notify_error("No text found in the selection");
            }
            screenshot::OcrStatus::Fail => {
                surface.state.notify_error("Could not read the text");
            }
        }
        self.dirty_screenshot = true;
    }

    pub(super) fn ensure_pin_surface(&mut self) -> Result<(), String> {
        if self.pin_surface.is_some() {
            return Ok(());
        }
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty pin input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-pins"),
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
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1280, 800));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        self.pin_surface = Some(PinSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            input_rects: Vec::new(),
            presented_logged: false,
        });
        Ok(())
    }

    pub(super) fn destroy_pin_surface(&mut self) {
        if let Some(mut surface) = self.pin_surface.take() {
            drop(surface.target.take());
            drop(surface.layer);
        }
    }

    pub(super) fn poll_pins(&mut self) {
        if self.pin_board.is_empty() {
            if self.pin_surface.is_some() {
                self.destroy_pin_surface();
            }
            self.dirty_pins = false;
            return;
        }
        if self.pin_surface.is_none() {
            if let Err(err) = self.ensure_pin_surface() {
                atomical::log_error!("Bwliss: could not create pin overlay: {err}");
                return;
            }
        }
        let rects: Vec<[i32; 4]> = self
            .pin_board
            .pins_on_screen(&self.primary_screen_name())
            .into_iter()
            .filter_map(|pin| {
                let rect = pin.rect();
                let x = rect.x.floor() as i32;
                let y = rect.y.floor() as i32;
                let w = rect.w.ceil().max(1.0) as i32;
                let h = rect.h.ceil().max(1.0) as i32;
                (w > 0 && h > 0).then_some([x, y, w, h])
            })
            .collect();
        if self
            .pin_surface
            .as_ref()
            .is_some_and(|surface| surface.input_rects != rects)
        {
            if let Ok(region) = Region::new(&self.compositor_state) {
                for [x, y, w, h] in &rects {
                    region.add(*x, *y, *w, *h);
                }
                if let Some(surface) = self.pin_surface.as_mut() {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                    surface.input_rects = rects;
                }
            }
        }
        if self
            .pin_surface
            .as_ref()
            .is_some_and(|surface| surface.configured)
            && self.dirty_pins
        {
            self.render_pins();
        }
    }

    pub(super) fn render_pins(&mut self) {
        let screen = self.primary_screen_name();
        let items = screenshot::build_pin_board_scene(
            &self.pin_board,
            &screen,
            self.motion.theme(),
            &self.look,
        );
        let mut scene = shot_items_scene(&items);
        for pin in self.pin_board.pins_on_screen(&screen) {
            if let Some(asset) = self.icons.load(&pin.file.to_string_lossy(), 512) {
                let rect = pin.rect();
                scene.image_rounded(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    self.look.rad(12.0).max(4.0),
                    asset,
                    pin.opacity,
                );
            }
        }
        let outcome = self.pin_surface.as_mut().and_then(|surface| {
            surface
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, &scene))
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_pins = false;
                if let Some(surface) = self.pin_surface.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        atomical::log_prod!("Bwliss: pin overlay presented");
                    }
                }
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                atomical::log_error!("Bwliss: pin overlay render failed: {err}");
                self.dirty_pins = false;
            }
        }
    }

    pub(super) fn pin_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        let screen = self.primary_screen_name();
        match kind {
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => {
                if let Some(id) = self.pin_board.pin_at(&screen, x, y) {
                    self.pin_drag = Some((id, (x, y)));
                }
            }
            PointerEventKind::Press {
                button: BTN_RIGHT, ..
            } => {
                if let Some(id) = self.pin_board.pin_at(&screen, x, y) {
                    self.pin_board.remove(id);
                    self.persist_pin_board();
                    self.dirty_pins = true;
                }
            }
            PointerEventKind::Motion { .. } => {
                if let Some((id, last)) = self.pin_drag {
                    let (dx, dy) = (x - last.0, y - last.1);
                    if self.pin_board.move_by(id, dx, dy) {
                        self.pin_drag = Some((id, (x, y)));
                        self.dirty_pins = true;
                    }
                }
            }
            PointerEventKind::Release { .. } => {
                if self.pin_drag.take().is_some() {
                    self.persist_pin_board();
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.pin_drag.take().is_some() {
                    self.persist_pin_board();
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                if let Some(id) = self.pin_board.pin_at(&screen, x, y) {
                    let steps = glint::scroll::axis_notches(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                    );
                    let changed = if self.ctrl_pressed {
                        self.pin_board.adjust_opacity(id, steps * 0.1)
                    } else {
                        let factor: f32 = if steps > 0.0 { 1.1 } else { 1.0 / 1.1 };
                        self.pin_board
                            .zoom_at(id, factor.powf(steps.abs()), 0.0, 0.0)
                    };
                    if changed {
                        self.dirty_pins = true;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn activate_screenshot_action(&mut self, action: screenshot::ToolbarAction) {
        match action {
            screenshot::ToolbarAction::Save => self.save_screenshot(),
            screenshot::ToolbarAction::Copy => self.copy_screenshot(),
            screenshot::ToolbarAction::Cancel => self.cancel_screenshot(),
        }
    }

    pub(super) fn screenshot_key(&mut self, event: &KeyEvent) {
        if event.keysym == Keysym::space {
            self.space_pressed = true;
        }
        let key = match event.keysym {
            Keysym::Escape => screenshot::OverlayKey::Escape,
            Keysym::Return | Keysym::KP_Enter => screenshot::OverlayKey::Enter,
            Keysym::Tab => screenshot::OverlayKey::Tab,
            Keysym::BackSpace => screenshot::OverlayKey::Backspace,
            Keysym::Delete => screenshot::OverlayKey::Delete,
            Keysym::space => screenshot::OverlayKey::Space,
            Keysym::Left => screenshot::OverlayKey::Left,
            Keysym::Right => screenshot::OverlayKey::Right,
            Keysym::Up => screenshot::OverlayKey::Up,
            Keysym::Down => screenshot::OverlayKey::Down,
            _ => {
                if let Some(text) = event.utf8.as_deref() {
                    if text.chars().count() == 1 {
                        screenshot::OverlayKey::Char(text.chars().next().unwrap_or(' '))
                    } else {
                        return;
                    }
                } else {
                    return;
                }
            }
        };
        let mods = self.screenshot_modifiers();
        let action = self.screenshot.as_mut().and_then(|surface| {
            if surface.recording_hud {
                if key == screenshot::OverlayKey::Escape {
                    let _ = screenshot::apply_recording_action(
                        &mut self.recording,
                        screenshot::RecordingAction::Stop,
                    );
                    self.dirty_screenshot = true;
                }
                return None;
            }
            surface.state.handle_key_with_modifiers(key, mods)
        });
        if let Some(action) = action {
            self.activate_screenshot_action(action);
        } else {
            self.dirty_screenshot = true;
        }
    }

    pub(super) fn save_screenshot(&mut self) {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        let result = {
            let Some(surface) = self.screenshot.as_ref() else {
                return;
            };
            screenshot::save_selection_to_home(&surface.image, &surface.state, now_secs)
        };
        match result {
            Ok(path) => {
                self.screenshot_error = None;
                atomical::log_prod!("Bwliss: screenshot saved: {}", path.display());
                let entry = screenshot::FrozenImage::load_png(&path).ok().map(|image| {
                    screenshot::ShotCardEntry {
                        path: path.clone(),
                        saved: true,
                        width: image.width,
                        height: image.height,
                        bytes: fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                    }
                });
                self.destroy_screenshot_surface();
                if let Some(entry) = entry {
                    self.show_shot_card(entry);
                }
            }
            Err(err) => self.log_screenshot_error(format!("save failed: {err}")),
        }
    }

    pub(super) fn copy_screenshot(&mut self) {
        let (result, scratch) = {
            let Some(surface) = self.screenshot.as_ref() else {
                return;
            };
            let result = screenshot::copy_selection(
                &surface.image,
                &surface.state,
                &screenshot::SystemCommandRunner,
                &surface.copy_temp_path,
            );
            (result, surface.copy_temp_path.clone())
        };
        match result {
            Ok(true) => {
                self.screenshot_error = None;
                atomical::log_prod!("Bwliss: screenshot copied");
                let kept = scratch.with_file_name(format!(
                    "shot-card-{}-{}.png",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                ));
                let kept_path = if fs::rename(&scratch, &kept).is_ok() {
                    kept
                } else {
                    scratch.clone()
                };
                let entry = screenshot::FrozenImage::load_png(&kept_path)
                    .ok()
                    .map(|image| screenshot::ShotCardEntry {
                        path: kept_path.clone(),
                        saved: false,
                        width: image.width,
                        height: image.height,
                        bytes: fs::metadata(&kept_path).map(|m| m.len()).unwrap_or(0),
                    });
                self.destroy_screenshot_surface();
                if let Some(entry) = entry {
                    self.show_shot_card(entry);
                }
            }
            Ok(false) => {
                let _ = fs::remove_file(&scratch);
                self.log_screenshot_error(
                    "clipboard copy failed: wl-copy unavailable or failed".to_owned(),
                );
            }
            Err(err) => {
                let _ = fs::remove_file(&scratch);
                self.log_screenshot_error(format!("copy failed: {err}"));
            }
        }
    }

    pub(super) fn screenshot_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        let mods = self.screenshot_modifiers();
        let recording_hud = {
            let Some(surface) = self.screenshot.as_ref() else {
                return;
            };
            if !surface.configured {
                return;
            }
            surface.recording_hud
        };
        if recording_hud {
            let hud_hit = {
                let Some(surface) = self.screenshot.as_ref() else {
                    return;
                };
                let layout = screenshot::compute_recording_hud_layout(
                    &self.recording,
                    surface.state.viewport_width,
                    surface.state.viewport_height,
                    &self.look,
                    0.0,
                );
                layout.hit(x, y)
            };
            match kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(surface) = self.screenshot.as_mut() {
                        if surface.hud_hover != hud_hit {
                            surface.hud_hover = hud_hit;
                            self.dirty_screenshot = true;
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(surface) = self.screenshot.as_mut() {
                        let changed = surface.hud_hover.take().is_some()
                            | surface.hud_pressed.take().is_some();
                        if changed {
                            self.dirty_screenshot = true;
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                    if let Some(surface) = self.screenshot.as_mut() {
                        surface.hud_pressed = hud_hit;
                        surface.hud_hover = hud_hit;
                        self.dirty_screenshot = true;
                    }
                }
                PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                    let pressed = self
                        .screenshot
                        .as_mut()
                        .and_then(|surface| surface.hud_pressed.take());
                    if let Some(action) = pressed.filter(|pressed| Some(*pressed) == hud_hit) {
                        let changed =
                            screenshot::apply_recording_action(&mut self.recording, action);
                        if changed {
                            if matches!(action, screenshot::RecordingAction::Hide) {
                                self.destroy_screenshot_surface();
                            } else {
                                self.dirty_screenshot = true;
                            }
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let layout = {
            let Some(surface) = self.screenshot.as_ref() else {
                return;
            };
            match surface.layout.clone() {
                Some(layout) => layout,
                None => screenshot::compute_layout(&surface.state, &self.look),
            }
        };
        let hit = layout.hit_full(x, y);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(surface) = self.screenshot.as_mut() {
                    surface.hover = hit;
                    if surface.pressed.is_none() {
                        let image = surface.image.clone();
                        surface.state.pointer_move_with_modifiers(x, y, mods);
                        surface.state.update_sample(&image);
                    }
                }
                self.dirty_screenshot = true;
            }
            PointerEventKind::Leave { .. } => {
                if let Some(surface) = self.screenshot.as_mut() {
                    surface.state.pointer_leave();
                    surface.hover = None;
                    surface.pressed = None;
                }
                self.dirty_screenshot = true;
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(surface) = self.screenshot.as_mut() {
                    surface.hover = hit.clone();
                    if hit.is_some() {
                        surface.pressed = hit;
                    } else {
                        surface.pressed = None;
                        surface
                            .state
                            .stage_press_with_modifiers(x, y, mods, &self.look);
                    }
                }
                self.dirty_screenshot = true;
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self
                    .screenshot
                    .as_mut()
                    .and_then(|surface| surface.pressed.take());
                if let Some(pressed) = pressed {
                    if let Some(surface) = self.screenshot.as_mut() {
                        surface.hover = hit.clone();
                    }
                    self.dirty_screenshot = true;
                    if hit == Some(pressed) {
                        match pressed {
                            screenshot::OverlayHit::Primary(action) => {
                                self.activate_screenshot_action(action);
                            }
                            screenshot::OverlayHit::Action(action) => {
                                self.handle_screenshot_action(action);
                            }
                        }
                    }
                } else {
                    let mut close_colour_overlay = false;
                    let mut picked_colour: Option<[u8; 3]> = None;
                    let colour_or_text = {
                        let Some(surface) = self.screenshot.as_mut() else {
                            return;
                        };
                        if surface.state.mode == screenshot::OverlayMode::Colour {
                            let image = surface.image.clone();
                            let picked = surface.state.pick_colour_at(&image, x, y, mods.shift);
                            if let Some(sample) = picked {
                                picked_colour = Some(sample.rgb);
                                // Always dismiss the colour picker overlay on click when
                                // not holding Shift to accumulate a palette (or always when
                                // picking into a colour editor).
                                close_colour_overlay =
                                    !mods.shift || self.pending_colour_pick.is_some();
                            } else {
                                surface.state.notify_error("No colour under the pointer");
                            }
                        } else {
                            surface.state.pointer_up_with_modifiers(x, y, mods);
                        }
                        surface.state.mode == screenshot::OverlayMode::Text
                            && surface.state.has_selection()
                            && surface.state.phase == screenshot::OverlayPhase::Selected
                    };
                    if let Some(rgb) = picked_colour {
                        if let Some(target) = self.pending_colour_pick.take() {
                            self.apply_picked_colour(rgb, target);
                        }
                    }
                    if close_colour_overlay {
                        self.destroy_screenshot_surface();
                        return;
                    }
                    if colour_or_text {
                        self.ocr_screenshot();
                    }
                    self.dirty_screenshot = true;
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                let delta = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                if let Some(surface) = self.screenshot.as_mut() {
                    if surface.state.phase == screenshot::OverlayPhase::Selected {
                        let (dx, dy) = if self.shift_pressed {
                            (delta * 10.0, 0.0)
                        } else {
                            (0.0, delta * 10.0)
                        };
                        let _ = surface.state.nudge_selection(dx, dy, false);
                    }
                }
                self.dirty_screenshot = true;
            }
            _ => {}
        }
    }

    pub(super) fn tick_screenshot_icon_fills(&mut self, dt: f32) {
        let look = self.look.clone();
        let reduced = self.motion.reduced;
        let changed = self.screenshot.as_mut().is_some_and(|surface| {
            !surface.recording_hud && surface.state.advance_icon_fills(dt, &look, reduced)
        });
        if changed {
            self.dirty_screenshot = true;
        }
    }

    pub(super) fn render_screenshot(&mut self) {
        let (configured, recording_hud) = match self.screenshot.as_ref() {
            Some(surface) => (surface.configured, surface.recording_hud),
            None => {
                self.dirty_screenshot = false;
                return;
            }
        };
        if !configured {
            return;
        }
        if recording_hud {
            let items = {
                let Some(surface) = self.screenshot.as_ref() else {
                    self.dirty_screenshot = false;
                    return;
                };
                screenshot::build_recording_hud_scene(
                    &self.recording,
                    surface.state.viewport_width,
                    surface.state.viewport_height,
                    self.motion.theme(),
                    &self.look,
                    0.0,
                )
                .items
            };
            let scene = shot_items_scene(&items);
            let outcome = self.screenshot.as_mut().and_then(|surface| {
                surface
                    .target
                    .as_mut()
                    .map(|target| self.renderer.render(target, &scene))
            });
            match outcome {
                Some(Ok(RenderOutcome::Presented)) => {
                    self.dirty_screenshot = self.recording.state.active();
                    self.screenshot_error = None;
                }
                Some(Ok(RenderOutcome::Deferred)) | None => {}
                Some(Err(err)) => {
                    let message = err.to_string();
                    self.log_screenshot_error(format!("recording HUD render failed: {message}"));
                    self.dirty_screenshot = false;
                }
            }
            return;
        }
        let toolbar_animating;
        let (scene, placement, overlay_layout) = {
            let Some(surface) = self.screenshot.as_mut() else {
                self.dirty_screenshot = false;
                return;
            };
            // Swift cubic ease-out flip (180ms, zero overshoot) when the
            // toolbar moves between bottom and top to dodge the selection.
            let vh = surface.state.viewport_height.max(1.0);
            let bar_h = self.look.dp(52.0);
            let dock_band = if self.look.dock.enabled {
                self.look.dp(self.look.dock.icon_size)
                    + self.look.dp(20.0)
                    + self.look.dock_bottom_margin_px()
            } else if self.look.bar.enabled && self.look.bar.position == "bottom" {
                self.look.bar_top_margin_px() + self.look.dp(self.look.bar.height)
            } else {
                0.0
            };
            let low_y = vh - dock_band - self.look.dp(40.0) - bar_h;
            let high_y = self.look.dp(24.0);
            let has_sel = surface.state.phase != screenshot::OverlayPhase::Select
                && surface.state.has_selection();
            let reaches_low = surface.state.selection_bottom() > low_y - self.look.dp(16.0);
            let clear_high = surface.state.selection.y > high_y + bar_h + self.look.dp(16.0);
            let target = if has_sel && reaches_low && clear_high {
                1.0
            } else {
                0.0
            };
            const FLIP_DUR: f32 = 0.18;
            let now = Instant::now();
            let dt = surface
                .toolbar_flip_tick
                .replace(now)
                .map_or(0.0, |prev| now.saturating_duration_since(prev).as_secs_f32())
                .clamp(0.0, 0.05);
            if (surface.toolbar_flip_to - target).abs() > 0.001 {
                let p = (surface.toolbar_flip_elapsed / FLIP_DUR).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - p).powi(3);
                let current = surface.toolbar_flip_from
                    + (surface.toolbar_flip_to - surface.toolbar_flip_from) * eased;
                surface.toolbar_flip_from = current;
                surface.toolbar_flip_to = target;
                surface.toolbar_flip_elapsed = 0.0;
            } else if surface.toolbar_flip_elapsed < FLIP_DUR {
                surface.toolbar_flip_elapsed = (surface.toolbar_flip_elapsed + dt).min(FLIP_DUR);
            }
            let p = (surface.toolbar_flip_elapsed / FLIP_DUR).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - p).powi(3);
            let flip_val = surface.toolbar_flip_from
                + (surface.toolbar_flip_to - surface.toolbar_flip_from) * eased;
            surface.state.toolbar_high_t = Some(flip_val);
            toolbar_animating = p < 1.0;

            let overlay = screenshot::build_overlay_scene_with_image_and_hover(
                &surface.state,
                &surface.image,
                self.motion.theme(),
                &self.look,
                surface.hover,
                surface.pressed,
            );
            let overlay_layout = overlay.layout.clone();
            let (scene, placement) = screenshot_overlay_scene(&overlay, &surface.state);
            (scene, placement, overlay_layout)
        };
        let outcome = {
            let Some(surface) = self.screenshot.as_mut() else {
                self.dirty_screenshot = false;
                return;
            };
            surface.layout = Some(overlay_layout);
            let Some(target) = surface.target.as_mut() else {
                self.dirty_screenshot = false;
                return;
            };
            // The frozen frame is drawn from the target's full-resolution
            // backdrop texture (full-screen, or centred in the markup
            // preview), never through the icon atlas.
            self.renderer
                .set_backdrop_placement(target, Some((placement.rect, placement.radius)));
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_screenshot = toolbar_animating;
                self.screenshot_error = None;
                if let Some(surface) = self.screenshot.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        atomical::log_prod!("Bwliss: screenshot overlay presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                self.log_screenshot_error(format!("render failed: {message}"));
                self.dirty_screenshot = false;
            }
        }
    }

    pub(super) fn set_pins_scale(&mut self, scale: f64) {
        if let Some(surface) = self.pin_surface.as_mut() {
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
            self.dirty_pins = true;
        }
    }

    pub(super) fn set_screenshot_scale(&mut self, scale: f64) {
        if let Some(surface) = self.screenshot.as_mut() {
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
            self.dirty_screenshot = true;
        }
    }
}
