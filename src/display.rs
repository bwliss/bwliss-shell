// SPDX-License-Identifier: MPL-2.0
//! Screen comfort (night light, calm mode, dimming) and monitor controls.
//!
//! KitWM has no gamma protocol, so colour changes are a translucent tint laid
//! over the screen. Brightness and contrast are set on the monitor itself, over
//! DDC/CI, or through the backlight on a laptop panel.

use std::process::{Command, Stdio};

use serde_json::{Map, Value};

pub const NIGHT_LIGHT_KEY: &str = "nightLight";
pub const NIGHT_TEMPERATURE_KEY: &str = "nightLightTemperature";
pub const NIGHT_SCHEDULE_KEY: &str = "nightLightSchedule";
pub const NIGHT_FROM_KEY: &str = "nightLightFrom";
pub const NIGHT_TO_KEY: &str = "nightLightTo";
pub const CALM_MODE_KEY: &str = "calmMode";
pub const SCREEN_DIM_KEY: &str = "screenDim";

pub const NIGHT_TEMPERATURE_MIN: f32 = 2000.0;
pub const NIGHT_TEMPERATURE_MAX: f32 = 6000.0;
pub const NIGHT_TEMPERATURE_DEFAULT: f32 = 4000.0;
pub const NIGHT_FROM_DEFAULT: f32 = 21.0;
pub const NIGHT_TO_DEFAULT: f32 = 7.0;
/// Dimming stops here so the screen can always be read well enough to undo it.
pub const SCREEN_DIM_MAX: f32 = 70.0;

const DAYLIGHT: f32 = 6500.0;
const CALM_TEMPERATURE: f32 = 5000.0;
const CALM_DIM: f32 = 0.12;
const CALM_LIFT: f32 = 0.03;
/// Share of the warm tint that is kept. A tint also lights up dark areas, and
/// the full amount turns black visibly brown.
const WARMTH: f32 = 0.6;

fn number(extra: &Map<String, Value>, key: &str, default: f32, min: f32, max: f32) -> f32 {
    extra
        .get(key)
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .unwrap_or(default)
        .clamp(min, max)
}

fn flag(extra: &Map<String, Value>, key: &str) -> bool {
    extra.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The value of one of the number settings above, or `None` for other keys.
pub fn number_pref(extra: &Map<String, Value>, key: &str) -> Option<f32> {
    let (default, min, max) = match key {
        NIGHT_TEMPERATURE_KEY => (
            NIGHT_TEMPERATURE_DEFAULT,
            NIGHT_TEMPERATURE_MIN,
            NIGHT_TEMPERATURE_MAX,
        ),
        NIGHT_FROM_KEY => (NIGHT_FROM_DEFAULT, 0.0, 23.0),
        NIGHT_TO_KEY => (NIGHT_TO_DEFAULT, 0.0, 23.0),
        SCREEN_DIM_KEY => (0.0, 0.0, SCREEN_DIM_MAX),
        _ => return None,
    };
    Some(number(extra, key, default, min, max))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NightSchedule {
    Always,
    Sun,
    Hours,
}

impl NightSchedule {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Sun => "sun",
            Self::Hours => "hours",
        }
    }

    pub fn from_prefs(extra: &Map<String, Value>) -> Self {
        match extra.get(NIGHT_SCHEDULE_KEY).and_then(Value::as_str) {
            Some("sun") => Self::Sun,
            Some("hours") => Self::Hours,
            _ => Self::Always,
        }
    }
}

/// Whether `now` is in `from..to`, all in minutes and wrapping at midnight.
fn in_window(now: u16, from: u16, to: u16) -> bool {
    if from <= to {
        (from..to).contains(&now)
    } else {
        now >= from || now < to
    }
}

/// Whether night light should be tinting the screen at minute `now`. `sun` is
/// the day's sunrise and sunset; the set hours stand in when it is unknown.
pub fn night_light_active(extra: &Map<String, Value>, now: u16, sun: Option<(u16, u16)>) -> bool {
    if !flag(extra, NIGHT_LIGHT_KEY) {
        return false;
    }
    let hour = |key, default| (number(extra, key, default, 0.0, 23.0) * 60.0).round() as u16;
    let hours = (
        hour(NIGHT_FROM_KEY, NIGHT_FROM_DEFAULT),
        hour(NIGHT_TO_KEY, NIGHT_TO_DEFAULT),
    );
    let (from, to) = match NightSchedule::from_prefs(extra) {
        NightSchedule::Always => return true,
        NightSchedule::Hours => hours,
        NightSchedule::Sun => sun.map_or(hours, |(sunrise, sunset)| (sunset, sunrise)),
    };
    in_window(now, from, to)
}

