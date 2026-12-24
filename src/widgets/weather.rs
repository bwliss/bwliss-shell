// SPDX-License-Identifier: LicenseRef-Unknown
//! Weather cache model.

use super::*;

// ---------------------------------------------------------------------------
// Weather cache
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

impl WeatherKind {
    pub fn icon_name(self, night: bool) -> &'static str {
        match self {
            Self::Clear if night => "bedtime",
            Self::Clear => "wb_sunny",
            Self::PartlyCloudy if night => "partly_cloudy_night",
            Self::PartlyCloudy => "partly_cloudy_day",
            Self::Cloudy => "cloud",
            Self::Fog => "foggy",
            Self::Drizzle => "rainy",
            Self::Rain => "rainy",
            Self::Snow => "weather_snowy",
            Self::Thunder => "thunderstorm",
        }
    }
}

/// Lucid `WeatherSource.kindFor` bands, in threshold order. Lucid has
/// no drizzle or overcast kind: codes 1..=3 are all partly cloudy (the
/// screenshot's partly-night moon+cloud at code 3), drizzle codes fall
/// in the rain band, and only codes past 99 fall back to plain cloud.
/// Every consumer (bar, glance, lock, control centre) funnels through
/// here, so this one match is the whole mapping.
pub fn weather_kind(code: u16) -> WeatherKind {
    match code {
        0 => WeatherKind::Clear,
        1..=3 => WeatherKind::PartlyCloudy,
        4..=48 => WeatherKind::Fog,
        49..=67 => WeatherKind::Rain,
        68..=77 => WeatherKind::Snow,
        78..=82 => WeatherKind::Rain,
        83..=86 => WeatherKind::Snow,
        87..=99 => WeatherKind::Thunder,
        _ => WeatherKind::Cloudy,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeatherDay {
    pub date: String,
    pub code: u16,
    pub max_c: i16,
    pub max_f: i16,
    pub min_c: i16,
    pub min_f: i16,
    pub pop: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeatherHour {
    pub time: String,
    pub code: u16,
    pub temp_c: i16,
    pub temp_f: i16,
    pub pop: u8,
    pub is_day: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeatherInfo {
    pub code: u16,
    pub temp_c: i16,
    pub temp_f: i16,
    pub is_day: bool,
    pub sunrise_minute: Option<u16>,
    pub sunset_minute: Option<u16>,
    pub pop: u8,
    pub feels_c: i16,
    pub feels_f: i16,
    pub humidity: u8,
    pub wind_kmph: f32,
    pub wind_mph: f32,
    pub wind_dir: String,
    pub uv: u8,
    pub precip: f32,
    pub pressure: u16,
    pub place: String,
    pub days: Vec<WeatherDay>,
    pub hours: Vec<WeatherHour>,
}

impl WeatherInfo {
    pub fn parse_cache(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_WEATHER_BYTES {
            return Err("weather cache is too large".to_string());
        }
        let root: Value = serde_json::from_slice(bytes).map_err(|err| err.to_string())?;
        let report = root.get("report").unwrap_or(&root);
        let object = report
            .as_object()
            .ok_or_else(|| "weather report is not an object".to_string())?;
        let temp_c_raw = object.get("tempC").and_then(Value::as_f64);
        let temp_f_raw = object.get("tempF").and_then(Value::as_f64);
        let (temp_c, temp_f) = match (temp_c_raw, temp_f_raw) {
            (Some(c), Some(f)) => (c.round() as i16, f.round() as i16),
            (Some(c), None) => (c.round() as i16, (c * 9.0 / 5.0 + 32.0).round() as i16),
            (None, Some(f)) => (((f - 32.0) * 5.0 / 9.0).round() as i16, f.round() as i16),
            (None, None) => return Err("weather report has no temperature".to_string()),
        };
        let code = object
            .get("code")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 999.0) as u16)
            .unwrap_or(0);
        let is_day = object.get("isDay").and_then(Value::as_bool).unwrap_or(true);
        let pop = object
            .get("pop")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 100.0).round() as u8)
            .unwrap_or(0);
        let sunrise_minute = object
            .get("sunrise")
            .and_then(Value::as_str)
            .and_then(parse_iso_minute);
        let sunset_minute = object
            .get("sunset")
            .and_then(Value::as_str)
            .and_then(parse_iso_minute);
        let num = |key: &str| -> Option<f64> {
            object
                .get(key)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
        };
        let (feels_c, feels_f) = match (num("feelsC"), num("feelsF")) {
            (Some(c), Some(f)) => (c.round() as i16, f.round() as i16),
            (Some(c), None) => (c.round() as i16, (c * 9.0 / 5.0 + 32.0).round() as i16),
            (None, Some(f)) => (((f - 32.0) * 5.0 / 9.0).round() as i16, f.round() as i16),
            (None, None) => (
                temp_c.clamp(-120, 120) as i16,
                temp_f.clamp(-184, 248) as i16,
            ),
        };
        let wind_kmph = num("windKmph").unwrap_or(0.0).max(0.0) as f32;
        let wind_mph = num("windMph")
            .map(|v| v.max(0.0) as f32)
            .unwrap_or_else(|| wind_kmph * 0.621_371);
        let mut days = Vec::new();
        if let Some(list) = object.get("days").and_then(Value::as_array) {
            for entry in list.iter().take(8) {
                let Some(day) = entry.as_object() else {
                    continue;
                };
                let get = |k: &str| day.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
                let max_c = get("maxC").unwrap_or(f64::from(temp_c)) as i16;
                let min_c = get("minC").unwrap_or(f64::from(temp_c)) as i16;
                days.push(WeatherDay {
                    date: day
                        .get("date")
                        .and_then(Value::as_str)
                        .map(|s| bounded_text(s, 32))
                        .unwrap_or_default(),
                    code: get("code").unwrap_or(0.0).clamp(0.0, 999.0) as u16,
                    max_c,
                    max_f: get("maxF")
                        .map(|v| v.round() as i16)
                        .unwrap_or_else(|| (f64::from(max_c) * 9.0 / 5.0 + 32.0).round() as i16),
                    min_c,
                    min_f: get("minF")
                        .map(|v| v.round() as i16)
                        .unwrap_or_else(|| (f64::from(min_c) * 9.0 / 5.0 + 32.0).round() as i16),
                    pop: get("pop").unwrap_or(0.0).clamp(0.0, 100.0).round() as u8,
                });
            }
        }
        let mut hours = Vec::new();
        if let Some(list) = object.get("hours").and_then(Value::as_array) {
            for entry in list.iter().take(48) {
                let Some(hour) = entry.as_object() else {
                    continue;
                };
                let get = |k: &str| {
                    hour.get(k)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                };
                let tc = get("tempC").unwrap_or(f64::from(temp_c)) as i16;
                hours.push(WeatherHour {
                    time: hour
                        .get("time")
                        .and_then(Value::as_str)
                        .map(|s| bounded_text(s, 32))
                        .unwrap_or_default(),
                    code: get("code").unwrap_or(0.0).clamp(0.0, 999.0) as u16,
                    temp_c: tc,
                    temp_f: get("tempF")
                        .map(|v| v.round() as i16)
                        .unwrap_or_else(|| (f64::from(tc) * 9.0 / 5.0 + 32.0).round() as i16),
                    pop: get("pop").unwrap_or(0.0).clamp(0.0, 100.0).round() as u8,
                    is_day: hour.get("day").and_then(Value::as_bool).unwrap_or(true),
                });
            }
        }
        Ok(Self {
            code,
            temp_c: temp_c.clamp(-120, 120),
            temp_f: temp_f.clamp(-184, 248),
            is_day,
            sunrise_minute,
            sunset_minute,
            pop,
            feels_c: feels_c.clamp(-120, 120),
            feels_f: feels_f.clamp(-184, 248),
            humidity: num("humidity").unwrap_or(0.0).clamp(0.0, 100.0).round() as u8,
            wind_kmph,
            wind_mph,
            wind_dir: object
                .get("windDir")
                .and_then(Value::as_str)
                .map(|s| bounded_text(s, 8))
                .unwrap_or_default(),
            uv: num("uv").unwrap_or(0.0).clamp(0.0, 20.0).round() as u8,
            precip: num("precip").unwrap_or(0.0).max(0.0) as f32,
            pressure: num("pressure").unwrap_or(0.0).clamp(0.0, 2000.0) as u16,
            place: root
                .get("place")
                .and_then(Value::as_str)
                .or_else(|| object.get("place").and_then(Value::as_str))
                .map(|s| bounded_text(s, 96))
                .unwrap_or_default(),
            days,
            hours,
        })
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        let bytes = read_bounded(path, MAX_WEATHER_BYTES)?;
        Self::parse_cache(&bytes)
    }

    pub fn load_default() -> Option<Self> {
        let path = default_weather_path()?;
        Self::load_from(&path).ok()
    }

    pub fn kind(&self) -> WeatherKind {
        weather_kind(self.code)
    }

    pub fn icon_name(&self, night: bool) -> &'static str {
        self.kind().icon_name(night)
    }

    pub fn temp_text(&self, celsius: bool) -> String {
        let temp = if celsius { self.temp_c } else { self.temp_f };
        format!("{temp}°")
    }

    pub fn night(&self) -> bool {
        !self.is_day
    }

    pub fn feels_text(&self, celsius: bool) -> String {
        format!("{}°", if celsius { self.feels_c } else { self.feels_f })
    }

    /// Lucid `Units.wind`: metric shows km/h, imperial mph.
    pub fn wind_text(&self, celsius: bool) -> String {
        if celsius {
            format!("{} km/h", self.wind_kmph.round() as i64)
        } else {
            format!("{} mph", self.wind_mph.round() as i64)
        }
    }

    /// Lucid hourly sampling: every 3rd hour, at most 7 shown.
    pub fn sampled_hours(&self) -> Vec<WeatherHour> {
        self.hours.iter().step_by(3).take(7).cloned().collect()
    }

    pub fn place_short(&self) -> &str {
        self.place.split(',').next().unwrap_or("Here").trim()
    }
}

pub fn weather_temp_text(celsius: bool, c: i16, f: i16) -> String {
    format!("{}°", if celsius { c } else { f })
}
