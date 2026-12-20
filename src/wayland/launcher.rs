// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher window, search model, actions and input handling.

use super::*;

impl App {

    pub(super) fn launcher_is_visible(&self) -> bool {
        self.launcher
            .as_ref()
            .is_some_and(|launcher| launcher.configured)
    }

    pub(super) fn open_launcher(&mut self) {
        self.close_control_centre();
        self.close_media_dialog();
        self.destroy_screenshot_surface();
        self.launcher_state.reset_query();
        match LauncherUsage::load_default() {
            Ok(usage) => self.launcher_state.set_usage(usage),
            Err(err) => eprintln!("Bwliss: launcher usage unreadable, using defaults: {err}"),
        }
        self.launcher_state.set_environment(
            self.wallpaper_snapshot.current.clone(),
            self.wallpaper_snapshot.theme.clone(),
        );
        self.launcher_state.apply_preferences(&self.look, &self.prefs);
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
                eprintln!("Bwliss: could not create launcher: {err}");
                self.launcher_state.apply_error(err);
                return;
            }
        }
        if let Some(launcher) = self.launcher.as_mut() {
            launcher.hover = None;
            launcher.pressed = None;
            launcher.closing = false;
        }
        self.motion.start_open_launcher(&self.look);
        self.dirty_launcher = true;
        self.dirty_dock = true;
        eprintln!("Bwliss: launcher opened");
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
            self.motion.start_close_launcher();
            self.launcher_focus = false;
            self.launcher_state.set_armed_power(None);
            self.launcher_power_armed_until = None;
            self.dirty_launcher = true;
            eprintln!("Bwliss: launcher closing");
            return;
        }
        self.destroy_launcher_surface();
    }

    pub(super) fn destroy_launcher_surface(&mut self) {
        if let Some(mut launcher) = self.launcher.take() {
            drop(launcher.target.take());
            drop(launcher.layer);
            eprintln!("Bwliss: launcher closed");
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
        let folder = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&self.look.wallpaper_folder)
            .trim()
            .to_owned();
        let (tx, rx) = mpsc::channel();
        self.launcher_wallpapers_rx = Some(rx);
        let spawned = thread::Builder::new()
            .name("bwliss-launcher-wallpapers".to_owned())
            .spawn(move || {
                let candidates = if folder.is_empty() {
                    wallpaper::default_candidates()
                } else {
                    let path = Path::new(&folder);
                    if path.is_absolute() {
                        wallpaper::list_wallpapers_in(path)
                    } else {
                        Vec::new()
                    }
                };
                let _ = tx.send(candidates);
            });
        if let Err(err) = spawned {
            eprintln!("Bwliss: could not start wallpaper discovery: {err}");
        }
    }

    pub(super) fn spawn_launcher_clipboard(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.launcher_clipboard_rx = Some(rx);
        let spawned = thread::Builder::new()
            .name("bwliss-launcher-clipboard".to_owned())
            .spawn(move || {
                let _ = tx.send(load_clipboard_default());
            });
        if let Err(err) = spawned {
            self.launcher_clipboard_rx = None;
            self.launcher_state
                .set_clipboard(Err(format!("cliphist is not installed: {err}")));
        }
    }

    pub(super) fn spawn_launcher_emoji(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.launcher_emoji_rx = Some(rx);
        let spawned = thread::Builder::new()
            .name("bwliss-launcher-emoji".to_owned())
            .spawn(move || {
                let _ = tx.send(load_emoji_default());
            });
        if let Err(err) = spawned {
            self.launcher_emoji_rx = None;
            self.launcher_state
                .set_emoji(Err(format!("emoji data is unavailable: {err}")));
        }
    }

    pub(super) fn poll_launcher_extras(&mut self) {
        if let Some(rx) = self.launcher_wallpapers_rx.take() {
            match rx.try_recv() {
                Ok(list) => {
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
                    self.launcher_state.set_clipboard(result);
                    self.dirty_launcher = true;
                }
                Err(TryRecvError::Empty) => self.launcher_clipboard_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.launcher_state
                        .set_clipboard(Err("cliphist is not installed".to_owned()));
                    self.dirty_launcher = true;
                }
            }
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
        let (tx, rx) = mpsc::channel();
        self.launcher_apps = Some(rx);
        let spawned = thread::Builder::new()
            .name("bwliss-apps".to_owned())
            .spawn(move || {
                let result = AppIndex::discover().map_err(|err| err.to_string());
                let _ = tx.send(result);
            });
        if let Err(err) = spawned {
            self.launcher_apps = None;
            self.launcher_state
                .apply_error(format!("could not start app discovery: {err}"));
        }
    }

    pub(super) fn poll_launcher_apps(&mut self) {
        let Some(rx) = self.launcher_apps.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(mut index)) => {
                files::add_launcher_entry(&mut index);
                eprintln!("Bwliss: launcher loaded {} applications", index.len());
                self.launcher_state.apply_index(index);
                self.dirty_launcher = true;
            }
            Ok(Err(err)) => {
                eprintln!("Bwliss: launcher app discovery failed: {err}");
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
            dock_origin,
            closing: false,
        });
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
            rows.push(LauncherRow {
                result_index,
                name: result.title,
                comment: if result.app_entry.is_some() && !self.look.launcher.app_descriptions {
                    String::new()
                } else {
                    result.subtitle
                },
                icon,
                glyph: result.glyph,
                emoji: result.emoji,
                trailing: result.trailing,
                header: result.header,
                selectable: result.selectable,
            });
        }
        Some(LauncherModel {
            width,
            height,
            query: self.launcher_state.query.clone(),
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
        let outcome = self.launcher.as_mut().and_then(|launcher| {
            launcher
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, &scene))
        });
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_launcher = false;
                self.launcher_render_error = None;
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.launcher_render_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: launcher render failed: {message}");
                    self.launcher_render_error = Some(message);
                }
            }
        }
    }

    pub(super) fn launcher_error(&mut self, message: String) {
        eprintln!("Bwliss: launcher: {message}");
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
            LauncherAction::CopyText(text) => self.launcher_copy_text(&text),
            LauncherAction::FocusWindow(id) => self.launcher_focus_window(&id),
            LauncherAction::AppAction {
                command,
                terminal,
                action_name,
                ..
            } => {
                eprintln!("Bwliss: launcher action {action_name}");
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
                eprintln!("Bwliss: copied launcher text");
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
        match self.dock.focus_client(id) {
            DispatchOutcome::Queued => {
                eprintln!("Bwliss: focusing window {id}");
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
        self.launcher_reset_hover();
        self.sync_launcher_mode_data();
    }

    pub(super) fn clear_launcher_query(&mut self) {
        self.launcher_state.clear_query();
        self.launcher_state.set_armed_power(None);
        self.launcher_power_armed_until = None;
        self.launcher_reset_hover();
        self.sync_launcher_mode_data();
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
                eprintln!("Bwliss: launched {label} (pid {})", child.id());
                self.launched_children.push(child);
                if let Some(entry) = self.launcher_state.entry_for_result(entry_index) {
                    let (app_id, icon, name) = (entry.id.clone(), entry.icon.clone(), entry.name.clone());
                    self.start_launch_bounce(&app_id, &icon, &name);
                }
                self.launcher_state.record_launch(entry_index);
                if let Err(err) = self.launcher_state.usage.save_default() {
                    eprintln!("Bwliss: could not save launcher usage: {err}");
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
        match self.wallpaper.set_wallpaper(&path, SetMode::Auto) {
            Ok(job) => {
                let pid = job.pid();
                self.wallpaper_jobs.push(job);
                self.wallpaper_error = None;
                self.launcher_state.clear_error();
                self.dirty_settings = true;
                eprintln!(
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
            match self.wallpaper.set_wallpaper(&current, SetMode::Auto) {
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
                eprintln!("Bwliss: applying theme {id} (pid {})", child.id());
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
                eprintln!("Bwliss: copied clipboard entry {id}");
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!("Could not copy clipboard entry: {err}")),
        }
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
                eprintln!("Bwliss: removed clipboard entry {id}");
                self.launched_children.push(child);
                self.spawn_launcher_clipboard();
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
                eprintln!("Bwliss: copied emoji {glyph}");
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
                eprintln!("Bwliss: opened {url}");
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
                eprintln!("Bwliss: running command line (pid {})", child.id());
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
                eprintln!("Bwliss: power action {} (pid {})", action.id(), child.id());
                self.launched_children.push(child);
                self.close_launcher();
            }
            Err(err) => self.launcher_error(format!(
                "Could not {}: {err}",
                action.label().to_lowercase()
            )),
        }
    }

    pub(super) fn launcher_key(&mut self, event: &KeyEvent) {
        let mut changed = false;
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
            Keysym::BackSpace => {
                self.launcher_state.backspace();
                changed = true;
            }
            Keysym::Delete => {
                if let Some(action) = self.launcher_state.selected_clipboard_remove() {
                    self.launcher_reset_hover();
                    self.activate_launcher_action(action);
                    return;
                }
            }
            Keysym::Up => {
                self.launcher_state.move_selection(-1);
                changed = true;
            }
            Keysym::Down => {
                self.launcher_state.move_selection(1);
                changed = true;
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
            _ if !self.ctrl_pressed && !self.alt_pressed => {
                if let Some(text) = event.utf8.as_deref() {
                    let before = self.launcher_state.query.clone();
                    self.launcher_state.insert_text(text);
                    changed = self.launcher_state.query != before;
                }
            }
            _ => {}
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
            | LauncherHit::Mode(_)
            | LauncherHit::Home
            | LauncherHit::Back
            | LauncherHit::Clear
            | LauncherHit::PowerChip(_) => Some(hit),
            LauncherHit::Outside | LauncherHit::Panel => None,
        }
    }

    pub(super) fn launcher_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        let Some(model) = self.launcher_model() else {
            return;
        };
        let offset = self
            .launcher
            .as_ref()
            .and_then(LauncherSurface::dock_rect)
            .map_or(0.0, |dock| docked_launcher_offset(&model, dock, &self.look));
        let hit = launcher_hit_look(&model, x, y - offset, &self.look);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let next = Self::launcher_hover_target(hit);
                if let Some(launcher) = self.launcher.as_mut() {
                    if launcher.hover != next {
                        launcher.hover = next;
                        self.dirty_launcher = true;
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(launcher) = self.launcher.as_mut() {
                    let changed =
                        launcher.hover.take().is_some() | launcher.pressed.take().is_some();
                    if changed {
                        self.dirty_launcher = true;
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.pressed = Some(hit);
                    self.dirty_launcher = true;
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let pressed = self
                    .launcher
                    .as_mut()
                    .and_then(|launcher| launcher.pressed.take());
                let next = Self::launcher_hover_target(hit);
                if let Some(launcher) = self.launcher.as_mut() {
                    launcher.hover = next;
                    self.dirty_launcher = true;
                }
                if let (Some(pressed), release) = (pressed, hit) {
                    if pressed == release {
                        match release {
                            LauncherHit::Outside => self.close_launcher(),
                            LauncherHit::Panel => {}
                            LauncherHit::Entry(result_index) => {
                                if let Some(action) =
                                    self.launcher_state.action_for_result_index(result_index)
                                {
                                    self.launcher_reset_hover();
                                    self.activate_launcher_action(action);
                                }
                            }
                            LauncherHit::Mode(mode) => self.set_launcher_mode(mode),
                            LauncherHit::Home | LauncherHit::Back => {
                                self.set_launcher_mode(LauncherMode::Apps);
                            }
                            LauncherHit::Clear => self.clear_launcher_query(),
                            LauncherHit::PowerChip(action) => self.launcher_power_action(action),
                        }
                    }
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                if !matches!(hit, LauncherHit::Outside) {
                    let steps = if vertical.value120 > 0 {
                        1
                    } else if vertical.value120 < 0 {
                        -1
                    } else if vertical.absolute > 0.0 {
                        1
                    } else if vertical.absolute < 0.0 {
                        -1
                    } else {
                        0
                    };
                    if steps != 0 {
                        self.launcher_state.move_selection(steps);
                        self.launcher_reset_hover();
                        self.dirty_launcher = true;
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn set_launcher_scale(&mut self, scale: f64) {
        if let Some(launcher) = self.launcher.as_mut() {
            if (launcher.scale - scale).abs() < f64::EPSILON {
                return;
            }
            launcher.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            launcher.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (launcher.logical_w, launcher.logical_h);
            let device = self.renderer.device();
            if let Some(target) = launcher.target.as_mut() {
                target.resize(device, w, h, scale);
            }
        }
        self.dirty_launcher = true;
    }
}
