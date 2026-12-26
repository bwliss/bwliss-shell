// SPDX-License-Identifier: MPL-2.0
//! Widget board lifecycle, actions, polling and rendering.

use super::*;

fn desktop_keyboard_mode(layer: &LayerSurface) -> KeyboardInteractivity {
    use smithay_client_toolkit::shell::wlr_layer::SurfaceKind;
    match layer.kind() {
        SurfaceKind::Wlr(proxy) if proxy.version() >= 4 => KeyboardInteractivity::OnDemand,
        _ => KeyboardInteractivity::None,
    }
}

/// Moves a file or folder tree: rename when possible, recursive
/// copy + remove across filesystems.
fn move_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        std::os::unix::fs::symlink(&target, dst)?;
    } else if meta.is_dir() {
        copy_dir_recursive(src, dst)?;
    } else {
        std::fs::copy(src, dst)?;
    }
    // Remove the source only once the copy landed.
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(src)
    } else {
        std::fs::remove_file(src)
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let path = entry.path();
        let target = dst.join(entry.file_name());
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            let link = std::fs::read_link(&path)?;
            std::os::unix::fs::symlink(&link, &target)?;
        } else if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn which_program(name: &str) -> bool {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            if dir.join(name).is_file() {
                return true;
            }
        }
    }
    false
}

