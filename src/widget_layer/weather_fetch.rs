// SPDX-License-Identifier: LicenseRef-Unknown
//! Online weather fetch service (Open-Meteo) with Lucid-cache compatibility.
//!
//! Lucid's `WeatherSource.qml` fetches one Open-Meteo forecast for the whole
//! shell and caches the normalized report at
//! `~/.cache/quickshell/lucid-weather.json`. Bwliss previously only *read*
//! that cache, so without Lucid running the bar, widgets and lock screen
//! never got weather. This module is the first-party equivalent: it fetches
//! the same Open-Meteo URL with `curl`, normalizes the reply into Lucid's
//! exact cache shape (`{key, at, report}`), writes the same cache file
//! atomically, and hands `WeatherInfo` to the caller. Readers that already
//! watch the cache file (bar, widgets, lock, control centre) therefore pick
//! fresh data up with no other changes, and a failed fetch simply leaves the
//! last cached report in place (offline behavior).
use super::*;

use bwliss_shell::widgets::{default_weather_path, WeatherInfo, MAX_WEATHER_BYTES};

/// Lucid `WeatherSource.freshMs`: a forecast is fresh for 15 minutes.
pub const WEATHER_FRESH_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// Where the forecast is taken for. Mirrors Lucid `Loc`/`Prefs`: explicit
/// `locationLat`/`locationLon`/`locationLabel` (falling back to
/// `locationName`), with IP-based detection when `gpsEnabled` is on.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherLocation {
    pub lat: f64,
    pub lon: f64,
    pub place: String,
    pub gps: bool,
}

impl WeatherLocation {
    /// Lucid `Prefs` defaults (Poznań) used when no location is configured.
    pub const DEFAULT_LAT: f64 = 52.4083;
    pub const DEFAULT_LON: f64 = 16.9336;

    pub fn from_prefs_extra(extra: &serde_json::Map<String, serde_json::Value>) -> Self {
        let num = |key: &str| {
            extra
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
        };
        let lat = num("locationLat")
            .filter(|v| (-90.0..=90.0).contains(v))
            .unwrap_or(Self::DEFAULT_LAT);
        let lon = num("locationLon")
            .filter(|v| (-180.0..=180.0).contains(v))
            .unwrap_or(Self::DEFAULT_LON);
        let text = |key: &str| {
            extra
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_owned()
        };
        let place_label = text("locationLabel");
        let place = if !place_label.is_empty() {
            place_label
        } else {
            text("locationName")
        };
        let gps = extra
            .get("gpsEnabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        Self {
            lat,
            lon,
            place,
            gps,
        }
    }

    /// Cache key in Lucid's form (`Loc.lat.toFixed(3) + "," + Loc.lon.toFixed(3)`).
    /// GPS locations key on the detector itself; the cache file carries the
    /// resolved coordinates.
    pub fn key(&self) -> String {
        if self.gps {
            "gps".to_owned()
        } else {
            coord_key(self.lat, self.lon)
        }
    }
}

fn coord_key(lat: f64, lon: f64) -> String {
    format!("{lat:.3},{lon:.3}")
}

/// The exact forecast URL Lucid `WeatherSource.ensure` builds.
pub fn weather_url(lat: f64, lon: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m,wind_direction_10m,is_day,precipitation,pressure_msl\
         &hourly=temperature_2m,weather_code,precipitation_probability,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,uv_index_max,sunrise,sunset,precipitation_probability_max\
         &timezone=auto&forecast_days=7&forecast_hours=25"
    )
}

fn run_curl_bounded(args: &[&str], limit: u64) -> Option<Vec<u8>> {
    let mut child = Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    let read = stdout.by_ref().take(limit + 1).read_to_end(&mut bytes);
    drop(stdout);
    let status = child.wait().ok()?;
    read.ok()?;
    if !status.success() || bytes.len() as u64 > limit {
        return None;
    }
    Some(bytes)
}

