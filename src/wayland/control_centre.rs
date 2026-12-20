// SPDX-License-Identifier: LicenseRef-Unknown
//! Control Centre model, query polling, command dispatch, drag state and input.

use super::*;

impl App {

    pub(super) fn bar_rect_to_screen(&self, rect: Rect) -> Rect {
        let metrics = bar_surface_metrics(&self.look, self.prefs.compact_bar);
        if self.look.bar.position == "bottom" {
            let screen_h = self
                .screen_logical_size()
                .map_or(metrics.layer_height + metrics.top_margin, |(_, h)| h as f32);
            Rect {
                y: screen_h - metrics.top_margin - (rect.y + rect.h),
                ..rect
            }
        } else {
            Rect {
                y: rect.y + metrics.top_margin,
                ..rect
            }
        }
    }

    pub(super) fn control_centre_anchor(&self) -> Option<Rect> {
        let model = self.bar_hover_model();
        let layout = full_bar_layout(&model, &self.look, 0.0, None);
        layout
            .system
            .or(layout.notifications)
            .or(layout.clock)
            .map(|rect| self.bar_rect_to_screen(rect))
    }

    pub(super) fn sync_control_centre_model(&mut self, now: Instant) {
        if self.control_centre.is_none() {
            return;
        }
        let date = widgets::now_local();
        let date_text = format!(
            "{}, {} {}",
            date.weekday_name(),
            date.day,
            date.month_name()
        );
        let uptime = std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|text| text.split('.').next()?.parse::<u64>().ok())
            .map(|minutes| {
                let minutes = minutes / 60;
                format!("Up {}h {}m", minutes / 60, minutes % 60)
            })
            .unwrap_or_default();
        let anchor = self.control_centre_anchor();
        let control_system = self.control_system.clone();
        let media = self.status.media.clone();
        let media_art = self.media_art_asset.clone();
        let battery = self.status.battery.clone();
        let reported_audio = self
            .status
            .audio
            .as_ref()
            .map(|audio| (audio.volume_percent.min(100), audio.muted));
        let reported_mic = self
            .status
            .mic
            .as_ref()
            .map(|mic| (mic.volume_percent.min(100), mic.muted));
        let reported_wifi = self.status.wifi_enabled;
        let wifi_hide_name = self
            .prefs
            .extra
            .get("wifiHideName")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let network = self.status.network.clone();
        let reported_bluetooth = self.status.bluetooth.as_ref().map(|bt| bt.powered);
        let bluetooth_connected = self.status.bluetooth.as_ref().map_or(0, |bt| bt.connected);
        let reported_dnd = self.notify_snapshot.dnd;
        let keep_awake = self.idle.config.keep_awake;
        let dark_mode = self
            .prefs
            .extra
            .get("colorMode")
            .and_then(serde_json::Value::as_str)
            .map_or(true, |mode| mode != "light");
        let gps_enabled = self
            .prefs
            .extra
            .get("gpsEnabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let recording_active = self.recording.state.active();
        let brightness = self.brightness;
        let weather_info = self.weather.clone();
        let network_kind = network.as_ref().map(|network| network.kind);

        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        let s = &mut surface.state;
        s.screen_w = surface.logical_w as f32;
        s.screen_h = surface.logical_h as f32;
        s.date = date_text;
        s.uptime = uptime;
        s.anchor = anchor;
        s.system = control_system;
        s.media = media;
        s.media_art = media_art;
        s.battery = battery;
        s.wifi_hide_name = wifi_hide_name;
        s.keep_awake = keep_awake;
        s.dark_mode = dark_mode;
        s.gps_enabled = gps_enabled;
        s.recording_active = recording_active;
        s.airplane_mode = s.wifi_enabled == Some(false) && s.bluetooth_enabled == Some(false);

        if now.saturating_duration_since(surface.weather_checked) >= Duration::from_secs(5) {
            surface.weather_checked = now;
            s.weather = control_centre_weather_report(weather_info.as_ref());
            s.weather_error = if s.weather.is_none() {
                Some("No forecast yet".to_owned())
            } else {
                None
            };
            s.night_light_available = executable_in_path("hyprsunset");
        }

        if let Some(over) = surface.volume_override {
            if reported_audio == Some((over.percent.min(100), over.muted))
                || now.saturating_duration_since(over.at) >= Duration::from_millis(3500)
            {
                surface.volume_override = None;
            }
        }
        let dragging_volume = matches!(surface.drag_slider, Some(ControlCentreSlider::Volume));
        s.volume_available = reported_audio.is_some();
        if !dragging_volume {
            if let Some(over) = surface.volume_override {
                s.volume_percent = over.percent.min(100);
                s.volume_muted = over.muted;
            } else if let Some((percent, muted)) = reported_audio {
                s.volume_percent = percent;
                s.volume_muted = muted;
            }
        }

        if let Some(over) = surface.mic_override {
            if reported_mic == Some((over.percent.min(100), over.muted))
                || now.saturating_duration_since(over.at) >= Duration::from_millis(3500)
            {
                surface.mic_override = None;
            }
        }
        let dragging_mic = matches!(surface.drag_slider, Some(ControlCentreSlider::Mic));
        s.mic_available = reported_mic.is_some();
        if !dragging_mic {
            if let Some(over) = surface.mic_override {
                s.mic_percent = over.percent.min(100);
                s.mic_muted = over.muted;
            } else if let Some((percent, muted)) = reported_mic {
                s.mic_percent = percent;
                s.mic_muted = muted;
            }
        }

        if let Some((enabled, at)) = surface.wifi_override {
            if reported_wifi == Some(enabled)
                || now.saturating_duration_since(at) >= Duration::from_millis(3500)
            {
                surface.wifi_override = None;
            }
        }
        if let Some((enabled, _)) = surface.wifi_override {
            s.wifi_enabled = Some(enabled);
        } else if let Some(enabled) = reported_wifi {
            s.wifi_enabled = Some(enabled);
        }
        if let Some(network) = network.as_ref() {
            s.wifi_wired = network.connected && network_kind == Some(status::NetworkKind::Ethernet);
            if network.connected {
                s.wifi_label = network.label.clone();
                s.wifi_signal = if network_kind == Some(status::NetworkKind::Wifi) {
                    network.signal.min(100)
                } else {
                    0
                };
            } else {
                s.wifi_label.clear();
                s.wifi_signal = 0;
            }
            if s.wifi_enabled.is_none()
                && network.connected
                && network_kind == Some(status::NetworkKind::Wifi)
            {
                s.wifi_enabled = Some(true);
            }
        }

        if let Some((enabled, at)) = surface.bluetooth_override {
            if reported_bluetooth == Some(enabled)
                || now.saturating_duration_since(at) >= Duration::from_millis(3500)
            {
                surface.bluetooth_override = None;
            }
        }
        if let Some((enabled, _)) = surface.bluetooth_override {
            s.bluetooth_enabled = Some(enabled);
        } else if let Some(enabled) = reported_bluetooth {
            s.bluetooth_enabled = Some(enabled);
        }
        s.bluetooth_connected = bluetooth_connected;

        if let Some((dnd, at)) = surface.dnd_override {
            if dnd == reported_dnd
                || now.saturating_duration_since(at) >= Duration::from_millis(3500)
            {
                surface.dnd_override = None;
            }
        }
        if let Some((dnd, _)) = surface.dnd_override {
            s.dnd = dnd;
        } else {
            s.dnd = reported_dnd;
        }

        if let Some((value, at)) = surface.brightness_override {
            if brightness == Some(value)
                || now.saturating_duration_since(at) >= Duration::from_millis(3500)
            {
                surface.brightness_override = None;
            }
        }
        s.brightness_available = brightness.is_some();
        let dragging_brightness =
            matches!(surface.drag_slider, Some(ControlCentreSlider::Brightness));
        if !dragging_brightness {
            if let Some((value, _)) = surface.brightness_override {
                s.brightness_percent = value.min(100);
            } else if let Some(value) = brightness {
                s.brightness_percent = value.min(100);
            }
        }
        s.armed_power_off = surface
            .power_armed_until
            .is_some_and(|until| now < until && s.armed_power_off);
    }

