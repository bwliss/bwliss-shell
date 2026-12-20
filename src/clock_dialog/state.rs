// SPDX-License-Identifier: LicenseRef-Unknown

//! Dialog state, persistence and date helpers for the clock dialog.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockTab {
    #[default]
    Today,
    Calendar,
    Timer,
    Stopwatch,
    World,
}

impl ClockTab {
    pub const ALL: [Self; 5] = [
        Self::Today,
        Self::Calendar,
        Self::Timer,
        Self::Stopwatch,
        Self::World,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Today => 0,
            Self::Calendar => 1,
            Self::Timer => 2,
            Self::Stopwatch => 3,
            Self::World => 4,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Calendar => "Calendar",
            Self::Timer => "Timer",
            Self::Stopwatch => "Stopwatch",
            Self::World => "World",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Today => "wb_sunny",
            Self::Calendar => "calendar_month",
            Self::Timer => "hourglass_top",
            Self::Stopwatch => "timer",
            Self::World => "public",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockHit {
    Outside,
    Panel,
    Tab(ClockTab),
    NewReminderShortcut,
    CalPrev,
    CalNext,
    CalToday,
    CalDay { year: i32, month: u8, day: u8 },
    ReminderRepeat(&'static str),
    ReminderHour(i32),
    ReminderMinute(i32),
    ReminderAdd,
    ReminderDelete(u64),
    TimerPreset(u64),
    TimerSetupDelta(i64),
    TimerPrimary,
    TimerResetFocused,
    TimerExtendFocused(i64),
    TimerSelect(u64),
    TimerToggle(u64),
    TimerDelete(u64),
    TimerClearDone,
    PomoToggle,
    PomoSkip,
    PomoReset,
    SwLap,
    SwToggle,
    SwReset,
    WorldRemove(String),
    WorldAddPreset(String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reminder {
    pub id: u64,
    pub title: String,
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub repeat: String,
}

impl Reminder {
    pub fn occurs_on(&self, year: i32, month: u8, day: u8) -> bool {
        match self.repeat.as_str() {
            "daily" => (year, month, day) >= (self.year, self.month, self.day),
            "weekdays" => {
                (year, month, day) >= (self.year, self.month, self.day)
                    && weekday_mon0(year, month, day) < 5
            }
            "weekly" => {
                (year, month, day) >= (self.year, self.month, self.day)
                    && weekday_mon0(year, month, day) == weekday_mon0(self.year, self.month, self.day)
            }
            _ => (self.year, self.month, self.day) == (year, month, day),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TimerItem {
    pub id: u64,
    pub label: String,
    pub total_secs: u64,
    pub remaining_secs: f32,
    pub running: bool,
    pub done: bool,
}

#[derive(Clone, Debug)]
pub struct ClockDialogState {
    pub tab: ClockTab,
    pub tab_indicator_pos: f32,
    tab_indicator_from: f32,
    pub tab_page_pos: f32,
    pub tab_slide_from: f32,
    pub tab_slide_t: f32,
    pub tab_slide_elapsed: f32,
    pub view_year: i32,
    pub view_month: u8,
    pub sel_year: i32,
    pub sel_month: u8,
    pub sel_day: u8,
    pub month_slide_x: f32,
    pub month_slide_elapsed: f32,
    pub month_slide_dir: f32,
    pub today_hover_t: f32,
    pub draft_title: String,
    pub draft_hour: u8,
    pub draft_minute: u8,
    pub draft_repeat: &'static str,
    pub draft_focused: bool,
    pub reminders: Vec<Reminder>,
    next_reminder_id: u64,
    pub timers: Vec<TimerItem>,
    pub focused_timer: Option<u64>,
    pub timer_setup_secs: u64,
    next_timer_id: u64,
    pub pomo_focus: bool,
    pub pomo_round: u8,
    pub pomo_rounds: u8,
    pub pomo_remaining_secs: f32,
    pub pomo_running: bool,
    pub sw_running: bool,
    pub sw_elapsed_secs: f64,
    pub sw_laps: Vec<f64>,
    pub zones: Vec<String>,
    pub hover: Option<ClockHit>,
    pub pressed: Option<ClockHit>,
}

impl ClockDialogState {
    pub fn new(now: DateTime, zones_csv: &str) -> Self {
        let reminders = load_reminders();
        let next_reminder_id = reminders.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        let zones = parse_zones(zones_csv);
        let default_hour = if now.hour < 9 { 9 } else { (now.hour + 1) % 24 };
        Self {
            tab: ClockTab::Today,
            tab_indicator_pos: 0.0,
            tab_indicator_from: 0.0,
            tab_page_pos: 0.0,
            tab_slide_from: 0.0,
            tab_slide_t: 1.0,
            tab_slide_elapsed: 1.0,
            view_year: now.year,
            view_month: now.month,
            sel_year: now.year,
            sel_month: now.month,
            sel_day: now.day,
            month_slide_x: 0.0,
            month_slide_elapsed: 1.0,
            month_slide_dir: 0.0,
            today_hover_t: 0.0,
            draft_title: String::new(),
            draft_hour: default_hour,
            draft_minute: 0,
            draft_repeat: "",
            draft_focused: false,
            reminders,
            next_reminder_id,
            timers: Vec::new(),
            focused_timer: None,
            timer_setup_secs: 300,
            next_timer_id: 1,
            pomo_focus: true,
            pomo_round: 1,
            pomo_rounds: 4,
            pomo_remaining_secs: 25.0 * 60.0,
            pomo_running: false,
            sw_running: false,
            sw_elapsed_secs: 0.0,
            sw_laps: Vec::new(),
            zones,
            hover: None,
            pressed: None,
        }
    }

    pub fn sync_zones(&mut self, zones_csv: &str) {
        self.zones = parse_zones(zones_csv);
    }

    pub fn reset_on_open(&mut self, now: DateTime) {
        if self.draft_title.is_empty() {
            self.view_year = now.year;
            self.view_month = now.month;
            self.sel_year = now.year;
            self.sel_month = now.month;
            self.sel_day = now.day;
        }
        self.draft_focused = false;
        self.hover = None;
        self.pressed = None;
        self.tab_page_pos = self.tab.index() as f32;
        self.tab_indicator_pos = self.tab_page_pos;
        self.tab_slide_t = 1.0;
    }

    pub fn set_tab(&mut self, next: ClockTab, reduced: bool) {
        if self.tab == next {
            return;
        }
        self.tab_slide_from = self.tab_page_pos;
        self.tab_indicator_from = self.tab_indicator_pos;
        self.tab = next;
        self.draft_focused = false;
        if reduced {
            self.tab_indicator_pos = next.index() as f32;
            self.tab_page_pos = self.tab_indicator_pos;
            self.tab_slide_t = 1.0;
            self.tab_slide_elapsed = 1.0;
        } else {
            self.tab_slide_t = 0.0;
            self.tab_slide_elapsed = 0.0;
        }
    }

    pub fn page_month(&mut self, delta: i32, reduced: bool) {
        let (y, m) = shift_year_month(self.view_year, self.view_month, delta);
        self.view_year = y;
        self.view_month = m;
        if reduced {
            self.month_slide_x = 0.0;
            self.month_slide_elapsed = 1.0;
            self.month_slide_dir = 0.0;
        } else {
            self.month_slide_dir = if delta >= 0 { 1.0 } else { -1.0 };
            self.month_slide_x = self.month_slide_dir * 42.0;
            self.month_slide_elapsed = 0.0;
        }
    }

    pub fn add_reminder(&mut self) -> bool {
        let title = self.draft_title.trim();
        if title.is_empty() {
            return false;
        }
        let id = self.next_reminder_id;
        self.next_reminder_id += 1;
        self.reminders.push(Reminder {
            id,
            title: title.to_owned(),
            year: self.sel_year,
            month: self.sel_month,
            day: self.sel_day,
            hour: self.draft_hour % 24,
            minute: self.draft_minute % 60,
            repeat: self.draft_repeat.to_owned(),
        });
        self.draft_title.clear();
        self.draft_focused = false;
        save_reminders(&self.reminders);
        true
    }

    pub fn delete_reminder(&mut self, id: u64) -> bool {
        let before = self.reminders.len();
        self.reminders.retain(|r| r.id != id);
        if self.reminders.len() != before {
            save_reminders(&self.reminders);
            true
        } else {
            false
        }
    }

    pub fn is_animating(&self) -> bool {
        self.sw_running
            || self.pomo_running
            || self.timers.iter().any(|t| t.running)
            || self.tab_slide_t < 0.999
            || self.month_slide_x.abs() > 0.1
            || (self.tab_indicator_pos - self.tab.index() as f32).abs() > 0.002
            || (self.today_hover_t > 0.002 && self.today_hover_t < 0.998)
    }

    pub fn tick(&mut self, dt: f32, now: DateTime, look: &LookConfig, reduced: bool) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        let mut changed = false;
        if self.sw_running {
            self.sw_elapsed_secs += f64::from(dt);
            changed = true;
        }
        if self.pomo_running {
            self.pomo_remaining_secs = (self.pomo_remaining_secs - dt).max(0.0);
            if self.pomo_remaining_secs <= 0.0 {
                self.advance_pomo();
            }
            changed = true;
        }
        for timer in &mut self.timers {
            if timer.running && !timer.done {
                timer.remaining_secs = (timer.remaining_secs - dt).max(0.0);
                if timer.remaining_secs <= 0.0 {
                    timer.running = false;
                    timer.done = true;
                }
                changed = true;
            }
        }
        let target_idx = self.tab.index() as f32;
        if self.tab_slide_t < 1.0 {
            let dur = if reduced { 0.0 } else { (look.bar_ms(320.0) / 1000.0).max(0.05) };
            if dur <= 0.0 {
                self.tab_slide_t = 1.0;
                self.tab_indicator_pos = target_idx;
                self.tab_page_pos = target_idx;
            } else {
                self.tab_slide_elapsed += dt;
                let raw = (self.tab_slide_elapsed / dur).clamp(0.0, 1.0);
                let eased = cubic_bezier_ease(raw, 0.05, 0.7, 0.1, 1.0);
                self.tab_slide_t = eased;
                self.tab_page_pos = self.tab_slide_from + (target_idx - self.tab_slide_from) * eased;
                let spatial = cubic_bezier_ease(raw, 0.42, 1.67, 0.21, 0.9);
                self.tab_indicator_pos = self.tab_indicator_from + (target_idx - self.tab_indicator_from) * spatial;
                if raw >= 1.0 {
                    self.tab_slide_t = 1.0;
                    self.tab_indicator_pos = target_idx;
                    self.tab_page_pos = target_idx;
                }
            }
            changed = true;
        }
        if self.month_slide_x.abs() > 0.05 {
            let dur = if reduced { 0.0 } else { (look.ms(320.0) / 1000.0).max(0.05) };
            if dur <= 0.0 {
                self.month_slide_x = 0.0;
            } else {
                self.month_slide_elapsed += dt;
                let raw = (self.month_slide_elapsed / dur).clamp(0.0, 1.0);
                let eased = cubic_bezier_ease(raw, 0.38, 1.21, 0.22, 1.0);
                self.month_slide_x = self.month_slide_dir * 42.0 * (1.0 - eased);
                if raw >= 1.0 {
                    self.month_slide_x = 0.0;
                }
            }
            changed = true;
        }
        let today_hot = matches!(
            self.hover,
            Some(ClockHit::CalDay { year, month, day })
                if year == now.year && month == now.month && day == now.day
        );
        let today_target = if today_hot { 1.0 } else { 0.0 };
        if (self.today_hover_t - today_target).abs() > 0.002 {
            let step = if reduced { 1.0 } else { (dt * 10.0).clamp(0.0, 1.0) };
            self.today_hover_t += (today_target - self.today_hover_t) * step;
            changed = true;
        }
        changed
    }

    pub fn advance_pomo(&mut self) {
        if self.pomo_focus {
            self.pomo_focus = false;
            self.pomo_remaining_secs = if self.pomo_round >= self.pomo_rounds {
                15.0 * 60.0
            } else {
                5.0 * 60.0
            };
        } else {
            self.pomo_focus = true;
            if self.pomo_round >= self.pomo_rounds {
                self.pomo_round = 1;
            } else {
                self.pomo_round += 1;
            }
            self.pomo_remaining_secs = 25.0 * 60.0;
        }
        self.pomo_running = false;
    }

    pub fn activate(&mut self, hit: ClockHit, now: DateTime, reduced: bool) -> Option<String> {
        match hit {
            ClockHit::Tab(tab) => self.set_tab(tab, reduced),
            ClockHit::NewReminderShortcut => {
                self.set_tab(ClockTab::Calendar, reduced);
                self.view_year = now.year;
                self.view_month = now.month;
                self.sel_year = now.year;
                self.sel_month = now.month;
                self.sel_day = now.day;
                self.draft_focused = true;
            }
            ClockHit::CalPrev => self.page_month(-1, reduced),
            ClockHit::CalNext => self.page_month(1, reduced),
            ClockHit::CalToday => {
                let delta = (now.year - self.view_year) * 12 + (now.month as i32 - self.view_month as i32);
                if delta != 0 {
                    self.page_month(delta, reduced);
                }
                self.sel_year = now.year;
                self.sel_month = now.month;
                self.sel_day = now.day;
            }
            ClockHit::CalDay { year, month, day } => {
                if (year, month) != (self.view_year, self.view_month) {
                    let delta = (year - self.view_year) * 12 + (month as i32 - self.view_month as i32);
                    self.page_month(delta, reduced);
                }
                self.sel_year = year;
                self.sel_month = month;
                self.sel_day = day;
            }
            ClockHit::ReminderRepeat(repeat) => self.draft_repeat = repeat,
            ClockHit::ReminderHour(delta) => {
                self.draft_hour = (self.draft_hour as i32 + delta).rem_euclid(24) as u8;
            }
            ClockHit::ReminderMinute(delta) => {
                self.draft_minute = (self.draft_minute as i32 + delta).rem_euclid(60) as u8;
            }
            ClockHit::ReminderAdd => {
                self.add_reminder();
            }
            ClockHit::ReminderDelete(id) => {
                self.delete_reminder(id);
            }
            ClockHit::TimerPreset(secs) => {
                self.focused_timer = None;
                self.timer_setup_secs = secs;
            }
            ClockHit::TimerSetupDelta(delta) => {
                let next = (self.timer_setup_secs as i64 + delta).clamp(10, 86_400) as u64;
                self.timer_setup_secs = next;
            }
            ClockHit::TimerPrimary => {
                if let Some(id) = self.focused_timer {
                    if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
                        if t.done {
                            t.remaining_secs = t.total_secs as f32;
                            t.done = false;
                            t.running = true;
                        } else {
                            t.running = !t.running;
                        }
                        return None;
                    }
                }
                let id = self.next_timer_id;
                self.next_timer_id += 1;
                let secs = self.timer_setup_secs.max(10);
                self.timers.push(TimerItem {
                    id,
                    label: format_duration_short(secs),
                    total_secs: secs,
                    remaining_secs: secs as f32,
                    running: true,
                    done: false,
                });
                self.focused_timer = Some(id);
            }
            ClockHit::TimerResetFocused => {
                if let Some(id) = self.focused_timer {
                    if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
                        t.remaining_secs = t.total_secs as f32;
                        t.done = false;
                        t.running = false;
                    }
                }
            }
            ClockHit::TimerExtendFocused(delta) => {
                if let Some(id) = self.focused_timer {
                    if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
                        t.remaining_secs = (t.remaining_secs + delta as f32).clamp(0.0, 86_400.0);
                        if t.remaining_secs > 0.0 {
                            t.done = false;
                        }
                        if t.remaining_secs > t.total_secs as f32 {
                            t.total_secs = t.remaining_secs.round() as u64;
                        }
                    }
                }
            }
            ClockHit::TimerSelect(id) => {
                self.focused_timer = Some(id);
            }
            ClockHit::TimerToggle(id) => {
                if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
                    if t.done {
                        t.remaining_secs = t.total_secs as f32;
                        t.done = false;
                        t.running = true;
                    } else {
                        t.running = !t.running;
                    }
                }
            }
            ClockHit::TimerDelete(id) => {
                self.timers.retain(|t| t.id != id);
                if self.focused_timer == Some(id) {
                    self.focused_timer = self.timers.first().map(|t| t.id);
                }
            }
            ClockHit::TimerClearDone => {
                self.timers.retain(|t| !t.done);
                if let Some(id) = self.focused_timer {
                    if !self.timers.iter().any(|t| t.id == id) {
                        self.focused_timer = self.timers.first().map(|t| t.id);
                    }
                }
            }
            ClockHit::PomoToggle => self.pomo_running = !self.pomo_running,
            ClockHit::PomoSkip => self.advance_pomo(),
            ClockHit::PomoReset => {
                self.pomo_running = false;
                self.pomo_focus = true;
                self.pomo_round = 1;
                self.pomo_remaining_secs = 25.0 * 60.0;
            }
            ClockHit::SwLap => {
                if self.sw_running {
                    self.sw_laps.push(self.sw_elapsed_secs);
                }
            }
            ClockHit::SwToggle => self.sw_running = !self.sw_running,
            ClockHit::SwReset => {
                self.sw_running = false;
                self.sw_elapsed_secs = 0.0;
                self.sw_laps.clear();
            }
            ClockHit::WorldRemove(tz) => {
                self.zones.retain(|item| item != &tz);
                return Some(self.zones.join(","));
            }
            ClockHit::WorldAddPreset(tz) => {
                if !self.zones.iter().any(|item| item == &tz) {
                    self.zones.push(tz);
                    return Some(self.zones.join(","));
                }
            }
            ClockHit::Outside | ClockHit::Panel => {}
        }
        None
    }
}

pub fn reminders_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("bwliss/reminders.json"));
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".local/state/bwliss/reminders.json"))
}

