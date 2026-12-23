// SPDX-License-Identifier: LicenseRef-Unknown
//! Data models and pure helpers for the remaining Lucid widget kinds
//! (battery detail, thermal, network, toggles, lyrics helpers, games,
//! shortcuts, weather detail, sun, notes, todo, palette, phone, timer,
//! photo, fetch and day-progress). Live wiring fills these from the
//! existing status/sampler/dock sources; every parser here is pure.

use super::*;

// ---------------------------------------------------------------------------
// Battery detail
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatteryState {
    Charging,
    #[default]
    Unknown,
    Discharging,
    Full,
    PendingCharge,
    Empty,
}

impl BatteryState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Charging => "Charging",
            Self::Discharging => "On battery",
            Self::Full => "Fully charged",
            Self::PendingCharge => "Plugged in",
            Self::Empty => "Empty",
            Self::Unknown => "On battery",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryDevice {
    pub name: String,
    pub glyph: &'static str,
    pub fraction: f32,
    pub plugged: bool,
}

/// Lucid's eight-step battery glyph for a charge level.
pub fn battery_level_glyph(fraction: f32, charging: bool, full: bool) -> &'static str {
    if charging {
        return "battery_charging_full";
    }
    if full {
        return "battery_full";
    }
    let steps = [
        "battery_0_bar",
        "battery_1_bar",
        "battery_2_bar",
        "battery_3_bar",
        "battery_4_bar",
        "battery_5_bar",
        "battery_6_bar",
        "battery_full",
    ];
    let idx = (fraction.clamp(0.0, 1.0) * 8.0).floor() as usize;
    steps[idx.min(7)]
}