    pub(super) fn control_centre_layout_synced(
        &mut self,
        now: Instant,
    ) -> Option<(ControlCentreModel, ControlCentreLayout)> {
        self.sync_control_centre_model(now);
        let surface = self.control_centre.as_ref()?;
        let layout = control_centre_layout(&surface.state, &self.look);
        Some((surface.state.clone(), layout))
    }

    pub(super) fn ensure_control_centre_surface(&mut self) -> Result<(), String> {
        if self.control_centre.is_some() {
            return Ok(());
        }
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some("bwliss-control-centre"),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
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
        let now = Instant::now();
        let mut state = ControlCentreModel::new(logical_w as f32, logical_h as f32);
        state.night_light_available = executable_in_path("hyprsunset");
        state.reload_panel_config();
        self.control_centre = Some(ControlCentreSurface {
            shown_at: now,
            closing_at: None,
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
            state,
            drag_slider: None,
            drag_sent_value: None,
            drag_sent_at: now,
            volume_override: None,
            mic_override: None,
            wifi_override: None,
            bluetooth_override: None,
            brightness_override: None,
            dnd_override: None,
            power_armed_until: None,
            query_rx: None,
            query_inflight: None,
            last_query: None,
            next_query_at: now,
            net_sample: None,
            weather_checked: now.checked_sub(Duration::from_secs(10)).unwrap_or(now),
            anim: None,
            presented_logged: false,
            ripple: None,
        });
        self.dirty_control_centre = true;
        Ok(())
    }

    pub(super) fn destroy_control_centre(&mut self) {
        if let Some(mut surface) = self.control_centre.take() {
            drop(surface.target.take());
            drop(surface.layer);
            eprintln!("Bwliss: control centre closed");
            self.sync_notify_surface_lifecycle();
        }
        self.dirty_control_centre = false;
        self.control_centre_error = None;
    }