/// Lucid `Loc.detect`: `ipapi.co`, falling back to `ip-api.com`.
pub fn detect_ip_location() -> Option<WeatherLocation> {
    for url in ["https://ipapi.co/json/", "http://ip-api.com/json/"] {
        let Some(bytes) = run_curl_bounded(&["-sf", "--max-time", "8", url], 64 * 1024) else {
            continue;
        };
        let Ok(root) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let Some(lat) = root
            .get("latitude")
            .or_else(|| root.get("lat"))
            .and_then(serde_json::Value::as_f64)
        else {
            continue;
        };
        let Some(lon) = root
            .get("longitude")
            .or_else(|| root.get("lon"))
            .and_then(serde_json::Value::as_f64)
        else {
            continue;
        };
        if !((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)) {
            continue;
        }
        let text = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| root.get(*key).and_then(serde_json::Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let city = text(&["city"]).unwrap_or("");
        let country = text(&["country_name", "country"]).unwrap_or("");
        let place = match (city.is_empty(), country.is_empty()) {
            (false, false) => format!("{city}, {country}"),
            (false, true) => city.to_owned(),
            (true, false) => country.to_owned(),
            (true, true) => String::new(),
        };
        return Some(WeatherLocation {
            lat,
            lon,
            place,
            gps: false,
        });
    }
    None
}

fn compass(deg: f64) -> String {
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let normalized = ((deg % 360.0) + 360.0) % 360.0;
    NAMES[((normalized / 45.0).round() as usize) % 8].to_owned()
}

fn num_at<'a>(object: &'a serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f64> {
    object
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .filter(|v| v.is_finite())
}

fn round_i64(value: f64) -> i64 {
    value.round() as i64
}

/// Normalizes one Open-Meteo reply into Lucid's cache document and the parsed
/// `WeatherInfo`, following `WeatherSource.store` field for field. Returns
/// `None` when the reply has no current temperature or no daily block.
pub fn parse_open_meteo(
    bytes: &[u8],
    lat: f64,
    lon: f64,
    place: &str,
) -> Option<(String, WeatherInfo)> {
    if bytes.len() as u64 > MAX_WEATHER_BYTES {
        return None;
    }
    let root: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let current = root.get("current")?.as_object()?;
    let daily = root.get("daily")?.as_object()?;
    let temp_c = num_at(current, "temperature_2m")?;
    let feels_raw = num_at(current, "apparent_temperature").unwrap_or(temp_c);
    let to_f = |c: f64| round_i64(c * 9.0 / 5.0 + 32.0);

    let daily_num = |key: &str, idx: usize| -> Option<f64> {
        daily
            .get(key)
            .and_then(serde_json::Value::as_array)
            .and_then(|list| list.get(idx))
            .and_then(serde_json::Value::as_f64)
            .filter(|v| v.is_finite())
    };
    let day_count = daily
        .get("time")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);
    let mut days = Vec::with_capacity(day_count.min(8));
    for idx in 0..day_count.min(8) {
        let date = daily
            .get("time")
            .and_then(serde_json::Value::as_array)
            .and_then(|list| list.get(idx))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let max_raw = daily_num("temperature_2m_max", idx).unwrap_or(temp_c);
        let min_raw = daily_num("temperature_2m_min", idx).unwrap_or(temp_c);
        days.push(serde_json::json!({
            "date": date,
            "code": daily_num("weather_code", idx).unwrap_or(0.0),
            "maxC": round_i64(max_raw),
            "maxF": to_f(max_raw),
            "minC": round_i64(min_raw),
            "minF": to_f(min_raw),
            "pop": daily_num("precipitation_probability_max", idx).unwrap_or(0.0),
        }));
    }

    let hourly_count = root
        .get("hourly")
        .and_then(|h| h.get("time"))
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);
    let mut hours = Vec::with_capacity(hourly_count.min(48));
    if let Some(hourly) = root.get("hourly").and_then(serde_json::Value::as_object) {
        let hnum = |key: &str, idx: usize| -> Option<f64> {
            hourly
                .get(key)
                .and_then(serde_json::Value::as_array)
                .and_then(|list| list.get(idx))
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
        };
        for idx in 0..hourly_count.min(48) {
            let time = hourly
                .get("time")
                .and_then(serde_json::Value::as_array)
                .and_then(|list| list.get(idx))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let temp_raw = hnum("temperature_2m", idx).unwrap_or(temp_c);
            hours.push(serde_json::json!({
                "time": time,
                "code": hnum("weather_code", idx).unwrap_or(0.0),
                "tempC": round_i64(temp_raw),
                "tempF": to_f(temp_raw),
                "pop": hnum("precipitation_probability", idx).unwrap_or(0.0),
                "day": hnum("is_day", idx).map_or(true, |v| v == 1.0),
            }));
        }
    }

    let text_at = |key: &str, idx: usize| -> String {
        daily
            .get(key)
            .and_then(serde_json::Value::as_array)
            .and_then(|list| list.get(idx))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let first_pop = days
        .first()
        .and_then(|day| day.get("pop"))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let report = serde_json::json!({
        "code": num_at(current, "weather_code").unwrap_or(0.0),
        "tempC": round_i64(temp_c),
        "tempF": to_f(temp_c),
        "feelsC": round_i64(feels_raw),
        "feelsF": to_f(feels_raw),
        "humidity": round_i64(num_at(current, "relative_humidity_2m").unwrap_or(0.0)),
        "windKmph": round_i64(num_at(current, "wind_speed_10m").unwrap_or(0.0)),
        "windMph": round_i64(num_at(current, "wind_speed_10m").unwrap_or(0.0) * 0.621_371),
        "windDir": num_at(current, "wind_direction_10m").map_or_else(String::new, compass),
        "uv": round_i64(daily_num("uv_index_max", 0).unwrap_or(0.0)),
        "isDay": num_at(current, "is_day").map_or(true, |v| v == 1.0),
        "precip": num_at(current, "precipitation").unwrap_or(0.0),
        "pressure": round_i64(num_at(current, "pressure_msl").unwrap_or(0.0)),
        "pop": first_pop,
        "place": place,
        "sunrise": text_at("sunrise", 0),
        "sunset": text_at("sunset", 0),
        "days": days,
        "hours": hours,
    });
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let cache = serde_json::json!({
        "key": coord_key(lat, lon),
        "at": at_ms,
        "report": report,
    })
    .to_string();
    let info = WeatherInfo::parse_cache(cache.as_bytes()).ok()?;
    Some((cache, info))
}