/// `Name=` of an installed `.desktop` entry, for Open With rows.
fn desktop_entry_name(id: &str) -> Option<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    for root in [
        home.join(".local/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ] {
        let Ok(text) = std::fs::read_to_string(root.join(id)) else {
            continue;
        };
        for line in text.lines() {
            if let Some(name) = line.trim().strip_prefix("Name=") {
                let name = name.trim();
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}

impl App {
    pub(super) fn init_widgets(&mut self) {
        let board = match WidgetBoard::load_default() {
            Ok(board) => board,
            Err(err) => {
                atomical::log_prod!("Bwliss: widgets: {err}");
                return;
            }
        };
        let count = board.instances.len();
        let init_unix = unix_now_secs();
        let mut data = WidgetData::default();
        data.now =
            widgets::DateTime::from_unix(init_unix, widgets::local_utc_offset_minutes(init_unix));
        data.weather = self.weather.clone();
        data.use_24h = self.look.bar.clock_24h;
        data.use_celsius = self.look.units_is_metric();
        if let Some(status) = load_cached_github_for_board(&board) {
            data.github = status;
        }
        data.media = media_from_status(self.status.media.as_ref());
        if let Some(info) = data.media.as_mut() {
            info.accent_rgb = self.media_accent_rgb;
        }
        data.media_art_tint = self.pref_bool("mediaArtTint", true);
        data.battery = battery_from_status(self.status.battery.as_ref());
        let any_seconds = board
            .instances
            .iter()
            .any(|instance| instance.kind == WidgetKind::Clock && instance.opts.seconds);
        let (screen_w, screen_h) = self.screen_logical_size().unwrap_or((1920, 1080));
        let screen_name = self.primary_screen_name();
        let mut adapter = WidgetAdapter::new();
        let mut animator = MediaAnimator::new();
        animator.advance(
            0.0,
            data.media.as_ref(),
            &self.look,
            self.motion.reduced,
            media_progress_enabled(&board),
        );
        let probe = adapter.paint_draw_lists_animated(
            &board,
            &data,
            &self.theme,
            &self.look,
            screen_w as f32,
            screen_h as f32,
            &screen_name,
            true,
            animator.paint_animation(),
        );
        if !has_visible_draws(&probe) {
            // The desktop field still exists with nothing placed: the
            // empty-desktop menu and widget panel need a surface to open
            // from even on an empty board (Lucid's Desktop layer).
            atomical::log_prod!(
                "Bwliss: widgets: {count} configured, none visible on this screen; desktop field only"
            );
        }
        let now = Instant::now();
        let poll = WidgetPollState::new(now, init_unix, any_seconds, widget_weather_stamp());
        let mut sampler = SystemSampler::new();
        data.system = sampler.sample();
        // One-shot fills for the newer kinds (scans are not repeated on the
        // poll tick; they refresh next launch).
        data.thermal = widgets::ThermalInfo::from_system(&data.system);
        let wifi_hide_name = self
            .prefs
            .extra
            .get("wifiHideName")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        data.network = network_from_status(self.status.network.as_ref(), wifi_hide_name);
        {
            let dark_mode = self
                .prefs
                .extra
                .get("colorMode")
                .and_then(serde_json::Value::as_str)
                .map_or(true, |mode| mode != "light");
            data.toggles = toggles_from_status(
                &self.status,
                self.notify_snapshot.dnd,
                self.idle.config.keep_awake,
                dark_mode,
                false,
                wifi_hide_name,
            );
        }
        if board
            .instances
            .iter()
            .any(|i| i.kind == WidgetKind::Shortcuts)
        {
            if let Ok(pinned) = bwliss_shell::dock::load_pinned_default() {
                data.shortcuts = shortcuts_from_pinned(&pinned);
            }
        }
        if board.instances.iter().any(|i| i.kind == WidgetKind::Games) {
            let (found, games) = widgets::scan_steam_library();
            data.games_found = found;
            data.games = games;
        }
        if board.instances.iter().any(|i| i.kind == WidgetKind::Photo) {
            let mut seen_sources: Vec<String> = Vec::new();
            let mut photos: Vec<widgets::PhotoItem> = Vec::new();
            for inst in &board.instances {
                if inst.kind != WidgetKind::Photo {
                    continue;
                }
                if seen_sources.contains(&inst.opts.photo_source) {
                    continue;
                }
                seen_sources.push(inst.opts.photo_source.clone());
                if let Some(folder) = widgets::photo_folder(&inst.opts.photo_source) {
                    for item in widgets::scan_photos(&folder) {
                        if !photos.iter().any(|p| p.path == item.path) {
                            photos.push(item);
                        }
                    }
                }
            }
            data.photos = photos;
        }
        if board.instances.iter().any(|i| i.kind == WidgetKind::Fetch) {
            data.fetch = Some(widgets::sample_fetch_info(&data.system));
        }
        data.frame_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        atomical::log_prod!("Bwliss: widgets loaded {count} widget(s) from config");
        self.widgets = Some(WidgetRuntime {
            board,
            data,
            adapter,
            animator,
            poll,
            sampler,
            scene: Scene::new([0.0, 0.0, 0.0, 0.0]),
            toolbar_scene: Scene::new([0.0, 0.0, 0.0, 0.0]),
            overlay_scene: Scene::new([0.0, 0.0, 0.0, 0.0]),
            panel_pages_scene: Scene::new([0.0, 0.0, 0.0, 0.0]),
            panel_top_scene: Scene::new([0.0; 4]),
            popup_scene: Scene::new([0.0; 4]),
            selection_scene: Scene::new([0.0; 4]),
            surface_sheet_chrome: Scene::new([0.0; 4]),
            surface_sheet_body: Scene::new([0.0; 4]),
            surface_sheet_popup: Scene::new([0.0; 4]),
            scene_valid: false,
            hidden: false,
        });
        self.dirty_widgets = true;
        if let Err(err) = self.create_widget_surface() {
            atomical::log_error!("Bwliss: could not create widget layer surface: {err}");
            self.widgets = None;
            self.widget_surface = None;
            self.widget_sheets_surface = None;
            self.widget_popup_surface = None;
            self.widget_selection_surface = None;
            self.dirty_widgets = false;
        }
    }

    fn make_widget_surface(
        &mut self,
        namespace: &'static str,
        layer_kind: Layer,
    ) -> Result<WidgetSurface, String> {
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        self.track_fractional_surface(&wl_surface);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            layer_kind,
            Some(namespace),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_margin(0, 0, 0, 0);
        // Lucid's ExclusionMode.Ignore maps to -1: full-screen layer that
        // reserves nothing and never shrinks other layers into bar/dock strips.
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
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((1920, 1080));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        Ok(WidgetSurface {
            lifted: false,
            lift_target: false,
            keyboard_focused: false,
            keyboard_mode: KeyboardInteractivity::None,
            focus_nudge: false,
            input_rects: Vec::new(),
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
        })
    }

    pub(super) fn create_widget_surface(&mut self) -> Result<(), String> {
        // Desktop widgets on Bottom; sheets (panel/menus/toolbar) on
        // their own Overlay surface so KitWM frosts the widgets behind
        // them instead of them compositing sharp-on-sharp in one buffer.
        let widgets = self.make_widget_surface(WIDGET_LAYER_NAMESPACE, Layer::Bottom)?;
        self.widget_surface = Some(widgets);
        let sheets = self.make_widget_surface(WIDGET_SHEETS_LAYER_NAMESPACE, Layer::Overlay)?;
        self.widget_sheets_surface = Some(sheets);
        let popups = self.make_widget_surface(WIDGET_POPUP_LAYER_NAMESPACE, Layer::Overlay)?;
        self.widget_popup_surface = Some(popups);
        // Marquee-only surface; KitWM hardcodes this namespace no-blur.
        // Mapped last on Overlay so it stacks above the sheets, and its
        // input region stays empty (make_widget_surface sets none).
        let selection =
            self.make_widget_surface(WIDGET_SELECTION_LAYER_NAMESPACE, Layer::Overlay)?;
        self.widget_selection_surface = Some(selection);
        self.dirty_widgets = true;
        Ok(())
    }

    pub(super) fn activate_widget_action(
        &mut self,
        uid: String,
        action: bwliss_shell::widget_paint::WidgetAction,
    ) {
        use bwliss_shell::widget_paint::WidgetAction;
        match action {
            WidgetAction::Clock | WidgetAction::Glance => {
                self.open_clock_dialog();
            }
            WidgetAction::Weather => {
                let location = WeatherLocation::from_prefs_extra(&self.prefs.extra);
                self.weather_fetcher.request(&location);
                self.open_clock_dialog();
            }
            WidgetAction::SystemMetric(_) => {
                self.open_control_centre();
            }
            WidgetAction::GithubProfile => {
                if let Some(widgets) = self.widgets.as_ref() {
                    if crate::widget_layer::open_github_profile(&uid, &widgets.board) {
                        atomical::log_prod!("Bwliss: opened GitHub profile from widget {uid}");
                    }
                }
            }
            WidgetAction::GithubEditUser => {
                // The inline field normally takes focus at press time; this
                // is only a fallback for clicks that slip past routing.
                if let Some(anchor) = self.widget_card_center(&uid) {
                    let route = if let Some(widgets) = self.widgets.as_mut() {
                        widgets
                            .adapter
                            .input
                            .open_menu(&mut widgets.board, &uid, anchor)
                    } else {
                        Default::default()
                    };
                    self.apply_widget_route(&route);
                    self.sync_widget_surface_mode();
                }
            }
            WidgetAction::GithubDay { .. } => {}
            WidgetAction::Card => {}
            WidgetAction::Toggle(key) => {
                self.widget_toggle(key);
            }
            WidgetAction::TodoToggle(at) => {
                self.widget_todo_apply(&uid, at, false);
            }
            WidgetAction::TodoLater(at) => {
                self.widget_todo_apply(&uid, at, true);
            }
            WidgetAction::TodoDelete(at) => {
                self.widget_todo_delete(&uid, at);
            }
            WidgetAction::TodoFocusPrev => {
                let reduced = self.motion.reduced;
                if let Some(widgets) = self.widgets.as_mut() {
                    if let Some(inst) = widgets.board.instance(&uid) {
                        let open = inst.opts.todo_items.iter().filter(|it| !it.done).count();
                        widgets
                            .adapter
                            .todo_anims
                            .entry(uid.clone())
                            .or_default()
                            .step_focus(-1, open, reduced);
                    }
                }
                self.mark_widgets_dirty();
            }
            WidgetAction::TodoFocusNext => {
                let reduced = self.motion.reduced;
                if let Some(widgets) = self.widgets.as_mut() {
                    if let Some(inst) = widgets.board.instance(&uid) {
                        let open = inst.opts.todo_items.iter().filter(|it| !it.done).count();
                        widgets
                            .adapter
                            .todo_anims
                            .entry(uid.clone())
                            .or_default()
                            .step_focus(1, open, reduced);
                    }
                }
                self.mark_widgets_dirty();
            }
            WidgetAction::TodoFocusTrack => {}
            // Inline fields take focus at press time in routing; a release
            // that slips past simply keeps the stored text/draft as-is.
            WidgetAction::NotesEdit | WidgetAction::TodoAdd => {}
            WidgetAction::GameLaunch(index) => {
                self.widget_game_launch(&uid, index);
            }
            WidgetAction::ShortcutLaunch(index) => {
                self.widget_shortcut_launch(index);
            }
            WidgetAction::SearchMode(mode) => {
                self.open_launcher();
                let query = crate::widget_layer::launcher_query_for_search_mode(mode);
                if !query.is_empty() {
                    self.launcher_state.set_query(query.to_string());
                }
            }
            WidgetAction::OpenPalette => self.open_desktop_palette(),
            WidgetAction::PaletteCopy(id) => {
                self.widget_palette_copy(id);
            }
            WidgetAction::PhoneAction(key) => {
                self.widget_phone_action(&uid, key);
            }
            WidgetAction::TimerPreset(mins) => {
                let now = self.clock_now();
                self.clock_state.activate(
                    ClockHit::TimerPreset(u64::from(mins) * 60),
                    now,
                    self.motion.reduced,
                );
                self.clock_state
                    .activate(ClockHit::TimerPrimary, now, self.motion.reduced);
                self.sync_widget_status();
                self.mark_widgets_dirty();
            }
            WidgetAction::TimerControl(control) => {
                let hit = match control {
                    "lap" => Some(ClockHit::SwLap),
                    "reset" => Some(ClockHit::SwReset),
                    _ => None,
                };
                if let Some(hit) = hit {
                    self.clock_state
                        .activate(hit, self.clock_now(), self.motion.reduced);
                    self.sync_widget_status();
                    self.mark_widgets_dirty();
                } else {
                    atomical::log_warn_i!("Bwliss: unknown timer control {control}");
                }
            }
            WidgetAction::PhotoNext => {
                self.widget_photo_next(&uid);
            }
        }
    }

    pub(super) fn spawn_detached(&mut self, argv: &[String], what: &str) -> bool {
        match Self::spawn_application(argv, false) {
            Ok(child) => {
                atomical::log_prod!("Bwliss: {what} (pid {})", child.id());
                self.launched_children.push(child);
                true
            }
            Err(err) => {
                atomical::log_error!("Bwliss: could not {what}: {err}");
                false
            }
        }
    }

    pub(super) fn spawn_wl_copy(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut command = ProcessCommand::new("wl-copy");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    if stdin.write_all(text.as_bytes()).is_err() {
                        atomical::log_error!("Bwliss: wl-copy write failed");
                        return false;
                    }
                }
                self.launched_children.push(child);
                true
            }
            Err(err) => {
                atomical::log_error!("Bwliss: wl-copy unavailable: {err}");
                false
            }
        }
    }

    pub(super) fn widget_toggle_on(&self, key: &str) -> Option<bool> {
        self.widgets.as_ref().and_then(|widgets| {
            widgets
                .data
                .toggles
                .iter()
                .find(|toggle| toggle.key == key)
                .map(|toggle| toggle.on)
        })
    }

    pub(super) fn widget_toggle(&mut self, key: &str) {
        match key {
            "wifi" => {
                let on = self
                    .widget_toggle_on(key)
                    .unwrap_or_else(|| self.status.wifi_enabled.unwrap_or(false));
                let _ = status::send_radio_command(status::RadioCommand::Wifi(!on));
            }
            "bluetooth" => {
                let on = self
                    .widget_toggle_on(key)
                    .unwrap_or_else(|| self.status.bluetooth.as_ref().is_some_and(|bt| bt.powered));
                let _ = status::send_radio_command(status::RadioCommand::Bluetooth(!on));
            }
            "dnd" => {
                let desired = !self.notify_snapshot.dnd;
                self.save_notification_setting(
                    crate::render::paint::NotificationSetting::DoNotDisturb,
                    desired.into(),
                );
            }
            "awake" => {
                let value = !self.idle.config.keep_awake;
                self.save_look_preference("idleKeepAwake", serde_json::Value::Bool(value));
            }
            "dark" => {
                let dark = self
                    .prefs
                    .extra
                    .get("colorMode")
                    .and_then(serde_json::Value::as_str)
                    .map_or(true, |mode| mode != "light");
                self.save_look_preference(
                    "colorMode",
                    serde_json::Value::String(if dark { "light" } else { "dark" }.to_owned()),
                );
            }
            "nightlight" => {
                let (active, temperature) = self
                    .control_centre
                    .as_ref()
                    .map(|surface| {
                        (
                            surface.state.night_light_active,
                            surface.state.night_light_temperature,
                        )
                    })
                    .unwrap_or((false, 4000));
                let ok = spawn_control_centre_command(&ControlCentreCommand::SetNightLight {
                    active: !active,
                    temperature_k: temperature,
                });
                if !ok {
                    atomical::log_error!("Bwliss: night light toggle failed to start");
                }
            }
            "sound" => {
                let on = self.widget_toggle_on(key).unwrap_or(false);
                let ok = spawn_control_centre_command(&ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSink,
                    muted: on,
                });
                if !ok {
                    atomical::log_error!("Bwliss: sound toggle failed to start");
                }
            }
            "mic" => {
                let on = self.widget_toggle_on(key).unwrap_or(false);
                let ok = spawn_control_centre_command(&ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSource,
                    muted: on,
                });
                if !ok {
                    atomical::log_error!("Bwliss: microphone toggle failed to start");
                }
            }
            other => {
                atomical::log_warn_i!("Bwliss: unknown widget toggle {other}");
                return;
            }
        }
        self.sync_widget_status();
        self.mark_widgets_dirty();
    }

    pub(super) fn widget_todo_apply(&mut self, uid: &str, at: usize, later: bool) {
        let items = match self
            .widgets
            .as_ref()
            .and_then(|widgets| widgets.board.instance(uid))
            .map(|inst| inst.opts.todo_items.clone())
        {
            Some(items) => items,
            None => return,
        };
        let next = if later {
            crate::widget_layer::todo_later(items, at)
        } else {
            crate::widget_layer::todo_toggled(items, at)
        };
        let Some(next) = next else {
            return;
        };
        let text = bwliss_shell::widgets::todo_items_to_opt(&next);
        let route = if let Some(widgets) = self.widgets.as_mut() {
            let changed = widgets.board.set_option(uid, "items", &text);
            crate::widget_layer::RouteResult {
                board_changed: changed,
                consumed: true,
                ..Default::default()
            }
        } else {
            Default::default()
        };
        self.apply_widget_route(&route);
    }

    pub(super) fn widget_todo_delete(&mut self, uid: &str, at: usize) {
        let mut items = match self
            .widgets
            .as_ref()
            .and_then(|widgets| widgets.board.instance(uid))
            .map(|inst| inst.opts.todo_items.clone())
        {
            Some(items) => items,
            None => return,
        };
        if at >= items.len() {
            return;
        }
        items.remove(at);
        let text = bwliss_shell::widgets::todo_items_to_opt(&items);
        let route = if let Some(widgets) = self.widgets.as_mut() {
            let changed = widgets.board.set_option(uid, "items", &text);
            crate::widget_layer::RouteResult {
                board_changed: changed,
                consumed: true,
                ..Default::default()
            }
        } else {
            Default::default()
        };
        self.apply_widget_route(&route);
    }

    pub(super) fn widget_game_launch(&mut self, uid: &str, index: usize) {
        let (game, game_mode) = match self.widgets.as_ref() {
            Some(widgets) => {
                let Some(inst) = widgets.board.instance(uid) else {
                    return;
                };
                let ordered = bwliss_shell::widgets::games_ordered(
                    &widgets.data.games,
                    inst.opts.games_by_name,
                );
                let Some(game) = ordered.get(index).cloned() else {
                    return;
                };
                (game, inst.opts.game_mode_on_launch)
            }
            None => return,
        };
        if game_mode {
            let run = self
                .prefs
                .extra
                .get("gameModeOnRun")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            match run {
                Some(run) => {
                    let argv = vec!["bash".to_string(), "-c".to_string(), run];
                    let _ = self.spawn_detached(&argv, "game mode setup");
                }
                None => {
                    atomical::log_prod!(
                        "Bwliss: game mode requested for {} but no gameModeOnRun is configured",
                        game.name
                    );
                }
            }
        }
        let argv = vec![
            "steam".to_string(),
            format!("steam://rungameid/{}", game.id),
        ];
        if self.spawn_detached(&argv, &format!("launch game {}", game.name)) {
            atomical::log_prod!("Bwliss: launched game {} ({})", game.name, game.id);
        }
    }

    pub(super) fn widget_shortcut_launch(&mut self, index: usize) {
        let pinned = match bwliss_shell::dock::load_pinned_default() {
            Ok(pinned) => pinned,
            Err(err) => {
                atomical::log_error!("Bwliss: could not load pinned apps for shortcut: {err}");
                return;
            }
        };
        let Some(app) = pinned.get(index).cloned() else {
            atomical::log_prod!("Bwliss: shortcut index {index} out of range");
            return;
        };
        if app.app_id == files::APP_ID || app.id == files::APP_ID {
            self.motion.bounce_dock(&app.id);
            self.handle_command(Command::FilesOpen);
            self.dirty_dock = true;
            return;
        }
        if app.command.is_empty() {
            atomical::log_prod!("Bwliss: shortcut {} has no launch command", app.name);
            return;
        }
        self.motion.bounce_dock(&app.id);
        self.start_launch_bounce(&app.id, &app.icon, &app.name);
        if self.spawn_detached(&app.command, &format!("launch {}", app.name)) {
            self.dirty_dock = true;
        }
    }

    pub(super) fn widget_palette_copy(&mut self, id: usize) {
        let theme = *self.motion.theme();
        let Some(hex) = crate::widget_layer::palette_hex_for(&theme, id) else {
            atomical::log_warn_i!("Bwliss: unknown palette colour id {id}");
            return;
        };
        if self.spawn_wl_copy(&hex) {
            atomical::log_prod!("Bwliss: copied palette colour {hex}");
            self.mark_widgets_dirty();
        }
    }

    pub(super) fn widget_photo_next(&mut self, uid: &str) {
        let next = {
            let Some(widgets) = self.widgets.as_mut() else {
                return;
            };
            let Some(inst) = widgets.board.instance(uid).cloned() else {
                return;
            };
            let count = widgets.data.photos.len();
            let now = widgets.data.now.naive_unix_seconds();
            let current = widgets.adapter.input.photo_next.get(uid).copied();
            match crate::widget_layer::next_photo_index(
                count,
                now,
                inst.opts.photo_every_mins,
                current,
            ) {
                Some(next) => next,
                None => return,
            }
        };
        if let Some(widgets) = self.widgets.as_mut() {
            widgets
                .adapter
                .input
                .photo_next
                .insert(uid.to_string(), next);
        }
        self.mark_widgets_dirty();
    }

    pub(super) fn widget_phone_action(&mut self, uid: &str, key: &str) {
        let device = self
            .widgets
            .as_ref()
            .and_then(|widgets| widgets.board.instance(uid))
            .map(|inst| inst.opts.device_id.trim().to_string())
            .filter(|device| !device.is_empty());
        let Some(device) = device else {
            atomical::log_prod!("Bwliss: phone action {key} skipped: no device selected");
            return;
        };
        if !device
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            atomical::log_error!("Bwliss: phone action {key} skipped: invalid device id");
            return;
        }
        let cli = |extra: &[&str]| -> Vec<String> {
            let mut argv = vec![
                "kdeconnect-cli".to_string(),
                "-d".to_string(),
                device.clone(),
            ];
            argv.extend(extra.iter().map(|arg| arg.to_string()));
            argv
        };
        match key {
            "ring" => {
                let _ = self.spawn_detached(&cli(&["--ring"]), "ring phone");
            }
            "clipboard" => {
                let _ = self.spawn_detached(&cli(&["--send-clipboard"]), "send clipboard to phone");
            }
            "ping" => {
                let _ = self.spawn_detached(
                    &cli(&["--ping", "--ping-msg", "Ping from Bwliss"]),
                    "ping phone",
                );
            }
            "browse" => {
                let argv = vec![
                    "bash".to_string(),
                    "-c".to_string(),
                    "kdeconnect-cli -d \"$1\" --mount >/dev/null 2>&1; \
                     mp=$(kdeconnect-cli -d \"$1\" --get-mount-point 2>/dev/null); \
                     if [ -n \"$mp\" ]; then xdg-open \"$mp\"; fi"
                        .to_string(),
                    "bwliss-phone".to_string(),
                    device,
                ];
                let _ = self.spawn_detached(&argv, "browse phone files");
            }
            "share" => {
                let device = device.clone();
                let picker_bin = std::env::current_exe()
                    .ok()
                    .map(|p| p.with_file_name("bwliss-files"))
                    .filter(|p| p.is_file())
                    .unwrap_or_else(|| PathBuf::from("bwliss-files"));
                atomical::io_pool().submit(move || {
                    let out = ProcessCommand::new(&picker_bin)
                        .args(["--chooser", "--multiple", "--title", "Send to phone"])
                        .output()
                        .or_else(|_| {
                            ProcessCommand::new("zenity")
                                .args(["--file-selection", "--multiple", "--title=Send to phone"])
                                .output()
                        });
                    let Ok(out) = out else {
                        atomical::log_error!("Bwliss: could not start phone file picker");
                        return;
                    };
                    if !out.status.success() {
                        return;
                    }
                    let text = String::from_utf8_lossy(&out.stdout);
                    for path in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                        let _ = ProcessCommand::new("kdeconnect-cli")
                            .args(["-d", &device, "--share", path])
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn();
                    }
                });
            }
            other => {
                atomical::log_warn_i!("Bwliss: unknown phone action {other}");
            }
        }
    }

    pub(super) fn widget_card_center(&self, uid: &str) -> Option<(f32, f32)> {
        let surface = self.widget_surface.as_ref()?;
        let widgets = self.widgets.as_ref()?;
        let layout = widgets.board.layout_of(
            widgets.board.instance(uid)?,
            surface.logical_w as f32,
            surface.logical_h as f32,
            1.0,
        );
        Some((layout.x + layout.w * 0.5, layout.y + layout.h * 0.5))
    }

    pub(super) fn finish_widget_edit(&mut self) {
        let mut route = crate::widget_layer::RouteResult::default();
        if let Some(widgets) = self.widgets.as_mut() {
            let cancelled = widgets.adapter.input.cancel_text_now();
            route.board_changed |= cancelled.board_changed;
            route.actions.extend(cancelled.actions);
            // The panel is its own sheet: Done ends edit mode, the panel
            // stays for its own Done/close (Lucid `Edit.exit`).
            widgets.adapter.input.close_menu();
            widgets.adapter.input.close_desktop_menu();
            widgets.adapter.disable_edit_mode(&mut widgets.board);
        }
        self.end_surface_edit();
        self.dirty_bar = true;
        self.dirty_dock = true;
        self.apply_widget_route(&route);
        self.sync_widget_surface_mode();
        self.mark_widgets_dirty();
    }

    pub(super) fn output_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .output_state
            .outputs()
            .filter_map(|output| self.output_state.info(&output))
            .filter_map(|info| info.name.clone())
            .collect();
        if names.is_empty() {
            let primary = self.primary_screen_name();
            if !primary.is_empty() {
                names.push(primary);
            }
        }
        names
    }

    pub(super) fn pref_bool(&self, key: &str, default: bool) -> bool {
        self.prefs
            .extra
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(default)
    }

    /// Pushes the persisted widget behaviour preferences into the input
    /// state (snap and pin-all take live effect only when they change).
    pub(super) fn sync_widget_behaviors(&mut self) {
        let values = [
            self.pref_bool("widgetsSnap", true),
            self.pref_bool("widgetsPinAll", false),
            self.pref_bool("widgetsHideFullscreen", false),
        ];
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.behaviors = values;
            if widgets.adapter.input.edit_state().snap_enabled != values[0] {
                widgets
                    .adapter
                    .input
                    .edit_state_mut()
                    .set_snap_enabled(values[0]);
            }
            if widgets.adapter.input.edit_state().lock_all != values[1] {
                widgets
                    .adapter
                    .input
                    .edit_state_mut()
                    .set_lock_all(values[1]);
            }
        }
    }

    pub(super) fn widget_sheets_open(&self) -> bool {
        self.widgets.as_ref().is_some_and(|widgets| {
            widgets.adapter.input.panel_up()
                || self.surface_sheet_open()
                || widgets.adapter.input.menu.is_some()
                || widgets.adapter.input.desktop_menu.open
                || widgets.adapter.input.text_editing()
        })
    }

    /// Fullscreen + Hide-for-fullscreen hides the board (sheets aside).
    pub(super) fn widget_fs_hidden(&self) -> bool {
        let hide = self
            .widgets
            .as_ref()
            .is_some_and(|widgets| widgets.adapter.input.behaviors[2]);
        hide && self.fullscreen_active && !self.widget_sheets_open()
    }

    /// Lifts the widget surface to the overlay (and grabs keys) while any
    /// sheet, the panel, text editing or immersive edit is up; otherwise
    /// it rests at Bottom, below ordinary windows.
    pub(super) fn sync_widget_surface_mode(&mut self) {
        let (want_lifted, has_icon_focus) = match self.widgets.as_ref() {
            Some(widgets) => {
                let input = &widgets.adapter.input;
                (
                    input.immersive()
                        || self.surface_sheet_open()
                        || input.menu.is_some()
                        || input.desktop_menu.open
                        || input.icon_confirm.is_some()
                        || input.text_editing(),
                    !input.icons_hidden
                        && (input.icon_hover.is_some() || !input.icon_selected.is_empty()),
                )
            }
            None => return,
        };
        let Some(surface) = self.widget_surface.as_mut() else {
            return;
        };
        if surface.lift_target != want_lifted {
            surface.lift_target = want_lifted;
        }
        let keyboard = if want_lifted {
            KeyboardInteractivity::Exclusive
        } else if has_icon_focus {
            desktop_keyboard_mode(&surface.layer)
        } else {
            KeyboardInteractivity::None
        };
        if surface.lifted == want_lifted {
            if surface.keyboard_mode != keyboard {
                surface.layer.set_keyboard_interactivity(keyboard);
                surface.keyboard_mode = keyboard;
                surface.layer.commit();
            }
            return;
        }
        let lifting = !surface.lifted && want_lifted;
        surface.lifted = want_lifted;
        surface.layer.set_layer(if want_lifted {
            Layer::Overlay
        } else {
            Layer::Bottom
        });
        surface.layer.set_keyboard_interactivity(keyboard);
        surface.keyboard_mode = keyboard;
        if lifting {
            // Some compositors (KitWM) hand focus to an Exclusive layer on
            // configure ack, not merely on a keyboard-interactivity commit.
            // Nudge the computed size by 1px so a configure is issued; the
            // configure handler ignores the transient size and restores the
            // margin, keeping the surface's real geometry unchanged.
            surface.layer.set_margin(0, 1, 0, 0);
            surface.focus_nudge = true;
        } else if !want_lifted && surface.focus_nudge {
            surface.layer.set_margin(0, 0, 0, 0);
        }
        surface.layer.commit();
    }

    pub(super) fn apply_widget_route(&mut self, route: &crate::widget_layer::RouteResult) {
        use crate::widget_layer::UiAction;
        if let Some(copy) = &route.clipboard_copy {
            self.clipboard_copy_text(copy);
        }
        if route.board_changed {
            if let Some(widgets) = self.widgets.as_mut() {
                if let Err(err) = widgets.adapter.save_board(&widgets.board) {
                    atomical::log_error!("Bwliss: could not save widget layout: {err}");
                }
            }
            // Board edits are the lifecycle signal for the dock
            // visualiser strip: adding a desktop visualiser widget
            // suppresses the strip, removing the last one brings it
            // back (when its pref is on) — immediately, no polling.
            self.sync_dock_visualiser();
        }
        for action in &route.actions {
            match action {
                UiAction::OpenSettings(slug) => self.open_settings(Some(slug)),
                UiAction::SurfaceOptions(slug) => self.open_surface_edit_options(slug),
                UiAction::SurfaceUndo => self.restore_surface_edit(false),
                UiAction::SurfaceRevert => self.restore_surface_edit(true),
                UiAction::Screenshot => self.open_screenshot(),
                UiAction::LauncherQuery(query) => {
                    self.open_launcher();
                    self.launcher_state.set_query(query.to_string());
                }
                UiAction::GithubUserCommitted(user) => {
                    if let Some(widgets) = self.widgets.as_mut() {
                        widgets.adapter.request_github(user);
                    }
                }
                UiAction::ExitImmersive => self.finish_widget_edit(),
                UiAction::OpenDesktopPath(path) => {
                    let item = bwliss_shell::desktop_icons::DesktopIconItem {
                        key: String::new(),
                        label: String::new(),
                        kind: bwliss_shell::desktop_icons::IconKind::File,
                        path: path.clone(),
                        folder: path.is_dir(),
                        glyph: "folder",
                        trash_count: 0,
                    };
                    self.open_desktop_icon(&item);
                }
                UiAction::OpenDesktopTrash => {
                    let home = std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("/"));
                    let data = std::env::var_os("XDG_DATA_HOME")
                        .filter(|value| !value.is_empty())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| home.join(".local/share"));
                    self.open_files_at(&data.join("Trash/files"));
                }
                UiAction::CopyDesktopPath(path) => {
                    self.clipboard_copy_text(&path.to_string_lossy());
                }
                UiAction::TrashDesktopPath(path) => {
                    self.trash_desktop_paths(std::slice::from_ref(path));
                }
                UiAction::DeleteDesktopForever(paths) => {
                    self.remove_desktop_paths(paths);
                }
                UiAction::MoveDesktopPaths(paths, dest, dest_key) => {
                    self.move_desktop_paths(paths, &dest, &dest_key);
                }
                UiAction::OpenDesktopWith(paths, launcher) => {
                    self.open_desktop_with(paths, &launcher);
                }
                UiAction::EmptyDesktopTrash => self.empty_desktop_trash(),
                UiAction::BehaviorToggle(key) => {
                    let key: &'static str = key;
                    let index = ["widgetsSnap", "widgetsPinAll", "widgetsHideFullscreen"]
                        .iter()
                        .position(|candidate| *candidate == key);
                    let value = index
                        .and_then(|index| {
                            self.widgets
                                .as_ref()
                                .map(|widgets| widgets.adapter.input.behaviors[index])
                        })
                        .unwrap_or(false);
                    self.save_look_preference(key, serde_json::Value::Bool(value));
                }
            }
        }
    }

    pub(super) fn desktop_menu_rows(&self) -> Vec<crate::widget_layer::DesktopRow> {
        use crate::widget_layer::DesktopRow;
        let edit_active = self
            .widgets
            .as_ref()
            .is_some_and(|widgets| widgets.adapter.input.edit_active());
        let has_custom_icons = self
            .widgets
            .as_ref()
            .is_some_and(|widgets| !widgets.adapter.input.icon_positions.is_empty());
        let mut rows = vec![
            DesktopRow::new("widgets", "Widgets", "widgets"),
            DesktopRow::new("wallpaper", "Change Wallpaper", "wallpaper"),
            DesktopRow::new("theme", "Change Theme", "palette"),
            DesktopRow::new(
                "editMode",
                if edit_active {
                    "Done Editing"
                } else {
                    "Edit Desktop"
                },
                if edit_active { "check" } else { "edit" },
            )
            .with_divider(),
            DesktopRow::new("newFolder", "New Folder", "create_new_folder"),
            DesktopRow::new("selectAllIcons", "Select All", "select_all"),
            DesktopRow::new("openDesktop", "Open Desktop in Files", "folder_open"),
            DesktopRow::new("desktopTerminal", "Open in Terminal", "terminal").with_divider(),
            DesktopRow::new("screenshot", "Take a Screenshot", "camera").with_divider(),
            DesktopRow::new("settings", "Settings", "settings").with_divider(),
            DesktopRow::new("session", "Session", "power_settings_new"),
        ];
        if has_custom_icons {
            rows.push(DesktopRow::new(
                "arrangeIcons",
                "Arrange Icons",
                "grid_view",
            ));
        }
        rows
    }

    pub(super) fn execute_desktop_action(&mut self, id: &str) {
        if let Some(app) = id.strip_prefix("iconOpenWith:") {
            if let Some(item) = self.desktop_icon_menu_item() {
                let path = item.path.clone();
                let app = app.to_owned();
                let _ = atomical::spawn_named("bwliss-open-with".to_owned(), move || {
                        let _ = ProcessCommand::new("gio")
                            .arg("launch")
                            .arg(&app)
                            .arg("--")
                            .arg(&path)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                    });
            }
            return;
        }
        match id {
            "widgets" => {
                self.save_look_preference("widgetsEnabled", serde_json::Value::Bool(true));
                let Some((w, h)) = self
                    .widget_surface
                    .as_ref()
                    .map(|s| (s.logical_w as f32, s.logical_h as f32))
                else {
                    return;
                };
                let primary = self.primary_screen_name();
                let route = if let Some(widgets) = self.widgets.as_mut() {
                    widgets
                        .adapter
                        .input
                        .open_panel(&mut widgets.board, w, h, &primary)
                } else {
                    Default::default()
                };
                self.apply_widget_route(&route);
                self.sync_widget_surface_mode();
                self.mark_widgets_dirty();
            }
            "wallpaper" => {
                self.open_launcher();
                self.launcher_state.set_query(">wallpaper");
            }
            "theme" => {
                self.open_launcher();
                self.launcher_state.set_query(">theme");
            }
            "editMode" => {
                let active = self
                    .widgets
                    .as_ref()
                    .is_some_and(|widgets| widgets.adapter.input.edit_active());
                if active {
                    self.finish_widget_edit();
                } else if let Some(widgets) = self.widgets.as_mut() {
                    let Some(surface) = self.widget_surface.as_ref() else {
                        return;
                    };
                    widgets.adapter.enable_edit_mode(
                        &widgets.board,
                        surface.logical_w as f32,
                        surface.logical_h as f32,
                    );
                    self.sync_widget_surface_mode();
                    self.mark_widgets_dirty();
                }
            }
            "arrangeIcons" => {
                let dims = self
                    .widget_surface
                    .as_ref()
                    .map(|surface| (surface.logical_w as f32, surface.logical_h as f32));
                let primary = self.primary_screen_name();
                if let (Some((w, h)), Some(widgets)) = (dims, self.widgets.as_mut()) {
                    widgets
                        .adapter
                        .input
                        .reset_icon_positions(&widgets.board, w, h, &primary);
                }
                self.mark_widgets_dirty();
            }
            "newFolder" => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                let dir = bwliss_shell::desktop_icons::desktop_dir(&home);
                let _ = std::fs::create_dir_all(&dir);
                let mut candidate = dir.join("New Folder");
                let mut n = 2;
                while candidate.exists() {
                    candidate = dir.join(format!("New Folder {n}"));
                    n += 1;
                }
                let _ = std::fs::create_dir(&candidate);
                if let Some(widgets) = self.widgets.as_mut() {
                    widgets.adapter.input.invalidate_icons();
                }
                self.mark_widgets_dirty();
            }
            "selectAllIcons" => {
                if let Some(widgets) = self.widgets.as_mut() {
                    widgets.adapter.input.select_all_icons();
                }
                self.mark_widgets_dirty();
            }
            "openDesktop" => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                let dir = bwliss_shell::desktop_icons::desktop_dir(&home);
                self.open_files_at(&dir);
            }
            "desktopTerminal" => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                let dir = bwliss_shell::desktop_icons::desktop_dir(&home);
                self.open_terminal_at(&dir);
            }
            "screenshot" => self.open_screenshot(),

            "settings" => self.open_settings(None),
            "session" => self.open_session_menu(),
            "iconOpen" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    self.open_desktop_icon(&item);
                }
            }
            "iconOpenFiles" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    let target = if item.folder {
                        item.path.clone()
                    } else {
                        item.path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or(item.path.clone())
                    };
                    self.open_files_at(&target);
                }
            }
            "iconTerminal" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    let dir = if item.folder {
                        item.path.clone()
                    } else {
                        item.path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or(item.path.clone())
                    };
                    self.open_terminal_at(&dir);
                }
            }
            "iconCopyPath" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    self.clipboard_copy_text(&item.path.to_string_lossy());
                }
            }
            "iconTrash" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    self.trash_desktop_paths(&[item.path.clone()]);
                }
            }
            "iconDeleteForever" => {
                if let Some(item) = self.desktop_icon_menu_item() {
                    if let Some(widgets) = self.widgets.as_mut() {
                        widgets.adapter.input.open_icon_confirm(
                            crate::widget_layer::IconConfirmAction::DeleteForever(vec![item
                                .path
                                .clone()]),
                        );
                    }
                    self.mark_widgets_dirty();
                }
            }
            "iconEmptyTrash" => {
                if let Some(widgets) = self.widgets.as_mut() {
                    widgets
                        .adapter
                        .input
                        .open_icon_confirm(crate::widget_layer::IconConfirmAction::EmptyTrash);
                }
                self.mark_widgets_dirty();
            }
            _ => {}
        }
    }

    /// The icon a context menu was opened for, cloned out of the
    /// widget input so menu execution can act without borrowing.
    fn desktop_icon_menu_item(&self) -> Option<bwliss_shell::desktop_icons::DesktopIconItem> {
        let key = self
            .widgets
            .as_ref()
            .and_then(|widgets| widgets.adapter.input.icon_menu_key.clone())?;
        self.widgets
            .as_ref()
            .and_then(|widgets| widgets.adapter.input.icon_item(&key).cloned())
    }

    /// Context-menu rows for a desktop icon (Lucid `DesktopMenu` for
    /// files): open, copy path, trash/delete; the Trash special gets
    /// open/empty instead.
    pub(super) fn icon_menu_rows(&self) -> Vec<crate::widget_layer::DesktopRow> {
        use crate::widget_layer::DesktopRow;
        use bwliss_shell::desktop_icons::IconKind;
        let Some(item) = self.desktop_icon_menu_item() else {
            return self.desktop_menu_rows();
        };
        match item.kind {
            IconKind::Trash => vec![
                DesktopRow::new("iconOpen", "Open Trash", "delete"),
                DesktopRow::new("iconEmptyTrash", "Empty Trash…", "delete_forever")
                    .with_disabled(item.trash_count == 0)
                    .with_divider(),
                DesktopRow::new("iconCopyPath", "Copy Path", "content_copy"),
            ],
            IconKind::Home => vec![
                DesktopRow::new("iconOpen", "Open", "open_in_new"),
                DesktopRow::new("iconTerminal", "Open in Terminal", "terminal"),
                DesktopRow::new("iconCopyPath", "Copy Path", "content_copy"),
            ],
            IconKind::File => {
                let mut rows = vec![
                    DesktopRow::new("iconOpen", "Open", "open_in_new"),
                    DesktopRow::new("iconOpenFiles", "Open in Files", "folder_open"),
                    DesktopRow::new("iconTerminal", "Open in Terminal", "terminal"),
                ];
                if !item.folder {
                    rows.extend(self.mime_handler_rows(&item.path));
                }
                rows.push(
                    DesktopRow::new("iconCopyPath", "Copy Path", "content_copy").with_divider(),
                );
                rows.push(DesktopRow::new("iconTrash", "Move to Trash", "delete").with_divider());
                rows.push(DesktopRow::new(
                    "iconDeleteForever",
                    "Delete Permanently…",
                    "delete_forever",
                ));
                rows
            }
        }
    }

    /// "Open With <app>" rows for a file, from `gio mime` handlers of
    /// its content type (flat rows; the desktop menu has no cascades).
    fn mime_handler_rows(&self, path: &Path) -> Vec<crate::widget_layer::DesktopRow> {
        use crate::widget_layer::DesktopRow;
        let run = |args: &[&str]| -> Option<String> {
            let output = ProcessCommand::new("gio")
                .args(args)
                .stdin(Stdio::null())
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        };
        let Some(info) = run(&[
            "info",
            "-a",
            "standard::content-type",
            "--",
            &path.to_string_lossy(),
        ]) else {
            return Vec::new();
        };
        let Some(mime) = info.lines().find_map(|line| {
            line.trim()
                .strip_prefix("standard::content-type:")
                .map(str::trim)
                .filter(|v| !v.is_empty() && *v != "inode/directory")
        }) else {
            return Vec::new();
        };
        let Some(registered) = run(&["mime", mime]) else {
            return Vec::new();
        };
        let mut seen: Vec<String> = Vec::new();
        let mut rows = Vec::new();
        for line in registered.lines() {
            let id = line.trim();
            if !id.ends_with(".desktop") || seen.iter().any(|v| v == id) {
                continue;
            }
            seen.push(id.to_owned());
            let name = desktop_entry_name(id)
                .unwrap_or_else(|| id.trim_end_matches(".desktop").replace(['-', '_'], " "));
            rows.push(
                DesktopRow::new(
                    &format!("iconOpenWith:{id}"),
                    &format!("Open With {name}"),
                    "apps",
                )
                .with_divider(),
            );
            if rows.len() >= 5 {
                break;
            }
        }
        rows
    }

    /// Spawns a terminal in `dir` (xdg-terminal-exec, else ghostty,
    /// else $TERMINAL), detached like `xdg-open` launches.
    fn open_terminal_at(&self, dir: &Path) {
        let dir = if dir.is_dir() {
            dir.to_path_buf()
        } else {
            dir.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/"))
        };
        let dir_string = dir.to_string_lossy().into_owned();
        let _ = atomical::spawn_named("bwliss-open-terminal".to_owned(), move || {
                let mut cmd = if which_program("xdg-terminal-exec") {
                    let mut c = ProcessCommand::new("xdg-terminal-exec");
                    c.arg(format!("--dir={dir_string}"));
                    c
                } else if which_program("ghostty") {
                    let mut c = ProcessCommand::new("ghostty");
                    c.arg("+new-window")
                        .arg(format!("--working-directory={dir_string}"));
                    c
                } else if let Ok(term) = std::env::var("TERMINAL") {
                    let term = term.trim().to_owned();
                    if term.is_empty() {
                        return;
                    }
                    let mut parts = term.split_whitespace();
                    let mut c = ProcessCommand::new(parts.next().unwrap_or("xdg-terminal-exec"));
                    c.args(parts);
                    c
                } else {
                    return;
                };
                let _ = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
    }

    /// Opens a desktop icon: folders (and Home) in Files, the Trash
    /// in Files' Trash view, files with their default app.
    fn open_desktop_icon(&mut self, item: &bwliss_shell::desktop_icons::DesktopIconItem) {
        use bwliss_shell::desktop_icons::IconKind;
        match item.kind {
            IconKind::Trash => self.open_files_at(&item.path),
            IconKind::Home => self.open_files_at(&item.path),
            IconKind::File => {
                if item.folder {
                    self.open_files_at(&item.path);
                } else {
                    spawn_detached_path("xdg-open", &item.path);
                }
            }
        }
    }

    /// Spawns the sibling `bwliss-files` at `path` (detached, tracked
    /// for reaping like the launcher's own Files entry point).
    fn open_files_at(&mut self, path: &Path) {
        let sibling = std::env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name("bwliss-files"));
        let binary = sibling
            .as_deref()
            .filter(|p| p.is_file())
            .unwrap_or(Path::new("bwliss-files"));
        match ProcessCommand::new(binary)
            .arg(path)
            .stdin(Stdio::null())
            .spawn()
        {
            Ok(child) => self.launched_children.push(child),
            Err(err) => atomical::log_error!("Bwliss: could not start bwliss-files: {err}"),
        }
    }

    /// Snapshots desktop tiles about to leave so they can fly/fade
    /// out (Lucid `flyTo`) instead of vanishing with the rescan.
    fn capture_desktop_leaving(&mut self, paths: &[PathBuf], target_key: Option<&str>) {
        let Some((w, h)) = self
            .widget_surface
            .as_ref()
            .map(|surface| (surface.logical_w as f32, surface.logical_h as f32))
        else {
            return;
        };
        let primary = self.primary_screen_name();
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.capture_paths_leaving(
                &widgets.board,
                w,
                h,
                &primary,
                paths,
                target_key,
            );
        }
    }

    /// Moves dragged files into a folder they were dropped on: the
    /// tiles fly into it, then the move happens (rename, with a
    /// copy+remove fallback across filesystems). Existing names in
    /// the destination are left alone, never overwritten.
    fn move_desktop_paths(&mut self, paths: &[PathBuf], dest: &Path, dest_key: &str) {
        if paths.is_empty() {
            return;
        }
        self.capture_desktop_leaving(paths, Some(dest_key));
        for path in paths {
            let Some(name) = path.file_name() else {
                continue;
            };
            let target = dest.join(name);
            if target.exists() {
                atomical::log_prod!(
                    "Bwliss: {} already exists in {}",
                    name.to_string_lossy(),
                    dest.to_string_lossy()
                );
                continue;
            }
            if move_path(path, &target).is_err() {
                atomical::log_error!("Bwliss: moving {} failed", path.to_string_lossy());
            }
        }
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.invalidate_icons();
        }
        self.mark_widgets_dirty();
    }

    /// Opens dragged files with the app they were dropped on; the
    /// app tile gulps and the files themselves stay put.
    fn open_desktop_with(&mut self, paths: &[PathBuf], launcher: &Path) {
        if paths.is_empty() {
            return;
        }
        let launcher = launcher.to_path_buf();
        let mut command = ProcessCommand::new("gio");
        command.arg("launch").arg(&launcher).arg("--");
        for path in paths {
            command.arg(path);
        }
        let _ = atomical::spawn_named("bwliss-open-with".to_owned(), move || {
                let _ = command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
        // Gulp the app tile that took the drop.
        let key = self.widgets.as_ref().and_then(|widgets| {
            widgets
                .adapter
                .input
                .icons
                .iter()
                .find(|item| item.path == launcher)
                .map(|item| item.key.clone())
        });
        if let (Some(key), Some(widgets)) = (key, self.widgets.as_mut()) {
            widgets.adapter.input.begin_icon_gulp(&key);
        }
        self.mark_widgets_dirty();
    }

    /// Moves desktop paths to the Trash via `gio trash` (GVFS picks
    /// the right per-mount trash), then refreshes the icons.
    fn trash_desktop_paths(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        self.capture_desktop_leaving(paths, Some("::trash"));
        let mut command = ProcessCommand::new("gio");
        command.arg("trash").arg("--");
        for path in paths {
            command.arg(path);
        }
        match command.status() {
            Ok(status) if status.success() => {}
            Ok(status) => {
                atomical::log_prod!("Bwliss: gio trash exited {status}; desktop icon left in place");
                return;
            }
            Err(err) => {
                atomical::log_error!("Bwliss: could not run gio trash: {err}");
                return;
            }
        }
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.invalidate_icons();
        }
        self.mark_widgets_dirty();
    }

    /// Deletes paths for good (symlinks unlinked, never followed).
    fn remove_desktop_paths(&mut self, paths: &[PathBuf]) {
        self.capture_desktop_leaving(paths, None);
        for path in paths {
            if path.as_os_str() == "/" {
                continue;
            }
            let result = match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                    fs::remove_dir_all(path)
                }
                Ok(_) => fs::remove_file(path),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            };
            if let Err(err) = result {
                atomical::log_error!("Bwliss: deleting {} failed: {err}", path.to_string_lossy());
            }
        }
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.invalidate_icons();
        }
        self.mark_widgets_dirty();
    }

    /// Empties the home Trash (`Trash/files` + `Trash/info` contents).
    fn empty_desktop_trash(&mut self) {
        // The Trash tile gulps as its contents go.
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.begin_trash_gulp();
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        for sub in ["Trash/files", "Trash/info"] {
            if let Ok(entries) = fs::read_dir(data.join(sub)) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    match fs::symlink_metadata(&path) {
                        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                            let _ = fs::remove_dir_all(&path);
                        }
                        Ok(_) => {
                            let _ = fs::remove_file(&path);
                        }
                        Err(_) => {}
                    }
                }
            }
        }
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.invalidate_icons();
        }
        self.mark_widgets_dirty();
    }

    /// Maps a key event onto the desktop input and runs its route.
    /// Returns true when the desktop layer consumed the key.
    pub(super) fn widget_key(&mut self, event: &KeyEvent) -> bool {
        use crate::widget_layer::DesktopKey;
        let Some((w, h)) = self
            .widget_surface
            .as_ref()
            .map(|s| (s.logical_w as f32, s.logical_h as f32))
        else {
            return false;
        };
        let ctrl = self.ctrl_pressed && !self.alt_pressed;
        let shift = self.shift_pressed;
        let key = match event.keysym {
            Keysym::Escape => DesktopKey::Escape,
            Keysym::Return | Keysym::KP_Enter => DesktopKey::Enter,
            Keysym::Tab => DesktopKey::Tab { back: false },
            Keysym::ISO_Left_Tab => DesktopKey::Tab { back: true },
            Keysym::Up => DesktopKey::Up,
            Keysym::Down => DesktopKey::Down,
            Keysym::Home if shift => DesktopKey::HomeShift,
            Keysym::Home => DesktopKey::Home,
            Keysym::End if shift => DesktopKey::EndShift,
            Keysym::End => DesktopKey::End,
            Keysym::Left if ctrl && shift => DesktopKey::WordLeftShift,
            Keysym::Left if ctrl => DesktopKey::WordLeft,
            Keysym::Left if shift => DesktopKey::LeftShift,
            Keysym::Left => DesktopKey::Left,
            Keysym::Right if ctrl && shift => DesktopKey::WordRightShift,
            Keysym::Right if ctrl => DesktopKey::WordRight,
            Keysym::Right if shift => DesktopKey::RightShift,
            Keysym::Right => DesktopKey::Right,
            Keysym::space => DesktopKey::Space,
            Keysym::BackSpace if ctrl => DesktopKey::WordBackspace,
            Keysym::BackSpace => DesktopKey::Backspace,
            Keysym::Delete if ctrl => DesktopKey::WordDelete,
            Keysym::Delete if shift => DesktopKey::ShiftDelete,
            Keysym::Delete => DesktopKey::Delete,
            _ => {
                if ctrl {
                    use glint::text_input::TextInputKey;
                    match super::text_input::text_input_key(event, true, false) {
                        Some(TextInputKey::Insert(letter)) => {
                            match letter.to_ascii_lowercase().as_str() {
                                "a" => DesktopKey::CtrlA,
                                "c" => DesktopKey::CtrlC,
                                "x" => DesktopKey::CtrlX,
                                "v" => DesktopKey::CtrlV,
                                "z" if shift => DesktopKey::CtrlY,
                                "z" => DesktopKey::CtrlZ,
                                "y" => DesktopKey::CtrlY,
                                "f" => DesktopKey::CtrlF,
                                _ => DesktopKey::Other,
                            }
                        }
                        _ => DesktopKey::Other,
                    }
                } else if let Some(text) = event.utf8.as_deref() {
                    text.chars()
                        .find(|ch| !ch.is_control())
                        .map(DesktopKey::Char)
                        .unwrap_or(DesktopKey::Other)
                } else {
                    DesktopKey::Other
                }
            }
        };
        if self.surface_sheet_key(key) {
            return true;
        }
        if matches!(key, DesktopKey::CtrlV) {
            let clip = self.clipboard_read_text().unwrap_or_default();
            if let Some(widgets) = self.widgets.as_mut() {
                widgets.adapter.input.clipboard = clip;
            }
        }
        let screens = self.output_names();
        let primary = self.primary_screen_name();
        let (consumed, route) = if let Some(widgets) = self.widgets.as_mut() {
            widgets
                .adapter
                .input
                .route_key(&mut widgets.board, key, w, h, &screens, &primary)
        } else {
            (false, Default::default())
        };
        if consumed {
            self.apply_widget_route(&route);
            self.sync_widget_surface_mode();
            self.mark_widgets_dirty();
        }
        consumed
    }

    pub(super) fn widget_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        use bwliss_shell::widget_paint::MediaControl;
        let Some((screen_w, screen_h)) = self
            .widget_surface
            .as_ref()
            .map(|s| (s.logical_w as f32, s.logical_h as f32))
        else {
            return;
        };
        let (x, y) = (position.0 as f32, position.1 as f32);
        if self.surface_sheet_pointer(kind, x, y)
            || self.surface_edit_pointer(kind, x, y, screen_w, screen_h)
        {
            return;
        }
        if self.widget_fs_hidden() && !matches!(kind, PointerEventKind::Leave { .. }) {
            return;
        }
        let screens = self.output_names();
        let primary = self.primary_screen_name();
        let mut route = crate::widget_layer::RouteResult::default();
        let mut pending_action: Option<(String, bwliss_shell::widget_paint::WidgetAction)> = None;
        let mut media_control = None;
        let mut seek_preview = None;
        let mut media_duration = 0.0;
        let mut todo_dirty = false;
        {
            let Some(widgets) = self.widgets.as_mut() else {
                return;
            };
            match kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    for anim in widgets.adapter.todo_anims.values_mut() {
                        if anim.move_focus_drag(x) {
                            todo_dirty = true;
                        }
                    }
                    route = widgets.adapter.input.route_motion(
                        &mut widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &screens,
                        &primary,
                    );
                    if !route.consumed {
                        widgets.adapter.calendar.motion(x, y);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if !widgets.adapter.input.is_dragging() {
                        widgets.adapter.input.leave();
                        widgets.adapter.calendar.leave();
                    }
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    route = widgets.adapter.input.press_left(
                        &mut widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &screens,
                        &primary,
                        self.ctrl_pressed || self.shift_pressed,
                    );
                    if widgets.adapter.input.hovered_action()
                        == Some(bwliss_shell::widget_paint::WidgetAction::TodoFocusTrack)
                    {
                        if let Some(uid) = widgets
                            .adapter
                            .input
                            .hovered_widget_uid()
                            .map(str::to_owned)
                        {
                            widgets
                                .adapter
                                .todo_anims
                                .entry(uid)
                                .or_default()
                                .start_focus_drag(x);
                            todo_dirty = true;
                        }
                    }
                    if route.calendar_press {
                        widgets.adapter.calendar.press(x, y);
                    }
                }
                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                } => {
                    let todo_uids: Vec<String> =
                        widgets.adapter.todo_anims.keys().cloned().collect();
                    for uid in todo_uids {
                        let (open, card_w) = widgets
                            .board
                            .instance(&uid)
                            .map(|inst| {
                                let open =
                                    inst.opts.todo_items.iter().filter(|it| !it.done).count();
                                (open, (inst.bw * inst.zoom).max(120.0))
                            })
                            .unwrap_or((0, 120.0));
                        if let Some(anim) = widgets.adapter.todo_anims.get_mut(&uid) {
                            if anim.focus_dragging {
                                anim.end_focus_drag(card_w, open, self.motion.reduced);
                                todo_dirty = true;
                            }
                        }
                    }
                    route = widgets.adapter.input.release_left(
                        &mut widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &screens,
                        &primary,
                    );
                    if !route.consumed {
                        let _ =
                            widgets
                                .adapter
                                .calendar
                                .release(x, y, &self.look, self.motion.reduced);
                        let release = widgets.adapter.input.release_pointer(x, y);
                        media_control = release.media;
                        pending_action = widgets.adapter.take_widget_action();
                        seek_preview = widgets.adapter.input.preview.take();
                        media_duration =
                            widgets.data.media.as_ref().map_or(0.0, |m| m.duration_secs);
                    } else if route.suppress_click {
                        widgets.adapter.calendar.leave();
                    }
                }
                PointerEventKind::Press {
                    button: BTN_RIGHT, ..
                } => {
                    route = widgets.adapter.input.press_right(
                        &mut widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &primary,
                    );
                }
                PointerEventKind::Release {
                    button: BTN_RIGHT, ..
                } => {
                    route = widgets
                        .adapter
                        .input
                        .release_right(&mut widgets.board, x, y);
                }
                PointerEventKind::Axis {
                    vertical,
                    horizontal,
                    ..
                } => {
                    // Fractional notches (route_wheel converts with
                    // each container's viewport); touchpad micro-
                    // events stay fractional instead of truncating.
                    let delta = f64::from(glint::scroll::axis_notches(
                        vertical.absolute,
                        vertical.discrete,
                        vertical.value120,
                    ));
                    let delta_x = f64::from(glint::scroll::axis_notches(
                        horizontal.absolute,
                        horizontal.discrete,
                        horizontal.value120,
                    ));
                    let consumed = widgets.adapter.input.route_wheel(
                        &widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &screens,
                        &primary,
                        delta,
                        delta_x,
                    );
                    if !consumed {
                        let _ = widgets.adapter.calendar.scroll(
                            x,
                            y,
                            delta,
                            &self.look,
                            self.motion.reduced,
                        );
                    }
                    route.consumed = consumed;
                }
                _ => return,
            }
        }
        if let Some((anchor_x, anchor_y)) = route.desktop_menu_at {
            let rows = self.desktop_menu_rows();
            if let Some(widgets) = self.widgets.as_mut() {
                widgets
                    .adapter
                    .input
                    .open_desktop_menu((anchor_x, anchor_y), rows);
            }
        }
        if let Some((anchor_x, anchor_y)) = route.icon_menu_at {
            let rows = self.icon_menu_rows();
            if let Some(widgets) = self.widgets.as_mut() {
                widgets
                    .adapter
                    .input
                    .open_desktop_menu((anchor_x, anchor_y), rows);
            }
            self.mark_widgets_dirty();
        }
        if todo_dirty {
            self.mark_widgets_dirty();
        }
        self.apply_widget_route(&route);
        if let Some(control) = media_control {
            let sent = match control {
                MediaControl::Toggle => self.play_pause_active_media(),
                MediaControl::Previous => self.send_active_media_command("previous"),
                MediaControl::Next => self.send_active_media_command("next"),
                MediaControl::Raise => self.status_service.raise_player(),
                MediaControl::Seek => {
                    let seconds = seek_preview.unwrap_or_default() * media_duration;
                    let sent = self.status_service.seek(seconds);
                    if sent {
                        if let Some(widgets) = self.widgets.as_mut() {
                            if let Some(media) = widgets.data.media.as_mut() {
                                media.position_secs = seconds;
                            }
                            widgets.animator.accept_seek(seconds);
                        }
                    }
                    sent
                }
            };
            if !sent {
                atomical::log_error!("Bwliss: could not dispatch desktop media action");
            }
        }
        if let Some((uid, action)) = pending_action {
            self.activate_widget_action(uid, action);
        }
        self.sync_widget_surface_mode();
        self.mark_widgets_dirty();
    }

    pub(super) fn poll_widgets(&mut self, dt: f32) {
        if self.surface_sheet_open()
            && self
                .widgets
                .as_ref()
                .is_some_and(|w| w.adapter.input.panel_up())
        {
            self.close_surface_sheet();
        }
        self.advance_surface_sheet(dt);
        self.sync_widget_behaviors();
        let icons_hidden = !self.pref_bool("desktopIcons", true);
        let icon_hide_home_pref = !self.pref_bool("desktopIconsHome", true);
        let icon_hide_trash_pref = !self.pref_bool("desktopIconsTrash", true);
        let icon_animate_off_pref = !self.pref_bool("desktopIconsAnimate", true);
        let use_24h = self.look.bar.clock_24h;
        let use_celsius = self.look.units_is_metric();
        let reduced_motion = self.motion.reduced;
        let now = Instant::now();
        let unix = unix_now_secs();
        let surface_sheet_open = self.surface_sheet_open();
        let icon_dims = self
            .widget_surface
            .as_ref()
            .map(|surface| (surface.logical_w as f32, surface.logical_h as f32));
        let icon_primary = self.primary_screen_name();
        let look = &self.look;
        let Some(widgets) = self.widgets.as_mut() else {
            return;
        };
        widgets.adapter.advance_loading(dt);
        let mut changed = widgets.adapter.input.advance(dt, look, reduced_motion);
        changed |= widgets.adapter.thumbnails.poll();
        if widgets.adapter.input.icons_hidden != icons_hidden {
            widgets.adapter.input.icons_hidden = icons_hidden;
            widgets.adapter.input.icon_selected.clear();
            widgets.adapter.input.icon_hover = None;
            widgets.adapter.input.icon_pressed = None;
            widgets.adapter.input.icon_drag = None;
            changed = true;
        }
        {
            let hide_home = icon_hide_home_pref;
            let hide_trash = icon_hide_trash_pref;
            let animate_off = icon_animate_off_pref || reduced_motion;
            if widgets.adapter.input.icon_animate_off != animate_off {
                widgets.adapter.input.icon_animate_off = animate_off;
                changed = true;
            }
            if widgets.adapter.input.icon_hide_home != hide_home
                || widgets.adapter.input.icon_hide_trash != hide_trash
            {
                if let Some((iw, ih)) = icon_dims {
                    // Stow animation for a special going away.
                    if hide_home && !widgets.adapter.input.icon_hide_home {
                        widgets.adapter.input.capture_special_leaving(
                            &widgets.board,
                            iw,
                            ih,
                            &icon_primary,
                            "::home",
                        );
                    }
                    if hide_trash && !widgets.adapter.input.icon_hide_trash {
                        widgets.adapter.input.capture_special_leaving(
                            &widgets.board,
                            iw,
                            ih,
                            &icon_primary,
                            "::trash",
                        );
                    }
                }
                widgets.adapter.input.icon_hide_home = hide_home;
                widgets.adapter.input.icon_hide_trash = hide_trash;
                // Rescan so the specials filter applies; reappearing
                // icons get the wake wave from a fresh anim entry.
                widgets.adapter.input.invalidate_icons();
                changed = true;
            }
        }
        changed |= widgets.adapter.calendar.advance(dt, look, reduced_motion);
        changed |= widgets.adapter.advance_todo_anims(dt, reduced_motion);
        let progress_enabled = media_progress_enabled(&widgets.board);
        changed |= widgets.animator.advance(
            dt,
            widgets.data.media.as_ref(),
            look,
            reduced_motion,
            progress_enabled,
        );
        // Sampler band demand follows the widest visualiser card, like
        // Lucid's Cava singleton (width / density slot period, 8..320 after
        // the sampler clamp) instead of a fixed chunky count.
        let visualiser_bands = widgets
            .board
            .instances
            .iter()
            .filter(|instance| instance.kind == WidgetKind::Visualiser)
            .map(|instance| {
                widgets::visualiser_bar_count(
                    instance.bw * instance.zoom.max(0.0),
                    instance.opts.density,
                )
            })
            .max();
        if let Some(bands) = visualiser_bands {
            changed |= widgets
                .adapter
                .poll_visualiser(&mut widgets.data, bands, now);
        } else {
            widgets.adapter.stop_visualiser();
        }
        let has_github = widgets
            .board
            .instances
            .iter()
            .any(|instance| instance.kind == WidgetKind::Github);
        if has_github {
            widgets.adapter.ensure_github(&widgets.board);
            changed |= widgets.adapter.poll_github(&mut widgets.data);
        }
        if widgets.poll.clock_due(unix) {
            changed |= replace_if_changed(&mut widgets.data.now, widgets::now_local());
        }
        if widgets.poll.system_due(now) {
            let next = widgets.sampler.sample();
            changed |= replace_if_changed(&mut widgets.data.system, next);
            let thermal = widgets::ThermalInfo::from_system(&widgets.data.system);
            changed |= replace_if_changed(&mut widgets.data.thermal, thermal);
        }
        {
            let frame_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if widgets.data.frame_ms != frame_ms {
                // Sub-second stamp for stopwatch/photo painters; rides
                // along with the next scheduled repaint instead of
                // forcing one every tick.
                widgets.data.frame_ms = frame_ms;
            }
        }
        if widgets.poll.weather_check_due(now) {
            let stamp = widget_weather_stamp();
            if widgets.poll.weather_changed(stamp) {
                let next = WeatherInfo::load_default();
                changed |= replace_if_changed(&mut widgets.data.weather, next);
            }
        }
        if widgets.data.use_24h != use_24h {
            widgets.data.use_24h = use_24h;
            changed = true;
        }
        if widgets.data.use_celsius != use_celsius {
            widgets.data.use_celsius = use_celsius;
            changed = true;
        }
        let pending_desktop = widgets.adapter.input.take_pending_desktop_action();
        let sheets_open = surface_sheet_open
            || widgets.adapter.input.panel_up()
            || widgets.adapter.input.menu.is_some()
            || widgets.adapter.input.desktop_menu.open
            || widgets.adapter.input.text_editing();
        let fs_hidden =
            widgets.adapter.input.behaviors[2] && self.fullscreen_active && !sheets_open;
        if widgets.hidden != fs_hidden {
            widgets.hidden = fs_hidden;
            changed = true;
        }
        if changed {
            widgets.scene_valid = false;
            self.dirty_widgets = true;
        }
        // Last uses of the widgets borrow are above; run deferred actions.
        if let Some(id) = pending_desktop {
            self.execute_desktop_action(&id);
        }
        self.sync_widget_surface_mode();
    }

    pub(super) fn sync_widget_status(&mut self) {
        let mut media = media_from_status(self.status.media.as_ref());
        if let Some(info) = media.as_mut() {
            info.accent_rgb = self.media_accent_rgb;
        }
        let media_art_tint = self.pref_bool("mediaArtTint", true);
        let battery = battery_from_status(self.status.battery.as_ref());
        let wifi_hide_name = self
            .prefs
            .extra
            .get("wifiHideName")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let network = network_from_status(self.status.network.as_ref(), wifi_hide_name);
        let dark_mode = self
            .prefs
            .extra
            .get("colorMode")
            .and_then(serde_json::Value::as_str)
            .map_or(true, |mode| mode != "light");
        let toggles = toggles_from_status(
            &self.status,
            self.notify_snapshot.dnd,
            self.idle.config.keep_awake,
            dark_mode,
            false,
            wifi_hide_name,
        );
        // Timer snapshot from the shared clock-dialog state.
        let timer = {
            let cs = &self.clock_state;
            let item = cs
                .timers
                .iter()
                .find(|t| Some(t.id) == cs.focused_timer)
                .or_else(|| cs.timers.iter().find(|t| t.running))
                .or_else(|| cs.timers.iter().find(|t| !t.done))
                .or_else(|| cs.timers.first());
            widgets::TimerInfoData {
                remaining_ms: item.map_or(0, |t| (t.remaining_secs.max(0.0) * 1000.0) as u64),
                total_ms: item.map_or(0, |t| t.total_secs * 1000),
                running: item.map_or(false, |t| t.running),
                done: item.map_or(false, |t| t.done),
                stopwatch_ms: (cs.sw_elapsed_secs.max(0.0) * 1000.0) as u64,
                stopwatch_running: cs.sw_running,
                pomo_remaining_ms: (cs.pomo_remaining_secs.max(0.0) * 1000.0) as u64,
                pomo_total_ms: 0,
                pomo_focus: cs.pomo_focus,
                pomo_round: cs.pomo_round,
                pomo_rounds: cs.pomo_rounds,
            }
        };
        let has_lyrics = self.widgets.as_ref().is_some_and(|w| {
            w.board
                .instances
                .iter()
                .any(|i| i.kind == WidgetKind::Lyrics)
        });
        let track_changed = self.widgets.as_ref().is_some_and(|w| {
            bwliss_shell::widget_paint::media_track_key(w.data.media.as_ref())
                != bwliss_shell::widget_paint::media_track_key(media.as_ref())
        });
        // Lyrics resolve off-thread through the shared fetcher (local
        // file, shared cache, provider chain): request on track change,
        // apply whenever a result for the current track has landed.
        let mut lyrics_update: Option<(Option<status::Lyrics>, bool)> = None;
        if has_lyrics {
            self.poll_lyrics_fetcher();
            if let Some(media_status) = self.status.media.as_ref().cloned() {
                let key = format!("{}\u{1f}{}", media_status.title, media_status.artist);
                let resolved = match &self.lyrics_resolved {
                    Some((resolved_key, lyrics)) if *resolved_key == key => Some(lyrics.clone()),
                    _ => None,
                };
                match resolved {
                    Some(lyrics) => {
                        let synced = lyrics.as_ref().is_some_and(|p| p.synced);
                        lyrics_update = Some((lyrics, synced));
                    }
                    None => {
                        self.lyrics_fetcher.request(key, media_status);
                        if track_changed {
                            lyrics_update = Some((None, false));
                        }
                    }
                }
            } else if track_changed {
                lyrics_update = Some((None, false));
            }
        }
        let Some(widgets) = self.widgets.as_mut() else {
            return;
        };
        let mut changed = false;
        if track_changed {
            widgets.adapter.input.cancel();
        }
        changed |= replace_if_changed(&mut widgets.data.media, media);
        changed |= replace_if_changed(&mut widgets.data.media_art_tint, media_art_tint);
        changed |= replace_if_changed(&mut widgets.data.battery, battery);
        changed |= replace_if_changed(&mut widgets.data.network, network);
        changed |= replace_if_changed(&mut widgets.data.toggles, toggles);
        changed |= replace_if_changed(&mut widgets.data.timer, timer);
        if let Some((lyrics, synced)) = lyrics_update {
            changed |= replace_if_changed(&mut widgets.data.lyrics, lyrics);
            changed |= replace_if_changed(&mut widgets.data.lyrics_synced, synced);
        }
        if changed {
            widgets.scene_valid = false;
            self.dirty_widgets = true;
        }
    }

    pub(super) fn mark_widgets_dirty(&mut self) {
        if self.widgets.is_some() {
            self.dirty_widgets = true;
            if let Some(widgets) = self.widgets.as_mut() {
                widgets.scene_valid = false;
            }
        }
    }

    pub(super) fn primary_screen_name(&self) -> String {
        for output in self.output_state.outputs() {
            let Some(info) = self.output_state.info(&output) else {
                continue;
            };
            let has_size = info.logical_size.is_some_and(|(w, h)| w > 0 && h > 0)
                || info
                    .modes
                    .iter()
                    .any(|mode| mode.current && mode.dimensions.0 > 0 && mode.dimensions.1 > 0);
            if !has_size {
                continue;
            }
            return info.name.clone().unwrap_or_default();
        }
        String::new()
    }

    pub(super) fn render_widgets(&mut self) {
        let Some(surface) = self.widget_surface.as_ref() else {
            self.dirty_widgets = false;
            return;
        };
        if !surface.configured {
            return;
        }
        let width = surface.logical_w as f32;
        let height = surface.logical_h as f32;
        let scale = surface.scale as f32;
        let surface_rects = surface.input_rects.clone();
        let screens = self.output_names();
        let (fs_hidden, board_hidden, hide_fs) = match self.widgets.as_ref() {
            Some(widgets) => {
                let input = &widgets.adapter.input;
                let sheets_open = input.panel_up()
                    || input.menu.is_some()
                    || input.desktop_menu.open
                    || input.text_editing();
                let hide_fs = input.behaviors[2] && self.fullscreen_active;
                let disabled = !self.pref_bool("widgetsEnabled", true);
                (hide_fs && !sheets_open, disabled || hide_fs, hide_fs)
            }
            None => (false, false, false),
        };
        let primary_name = self.primary_screen_name();
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.set_screens(screens);
            widgets.adapter.board_hidden = board_hidden;
            widgets.adapter.input.desktop_field = !hide_fs;
            // Fullscreen input regions are sized from the edit
            // screen dims; sync them from the surface here so the
            // desktop-field grab works from the first frame instead
            // of only after some pointer event lands on a card.
            widgets
                .adapter
                .input
                .set_screen_size(width, height, &primary_name);
        }
        if fs_hidden {
            let needs_clear = self
                .widgets
                .as_ref()
                .is_none_or(|widgets| !widgets.scene_valid);
            if needs_clear {
                if let Some(widgets) = self.widgets.as_mut() {
                    widgets.scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
                    widgets.toolbar_scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
                    widgets.overlay_scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
                    widgets.panel_pages_scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
                    widgets.panel_top_scene = Scene::new([0.0; 4]);
                    widgets.popup_scene = Scene::new([0.0; 4]);
                    widgets.selection_scene = Scene::new([0.0; 4]);
                    widgets.surface_sheet_chrome = Scene::new([0.0; 4]);
                    widgets.surface_sheet_body = Scene::new([0.0; 4]);
                    widgets.surface_sheet_popup = Scene::new([0.0; 4]);
                    widgets.scene_valid = true;
                }
                if let Some(surface) = self.widget_surface.as_mut() {
                    surface.input_rects = Vec::new();
                    if let Ok(region) = Region::new(&self.compositor_state) {
                        surface
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                }
                if let Some(sheets) = self.widget_sheets_surface.as_mut() {
                    sheets.input_rects = Vec::new();
                    if let Ok(region) = Region::new(&self.compositor_state) {
                        sheets
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                }
            }
            // Fall through: the (now empty) scene presents below and the
            // input region stays clear while hidden.
        }
        if self.surface_edit_active() {
            self.begin_surface_edit();
            self.sync_surface_edit_history();
        }
        let needs_build = self
            .widgets
            .as_ref()
            .is_none_or(|widgets| !widgets.scene_valid);
        if needs_build && !fs_hidden {
            let (sheet_chrome, sheet_body, sheet_popup) = self.surface_sheet_scene(width, height);
            let surface_sheet_region = self.surface_sheet_region();
            let marks = self.surface_edit_marks(width, height);
            let mut surface_foreground = self.surface_edit_foreground(width, height);
            let theme = *self.motion.theme();
            let screen_name = self.primary_screen_name();
            let look = &self.look;
            let Some(widgets) = self.widgets.as_mut() else {
                self.dirty_widgets = false;
                return;
            };
            widgets.adapter.set_desktop_icon_theme(
                self.prefs
                    .extra
                    .get("envIconTheme")
                    .and_then(serde_json::Value::as_str),
            );
            widgets.adapter.input.icon_wallpaper = self.wallpaper_snapshot.current.clone();
            let mut media_animation = widgets.animator.paint_animation();
            if let (Some(frame), Some(fraction), Some(media)) = (
                media_animation.as_mut(),
                widgets.adapter.input.preview,
                widgets.data.media.as_ref(),
            ) {
                frame.live_position_secs = fraction * media.duration_secs;
            }
            let (
                base_scene,
                toolbar_scene,
                overlay_scene,
                pages_scene,
                top_scene,
                popup_scene,
                selection_scene,
            ) =
                widgets.adapter.build_layers(
                    &widgets.board,
                    &widgets.data,
                    &theme,
                    look,
                    width,
                    height,
                    &screen_name,
                    true,
                    scale,
                    media_animation,
                );
            surface_foreground.append_scaled_transformed(
                &toolbar_scene,
                (0.0, 0.0),
                1.0,
                (0.0, 0.0),
                1.0,
            );
            super::surface_edit::paint_marks(&mut surface_foreground, &marks, &theme);
            widgets.scene = base_scene;
            widgets.toolbar_scene = surface_foreground;
            widgets.overlay_scene = overlay_scene;
            widgets.panel_pages_scene = pages_scene;
            widgets.panel_top_scene = top_scene;
            widgets.popup_scene = popup_scene;
            widgets.selection_scene = selection_scene;
            widgets.surface_sheet_chrome = sheet_chrome;
            widgets.surface_sheet_body = sheet_body;
            widgets.surface_sheet_popup = sheet_popup;
            widgets.scene_valid = true;
            let rects = widgets.adapter.widget_input_regions();
            let mut sheet_rects_now = widgets.adapter.sheet_regions();
            sheet_rects_now.extend(surface_sheet_region);
            let prev_sheet_rects = self
                .widget_sheets_surface
                .as_ref()
                .map_or_else(Vec::new, |sheets| sheets.input_rects.clone());
            if prev_sheet_rects != sheet_rects_now {
                if let Ok(region) = Region::new(&self.compositor_state) {
                    for &[x, y, w, h] in &sheet_rects_now {
                        region.add(x, y, w, h);
                    }
                    if let Some(sheets) = self.widget_sheets_surface.as_ref() {
                        sheets
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                    if let Some(sheets) = self.widget_sheets_surface.as_mut() {
                        sheets.input_rects = sheet_rects_now;
                    }
                }
            }
            if surface_rects != rects {
                if let Ok(region) = Region::new(&self.compositor_state) {
                    for &[x, y, w, h] in &rects {
                        region.add(x, y, w, h);
                    }
                    if let Some(surface) = self.widget_surface.as_ref() {
                        surface
                            .layer
                            .wl_surface()
                            .set_input_region(Some(region.wl_region()));
                    }
                    if let Some(surface) = self.widget_surface.as_mut() {
                        surface.input_rects = rects;
                    }
                }
            }
        }
        // Desktop widgets render on the Bottom surface; toolbar + sheets
        // on their own Overlay surface so the compositor frosts the
        // widgets behind the sheets (same-surface content cannot be
        // backdrop-blurred).
        let outcome = {
            let Some(widgets) = self.widgets.as_ref() else {
                self.dirty_widgets = false;
                return;
            };
            let scene = &widgets.scene;
            let toolbar = &widgets.toolbar_scene;
            let overlay = &widgets.overlay_scene;
            let pages = &widgets.panel_pages_scene;
            let foot = &widgets.panel_top_scene;
            let Some(surface) = self.widget_surface.as_mut() else {
                self.dirty_widgets = false;
                return;
            };
            let widgets_outcome = surface
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, scene));
            let is_nonempty = |s: &Scene| {
                !s.rects.is_empty()
                    || !s.shapes.is_empty()
                    || !s.images.is_empty()
                    || !s.texts.is_empty()
            };
            let sheets_outcome = if self
                .widget_sheets_surface
                .as_ref()
                .is_some_and(|sheets| sheets.configured)
            {
                // Bottom-to-top: panel chrome, scissored sliding pages,
                // footer band, then the edit-mode bar/dock foreground +
                // toolbar above them so the bar is never washed out under
                // the widgets panel. Popup menus render on
                // `widget_popup_surface` above so KitWM blurs the sheet
                // behind them.
                let mut layers: Vec<&Scene> = Vec::new();
                for layer in [
                    overlay,
                    pages,
                    &widgets.surface_sheet_chrome,
                    &widgets.surface_sheet_body,
                    foot,
                    toolbar,
                ] {
                    if is_nonempty(layer) {
                        layers.push(layer);
                    }
                }
                let sheets = self.widget_sheets_surface.as_mut().unwrap();
                sheets.target.as_mut().map(|target| {
                    if layers.len() > 1 {
                        self.renderer.render_layers(target, &layers)
                    } else if layers.len() == 1 {
                        self.renderer.render(target, layers[0])
                    } else {
                        self.renderer.render(target, &Scene::new([0.0; 4]))
                    }
                })
            } else {
                None
            };
            let popups_outcome = if self
                .widget_popup_surface
                .as_ref()
                .is_some_and(|popups| popups.configured)
            {
                let mut layers: Vec<&Scene> = Vec::new();
                for layer in [&widgets.popup_scene, &widgets.surface_sheet_popup] {
                    if is_nonempty(layer) {
                        layers.push(layer);
                    }
                }
                let popups = self.widget_popup_surface.as_mut().unwrap();
                popups.target.as_mut().map(|target| {
                    if layers.len() > 1 {
                        self.renderer.render_layers(target, &layers)
                    } else if layers.len() == 1 {
                        self.renderer.render(target, layers[0])
                    } else {
                        self.renderer.render(target, &Scene::new([0.0; 4]))
                    }
                })
            } else {
                None
            };
            // Marquee on its own surface: KitWM never frosts
            // `bwliss-widgets-selection`, so the box stays sharp.
            let selection_outcome = if self
                .widget_selection_surface
                .as_ref()
                .is_some_and(|selection| selection.configured)
            {
                let selection = self.widget_selection_surface.as_mut().unwrap();
                selection
                    .target
                    .as_mut()
                    .map(|target| self.renderer.render(target, &widgets.selection_scene))
            } else {
                None
            };
            match (
                widgets_outcome,
                sheets_outcome,
                popups_outcome,
                selection_outcome,
            ) {
                (Some(Err(err)), _, _, _)
                | (_, Some(Err(err)), _, _)
                | (_, _, Some(Err(err)), _)
                | (_, _, _, Some(Err(err))) => Some(Err(err)),
                (Some(Ok(RenderOutcome::Presented)), _, _, _)
                | (_, Some(Ok(RenderOutcome::Presented)), _, _)
                | (_, _, Some(Ok(RenderOutcome::Presented)), _)
                | (_, _, _, Some(Ok(RenderOutcome::Presented))) => {
                    Some(Ok(RenderOutcome::Presented))
                }
                (Some(Ok(RenderOutcome::Deferred)), _, _, _)
                | (_, Some(Ok(RenderOutcome::Deferred)), _, _)
                | (_, _, Some(Ok(RenderOutcome::Deferred)), _)
                | (_, _, _, Some(Ok(RenderOutcome::Deferred))) => {
                    Some(Ok(RenderOutcome::Deferred))
                }
                (None, None, None, None) => None,
            }
        };
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_widgets = false;
                self.widget_render_error = None;
                if !self.widgets_presented_logged {
                    self.widgets_presented_logged = true;
                    atomical::log_prod!("Bwliss: widgets first frame presented");
                }
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.widget_render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: widgets render failed: {message}");
                    self.widget_render_error = Some(message);
                }
                self.dirty_widgets = false;
            }
        }
    }

    pub(super) fn set_widgets_scale(&mut self, scale: f64) {
        let mut changed = false;
        for surface in [
            self.widget_surface.as_mut(),
            self.widget_sheets_surface.as_mut(),
            self.widget_popup_surface.as_mut(),
            self.widget_selection_surface.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            let widgets = surface;
            let (w, h) = (widgets.logical_w, widgets.logical_h);
            if (widgets.scale - scale).abs() >= f64::EPSILON
                || !viewport_current_maps(&self.surface_viewports, &self.viewport_applied, widgets.layer.wl_surface(), w, h)
            {
                widgets.scale = scale;
                apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, widgets.layer.wl_surface(), w, h, scale);
                let device = self.renderer.device();
                if let Some(target) = widgets.target.as_mut() {
                    target.resize(device, w, h, scale);
                }
                changed = true;
            }
        }
        if changed {
            self.mark_widgets_dirty();
        }
    }
}