/// `1 h 5 m left` / `25 m to full`, or `estimating…` when no estimate yet.
pub fn battery_time_text(minutes: Option<u32>, charging: bool) -> String {
    match minutes {
        None => "estimating…".to_string(),
        Some(m) => {
            let body = if m >= 60 {
                format!("{} h {} m", m / 60, m % 60)
            } else {
                format!("{m} m")
            };
            if charging {
                format!("{body} to full")
            } else {
                format!("{body} left")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Progress (day / week / month / year elapsed)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressSpan {
    #[default]
    Day,
    Week,
    Month,
    Year,
}

impl ProgressSpan {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "week" => Self::Week,
            "month" => Self::Month,
            "year" => Self::Year,
            _ => Self::Day,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
        }
    }
}

/// Fraction of the span containing `now` that has elapsed, `0..=1`.
/// Time-of-day counts for day/week/month/year, matching Lucid's
/// continuous ProgressWidget (its `doy` day index plus the day fraction).
pub fn progress_fraction(now: DateTime, span: ProgressSpan, monday_first: bool) -> f32 {
    let day_frac = (now.hour as f32 * 3600.0 + now.minute as f32 * 60.0 + now.second as f32)
        / 86400.0;
    match span {
        ProgressSpan::Day => day_frac.clamp(0.0, 1.0),
        ProgressSpan::Week => {
            let wd = now.weekday() as f32; // Monday = 0
            let idx = if monday_first { wd } else { (wd + 1.0) % 7.0 };
            ((idx + day_frac) / 7.0).clamp(0.0, 1.0)
        }
        ProgressSpan::Month => {
            let days = days_in_month(now.year, now.month) as f32;
            (((now.day - 1) as f32 + day_frac) / days).clamp(0.0, 1.0)
        }
        ProgressSpan::Year => {
            let jan1 = days_from_civil(now.year, 1, 1);
            let today = days_from_civil(now.year, now.month, now.day);
            let total = if is_leap_year(now.year) { 366.0 } else { 365.0 };
            (((today - jan1) as f32 + day_frac) / total).clamp(0.0, 1.0)
        }
    }
}

/// Whole days elapsed in the year (0-based, Lucid's `doy`) and total days.
pub fn year_day_index(now: DateTime) -> (usize, usize) {
    let doy = (days_from_civil(now.year, now.month, now.day)
        - days_from_civil(now.year, 1, 1)) as usize;
    let total = if is_leap_year(now.year) { 366 } else { 365 };
    (doy, total)
}

/// Lucid `pctOf`: floored percent of a span.
pub fn progress_pct_floor(frac: f32) -> i64 {
    (frac.clamp(0.0, 1.0) * 100.0).floor() as i64
}

/// Lucid `title(kind)` for the bars face.
pub fn progress_title(now: DateTime, span: ProgressSpan) -> String {
    match span {
        ProgressSpan::Day => "Today".to_string(),
        ProgressSpan::Week => "This week".to_string(),
        ProgressSpan::Month => month_name(now.month).to_string(),
        ProgressSpan::Year => now.year.to_string(),
    }
}

/// Lucid `of(kind)` for the ring centre.
pub fn progress_of_text(now: DateTime, span: ProgressSpan) -> String {
    match span {
        ProgressSpan::Day => "of the day".to_string(),
        ProgressSpan::Week => "of the week".to_string(),
        ProgressSpan::Month => format!("of {}", month_name(now.month)),
        ProgressSpan::Year => format!("of {}", now.year),
    }
}

/// End of the span containing `now`, as a naive day count (Lucid `bounds`).
fn progress_span_end_days(now: DateTime, span: ProgressSpan, monday_first: bool) -> i64 {
    let today = days_from_civil(now.year, now.month, now.day);
    match span {
        ProgressSpan::Day => today + 1,
        ProgressSpan::Week => {
            let wd = now.weekday() as i64; // Monday = 0
            let back = if monday_first { wd } else { (wd + 1) % 7 };
            today - back + 7
        }
        ProgressSpan::Month => {
            let (y, m) = if now.month >= 12 {
                (now.year + 1, 1)
            } else {
                (now.year, now.month + 1)
            };
            days_from_civil(y, m, 1)
        }
        ProgressSpan::Year => days_from_civil(now.year + 1, 1, 1),
    }
}

/// Lucid `remaining(kind)`: "45 min left", "2 h 5 min left", "3 days left".
pub fn progress_remaining(now: DateTime, span: ProgressSpan, monday_first: bool) -> String {
    let end_secs = progress_span_end_days(now, span, monday_first) * 86_400;
    let mins = ((end_secs - now.naive_unix_seconds()).max(0) / 60).max(0);
    if mins < 60 {
        format!("{mins} min left")
    } else if mins < 1440 {
        let h = mins / 60;
        let m = mins % 60;
        if m > 0 {
            format!("{h} h {m} min left")
        } else {
            format!("{h} h left")
        }
    } else {
        let d = mins / 1440;
        if d == 1 {
            "1 day left".to_string()
        } else {
            format!("{d} days left")
        }
    }
}

/// Zero-based month (0 = January) of the year-day at `index`.
pub fn month_of_year_day(year: i32, index: usize) -> u8 {
    let mut rest = index as i64;
    for month in 1..=12u8 {
        let n = i64::from(days_in_month(year, month));
        if rest < n {
            return month - 1;
        }
        rest -= n;
    }
    11
}

// ---------------------------------------------------------------------------
// Sun
// ---------------------------------------------------------------------------

pub fn wrap_minutes(value: i32) -> i32 {
    value.rem_euclid(1440)
}

/// Sun position for `now_min` between `rise` and `set` (minutes of day):
/// `day_pos` 0..1 across the lit arc, `up` whether the sun is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunPosition {
    pub up: bool,
    pub day_pos: f32,
    pub next_is_sunset: bool,
    pub next_at: u16,
    pub next_in_min: u16,
}

pub fn sun_position(now_min: u16, rise: u16, set: u16, tomorrow_rise: u16) -> SunPosition {
    let now = i32::from(now_min);
    let rise = i32::from(rise);
    let set = i32::from(set);
    let day_len = wrap_minutes(set - rise);
    let since_rise = wrap_minutes(now - rise);
    let up = day_len > 0 && since_rise < day_len;
    let day_pos = if up && day_len > 0 {
        since_rise as f32 / day_len as f32
    } else {
        0.0
    };
    let (next_at, next_is_sunset) = if up {
        (set, true)
    } else if now < rise {
        (rise, false)
    } else {
        (i32::from(tomorrow_rise), false)
    };
    SunPosition {
        up,
        day_pos,
        next_is_sunset,
        next_at: next_at.rem_euclid(1440) as u16,
        next_in_min: wrap_minutes(next_at - now) as u16,
    }
}

/// Lucid `span(min)`: "45 min", "2 h" or "2 h 5 min" (no zero minutes).
pub fn sun_span(minutes: u16) -> String {
    let h = minutes / 60;
    let m = minutes % 60;
    if h == 0 {
        format!("{m} min")
    } else if m == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {m} min")
    }
}