/// Atomic, bounded cache write to Lucid's `lucid-weather.json` path.
pub fn save_weather_cache(text: &str) -> bool {
    if text.len() as u64 > MAX_WEATHER_BYTES {
        return false;
    }
    let Some(path) = default_weather_path() else {
        return false;
    };
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    if std::fs::write(&tmp, text.as_bytes()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Blocking fetch used only on the background worker thread. Resolves GPS
/// locations first (Lucid `Loc.refresh`), then fetches and caches.
pub fn fetch_weather_blocking(location: &WeatherLocation) -> Option<WeatherInfo> {
    let resolved = if location.gps {
        detect_ip_location().unwrap_or_else(|| location.clone())
    } else {
        location.clone()
    };
    let url = weather_url(resolved.lat, resolved.lon);
    let bytes = run_curl_bounded(&["-sf", "--max-time", "15", &url], MAX_WEATHER_BYTES)?;
    let (cache, info) = parse_open_meteo(&bytes, resolved.lat, resolved.lon, &resolved.place)?;
    let _ = save_weather_cache(&cache);
    Some(info)
}

/// One-request-at-a-time weather service, bounded like `GithubFetcher`:
/// single worker thread, latest pending location wins, 15-minute freshness.
pub struct WeatherFetcher {
    tx: mpsc::Sender<Option<WeatherInfo>>,
    rx: Receiver<Option<WeatherInfo>>,
    in_flight: bool,
    pending: Option<WeatherLocation>,
    last_request: Option<(String, Instant)>,
}

impl Default for WeatherFetcher {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: false,
            pending: None,
            last_request: None,
        }
    }
}

