// SPDX-License-Identifier: MPL-2.0
//! Launcher window, search model, actions and input handling.

use super::*;
use bwliss_shell::launcher::MAX_QUERY_CHARS;

/// Decoded wallpaper thumbnails for the immersive picker, filled by
/// background threads so opening the picker never blocks the UI thread on
/// image decode. `WALL_THUMB_GEN` bumps as decodes land; the poll loop
/// repaints when it moves.
static WALL_THUMBS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, Option<Arc<IconAsset>>>>,
> = std::sync::OnceLock::new();
static WALL_THUMB_PENDING: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<PathBuf>>,
> = std::sync::OnceLock::new();
static WALL_THUMB_GEN: AtomicU64 = AtomicU64::new(0);
static WALL_THUMB_SEEN: AtomicU64 = AtomicU64::new(0);

fn wallpaper_thumb_cached(path: &Path) -> Option<Arc<IconAsset>> {
    let cache = WALL_THUMBS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    cache
        .lock()
        .ok()
        .and_then(|map| map.get(path).cloned())
        .flatten()
}

fn request_wallpaper_thumbs(paths: &[PathBuf]) {
    let pending =
        WALL_THUMB_PENDING.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    let cache = WALL_THUMBS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    for path in paths {
        let should_spawn = {
            let cached = cache.lock().is_ok_and(|map| map.contains_key(path));
            // Bound concurrent decodes; the model rebuild each frame (the
            // poll loop repaints as decodes land) refills the queue.
            !cached
                && pending
                    .lock()
                    .is_ok_and(|mut set| set.len() < 8 && set.insert(path.clone()))
        };
        if !should_spawn {
            continue;
        }
        let path = path.clone();
        let cleanup_path = path.clone();
        let key = format!("wall-thumb:{}", path.display());
        let accepted = atomical::global_pool().submit_coalesced(key, false, move || {
            let asset = bwliss_shell::wallpaper::decode_wallpaper_thumbnail(&path);
            if let Ok(mut map) = cache.lock() {
                map.insert(path.clone(), asset);
            }
            if let Ok(mut set) = pending.lock() {
                set.remove(&path);
            }
            WALL_THUMB_GEN.fetch_add(1, Ordering::SeqCst);
        });
        if !accepted {
            if let Ok(mut set) = pending.lock() {
                set.remove(&cleanup_path);
            }
        }
    }
}

impl App {
    pub(super) fn launcher_is_visible(&self) -> bool {
        self.launcher
            .as_ref()
            .is_some_and(|launcher| launcher.configured)
    }

    pub(super) fn open_launcher(&mut self) {
        self.close_control_centre();
        self.close_media_dialog();
        self.close_emoji_picker();
        self.destroy_screenshot_surface();
        self.launcher_state.reset_query();
        match LauncherUsage::load_default() {
            Ok(usage) => self.launcher_state.set_usage(usage),
            Err(err) => atomical::log_prod!("Bwliss: launcher usage unreadable, using defaults: {err}"),
        }
        self.launcher_state.set_environment(
            self.wallpaper_snapshot.current.clone(),
            self.wallpaper_snapshot.theme.clone(),
        );
        self.launcher_state
            .apply_preferences(&self.look, &self.prefs);
        self.launcher_state.set_kit_windows(&self.kit_windows);
        self.launcher_state.set_armed_power(None);
        self.launcher_power_armed_until = None;
        self.launcher_seen_mode = LauncherMode::Apps;
        self.launcher_state.begin_refresh();
        self.spawn_app_discovery();
        self.spawn_launcher_wallpapers();
        self.spawn_launcher_clipboard();
        if self.launcher.is_none() {
            if let Err(err) = self.create_launcher_surface() {
                atomical::log_error!("Bwliss: could not create launcher: {err}");
                self.launcher_state.apply_error(err);
                return;
            }
        }
        if let Some(launcher) = self.launcher.as_mut() {
            launcher.hover = None;
            launcher.pressed = None;
            launcher.pointer_pos = None;
            launcher.closing = false;
        }
        self.launcher_text_drag = false;
        self.launcher_picker_drag = None;
        self.launcher_last_click = None;
        self.launcher_reset_caret_blink();
        self.motion.start_open_launcher(&self.look);
        self.dirty_launcher = true;
        self.dirty_dock = true;
        atomical::log_prod!("Bwliss: launcher opened");
        if let (Some(activation), Some(launcher)) =
            (self.activation.as_ref(), self.launcher.as_ref())
        {
            activation.request_token(
                &self.qh,
                RequestData {
                    app_id: Some("net.buwryy.Bwliss".to_owned()),
                    seat_and_serial: None,
                    surface: Some(launcher.layer.wl_surface().clone()),
                    udata: (),
                },
            );
        }
    }

    pub(super) fn close_launcher(&mut self) {
        let animated = self.launcher.as_ref().is_some_and(|launcher| {
            launcher.configured && launcher.dock_origin.is_some() && !launcher.closing
        }) && self.motion.launcher.snapshot().morph > 0.0;
        if animated {
            if let Some(launcher) = self.launcher.as_mut() {
                launcher.closing = true;
                launcher.hover = None;
                launcher.pressed = None;
            }
            self.launcher_text_drag = false;
            self.motion.start_close_launcher();
            self.launcher_focus = false;
            self.launcher_state.set_armed_power(None);
            self.launcher_power_armed_until = None;
            self.dirty_launcher = true;
            atomical::log_prod!("Bwliss: launcher closing");
            return;
        }
        self.destroy_launcher_surface();
    }

    pub(super) fn destroy_launcher_surface(&mut self) {
        if let Some(mut launcher) = self.launcher.take() {
            drop(launcher.target.take());
            drop(launcher.layer);
            atomical::log_prod!("Bwliss: launcher closed");
            self.dirty_dock = true;
        }
        self.motion.reset_launcher();
        self.launcher_focus = false;
        self.launcher_apps = None;
        self.launcher_wallpapers_rx = None;
        self.launcher_clipboard_rx = None;
        self.launcher_emoji_rx = None;
        self.launcher_seen_mode = LauncherMode::Apps;
        self.launcher_power_armed_until = None;
        self.launcher_state.set_armed_power(None);
        self.dirty_launcher = false;
    }