/// `2 h 5 m` / `25 m` countdown text for the next sun event.
pub fn sun_countdown(minutes: u16) -> String {
    if minutes >= 60 {
        format!("{} h {} m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} m")
    }
}

// ---------------------------------------------------------------------------
// Thermal
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct FanInfo {
    pub name: String,
    pub rpm: f32,
    /// Reported `fanN_max` ceiling when the hwmon chip exposes one
    /// (0 = unknown; Lucid then scales by the fastest seen, floored
    /// at 4000 rpm).
    pub peak_rpm: f32,
}

impl FanInfo {
    /// Lucid per-fan level: rpm over its own peak.
    pub fn level(&self) -> f32 {
        let top = if self.peak_rpm > 0.0 {
            self.peak_rpm.max(self.rpm)
        } else {
            self.rpm.max(4000.0)
        };
        if top > 0.0 {
            (self.rpm / top).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThermalInfo {
    pub gpu_name: String,
    pub gpu_temp_c: Option<f32>,
    pub gpu_load: Option<f32>,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub gpu_power_w: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub fans: Vec<FanInfo>,
}

impl ThermalInfo {
    pub fn from_system(info: &SystemInfo) -> Self {
        Self {
            gpu_name: String::new(),
            gpu_temp_c: info.gpu_temp_c,
            gpu_load: info.gpu,
            vram_used_gb: 0.0,
            vram_total_gb: 0.0,
            gpu_power_w: None,
            cpu_temp_c: info.temp_c,
            fans: info.fans.clone(),
        }
    }

    pub fn has_gpu(&self) -> bool {
        self.gpu_temp_c.is_some() || self.gpu_load.is_some()
    }

    /// Mean of the per-fan levels (Lucid's rings fan arc).
    pub fn fan_level(&self) -> f32 {
        if self.fans.is_empty() {
            return 0.0;
        }
        let mean: f32 = self.fans.iter().map(|f| f.level()).sum::<f32>() / self.fans.len() as f32;
        mean.clamp(0.0, 1.0)
    }

    pub fn fan_rpm(&self) -> f32 {
        if self.fans.is_empty() {
            return 0.0;
        }
        self.fans.iter().map(|f| f.rpm).sum::<f32>() / self.fans.len() as f32
    }
}

/// Parses one hwmon fan line of the form `label|fan1_input|rpm` files are
/// read by the sampler; this pure helper parses a `name=rpm` sample line.
pub fn parse_fan_sample(line: &str) -> Option<FanInfo> {
    let (name, rpm) = line.split_once('=')?;
    let rpm = rpm.trim().parse::<f32>().ok()?;
    if !rpm.is_finite() || rpm < 0.0 {
        return None;
    }
    Some(FanInfo {
        name: bounded_text(name.trim(), 32),
        rpm,
        peak_rpm: 0.0,
    })
}

// ---------------------------------------------------------------------------
// Network detail
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetworkInfo {
    pub connection: String,
    pub wifi: bool,
    pub signal: Option<u8>,
    pub address: String,
    pub gateway: String,
    pub link_label: String,
    pub vpn: String,
    pub internet: String,
}

impl NetworkInfo {
    pub fn online(&self) -> bool {
        !self.connection.is_empty()
    }
}

/// Lucid NetworkWidget `rate()`: bytes/s rendered as MB/s or Mbit/s.
pub fn format_network_rate(bytes_per_sec: f32, bits: bool) -> String {
    let base = if bits { 1000.0 } else { 1024.0 };
    let units: [&str; 4] = if bits {
        ["b/s", "kb/s", "Mb/s", "Gb/s"]
    } else {
        ["B/s", "KB/s", "MB/s", "GB/s"]
    };
    let mut v = if bits {
        bytes_per_sec.max(0.0) * 8.0
    } else {
        bytes_per_sec.max(0.0)
    };
    let mut i = 0usize;
    while v >= base && i < units.len() - 1 {
        v /= base;
        i += 1;
    }
    if i > 0 && v < 10.0 {
        format!("{v:.1} {}", units[i])
    } else {
        format!("{} {}", v.round() as i64, units[i])
    }
}

// ---------------------------------------------------------------------------
// Quick toggles
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ToggleInfo {
    pub key: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub on: bool,
    pub state: String,
}

pub fn toggle_set_keys(set: &str) -> &'static [&'static str] {
    match set {
        "evening" => &["dark", "nightlight", "dnd", "awake"],
        "sound" => &["sound", "mic", "bluetooth", "dnd"],
        _ => &["wifi", "bluetooth", "dnd", "awake"],
    }
}

pub fn toggle_label(key: &str) -> &'static str {
    match key {
        "wifi" => "Wi-Fi",
        "bluetooth" => "Bluetooth",
        "dnd" => "Do not disturb",
        "awake" => "Keep awake",
        "dark" => "Dark theme",
        "nightlight" => "Night light",
        "sound" => "Sound",
        "mic" => "Microphone",
        _ => "",
    }
}

// ---------------------------------------------------------------------------
// Todo (stored as JSON [{"t":..,"d":..}] in the `items` opt, Lucid format)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodoItem {
    pub text: String,
    pub done: bool,
}