impl WeatherFetcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight
    }

    fn start(&mut self, location: WeatherLocation) -> bool {
        let tx = self.tx.clone();
        let key = location.key();
        let spawn = thread::Builder::new()
            .name("bwliss-weather".to_string())
            .spawn(move || {
                let info = fetch_weather_blocking(&location);
                let _ = tx.send(info);
            });
        if spawn.is_err() {
            return false;
        }
        self.last_request = Some((key, Instant::now()));
        self.in_flight = true;
        true
    }

    /// Requests a fetch now (forced refresh). Queues as pending while busy.
    pub fn request(&mut self, location: &WeatherLocation) -> bool {
        if self.in_flight {
            self.pending = Some(location.clone());
            return true;
        }
        self.start(location.clone())
    }

    /// Requests only when the location key changed or the 15-minute
    /// freshness window expired.
    pub fn ensure_recent(&mut self, location: &WeatherLocation) -> bool {
        if self.in_flight {
            return false;
        }
        if let Some((last_key, at)) = &self.last_request {
            if *last_key == location.key() && at.elapsed() < WEATHER_FRESH_INTERVAL {
                return false;
            }
        }
        self.start(location.clone())
    }

    /// Drains a finished fetch. `Some(None)` is folded into `None` here:
    /// callers only care about a fresh report; failures keep the old cache.
    pub fn poll(&mut self) -> Option<WeatherInfo> {
        let result = match self.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return None,
        };
        self.in_flight = false;
        if let Some(next) = self.pending.take() {
            self.start(next);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "current": {"temperature_2m": 8.4, "relative_humidity_2m": 87.4, "apparent_temperature": 6.2,
            "weather_code": 3, "wind_speed_10m": 18.3, "wind_direction_10m": 12.0, "is_day": 1,
            "precipitation": 0.0, "pressure_msl": 993.2},
        "hourly": {"time": ["2026-12-20T11:00"], "temperature_2m": [7.1], "weather_code": [3],
            "precipitation_probability": [33], "is_day": [1]},
        "daily": {"time": ["2026-12-20"], "weather_code": [3], "temperature_2m_max": [9.4],
            "temperature_2m_min": [5.6], "uv_index_max": [0.2], "sunrise": ["2026-12-20T07:58"],
            "sunset": ["2026-12-20T16:03"], "precipitation_probability_max": [84]}
    }"#;

    #[test]
    fn open_meteo_reply_normalizes_to_lucid_report() {
        let (cache, info) = parse_open_meteo(
            SAMPLE.as_bytes(),
            51.5081,
            -0.1278,
            "London, United Kingdom",
        )
        .expect("sample parses");
        assert_eq!(info.temp_c, 8);
        assert_eq!(info.temp_f, 47);
        assert_eq!(info.feels_c, 6);
        assert_eq!(info.code, 3);
        assert!(info.is_day);
        assert_eq!(info.wind_dir, "N");
        assert_eq!(info.place, "London, United Kingdom");
        assert_eq!(info.days.len(), 1);
        assert_eq!(info.days[0].max_c, 9);
        assert_eq!(info.days[0].pop, 84);
        assert_eq!(info.hours.len(), 1);
        assert_eq!(info.sunrise_minute, Some(7 * 60 + 58));
        // The cache document must round-trip through Lucid's reader.
        let root: serde_json::Value = serde_json::from_str(&cache).unwrap();
        assert_eq!(root["key"], "51.508,-0.128");
        assert!(WeatherInfo::parse_cache(cache.as_bytes()).is_ok());
        assert!(parse_open_meteo(b"{}", 0.0, 0.0, "").is_none());
    }

    #[test]
    fn location_defaults_and_validation_match_lucid_prefs() {
        let empty = WeatherLocation::from_prefs_extra(&serde_json::Map::new());
        assert_eq!(empty.lat, WeatherLocation::DEFAULT_LAT);
        assert_eq!(empty.lon, WeatherLocation::DEFAULT_LON);
        assert!(!empty.gps);

        let mut extra = serde_json::Map::new();
        extra.insert("locationLat".into(), serde_json::Value::from(999.0));
        extra.insert("locationLon".into(), serde_json::Value::from(-0.1278));
        extra.insert(
            "locationLabel".into(),
            serde_json::Value::from("London, United Kingdom"),
        );
        extra.insert("gpsEnabled".into(), serde_json::Value::Bool(true));
        let loc = WeatherLocation::from_prefs_extra(&extra);
        assert_eq!(loc.lat, WeatherLocation::DEFAULT_LAT);
        assert_eq!(loc.lon, -0.1278);
        assert_eq!(loc.place, "London, United Kingdom");
        assert!(loc.gps);
        assert_eq!(loc.key(), "gps");
        assert!(weather_url(loc.lat, loc.lon).contains("forecast_days=7"));
    }

    #[test]
    fn live_open_meteo_fetch_when_requested() {
        if std::env::var("BWLISS_TEST_LIVE_WEATHER").as_deref() != Ok("1") {
            return;
        }
        let loc = WeatherLocation {
            lat: 51.5081,
            lon: -0.1278,
            place: "London, United Kingdom".to_owned(),
            gps: false,
        };
        let info = fetch_weather_blocking(&loc).expect("live fetch succeeds");
        assert!((-80..=60).contains(&info.temp_c));
        assert!(!info.days.is_empty());
    }
}