/// The colour white takes on at a temperature, as 0–1 channels.
fn white_at(kelvin: f32) -> [f32; 3] {
    let t = kelvin.clamp(1000.0, DAYLIGHT) / 100.0;
    let green = (99.470_8 * t.ln() - 161.119_57) / 255.0;
    let blue = if t <= 19.0 {
        0.0
    } else {
        (138.517_73 * (t - 10.0).ln() - 305.044_8) / 255.0
    };
    // Scaled so that daylight is exactly white.
    let day = DAYLIGHT / 100.0;
    let day_green = (99.470_8 * day.ln() - 161.119_57) / 255.0;
    let day_blue = (138.517_73 * (day - 10.0).ln() - 305.044_8) / 255.0;
    [
        1.0,
        (green / day_green).clamp(0.0, 1.0),
        (blue / day_blue).clamp(0.0, 1.0),
    ]
}

/// Most colour a tint may add to a black pixel.
const MAX_GLOW: f32 = 0.11;

/// The tint to lay over the screen: premultiplied red, green, blue and alpha.
/// All zero means none is needed.
pub fn screen_tint(extra: &Map<String, Value>, night: bool) -> [u8; 4] {
    let mut kelvin = DAYLIGHT;
    let mut light = 1.0 - number(extra, SCREEN_DIM_KEY, 0.0, 0.0, SCREEN_DIM_MAX) / 100.0;
    let mut lift = 0.0;
    if night {
        kelvin = number(
            extra,
            NIGHT_TEMPERATURE_KEY,
            NIGHT_TEMPERATURE_DEFAULT,
            NIGHT_TEMPERATURE_MIN,
            NIGHT_TEMPERATURE_MAX,
        );
    }
    if flag(extra, CALM_MODE_KEY) {
        kelvin = kelvin.min(CALM_TEMPERATURE);
        light *= 1.0 - CALM_DIM;
        lift = CALM_LIFT;
    }
    if kelvin >= DAYLIGHT && light >= 1.0 {
        return [0; 4];
    }
    let white = white_at(kelvin).map(|channel| (1.0 - (1.0 - channel) * WARMTH) * light);
    let kept = white[0].min(white[1]).min(white[2]);
    // Blending gives `source + kept * screen`. Aiming white exactly at `white`
    // would paint black areas just as strongly, so the added colour is capped
    // and the rest of the warmth comes out as a dimmer picture.
    let alpha = 1.0 - kept;
    let strongest = white.map(|channel| channel - kept).into_iter().fold(0.0, f32::max);
    let glow = if strongest > MAX_GLOW { MAX_GLOW / strongest } else { 1.0 };
    let byte = |value: f32| (value.clamp(0.0, alpha) * 255.0).round() as u8;
    [
        byte((white[0] - kept) * glow + lift),
        byte((white[1] - kept) * glow + lift),
        byte((white[2] - kept) * glow + lift),
        (alpha * 255.0).round() as u8,
    ]
}

/// Chosen screen modes by output name, such as `{"DP-3": "2560x1440@143856"}`.
pub const SCREEN_MODES_KEY: &str = "screenModes";

/// A size in pixels and a refresh rate in thousandths of a hertz.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenMode {
    pub width: i32,
    pub height: i32,
    pub refresh: i32,
}

impl ScreenMode {
    pub fn rate_label(self) -> String {
        rate_label(self.refresh, 0)
    }
}

impl std::fmt::Display for ScreenMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}@{}", self.width, self.height, self.refresh)
    }
}

impl std::str::FromStr for ScreenMode {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (size, refresh) = text.split_once('@').ok_or(())?;
        let (width, height) = size.split_once('x').ok_or(())?;
        let number = |text: &str| text.parse::<i32>().ok().filter(|n| *n > 0).ok_or(());
        Ok(Self {
            width: number(width)?,
            height: number(height)?,
            refresh: number(refresh)?,
        })
    }
}