    pub(super) fn spawn_launcher_wallpapers(&mut self) {
        if self.launcher_wallpapers_rx.is_some() {
            return;
        }
        let folder = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&self.look.wallpaper_folder)
            .trim()
            .to_owned();
        self.launcher_wallpapers_rx = Some(atomical::io_pool().submit_result(move || {
            if folder.is_empty() {
                wallpaper::default_candidates()
            } else {
                let path = Path::new(&folder);
                if path.is_absolute() {
                    wallpaper::list_wallpapers_in(path)
                } else {
                    Vec::new()
                }
            }
        }));
    }

    pub(super) fn spawn_launcher_clipboard(&mut self) {
        // Startup prefetch may already be loading the history; don't
        // duplicate the cliphist decode thread while it's in flight.
        if self.launcher_clipboard_rx.is_some() {
            return;
        }
        self.launcher_clipboard_last_poll = Instant::now();
        self.launcher_clipboard_rx =
            Some(atomical::io_pool().submit_result(load_clipboard_default));
    }

    pub(super) fn spawn_launcher_emoji(&mut self) {
        self.launcher_emoji_rx = Some(atomical::io_pool().submit_result(load_emoji_default));
    }

    pub(super) fn poll_launcher_extras(&mut self) {
        let gen = WALL_THUMB_GEN.load(Ordering::SeqCst);
        if gen > WALL_THUMB_SEEN.load(Ordering::SeqCst) {
            WALL_THUMB_SEEN.store(gen, Ordering::SeqCst);
            if self.launcher_is_visible() {
                self.dirty_launcher = true;
            }
        }
        if let Some(rx) = self.launcher_wallpapers_rx.take() {
            match rx.try_recv() {
                Ok(list) => {
                    self.wallpaper_candidates = list.clone();
                    self.launcher_state.set_wallpapers(list);
                    self.dirty_launcher = true;
                }
                Err(TryRecvError::Empty) => self.launcher_wallpapers_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        if let Some(rx) = self.launcher_clipboard_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    let had_loaded = self.launcher_state.clipboard_loaded;
                    let prev_ids: Vec<String> = self
                        .launcher_state
                        .clipboard
                        .iter()
                        .map(|e| e.id.clone())
                        .collect();
                    let unchanged = match &result {
                        Ok(entries) => {
                            had_loaded
                                && entries.len() == prev_ids.len()
                                && entries.iter().zip(&prev_ids).all(|(e, id)| e.id == *id)
                        }
                        Err(_) => false,
                    };
                    if !unchanged {
                        let new_ids: Vec<String> = match &result {
                            Ok(entries) if had_loaded && !prev_ids.is_empty() => entries
                                .iter()
                                .filter(|e| !prev_ids.iter().any(|old| old == &e.id))
                                .map(|e| e.id.clone())
                                .collect(),
                            _ => Vec::new(),
                        };
                        self.launcher_state.set_clipboard(result);
                        if !new_ids.is_empty()
                            && self.launcher_is_visible()
                            && self.launcher_state.mode() == LauncherMode::Clipboard
                        {
                            let new_indices: Vec<usize> = self
                                .launcher_state
                                .results
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| match &r.action {
                                    Some(LauncherAction::ClipboardCopy { id, .. }) => {
                                        new_ids.iter().any(|nid| nid == id)
                                    }
                                    _ => false,
                                })
                                .map(|(i, _)| i)
                                .collect();
                            self.motion.launcher.trigger_clip_enter(&new_indices);
                        }
                        self.dirty_launcher = true;
                    }
                }
                Err(TryRecvError::Empty) => self.launcher_clipboard_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.launcher_state
                        .set_clipboard(Err("cliphist is not installed".to_owned()));
                    self.dirty_launcher = true;
                }
            }
        } else if self.launcher_is_visible()
            && self.launcher_state.mode() == LauncherMode::Clipboard
            && self.launcher_clipboard_last_poll.elapsed() >= Duration::from_millis(700)
        {
            self.spawn_launcher_clipboard();
        }
        if let Some(rx) = self.launcher_emoji_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.launcher_state.set_emoji(result);
                    self.dirty_launcher = true;
                }
                Err(TryRecvError::Empty) => self.launcher_emoji_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.launcher_state
                        .set_emoji(Err("emoji data is unavailable".to_owned()));
                    self.dirty_launcher = true;
                }
            }
        }
    }

    pub(super) fn sync_launcher_mode_data(&mut self) {
        let mode = self.launcher_state.mode();
        if mode == self.launcher_seen_mode {
            return;
        }
        self.launcher_seen_mode = mode;
        match mode {
            LauncherMode::Clipboard if self.launcher_clipboard_rx.is_none() => {
                self.spawn_launcher_clipboard();
            }
            LauncherMode::Wallpapers
                if self.launcher_state.wallpapers.is_empty()
                    && self.launcher_wallpapers_rx.is_none() =>
            {
                self.spawn_launcher_wallpapers();
            }
            LauncherMode::Emoji
                if !self.launcher_state.emoji_loaded && self.launcher_emoji_rx.is_none() =>
            {
                self.spawn_launcher_emoji();
            }
            _ => {}
        }
    }

    pub(super) fn spawn_app_discovery(&mut self) {
        self.launcher_apps = Some(atomical::io_pool().submit_result(|| {
            AppIndex::discover().map_err(|err| err.to_string())
        }));
    }

    pub(super) fn poll_launcher_apps(&mut self) {
        let Some(rx) = self.launcher_apps.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(mut index)) => {
                files::add_launcher_entry(&mut index);
                atomical::log_prod!("Bwliss: launcher loaded {} applications", index.len());
                self.launcher_state.apply_index(index);
                self.dirty_launcher = true;
            }
            Ok(Err(err)) => {
                atomical::log_error!("Bwliss: launcher app discovery failed: {err}");
                self.launcher_state.apply_error(err);
                self.dirty_launcher = true;
            }
            Err(TryRecvError::Empty) => self.launcher_apps = Some(rx),
            Err(TryRecvError::Disconnected) => {
                self.launcher_state
                    .apply_error("application discovery stopped unexpectedly".to_owned());
                self.dirty_launcher = true;
            }
        }
    }

    pub(super) fn create_launcher_surface(&mut self) -> Result<(), String> {
        let dock_origin = self.dock_model().map(|model| {
            let layout = dock_layout_animated_rows(
                model.width,
                model.height,
                &model.entries,
                &self.look,
                model.pointer_x,
                self.motion.dock_row_energies(),
            );
            (layout.panel, model.height)
        });
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-launcher"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.set_exclusive_zone(-1);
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
        self.launcher = Some(LauncherSurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            hover: None,
            pressed: None,
            pointer_pos: None,
            dock_origin,
            closing: false,
            confirm_clear_clipboard: None,
        });
        self.raise_osd_above_launcher();
        self.dirty_launcher = false;
        Ok(())
    }

    pub(super) fn launcher_model(&mut self) -> Option<LauncherModel> {
        let (width, height, hover, pressed) = {
            let surface = self.launcher.as_ref()?;
            (
                surface.logical_w as f32,
                surface.logical_h as f32,
                surface.hover,
                surface.pressed,
            )
        };
        let mode = self.launcher_state.mode();
        let query_empty = self.launcher_state.query.is_empty();
        let capacity =
            launcher_layout_look(width, height, &[], &self.look, mode, query_empty).row_capacity;
        let metrics = LauncherRowMetrics::from_look(&self.look);
        let viewport = launcher_list_viewport_height(height, &self.look);
        let (visible, _window) = self
            .launcher_state
            .visible_results_window(&metrics, viewport, capacity);
        let visible: Vec<(usize, bwliss_shell::launcher::LauncherResult)> = visible
            .into_iter()
            .map(|(index, result)| (index, result.clone()))
            .collect();
        let mut rows = Vec::with_capacity(visible.len());
        for (result_index, result) in visible {
            let icon_name = result
                .app_entry
                .and_then(|entry_index| {
                    self.launcher_state
                        .entry_for_result(entry_index)
                        .map(|entry| entry.icon.trim().to_owned())
                })
                .filter(|name| !name.is_empty());
            let icon = icon_name
                .as_deref()
                .and_then(|name| self.icons.load(name, 96));
            // Clipboard image entries preview their picture in the badge.
            let thumb = match &result.action {
                Some(LauncherAction::ClipboardCopy { id, .. }) => self
                    .launcher_state
                    .clipboard
                    .iter()
                    .find(|entry| &entry.id == id)
                    .and_then(|entry| entry.thumb.clone()),
                _ => None,
            };
            rows.push(LauncherRow {
                result_index,
                name: result.title,
                comment: if result.app_entry.is_some() && !self.look.launcher.app_descriptions {
                    String::new()
                } else {
                    result.subtitle
                },
                icon,
                thumb,
                glyph: result.glyph,
                emoji: result.emoji,
                trailing: result.trailing,
                header: result.header,
                selectable: result.selectable,
            });
        }
        let wallpaper_picker = if mode == LauncherMode::Wallpapers {
            let config = self.launcher_state.options.wallpaper_picker.clone();
            let selected = self.launcher_state.selected_result_index();
            let mut items = Vec::new();
            let mut paths: Vec<PathBuf> = Vec::new();
            let mut current = 0usize;
            for (result_index, result) in self.launcher_state.results.iter().enumerate() {
                if !result.selectable {
                    continue;
                }
                let Some(LauncherAction::Wallpaper(path)) = &result.action else {
                    continue;
                };
                let applied = self.launcher_state.current_wallpaper.as_ref().is_some_and(
                    |current_wallpaper| {
                        current_wallpaper == path
                            || matches!(
                                (
                                    std::fs::canonicalize(current_wallpaper),
                                    std::fs::canonicalize(path)
                                ),
                                (Ok(a), Ok(b)) if a == b
                            )
                    },
                );
                if Some(result_index) == selected {
                    current = items.len();
                }
                let name = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| result.title.clone());
                paths.push(path.clone());
                items.push(crate::render::paint::WallpaperPickerItem {
                    result_index,
                    name,
                    thumb: None,
                    applied,
                });
            }
            if items.is_empty() {
                None
            } else {
                // Order near-current slots first so visible cards land first,
                // while still queueing the rest of the library in the background.
                let mut ordered: Vec<PathBuf> = paths.clone();
                if current < ordered.len() {
                    ordered.sort_by_key(|p| {
                        let idx = paths.iter().position(|x| x == p).unwrap_or(usize::MAX);
                        idx.abs_diff(current)
                    });
                }
                request_wallpaper_thumbs(&ordered);
                for (item, path) in items.iter_mut().zip(paths.iter()) {
                    item.thumb = wallpaper_thumb_cached(path);
                }
                Some(crate::render::paint::WallpaperPickerModel {
                    config,
                    items,
                    current,
                })
            }
        } else {
            None
        };
        let query_edit = self.launcher_state.query_edit();
        Some(LauncherModel {
            width,
            height,
            query: self.launcher_state.query.clone(),
            query_cursor: query_edit.cursor(),
            query_anchor: query_edit.anchor(),
            caret_visible: self
                .launcher_state
                .query_caret_visible_at(unix_millis_now()),
            mode,
            rows,
            selected_entry: self.launcher_state.selected_result_index(),
            hover,
            pressed,
            loading: self.launcher_state.loading,
            error: self.launcher_state.error.clone(),
            total_matches: self.launcher_state.result_count(),
            focused: self.launcher_focus,
            empty_label: self.launcher_state.empty_label(),
            empty_hint: self.launcher_state.empty_hint(),
            armed_power: self.launcher_state.armed_power,
            wallpaper_picker,
        })
    }

    pub(super) fn render_launcher(&mut self) {
        let (configured, dock) = match self.launcher.as_ref() {
            Some(launcher) => (launcher.configured, launcher.dock_rect()),
            None => return,
        };
        if !configured {
            return;
        }
        let Some(model) = self.launcher_model() else {
            return;
        };
        let anim = self.motion.launcher.snapshot();
        let theme = self.motion.theme();
        let scene = if let Some(dock) = dock {
            docked_launcher_scene(&model, theme, &anim, &self.look, dock)
        } else {
            launcher_scene_animated_with_look(&model, theme, &anim, &self.look)
        };
        let mut modal_scene: Option<Scene> = None;
        let mut modal_animating = false;
        let mut drop_modal = false;
        if let Some(launcher) = self.launcher.as_mut() {
            let dock_rect = launcher.dock_rect();
            if let Some(confirm) = launcher.confirm_clear_clipboard.as_mut() {
                let now = Instant::now();
                let dt = glint::modal::modal_dt(
                    now.saturating_duration_since(confirm.last_tick)
                        .as_secs_f32(),
                    self.look.motion_scale,
                    self.motion.reduced,
                );
                confirm.last_tick = now;
                let open = !confirm.closing;
                confirm.progress = glint::modal::advance_modal(confirm.progress, open, dt);
                drop_modal = !open && confirm.progress == 0.0;
                modal_animating = confirm.progress != if open { 1.0 } else { 0.0 };
                let frame = glint::modal::ModalFrame::new(confirm.progress);
                if !drop_modal {
                    let layout = launcher_layout_for_model(&model, &self.look);
                    let offset = dock_rect
                        .map_or(0.0, |dock| docked_launcher_offset(&model, dock, &self.look));
                    let panel = layout.panel;
                    let viewport =
                        glint::render::Rect::new(panel.x, panel.y + offset, panel.w, panel.h);
                    let style = glint::modal::ConfirmDialogStyle {
                        icon: Some("delete_sweep"),
                        destructive: true,
                        ..Default::default()
                    };
                    let panel_radius = self.look.rad(28.0);
                    let mut overlay = Scene::new([0.0; 4]);
                    overlay.round_rect(
                        viewport.x,
                        viewport.y,
                        viewport.w,
                        viewport.h,
                        panel_radius,
                        [0.0, 0.0, 0.0, style.modal.scrim_alpha * frame.scrim],
                    );
                    confirm.layout = glint::modal::paint_confirm_dialog(
                        &mut overlay,
                        viewport,
                        "Clear clipboard?",
                        "This removes all saved clipboard history. You can't undo this.",
                        "Cancel",
                        "Clear",
                        &confirm.state,
                        &style,
                        theme,
                        frame,
                    );
                    modal_scene = Some(overlay);
                }
            }
            if drop_modal {
                launcher.confirm_clear_clipboard = None;
            }
        }
        let outcome = self.launcher.as_mut().and_then(|launcher| {
            launcher.target.as_mut().map(|target| {
                if let Some(overlay) = modal_scene.as_ref() {
                    self.renderer.render_layers(target, &[&scene, overlay])
                } else {
                    self.renderer.render(target, &scene)
                }
            })
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_launcher = modal_animating;
                self.launcher_render_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.launcher_render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: launcher render failed: {message}");
                    self.launcher_render_error = Some(message);
                }
            }
        }
    }

    pub(super) fn launcher_error(&mut self, message: String) {
        atomical::log_prod!("Bwliss: launcher: {message}");
        self.launcher_state.set_error(message);
        self.dirty_launcher = true;
    }

    pub(super) fn launcher_reset_hover(&mut self) {
        if let Some(launcher) = self.launcher.as_mut() {
            launcher.hover = None;
            launcher.pressed = None;
        }
        self.dirty_launcher = true;
    }

    pub(super) fn launch_selected(&mut self) {
        let Some(action) = self.launcher_state.selected_action() else {
            return;
        };
        self.activate_launcher_action(action);
    }

    pub(super) fn activate_launcher_action(&mut self, action: LauncherAction) {
        match action {
            LauncherAction::App(entry_index) => self.launch_entry(entry_index),
            LauncherAction::Mode(mode) => self.set_launcher_mode(mode),
            LauncherAction::OpenSettings => {
                self.close_launcher();
                self.open_settings(None);
            }
            LauncherAction::OpenSettingsPage(slug) => {
                self.close_launcher();
                self.open_settings(Some(&slug));
            }
            LauncherAction::Wallpaper(path) => self.launcher_apply_wallpaper(path),
            LauncherAction::WallpaperCycle(direction) => {
                self.cycle_wallpaper(direction);
                self.close_launcher();
            }
            LauncherAction::Theme(id) => self.launcher_apply_theme(&id),
            LauncherAction::ClipboardCopy { id, mime } => {
                self.launcher_copy_clipboard(&id, mime.as_deref());
            }
            LauncherAction::ClipboardRemove(id) => self.launcher_remove_clipboard(&id),
            LauncherAction::Power(action) => self.launcher_power_action(action),
            LauncherAction::Web(url) => self.launcher_open_url(&url),
            LauncherAction::Run { command, terminal } => {
                self.launcher_run_command(&command, terminal);
            }
            LauncherAction::Emoji(glyph) => self.launcher_copy_emoji(&glyph),
            LauncherAction::OpenEmoji(tab) => {
                let target = tab.as_deref().and_then(|name| match name {
                    "emoji" => Some(bwliss_shell::emoji::EmojiTab::Emoji),
                    "kaomoji" => Some(bwliss_shell::emoji::EmojiTab::Kaomoji),
                    "gifs" => Some(bwliss_shell::emoji::EmojiTab::Gifs),
                    _ => None,
                });
                self.close_launcher();
                self.open_emoji_picker_on(target);
            }
            LauncherAction::CopyText(text) => self.launcher_copy_text(&text),
            LauncherAction::FocusWindow(id) => self.launcher_focus_window(&id),
            LauncherAction::AppAction {
                command,
                terminal,
                action_name,
                ..
            } => {
                atomical::log_prod!("Bwliss: launcher action {action_name}");
                self.launcher_run_command(&command, terminal);
            }
        }
    }

    pub(super) fn launcher_copy_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut command = ProcessCommand::new("wl-copy");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    if let Err(err) = stdin.write_all(text.as_bytes()) {
                        self.launcher_error(format!("Could not copy text: {err}"));
                        return;
                    }
                }
                atomical::log_prod!("Bwliss: copied launcher text");
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not copy text: {err}")),
        }
    }

    pub(super) fn launcher_focus_window(&mut self, id: &str) {
        let Ok(id) = id.trim().parse::<u64>() else {
            self.launcher_error("Could not focus window: invalid id".to_owned());
            return;
        };
        if self.send_shm_command(atomical::ShmCommand::focus_client(id)) {
            atomical::log_prod!("Bwliss: focusing window {id}");
            self.close_launcher();
            return;
        }
        match self.dock.focus_client(id) {
            DispatchOutcome::Queued => {
                atomical::log_prod!("Bwliss: focusing window {id}");
                self.close_launcher();
            }
            DispatchOutcome::Unavailable => {
                self.launcher_error("Could not focus window: Kit IPC is unavailable".to_owned());
            }
            DispatchOutcome::AlreadyPending => {
                self.close_launcher();
            }
            DispatchOutcome::Failed => {
                self.launcher_error("Could not focus window".to_owned());
            }
        }
    }

    pub(super) fn set_launcher_mode(&mut self, mode: LauncherMode) {
        self.launcher_state.set_mode(mode);
        self.launcher_state.set_armed_power(None);
        self.launcher_power_armed_until = None;
        self.launcher_text_drag = false;
        self.launcher_reset_caret_blink();
        self.launcher_reset_hover();
        self.sync_launcher_mode_data();
        self.dirty_launcher = true;
    }

    pub(super) fn clear_launcher_query(&mut self) {
        self.launcher_state.clear_query();
        self.launcher_state.set_armed_power(None);
        self.launcher_power_armed_until = None;
        self.launcher_text_drag = false;
        self.launcher_reset_caret_blink();
        self.launcher_reset_hover();
        self.sync_launcher_mode_data();
        self.dirty_launcher = true;
    }

    pub(super) fn launch_entry(&mut self, entry_index: usize) {
        if !self.launcher_state.select_entry(entry_index) {
            return;
        }
        if self
            .launcher_state
            .entry_for_result(entry_index)
            .is_some_and(|e| e.id == files::DESKTOP_ID)
        {
            self.close_launcher();
            self.handle_command(Command::FilesOpen);
            return;
        }
        let terminal = self
            .launcher_state
            .entry_for_result(entry_index)
            .is_some_and(|entry| entry.terminal);
        let label = self
            .launcher_state
            .entry_for_result(entry_index)
            .map_or_else(|| "application".to_owned(), |entry| entry.name.clone());
        let argv = match self.launcher_state.launch_argv_for(entry_index) {
            Ok(argv) => argv,
            Err(err) => {
                self.launcher_error(err);
                return;
            }
        };
        match Self::spawn_application(&argv, terminal) {
            Ok(child) => {
                atomical::log_prod!("Bwliss: launched {label} (pid {})", child.id());
                self.launched_children.push(child);
                if let Some(entry) = self.launcher_state.entry_for_result(entry_index) {
                    let (app_id, icon, name) =
                        (entry.id.clone(), entry.icon.clone(), entry.name.clone());
                    self.start_launch_bounce(&app_id, &icon, &name);
                }
                self.launcher_state.record_launch(entry_index);
                if let Err(err) = self.launcher_state.usage.save_default() {
                    atomical::log_error!("Bwliss: could not save launcher usage: {err}");
                }
                self.close_launcher();
            }
            Err(err) => self.launcher_error(err),
        }
    }

    pub(super) fn launcher_apply_wallpaper(&mut self, path: PathBuf) {
        if !self.wallpaper.script_is_available() {
            let message = wallpaper_script_unavailable_message(self.wallpaper.script());
            self.launcher_error(message);
            return;
        }
        let mode = self.preferred_wallpaper_mode();
        match self.wallpaper.set_wallpaper(&path, mode) {
            Ok(job) => {
                let pid = job.pid();
                self.wallpaper_jobs.push(job);
                self.wallpaper_error = None;
                self.launcher_state.clear_error();
                self.dirty_settings = true;
                atomical::log_prod!(
                    "Bwliss: wallpaper request started (pid {pid}): {}",
                    path.display()
                );
                self.refresh_wallpaper_snapshot();
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not set wallpaper: {err}")),
        }
    }

    pub(super) fn launcher_apply_theme(&mut self, id: &str) {
        let id = id.trim();
        if id.is_empty()
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            self.launcher_error("Could not apply theme: invalid theme name".to_owned());
            return;
        }
        let Some(home) = std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        else {
            self.launcher_error("Could not apply theme: HOME is unavailable".to_owned());
            return;
        };
        let cache = home.join(".cache");

        if id == "matugen" || id == "pywal" {
            let Some(current) = self.wallpaper_snapshot.current.clone() else {
                self.launcher_error(format!(
                    "Could not apply {id}: no wallpaper is set to derive its colours from"
                ));
                return;
            };
            if !self.wallpaper.script_is_available() {
                let message = wallpaper_script_unavailable_message(self.wallpaper.script());
                self.launcher_error(message);
                return;
            }
            if let Err(err) = fs::create_dir_all(&cache) {
                self.launcher_error(format!("Could not apply {id}: {err}"));
                return;
            }
            if let Err(err) = fs::write(cache.join("current_theme"), format!("{id}\n")) {
                self.launcher_error(format!("Could not apply {id}: {err}"));
                return;
            }
            let mode = self.preferred_wallpaper_mode();
            match self.wallpaper.set_wallpaper(&current, mode) {
                Ok(job) => {
                    self.wallpaper_jobs.push(job);
                    self.launcher_state.clear_error();
                    self.refresh_wallpaper_snapshot();
                    self.close_launcher();
                }
                Err(err) => self.launcher_error(format!("Could not apply {id}: {err}")),
            }
            return;
        }

        let (script, label) = if id == "colour" {
            (home.join(".config/lucid/apply-colour.sh"), "colour theme")
        } else {
            (home.join(".config/lucid/apply-theme.sh"), id)
        };
        if !script.is_file() {
            self.launcher_error(format!(
                "Could not apply {label}: {} is unavailable",
                script.file_name().map_or_else(
                    || "theme helper".to_owned(),
                    |name| name.to_string_lossy().into_owned()
                )
            ));
            return;
        }
        if let Err(err) = fs::create_dir_all(&cache) {
            self.launcher_error(format!("Could not apply {label}: {err}"));
            return;
        }
        if let Err(err) = fs::write(cache.join("current_theme"), format!("{id}\n")) {
            self.launcher_error(format!("Could not apply {label}: {err}"));
            return;
        }
        let mut command = ProcessCommand::new(&script);
        if id != "colour" {
            command.arg(id);
        }
        match command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                atomical::log_prod!("Bwliss: applying theme {id} (pid {})", child.id());
                self.launched_children.push(child);
                self.launcher_state.clear_error();
                self.refresh_wallpaper_snapshot();
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not apply {label}: {err}")),
        }
    }

    pub(super) fn launcher_copy_clipboard(&mut self, id: &str, mime: Option<&str>) {
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
            self.launcher_error("Could not copy clipboard entry: invalid id".to_owned());
            return;
        }
        let mut command = ProcessCommand::new("sh");
        if let Some(mime) = mime {
            command
                .arg("-c")
                .arg("cliphist decode \"$1\" | wl-copy --type \"$2\"")
                .arg("sh")
                .arg(id)
                .arg(mime);
        } else {
            command
                .arg("-c")
                .arg("cliphist decode \"$1\" | wl-copy")
                .arg("sh")
                .arg(id);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(child) => {
                atomical::log_prod!("Bwliss: copied clipboard entry {id}");
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not copy clipboard entry: {err}")),
        }
    }

    pub(super) fn open_confirm_clear_clipboard(&mut self) {
        if let Some(launcher) = self.launcher.as_mut() {
            launcher.confirm_clear_clipboard = Some(ConfirmClearClipboardState {
                state: glint::modal::ConfirmDialogState::default(),
                layout: glint::modal::ConfirmDialogLayout::default(),
                closing: false,
                progress: 0.0,
                last_tick: Instant::now(),
            });
            launcher.hover = None;
            launcher.pressed = None;
        }
        self.dirty_launcher = true;
    }

    pub(super) fn close_confirm_clear_clipboard(&mut self) {
        if let Some(launcher) = self.launcher.as_mut() {
            if self.motion.reduced {
                launcher.confirm_clear_clipboard = None;
            } else if let Some(confirm) = launcher.confirm_clear_clipboard.as_mut() {
                confirm.closing = true;
                confirm.last_tick = Instant::now();
            }
        }
        self.dirty_launcher = true;
    }

    pub(super) fn launcher_clear_clipboard(&mut self) {
        self.close_confirm_clear_clipboard();
        // Cancel any in-flight list poll so it cannot restore wiped items.
        self.launcher_clipboard_rx = None;
        self.launcher_clipboard_last_poll = Instant::now();
        self.launcher_state.set_clipboard(Ok(Vec::new()));
        self.dirty_launcher = true;
        self.launcher_clipboard_rx = Some(atomical::io_pool().submit_result(|| {
            match ProcessCommand::new("cliphist")
                .arg("wipe")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
            {
                Ok(status) if status.success() => {
                    atomical::log_prod!("Bwliss: cleared clipboard history");
                    Ok(Vec::new())
                }
                Ok(status) => {
                    atomical::log_error!("Bwliss: cliphist wipe exited with {status}");
                    load_clipboard_default()
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not clear clipboard history: {err}");
                    load_clipboard_default()
                }
            }
        }));
    }

    pub(super) fn launcher_remove_clipboard(&mut self, id: &str) {
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
            self.launcher_error("Could not remove clipboard entry: invalid id".to_owned());
            return;
        }
        let child = ProcessCommand::new("sh")
            .arg("-c")
            .arg("printf '%s' \"$1\" | cliphist delete")
            .arg("sh")
            .arg(id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(child) => {
                atomical::log_prod!("Bwliss: removed clipboard entry {id}");
                self.launched_children.push(child);
                self.launcher_state.remove_clipboard_entry(id);
                self.dirty_launcher = true;
            }
            Err(err) => self.launcher_error(format!("Could not remove clipboard entry: {err}")),
        }
    }

    pub(super) fn launcher_copy_emoji(&mut self, glyph: &str) {
        if glyph.is_empty() {
            return;
        }
        let mut command = ProcessCommand::new("wl-copy");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    if let Err(err) = stdin.write_all(glyph.as_bytes()) {
                        self.launcher_error(format!("Could not copy emoji: {err}"));
                        return;
                    }
                }
                atomical::log_prod!("Bwliss: copied emoji {glyph}");
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not copy emoji: {err}")),
        }
    }

    pub(super) fn launcher_open_url(&mut self, url: &str) {
        if url.is_empty() {
            return;
        }
        let child = ProcessCommand::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(child) => {
                atomical::log_prod!("Bwliss: opened {url}");
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not open browser: {err}")),
        }
    }

    pub(super) fn launcher_run_command(&mut self, command_line: &str, terminal: bool) {
        let command_line = command_line.trim();
        if command_line.is_empty() {
            return;
        }
        let child = if terminal {
            let Some(terminal_program) = std::env::var("TERMINAL")
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
            else {
                self.launcher_error(
                    "Terminal commands need TERMINAL to name an emulator".to_owned(),
                );
                return;
            };
            let mut words = terminal_program.split_whitespace();
            let Some(program) = words.next() else {
                self.launcher_error("TERMINAL does not name a program".to_owned());
                return;
            };
            let script = format!("{command_line}; echo; printf 'done, press Return'; read _");
            let mut command = ProcessCommand::new(program);
            command
                .args(words)
                .arg("-e")
                .arg("sh")
                .arg("-c")
                .arg(script)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command.spawn()
        } else {
            ProcessCommand::new("sh")
                .arg("-c")
                .arg(command_line)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        };
        match child {
            Ok(child) => {
                atomical::log_prod!("Bwliss: running command line (pid {})", child.id());
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not run command: {err}")),
        }
    }

    pub(super) fn launcher_power_action(&mut self, action: PowerAction) {
        if action.risky() && self.launcher_state.armed_power != Some(action) {
            self.launcher_state.set_armed_power(Some(action));
            self.launcher_power_armed_until = Some(Instant::now() + Duration::from_secs(3));
            self.dirty_launcher = true;
            return;
        }
        self.launcher_state.set_armed_power(None);
        self.launcher_power_armed_until = None;
        if action == PowerAction::Lock {
            self.close_launcher();
            self.lock_session();
            return;
        }
        let child = match action {
            PowerAction::Lock => unreachable!(),
            PowerAction::Suspend => ProcessCommand::new("systemctl")
                .args(["suspend"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn(),
            PowerAction::Logout => ProcessCommand::new("sh")
                .arg("-c")
                .arg("uwsm stop 2>/dev/null || talkit dispatch quit")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn(),
            PowerAction::Reboot => ProcessCommand::new("systemctl")
                .args(["reboot", "--no-wall"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn(),
            PowerAction::Shutdown => ProcessCommand::new("systemctl")
                .args(["poweroff", "--no-wall"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn(),
        };
        match child {
            Ok(child) => {
                atomical::log_prod!("Bwliss: power action {} (pid {})", action.id(), child.id());
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!(
                "Could not {}: {err}",
                action.label().to_lowercase()
            )),
        }
    }

    pub(super) fn launcher_reset_caret_blink(&mut self) {
        self.launcher_state.reset_query_blink(unix_millis_now());
    }

    fn launcher_text_press(&mut self, layout: &crate::render::paint::LauncherLayout, x: f32) {
        let now = Instant::now();
        let double = self
            .launcher_last_click
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(400));
        let (text_x, _, size) =
            crate::render::paint::launcher_search_text_metrics(layout, &self.look);
        let mut edit = self.launcher_state.query_edit();
        let index = edit.place_cursor_at_x(x - text_x, false, |text| {
            crate::render::paint::full_text_width(text, size, 0.0)
        });
        if double {
            edit.select_word_at(index);
            self.launcher_last_click = None;
        } else {
            self.launcher_last_click = Some(now);
        }
        self.launcher_state.store_query_edit(edit);
        self.launcher_reset_caret_blink();
        self.dirty_launcher = true;
    }

    fn launcher_text_drag_to(&mut self, layout: &crate::render::paint::LauncherLayout, x: f32) {
        let (text_x, _, size) =
            crate::render::paint::launcher_search_text_metrics(layout, &self.look);
        let mut edit = self.launcher_state.query_edit();
        edit.place_cursor_at_x(x - text_x, true, |text| {
            crate::render::paint::full_text_width(text, size, 0.0)
        });
        self.launcher_state.store_query_edit(edit);
        self.launcher_reset_caret_blink();
        self.dirty_launcher = true;
    }

    /// Applies a text-editing key to the launcher query through the shared
    /// edit state + clipboard glue. Returns `(handled, text_changed)`.
    fn launcher_text_key(&mut self, event: &KeyEvent) -> (bool, bool) {
        use glint::text_input::TextInputKey;
        let Some(key) =
            super::text_input::text_input_key(event, self.ctrl_pressed, self.alt_pressed)
        else {
            return (false, false);
        };
        if matches!(key, TextInputKey::Delete)
            && !self.ctrl_pressed
            && !self.alt_pressed
            && self.launcher_state.mode() == LauncherMode::Clipboard
            && self.launcher_state.filter_query().is_empty()
        {
            if let Some(action) = self.launcher_state.selected_clipboard_remove() {
                self.launcher_reset_hover();
                self.activate_launcher_action(action);
                return (true, true);
            }
        }
        let mut edit = self.launcher_state.query_edit();
        let outcome = super::text_input::apply_text_key_limited(
            &mut edit,
            &key,
            self.shift_pressed,
            self.ctrl_pressed && !self.alt_pressed,
            Some(MAX_QUERY_CHARS),
        );
        if let Some(copy) = &outcome.copy {
            self.clipboard_copy_text(copy);
        }
        let mut text_changed = outcome.changed;
        if outcome.paste_requested {
            if let Some(text) = self.clipboard_read_text() {
                let text = super::text_input::clamp_insert_for_edit(&edit, &text, MAX_QUERY_CHARS);
                if edit.apply_paste(&text) {
                    text_changed = true;
                }
            }
        }
        let stored_changed = self.launcher_state.store_query_edit(edit);
        text_changed |= stored_changed;
        if outcome.handled || text_changed {
            self.launcher_reset_caret_blink();
            self.dirty_launcher = true;
        }
        (outcome.handled || text_changed, text_changed)
    }

    pub(super) fn launcher_key(&mut self, event: &KeyEvent) {
        if let Some(closing) = self
            .launcher
            .as_ref()
            .and_then(|l| l.confirm_clear_clipboard.as_ref().map(|c| c.closing))
        {
            if !closing {
                match event.keysym {
                    Keysym::Escape => self.close_confirm_clear_clipboard(),
                    Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                        self.launcher_clear_clipboard();
                    }
                    _ => {}
                }
            }
            return;
        }
        let mut changed = false;
        let mut handle_text = false;
        let raw = event.keysym.raw();
        match event.keysym {
            Keysym::Escape => {
                self.close_launcher();
                return;
            }
            Keysym::Return | Keysym::KP_Enter => {
                self.launch_selected();
                return;
            }
            Keysym::Up => {
                if self.launcher_state.mode() == LauncherMode::Wallpapers {
                    // The picker takes its configured arrow pair (Tiles
                    // takes all four); the other pair stays in the field.
                    let config = &self.launcher_state.options.wallpaper_picker;
                    if config.is_tiles() {
                        self.launcher_state.step_selection_vertical(-1);
                        changed = true;
                    } else if config.keys_updown() {
                        self.launcher_state.step_selection_clamped(-1);
                        changed = true;
                    }
                } else {
                    self.launcher_state.move_selection(-1);
                    changed = true;
                }
            }
            Keysym::Down => {
                if self.launcher_state.mode() == LauncherMode::Wallpapers {
                    let config = &self.launcher_state.options.wallpaper_picker;
                    if config.is_tiles() {
                        self.launcher_state.step_selection_vertical(1);
                        changed = true;
                    } else if config.keys_updown() {
                        self.launcher_state.step_selection_clamped(1);
                        changed = true;
                    }
                } else {
                    self.launcher_state.move_selection(1);
                    changed = true;
                }
            }
            Keysym::Left => {
                let mut consumed = false;
                if self.launcher_state.mode() == LauncherMode::Wallpapers {
                    let config = &self.launcher_state.options.wallpaper_picker;
                    if config.is_tiles() {
                        self.launcher_state
                            .step_selection_clamped(-(config.tiles_rows_clamped() as i32));
                        consumed = true;
                    } else if !config.keys_updown() {
                        self.launcher_state.step_selection_clamped(-1);
                        consumed = true;
                    }
                }
                if consumed {
                    changed = true;
                } else {
                    handle_text = true;
                }
            }
            Keysym::Right => {
                let mut consumed = false;
                if self.launcher_state.mode() == LauncherMode::Wallpapers {
                    let config = &self.launcher_state.options.wallpaper_picker;
                    if config.is_tiles() {
                        self.launcher_state
                            .step_selection_clamped(config.tiles_rows_clamped() as i32);
                        consumed = true;
                    } else if !config.keys_updown() {
                        self.launcher_state.step_selection_clamped(1);
                        consumed = true;
                    }
                }
                if consumed {
                    changed = true;
                } else {
                    handle_text = true;
                }
            }
            Keysym::Tab => {
                self.launcher_state
                    .cycle_mode(if self.shift_pressed { -1 } else { 1 });
                self.launcher_state.set_armed_power(None);
                self.launcher_power_armed_until = None;
                self.launcher_reset_hover();
                self.sync_launcher_mode_data();
                return;
            }
            Keysym::ISO_Left_Tab => {
                self.launcher_state.cycle_mode(-1);
                self.launcher_state.set_armed_power(None);
                self.launcher_power_armed_until = None;
                self.launcher_reset_hover();
                self.sync_launcher_mode_data();
                return;
            }
            Keysym::u if self.ctrl_pressed => {
                self.clear_launcher_query();
                return;
            }
            _ if self.ctrl_pressed && (0x31..=0x39).contains(&raw) => {
                let index = (raw - 0x31) as usize;
                if let Some(mode) = LauncherMode::tab_at(index) {
                    self.set_launcher_mode(mode);
                }
                return;
            }
            _ => {
                handle_text = true;
            }
        }
        if handle_text {
            let (handled, text_changed) = self.launcher_text_key(event);
            if handled {
                changed |= text_changed;
            }
        }
        if changed {
            if self.launcher_state.armed_power.is_none() {
                self.launcher_power_armed_until = None;
            }
            self.launcher_reset_hover();
            self.sync_launcher_mode_data();
        }
    }

    pub(super) fn launcher_hover_target(hit: LauncherHit) -> Option<LauncherHit> {
        match hit {
            LauncherHit::Entry(_)
            | LauncherHit::EntryRemove(_)
            | LauncherHit::Mode(_)
            | LauncherHit::Home
            | LauncherHit::Back
            | LauncherHit::Clear
            | LauncherHit::ClipboardClear
            | LauncherHit::PowerChip(_) => Some(hit),
            LauncherHit::Outside | LauncherHit::Panel => None,
        }
    }

    /// Hit test at surface coordinates against the tabs as currently drawn
    /// (expansion springs + entrance scale), with settled rects for every
    /// other target.
    pub(super) fn launcher_hit_at(&self, model: &LauncherModel, x: f32, y: f32) -> LauncherHit {
        let offset = self
            .launcher
            .as_ref()
            .and_then(LauncherSurface::dock_rect)
            .map_or(0.0, |dock| docked_launcher_offset(model, dock, &self.look));
        let anim = self.motion.launcher.snapshot();
        launcher_hit_animated_look(model, x, y - offset, &self.look, &anim)
    }

    fn launcher_picker_scrollbar_hover(
        &self,
        model: &crate::render::paint::LauncherModel,
        layout: &crate::render::paint::LauncherLayout,
        x: f32,
        y: f32,
    ) -> bool {
        if model.mode != bwliss_shell::launcher::LauncherMode::Wallpapers {
            return false;
        }
        let Some(picker) = model.wallpaper_picker.as_ref() else {
            return false;
        };
        if picker.items.len() <= 1 {
            return false;
        }
        let offset = self
            .launcher
            .as_ref()
            .and_then(LauncherSurface::dock_rect)
            .map_or(0.0, |dock| docked_launcher_offset(model, dock, &self.look));
        let band = if picker.config.scroll_axis == "vertical" {
            crate::render::paint::wallpaper_scrollbar_band_vertical(
                layout.picker_area,
                layout.panel,
                &self.look,
            )
        } else {
            crate::render::paint::wallpaper_scrollbar_band(
                layout.picker_area.w,
                layout.picker_area.bottom(),
                layout.picker_area.x,
                &self.look,
            )
        };
        band.contains(x, y - offset)
    }

    pub(super) fn launcher_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        if let Some(closing) = self
            .launcher
            .as_ref()
            .and_then(|l| l.confirm_clear_clipboard.as_ref().map(|c| c.closing))
        {
            if closing {
                return;
            }
            let mut action = None;
            let mut changed = false;
            if let Some(launcher) = self.launcher.as_mut() {
                if let Some(confirm) = launcher.confirm_clear_clipboard.as_mut() {
                    let over_confirm = confirm.layout.confirm.contains(x, y);
                    let over_cancel = confirm.layout.cancel.contains(x, y);
                    let over_card = confirm.layout.card.contains(x, y);
                    match kind {
                        PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                            changed |= confirm.state.hover_confirm != over_confirm
                                || confirm.state.hover_cancel != over_cancel;
                            confirm.state.hover_confirm = over_confirm;
                            confirm.state.hover_cancel = over_cancel;
                        }
                        PointerEventKind::Leave { .. } => {
                            confirm.state = glint::modal::ConfirmDialogState::default();
                            changed = true;
                        }
                        PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                            confirm.state.pressed_confirm = over_confirm;
                            confirm.state.pressed_cancel = over_cancel;
                            if !over_card {
                                action = Some(false);
                            }
                            changed = true;
                        }
                        PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                            if confirm.state.pressed_confirm && over_confirm {
                                action = Some(true);
                            } else if confirm.state.pressed_cancel && over_cancel {
                                action = Some(false);
                            }
                            confirm.state.pressed_confirm = false;
                            confirm.state.pressed_cancel = false;
                            changed = true;
                        }
                        _ => {}
                    }
                }
            }
            if changed {
                self.dirty_launcher = true;
            }
            match action {
                Some(true) => self.launcher_clear_clipboard(),
                Some(false) => self.close_confirm_clear_clipboard(),
                None => {}
            }
            return;
        }
        let Some(model) = self.launcher_model() else {
            return;
        };
        let offset = self
            .launcher
            .as_ref()
            .and_then(LauncherSurface::dock_rect)
            .map_or(0.0, |dock| docked_launcher_offset(&model, dock, &self.look));
        let layout = launcher_layout_for_model(&model, &self.look);
        let in_search = layout.search.contains(x, y - offset);
        let hit = self.launcher_hit_at(&model, x, y);
        if matches!(
            kind,
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. }
        ) {
            let over = self.launcher_picker_scrollbar_hover(&model, &layout, x, y);
            let pressed = self.launcher_picker_drag.is_some_and(|drag| drag.2);
            if self.motion.launcher.set_picker_scrollbar(over, pressed) {
                self.dirty_launcher = true;
            }
        }
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if self.launcher_text_drag {
                    self.launcher_text_drag_to(&layout, x);
                    if let Some(launcher) = self.launcher.as_mut() {
                        launcher.pointer_pos = Some((x, y));
                    }
                    return;
                }
                if let Some((start_pos, mut moved, scrollbar)) = self.launcher_picker_drag {
                    if let Some(picker) = model.wallpaper_picker.as_ref() {
                        let count = picker.items.len();
                        let is_vertical = picker.config.scroll_axis == "vertical";
                        if count > 1 {
                            if scrollbar {
                                let area = layout.picker_area;
                                let px = |v: f32| {
                                    self.look
                                        .dp(v * LauncherRowMetrics::from_look(&self.look).scale)
                                };
                                let frac = if is_vertical {
                                    let band =
                                        crate::render::paint::wallpaper_scrollbar_band_vertical(
                                            area,
                                            layout.panel,
                                            &self.look,
                                        );
                                    let thumb_h = (band.h / count as f32).clamp(
                                        px(crate::render::paint::WALLPAPER_SCROLLBAR_MIN_THUMB_W),
                                        band.h * 0.5,
                                    );
                                    let offset = self
                                        .launcher
                                        .as_ref()
                                        .and_then(LauncherSurface::dock_rect)
                                        .map_or(0.0, |dock| {
                                            docked_launcher_offset(&model, dock, &self.look)
                                        });
                                    let ly = y - offset;
                                    ((ly - (band.y + thumb_h * 0.5)) / (band.h - thumb_h).max(1.0))
                                        .clamp(0.0, 1.0)
                                } else {
                                    let track_w = crate::render::paint::wallpaper_scrollbar_track_w(
                                        area.w, &self.look,
                                    );
                                    let track_x = area.cx() - track_w * 0.5;
                                    let thumb_w = (track_w / count as f32).clamp(
                                        px(crate::render::paint::WALLPAPER_SCROLLBAR_MIN_THUMB_W),
                                        track_w * 0.5,
                                    );
                                    ((x - (track_x + thumb_w * 0.5))
                                        / (track_w - thumb_w).max(1.0))
                                    .clamp(0.0, 1.0)
                                };
                                self.motion
                                    .launcher
                                    .set_picker_scrollbar_drag_frac(Some(frac));
                                let target = (frac * (count - 1) as f32).round() as usize;
                                if let Some(item) = picker.items.get(target) {
                                    self.launcher_state.select_result_index(item.result_index);
                                }
                                self.dirty_launcher = true;
                                moved = true;
                            } else {
                                let delta = if is_vertical { y - start_pos } else { x - start_pos };
                                let step_px = self.look.dp(56.0).max(24.0);
                                if delta.abs() >= step_px {
                                    let steps = -(delta / step_px) as i32;
                                    if self.launcher_state.step_selection_clamped(steps) {
                                        self.dirty_launcher = true;
                                    }
                                    self.launcher_picker_drag =
                                        Some((if is_vertical { y } else { x }, true, false));
                                    if let Some(launcher) = self.launcher.as_mut() {
                                        launcher.pointer_pos = Some((x, y));
                                    }
                                    return;
                                }
                            }
                            self.launcher_picker_drag = Some((start_pos, moved, scrollbar));
                        }
                    }
                    if let Some(launcher) = self.launcher.as_mut() {
                        launcher.pointer_pos = Some((x, y));
                    }
                    return;
                }
                let next = Self::launcher_hover_target(hit);
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.pointer_pos = Some((x, y));
                    if launcher.hover != next {
                        launcher.hover = next;
                        self.dirty_launcher = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                self.motion.launcher.set_picker_scrollbar(false, false);
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.pointer_pos = None;
                    let changed =
                        launcher.hover.take().is_some() | launcher.pressed.take().is_some();
                    if changed {
                        self.dirty_launcher = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if hit == LauncherHit::Panel && in_search {
                    self.launcher_text_drag = true;
                    self.launcher_text_press(&layout, x);
                    if let Some(launcher) = self.launcher.as_mut() {
                        launcher.pointer_pos = Some((x, y));
                        launcher.hover = None;
                        launcher.pressed = None;
                    }
                    self.dirty_launcher = true;
                    return;
                }
                self.launcher_text_drag = false;
                self.launcher_picker_drag = None;
                self.launcher_last_click = None;
                if let Some(picker) = model.wallpaper_picker.as_ref() {
                    let count = picker.items.len();
                    if count > 1 {
                        let area = layout.picker_area;
                        let px = |v: f32| {
                            self.look
                                .dp(v * LauncherRowMetrics::from_look(&self.look).scale)
                        };
                        let is_vertical = picker.config.scroll_axis == "vertical";
                        let ly = y - offset;
                        let scrollbar_hit = if is_vertical {
                            let band = crate::render::paint::wallpaper_scrollbar_band_vertical(
                                area,
                                layout.panel,
                                &self.look,
                            );
                            if x >= band.x - px(8.0)
                                && x <= band.right() + px(8.0)
                                && ly >= band.y - px(6.0)
                                && ly <= band.bottom() + px(6.0)
                            {
                                let thumb_h = (band.h / count as f32).clamp(
                                    px(crate::render::paint::WALLPAPER_SCROLLBAR_MIN_THUMB_W),
                                    band.h * 0.5,
                                );
                                Some((
                                    ((ly - (band.y + thumb_h * 0.5)) / (band.h - thumb_h).max(1.0))
                                        .clamp(0.0, 1.0),
                                    y,
                                ))
                            } else {
                                None
                            }
                        } else {
                            let track_w = crate::render::paint::wallpaper_scrollbar_track_w(
                                area.w, &self.look,
                            );
                            let track_x = area.cx() - track_w * 0.5;
                            let track_y = crate::render::paint::wallpaper_scrollbar_track_y(
                                area.bottom(),
                                &self.look,
                            );
                            let track_h = px(crate::render::paint::WALLPAPER_SCROLLBAR_TRACK_H);
                            if x >= track_x - px(12.0)
                                && x <= track_x + track_w + px(12.0)
                                && ly >= track_y - px(8.0)
                                && ly <= track_y + track_h + px(8.0)
                            {
                                let thumb_w = (track_w / count as f32).clamp(
                                    px(crate::render::paint::WALLPAPER_SCROLLBAR_MIN_THUMB_W),
                                    track_w * 0.5,
                                );
                                Some((
                                    ((x - (track_x + thumb_w * 0.5))
                                        / (track_w - thumb_w).max(1.0))
                                    .clamp(0.0, 1.0),
                                    x,
                                ))
                            } else {
                                None
                            }
                        };
                        if let Some((frac, start_pos)) = scrollbar_hit {
                            self.motion
                                .launcher
                                .set_picker_scrollbar_drag_frac(Some(frac));
                            let target = (frac * (count - 1) as f32).round() as usize;
                            if let Some(item) = picker.items.get(target) {
                                self.launcher_state.select_result_index(item.result_index);
                            }
                            self.dirty_launcher = true;
                            self.launcher_picker_drag = Some((start_pos, true, true));
                            if let Some(launcher) = self.launcher.as_mut() {
                                launcher.pointer_pos = Some((x, y));
                                launcher.pressed = None;
                            }
                            return;
                        } else if area.contains(x, ly) {
                            self.launcher_picker_drag =
                                Some((if is_vertical { y } else { x }, false, false));
                        }
                    }
                }
                // Lucid `StateLayer` ripples from the press point on tab
                // buttons (never under reduced motion, which `snap` would
                // clear on the next sync anyway).
                if let LauncherHit::Mode(mode) = hit {
                    if !self.motion.reduced {
                        let layout = launcher_layout_for_model(&model, &self.look);
                        let metrics = LauncherRowMetrics::from_look(&self.look);
                        let anim = self.motion.launcher.snapshot();
                        let animated = launcher_animated_mode_tabs(
                            &layout,
                            &self.look,
                            &metrics,
                            model.mode,
                            &anim.tab_expansions,
                        );
                        if let Some((_, rect)) =
                            animated.iter().find(|(candidate, _)| *candidate == mode)
                        {
                            let dx = (x - rect.x).clamp(0.0, rect.w);
                            let dy = (y - offset - rect.y).clamp(0.0, rect.h);
                            self.motion.launcher.start_tab_ripple(
                                mode,
                                dx,
                                dy,
                                self.look.ms(420.0) / 1000.0,
                                self.look.ms(160.0) / 1000.0,
                                self.look.ms(300.0) / 1000.0,
                            );
                        }
                    }
                }
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.pointer_pos = Some((x, y));
                    launcher.pressed = Some(hit);
                    self.dirty_launcher = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if self.launcher_text_drag {
                    self.launcher_text_drag = false;
                    let next = Self::launcher_hover_target(hit);
                    if let Some(launcher) = self.launcher.as_mut() {
                        launcher.pointer_pos = Some((x, y));
                        launcher.hover = next;
                    }
                    self.dirty_launcher = true;
                    return;
                }
                let picker_over = self.launcher_picker_scrollbar_hover(&model, &layout, x, y);
                self.motion.launcher.set_picker_scrollbar_drag_frac(None);
                if self
                    .motion
                    .launcher
                    .set_picker_scrollbar(picker_over, false)
                {
                    self.dirty_launcher = true;
                }
                if let Some((_, moved, _)) = self.launcher_picker_drag.take() {
                    if moved {
                        if let Some(launcher) = self.launcher.as_mut() {
                            launcher.pointer_pos = Some((x, y));
                            launcher.pressed = None;
                        }
                        self.dirty_launcher = true;
                        return;
                    }
                }
                let pressed = self
                    .launcher
                    .as_mut()
                    .and_then(|launcher| launcher.pressed.take());
                let next = Self::launcher_hover_target(hit);
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.pointer_pos = Some((x, y));
                    launcher.hover = next;
                    self.dirty_launcher = true;
                }
                if let (Some(pressed), release) = (pressed, hit) {
                    if pressed == release {
                        match release {
                            LauncherHit::Outside => self.close_launcher(),
                            LauncherHit::Panel => {}
                            LauncherHit::Entry(result_index) => {
                                // Picker cards: a click on a card that is not
                                // current selects it; a click on the current
                                // card applies its wallpaper.
                                let picker_select = self.launcher_state.mode()
                                    == LauncherMode::Wallpapers
                                    && self.launcher_state.selected_result_index()
                                        != Some(result_index);
                                if picker_select {
                                    if self.launcher_state.select_result_index(result_index) {
                                        self.dirty_launcher = true;
                                    }
                                } else if let Some(action) =
                                    self.launcher_state.action_for_result_index(result_index)
                                {
                                    self.launcher_reset_hover();
                                    self.activate_launcher_action(action);
                                }
                            }
                            LauncherHit::EntryRemove(result_index) => {
                                if let Some(LauncherAction::ClipboardCopy { id, .. }) =
                                    self.launcher_state.action_for_result_index(result_index)
                                {
                                    self.launcher_remove_clipboard(&id);
                                }
                            }
                            LauncherHit::Mode(mode) => self.set_launcher_mode(mode),
                            LauncherHit::Home | LauncherHit::Back => {
                                self.set_launcher_mode(LauncherMode::Apps);
                            }
                            LauncherHit::Clear => self.clear_launcher_query(),
                            LauncherHit::ClipboardClear => self.open_confirm_clear_clipboard(),
                            LauncherHit::PowerChip(action) => self.launcher_power_action(action),
                        }
                    }
                }
            }
            PointerEventKind::Axis {
                vertical,
                horizontal,
                ..
            } => {
                if !matches!(hit, LauncherHit::Outside) {
                    // Fractional notches, accumulated: one whole step
                    // per notch, so mouse detents step once and
                    // touchpad micro-events sum instead of each
                    // moving a whole item. Horizontal mode prefers
                    // sideways touchpad swipes when present (the
                    // wheel has no horizontal axis, so vertical
                    // remains the fallback); vertical mode follows
                    // the up/down axis only.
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
                    let vertical_mode =
                        self.launcher_state.options.wallpaper_picker.scroll_axis == "vertical";
                    let effective = if vertical_mode {
                        notches_v
                    } else if notches_h != 0.0 {
                        notches_h
                    } else {
                        notches_v
                    };
                    if effective != 0.0 {
                        let (steps, remainder) =
                            glint::scroll::accumulate_steps(self.launcher_wheel_accum, effective);
                        self.launcher_wheel_accum = remainder;
                        if steps != 0 {
                            if matches!(
                                self.launcher_state.mode(),
                                LauncherMode::Wallpapers | LauncherMode::Clipboard
                            ) {
                                self.launcher_state.step_selection_clamped(steps);
                            } else {
                                self.launcher_state.move_selection(steps);
                            }
                            self.launcher_reset_hover();
                            self.dirty_launcher = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn set_launcher_scale(&mut self, scale: f64) {
        if let Some(launcher) = self.launcher.as_mut() {
            let (w, h) = (launcher.logical_w, launcher.logical_h);
            if (launcher.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(&self.surface_viewports, &self.viewport_applied, launcher.layer.wl_surface(), w, h)
            {
                return;
            }
            launcher.scale = scale;
            apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, launcher.layer.wl_surface(), w, h, scale);
            let device = self.renderer.device();
            if let Some(target) = launcher.target.as_mut() {
                target.resize(device, w, h, scale);
            }
        }
        self.dirty_launcher = true;
    }
}
