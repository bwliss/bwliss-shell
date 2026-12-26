// SPDX-License-Identifier: MPL-2.0
//! Control Centre model, query polling, command dispatch, drag state and input.

use super::*;
use crate::control_centre::StudioAction;

/// Optimistic radio overrides stay visible until the status poll reports the
/// new state, or up to this long. BlueZ power transitions often take several
/// seconds; the old 3.5 s window expired first and bounced the tile backwards.
const RADIO_OVERRIDE_TIMEOUT: Duration = Duration::from_secs(8);
/// Upper bound for a pair/connect/disconnect row spinner before it clears.
const BLUETOOTH_ACTION_TIMEOUT: Duration = Duration::from_secs(25);

/// Last-known subview lists, kept across Control Centre opens so a view paints
/// its devices immediately while a background query refreshes them.
#[derive(Clone, Default)]
struct CcQueryCache {
    wifi_networks: Vec<WifiNetwork>,
    bluetooth_devices: Vec<BluetoothDevice>,
    audio_outputs: Vec<AudioSink>,
    audio_streams: Vec<AudioStream>,
    power_profiles: Vec<PowerProfile>,
    power_profile: Option<PowerProfile>,
}

static CC_QUERY_CACHE: std::sync::Mutex<Option<CcQueryCache>> = std::sync::Mutex::new(None);

fn remember_cc_query_state(state: &ControlCentreModel) {
    let mut guard = CC_QUERY_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some(CcQueryCache {
        wifi_networks: state.wifi_networks.clone(),
        bluetooth_devices: state.bluetooth_devices.clone(),
        audio_outputs: state.audio_outputs.clone(),
        audio_streams: state.audio_streams.clone(),
        power_profiles: state.power_profiles.clone(),
        power_profile: Some(state.power_profile),
    });
}

fn restore_cc_query_state(state: &mut ControlCentreModel) {
    let cached = CC_QUERY_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(cached) = cached {
        if !cached.wifi_networks.is_empty() {
            state.wifi_networks = cached.wifi_networks;
        }
        if !cached.bluetooth_devices.is_empty() {
            state.bluetooth_devices = cached.bluetooth_devices;
        }
        if !cached.audio_outputs.is_empty() {
            state.audio_outputs = cached.audio_outputs;
        }
        if !cached.audio_streams.is_empty() {
            state.audio_streams = cached.audio_streams;
        }
        if !cached.power_profiles.is_empty() {
            state.power_profiles = cached.power_profiles;
        }
        if let Some(profile) = cached.power_profile {
            state.power_profile = profile;
        }
    }
}

fn mark_query_loading(state: &mut ControlCentreModel, query: ControlCentreQuery) {
    match query {
        ControlCentreQuery::WifiList | ControlCentreQuery::WifiKnown => state.wifi_loading = true,
        ControlCentreQuery::BluetoothPaired
        | ControlCentreQuery::BluetoothConnected
        | ControlCentreQuery::BluetoothDevices => state.bluetooth_loading = true,
        ControlCentreQuery::AudioSinks
        | ControlCentreQuery::AudioDefaultSink
        | ControlCentreQuery::AudioStreams => state.audio_loading = true,
        ControlCentreQuery::PowerProfile => state.power_loading = true,
    }
}

fn clear_query_loading(state: &mut ControlCentreModel, query: ControlCentreQuery) {
    match query {
        ControlCentreQuery::WifiList | ControlCentreQuery::WifiKnown => state.wifi_loading = false,
        ControlCentreQuery::BluetoothPaired
        | ControlCentreQuery::BluetoothConnected
        | ControlCentreQuery::BluetoothDevices => state.bluetooth_loading = false,
        ControlCentreQuery::AudioSinks
        | ControlCentreQuery::AudioDefaultSink
        | ControlCentreQuery::AudioStreams => state.audio_loading = false,
        ControlCentreQuery::PowerProfile => state.power_loading = false,
    }
}

fn reset_view_queries(surface: &mut ControlCentreSurface, now: Instant) {
    surface.query_rx = None;
    surface.query_inflight = None;
    surface.last_query = None;
    surface.next_query_at = now;
    surface.state.wifi_loading = false;
    surface.state.bluetooth_loading = false;
    surface.state.audio_loading = false;
    surface.state.power_loading = false;
}