fn rate_label(refresh: i32, decimals: usize) -> String {
    format!("{:.decimals$} Hz", f64::from(refresh) / 1000.0)
}

/// The rates `modes` offer at the size of `current`, fastest first, as
/// thousandths of a hertz with a label. Decimals appear only to tell two apart.
pub fn refresh_rates(current: ScreenMode, modes: &[ScreenMode]) -> Vec<(i32, String)> {
    let mut rates: Vec<i32> = modes
        .iter()
        .filter(|mode| (mode.width, mode.height) == (current.width, current.height))
        .map(|mode| mode.refresh)
        .chain([current.refresh])
        .filter(|rate| *rate > 0)
        .collect();
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    let whole = |rate: i32| (rate + 500) / 1000;
    rates
        .iter()
        .map(|rate| {
            let alike = rates.iter().filter(|other| whole(**other) == whole(*rate)).count();
            (*rate, rate_label(*rate, if alike > 1 { 2 } else { 0 }))
        })
        .collect()
}

/// A monitor control, by its DDC/CI feature code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorControl {
    Brightness,
    Contrast,
}

impl MonitorControl {
    const fn code(self) -> &'static str {
        match self {
            Self::Brightness => "10",
            Self::Contrast => "12",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub current: u16,
    pub max: u16,
}

impl Level {
    pub fn percent(self) -> u8 {
        (u32::from(self.current) * 100 / u32::from(self.max.max(1))).min(100) as u8
    }

    fn at(self, percent: u8) -> u16 {
        ((u32::from(self.max) * u32::from(percent.min(100)) + 50) / 100) as u16
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    bus: u32,
    brightness: Option<Level>,
    contrast: Option<Level>,
}

/// The screens whose brightness or contrast can be set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitors {
    backlight: Option<Level>,
    external: Vec<Monitor>,
}

fn ddcutil(args: &[&str]) -> Option<String> {
    let output = Command::new("ddcutil")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// I2C buses of the usable displays in `ddcutil detect --brief` output.
fn parse_buses(text: &str) -> Vec<u32> {
    let mut usable = false;
    let mut buses = Vec::new();
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            usable = line.starts_with("Display ");
        } else if let Some((_, bus)) = line.split_once("/dev/i2c-") {
            if usable {
                buses.extend(bus.trim().parse::<u32>());
            }
        }
    }
    buses
}

/// Reads a line such as `VCP 10 C 66 100`.
fn parse_level(text: &str) -> Option<Level> {
    let line = text.lines().find(|line| line.starts_with("VCP "))?;
    let mut fields = line.split_whitespace().skip(2);
    if fields.next()? != "C" {
        return None;
    }
    let current = fields.next()?.parse().ok()?;
    let max = fields.next()?.parse().ok().filter(|max| *max > 0)?;
    Some(Level { current, max })
}

fn read_backlight() -> Option<Level> {
    std::fs::read_dir("/sys/class/backlight")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let read = |name: &str| {
                let text = std::fs::read_to_string(entry.path().join(name)).ok()?;
                text.trim().parse::<u32>().ok()
            };
            let max = read("max_brightness").filter(|max| *max > 0)?;
            let percent = read("brightness")?.min(max) as u64 * 100 / u64::from(max);
            Some(Level {
                current: percent as u16,
                max: 100,
            })
        })
}

impl Monitors {
    /// Asks every connected screen what it supports. Slow: run off the main thread.
    pub fn detect() -> Self {
        let buses = ddcutil(&["detect", "--brief"])
            .map(|text| parse_buses(&text))
            .unwrap_or_default();
        let external = buses
            .into_iter()
            .map(|bus| {
                let number = bus.to_string();
                let level = |control: MonitorControl| {
                    ddcutil(&["--bus", &number, "getvcp", control.code(), "--brief"])
                        .and_then(|text| parse_level(&text))
                };
                Monitor {
                    bus,
                    brightness: level(MonitorControl::Brightness),
                    contrast: level(MonitorControl::Contrast),
                }
            })
            .collect();
        Self {
            backlight: read_backlight(),
            external,
        }
    }