    pub(super) fn close_control_centre(&mut self) {
        if self.motion.reduced {
            self.destroy_control_centre();
            return;
        }
        if let Some(surface) = self.control_centre.as_mut() {
            if surface.closing_at.is_none() {
                surface.closing_at = Some(Instant::now());
                surface
                    .layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
                if let Ok(region) = Region::new(&self.compositor_state) {
                    surface
                        .layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
            }
            self.dirty_control_centre = true;
        } else {
            self.dirty_control_centre = false;
        }
    }

    pub(super) fn toggle_control_centre(&mut self) {
        if self
            .control_centre
            .as_ref()
            .is_some_and(|s| s.closing_at.is_none())
        {
            self.close_control_centre();
        } else {
            self.open_control_centre();
        }
    }

    pub(super) fn open_control_centre(&mut self) {
        self.close_launcher();
        self.close_media_dialog();
        self.close_clock_dialog();
        self.destroy_screenshot_surface();
        if self.control_centre.is_none() {
            if let Err(err) = self.ensure_control_centre_surface() {
                eprintln!("Bwliss: could not create control centre: {err}");
                return;
            }
        }
        self.control_system_at = Instant::now();
        self.close_notify_surface();
        let sample = self.control_sampler.sample();
        self.control_system = sample;
        let now = Instant::now();
        if let Some(surface) = self.control_centre.as_mut() {
            surface.closing_at = None;
            surface.layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            surface.layer.wl_surface().set_input_region(None);
            surface.layer.commit();
            surface.shown_at = now;
            surface.state.open_view(ControlCentreView::Main);
            surface.state.view = ControlCentreView::Main;
            surface.state.hover = None;
            surface.state.pressed = None;
            surface.state.hover_target = None;
            surface.state.pressed_target = None;
            surface.state.focus = None;
            surface.state.dragging = None;
            surface.state.dragging_ext = None;
            surface.state.wifi_password = None;
            surface.state.power_armed = None;
            surface.state.armed_power_off = false;
            surface.state.wifi_error = None;
            surface.state.bluetooth_error = None;
            surface.state.audio_error = None;
            surface.state.power_error = None;
            surface.state.night_light_error = None;
            surface.state.reload_panel_config();
            surface.state.night_light_available = executable_in_path("hyprsunset");
            surface.drag_slider = None;
            surface.drag_sent_value = None;
            surface.volume_override = None;
            surface.mic_override = None;
            surface.wifi_override = None;
            surface.bluetooth_override = None;
            surface.brightness_override = None;
            surface.dnd_override = None;
            surface.power_armed_until = None;
            surface.query_rx = None;
            surface.query_inflight = None;
            surface.last_query = None;
            surface.next_query_at = now;
            surface.net_sample = None;
            surface.weather_checked = now.checked_sub(Duration::from_secs(10)).unwrap_or(now);
        }
        self.dirty_control_centre = true;
        eprintln!("Bwliss: control centre opened");
    }

    pub(super) fn sync_control_centre_overrides(&mut self) {
        if self.control_centre.is_some() {
            self.sync_control_centre_model(Instant::now());
        }
    }

    pub(super) fn poll_control_centre_queries(&mut self, now: Instant) {
        if self.control_centre.is_none() {
            return;
        }
        let mut result: Option<(ControlCentreQuery, Option<String>)> = None;
        if let Some(surface) = self.control_centre.as_mut() {
            if let Some(rx) = surface.query_rx.as_ref() {
                match rx.try_recv() {
                    Ok(value) => {
                        result = Some(value);
                        surface.query_rx = None;
                        surface.query_inflight = None;
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        surface.query_rx = None;
                        surface.query_inflight = None;
                    }
                }
            }
        }
        if let Some((query, output)) = result {
            self.apply_control_centre_query_result(query, output);
        }
        let mut launch: Option<ControlCentreQuery> = None;
        if let Some(surface) = self.control_centre.as_mut() {
            if surface.query_inflight.is_none() && now >= surface.next_query_at {
                let view = surface.state.view;
                let previous = surface.last_query;
                let query = match view {
                    ControlCentreView::Wifi => Some(match previous {
                        Some(ControlCentreQuery::WifiList) => ControlCentreQuery::WifiKnown,
                        _ => ControlCentreQuery::WifiList,
                    }),
                    ControlCentreView::Bluetooth => Some(match previous {
                        Some(ControlCentreQuery::BluetoothPaired) => {
                            ControlCentreQuery::BluetoothDevices
                        }
                        _ => ControlCentreQuery::BluetoothPaired,
                    }),
                    ControlCentreView::Audio => Some(match previous {
                        Some(ControlCentreQuery::AudioSinks) => {
                            ControlCentreQuery::AudioDefaultSink
                        }
                        Some(ControlCentreQuery::AudioDefaultSink) => {
                            ControlCentreQuery::AudioStreams
                        }
                        _ => ControlCentreQuery::AudioSinks,
                    }),
                    ControlCentreView::Power | ControlCentreView::PowerProfile => {
                        Some(ControlCentreQuery::PowerProfile)
                    }
                    ControlCentreView::Main => Some(ControlCentreQuery::PowerProfile),
                    _ => None,
                };
                if let Some(query) = query {
                    let interval = match query {
                        ControlCentreQuery::BluetoothDevices
                        | ControlCentreQuery::BluetoothPaired => Duration::from_secs(3),
                        ControlCentreQuery::PowerProfile => Duration::from_secs(8),
                        _ => Duration::from_secs(5),
                    };
                    surface.query_inflight = Some(query);
                    surface.last_query = Some(query);
                    surface.next_query_at = now + interval;
                    launch = Some(query);
                } else {
                    surface.next_query_at = now + Duration::from_millis(400);
                }
            }
        }
        if let Some(query) = launch {
            let (tx, rx) = mpsc::channel();
            if let Some(surface) = self.control_centre.as_mut() {
                surface.query_rx = Some(rx);
            }
            let spawned = thread::Builder::new()
                .name("bwliss-cc-query".to_owned())
                .spawn(move || {
                    let output = run_control_centre_query(query);
                    let _ = tx.send((query, output));
                });
            if spawned.is_err() {
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.query_rx = None;
                    surface.query_inflight = None;
                }
            }
        }
    }

