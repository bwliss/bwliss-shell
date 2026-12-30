// SPDX-License-Identifier: MPL-2.0
//! Screen tint surface, monitor controls and the Displays page's live values.

use super::*;
use bwliss_shell::display::{self, MonitorControl, Monitors};
use bwliss_shell::shell_prefs::{
    HAS_BRIGHTNESS_KEY, HAS_CONTRAST_KEY, MONITOR_BRIGHTNESS_KEY, MONITOR_BUSY_KEY,
    MONITOR_CONTRAST_KEY,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use std::sync::mpsc::{Receiver, Sender};
use wayland_client::protocol::wl_shm;

/// KitWM's config turns blur off for overlays whose name contains
/// `bwliss-loading`. A tint blurring the whole screen would be unusable.
const TINT_NAMESPACE: &str = "bwliss-loading-tint";
const SCHEDULE_CHECK: Duration = Duration::from_secs(5);
const MONITOR_REFRESH: Duration = Duration::from_secs(30);

struct TintSurface {
    layer: LayerSurface,
    viewport: WpViewport,
    pool: SlotPool,
    size: Option<(u32, u32)>,
}

enum MonitorRequest {
    Detect,
    Set(MonitorControl, u8),
}

#[derive(Default)]
pub(super) struct DisplayRuntime {
    tint: Option<TintSurface>,
    tint_color: [u8; 4],
    checked_at: Option<Instant>,
    monitors: Monitors,
    detecting: bool,
    detected_at: Option<Instant>,
    requests: Option<Sender<MonitorRequest>>,
    found: Option<Receiver<Monitors>>,
}

/// Talks to the monitors, which answer slowly. Levels that were replaced while
/// an earlier one was being sent are skipped.
fn monitor_worker(requests: Receiver<MonitorRequest>, found: Sender<Monitors>) {
    let mut monitors = Monitors::default();
    while let Ok(first) = requests.recv() {
        let mut detect = false;
        let mut levels: Vec<(MonitorControl, u8)> = Vec::new();
        for request in std::iter::once(first).chain(requests.try_iter()) {
            match request {
                MonitorRequest::Detect => detect = true,
                MonitorRequest::Set(control, percent) => {
                    levels.retain(|(other, _)| *other != control);
                    levels.push((control, percent));
                }
            }
        }
        for (control, percent) in levels {
            monitors.note(control, percent);
            if let Err(err) = monitors.set(control, percent) {
                atomical::log_error!("Bwliss: monitor: {err}");
            }
        }
        if detect {
            monitors = Monitors::detect();
            if found.send(monitors.clone()).is_err() {
                return;
            }
        }
    }
}

impl App {
    /// Applies the current night light, calm mode and dimming settings.
    pub(super) fn sync_screen_tint(&mut self) {
        if !part::owns(Part::Overlays) {
            self.display.checked_at = Some(Instant::now());
            return;
        }
        self.display.checked_at = Some(Instant::now());
        let now = bwliss_core::datetime::now_local().minutes_of_day() as u16;
        let sun = self
            .weather
            .as_ref()
            .and_then(|weather| Some((weather.sunrise_minute?, weather.sunset_minute?)));
        let night = display::night_light_active(&self.prefs.extra, now, sun);
        let color = display::screen_tint(&self.prefs.extra, night);
        if color == self.display.tint_color {
            return;
        }
        self.display.tint_color = color;
        if color == [0; 4] {
            if let Some(tint) = self.display.tint.take() {
                tint.viewport.destroy();
            }
        } else if self.display.tint.is_some() {
            self.draw_screen_tint();
        } else if let Err(err) = self.create_screen_tint() {
            atomical::log_error!("Bwliss: could not tint the screen: {err}");
        }
    }

    fn create_screen_tint(&mut self) -> Result<(), String> {
        let viewporter = self
            .viewporter
            .as_ref()
            .ok_or("the compositor has no viewporter")?;
        let pool = SlotPool::new(4, &self.shm).map_err(|err| err.to_string())?;
        let no_input = Region::new(&self.compositor_state).map_err(|err| err.to_string())?;
        let surface = self.compositor_state.create_surface(&self.qh);
        let viewport = viewporter.get_viewport(&surface, &self.qh, ());
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Overlay,
            Some(TINT_NAMESPACE),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer
            .wl_surface()
            .set_input_region(Some(no_input.wl_region()));
        layer.commit();
        self.display.tint = Some(TintSurface {
            layer,
            viewport,
            pool,
            size: None,
        });
        Ok(())
    }

    /// Fills the screen with one stretched pixel.
    fn draw_screen_tint(&mut self) {
        let [red, green, blue, alpha] = self.display.tint_color;
        let Some(tint) = self.display.tint.as_mut() else {
            return;
        };
        let Some((width, height)) = tint.size else {
            return;
        };
        let buffer = tint.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888);
        let (buffer, pixel) = match buffer {
            Ok(buffer) => buffer,
            Err(err) => {
                atomical::log_error!("Bwliss: screen tint buffer: {err}");
                return;
            }
        };
        pixel[..4].copy_from_slice(&[blue, green, red, alpha]);
        tint.viewport.set_destination(width as i32, height as i32);
        let surface = tint.layer.wl_surface();
        if let Err(err) = buffer.attach_to(surface) {
            atomical::log_error!("Bwliss: screen tint buffer: {err}");
            return;
        }
        surface.damage_buffer(0, 0, 1, 1);
        surface.commit();
    }

    /// Handles a configure for the tint. Returns whether it was the tint's.
    pub(super) fn screen_tint_configured(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        let Some(tint) = self
            .display
            .tint
            .as_mut()
            .filter(|tint| tint.layer.wl_surface() == layer.wl_surface())
        else {
            return false;
        };
        if size.0 > 0 && size.1 > 0 {
            tint.size = Some(size);
            self.draw_screen_tint();
        }
        true
    }

    /// Returns whether the closed layer was the tint. It comes back on the next
    /// check if it is still wanted.
    pub(super) fn screen_tint_closed(&mut self, layer: &LayerSurface) -> bool {
        let ours = self
            .display
            .tint
            .as_ref()
            .is_some_and(|tint| tint.layer.wl_surface() == layer.wl_surface());
        if ours {
            if let Some(tint) = self.display.tint.take() {
                tint.viewport.destroy();
            }
            self.display.tint_color = [0; 4];
        }
        ours
    }

    pub(super) fn poll_display(&mut self) {
        if self
            .display
            .checked_at
            .is_none_or(|at| at.elapsed() >= SCHEDULE_CHECK)
        {
            self.sync_screen_tint();
        }
        let found = self
            .display
            .found
            .as_ref()
            .and_then(|found| found.try_iter().last());
        if let Some(monitors) = found {
            self.display.monitors = monitors;
            self.display.detecting = false;
            self.display.detected_at = Some(Instant::now());
            self.dirty_settings = true;
        }
    }

    fn request_monitor(&mut self, request: MonitorRequest) {
        if self.display.requests.is_none() {
            let (requests, incoming) = std::sync::mpsc::channel();
            let (outgoing, found) = std::sync::mpsc::channel();
            let spawned = atomical::spawn_named("bwliss-monitors".to_owned(), move || {
                monitor_worker(incoming, outgoing);
            });
            if let Err(err) = spawned {
                atomical::log_error!("Bwliss: monitor controls: {err}");
                return;
            }
            self.display.requests = Some(requests);
            self.display.found = Some(found);
        }
        if let Some(requests) = self.display.requests.as_ref() {
            let _ = requests.send(request);
        }
    }

    /// Asks the monitors for their levels, unless that was done just now.
    pub(super) fn refresh_monitors(&mut self) {
        let recent = self
            .display
            .detected_at
            .is_some_and(|at| at.elapsed() < MONITOR_REFRESH);
        if self.display.detecting || recent {
            return;
        }
        self.display.detecting = true;
        self.request_monitor(MonitorRequest::Detect);
    }

    /// Sets a monitor level. Returns whether `key` was one.
    pub(super) fn set_monitor_level(&mut self, key: &str, value: f32) -> bool {
        let control = match key {
            MONITOR_BRIGHTNESS_KEY => MonitorControl::Brightness,
            MONITOR_CONTRAST_KEY => MonitorControl::Contrast,
            _ => return false,
        };
        let percent = value.round().clamp(0.0, 100.0) as u8;
        if self.display.monitors.percent(control).is_some_and(|now| now != percent) {
            self.display.monitors.note(control, percent);
            self.request_monitor(MonitorRequest::Set(control, percent));
            self.dirty_settings = true;
        }
        true
    }

    /// The preferences as Settings shows them, with the monitor's live levels.
    pub(super) fn settings_values(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut values = self.prefs.extra.clone();
        for (control, key, has) in [
            (MonitorControl::Brightness, MONITOR_BRIGHTNESS_KEY, HAS_BRIGHTNESS_KEY),
            (MonitorControl::Contrast, MONITOR_CONTRAST_KEY, HAS_CONTRAST_KEY),
        ] {
            if let Some(percent) = self.display.monitors.percent(control) {
                values.insert(key.to_owned(), percent.into());
                values.insert(has.to_owned(), true.into());
            }
        }
        for (key, rate) in self.refresh_values() {
            values.insert(key, rate.into());
        }
        if self.display.detecting {
            values.insert(MONITOR_BUSY_KEY.to_owned(), true.into());
        }
        values
    }

    /// Status cards for a page; Displays shows the modes KitWM is really using.
    pub(super) fn settings_status_cards(&self, page: SettingsPage) -> Vec<(String, String)> {
        if page != SettingsPage::Monitors {
            return bwliss_shell::prefs_schema::system::info_cards(page.slug());
        }
        let mut cards: Vec<(String, String)> = self
            .output_state
            .outputs()
            .filter_map(|output| self.output_state.info(&output))
            .filter_map(|info| {
                let mode = info.modes.iter().find(|mode| mode.current)?;
                let name = info.name.clone().unwrap_or_else(|| info.model.clone());
                let hz = f64::from(mode.refresh_rate) / 1000.0;
                Some((
                    name,
                    format!("{} × {} at {hz:.0} Hz", mode.dimensions.0, mode.dimensions.1),
                ))
            })
            .collect();
        if let Some(error) = self.outputs.error() {
            cards.push(("Refresh rate".to_owned(), error.to_owned()));
        }
        cards
    }

    pub(super) fn night_light_on(&self) -> bool {
        self.prefs
            .extra
            .get(display::NIGHT_LIGHT_KEY)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    pub(super) fn night_light_temperature(&self) -> u16 {
        display::number_pref(&self.prefs.extra, display::NIGHT_TEMPERATURE_KEY)
            .unwrap_or(display::NIGHT_TEMPERATURE_DEFAULT) as u16
    }

    pub(super) fn set_night_light(&mut self, on: bool, temperature: u16) {
        let mut prefs = self.prefs_to_edit();
        prefs
            .extra
            .insert(display::NIGHT_LIGHT_KEY.to_owned(), on.into());
        prefs
            .extra
            .insert(display::NIGHT_TEMPERATURE_KEY.to_owned(), temperature.into());
        self.save_preferences_direct(prefs);
    }

    pub(super) fn set_night_light_schedule(&mut self, schedule: NightLightSchedule) {
        let key = match schedule {
            NightLightSchedule::Off => display::NightSchedule::Always,
            NightLightSchedule::Sun => display::NightSchedule::Sun,
            NightLightSchedule::Custom => display::NightSchedule::Hours,
        }
        .key();
        let mut prefs = self.prefs_to_edit();
        prefs
            .extra
            .insert(display::NIGHT_SCHEDULE_KEY.to_owned(), key.into());
        self.save_preferences_direct(prefs);
    }

    /// Copies the night light settings into the Control Centre.
    pub(super) fn sync_control_centre_night_light(&mut self) {
        let on = self.night_light_on();
        let temperature = self.night_light_temperature();
        let minutes = |key| {
            display::number_pref(&self.prefs.extra, key).map_or(0, |hour| (hour * 60.0) as u16)
        };
        let from = minutes(display::NIGHT_FROM_KEY);
        let to = minutes(display::NIGHT_TO_KEY);
        let schedule = match display::NightSchedule::from_prefs(&self.prefs.extra) {
            display::NightSchedule::Always => NightLightSchedule::Off,
            display::NightSchedule::Sun => NightLightSchedule::Sun,
            display::NightSchedule::Hours => NightLightSchedule::Custom,
        };
        let available = self.viewporter.is_some();
        let Some(surface) = self.control_centre.as_mut() else {
            return;
        };
        surface.state.night_light_available = available;
        surface.state.night_light_active = on;
        if surface.drag_slider != Some(ControlCentreSlider::NightLightTemperature) {
            surface.state.night_light_temperature = temperature;
        }
        surface.state.night_light_schedule = schedule;
        surface.state.night_light_from_min = from;
        surface.state.night_light_to_min = to;
    }
}