pub const MAX_TODO_ITEMS: usize = 200;
pub const MAX_TODO_TEXT: usize = 500;

pub fn parse_todo_items(raw: &str) -> Vec<TodoItem> {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(list) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in list.iter().take(MAX_TODO_ITEMS) {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let text = obj
            .get("t")
            .and_then(Value::as_str)
            .map(|s| bounded_text(s, MAX_TODO_TEXT))
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let done = obj.get("d").and_then(Value::as_bool).unwrap_or(false);
        out.push(TodoItem { text, done });
    }
    out
}

/// Serialises back to Lucid's exact `items` string format.
pub fn todo_items_to_opt(items: &[TodoItem]) -> String {
    // Manual build: Lucid's exact `{"t":...,"d":...}` key order (serde's
    // Map would sort keys alphabetically without preserve_order).
    let parts: Vec<String> = items
        .iter()
        .take(MAX_TODO_ITEMS)
        .map(|it| {
            format!(
                "{{\"t\":{},\"d\":{}}}",
                serde_json::to_string(&it.text).unwrap_or_else(|_| "\"\"".into()),
                it.done
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

impl TodoItem {
    pub fn done_count(items: &[TodoItem]) -> usize {
        items.iter().filter(|it| it.done).count()
    }

    /// First open item with its index in the full list.
    pub fn next_up(items: &[TodoItem]) -> Option<(usize, &str)> {
        items
            .iter()
            .enumerate()
            .find(|(_, it)| !it.done)
            .map(|(i, it)| (i, it.text.as_str()))
    }

    /// Rows to show, each carrying its index in the full list so a duplicate
    /// title cannot toggle its twin (Lucid's `shown`).
    pub fn shown(items: &[TodoItem], hide_done: bool) -> Vec<(usize, &TodoItem)> {
        items
            .iter()
            .enumerate()
            .filter(|(_, it)| !(hide_done && it.done))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Notes helpers
// ---------------------------------------------------------------------------

pub fn note_word_count(text: &str) -> usize {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        0
    } else {
        trimmed.split_whitespace().count()
    }
}

/// Lucid NotesWidget `ago()`: relative edit time from epoch milliseconds.
pub fn note_edited_ago(edited_ms: u64, now_ms: u64) -> String {
    if edited_ms == 0 || now_ms <= edited_ms {
        return String::new();
    }
    let secs = (now_ms - edited_ms) / 1000;
    if secs < 60 {
        "edited just now".to_string()
    } else if secs < 3600 {
        format!("edited {} min ago", secs / 60)
    } else if secs < 86400 {
        format!("edited {} h ago", secs / 3600)
    } else {
        // `edited d MMM` needs a civil date; the painters pass formatted
        // text for the long form, this stays deterministic for tests.
        format!("edited {} d ago", secs / 86400)
    }
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaletteRole {
    pub name: &'static str,
    pub rgb: [u8; 3],
    pub on_rgb: [u8; 3],
    pub shape: &'static str,
}

pub const PALETTE_TONES: [f32; 10] = [95.0, 90.0, 80.0, 70.0, 60.0, 50.0, 40.0, 30.0, 20.0, 10.0];
pub const PALETTE_SCHEME_STEPS: [f32; 5] = [75.0, 62.0, 50.0, 38.0, 28.0];

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

// ---------------------------------------------------------------------------
// Phone (KDE Connect model; live pairing is not wired, see limitations)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhoneInfo {
    pub name: String,
    pub connected: bool,
    pub is_tablet: bool,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub signal_type: String,
    pub signal_strength: Option<u8>,
    pub media_title: String,
    pub media_artist: String,
    pub media_playing: bool,
}

impl PhoneInfo {
    pub fn glyph(&self) -> &'static str {
        if self.is_tablet {
            "tablet_android"
        } else {
            "smartphone"
        }
    }

    /// Lucid `statusLine`: "Connected · 5G · charging" (bits joined).
    pub fn status_line(&self) -> String {
        if !self.connected {
            return String::new();
        }
        let mut bits = vec!["Connected"];
        if !self.signal_type.is_empty() {
            bits.push(self.signal_type.as_str());
        }
        if self.battery_charging {
            bits.push("charging");
        }
        bits.join(" · ")
    }
}

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimerInfoData {
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub running: bool,
    pub done: bool,
    pub stopwatch_ms: u64,
    pub stopwatch_running: bool,
    pub pomo_remaining_ms: u64,
    pub pomo_total_ms: u64,
    pub pomo_focus: bool,
    pub pomo_round: u8,
    pub pomo_rounds: u8,
}

pub fn parse_timer_presets(raw: &str) -> Vec<u32> {
    let mut out: Vec<u32> = raw
        .split(',')
        .filter_map(|part| part.trim().parse::<u32>().ok())
        .filter(|m| *m > 0 && *m <= 24 * 60)
        .collect();
    out.dedup();
    if out.is_empty() {
        vec![1, 5, 10, 25]
    } else {
        out.truncate(6);
        out
    }
}

/// `1:05` / `25:00` countdown text (Lucid Chrono style: no hour rollover).
pub fn format_countdown_ms(ms: u64) -> String {
    let total_secs = (ms + 999) / 1000;
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}

/// `1:23.45` stopwatch text with hundredths.
pub fn format_stopwatch_ms(ms: u64) -> String {
    let secs = ms / 1000;
    let hundredths = (ms % 1000) / 10;
    format!(
        "{}:{:02}.{:02}",
        secs / 60,
        secs % 60,
        hundredths
    )
}

// ---------------------------------------------------------------------------
// Photo frame
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoItem {
    pub path: PathBuf,
    pub modified_secs: i64,
}

pub const MAX_PHOTOS: usize = 512;
pub const MAX_PHOTO_SCAN_BYTES: u64 = 64 * 1024;

/// Scans `folder` (non-recursive, like Lucid's FolderListModel) for images,
/// oldest-modified first (Lucid sorts by time ascending).
pub fn scan_photos(folder: &Path) -> Vec<PhotoItem> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let lower = ext.to_ascii_lowercase();
        if !matches!(lower.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            continue;
        }
        let modified_secs = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        out.push(PhotoItem {
            path,
            modified_secs,
        });
        if out.len() >= MAX_PHOTOS {
            break;
        }
    }
    out.sort_by_key(|p| p.modified_secs);
    out
}

/// Which photo shows at `now_secs`: rotates every `every_minutes` when > 0,
/// otherwise always the first. Deterministic rotation instead of Lucid's
/// random shuffle so frames are stable across repaints.
pub fn photo_pick(count: usize, now_secs: i64, every_minutes: u32) -> usize {
    if count == 0 {
        return 0;
    }
    if every_minutes == 0 {
        return 0;
    }
    let step = (now_secs.max(0) as u64) / (u64::from(every_minutes) * 60);
    (step as usize) % count
}

/// `18 December 2026` caption (Lucid frame chip / polaroid date).
pub fn photo_date_label(modified_secs: i64) -> String {
    if modified_secs <= 0 {
        return String::new();
    }
    let dt = DateTime::from_unix(modified_secs, 0);
    format!(
        "{} {} {}",
        dt.day,
        dt.month_name(),
        dt.year
    )
}

pub fn photo_folder(source: &str) -> Option<PathBuf> {
    let home = home_dir()?;
    match source {
        "wallpapers" => {
            // Bwliss keeps wallpapers under the same XDG pictures dir by
            // default; the configured dir wins when set via env override.
            if let Some(dir) = std::env::var_os("BWLISS_WALLPAPER_DIR") {
                let path = PathBuf::from(dir);
                if path.is_absolute() {
                    return Some(path);
                }
            }
            Some(home.join("Pictures/Wallpapers"))
        }
        "screenshots" => Some(home.join("Pictures/Screenshots")),
        _ => Some(home.join("Pictures")),
    }
}

// ---------------------------------------------------------------------------
// Games (Steam library, ported from Lucid's steam-library.py semantics)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub last_played: u64,
    pub playtime_minutes: u64,
    pub capsule: String,
    pub header: String,
    pub hero: String,
    pub logo: String,
}

pub fn games_ordered(games: &[GameInfo], by_name: bool) -> Vec<GameInfo> {
    let mut out: Vec<GameInfo> = games.to_vec();
    if by_name {
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    } else {
        out.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
    out
}

/// Minimal VDF tokenizer matching steam-library.py's `parse_vdf`:
/// nested `"key" "value"` / `"key" { ... }` maps with lower-cased keys.
pub fn parse_vdf_flat(text: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let mut key: Option<String> = None;
    for token in vdf_tokens(text) {
        if token == "{" || token == "}" {
            key = None;
        } else if let Some(k) = key.take() {
            out.insert(k.to_ascii_lowercase(), token.replace("\\\\", "\\"));
        } else {
            key = Some(token);
        }
    }
    out
}

/// Every value stored under `want` (case-insensitive), in file order —
/// libraryfolders.vdf repeats `path` per library.
pub fn vdf_all_values(text: &str, want: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut key: Option<String> = None;
    for token in vdf_tokens(text) {
        if token == "{" || token == "}" {
            key = None;
        } else if let Some(k) = key.take() {
            if k.eq_ignore_ascii_case(want) {
                out.push(token.replace("\\\\", "\\"));
            }
        } else {
            key = Some(token);
        }
    }
    out
}

fn vdf_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut token = String::new();
                let mut escaped = false;
                for nc in chars.by_ref() {
                    if escaped {
                        token.push(nc);
                        escaped = false;
                    } else if nc == '\\' {
                        escaped = true;
                    } else if nc == '"' {
                        break;
                    } else {
                        token.push(nc);
                    }
                }
                out.push(token);
            }
            '{' | '}' => out.push(c.to_string()),
            '/' if chars.peek() == Some(&'/') => {
                for nc in chars.by_ref() {
                    if nc == '\n' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn steam_is_tool(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.starts_with("proton")
        || lower.starts_with("steam linux runtime")
        || lower.starts_with("steamworks common redistributables")
        || lower.starts_with("steamvr")
}

pub fn parse_appmanifest(text: &str) -> Option<GameInfo> {
    let fields = parse_vdf_flat(text);
    let id = fields.get("appid")?.clone();
    let name = fields.get("name")?.clone();
    let flags: u64 = fields
        .get("stateflags")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if id.is_empty() || name.trim().is_empty() || flags & 4 == 0 || steam_is_tool(&name) {
        return None;
    }
    Some(GameInfo {
        id,
        name: bounded_text(&name, 128),
        ..GameInfo::default()
    })
}

/// Scans the first Steam root that has a `steamapps` dir (native, then
/// flatpak), mirroring steam-library.py's root search. Returns
/// `(found_steam, games)` sorted most-recent-first.
pub fn scan_steam_library() -> (bool, Vec<GameInfo>) {
    let Some(home) = home_dir() else {
        return (false, Vec::new());
    };
    let roots = [
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    let mut seen_roots = Vec::new();
    let mut root_chosen: Option<PathBuf> = None;
    for root in &roots {
        if !root.join("steamapps").is_dir() {
            continue;
        }
        let real = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if seen_roots.contains(&real) {
            continue;
        }
        seen_roots.push(real);
        root_chosen = Some(root.clone());
        break;
    }
    let Some(root) = root_chosen else {
        return (false, Vec::new());
    };

    // library folders: root plus every `path` in libraryfolders.vdf
    let mut libraries = vec![root.clone()];
    if let Some(text) = read_text_bounded(&root.join("steamapps/libraryfolders.vdf"), 256 * 1024) {
        for path in vdf_all_values(&text, "path") {
            let candidate = PathBuf::from(path);
            if !libraries.contains(&candidate) {
                libraries.push(candidate);
            }
        }
    }

    // last-played history across users (latest wins)
    let mut history: std::collections::HashMap<String, (u64, u64)> =
        std::collections::HashMap::new();
    let userdata = root.join("userdata");
    if let Ok(users) = std::fs::read_dir(&userdata) {
        for user in users.flatten() {
            let cfg = user.path().join("config/localconfig.vdf");
            let Some(text) = read_text_bounded(&cfg, 1024 * 1024) else {
                continue;
            };
            // Per-app maps are flattened away by the flat parser; recover
            // (lastplayed, playtime) pairs by scanning tokens sequentially:
            // the appid key sits two tokens before its "lastplayed" entry.
            let tokens = vdf_tokens(&text);
            let mut i = 0usize;
            while i + 2 < tokens.len() {
                if tokens[i].eq_ignore_ascii_case("lastplayed") {
                    if let (Ok(last), Some(appid)) = (
                        tokens[i + 1].parse::<u64>(),
                        tokens.get(i.wrapping_sub(2)).filter(|t| {
                            t.chars().all(|c| c.is_ascii_digit()) && !t.is_empty()
                        }),
                    ) {
                        let mut minutes = 0u64;
                        for j in i + 2..(i + 8).min(tokens.len().saturating_sub(1)) {
                            if tokens[j].eq_ignore_ascii_case("playtime") {
                                minutes = tokens[j + 1].parse::<u64>().unwrap_or(0);
                                break;
                            }
                        }
                        let entry = history.entry(appid.clone()).or_insert((0, 0));
                        if last >= entry.0 {
                            *entry = (last, minutes);
                        }
                    }
                }
                i += 1;
            }
            let _ = &text;
        }
    }

    let mut games: Vec<GameInfo> = Vec::new();
    for library in &libraries {
        let apps_dir = library.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&apps_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Some(text) = read_text_bounded(&entry.path(), 64 * 1024) else {
                continue;
            };
            let Some(mut game) = parse_appmanifest(&text) else {
                continue;
            };
            if games.iter().any(|g| g.id == game.id) {
                continue;
            }
            if let Some((last, minutes)) = history.get(&game.id) {
                game.last_played = *last;
                game.playtime_minutes = *minutes;
            }
            let cache = root.join("appcache/librarycache");
            let pick = |names: &[&str]| -> String {
                for candidate in names {
                    let flat = cache.join(format!("{}_{candidate}", game.id));
                    if flat.is_file() {
                        return flat.to_string_lossy().to_string();
                    }
                    let folder = cache.join(&game.id);
                    if folder.is_dir() {
                        if let Ok(found) = std::fs::read_dir(&folder) {
                            for f in found.flatten() {
                                if f.file_name().to_string_lossy() == *candidate {
                                    return f.path().to_string_lossy().to_string();
                                }
                                // hashed subfolders (newer clients)
                                if f.path().is_dir() {
                                    let p = f.path().join(candidate);
                                    if p.is_file() {
                                        return p.to_string_lossy().to_string();
                                    }
                                }
                            }
                        }
                    }
                }
                String::new()
            };
            game.capsule = pick(&["library_600x900.jpg", "library_capsule.jpg"]);
            game.header = pick(&["library_header.jpg", "header.jpg"]);
            game.hero = pick(&["library_hero.jpg"]);
            game.logo = pick(&["logo.png"]);
            games.push(game);
        }
    }
    (true, games_ordered(&games, false))
}

// ---------------------------------------------------------------------------
// Shortcuts (dock pinned apps)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutApp {
    pub name: String,
    pub icon: String,
    pub app_id: String,
}

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FetchInfo {
    pub os: String,
    pub kernel: String,
    pub host: String,
    pub user: String,
    pub shell: String,
    pub cpu_model: String,
    pub cores: String,
    pub gpu_model: String,
    pub packages: String,
    pub uptime_secs: u64,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
}

impl FetchInfo {
    pub fn rows(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut out: Vec<(&'static str, &'static str, String)> = Vec::new();
        let mut add = |icon: &'static str, key: &'static str, value: String| {
            if !value.trim().is_empty() {
                out.push((icon, key, value));
            }
        };
        add("computer", "OS", self.os.clone());
        add("deployed_code", "Kernel", self.kernel.clone());
        add("schedule", "Uptime", format_duration_secs(self.uptime_secs));
        add(
            "inventory_2",
            "Packages",
            if self.packages.is_empty() {
                String::new()
            } else {
                format!("{} (pacman)", self.packages)
            },
        );
        add("terminal", "Shell", self.shell.clone());
        // Bwliss is the shell showing the desktop; Hyprland/KitWM is the WM.
        add("dashboard", "WM", "Bwliss".to_string());
        let cpu = if self.cpu_model.is_empty() {
            String::new()
        } else if self.cores.is_empty() {
            self.cpu_model.clone()
        } else {
            format!("{} ×{}", self.cpu_model, self.cores)
        };
        add("memory", "CPU", cpu);
        add("developer_board", "GPU", self.gpu_model.clone());
        let mem = if self.ram_total_gb > 0.0 {
            format!(
                "{:.1} / {:.1} GB",
                self.ram_used_gb, self.ram_total_gb
            )
        } else {
            String::new()
        };
        add("memory_alt", "Memory", mem);
        out
    }

    pub fn sample() -> Self {
        Self {
            os: "Arch Linux".to_string(),
            kernel: "6.12.1-arch1-1".to_string(),
            host: "bwliss".to_string(),
            user: "you".to_string(),
            shell: "fish".to_string(),
            cpu_model: "Intel Core i5-1135G7".to_string(),
            cores: "8".to_string(),
            gpu_model: "Intel Iris Xe Graphics".to_string(),
            packages: "1042".to_string(),
            uptime_secs: 186_000,
            ram_used_gb: 9.8,
            ram_total_gb: 15.5,
        }
    }
}

pub fn format_duration_secs(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

/// Parses `/etc/os-release` style `KEY=value` lines (quotes stripped).
pub fn parse_os_release(text: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        out.insert(key.trim().to_string(), value.to_string());
    }
    out
}

pub fn parse_uptime_secs(text: &str) -> Option<u64> {
    text.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as u64)
}

/// `model name` lines from `/proc/cpuinfo` plus a core count.
pub fn parse_cpu_model(text: &str) -> (String, String) {
    let mut model = String::new();
    let mut cores = 0u32;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            match key.trim() {
                "model name" if model.is_empty() => {
                    model = bounded_text(value.trim(), 96);
                }
                "processor" => cores += 1,
                _ => {}
            }
        }
    }
    (model, cores.to_string())
}