pub fn load_reminders() -> Vec<Reminder> {
    let Some(path) = reminders_path() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_reminders(items: &[Reminder]) {
    let Some(path) = reminders_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(items) {
        let _ = fs::write(path, bytes);
    }
}

pub fn parse_zones(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn weekday_mon0(year: i32, month: u8, day: u8) -> u8 {
    let mut y = year;
    let m = month as i32;
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    let sun0 = (y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + day as i32).rem_euclid(7);
    ((sun0 + 6) % 7) as u8
}

pub fn shift_year_month(year: i32, month: u8, offset: i32) -> (i32, u8) {
    let total = year * 12 + (month as i32 - 1) + offset;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u8)
}

pub fn month_name(month: u8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Month",
    }
}

pub fn weekday_name(mon0: u8) -> &'static str {
    match mon0 {
        0 => "Monday",
        1 => "Tuesday",
        2 => "Wednesday",
        3 => "Thursday",
        4 => "Friday",
        5 => "Saturday",
        _ => "Sunday",
    }
}

pub fn format_clock_hm(hour: u8, minute: u8, clock_24h: bool) -> String {
    if clock_24h {
        format!("{hour:02}:{minute:02}")
    } else {
        let h12 = match hour % 12 {
            0 => 12,
            h => h,
        };
        let suf = if hour >= 12 { "PM" } else { "AM" };
        format!("{h12}:{minute:02} {suf}")
    }
}

pub fn format_duration_short(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if s == 0 {
        format!("{m} min")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_countdown(secs_f: f32) -> String {
    let total = secs_f.ceil().max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