impl App {
    pub(super) fn bar_rect_to_screen(&self, rect: Rect) -> Rect {
        let metrics = bar_surface_metrics(&self.look);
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
        let media_palette = if self.pref_bool("mediaArtTint", true) {
            self.media_accent_rgb.map(|seed| {
                bwliss_shell::media_art::media_palette_for_asset(
                    self.motion.theme(),
                    seed,
                    self.media_art_asset.as_deref(),
                )
            })
        } else {
            None
        };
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
            .unwrap_or(true);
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
        let system_header_buttons = self.look.system_header_buttons.clone();
        let network_kind = network.as_ref().map(|network| network.kind);

        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        if let Some(at) = surface.bluetooth_action_at {
            if now.saturating_duration_since(at) >= BLUETOOTH_ACTION_TIMEOUT {
                surface.bluetooth_action_at = None;
                for device in &mut surface.state.bluetooth_devices {
                    device.connecting = false;
                    device.pairing = false;
                }
            }
        }
        let s = &mut surface.state;
        s.screen_w = surface.logical_w as f32;
        s.screen_h = surface.logical_h as f32;
        s.date = date_text;
        s.uptime = uptime;
        s.anchor = anchor;
        s.system = control_system;
        s.media = media;
        s.media_art = media_art;
        s.media_palette = media_palette;
        s.battery = battery;
        s.wifi_hide_name = wifi_hide_name;
        s.keep_awake = keep_awake;
        s.dark_mode = dark_mode;
        s.gps_enabled = gps_enabled;
        s.recording_active = recording_active;
        s.system_header_buttons = system_header_buttons;
        s.airplane_mode = s.wifi_enabled == Some(false) && s.bluetooth_enabled == Some(false);

        if surface.weather_checked.poll() {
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
                || now.saturating_duration_since(at) >= RADIO_OVERRIDE_TIMEOUT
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
                || now.saturating_duration_since(at) >= RADIO_OVERRIDE_TIMEOUT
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
        self.track_fractional_surface(&wl_surface);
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
        restore_cc_query_state(&mut state);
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
            bluetooth_action_at: None,
            brightness_override: None,
            dnd_override: None,
            power_armed_until: None,
            query_rx: None,
            query_inflight: None,
            last_query: None,
            next_query_at: now,
            net_sample: None,
            weather_checked: atomical::PeriodicTimer::every_ready(Duration::from_secs(5)),
            anim: None,
            presented_logged: false,
            caret_blink_at: now,
            caret_visible: true,
            password_text_drag: false,
            last_password_click: None,
            tile_scrollbar_drag: false,
        });
        self.dirty_control_centre = true;
        Ok(())
    }

    pub(super) fn destroy_control_centre(&mut self) {
        crate::control_centre::cancel_control_centre_queries();
        if let Some(mut surface) = self.control_centre.take() {
            drop(surface.target.take());
            drop(surface.layer);
            atomical::log_prod!("Bwliss: control centre closed");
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
                crate::control_centre::cancel_control_centre_queries();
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

    pub(super) fn open_control_centre_studio(&mut self) {
        self.open_control_centre();
        if let Some(surface) = self.control_centre.as_mut() {
            surface.state.open_view(ControlCentreView::Studio);
            surface.anim = Some(ControlCentreAnim::snap(&surface.state));
        }
        self.dirty_control_centre = true;
    }

    pub(super) fn open_control_centre(&mut self) {
        self.close_launcher();
        self.close_media_dialog();
        self.close_clock_dialog();
        self.destroy_screenshot_surface();
        if self.control_centre.is_none() {
            if let Err(err) = self.ensure_control_centre_surface() {
                atomical::log_error!("Bwliss: could not create control centre: {err}");
                return;
            }
        }
        self.control_system_at = Instant::now();
        // Never sample `/proc`/`df` synchronously on the UI thread here: ask
        // the background sampler and reuse the last completed snapshot.
        if let Some(sample) = crate::control_centre::latest_control_centre_system_sample() {
            self.control_system = sample;
        }
        let _ = crate::control_centre::request_control_centre_system_sample();
        self.close_notify_surface();
        let now = Instant::now();
        crate::control_centre::cancel_control_centre_queries();
        if let Some(surface) = self.control_centre.as_mut() {
            surface.closing_at = None;
            surface
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            surface.layer.wl_surface().set_input_region(None);
            surface.layer.commit();
            surface.shown_at = now;
            surface.presented_logged = false;
            surface.state.open_view(ControlCentreView::Main);
            surface.state.scroll = 0.0;
            surface.anim = None;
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
            surface.state.wifi_loading = false;
            surface.state.bluetooth_loading = false;
            surface.state.audio_loading = false;
            surface.state.power_loading = false;
            surface.state.reload_panel_config();
            surface.state.night_light_available = executable_in_path("hyprsunset");
            surface.drag_slider = None;
            surface.drag_sent_value = None;
            surface.volume_override = None;
            surface.mic_override = None;
            surface.wifi_override = None;
            surface.bluetooth_override = None;
            surface.bluetooth_action_at = None;
            surface.brightness_override = None;
            surface.dnd_override = None;
            surface.power_armed_until = None;
            surface.query_rx = None;
            surface.query_inflight = None;
            surface.last_query = None;
            surface.next_query_at = now;
            surface.net_sample = None;
            surface.weather_checked.fire_now();
        }
        // Seed Wi-Fi/Bluetooth lists from the startup prefetch so the
        // panes render instantly; the per-view tick queries still
        // refresh them in the background.
        let fresh: Vec<(ControlCentreQuery, String)> = [
            ControlCentreQuery::WifiList,
            ControlCentreQuery::WifiKnown,
            ControlCentreQuery::BluetoothPaired,
            ControlCentreQuery::BluetoothConnected,
            ControlCentreQuery::BluetoothDevices,
        ]
        .iter()
        .filter_map(|query| {
            self.net_prefetch_cache.get(query).and_then(|(text, at)| {
                (now.saturating_duration_since(*at) < Duration::from_secs(600))
                    .then(|| (*query, text.clone()))
            })
        })
        .collect();
        for (query, text) in fresh {
            self.apply_control_centre_query_result(query, Some(text));
        }
        self.dirty_control_centre = true;
        atomical::log_prod!("Bwliss: control centre opened");
    }

    pub(super) fn sync_control_centre_overrides(&mut self) {
        if self.control_centre.is_some() {
            self.sync_control_centre_model(Instant::now());
        }
    }

    /// Pumps the background system sampler (CPU/RAM/disk/fans) off the UI
    /// thread and publishes changed snapshots to the Control Centre.
    pub(super) fn tick_control_centre_system(&mut self, now: Instant) {
        if self.control_centre.is_none() {
            return;
        }
        if now.saturating_duration_since(self.control_system_at) >= Duration::from_secs(2) {
            self.control_system_at = now;
            let _ = crate::control_centre::request_control_centre_system_sample();
        }
        if let Some(sample) = crate::control_centre::latest_control_centre_system_sample() {
            if sample != self.control_system {
                self.control_system = sample;
                self.dirty_control_centre = true;
            }
        }
        let editing_password = self.control_centre.as_ref().is_some_and(|surface| {
            surface.closing_at.is_none()
                && surface.state.view == ControlCentreView::Wifi
                && surface.state.wifi_password.is_some()
                && surface.state.focus == Some(ControlCentreTarget::WifiPasswordField)
        });
        let mut blink_dirty = false;
        if let Some(surface) = self.control_centre.as_mut() {
            if editing_password {
                let visible = glint::widgets::caret_blink_visible(
                    now.saturating_duration_since(surface.caret_blink_at)
                        .as_secs_f32(),
                );
                if visible != surface.caret_visible {
                    surface.caret_visible = visible;
                    blink_dirty = true;
                }
            } else if !surface.caret_visible {
                surface.caret_visible = true;
                blink_dirty = true;
            }
        }
        if blink_dirty {
            self.dirty_control_centre = true;
        }
    }

    pub(super) fn poll_control_centre_queries(&mut self, now: Instant) {
        if self.control_centre.is_none() {
            return;
        }
        let mut result: Option<(ControlCentreQuery, Option<String>)> = None;
        let mut abandoned: Option<ControlCentreQuery> = None;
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
                        abandoned = surface.query_inflight.take();
                        surface.query_rx = None;
                    }
                }
            }
        }
        if let Some(query) = abandoned {
            if let Some(surface) = self.control_centre.as_mut() {
                clear_query_loading(&mut surface.state, query);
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
                    ControlCentreView::Wifi if surface.state.wifi_checked() => {
                        Some(match previous {
                            Some(ControlCentreQuery::WifiList) => ControlCentreQuery::WifiKnown,
                            _ => ControlCentreQuery::WifiList,
                        })
                    }
                    ControlCentreView::Bluetooth if surface.state.bluetooth_checked() => {
                        Some(match previous {
                            Some(ControlCentreQuery::BluetoothPaired) => {
                                ControlCentreQuery::BluetoothDevices
                            }
                            Some(ControlCentreQuery::BluetoothDevices) => {
                                ControlCentreQuery::BluetoothConnected
                            }
                            _ => ControlCentreQuery::BluetoothPaired,
                        })
                    }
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
                    ControlCentreView::Main | ControlCentreView::Studio => {
                        Some(ControlCentreQuery::PowerProfile)
                    }
                    _ => None,
                };
                if let Some(query) = query {
                    let interval = match query {
                        ControlCentreQuery::BluetoothDevices
                        | ControlCentreQuery::BluetoothConnected
                        | ControlCentreQuery::BluetoothPaired => Duration::from_secs(2),
                        ControlCentreQuery::PowerProfile => Duration::from_secs(8),
                        _ => Duration::from_secs(5),
                    };
                    surface.query_inflight = Some(query);
                    surface.last_query = Some(query);
                    surface.next_query_at = now + interval;
                    mark_query_loading(&mut surface.state, query);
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
            let queued = crate::control_centre::submit_control_centre_query(query, tx);
            if !queued {
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.query_rx = None;
                    surface.query_inflight = None;
                    clear_query_loading(&mut surface.state, query);
                }
            }
        }
    }

    /// Startup prefetch (loading-screen window): runs the Wi-Fi and
    /// Bluetooth list queries on a background thread so the Control
    /// Centre panes open with data already in hand. Cached raw
    /// outputs are replayed through the normal apply path on open
    /// (fresh for 600s; per-view tick queries keep them current
    /// afterwards); results arriving while the centre is open
    /// apply live. No discovery scan is triggered — `devices` lists
    /// known/paired hardware only.
    pub(super) fn spawn_net_prefetch(&mut self) {
        if self.net_prefetch_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.net_prefetch_rx = Some(rx);
        // Wi-Fi and Bluetooth prefetch on parallel threads: nmcli's
        // list can take seconds on some systems and must not delay
        // the (fast) bluetoothctl queries behind it. The channel
        // disconnects only when both threads finish, which is also
        // the loading overlay's drained signal.
        let run_query = |query: ControlCentreQuery, retries: u32| -> Option<String> {
            let argv = query.argv();
            let (program, args) = argv.split_first()?;
            for attempt in 0..=retries {
                let output = std::process::Command::new(program)
                    .args(args)
                    .env("LC_ALL", "C")
                    .env("LANG", "C")
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .ok()
                    .filter(|output| output.status.success())
                    .map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
                if output.is_some() {
                    return output;
                }
                if attempt < retries {
                    // bluetoothd may still be activating at login;
                    // the first post-boot calls can fail transiently.
                    thread::sleep(Duration::from_millis(400));
                }
            }
            atomical::log_error!("Bwliss: net prefetch {query:?} failed");
            None
        };
        let wifi_tx = tx.clone();
        let wifi = atomical::spawn_named("bwliss-net-prefetch-wifi".to_owned(), move || {
            for query in [ControlCentreQuery::WifiList, ControlCentreQuery::WifiKnown] {
                let output = run_query(query, 1);
                if wifi_tx.send((query, output)).is_err() {
                    break;
                }
            }
        });
        let bluetooth =
            atomical::spawn_named("bwliss-net-prefetch-bluetooth".to_owned(), move || {
                for query in [
                    ControlCentreQuery::BluetoothPaired,
                    ControlCentreQuery::BluetoothConnected,
                    ControlCentreQuery::BluetoothDevices,
                ] {
                    let output = run_query(query, 3);
                    if tx.send((query, output)).is_err() {
                        break;
                    }
                }
            });
        if wifi.is_err() && bluetooth.is_err() {
            self.net_prefetch_rx = None;
        }
    }

    pub(super) fn poll_net_prefetch(&mut self) {
        let Some(rx) = self.net_prefetch_rx.take() else {
            return;
        };
        let mut results = Vec::new();
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(value) => results.push(value),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if !disconnected {
            self.net_prefetch_rx = Some(rx);
        }
        let now = Instant::now();
        let mut saw_bluetooth = false;
        for (query, output) in results {
            if matches!(
                query,
                ControlCentreQuery::BluetoothPaired
                    | ControlCentreQuery::BluetoothConnected
                    | ControlCentreQuery::BluetoothDevices
            ) {
                saw_bluetooth = true;
            }
            let Some(text) = output else {
                continue;
            };
            self.net_prefetch_cache.insert(query, (text.clone(), now));
            if self.control_centre.is_some() {
                self.apply_control_centre_query_result(query, Some(text));
            }
        }
        if saw_bluetooth && !self.bt_warmup_done {
            self.warm_bluetooth_paint();
        }
    }

    /// Pays the Bluetooth pane's first-paint costs (text shaping —
    /// including font-fallback searches for exotic device names —
    /// and Material icon glyph rasterization) once, here during
    /// startup, by rendering a synthetic Bluetooth pane offscreen.
    /// Without this, first opening the tab hitches the UI thread
    /// for ~half a second while the same work happens in paint.
    pub(super) fn warm_bluetooth_paint(&mut self) {
        self.bt_warmup_done = true;
        let look = self.look.clone();
        let mut devices = Vec::new();
        for query in [
            ControlCentreQuery::BluetoothPaired,
            ControlCentreQuery::BluetoothDevices,
        ] {
            if let Some((text, _)) = self.net_prefetch_cache.get(&query) {
                devices = BluetoothDevice::parse_bluetoothctl(text, true);
                if !devices.is_empty() {
                    break;
                }
            }
        }
        let mut scene = Scene::new([0.0; 4]);
        let ink = [1.0; 4];
        let mut y = 8.0f32;
        let mut line =
            |scene: &mut Scene, text: &str, size: f32, weight: u16, family: FontFamily| {
                scene.text(10.0, y, text, size, weight, ink, family);
                y += size * 1.8;
            };
        for text in [
            "Scan for devices",
            "Loading devices…",
            "Scanning…",
            "No Bluetooth devices",
            "Bluetooth is off",
            "Pair",
            "Connect",
            "Disconnect",
        ] {
            line(
                &mut scene,
                text,
                look.fs(11.5).max(9.5),
                550,
                FontFamily::Sans,
            );
        }
        for glyph in [
            "bluetooth_searching",
            "bluetooth",
            "bluetooth_connected",
            "bluetooth_disabled",
            "close",
        ] {
            line(
                &mut scene,
                glyph,
                look.dp(18.0).max(13.0),
                400,
                FontFamily::Icons,
            );
        }
        for device in &devices {
            line(
                &mut scene,
                &device.display_name(),
                look.fs(12.5).max(10.0),
                600,
                FontFamily::Sans,
            );
            line(
                &mut scene,
                &device.status_text(),
                look.fs(9.5).max(8.0),
                450,
                FontFamily::Sans,
            );
            line(
                &mut scene,
                device.glyph(),
                look.dp(17.0).max(13.0),
                400,
                FontFamily::Icons,
            );
        }
        let scale = if self.bar.scale.is_finite() && self.bar.scale > 0.0 {
            self.bar.scale as f32
        } else {
            1.0
        };
        self.renderer.spawn_text_warmup(&scene, scale);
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
        clear_query_loading(s, query);
        let Some(text) = output else {
            match query {
                ControlCentreQuery::WifiList | ControlCentreQuery::WifiKnown => {
                    s.wifi_scanning = false;
                    s.wifi_error = Some("Wi-Fi is unavailable".to_owned());
                }
                ControlCentreQuery::BluetoothPaired
                | ControlCentreQuery::BluetoothConnected
                | ControlCentreQuery::BluetoothDevices => {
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
            remember_cc_query_state(s);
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
                    if let Some(old) = s.wifi_networks.iter().find(|old| old.ssid == network.ssid) {
                        network.known = network.known || old.known;
                        network.auto_connect = network.auto_connect || old.auto_connect;
                    }
                }
                s.wifi_networks = networks;
                s.wifi_scanning = false;
                s.wifi_error = None;
                let still_connecting = s.wifi_connecting.as_ref().is_some_and(|ssid| {
                    s.wifi_networks
                        .iter()
                        .any(|network| &network.ssid == ssid && network.connecting)
                });
                if !still_connecting {
                    s.wifi_connecting = None;
                }
            }
            ControlCentreQuery::WifiKnown => {
                let names: Vec<String> = text
                    .lines()
                    .map(|line| line.trim().replace("\\:", ":").trim_matches('"').to_owned())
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
                        existing.pairing = false;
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
            ControlCentreQuery::BluetoothConnected => {
                let connected = BluetoothDevice::parse_bluetoothctl(&text, false);
                for device in &mut s.bluetooth_devices {
                    if connected
                        .iter()
                        .any(|active| active.address == device.address)
                    {
                        device.connected = true;
                        device.connecting = false;
                        device.pairing = false;
                    } else {
                        device.connected = false;
                    }
                }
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
                    if let Some(old) = s.audio_streams.iter().find(|old| old.id == stream.id) {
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
                    let name = line
                        .trim()
                        .trim_start_matches('*')
                        .trim()
                        .trim_end_matches(':');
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
        remember_cc_query_state(s);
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
            } else if !surface.presented_logged {
                0.0
            } else {
                now.saturating_duration_since(surface.shown_at)
                    .as_secs_f32()
            };
            let mut model = surface.state.clone();
            model.caret_visible = surface.caret_visible;
            (model, fallback, elapsed, closing)
        };
        let duration = (if closing {
            self.look.bar_ms(200.0)
        } else {
            // Entry stays dirty until the delayed content fade
            // (70+180) finishes, not just the 360ms morph.
            self.look
                .bar_ms(360.0)
                .max(self.look.bar_ms(70.0) + self.look.bar_ms(180.0))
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
        let scene = control_centre_scene_morph(
            &model,
            self.motion.theme(),
            &self.look,
            anim,
            elapsed,
            closing,
            self.motion.reduced,
        );
        let entering = !closing && !self.motion.reduced && elapsed < duration;
        // Ripples are baked into the painted content (parent-bound,
        // riding the morph transform); `anim.is_settled()` accounts for
        // the ripple tween, keeping the dirty loop alive while it runs.
        let anim_settled = anim.is_settled();
        let mut bubble_scene = Scene::new([0.0; 4]);
        let mut tile_list_scene = Scene::new([0.0; 4]);
        if !closing {
            if !entering && anim.view_progress() >= 0.999 {
                crate::control_centre::paint_studio_context_overlay(
                    &mut bubble_scene,
                    &mut tile_list_scene,
                    &model,
                    self.motion.theme(),
                    &self.look,
                    anim,
                );
            }
            crate::control_centre::paint_studio_drag_overlay(
                &mut bubble_scene,
                &model,
                self.motion.theme(),
                &self.look,
                anim,
            );
            crate::control_centre::paint_slider_bubbles_overlay(
                &mut bubble_scene,
                &model,
                anim,
                self.motion.theme(),
                &self.look,
            );
        }
        let outcome = {
            let Some(surface) = self.control_centre.as_mut() else {
                self.dirty_control_centre = false;
                return;
            };
            let Some(target) = surface.target.as_mut() else {
                self.dirty_control_centre = false;
                return;
            };
            if tile_list_scene.rects.is_empty() && tile_list_scene.texts.is_empty() {
                self.renderer
                    .render_layers(target, &[&scene, &bubble_scene])
            } else {
                self.renderer
                    .render_layers(target, &[&scene, &bubble_scene, &tile_list_scene])
            }
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_control_centre = entering || closing || !anim_settled;
                self.control_centre_error = None;
                if let Some(surface) = self.control_centre.as_mut() {
                    if !surface.presented_logged {
                        surface.presented_logged = true;
                        surface.shown_at = Instant::now();
                        atomical::log_prod!("Bwliss: control centre presented");
                    }
                }
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.control_centre_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: control centre render failed: {message}");
                    self.control_centre_error = Some(message);
                }
                self.dirty_control_centre = false;
            }
        }
    }

    pub(super) fn set_control_centre_scale(&mut self, scale: f64) {
        if let Some(surface) = self.control_centre.as_mut() {
            let (w, h) = (surface.logical_w, surface.logical_h);
            if (surface.scale - scale).abs() < f64::EPSILON
                && viewport_current_maps(
                    &self.surface_viewports,
                    &self.viewport_applied,
                    surface.layer.wl_surface(),
                    w,
                    h,
                )
            {
                return;
            }
            surface.scale = scale;
            apply_buffer_scale_maps(
                &self.surface_viewports,
                &mut self.viewport_applied,
                surface.layer.wl_surface(),
                w,
                h,
                scale,
            );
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

    pub(super) fn run_control_centre_command(
        &mut self,
        command: ControlCentreCommand,
        now: Instant,
    ) {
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
        let mut refresh_status = false;
        let is_model_only = matches!(
            command,
            ControlCentreCommand::SetNightLightSchedule(_) | ControlCentreCommand::SetAirplane(_)
        );
        if let Some(surface) = self.control_centre.as_mut() {
            match &command {
                ControlCentreCommand::WifiRadio(enabled) => {
                    surface.wifi_override = Some((*enabled, now));
                    surface.next_query_at = now + Duration::from_millis(350);
                    failure_slot = Some("wifi");
                    refresh_status = true;
                }
                ControlCentreCommand::BluetoothPowered(enabled) => {
                    surface.bluetooth_override = Some((*enabled, now));
                    surface.next_query_at = now + Duration::from_millis(350);
                    failure_slot = Some("bluetooth");
                    refresh_status = true;
                }
                ControlCentreCommand::SetAirplane(enabled) => {
                    let radios_on = !*enabled;
                    surface.wifi_override = Some((radios_on, now));
                    surface.bluetooth_override = Some((radios_on, now));
                    let _ = status::send_radio_command(status::RadioCommand::Wifi(radios_on));
                    let _ = status::send_radio_command(status::RadioCommand::Bluetooth(radios_on));
                    refresh_status = true;
                }
                ControlCentreCommand::WifiScan => {
                    surface.state.wifi_scanning = true;
                    surface.next_query_at = now + Duration::from_millis(800);
                    surface.last_query = Some(ControlCentreQuery::WifiKnown);
                    failure_slot = Some("wifi");
                    refresh_status = true;
                }
                ControlCentreCommand::WifiConnect { .. }
                | ControlCentreCommand::WifiDisconnect { .. }
                | ControlCentreCommand::WifiForget { .. } => {
                    surface.next_query_at = now + Duration::from_millis(900);
                    surface.last_query = Some(ControlCentreQuery::WifiKnown);
                    failure_slot = Some("wifi");
                    refresh_status = true;
                }
                ControlCentreCommand::WifiSetAutoconnect { .. } => {
                    failure_slot = Some("wifi");
                    refresh_status = true;
                }
                ControlCentreCommand::BluetoothScan(active) => {
                    surface.state.bluetooth_discovering = *active;
                    surface.next_query_at = now
                        + if *active {
                            Duration::from_millis(400)
                        } else {
                            Duration::from_millis(100)
                        };
                    surface.last_query = Some(ControlCentreQuery::BluetoothPaired);
                    failure_slot = Some("bluetooth");
                    refresh_status = true;
                }
                ControlCentreCommand::BluetoothPair { .. }
                | ControlCentreCommand::BluetoothConnect { .. }
                | ControlCentreCommand::BluetoothDisconnect { .. } => {
                    surface.bluetooth_action_at = Some(now);
                    surface.next_query_at = now + Duration::from_millis(700);
                    surface.last_query = Some(ControlCentreQuery::BluetoothDevices);
                    failure_slot = Some("bluetooth");
                    refresh_status = true;
                }
                ControlCentreCommand::BluetoothForget { .. } => {
                    surface.bluetooth_action_at = Some(now);
                    surface.next_query_at = now + Duration::from_millis(700);
                    surface.last_query = Some(ControlCentreQuery::BluetoothPaired);
                    failure_slot = Some("bluetooth");
                    refresh_status = true;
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
                ControlCentreCommand::VolumeMute { target, muted } => match target {
                    AudioVolumeTarget::MasterSink => {
                        let percent = surface.state.volume_percent.min(100);
                        surface.volume_override = Some(TimedAudioOverride {
                            percent,
                            muted: *muted,
                            at: now,
                        });
                        osd = Some((OsdKind::Volume, percent, *muted));
                        let mute_arg = if *muted { "1" } else { "0" };
                        atomical::io_pool().submit(move || {
                            let _ = std::process::Command::new("pactl")
                                .args(["set-sink-mute", "easyeffects_sink", mute_arg])
                                .stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status();
                        });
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
                },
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
        if let ControlCentreCommand::SetBrightness(percent) = &command {
            self.osd_tracker.suppress_brightness(*percent);
        }
        if close_after {
            self.close_control_centre();
        }
        let ok = spawn_control_centre_command(&command);
        if !ok && !is_model_only {
            atomical::log_error!(
                "Bwliss: control centre: {} failed to start",
                describe_command(&command)
            );
            if let Some(surface) = self.control_centre.as_mut() {
                match failure_slot {
                    Some("wifi") => {
                        surface.wifi_override = None;
                        surface.state.wifi_error =
                            Some(format!("Could not run {}", describe_command(&command)));
                    }
                    Some("bluetooth") => {
                        surface.bluetooth_override = None;
                        surface.bluetooth_action_at = None;
                        surface.state.bluetooth_error =
                            Some(format!("Could not run {}", describe_command(&command)));
                    }
                    Some("audio") => {
                        surface.state.audio_error =
                            Some(format!("Could not run {}", describe_command(&command)));
                    }
                    Some("power") => {
                        surface.state.power_error =
                            Some(format!("Could not run {}", describe_command(&command)));
                    }
                    _ => {}
                }
            }
        }
        if refresh_status {
            self.status_service.refresh_system();
        }
        if ok {
            if let Some((kind, percent, muted)) = osd {
                if matches!(command, ControlCentreCommand::VolumeSet { .. }) {
                    // The active control already displays its value.
                    self.osd_tracker.record_audio(kind, percent, muted);
                } else {
                    self.show_audio_osd(kind, percent, muted);
                }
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
                            serde_json::Value::String(
                                if value { "dark" } else { "light" }.to_owned(),
                            ),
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
                    self.clock_state
                        .set_tab(ClockTab::Timer, self.motion.reduced);
                    self.open_clock_dialog();
                    return;
                }
                Some("stopwatch") => {
                    self.close_control_centre();
                    self.clock_state
                        .set_tab(ClockTab::Stopwatch, self.motion.reduced);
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
                    if !self.send_shm_command(atomical::ShmCommand::switch_kb_layout()) {
                        atomical::io_pool().submit(|| {
                            let _ = switch_keyboard_layout();
                        });
                    }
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
            atomical::log_error!("Bwliss: could not dispatch Control Centre media action");
        }
        if *target == ControlCentreTarget::OpenSettings {
            self.close_control_centre();
            self.open_settings(Some("monitors"));
            return;
        }
        if *target == ControlCentreTarget::Main(ControlCentreHit::Quick(QuickAction::Configure)) {
            self.close_control_centre();
            self.open_settings(None);
            return;
        }
        let mut dnd_update: Option<bool> = None;
        if let Some(surface) = self.control_centre.as_mut() {
            let view_changed = surface.state.view != before_view;
            if view_changed {
                crate::control_centre::cancel_control_centre_queries();
                reset_view_queries(surface, now);
            }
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
            if view_changed {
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

    pub(super) fn activate_control_centre_target(
        &mut self,
        target: ControlCentreTarget,
        now: Instant,
    ) {
        let Some(surface) = self.control_centre.as_ref() else {
            return;
        };
        let before_view = surface.state.view;
        // Stored rows are a minimum. Resize from the visible height, so
        // content-sized blocks respond on the first press.
        let mut target = target;
        if let ControlCentreTarget::Studio(StudioAction::ResizeBlock { index, dh, .. }) =
            &mut target
        {
            if *dh != 0 {
                if let (Some(kind), Some(studio)) = (
                    surface.state.panel.blocks.get(*index),
                    control_centre_layout(&surface.state, &self.look)
                        .subview
                        .studio,
                ) {
                    let h = surface.state.panel.spot(*kind).h;
                    let rows = studio.height_rows(*index, &self.look);
                    *dh = if *dh > 0 {
                        rows.saturating_sub(h) as i8 + 1
                    } else if h < rows {
                        0
                    } else {
                        -1
                    };
                }
            }
        }
        if let ControlCentreTarget::Studio(StudioAction::ToggleHeaderButton(action)) = target {
            let token = action.token();
            let cur = configure_system::prefs_schema::header_button_enabled(
                &self.look.system_header_buttons,
                token,
            );
            let updated = configure_system::prefs_schema::toggle_header_button(
                &self.look.system_header_buttons,
                token,
                !cur,
            );
            self.save_look_preference(
                "systemHeaderButtons",
                serde_json::Value::String(updated.clone()),
            );
            if let Some(surface) = self.control_centre.as_mut() {
                surface.state.system_header_buttons = updated;
            }
            self.dirty_control_centre = true;
            return;
        }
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
                && now.saturating_duration_since(surface.drag_sent_at) >= OSD_DRAG_SEND_INTERVAL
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

    fn password_field_metrics(&self, layout: &ControlCentreLayout) -> Option<(f32, f32, f32, f32)> {
        let password = layout.subview.password?;
        let text_x = password.input.x + self.look.dp(10.0);
        let max_w = (password.input.w - self.look.dp(20.0)).max(20.0);
        let size = self.look.fs(11.5).max(9.5);
        Some((password.input.x, text_x, max_w, size))
    }

    fn control_centre_password_press(
        &mut self,
        layout: &ControlCentreLayout,
        x: f32,
        now: Instant,
    ) {
        let Some((_, text_x, max_w, size)) = self.password_field_metrics(layout) else {
            return;
        };
        let Some(mut edit) = self
            .control_centre
            .as_ref()
            .and_then(|surface| surface.state.password_edit())
        else {
            return;
        };
        let click_x = (x - text_x).clamp(0.0, max_w);
        let index = edit.place_cursor_at_x(click_x, false, |text| {
            crate::render::paint::full_text_width(text, size, 0.0)
        });
        let double = self
            .control_centre
            .as_ref()
            .and_then(|surface| surface.last_password_click)
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(400));
        if double {
            edit.select_word_at(index);
        }
        if let Some(surface) = self.control_centre.as_mut() {
            surface.state.store_password_edit(edit);
            surface.state.focus = Some(ControlCentreTarget::WifiPasswordField);
            surface.state.pressed_target = None;
            surface.password_text_drag = true;
            surface.last_password_click = if double { None } else { Some(now) };
            surface.caret_blink_at = now;
            surface.caret_visible = true;
        }
        self.dirty_control_centre = true;
    }

    fn control_centre_password_drag(&mut self, layout: &ControlCentreLayout, x: f32, now: Instant) {
        let Some((_, text_x, max_w, size)) = self.password_field_metrics(layout) else {
            return;
        };
        let Some(mut edit) = self
            .control_centre
            .as_ref()
            .and_then(|surface| surface.state.password_edit())
        else {
            return;
        };
        let click_x = (x - text_x).clamp(0.0, max_w);
        edit.place_cursor_at_x(click_x, true, |text| {
            crate::render::paint::full_text_width(text, size, 0.0)
        });
        if let Some(surface) = self.control_centre.as_mut() {
            surface.state.store_password_edit(edit);
            surface.caret_blink_at = now;
            surface.caret_visible = true;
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
        if model.studio_drag.is_some() {
            if event.keysym == Keysym::Escape {
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.state.finish_studio_drag(true);
                    self.dirty_control_centre = true;
                }
            }
            return;
        }
        if layout.max_scroll > 0.0
            && model.studio_tile_editor.is_none()
            && model.wifi_password.is_none()
        {
            let delta = match event.keysym {
                Keysym::Page_Down => 0.8 * layout.panel.h,
                Keysym::Page_Up => -0.8 * layout.panel.h,
                _ => 0.0,
            };
            if delta != 0.0 {
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.state.scroll =
                        (model.scroll.min(layout.max_scroll) + delta).clamp(0.0, layout.max_scroll);
                    self.dirty_control_centre = true;
                }
                return;
            }
        }
        let editing_tile =
            model.view == ControlCentreView::Studio && model.studio_tile_editor.is_some();
        if editing_tile {
            match event.keysym {
                Keysym::Escape => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.studio_tile_editor = None;
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.studio_tile_editor = None;
                        surface.state.save_studio_panel("Saved tile");
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                Keysym::Tab => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        if let Some(cur) =
                            surface.state.studio_tile_editor.as_ref().map(|e| e.field)
                        {
                            let next = cur.next();
                            let _ = surface.state.activate_target(ControlCentreTarget::Studio(
                                StudioAction::FocusCustomTileField(next),
                            ));
                            surface.caret_blink_at = now;
                            surface.caret_visible = true;
                        }
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                _ => {
                    if let Some(mut edit) = self
                        .control_centre
                        .as_ref()
                        .and_then(|s| s.state.custom_tile_text_edit())
                    {
                        if let Some(outcome) =
                            self.apply_text_input_event(&mut edit, event, Some(256))
                        {
                            if let Some(surface) = self.control_centre.as_mut() {
                                let changed = surface.state.store_custom_tile_text_edit(edit);
                                if outcome.handled {
                                    surface.caret_blink_at = Instant::now();
                                    surface.caret_visible = true;
                                }
                                if changed || outcome.handled {
                                    self.dirty_control_centre = true;
                                }
                                if outcome.handled {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
        if model.view == ControlCentreView::Studio {
            let ctrl = self.ctrl_pressed;
            let shift = self.shift_pressed;
            if event.keysym == Keysym::Escape
                && (model.studio_library || model.studio_properties.is_some())
            {
                self.activate_control_centre_target(
                    ControlCentreTarget::Studio(StudioAction::CloseTools),
                    now,
                );
                return;
            }
            if event.keysym == Keysym::Menu || (shift && event.keysym == Keysym::F10) {
                if let (Some(surface), Some(studio)) =
                    (self.control_centre.as_mut(), layout.subview.studio.as_ref())
                {
                    let index = match model.focus {
                        Some(ControlCentreTarget::Studio(StudioAction::SelectBlock(index))) => {
                            Some(index)
                        }
                        _ => model.studio_selected,
                    };
                    if let Some((index, cell)) =
                        studio.grid_cells.iter().find(|(i, _)| Some(*i) == index)
                    {
                        surface
                            .state
                            .open_studio_properties(studio, *index, cell.cx(), cell.cy());
                        self.dirty_control_centre = true;
                    }
                }
                return;
            }
            if ctrl && matches!(event.keysym, Keysym::z | Keysym::Z) {
                let action = if shift {
                    StudioAction::Redo
                } else {
                    StudioAction::Undo
                };
                self.activate_control_centre_target(ControlCentreTarget::Studio(action), now);
                return;
            }
            if ctrl && matches!(event.keysym, Keysym::y | Keysym::Y) {
                self.activate_control_centre_target(
                    ControlCentreTarget::Studio(StudioAction::Redo),
                    now,
                );
                return;
            }
            if let Some(sel) = model.studio_selected {
                let studio_action = match event.keysym {
                    Keysym::Left if shift => Some(StudioAction::ResizeBlock {
                        index: sel,
                        dw: -1,
                        dh: 0,
                    }),
                    Keysym::Right if shift => Some(StudioAction::ResizeBlock {
                        index: sel,
                        dw: 1,
                        dh: 0,
                    }),
                    Keysym::Up if shift => Some(StudioAction::ResizeBlock {
                        index: sel,
                        dw: 0,
                        dh: -1,
                    }),
                    Keysym::Down if shift => Some(StudioAction::ResizeBlock {
                        index: sel,
                        dw: 0,
                        dh: 1,
                    }),
                    Keysym::Left => Some(StudioAction::NudgeBlock {
                        index: sel,
                        dx: -1,
                        dy: 0,
                    }),
                    Keysym::Right => Some(StudioAction::NudgeBlock {
                        index: sel,
                        dx: 1,
                        dy: 0,
                    }),
                    Keysym::Up => Some(StudioAction::MoveBlockUp(sel)),
                    Keysym::Down => Some(StudioAction::MoveBlockDown(sel)),
                    Keysym::Delete | Keysym::BackSpace => Some(StudioAction::RemoveBlock(sel)),
                    _ => None,
                };
                if let Some(action) = studio_action {
                    self.activate_control_centre_target(ControlCentreTarget::Studio(action), now);
                    return;
                }
            }
        }
        let editing_password = model.view == ControlCentreView::Wifi
            && model.wifi_password.is_some()
            && model.focus == Some(ControlCentreTarget::WifiPasswordField);
        if editing_password {
            match event.keysym {
                Keysym::Escape => {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.wifi_password = None;
                        surface.state.focus = None;
                        surface.password_text_drag = false;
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
                    let Some(mut edit) = self
                        .control_centre
                        .as_ref()
                        .and_then(|surface| surface.state.password_edit())
                    else {
                        return;
                    };
                    if let Some(outcome) = self.apply_text_input_event(&mut edit, event, Some(128))
                    {
                        if let Some(surface) = self.control_centre.as_mut() {
                            let changed = surface.state.store_password_edit(edit);
                            if outcome.handled {
                                surface.caret_blink_at = Instant::now();
                                surface.caret_visible = true;
                            }
                            if changed || outcome.handled {
                                self.dirty_control_centre = true;
                            }
                            if outcome.handled {
                                return;
                            }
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
                    crate::control_centre::cancel_control_centre_queries();
                    reset_view_queries(surface, now);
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
        // Ignore input during the entry morph, like the notification
        // surface's `input_settled` gate: hit targets are still
        // clipped to the morphing pill, not at settled coordinates.
        if !surface.presented_logged
            || surface
                .anim
                .as_ref()
                .is_some_and(|a| a.view_progress() < 0.999 && a.view_eased() < 0.98)
            || !panel_pointer_settled(
                surface.shown_at,
                surface.closing_at,
                Instant::now(),
                &self.look,
                self.motion.reduced,
            )
        {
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
                if self
                    .control_centre
                    .as_ref()
                    .is_some_and(|surface| surface.password_text_drag)
                {
                    self.control_centre_password_drag(&layout, x, now);
                    self.set_control_centre_hover(Some(ControlCentreTarget::WifiPasswordField));
                    return;
                }
                let media_scrubbing = self
                    .control_centre
                    .as_ref()
                    .and_then(|s| s.anim.as_ref())
                    .is_some_and(|a| a.media_scrub.is_some());
                if media_scrubbing {
                    let frac = crate::render::slider::fraction_at(
                        layout.active_media().progress,
                        self.look.dp(4.0),
                        x,
                    );
                    if let Some(surface) = self.control_centre.as_mut() {
                        if let Some(anim) = surface.anim.as_mut() {
                            anim.media_scrub = Some(frac);
                        }
                    }
                    self.set_control_centre_hover(Some(ControlCentreTarget::Main(
                        ControlCentreHit::MediaSeek,
                    )));
                    self.dirty_control_centre = true;
                    return;
                }
                if let Some(surface) = self.control_centre.as_mut() {
                    if surface.tile_scrollbar_drag {
                        if let Some(ctx) = layout.subview.studio.as_ref().and_then(|s| s.context.as_ref()) {
                            if let Some(metrics) = ctx.tile_scrollbar {
                                let travel = (metrics.track.h - metrics.thumb.h).max(1.0);
                                let frac = ((y - metrics.track.y - metrics.thumb.h * 0.5) / travel)
                                    .clamp(0.0, 1.0);
                                let pos = frac * ctx.tile_max_scroll;
                                surface.state.studio_tile_scroll_target = pos;
                                surface.state.studio_tile_scroll_px = pos;
                                self.dirty_control_centre = true;
                            }
                        }
                        return;
                    }
                    let over_sb = layout
                        .subview
                        .studio
                        .as_ref()
                        .and_then(|s| s.context.as_ref())
                        .and_then(|c| c.tile_scrollbar)
                        .is_some_and(|m| m.track.contains(x, y));
                    if surface.state.studio_scrollbar_hover != over_sb {
                        surface.state.studio_scrollbar_hover = over_sb;
                        self.dirty_control_centre = true;
                    }
                }
                if model.studio_drag.is_some() {
                    if let (Some(surface), Some(studio)) =
                        (self.control_centre.as_mut(), layout.subview.studio.as_ref())
                    {
                        surface.state.update_studio_drag(studio, x, y, &self.look);
                        self.dirty_control_centre = true;
                    }
                    return;
                }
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
                if let Some(surface) = self.control_centre.as_mut() {
                    surface.password_text_drag = false;
                    surface.tile_scrollbar_drag = false;
                    surface.state.studio_scrollbar_hover = false;
                    surface.state.studio_scrollbar_press = false;
                    if surface.state.finish_studio_drag(true) {
                        self.dirty_control_centre = true;
                    }
                }
                let media_scrub_finish = self
                    .control_centre
                    .as_mut()
                    .and_then(|s| s.anim.as_mut())
                    .and_then(|a| a.media_scrub.take());
                if let Some(frac) = media_scrub_finish {
                    if let Some(length) = self
                        .status
                        .media
                        .as_ref()
                        .and_then(|m| m.length_ms)
                        .filter(|l| *l > 0)
                    {
                        let target_ms =
                            (frac.clamp(0.0, 1.0) as f64 * length as f64).round() as u64;
                        self.status_service.seek(target_ms as f64 / 1000.0);
                    }
                    self.dirty_control_centre = true;
                }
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
            PointerEventKind::Release { button, .. }
                if *button == BTN_RIGHT
                    && model.view == ControlCentreView::Studio
                    && model.studio_drag.is_none() =>
            {
                if let (Some(surface), Some(studio)) =
                    (self.control_centre.as_mut(), layout.subview.studio.as_ref())
                {
                    if studio
                        .context
                        .as_ref()
                        .is_some_and(|ctx| ctx.panel.contains(x, y))
                    {
                        return;
                    }
                    if layout.panel.contains(x, y) {
                        if let Some((index, _)) = studio
                            .grid_cells
                            .iter()
                            .find(|(_, cell)| cell.contains(x, y))
                        {
                            surface.state.open_studio_properties(studio, *index, x, y);
                        } else {
                            surface.state.close_studio_tools();
                        }
                    } else {
                        surface.state.close_studio_tools();
                    }
                    self.dirty_control_centre = true;
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(ctx) = layout
                    .subview
                    .studio
                    .as_ref()
                    .and_then(|s| s.context.as_ref())
                {
                    if let Some(metrics) = ctx.tile_scrollbar {
                        if metrics.track.contains(x, y) {
                            let travel = (metrics.track.h - metrics.thumb.h).max(1.0);
                            let frac = ((y - metrics.track.y - metrics.thumb.h * 0.5) / travel)
                                .clamp(0.0, 1.0);
                            let pos = frac * ctx.tile_max_scroll;
                            if let Some(surface) = self.control_centre.as_mut() {
                                surface.tile_scrollbar_drag = true;
                                surface.state.studio_scrollbar_press = true;
                                surface.state.studio_tile_scroll_target = pos;
                                surface.state.studio_tile_scroll_px = pos;
                            }
                            self.dirty_control_centre = true;
                            return;
                        }
                    }
                }
                if layout
                    .subview
                    .studio
                    .as_ref()
                    .and_then(|s| s.context.as_ref())
                    .is_some_and(|ctx| !ctx.panel.contains(x, y))
                    && !matches!(
                        target,
                        ControlCentreTarget::Back
                            | ControlCentreTarget::Studio(StudioAction::ToggleLibrary)
                    )
                {
                    self.activate_control_centre_target(
                        ControlCentreTarget::Studio(StudioAction::CloseTools),
                        now,
                    );
                    return;
                }
                if let (
                    Some(studio),
                    ControlCentreTarget::Studio(StudioAction::SelectBlock(index)),
                ) = (layout.subview.studio.as_ref(), &target)
                {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface
                            .state
                            .start_studio_drag(studio, *index, x, y, &self.look);
                    }
                    self.dirty_control_centre = true;
                    return;
                }
                if target == ControlCentreTarget::WifiPasswordField {
                    self.control_centre_password_press(&layout, x, now);
                    self.set_control_centre_hover(Some(target));
                    return;
                }
                if let ControlCentreTarget::Slider(slider) = target.clone() {
                    self.set_control_centre_hover(Some(target.clone()));
                    self.set_control_centre_pressed(Some(target));
                    self.control_centre_drag_start(slider, x, y, &layout, now);
                    return;
                }
                if target == ControlCentreTarget::Main(ControlCentreHit::MediaSeek) {
                    let frac = crate::render::slider::fraction_at(
                        layout.active_media().progress,
                        self.look.dp(4.0),
                        x,
                    );
                    if let Some(surface) = self.control_centre.as_mut() {
                        let anim = surface
                            .anim
                            .get_or_insert_with(|| ControlCentreAnim::snap(&model));
                        anim.media_scrub = Some(frac);
                    }
                    self.set_control_centre_hover(Some(target.clone()));
                    self.set_control_centre_pressed(Some(target));
                    self.dirty_control_centre = true;
                    return;
                }
                if !self.motion.reduced {
                    // Baked ripple: record (target, candidate index, local
                    // press point) on the anim; paint re-resolves the
                    // parent rect every frame and draws the wave inside it.
                    let candidates = ripple_rect_candidates(&model, &layout, &target, &self.look);
                    if let Some(index) = candidates.iter().position(|(rect, _)| rect.contains(x, y))
                    {
                        let rect = candidates[index].0;
                        if let Some(surface) = self.control_centre.as_mut() {
                            let anim = surface
                                .anim
                                .get_or_insert_with(|| ControlCentreAnim::snap(&model));
                            anim.start_ripple(
                                target.clone(),
                                index,
                                (x - rect.x, y - rect.y),
                                &self.look,
                            );
                            self.dirty_control_centre = true;
                        }
                    }
                }
                self.set_control_centre_hover(target.is_control().then_some(target.clone()));
                self.set_control_centre_pressed(
                    (target != ControlCentreTarget::Panel).then_some(target),
                );
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if let Some(surface) = self.control_centre.as_mut() {
                    if surface.tile_scrollbar_drag {
                        surface.tile_scrollbar_drag = false;
                        surface.state.studio_scrollbar_press = false;
                        self.dirty_control_centre = true;
                        return;
                    }
                    if surface.state.studio_drag.is_some() {
                        let was_activated = surface
                            .state
                            .studio_drag
                            .as_ref()
                            .is_some_and(|d| d.activated);
                        let drag_index = surface.state.studio_drag.as_ref().map(|d| d.index);
                        if let Some(studio) = layout.subview.studio.as_ref() {
                            surface.state.update_studio_drag(studio, x, y, &self.look);
                        }
                        surface.state.finish_studio_drag(false);
                        // Plain click on a custom tile directly inside edit mode opens its editor immediately.
                        if !was_activated {
                            if let (Some(studio), Some(idx)) =
                                (layout.subview.studio.as_ref(), drag_index)
                            {
                                let custom_tile_hit = studio
                                    .preview
                                    .custom
                                    .as_ref()
                                    .and_then(|c| {
                                        let kind = surface.state.panel.blocks.get(idx).copied()?;
                                        c.blocks.iter().find(|b| b.kind == kind)
                                    })
                                    .and_then(|block| {
                                        block
                                            .big_tiles
                                            .iter()
                                            .find(|(_, t)| t.rect.contains(x, y))
                                            .map(|(t, _)| t.tile_index)
                                            .or_else(|| {
                                                block
                                                    .small_tiles
                                                    .iter()
                                                    .find(|(_, t)| t.cell.contains(x, y))
                                                    .map(|(t, _)| t.tile_index)
                                            })
                                    })
                                    .filter(|&ti| {
                                        surface
                                            .state
                                            .panel
                                            .tiles
                                            .get(ti)
                                            .is_some_and(|t| t.custom)
                                    });
                                if let Some(ti) = custom_tile_hit {
                                    let _ = surface.state.activate_target(
                                        ControlCentreTarget::Studio(StudioAction::EditCustomTile(
                                            ti,
                                        )),
                                    );
                                }
                            }
                        }
                        self.set_control_centre_hover(None);
                        self.set_control_centre_pressed(None);
                        self.dirty_control_centre = true;
                        return;
                    }
                }
                if self
                    .control_centre
                    .as_ref()
                    .is_some_and(|surface| surface.password_text_drag)
                {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.password_text_drag = false;
                    }
                    self.set_control_centre_pressed(None);
                    self.set_control_centre_hover(Some(ControlCentreTarget::WifiPasswordField));
                    return;
                }
                let media_scrub_finish = self
                    .control_centre
                    .as_mut()
                    .and_then(|s| s.anim.as_mut())
                    .and_then(|a| a.media_scrub.take());
                if media_scrub_finish.is_some() {
                    let frac = crate::render::slider::fraction_at(
                        layout.active_media().progress,
                        self.look.dp(4.0),
                        x,
                    );
                    if let Some(length) = self
                        .status
                        .media
                        .as_ref()
                        .and_then(|m| m.length_ms)
                        .filter(|l| *l > 0)
                    {
                        let target_ms =
                            (frac.clamp(0.0, 1.0) as f64 * length as f64).round() as u64;
                        self.status_service.seek(target_ms as f64 / 1000.0);
                    }
                    self.set_control_centre_pressed(None);
                    self.set_control_centre_hover(Some(ControlCentreTarget::Main(
                        ControlCentreHit::MediaSeek,
                    )));
                    self.dirty_control_centre = true;
                    return;
                }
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
                let notches = glint::scroll::axis_notches(
                    vertical.absolute,
                    vertical.discrete,
                    vertical.value120,
                );
                if model.studio_drag.as_ref().is_some_and(|drag| drag.resizing)
                    || model.dragging_ext.is_some()
                    || model.dragging.is_some()
                {
                    return;
                }
                let in_popup = layout
                    .subview
                    .studio
                    .as_ref()
                    .and_then(|s| s.context.as_ref())
                    .filter(|ctx| ctx.panel.contains(x, y));
                let in_tiles = in_popup.is_some_and(|ctx| {
                    ctx.tile_max_scroll > 0.5 && ctx.tile_viewport.contains(x, y)
                });
                if in_popup.is_some() && !in_tiles {
                    return;
                }
                if in_tiles {
                    if let Some(ctx) = in_popup {
                        let step = if vertical.absolute.abs() > 0.0 {
                            vertical.absolute as f32 * 1.6
                        } else {
                            glint::scroll::scroll_px(notches, ctx.tile_viewport.h * 0.65)
                        };
                        if let Some(surface) = self.control_centre.as_mut() {
                            surface.state.studio_tile_scroll_target = (surface
                                .state
                                .studio_tile_scroll_target
                                + step)
                                .clamp(0.0, ctx.tile_max_scroll);
                            self.dirty_control_centre = true;
                        }
                    }
                    return;
                }
                if layout.max_scroll > 0.0
                    && layout.panel.contains(x, y)
                    && !matches!(target, ControlCentreTarget::Slider(_))
                    && !in_tiles
                {
                    if let Some(surface) = self.control_centre.as_mut() {
                        surface.state.scroll = (model.scroll.min(layout.max_scroll)
                            + glint::scroll::scroll_px(notches, layout.panel.h))
                        .clamp(0.0, layout.max_scroll);
                        surface.state.hover_target = None;
                        if surface.state.studio_drag.is_some() {
                            let scrolled = control_centre_layout(&surface.state, &self.look);
                            if let Some(studio) = scrolled.subview.studio.as_ref() {
                                surface.state.update_studio_drag(studio, x, y, &self.look);
                            }
                        }
                        self.dirty_control_centre = true;
                    }
                    return;
                }
                if self
                    .step_wheel_at
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(350))
                {
                    self.step_wheel_accum = 0.0;
                }
                self.step_wheel_at = Some(now);
                let (steps, remainder) =
                    glint::scroll::accumulate_steps(self.step_wheel_accum, notches);
                self.step_wheel_accum = remainder;
                if steps == 0 {
                    return;
                }
                if in_tiles {
                    let delta = steps.clamp(-5, 5) as i8;
                    self.activate_control_centre_target(
                        ControlCentreTarget::Studio(StudioAction::ScrollTiles(delta)),
                        now,
                    );
                    return;
                }
                if let ControlCentreTarget::Slider(slider) = target {
                    let command = self.control_centre.as_mut().and_then(|surface| {
                        let current = surface.state.slider_value(slider)?;
                        let next = (i32::from(current) - steps * 5).clamp(0, 100) as u8;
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
