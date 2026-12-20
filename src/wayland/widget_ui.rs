// SPDX-License-Identifier: LicenseRef-Unknown
//! Widget board lifecycle, actions, polling and rendering.

use super::*;

impl App {

    pub(super) fn init_widgets(&mut self) {
        let board = match WidgetBoard::load_default() {
            Ok(board) => board,
            Err(err) => {
                eprintln!("Bwliss: widgets: {err}");
                return;
            }
        };
        if board.instances.is_empty() {
            eprintln!("Bwliss: widgets: no widgets configured");
            return;
        }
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
            eprintln!(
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
        data.network = network_from_status(self.status.network.as_ref());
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
        if board
            .instances
            .iter()
            .any(|i| i.kind == WidgetKind::Games)
        {
            let (found, games) = widgets::scan_steam_library();
            data.games_found = found;
            data.games = games;
        }
        if board
            .instances
            .iter()
            .any(|i| i.kind == WidgetKind::Photo)
        {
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
        if board
            .instances
            .iter()
            .any(|i| i.kind == WidgetKind::Fetch)
        {
            data.fetch = Some(widgets::sample_fetch_info(&data.system));
        }
        data.frame_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        eprintln!("Bwliss: widgets loaded {count} widget(s) from config");
        self.widgets = Some(WidgetRuntime {
            board,
            data,
            adapter,
            animator,
            poll,
            sampler,
            scene: Scene::new([0.0, 0.0, 0.0, 0.0]),
            scene_valid: false,
            hidden: false,
        });
        self.dirty_widgets = true;
        if let Err(err) = self.create_widget_surface() {
            eprintln!("Bwliss: could not create widget layer surface: {err}");
            self.widgets = None;
            self.widget_surface = None;
            self.dirty_widgets = false;
        }
    }

    pub(super) fn create_widget_surface(&mut self) -> Result<(), String> {
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("empty input region: {err}"))?;
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Bottom,
            Some(WIDGET_LAYER_NAMESPACE),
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
        self.widget_surface = Some(WidgetSurface {
            lifted: false,
            above: false,
            input_rects: Vec::new(),
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
        });
        self.dirty_widgets = true;
        Ok(())
    }

    pub(super) fn activate_widget_action(&mut self, uid: String, action: bwliss_shell::widget_paint::WidgetAction) {
        use bwliss_shell::widget_paint::WidgetAction;
        match action {
            WidgetAction::Clock | WidgetAction::Glance | WidgetAction::Weather => {
                self.open_clock_dialog();
            }
            WidgetAction::SystemMetric(_) => {
                self.open_control_centre();
            }
            WidgetAction::GithubProfile => {
                if let Some(widgets) = self.widgets.as_ref() {
                    if crate::widget_layer::open_github_profile(&uid, &widgets.board) {
                        eprintln!("Bwliss: opened GitHub profile from widget {uid}");
                    }
                }
            }
            WidgetAction::GithubEditUser => {
                // The inline field normally takes focus at press time; this
                // is only a fallback for clicks that slip past routing.
                if let Some(anchor) = self.widget_card_center(&uid) {
                    let route = if let Some(widgets) = self.widgets.as_mut() {
                        widgets.adapter.input.open_menu(&mut widgets.board, &uid, anchor)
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
            WidgetAction::PaletteCopy(id) => {
                self.widget_palette_copy(id);
            }
            WidgetAction::PhoneAction(key) => {
                self.widget_phone_action(&uid, key);
            }
            WidgetAction::TimerPreset(mins) => {
                let now = self.clock_now();
                self.clock_state
                    .activate(ClockHit::TimerPreset(u64::from(mins) * 60), now, self.motion.reduced);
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
                    self.clock_state.activate(hit, self.clock_now(), self.motion.reduced);
                    self.sync_widget_status();
                    self.mark_widgets_dirty();
                } else {
                    eprintln!("Bwliss: unknown timer control {control}");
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
                eprintln!("Bwliss: {what} (pid {})", child.id());
                self.launched_children.push(child);
                true
            }
            Err(err) => {
                eprintln!("Bwliss: could not {what}: {err}");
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
                        eprintln!("Bwliss: wl-copy write failed");
                        return false;
                    }
                }
                self.launched_children.push(child);
                true
            }
            Err(err) => {
                eprintln!("Bwliss: wl-copy unavailable: {err}");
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
                    .unwrap_or_else(|| {
                        self.status
                            .bluetooth
                            .as_ref()
                            .is_some_and(|bt| bt.powered)
                    });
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
                    eprintln!("Bwliss: night light toggle failed to start");
                }
            }
            "sound" => {
                let on = self.widget_toggle_on(key).unwrap_or(false);
                let ok = spawn_control_centre_command(&ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSink,
                    muted: on,
                });
                if !ok {
                    eprintln!("Bwliss: sound toggle failed to start");
                }
            }
            "mic" => {
                let on = self.widget_toggle_on(key).unwrap_or(false);
                let ok = spawn_control_centre_command(&ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSource,
                    muted: on,
                });
                if !ok {
                    eprintln!("Bwliss: microphone toggle failed to start");
                }
            }
            other => {
                eprintln!("Bwliss: unknown widget toggle {other}");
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

    pub(super) fn widget_game_launch(&mut self, uid: &str, index: usize) {
        let (game, game_mode) = match self.widgets.as_ref() {
            Some(widgets) => {
                let Some(inst) = widgets.board.instance(uid) else {
                    return;
                };
                let ordered =
                    bwliss_shell::widgets::games_ordered(&widgets.data.games, inst.opts.games_by_name);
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
                    eprintln!(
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
            eprintln!("Bwliss: launched game {} ({})", game.name, game.id);
        }
    }

    pub(super) fn widget_shortcut_launch(&mut self, index: usize) {
        let pinned = match bwliss_shell::dock::load_pinned_default() {
            Ok(pinned) => pinned,
            Err(err) => {
                eprintln!("Bwliss: could not load pinned apps for shortcut: {err}");
                return;
            }
        };
        let Some(app) = pinned.get(index).cloned() else {
            eprintln!("Bwliss: shortcut index {index} out of range");
            return;
        };
        if app.app_id == files::APP_ID || app.id == files::APP_ID {
            self.motion.bounce_dock(&app.id);
            self.handle_command(Command::FilesOpen);
            self.dirty_dock = true;
            return;
        }
        if app.command.is_empty() {
            eprintln!("Bwliss: shortcut {} has no launch command", app.name);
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
            eprintln!("Bwliss: unknown palette colour id {id}");
            return;
        };
        if self.spawn_wl_copy(&hex) {
            eprintln!("Bwliss: copied palette colour {hex}");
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
            eprintln!("Bwliss: phone action {key} skipped: no device selected");
            return;
        };
        if !device
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            eprintln!("Bwliss: phone action {key} skipped: invalid device id");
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
                let spawned = std::thread::Builder::new()
                    .name("bwliss-phone-share".to_string())
                    .spawn(move || {
                        let Ok(out) = ProcessCommand::new("zenity")
                            .args(["--file-selection", "--multiple", "--title=Send to phone"])
                            .output()
                        else {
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
                if spawned.is_err() {
                    eprintln!("Bwliss: could not start phone file picker");
                }
            }
            other => {
                eprintln!("Bwliss: unknown phone action {other}");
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
            let committed = widgets.adapter.input.commit_text_now(&mut widgets.board);
            route.board_changed |= committed.board_changed;
            route.actions.extend(committed.actions);
            widgets.adapter.input.close_panel();
            widgets.adapter.input.close_menu();
            widgets.adapter.input.close_desktop_menu();
            widgets.adapter.disable_edit_mode(&mut widgets.board);
        }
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
            self.pref_bool("widgetsAbove", false),
            self.pref_bool("widgetsHideFullscreen", false),
        ];
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.behaviors = values;
            if widgets.adapter.input.edit_state().snap_enabled != values[0] {
                widgets.adapter.input.edit_state_mut().set_snap_enabled(values[0]);
            }
            if widgets.adapter.input.edit_state().lock_all != values[1] {
                widgets.adapter.input.edit_state_mut().set_lock_all(values[1]);
            }
        }
    }

    pub(super) fn widget_sheets_open(&self) -> bool {
        self.widgets
            .as_ref()
            .is_some_and(|widgets| {
                widgets.adapter.input.panel_up()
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
            .is_some_and(|widgets| widgets.adapter.input.behaviors[3]);
        hide && self.fullscreen_active && !self.widget_sheets_open()
    }

    /// Lifts the widget surface to the overlay (and grabs keys) while any
    /// sheet, the panel, text editing or immersive edit is up; otherwise
    /// it rests at Bottom (or Top when widgetsAbove is on).
    pub(super) fn sync_widget_surface_mode(&mut self) {
        let (want_lifted, want_above) = match self.widgets.as_ref() {
            Some(widgets) => {
                let input = &widgets.adapter.input;
                (
                    input.immersive()
                        || input.menu.is_some()
                        || input.desktop_menu.open
                        || input.text_editing(),
                    input.behaviors[2],
                )
            }
            None => return,
        };
        let Some(surface) = self.widget_surface.as_mut() else {
            return;
        };
        if surface.lifted == want_lifted && surface.above == want_above {
            return;
        }
        surface.lifted = want_lifted;
        surface.above = want_above;
        surface.layer.set_layer(if want_lifted {
            Layer::Overlay
        } else if want_above {
            Layer::Top
        } else {
            Layer::Bottom
        });
        surface.layer.set_keyboard_interactivity(if want_lifted {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        });
        surface.layer.commit();
    }

    pub(super) fn apply_widget_route(&mut self, route: &crate::widget_layer::RouteResult) {
        use crate::widget_layer::UiAction;
        if route.board_changed {
            if let Some(widgets) = self.widgets.as_mut() {
                if let Err(err) = widgets.adapter.save_board(&widgets.board) {
                    eprintln!("Bwliss: could not save widget layout: {err}");
                }
            }
        }
        for action in &route.actions {
            match action {
                UiAction::OpenSettings(slug) => self.open_settings(Some(slug)),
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
                UiAction::BehaviorToggle(key) => {
                    let key: &'static str = key;
                    let index = ["widgetsSnap", "widgetsPinAll", "widgetsAbove", "widgetsHideFullscreen"]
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
        vec![
            DesktopRow::new("widgets", "Widgets", "widgets"),
            DesktopRow::new("wallpaper", "Change Wallpaper", "wallpaper"),
            DesktopRow::new("theme", "Change Theme", "palette"),
            DesktopRow::new(
                "editMode",
                if edit_active { "Done Editing" } else { "Edit Desktop" },
                if edit_active { "check" } else { "edit" },
            )
            .with_divider(),
            DesktopRow::new("screenshot", "Take a Screenshot", "camera").with_divider(),
            DesktopRow::new("settings", "Settings", "settings").with_divider(),
        ]
    }

    pub(super) fn execute_desktop_action(&mut self, id: &str) {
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
            "screenshot" => self.open_screenshot(),
            "settings" => self.open_settings(None),
            _ => {}
        }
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
        let ctrl = self.ctrl_pressed;
        let key = match event.keysym {
            Keysym::Escape => DesktopKey::Escape,
            Keysym::Return | Keysym::KP_Enter => DesktopKey::Enter,
            Keysym::Tab => DesktopKey::Tab { back: false },
            Keysym::ISO_Left_Tab => DesktopKey::Tab { back: true },
            Keysym::Up => DesktopKey::Up,
            Keysym::Down => DesktopKey::Down,
            Keysym::Home => DesktopKey::Home,
            Keysym::End => DesktopKey::End,
            Keysym::Left => DesktopKey::Left,
            Keysym::Right => DesktopKey::Right,
            Keysym::space => DesktopKey::Space,
            Keysym::BackSpace => DesktopKey::Backspace,
            Keysym::Delete => DesktopKey::Delete,
            Keysym::z if ctrl => DesktopKey::CtrlZ,
            Keysym::f if ctrl => DesktopKey::CtrlF,
            _ => {
                if ctrl {
                    DesktopKey::Other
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
        if self.widget_fs_hidden()
            && !matches!(kind, PointerEventKind::Leave { .. })
        {
            return;
        }
        let screens = self.output_names();
        let primary = self.primary_screen_name();
        let mut route = crate::widget_layer::RouteResult::default();
        let mut pending_action: Option<(String, bwliss_shell::widget_paint::WidgetAction)> = None;
        let mut media_control = None;
        let mut seek_preview = None;
        let mut media_duration = 0.0;
        {
            let Some(widgets) = self.widgets.as_mut() else {
                return;
            };
            match kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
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
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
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
                    if route.calendar_press {
                        widgets.adapter.calendar.press(x, y);
                    }
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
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
                        let _ = widgets.adapter.calendar.release(
                            x,
                            y,
                            &self.look,
                            self.motion.reduced,
                        );
                        let release = widgets.adapter.input.release_pointer(x, y);
                        media_control = release.media;
                        pending_action = widgets.adapter.take_widget_action();
                        seek_preview = widgets.adapter.input.preview.take();
                        media_duration = widgets
                            .data
                            .media
                            .as_ref()
                            .map_or(0.0, |m| m.duration_secs);
                    } else if route.suppress_click {
                        widgets.adapter.calendar.leave();
                    }
                }
                PointerEventKind::Press { button: BTN_RIGHT, .. } => {
                    route = widgets.adapter.input.press_right(
                        &mut widgets.board,
                        x,
                        y,
                        screen_w,
                        screen_h,
                        &primary,
                    );
                }
                PointerEventKind::Release { button: BTN_RIGHT, .. } => {
                    route = widgets
                        .adapter
                        .input
                        .release_right(&mut widgets.board, x, y);
                }
                PointerEventKind::Axis { vertical, horizontal, .. } => {
                    let delta = if vertical.value120 != 0 {
                        f64::from(vertical.value120) / 120.0
                    } else if vertical.discrete != 0 {
                        f64::from(vertical.discrete)
                    } else {
                        vertical.absolute / 15.0
                    };
                    let delta_x = if horizontal.value120 != 0 {
                        f64::from(horizontal.value120) / 120.0
                    } else if horizontal.discrete != 0 {
                        f64::from(horizontal.discrete)
                    } else {
                        horizontal.absolute / 15.0
                    };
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
                eprintln!("Bwliss: could not dispatch desktop media action");
            }
        }
        if let Some((uid, action)) = pending_action {
            self.activate_widget_action(uid, action);
        }
        self.sync_widget_surface_mode();
        self.mark_widgets_dirty();
    }

    pub(super) fn poll_widgets(&mut self, dt: f32) {
        self.sync_widget_behaviors();
        let use_24h = self.look.bar.clock_24h;
        let use_celsius = self.look.units_is_metric();
        let reduced_motion = self.motion.reduced;
        let now = Instant::now();
        let unix = unix_now_secs();
        let look = &self.look;
        let Some(widgets) = self.widgets.as_mut() else {
            return;
        };
        widgets.adapter.advance_loading(dt);
        let mut changed = widgets.adapter.input.advance(dt, look, reduced_motion);
        changed |= widgets.adapter.calendar.advance(dt, look, reduced_motion);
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
            changed |= widgets.adapter.poll_visualiser(&mut widgets.data, bands, now);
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
        let sheets_open = widgets.adapter.input.panel_up()
            || widgets.adapter.input.menu.is_some()
            || widgets.adapter.input.desktop_menu.open
            || widgets.adapter.input.text_editing();
        let fs_hidden = widgets.adapter.input.behaviors[3]
            && self.fullscreen_active
            && !sheets_open;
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
        let media = media_from_status(self.status.media.as_ref());
        let battery = battery_from_status(self.status.battery.as_ref());
        let network = network_from_status(self.status.network.as_ref());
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
        // Load lyrics for a new track the same way the media dialog does
        // (embedded/file lyrics via the xesam:url path), before borrowing
        // the widget runtime mutably.
        let lyrics_update: Option<(Option<status::Lyrics>, bool)> =
            if has_lyrics && track_changed {
                let mut lyrics = None;
                let mut synced = false;
                if let Some(media_status) = self.status.media.as_ref() {
                    let url = if media_status.title.is_empty() {
                        String::new()
                    } else {
                        std::process::Command::new("playerctl")
                            .args(["metadata", "--format", "{{xesam:url}}"])
                            .stdin(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .output()
                            .ok()
                            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                            .unwrap_or_default()
                    };
                    let path = url
                        .strip_prefix("file://")
                        .map(std::path::PathBuf::from)
                        .or_else(|| (!url.is_empty()).then(|| std::path::PathBuf::from(&url)));
                    if let Some(path) = path.as_ref().filter(|path| path.is_file()) {
                        if let Some(parsed) = status::load_lyrics(path) {
                            synced = parsed.synced;
                            lyrics = Some(parsed);
                        }
                    }
                }
                Some((lyrics, synced))
            } else {
                None
            };
        let Some(widgets) = self.widgets.as_mut() else {
            return;
        };
        let mut changed = false;
        if track_changed {
            widgets.adapter.input.cancel();
        }
        changed |= replace_if_changed(&mut widgets.data.media, media);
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
                let hide_fs = input.behaviors[3] && self.fullscreen_active;
                let disabled = !self.pref_bool("widgetsEnabled", true);
                (
                    hide_fs && !sheets_open,
                    disabled || hide_fs,
                    hide_fs,
                )
            }
            None => (false, false, false),
        };
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.set_screens(screens);
            widgets.adapter.board_hidden = board_hidden;
            widgets.adapter.input.desktop_field = !hide_fs;
        }
        if fs_hidden {
            let needs_clear = self
                .widgets
                .as_ref()
                .is_none_or(|widgets| !widgets.scene_valid);
            if needs_clear {
                if let Some(widgets) = self.widgets.as_mut() {
                    widgets.scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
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
            }
            // Fall through: the (now empty) scene presents below and the
            // input region stays clear while hidden.
        }
        let needs_build = self
            .widgets
            .as_ref()
            .is_none_or(|widgets| !widgets.scene_valid);
        if needs_build && !fs_hidden {
            let theme = *self.motion.theme();
            let screen_name = self.primary_screen_name();
            let look = &self.look;
            let Some(widgets) = self.widgets.as_mut() else {
                self.dirty_widgets = false;
                return;
            };
            let mut media_animation = widgets.animator.paint_animation();
            if let (Some(frame), Some(fraction), Some(media)) = (
                media_animation.as_mut(),
                widgets.adapter.input.preview,
                widgets.data.media.as_ref(),
            ) {
                frame.live_position_secs = fraction * media.duration_secs;
            }
            widgets.scene = widgets.adapter.build_scene_animated(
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
            widgets.scene_valid = true;
            let rects = widgets.adapter.input_regions();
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
        let outcome = {
            let Some(widgets) = self.widgets.as_ref() else {
                self.dirty_widgets = false;
                return;
            };
            let scene = &widgets.scene;
            let Some(surface) = self.widget_surface.as_mut() else {
                self.dirty_widgets = false;
                return;
            };
            surface
                .target
                .as_mut()
                .map(|target| self.renderer.render(target, scene))
        };
        match outcome {
            Some(Ok(RenderOutcome::Presented)) => {
                self.dirty_widgets = false;
                self.widget_render_error = None;
                if !self.widgets_presented_logged {
                    self.widgets_presented_logged = true;
                    eprintln!("Bwliss: widgets first frame presented");
                }
            }
            Some(Ok(RenderOutcome::Deferred)) | None => {}
            Some(Err(err)) => {
                let message = err.to_string();
                if self.widget_render_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: widgets render failed: {message}");
                    self.widget_render_error = Some(message);
                }
                self.dirty_widgets = false;
            }
        }
    }

    pub(super) fn set_widgets_scale(&mut self, scale: f64) {
        let changed = if let Some(widgets) = self.widget_surface.as_mut() {
            if (widgets.scale - scale).abs() < f64::EPSILON {
                false
            } else {
                widgets.scale = scale;
                let buffer_scale = scale.round().max(1.0) as i32;
                widgets.layer.wl_surface().set_buffer_scale(buffer_scale);
                let (w, h) = (widgets.logical_w, widgets.logical_h);
                let device = self.renderer.device();
                if let Some(target) = widgets.target.as_mut() {
                    target.resize(device, w, h, scale);
                }
                true
            }
        } else {
            false
        };
        if changed {
            self.mark_widgets_dirty();
        }
    }
}