    pub(super) fn apply_control_centre_query_result(
        &mut self,
        query: ControlCentreQuery,
        output: Option<String>,
    ) {
        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        let s = &mut surface.state;
        let Some(text) = output else {
            match query {
                ControlCentreQuery::WifiList | ControlCentreQuery::WifiKnown => {
                    s.wifi_scanning = false;
                    s.wifi_error = Some("Wi-Fi is unavailable".to_owned());
                }
                ControlCentreQuery::BluetoothPaired | ControlCentreQuery::BluetoothDevices => {
                    s.bluetooth_discovering = false;
                    s.bluetooth_error = Some("Bluetooth is unavailable".to_owned());
                }
                ControlCentreQuery::AudioSinks
                | ControlCentreQuery::AudioDefaultSink
                | ControlCentreQuery::AudioStreams => {
                    s.audio_error = Some("Audio is unavailable".to_owned());
                }
                ControlCentreQuery::PowerProfile => {
                    s.power_error = Some("Power profiles are unavailable".to_owned());
                }
            }
            self.dirty_control_centre = true;
            return;
        };
        match query {
            ControlCentreQuery::WifiList => {
                let mut networks = WifiNetwork::parse_nmcli_list(&text);
                for network in &mut networks {
                    if network.connected {
                        network.known = true;
                        network.auto_connect = true;
                    }
                    if let Some(old) = s
                        .wifi_networks
                        .iter()
                        .find(|old| old.ssid == network.ssid)
                    {
                        network.known = network.known || old.known;
                        network.auto_connect = network.auto_connect || old.auto_connect;
                    }
                }
                s.wifi_networks = networks;
                s.wifi_scanning = false;
                s.wifi_error = None;
                let still_connecting = s
                    .wifi_connecting
                    .as_ref()
                    .is_some_and(|ssid| s.wifi_networks.iter().any(|network| &network.ssid == ssid && network.connecting));
                if !still_connecting {
                    s.wifi_connecting = None;
                }
            }
            ControlCentreQuery::WifiKnown => {
                let names: Vec<String> = text
                    .lines()
                    .map(|line| {
                        line.trim()
                            .replace("\\:", ":")
                            .trim_matches('"')
                            .to_owned()
                    })
                    .collect();
                for network in &mut s.wifi_networks {
                    if names.iter().any(|name| name == &network.ssid) {
                        network.known = true;
                        network.auto_connect = true;
                    }
                }
            }
            ControlCentreQuery::BluetoothPaired => {
                let paired = BluetoothDevice::parse_bluetoothctl(&text, true);
                for device in paired {
                    if let Some(existing) = s
                        .bluetooth_devices
                        .iter_mut()
                        .find(|existing| existing.address == device.address)
                    {
                        existing.paired = true;
                    } else {
                        s.bluetooth_devices.push(device);
                    }
                }
                s.bluetooth_devices.sort_by(|a, b| {
                    b.connected
                        .cmp(&a.connected)
                        .then_with(|| b.paired.cmp(&a.paired))
                        .then_with(|| {
                            a.display_name()
                                .to_lowercase()
                                .cmp(&b.display_name().to_lowercase())
                        })
                });
                s.bluetooth_discovering = false;
                s.bluetooth_error = None;
            }
            ControlCentreQuery::BluetoothDevices => {
                let mut devices = BluetoothDevice::parse_bluetoothctl(&text, false);
                for device in &mut devices {
                    if let Some(old) = s
                        .bluetooth_devices
                        .iter()
                        .find(|old| old.address == device.address)
                    {
                        device.paired = old.paired;
                        device.connected = old.connected;
                        device.connecting = old.connecting;
                        device.pairing = old.pairing;
                        device.battery = old.battery;
                    }
                }
                s.bluetooth_devices = devices;
                s.bluetooth_discovering = false;
                s.bluetooth_error = None;
            }
            ControlCentreQuery::AudioSinks => {
                let mut sinks = AudioSink::parse_pactl_sinks(&text);
                for sink in &mut sinks {
                    if let Some(old) = s
                        .audio_outputs
                        .iter()
                        .find(|old| old.id == sink.id || old.name == sink.name)
                    {
                        sink.is_default = old.is_default;
                        sink.volume = old.volume;
                        sink.muted = old.muted;
                    }
                }
                s.audio_outputs = sinks;
                s.audio_error = None;
            }
            ControlCentreQuery::AudioDefaultSink => {
                let name = text.trim();
                if !name.is_empty() {
                    for sink in &mut s.audio_outputs {
                        sink.is_default = sink.name == name || sink.id == name;
                    }
                }
            }
            ControlCentreQuery::AudioStreams => {
                let mut streams = AudioStream::parse_pactl_streams(&text);
                for stream in &mut streams {
                    if let Some(old) = s
                        .audio_streams
                        .iter()
                        .find(|old| old.id == stream.id)
                    {
                        stream.app = old.app.clone();
                        stream.media = old.media.clone();
                        stream.volume = old.volume;
                        stream.muted = old.muted;
                        stream.target = old.target.clone();
                    }
                }
                s.audio_streams = streams;
                s.audio_error = None;
            }
            ControlCentreQuery::PowerProfile => {
                // `powerprofilesctl list` marks the active profile with '*';
                // fall back to a bare `get` reply if that is all we got.
                let mut available: Vec<PowerProfile> = Vec::new();
                let mut active: Option<PowerProfile> = None;
                for line in text.lines() {
                    let name = line.trim().trim_start_matches('*').trim().trim_end_matches(':');
                    if let Some(profile) = PowerProfile::from_daemon_name(name) {
                        if !available.contains(&profile) {
                            available.push(profile);
                        }
                        if line.trim_start().starts_with('*') {
                            active = Some(profile);
                        }
                    }
                }
                if available.is_empty() {
                    if let Some(profile) = PowerProfile::from_daemon_name(&text) {
                        s.power_profile = profile;
                    }
                } else {
                    available.sort_by_key(|profile| match profile {
                        PowerProfile::PowerSaver => 0,
                        PowerProfile::Balanced => 1,
                        PowerProfile::Performance => 2,
                    });
                    s.power_profiles = available;
                    if let Some(profile) = active {
                        s.power_profile = profile;
                    }
                }
                s.power_error = None;
            }
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn tick_control_centre_network(&mut self, now: Instant) {
        let Some((interface, rx, tx)) = read_network_counters() else {
            return;
        };
        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        if let Some((old_interface, old_rx, old_tx, at)) = surface.net_sample.clone() {
            let elapsed = now.saturating_duration_since(at).as_secs_f64();
            if elapsed >= 0.8 {
                let down = rx.saturating_sub(old_rx) as f64 / elapsed;
                let up = tx.saturating_sub(old_tx) as f64 / elapsed;
                surface.net_sample = Some((interface.clone(), rx, tx, now));
                if old_interface == interface || surface.state.network_stats.is_none() {
                    let stats = surface
                        .state
                        .network_stats
                        .get_or_insert_with(NetworkStats::default);
                    if old_interface != interface {
                        stats.down_history.clear();
                        stats.up_history.clear();
                    }
                    stats.interface = interface;
                    stats.rx_bytes = rx;
                    stats.tx_bytes = tx;
                    stats.push_sample(down.round() as u64, up.round() as u64);
                    self.dirty_control_centre = true;
                } else {
                    let stats = surface
                        .state
                        .network_stats
                        .get_or_insert_with(NetworkStats::default);
                    stats.interface = interface;
                    stats.rx_bytes = rx;
                    stats.tx_bytes = tx;
                    stats.push_sample(down.round() as u64, up.round() as u64);
                    self.dirty_control_centre = true;
                }
            }
        } else {
            surface.net_sample = Some((interface, rx, tx, now));
        }
    }

    pub(super) fn render_control_centre(&mut self) {
        let Some(surface) = self.control_centre.as_ref() else {
            self.dirty_control_centre = false;
            return;
        };
        if !surface.configured {
            return;
        }
        let now = Instant::now();
        self.sync_control_centre_model(now);
        let (model, fallback_anim, elapsed, closing) = {
            let surface = self.control_centre.as_ref().unwrap();
            let fallback = surface
                .anim
                .is_none()
                .then(|| ControlCentreAnim::snap(&surface.state));
            let closing = surface.closing_at.is_some();
            let elapsed = if let Some(closed) = surface.closing_at {
                now.saturating_duration_since(closed).as_secs_f32()
            } else {
                now.saturating_duration_since(surface.shown_at).as_secs_f32()
            };
            (surface.state.clone(), fallback, elapsed, closing)
        };
        let duration = (if closing {
            self.look.bar_ms(190.0)
        } else {
            self.look.bar_ms(320.0)
        } / 1000.0)
            .max(0.01);
        if closing && (self.motion.reduced || elapsed >= duration) {
            self.destroy_control_centre();
            return;
        }
        let anim = self
            .control_centre
            .as_ref()
            .and_then(|surface| surface.anim.as_ref())
            .or(fallback_anim.as_ref())
            .unwrap();
        let mut scene = control_centre_scene_morph(
            &model,
            self.motion.theme(),
            &self.look,
            anim,
            elapsed,
            closing,
            self.motion.reduced,
        );
        let entering = !closing && !self.motion.reduced && elapsed < duration;
        let ripple_active = !self.motion.reduced
            && !entering
            && !closing
            && self
                .control_centre
                .as_ref()
                .and_then(|surface| surface.ripple)
                .is_some_and(|ripple| {
                    ripple.draw(&mut scene, render_rgb(self.motion.theme().on_surface, 1.0), &self.look)
                });
        let anim_settled = anim.is_settled();
        let outcome = {
            let Some(surface) = self.control_centre.as_mut() else {
                self.dirty_control_centre = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_control_centre = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_control_centre = entering || closing || ripple_active || !anim_settled;
                self.control_centre_error = None;
                if let Some(surface) = self.control_centre.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        eprintln!("Bwliss: control centre presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.control_centre_error.as_deref() != Some(message.as_str()) {
                    eprintln!("Bwliss: control centre render failed: {message}");
                    self.control_centre_error = Some(message);
                }
                self.dirty_control_centre = false;
            }
        }
    }

    pub(super) fn set_control_centre_scale(&mut self, scale: f64) {
        if let Some(surface) = self.control_centre.as_mut() {
            if (surface.scale - scale).abs() < f64::EPSILON {
                return;
            }
            surface.scale = scale;
            let buffer_scale = scale.round().max(1.0) as i32;
            surface.layer.wl_surface().set_buffer_scale(buffer_scale);
            let (w, h) = (surface.logical_w, surface.logical_h);
            let device = self.renderer.device();
            if let Some(target) = surface.target.as_mut() {
                target.resize(device, w, h, scale);
            }
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn set_control_centre_hover(&mut self, target: Option<ControlCentreTarget>) {
        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        let legacy = match target.as_ref() {
            Some(ControlCentreTarget::Main(hit)) => Some(*hit),
            _ => None,
        };
        if surface.state.hover_target != target || surface.state.hover != legacy {
            surface.state.hover_target = target;
            surface.state.hover = legacy;
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn set_control_centre_pressed(&mut self, target: Option<ControlCentreTarget>) {
        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        let legacy = match target.as_ref() {
            Some(ControlCentreTarget::Main(hit)) => Some(*hit),
            _ => None,
        };
        if surface.state.pressed_target != target || surface.state.pressed != legacy {
            surface.state.pressed_target = target;
            surface.state.pressed = legacy;
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn run_control_centre_command(&mut self, command: ControlCentreCommand, now: Instant) {
        if matches!(
            command,
            ControlCentreCommand::PowerAction(crate::control_centre::PowerActionKind::Lock)
        ) {
            self.close_control_centre();
            self.lock_session();
            return;
        }
        let mut osd: Option<(OsdKind, u8, bool)> = None;
        let mut close_after = false;
        let mut failure_slot: Option<&'static str> = None;
        let is_model_only = matches!(
            command,
            ControlCentreCommand::SetNightLightSchedule(_) | ControlCentreCommand::SetAirplane(_)
        );
        if let Some(surface) = self.control_centre.as_mut() {
            match &command {
                ControlCentreCommand::WifiRadio(enabled) => {
                    surface.wifi_override = Some((*enabled, now));
                    failure_slot = Some("wifi");
                }
                ControlCentreCommand::BluetoothPowered(enabled) => {
                    surface.bluetooth_override = Some((*enabled, now));
                    failure_slot = Some("bluetooth");
                }
                ControlCentreCommand::SetAirplane(enabled) => {
                    let radios_on = !*enabled;
                    surface.wifi_override = Some((radios_on, now));
                    surface.bluetooth_override = Some((radios_on, now));
                    let _ = status::send_radio_command(status::RadioCommand::Wifi(radios_on));
                    let _ =
                        status::send_radio_command(status::RadioCommand::Bluetooth(radios_on));
                }
                ControlCentreCommand::WifiScan => {
                    surface.state.wifi_scanning = true;
                    surface.next_query_at = now + Duration::from_millis(800);
                    surface.last_query = Some(ControlCentreQuery::WifiKnown);
                    failure_slot = Some("wifi");
                }
                ControlCentreCommand::WifiConnect { .. }
                | ControlCentreCommand::WifiDisconnect { .. }
                | ControlCentreCommand::WifiForget { .. } => {
                    surface.next_query_at = now + Duration::from_millis(900);
                    surface.last_query = Some(ControlCentreQuery::WifiKnown);
                    failure_slot = Some("wifi");
                }
                ControlCentreCommand::WifiSetAutoconnect { .. } => {
                    failure_slot = Some("wifi");
                }
                ControlCentreCommand::BluetoothScan(active) => {
                    surface.state.bluetooth_discovering = *active;
                    surface.next_query_at =
                        now + if *active { Duration::from_millis(400) } else { Duration::from_millis(100) };
                    surface.last_query = Some(ControlCentreQuery::BluetoothPaired);
                    failure_slot = Some("bluetooth");
                }
                ControlCentreCommand::BluetoothPair { .. }
                | ControlCentreCommand::BluetoothConnect { .. }
                | ControlCentreCommand::BluetoothDisconnect { .. }
                | ControlCentreCommand::BluetoothForget { .. } => {
                    surface.next_query_at = now + Duration::from_millis(700);
                    surface.last_query = Some(ControlCentreQuery::BluetoothPaired);
                    failure_slot = Some("bluetooth");
                }
                ControlCentreCommand::AudioSetDefaultSink { .. } => {
                    surface.next_query_at = now + Duration::from_millis(500);
                    surface.last_query = Some(ControlCentreQuery::AudioStreams);
                    failure_slot = Some("audio");
                }
                ControlCentreCommand::VolumeSet { target, percent } => {
                    let percent = (*percent).min(100);
                    match target {
                        AudioVolumeTarget::MasterSink => {
                            surface.volume_override = Some(TimedAudioOverride {
                                percent,
                                muted: false,
                                at: now,
                            });
                            osd = Some((OsdKind::Volume, percent, false));
                        }
                        AudioVolumeTarget::MasterSource => {
                            surface.mic_override = Some(TimedAudioOverride {
                                percent,
                                muted: false,
                                at: now,
                            });
                            osd = Some((OsdKind::Microphone, percent, false));
                        }
                        AudioVolumeTarget::Sink(_) | AudioVolumeTarget::Stream(_) => {}
                    }
                }
                ControlCentreCommand::VolumeMute { target, muted } => {
                    match target {
                        AudioVolumeTarget::MasterSink => {
                            let percent = surface.state.volume_percent.min(100);
                            surface.volume_override = Some(TimedAudioOverride {
                                percent,
                                muted: *muted,
                                at: now,
                            });
                            osd = Some((OsdKind::Volume, percent, *muted));
                        }
                        AudioVolumeTarget::MasterSource => {
                            let percent = surface.state.mic_percent.min(100);
                            surface.mic_override = Some(TimedAudioOverride {
                                percent,
                                muted: *muted,
                                at: now,
                            });
                            osd = Some((OsdKind::Microphone, percent, *muted));
                        }
                        AudioVolumeTarget::Sink(_) | AudioVolumeTarget::Stream(_) => {}
                    }
                }
                ControlCentreCommand::PowerAction(_) => {
                    close_after = true;
                }
                ControlCentreCommand::SetPowerProfile(_) => {
                    surface.state.power_error = None;
                    surface.next_query_at = now + Duration::from_secs(1);
                }
                ControlCentreCommand::SetBrightness(percent) => {
                    surface.brightness_override = Some(((*percent).min(100), now));
                }
                ControlCentreCommand::SetNightLight { .. }
                | ControlCentreCommand::SetNightLightSchedule(_) => {
                    surface.state.night_light_error = None;
                }
                ControlCentreCommand::RunCustomTile { .. } => {}
            }
        }
        if close_after {
            self.close_control_centre();
        }
        let ok = spawn_control_centre_command(&command);
        if !ok && !is_model_only {
            eprintln!(
                "Bwliss: control centre: {} failed to start",
                describe_command(&command)
            );
            if let Some(surface) = self.control_centre.as_mut() {
                match failure_slot {
                    Some("wifi") => {
                        surface.state.wifi_error = Some(format!(
                            "Could not run {}",
                            describe_command(&command)
                        ));
                    }
                    Some("bluetooth") => {
                        surface.state.bluetooth_error = Some(format!(
                            "Could not run {}",
                            describe_command(&command)
                        ));
                    }
                    Some("audio") => {
                        surface.state.audio_error = Some(format!(
                            "Could not run {}",
                            describe_command(&command)
                        ));
                    }
                    Some("power") => {
                        surface.state.power_error = Some(format!(
                            "Could not run {}",
                            describe_command(&command)
                        ));
                    }
                    _ => {}
                }
            }
        }
        if ok {
            if let Some((kind, percent, muted)) = osd {
                self.show_audio_osd(kind, percent, muted);
            }
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn control_centre_activation_effects(
        &mut self,
        target: &ControlCentreTarget,
        before_view: ControlCentreView,
        now: Instant,
    ) {
        if *target == ControlCentreTarget::Main(ControlCentreHit::MediaOpen) {
            self.close_control_centre();
            self.open_media_dialog();
            return;
        }
        if let ControlCentreTarget::CustomTile(index) = target {
            let tile_key = self.control_centre.as_ref().and_then(|surface| {
                surface
                    .state
                    .panel
                    .tiles
                    .get(*index)
                    .filter(|tile| !tile.custom)
                    .map(|tile| tile.key.clone())
            });
            let tile_state = self.control_centre.as_ref().map(|surface| {
                (
                    surface.state.keep_awake,
                    surface.state.dark_mode,
                    surface.state.gps_enabled,
                )
            });
            match tile_key.as_deref() {
                Some("awake") => {
                    if let Some((value, _, _)) = tile_state {
                        self.save_look_preference("idleKeepAwake", serde_json::Value::Bool(value));
                    }
                    return;
                }
                Some("dark") => {
                    if let Some((_, value, _)) = tile_state {
                        self.save_look_preference(
                            "colorMode",
                            serde_json::Value::String(if value { "dark" } else { "light" }.to_owned()),
                        );
                    }
                    return;
                }
                Some("location") => {
                    if let Some((_, _, value)) = tile_state {
                        self.save_look_preference("gpsEnabled", serde_json::Value::Bool(value));
                    }
                    return;
                }
                Some("capture") | Some("screenshot") => {
                    self.close_control_centre();
                    self.open_screenshot();
                    return;
                }
                Some("record") => {
                    self.close_control_centre();
                    self.pending_screenshot_mode = Some(screenshot::OverlayMode::Record);
                    self.open_screenshot();
                    return;
                }
                Some("picker") => {
                    self.close_control_centre();
                    self.pending_screenshot_mode = Some(screenshot::OverlayMode::Colour);
                    self.open_screenshot();
                    return;
                }
                Some("ocr") => {
                    self.close_control_centre();
                    self.pending_screenshot_mode = Some(screenshot::OverlayMode::Text);
                    self.open_screenshot();
                    return;
                }
                Some("timer") => {
                    self.close_control_centre();
                    self.clock_state.set_tab(ClockTab::Timer, self.motion.reduced);
                    self.open_clock_dialog();
                    return;
                }
                Some("stopwatch") => {
                    self.close_control_centre();
                    self.clock_state.set_tab(ClockTab::Stopwatch, self.motion.reduced);
                    self.open_clock_dialog();
                    return;
                }
                Some("session") => {
                    self.open_session_menu();
                    return;
                }
                Some("overview") => {
                    self.close_control_centre();
                    self.toggle_overview();
                    return;
                }
                Some("settings") => {
                    self.close_control_centre();
                    self.open_settings(None);
                    return;
                }
                Some("keybinds") => {
                    self.close_control_centre();
                    self.open_settings(Some("keybinds"));
                    return;
                }
                Some("keyboard") => {
                    // Lucid opens its keyboard switcher; Bwliss cycles the
                    // layout, as its bar chip does.
                    self.close_control_centre();
                    let _ = thread::Builder::new()
                        .name("bwliss-cc-kb-switch".to_owned())
                        .spawn(|| {
                            let _ = switch_keyboard_layout();
                        });
                    return;
                }
                _ => {}
            }
        }
        let media_sent = match target {
            ControlCentreTarget::Main(ControlCentreHit::MediaPlayPause) => {
                Some(self.play_pause_active_media())
            }
            ControlCentreTarget::Main(ControlCentreHit::MediaPrevious) => {
                Some(self.send_active_media_command("previous"))
            }
            ControlCentreTarget::Main(ControlCentreHit::MediaNext) => {
                Some(self.send_active_media_command("next"))
            }
            _ => None,
        };
        if media_sent == Some(false) {
            eprintln!("Bwliss: could not dispatch Control Centre media action");
        }
        if *target == ControlCentreTarget::OpenSettings {
            self.close_control_centre();
            self.open_settings(Some("monitors"));
            return;
        }
        if *target
            == ControlCentreTarget::Main(ControlCentreHit::Quick(QuickAction::Configure))
        {
            self.close_control_centre();
            self.open_settings(None);
            return;
        }
        let mut dnd_update: Option<bool> = None;
        if let Some(surface) = self.control_centre.as_mut() {
            let s = &mut surface.state;
            if matches!(
                target,
                ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Dnd))
            ) {
                dnd_update = Some(s.dnd);
                surface.dnd_override = Some((s.dnd, now));
            }
            if s.wifi_password.is_some()
                && matches!(
                    target,
                    ControlCentreTarget::WifiNetwork(_) | ControlCentreTarget::WifiConnect(_)
                )
            {
                s.focus = Some(ControlCentreTarget::WifiPasswordField);
            }
            if s.view != before_view {
                surface.query_rx = None;
                surface.query_inflight = None;
                surface.last_query = None;
                surface.next_query_at = now;
                s.hover = None;
                s.pressed = None;
                s.hover_target = None;
                s.pressed_target = None;
                s.focus = None;
            }
        }
        if let Some(dnd) = dnd_update {
            self.save_notification_setting(
                crate::render::paint::NotificationSetting::DoNotDisturb,
                dnd.into(),
            );
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn activate_control_centre_target(&mut self, target: ControlCentreTarget, now: Instant) {
        let Some(surface) = self.control_centre.as_ref() else {
            return;
        };
        let before_view = surface.state.view;
        let command = self
            .control_centre
            .as_mut()
            .and_then(|surface| surface.state.activate_target(target.clone()));
        self.control_centre_activation_effects(&target, before_view, now);
        if let Some(command) = command {
            self.run_control_centre_command(command, now);
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn control_centre_drag_start(
        &mut self,
        slider: ControlCentreSlider,
        x: f32,
        y: f32,
        layout: &ControlCentreLayout,
        now: Instant,
    ) {
        let mut command = None;
        if let Some(surface) = self.control_centre.as_mut() {
            let _ = surface
                .state
                .activate_target(ControlCentreTarget::Slider(slider));
            command = surface.state.drag_slider_to(layout, slider, x, y);
            let value = surface.state.slider_value(slider).unwrap_or(0);
            surface.drag_slider = Some(slider);
            surface.drag_sent_value = Some(value);
            surface.drag_sent_at = now;
        }
        if let Some(command) = command {
            self.run_control_centre_command(command, now);
        } else {
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn control_centre_drag_motion(
        &mut self,
        slider: ControlCentreSlider,
        x: f32,
        y: f32,
        layout: &ControlCentreLayout,
        now: Instant,
    ) {
        let mut command = None;
        let mut send = false;
        if let Some(surface) = self.control_centre.as_mut() {
            command = surface.state.drag_slider_to(layout, slider, x, y);
            let value = surface.state.slider_value(slider).unwrap_or(0);
            if surface.drag_sent_value != Some(value)
                && now.saturating_duration_since(surface.drag_sent_at) >= Duration::from_millis(45)
            {
                surface.drag_sent_value = Some(value);
                surface.drag_sent_at = now;
                send = true;
            }
            surface.state.dragging_ext = Some(slider);
            if let Some(kind) = slider.as_kind() {
                surface.state.dragging = Some(kind);
            }
        }
        if send {
            if let Some(command) = command {
                self.run_control_centre_command(command, now);
            }
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn control_centre_drag_finish(
        &mut self,
        slider: ControlCentreSlider,
        x: f32,
        y: f32,
        layout: &ControlCentreLayout,
        now: Instant,
    ) {
        let mut command = None;
        let mut send = false;
        if let Some(surface) = self.control_centre.as_mut() {
            command = surface.state.drag_slider_to(layout, slider, x, y);
            let value = surface.state.slider_value(slider).unwrap_or(0);
            send = surface.drag_sent_value != Some(value);
            if send {
                surface.drag_sent_value = Some(value);
                surface.drag_sent_at = now;
            }
            surface.drag_slider = None;
            surface.state.finish_slider_drag();
        }
        if send {
            if let Some(command) = command {
                self.run_control_centre_command(command, now);
            }
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn control_centre_key(&mut self, event: &KeyEvent) {
        if self
            .control_centre
            .as_ref()
            .is_some_and(|surface| surface.closing_at.is_some())
        {
            return;
        }
        let now = Instant::now();
        let Some((model, layout)) = self.control_centre_layout_synced(now) else {
            return;
        };
        let editing_password = model.view == ControlCentreView::Wifi
            && model.wifi_password.is_some()
            && model.focus == Some(ControlCentreTarget::WifiPasswordField);
        if editing_password {
            match event.keysym {
                Keysym::Escape => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.wifi_password = None;
                        surface.state.focus = None;
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                Keysym::BackSpace => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.pop_password_char();
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let command = self
                        .control_centre
                        .as_mut()
                        .and_then(|surface| surface.state.submit_password());
                    if let Some(command) = command {
                        self.run_control_centre_command(command, now);
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                _ => {
                    if let Some(text) = event.utf8.as_deref() {
                        if !text.is_empty() && !text.chars().any(char::is_control) {
                            if let Some(surface) = self.control_centre.as_mut() {
                                for ch in text.chars() {
                                    surface.state.push_password_char(ch);
                                }
                            }
                            self.dirty_control_centre = true;
                            return;
                        }
                    }
                }
            }
        }
        let key = match event.keysym {
            Keysym::Escape => ControlCentreKey::Escape,
            Keysym::Tab => ControlCentreKey::Tab,
            Keysym::ISO_Left_Tab => ControlCentreKey::BackTab,
            Keysym::Up => ControlCentreKey::Up,
            Keysym::Down => ControlCentreKey::Down,
            Keysym::Left => ControlCentreKey::Left,
            Keysym::Right => ControlCentreKey::Right,
            Keysym::Return | Keysym::KP_Enter => ControlCentreKey::Enter,
            Keysym::space => ControlCentreKey::Space,
            _ => return,
        };
        let before_view = model.view;
        let outcome = self
            .control_centre
            .as_mut()
            .map(|surface| surface.state.handle_key(key, &layout));
        let Some(outcome) = outcome else {
            return;
        };
        if outcome.close {
            self.close_control_centre();
            return;
        }
        if let Some(target) = outcome.activated.clone() {
            self.control_centre_activation_effects(&target, before_view, now);
        } else if outcome.changed {
            if let Some(surface) = self.control_centre.as_mut() {
                if surface.state.view != before_view {
                    surface.query_rx = None;
                    surface.query_inflight = None;
                    surface.last_query = None;
                    surface.next_query_at = now;
                }
            }
        }
        if let Some(command) = outcome.command {
            self.run_control_centre_command(command, now);
        }
        if outcome.handled || outcome.changed {
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn control_centre_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some(surface) = self.control_centre.as_ref() else {
            return;
        };
        if !surface.configured || surface.closing_at.is_some() {
            return;
        }
        let (x, y) = (position.0 as f32, position.1 as f32);
        let now = Instant::now();
        let Some((model, layout)) = self.control_centre_layout_synced(now) else {
            return;
        };
        let target = hit_control_centre_target(&model, &layout, x, y);
        match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                let dragging = self
                    .control_centre
                    .as_ref()
                    .and_then(|surface| surface.drag_slider);
                if let Some(slider) = dragging {
                    self.control_centre_drag_motion(slider, x, y, &layout, now);
                    self.set_control_centre_hover(Some(ControlCentreTarget::Slider(slider)));
                    return;
                }
                self.set_control_centre_hover(target.is_control().then_some(target));
            }
            PointerEventKind::Leave { .. } => {
                let dragging = self
                    .control_centre
                    .as_ref()
                    .and_then(|surface| surface.drag_slider);
                if let Some(slider) = dragging {
                    self.control_centre_drag_finish(slider, x, y, &layout, now);
                }
                self.set_control_centre_hover(None);
                self.set_control_centre_pressed(None);
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let ControlCentreTarget::Slider(slider) = target.clone() {
                    self.set_control_centre_hover(Some(target.clone()));
                    self.set_control_centre_pressed(Some(target));
                    self.control_centre_drag_start(slider, x, y, &layout, now);
                    return;
                }
                if !self.motion.reduced {
                    if let Some((rect, radius)) = ripple_rect_for_target(&model, &layout, &target, (x, y), &self.look) {
                        if let Some(surface) = self.control_centre.as_mut() {
                            surface.ripple = Some(MaterialRipple::new(rect, (x, y), radius));
                            self.dirty_control_centre = true;
                        }
                    }
                }
                self.set_control_centre_hover(target.is_control().then_some(target.clone()));
                self.set_control_centre_pressed((target != ControlCentreTarget::Panel).then_some(target));
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                let dragging = self
                    .control_centre
                    .as_ref()
                    .and_then(|surface| surface.drag_slider);
                if let Some(slider) = dragging {
                    self.control_centre_drag_finish(slider, x, y, &layout, now);
                    self.set_control_centre_pressed(None);
                    self.set_control_centre_hover(Some(ControlCentreTarget::Slider(slider)));
                    return;
                }
                let pressed = self
                    .control_centre
                    .as_ref()
                    .and_then(|surface| surface.state.pressed_target.clone());
                self.set_control_centre_pressed(None);
                if let Some(pressed) = pressed {
                    if pressed == target {
                        match &target {
                            ControlCentreTarget::Outside => self.close_control_centre(),
                            ControlCentreTarget::Panel => {}
                            _ => self.activate_control_centre_target(target.clone(), now),
                        }
                    }
                }
                self.set_control_centre_hover(target.is_control().then_some(target));
            }
            PointerEventKind::Axis { vertical, .. } => {
                let delta = if vertical.discrete != 0 {
                    vertical.discrete
                } else if vertical.value120 != 0 {
                    vertical.value120 / 120
                } else if vertical.absolute.abs() > 1.0 {
                    vertical.absolute.signum() as i32
                } else {
                    0
                };
                if delta == 0 {
                    return;
                }
                if let ControlCentreTarget::Slider(slider) = target {
                    let step = if delta > 0 { 5 } else { -5 };
                    let command = self.control_centre.as_mut().and_then(|surface| {
                        let current = surface.state.slider_value(slider)?;
                        let next = if step > 0 {
                            current.saturating_add(step as u8).min(100)
                        } else {
                            current.saturating_sub((-step) as u8)
                        };
                        surface.state.set_slider_percent(slider, next)
                    });
                    if let Some(command) = command {
                        self.run_control_centre_command(command, now);
                    }
                }
            }
            _ => {}
        }
    }
}