    fn levels(&self, control: MonitorControl) -> impl Iterator<Item = (Option<u32>, Level)> + '_ {
        let backlight = self
            .backlight
            .filter(|_| control == MonitorControl::Brightness)
            .map(|level| (None, level));
        let external = self.external.iter().filter_map(move |monitor| {
            let level = match control {
                MonitorControl::Brightness => monitor.brightness,
                MonitorControl::Contrast => monitor.contrast,
            };
            Some((Some(monitor.bus), level?))
        });
        backlight.into_iter().chain(external)
    }

    /// The level of the first screen that has this control.
    pub fn percent(&self, control: MonitorControl) -> Option<u8> {
        self.levels(control).next().map(|(_, level)| level.percent())
    }

    /// Records a level chosen by the user, before the screens confirm it.
    pub fn note(&mut self, control: MonitorControl, percent: u8) {
        if let (MonitorControl::Brightness, Some(level)) = (control, self.backlight.as_mut()) {
            level.current = level.at(percent);
        }
        for monitor in &mut self.external {
            let level = match control {
                MonitorControl::Brightness => monitor.brightness.as_mut(),
                MonitorControl::Contrast => monitor.contrast.as_mut(),
            };
            if let Some(level) = level {
                level.current = level.at(percent);
            }
        }
    }

    /// Sets a control on every screen that has it. Slow, like `detect`.
    pub fn set(&self, control: MonitorControl, percent: u8) -> Result<(), String> {
        let mut failed = Vec::new();
        for (bus, level) in self.levels(control) {
            let done = match bus {
                Some(bus) => ddcutil(&[
                    "--bus",
                    &bus.to_string(),
                    "--noverify",
                    "setvcp",
                    control.code(),
                    &level.at(percent).to_string(),
                ])
                .is_some(),
                None => Command::new("brightnessctl")
                    .args(["--class=backlight", "set", &format!("{percent}%")])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success()),
            };
            if !done {
                failed.push(bus.map_or("the backlight".to_owned(), |bus| format!("i2c-{bus}")));
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("{control:?} was refused by {}", failed.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prefs(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    /// What a screen pixel becomes under a tint.
    fn blend(tint: [u8; 4], pixel: f32) -> [f32; 3] {
        let kept = 1.0 - f32::from(tint[3]) / 255.0;
        [0, 1, 2].map(|i| f32::from(tint[i]) / 255.0 + kept * pixel)
    }

    #[test]
    fn nothing_is_drawn_until_something_is_on() {
        assert_eq!(screen_tint(&Map::new(), false), [0; 4]);
        let ready = prefs(json!({ "nightLightTemperature": 2000 }));
        assert_eq!(screen_tint(&ready, false), [0; 4]);
    }

    #[test]
    fn night_light_warms_more_at_lower_temperatures() {
        let white = |kelvin: u32| {
            blend(
                screen_tint(&prefs(json!({ "nightLightTemperature": kelvin })), true),
                1.0,
            )
        };
        let (mild, strong) = (white(5000), white(2500));
        for [red, green, blue] in [mild, strong] {
            assert!(red > green && green > blue);
        }
        assert!(strong[2] < mild[2]);
        for kelvin in (2000..=6000).step_by(500) {
            let tint = screen_tint(&prefs(json!({ "nightLightTemperature": kelvin })), true);
            assert!(blend(tint, 0.0)[0] < 0.12, "dark themes stay dark at {kelvin} K");
            assert!(blend(tint, 1.0)[0] > 0.5, "white stays readable at {kelvin} K");
        }
    }

    #[test]
    fn dimming_is_neutral_and_never_blacks_the_screen_out() {
        let half = screen_tint(&prefs(json!({ "screenDim": 50 })), false);
        assert_eq!(half[..3], [0, 0, 0]);
        assert!((blend(half, 1.0)[0] - 0.5).abs() < 0.01);
        let most = screen_tint(&prefs(json!({ "screenDim": 9000 })), false);
        assert!(blend(most, 1.0)[0] > 0.29);
    }

    #[test]
    fn calm_mode_dims_warms_and_lowers_contrast() {
        let calm = screen_tint(&prefs(json!({ "calmMode": true })), false);
        let (white, black) = (blend(calm, 1.0), blend(calm, 0.0));
        assert!(white[0] < 0.95 && white[2] < white[0]);
        assert!(black.iter().all(|channel| *channel > 0.02));
    }

    #[test]
    fn tints_stay_premultiplied() {
        for kelvin in (2000..=6000).step_by(500) {
            for dim in [0, 35, 70] {
                let tint = screen_tint(
                    &prefs(json!({ "nightLightTemperature": kelvin, "screenDim": dim, "calmMode": true })),
                    true,
                );
                assert!(tint[..3].iter().all(|channel| *channel <= tint[3]), "{tint:?}");
            }
        }
    }

    #[test]
    fn refresh_rates_are_for_the_current_size_and_tell_lookalikes_apart() {
        let mode = |width, refresh| ScreenMode { width, height: 1440, refresh };
        let rates = refresh_rates(
            mode(2560, 59_951),
            &[
                mode(2560, 59_951),
                mode(2560, 143_856),
                mode(2560, 119_880),
                mode(2560, 120_000),
                mode(2560, 120_000),
                mode(1920, 239_760),
            ],
        );
        let labels: Vec<&str> = rates.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(labels, ["144 Hz", "120.00 Hz", "119.88 Hz", "60 Hz"]);
        assert_eq!(rates[0].0, 143_856);
    }

    #[test]
    fn screen_modes_survive_being_saved() {
        let mode = ScreenMode { width: 2560, height: 1440, refresh: 143_856 };
        assert_eq!(mode.to_string().parse(), Ok(mode));
        for bad in ["", "2560x1440", "2560@60000", "0x1440@60000", "axb@c"] {
            assert!(bad.parse::<ScreenMode>().is_err(), "{bad}");
        }
    }

    #[test]
    fn schedules_wrap_past_midnight() {
        let at = |extra: &Map<String, Value>, hour: u16, sun| night_light_active(extra, hour * 60, sun);
        let hours = prefs(json!({
            "nightLight": true, "nightLightSchedule": "hours", "nightLightFrom": 22, "nightLightTo": 6
        }));
        assert!(at(&hours, 23, None) && at(&hours, 2, None));
        assert!(!at(&hours, 6, None) && !at(&hours, 12, None));

        let sun = prefs(json!({ "nightLight": true, "nightLightSchedule": "sun" }));
        let day = Some((8 * 60, 16 * 60));
        assert!(at(&sun, 17, day) && at(&sun, 7, day) && !at(&sun, 12, day));
        assert!(!at(&sun, 17, None) && at(&sun, 21, None), "falls back to the hours");

        assert!(at(&prefs(json!({ "nightLight": true })), 12, None));
        assert!(!at(&prefs(json!({ "nightLight": false })), 23, None));
    }

    #[test]
    fn reads_ddcutil_output() {
        let detect = "Display 1\n   I2C bus:          /dev/i2c-8\n   Monitor:          AUS:X:1\n\nInvalid display\n   I2C bus:          /dev/i2c-4\n\nDisplay 2\n   I2C bus:  /dev/i2c-11\n";
        assert_eq!(parse_buses(detect), [8, 11]);
        assert_eq!(
            parse_level("VCP 10 C 66 100\n"),
            Some(Level { current: 66, max: 100 })
        );
        assert_eq!(parse_level("VCP 12 ERR\n"), None);
        assert_eq!(parse_level("VCP 12 C 5 0\n"), None);
    }

    #[test]
    fn levels_scale_to_each_monitors_range() {
        let level = |current, max| Some(Level { current, max });
        let mut monitors = Monitors {
            backlight: None,
            external: vec![
                Monitor { bus: 1, brightness: level(25, 50), contrast: None },
                Monitor { bus: 2, brightness: level(10, 100), contrast: level(80, 100) },
            ],
        };
        assert_eq!(monitors.percent(MonitorControl::Brightness), Some(50));
        assert_eq!(monitors.percent(MonitorControl::Contrast), Some(80));
        monitors.note(MonitorControl::Brightness, 80);
        assert_eq!(monitors.external[0].brightness, level(40, 50));
        assert_eq!(monitors.external[1].brightness, level(80, 100));
        assert_eq!(Monitors::default().percent(MonitorControl::Brightness), None);
    }
}
