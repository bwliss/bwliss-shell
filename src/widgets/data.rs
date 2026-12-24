// SPDX-License-Identifier: LicenseRef-Unknown
//! Media, agenda, GitHub, visualiser, and aggregate widget data models.

use super::*;

// ---------------------------------------------------------------------------
// Media, agenda, GitHub, visualiser data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub art_source: Option<String>,
    pub accent_rgb: Option<[u8; 3]>,
    pub can_previous: bool,
    pub can_next: bool,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: "Unknown track".to_string(),
            artist: String::new(),
            playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            art_source: None,
            accent_rgb: None,
            can_previous: true,
            can_next: true,
        }
    }
}

impl MediaInfo {
    pub fn progress(&self) -> f32 {
        if !self.duration_secs.is_finite()
            || self.duration_secs <= 0.0
            || !self.position_secs.is_finite()
        {
            return 0.0;
        }
        (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgendaEvent {
    pub title: String,
    pub when: DateTime,
    /// Display label such as `15:30`; derived from `when` when empty.
    pub time_label: String,
}

impl AgendaEvent {
    pub fn clock_label(&self, use_24h: bool) -> String {
        if !self.time_label.trim().is_empty() {
            return self.time_label.clone();
        }
        format_clock_minute(
            u16::from(self.when.hour) * 60 + u16::from(self.when.minute),
            use_24h,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubDay {
    pub date: String,
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub count: u32,
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubReport {
    pub user: String,
    pub total: u32,
    pub streak: u32,
    pub longest: u32,
    pub days: Vec<GithubDay>,
    pub stale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubError {
    Invalid,
    NotFound,
    Offline,
    Parse,
}

impl GithubError {
    pub fn message(self, user: &str) -> String {
        match self {
            Self::Invalid => "That isn't a GitHub username".to_string(),
            Self::NotFound => format!("No GitHub user called {user}"),
            Self::Offline => "Can't reach GitHub right now".to_string(),
            Self::Parse => "GitHub didn't answer the way it should".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GithubStatus {
    Loading,
    Error(GithubError),
    Ready(GithubReport),
}

impl Default for GithubStatus {
    fn default() -> Self {
        Self::Loading
    }
}

impl GithubStatus {
    /// Parses the JSON emitted by `github-contributions.py` and applies the
    /// user-match rule from Lucid's GithubWidget.
    pub fn from_answer(bytes: &[u8], expected_user: &str) -> Self {
        if bytes.len() as u64 > MAX_GITHUB_BYTES {
            return Self::Error(GithubError::Parse);
        }
        let Ok(root) = serde_json::from_slice::<Value>(bytes) else {
            return Self::Error(GithubError::Parse);
        };
        if root.get("ok").and_then(Value::as_bool) != Some(true) {
            return Self::Error(match root.get("error").and_then(Value::as_str) {
                Some("invalid") => GithubError::Invalid,
                Some("notfound") => GithubError::NotFound,
                Some("offline") => GithubError::Offline,
                _ => GithubError::Parse,
            });
        }
        let Some(report) = parse_github_ok(&root) else {
            return Self::Error(GithubError::Parse);
        };
        if !expected_user.is_empty() && !report.user.eq_ignore_ascii_case(expected_user) {
            return Self::Loading;
        }
        Self::Ready(report)
    }

    pub fn from_json_for_user(bytes: &[u8], expected_user: &str) -> Self {
        Self::from_answer(bytes, expected_user)
    }
}

pub fn parse_github_ok(root: &Value) -> Option<GithubReport> {
    let user = root.get("user")?.as_str()?.trim().to_string();
    if user.is_empty() {
        return None;
    }
    let mut days = Vec::new();
    let mut summed_total = 0u32;
    if let Some(list) = root.get("days").and_then(Value::as_array) {
        for entry in list.iter().take(MAX_GITHUB_DAYS) {
            let Some(parts) = entry.as_array() else {
                continue;
            };
            let Some(date) = parts.first().and_then(Value::as_str) else {
                continue;
            };
            let Some((year, month, day)) = parse_iso_date(date) else {
                continue;
            };
            let count = parts
                .get(1)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.max(0.0).min(f64::from(u32::MAX)) as u32)
                .unwrap_or(0);
            let level = parts
                .get(2)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 4.0).round() as u8)
                .unwrap_or_else(|| level_for_count(count));
            summed_total = summed_total.saturating_add(count);
            days.push(GithubDay {
                date: date.to_string(),
                year,
                month,
                day,
                count,
                level: level.min(4),
            });
        }
    }
    let total = root
        .get("total")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v.max(0.0).min(f64::from(u32::MAX)) as u32)
        .unwrap_or(summed_total);
    let streak = root
        .get("streak")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v.max(0.0).min(f64::from(u32::MAX)) as u32)
        .unwrap_or(0);
    let longest = root
        .get("longest")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v.max(0.0).min(f64::from(u32::MAX)) as u32)
        .unwrap_or(0);
    let stale = root.get("stale").and_then(Value::as_bool).unwrap_or(false);
    Some(GithubReport {
        user,
        total,
        streak,
        longest,
        days,
        stale,
    })
}

pub fn level_for_count(count: u32) -> u8 {
    match count {
        0 => 0,
        1 | 2 => 1,
        3..=5 => 2,
        6..=8 => 3,
        _ => 4,
    }
}

impl GithubReport {
    pub fn parse_answer(bytes: &[u8]) -> Result<Self, GithubError> {
        if bytes.len() as u64 > MAX_GITHUB_BYTES {
            return Err(GithubError::Parse);
        }
        let root: Value = serde_json::from_slice(bytes).map_err(|_| GithubError::Parse)?;
        if root.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(match root.get("error").and_then(Value::as_str) {
                Some("invalid") => GithubError::Invalid,
                Some("notfound") => GithubError::NotFound,
                Some("offline") => GithubError::Offline,
                _ => GithubError::Parse,
            });
        }
        parse_github_ok(&root).ok_or(GithubError::Parse)
    }

    pub fn load_from(path: &Path) -> Result<Self, GithubError> {
        let bytes = read_bounded(path, MAX_GITHUB_BYTES).map_err(|_| GithubError::Parse)?;
        Self::parse_answer(&bytes)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryInfo {
    pub percent: u8,
    pub charging: bool,
    pub state: BatteryState,
    /// Minutes to empty (discharging) or full (charging), when reported.
    pub minutes_left: Option<u32>,
    pub rate_w: f32,
    pub health_percent: Option<f32>,
    pub capacity_wh: f32,
    pub present: bool,
    /// Other batteries beside the computer's (devices variant).
    pub devices: Vec<BatteryDevice>,
}

impl Default for BatteryInfo {
    fn default() -> Self {
        Self {
            percent: 0,
            charging: false,
            state: BatteryState::Unknown,
            minutes_left: None,
            rate_w: 0.0,
            health_percent: None,
            capacity_wh: 0.0,
            present: false,
            devices: Vec::new(),
        }
    }
}

impl BatteryInfo {
    pub fn fraction(&self) -> f32 {
        self.percent as f32 / 100.0
    }

    pub fn is_low(&self, warn_low: bool) -> bool {
        warn_low
            && self.present
            && !self.charging
            && self.state != BatteryState::PendingCharge
            && self.percent <= 20
    }

    pub fn time_text(&self, show_time: bool) -> String {
        if !show_time || !self.present {
            return String::new();
        }
        if !self.charging && self.state != BatteryState::Discharging {
            return String::new();
        }
        battery_time_text(self.minutes_left, self.charging)
    }

    /// The `[(label, value)]` stat columns of Lucid's detail variant
    /// (time, draw rate, capacity, health; at most three, STATE fallback).
    pub fn stats(&self, show_time: bool) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let time = self.time_text(show_time);
        if !time.is_empty() && time != "estimating…" {
            let label = if self.charging {
                "UNTIL FULL"
            } else {
                "REMAINING"
            };
            let value = time.replace(" to full", "").replace(" left", "");
            out.push((label, value));
        }
        if self.rate_w > 0.05 {
            out.push((
                if self.charging {
                    "CHARGING AT"
                } else {
                    "DRAWING"
                },
                format!("{:.1} W", self.rate_w),
            ));
        }
        if self.capacity_wh > 0.0 {
            out.push(("CAPACITY", format!("{:.1} Wh", self.capacity_wh)));
        }
        if let Some(health) = self.health_percent {
            out.push(("HEALTH", format!("{}%", health.round() as i64)));
        }
        if out.is_empty() {
            out.push(("STATE", self.state.label().to_string()));
        }
        out.truncate(3);
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisualiserData {
    /// Normalised 0..1 bands, bass first.
    pub levels: Vec<f32>,
    /// False when CAVA reported no motion for long enough to fade.
    pub active: bool,
    /// True briefly after a card is placed, so a silent visualiser still shows.
    pub fresh: bool,
}

impl Default for VisualiserData {
    fn default() -> Self {
        Self {
            levels: Vec::new(),
            active: false,
            fresh: false,
        }
    }
}

pub fn visualiser_bar_count(width: f32, density: Density) -> usize {
    if !width.is_finite() || width <= 0.0 {
        return VISUALISER_MIN_BANDS;
    }
    let want = (width / density.slot_period()).round() as i64;
    want.clamp(VISUALISER_MIN_BANDS as i64, VISUALISER_MAX_BANDS as i64) as usize
}

/// Folds an arbitrary number of CAVA bands into `count` bands, taking the peak
/// of each range, and folds missing levels to zero.
pub fn fold_visualiser_levels(source: &[f32], count: usize) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let mut out = vec![0.0f32; count];
    if source.is_empty() {
        return out;
    }
    if source.len() == count {
        for (dst, src) in out.iter_mut().zip(source) {
            *dst = if src.is_finite() {
                src.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        return out;
    }
    let n = source.len();
    for (i, dst) in out.iter_mut().enumerate() {
        let from = (i * n) / count;
        let to = (((i + 1) * n) / count).max(from + 1).min(n);
        let mut peak = 0.0f32;
        for value in &source[from..to] {
            if value.is_finite() {
                peak = peak.max(value.clamp(0.0, 1.0));
            }
        }
        *dst = peak;
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetData {
    pub now: DateTime,
    pub weather: Option<WeatherInfo>,
    pub media: Option<MediaInfo>,
    pub media_art_tint: bool,
    pub system: SystemInfo,
    pub visualiser: VisualiserData,
    pub github: GithubStatus,
    pub battery: Option<BatteryInfo>,
    pub use_24h: bool,
    pub use_celsius: bool,
    pub week_starts_monday: bool,
    pub agenda_marks: Vec<DateMark>,
    pub agenda_events: Vec<AgendaEvent>,
    pub agenda_next: Option<AgendaEvent>,
    // --- kinds added for full Lucid parity (all default-empty) ---
    pub network: Option<NetworkInfo>,
    pub thermal: ThermalInfo,
    pub toggles: Vec<ToggleInfo>,
    pub phone: Option<PhoneInfo>,
    pub games: Vec<GameInfo>,
    pub games_found: bool,
    /// Game id just asked to start (Lucid `launchingId`, ~6s); painters
    /// show the play badge / "Starting…" while it is set. Set by the
    /// launch path, not by painters.
    pub games_launching: Option<String>,
    pub shortcuts: Vec<ShortcutApp>,
    pub timer: TimerInfoData,
    pub lyrics: Option<crate::status::Lyrics>,
    pub lyrics_synced: bool,
    pub photos: Vec<PhotoItem>,
    pub fetch: Option<FetchInfo>,
    /// Unix milliseconds at paint time (stopwatch hundredths, note age).
    pub frame_ms: u64,
}

impl Default for WidgetData {
    fn default() -> Self {
        Self {
            now: DateTime::default(),
            weather: None,
            media: None,
            media_art_tint: true,
            system: SystemInfo::default(),
            visualiser: VisualiserData::default(),
            github: GithubStatus::Loading,
            battery: None,
            use_24h: false,
            use_celsius: true,
            week_starts_monday: true,
            agenda_marks: Vec::new(),
            agenda_events: Vec::new(),
            agenda_next: None,
            network: None,
            thermal: ThermalInfo::default(),
            toggles: Vec::new(),
            phone: None,
            games: Vec::new(),
            games_found: false,
            games_launching: None,
            shortcuts: Vec::new(),
            timer: TimerInfoData::default(),
            lyrics: None,
            lyrics_synced: false,
            photos: Vec::new(),
            fetch: None,
            frame_ms: 0,
        }
    }
}

impl WidgetData {
    pub fn at(now: DateTime) -> Self {
        Self {
            now,
            ..Self::default()
        }
    }

    pub fn refresh_now_utc(&mut self) {
        self.now = DateTime::unix_now_utc();
    }

    /// Updates `now` in the desktop's local timezone (used by live wiring).
    pub fn refresh_now_local(&mut self) {
        self.now = now_local();
    }

    /// Applies external bar values (for example from a shared visualiser
    /// stream) without coupling the model to the audio backend.
    pub fn apply_visualiser(&mut self, data: VisualiserData) -> bool {
        if self.visualiser == data {
            false
        } else {
            self.visualiser = data;
            true
        }
    }

    /// Normalises and stores raw 0..1 levels; `active` also marks the bars live.
    pub fn set_visualiser_levels(&mut self, levels: &[f32], active: bool) -> bool {
        let clamped: Vec<f32> = levels
            .iter()
            .take(VISUALISER_MAX_BANDS)
            .map(|v| {
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        let moving = active || clamped.iter().any(|v| *v > 0.015);
        let next = VisualiserData {
            levels: clamped,
            active: moving,
            fresh: self.visualiser.fresh,
        };
        if self.visualiser == next {
            false
        } else {
            self.visualiser = next;
            true
        }
    }

    /// What the second line of the Glance widget says, first match wins:
    /// upcoming agenda event, playing media, low battery, sunrise/sunset, rain.
    pub fn glance_context(&self) -> Option<(&'static str, String)> {
        if let Some(event) = &self.agenda_next {
            let diff = event
                .when
                .naive_unix_seconds()
                .saturating_sub(self.now.naive_unix_seconds());
            if diff > 0 && diff < 12 * 3600 {
                let mins = ((diff + 30) / 60).max(1);
                let tail = if mins < 60 {
                    format!("in {mins} min")
                } else {
                    event.clock_label(self.use_24h)
                };
                return Some(("event", format!("{} · {}", event.title, tail)));
            }
        }
        if let Some(media) = &self.media {
            if media.playing && !media.title.trim().is_empty() {
                let text = if media.artist.trim().is_empty() {
                    media.title.trim().to_string()
                } else {
                    format!("{} · {}", media.title.trim(), media.artist.trim())
                };
                return Some(("music_note", text));
            }
        }
        if let Some(battery) = &self.battery {
            // Lucid: only a present battery that is actually discharging.
            if battery.present
                && battery.state == BatteryState::Discharging
                && battery.percent <= 20
            {
                return Some((
                    "battery_alert",
                    format!("{}% battery left", battery.percent),
                ));
            }
        }
        if let Some(weather) = &self.weather {
            let now_min = self.now.minutes_of_day() as i64;
            if let Some(rise) = weather.sunrise_minute {
                let rise = i64::from(rise);
                if now_min < rise && rise - now_min < 6 * 60 {
                    return Some((
                        "wb_twilight",
                        format!("Sunrise {}", format_clock_minute(rise as u16, self.use_24h)),
                    ));
                }
            }
            if let Some(set) = weather.sunset_minute {
                let set = i64::from(set);
                if now_min < set {
                    return Some((
                        "wb_twilight",
                        format!("Sunset {}", format_clock_minute(set as u16, self.use_24h)),
                    ));
                }
            }
            if weather.pop >= 40 {
                return Some(("umbrella", format!("{}% chance of rain today", weather.pop)));
            }
        }
        None
    }
}