/// Best-effort live fetch snapshot from /proc + /etc/os-release. Pure
/// parsers above cover the testable surface; this only reads bounded files.
pub fn sample_fetch_info(system: &SystemInfo) -> FetchInfo {
    let mut info = FetchInfo {
        ram_used_gb: system.ram_used_gb,
        ram_total_gb: system.ram_total_gb,
        ..FetchInfo::default()
    };
    if let Some(text) = read_text_bounded(Path::new("/etc/os-release"), 64 * 1024) {
        let fields = parse_os_release(&text);
        info.os = fields
            .get("PRETTY_NAME")
            .or_else(|| fields.get("NAME"))
            .cloned()
            .unwrap_or_default();
    }
    if let Some(text) = read_text_bounded(Path::new("/proc/version"), 4096) {
        // "Linux version 6.x ..." -> kernel release is the third token.
        if let Some(release) = text.split_whitespace().nth(2) {
            info.kernel = bounded_text(release, 64);
        }
    }
    if let Some(text) = read_text_bounded(Path::new("/proc/uptime"), 64) {
        info.uptime_secs = parse_uptime_secs(&text).unwrap_or(0);
    }
    if let Some(text) = read_text_bounded(Path::new("/proc/cpuinfo"), 512 * 1024) {
        let (model, cores) = parse_cpu_model(&text);
        info.cpu_model = model;
        info.cores = cores;
    }
    info.host = std::env::var("HOSTNAME").unwrap_or_default();
    if info.host.is_empty() {
        if let Some(text) = read_text_bounded(Path::new("/etc/hostname"), 256) {
            info.host = bounded_text(text.trim(), 64);
        }
    }
    info.user = std::env::var("USER").unwrap_or_default();
    info.shell = std::env::var("SHELL")
        .map(|s| {
            s.rsplit('/')
                .next()
                .unwrap_or(&s)
                .trim()
                .to_string()
        })
        .unwrap_or_default();
    info
}
