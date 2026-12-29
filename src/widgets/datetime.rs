// SPDX-License-Identifier: MPL-2.0
//! Civil date/time helpers, calendar math, and clock text.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Default for DateTime {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let mut y = i64::from(year);
    let m = i64::from(month);
    let d = i64::from(day);
    y -= if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u8, d as u8)
}

impl DateTime {
    pub fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<Self> {
        if !(1..=12).contains(&month)
            || day == 0
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        Some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    pub fn from_unix(unix_secs: i64, utc_offset_minutes: i32) -> Self {
        let local = unix_secs.saturating_add(i64::from(utc_offset_minutes) * 60);
        let days = local.div_euclid(86_400);
        let sod = local.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (sod / 3600) as u8,
            minute: ((sod % 3600) / 60) as u8,
            second: (sod % 60) as u8,
        }
    }

    pub fn naive_unix_seconds(&self) -> i64 {
        let days = days_from_civil(self.year, self.month, self.day);
        days * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }

    pub fn unix_now_utc() -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Self::from_unix(secs, 0)
    }

    pub fn now_local() -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Self::from_unix(secs, local_utc_offset_minutes(secs))
    }

    pub fn weekday(&self) -> u8 {
        let days = days_from_civil(self.year, self.month, self.day);
        (days + 3).rem_euclid(7) as u8
    }

    pub fn add_days(&self, delta: i64) -> Self {
        let days = days_from_civil(self.year, self.month, self.day) + delta;
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            ..*self
        }
    }

    pub fn minutes_of_day(&self) -> u32 {
        u32::from(self.hour) * 60 + u32::from(self.minute)
    }

    pub fn month_name(&self) -> &'static str {
        month_name(self.month)
    }

    pub fn short_month_name(&self) -> &'static str {
        short_month_name(self.month)
    }

    pub fn weekday_name(&self) -> &'static str {
        weekday_name(self.weekday())
    }

    pub fn short_weekday_name(&self) -> &'static str {
        short_weekday_name(self.weekday())
    }
}

pub fn local_utc_offset_minutes(unix_secs: i64) -> i32 {
    #[cfg(unix)]
    {
        use std::ffi::{c_char, c_int, c_long};
        #[repr(C)]
        struct Tm {
            tm_sec: c_int,
            tm_min: c_int,
            tm_hour: c_int,
            tm_mday: c_int,
            tm_mon: c_int,
            tm_year: c_int,
            tm_wday: c_int,
            tm_yday: c_int,
            tm_isdst: c_int,
            tm_gmtoff: c_long,
            tm_zone: *const c_char,
        }
        extern "C" {
            fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
        }
        let mut out = std::mem::MaybeUninit::<Tm>::zeroed();
        let mut stamp = unix_secs;

        let ptr = unsafe { localtime_r(&mut stamp, out.as_mut_ptr()) };
        if ptr.is_null() {
            return 0;
        }

        let tm = unsafe { out.assume_init() };
        (tm.tm_gmtoff / 60).clamp(-14 * 60, 14 * 60) as i32
    }
    #[cfg(not(unix))]
    {
        let _ = unix_secs;
        0
    }
}

fn utc_ts(year: i32, month: u8, day: u8, hour: u8) -> i64 {
    days_from_civil(year, month, day) * 86_400 + i64::from(hour) * 3600
}

fn weekday_of(year: i32, month: u8, day: u8) -> u8 {

    (days_from_civil(year, month, day) + 3).rem_euclid(7) as u8
}

fn nth_sunday_day(year: i32, month: u8, n: u8) -> u8 {
    let first_wd = weekday_of(year, month, 1);
    let to_sunday = (6 + 7 - first_wd) % 7;
    1 + to_sunday + (n - 1) * 7
}

fn last_sunday_day(year: i32, month: u8) -> u8 {
    let last = days_in_month(year, month);
    let wd = weekday_of(year, month, last);
    let back = (wd + 7 - 6) % 7;
    last - back
}

pub fn zone_offset_minutes(tzid: &str, unix_secs: i64) -> i32 {
    let year = DateTime::from_unix(unix_secs, 0).year;
    let in_eu_dst = |end_hour: u8| -> bool {
        let start = utc_ts(year, 3, last_sunday_day(year, 3), 1);
        let end = utc_ts(year, 10, last_sunday_day(year, 10), end_hour);
        unix_secs >= start && unix_secs < end
    };
    let in_us_dst = |start_hour: u8, end_hour: u8| -> bool {
        let start = utc_ts(year, 3, nth_sunday_day(year, 3, 2), start_hour);
        let end = utc_ts(year, 11, nth_sunday_day(year, 11, 1), end_hour);
        unix_secs >= start && unix_secs < end
    };
    match tzid {
        "Europe/London" => {
            if in_eu_dst(1) {
                60
            } else {
                0
            }
        }
        "Europe/Paris" => {
            if in_eu_dst(1) {
                120
            } else {
                60
            }
        }
        "Europe/Moscow" => 180,
        "America/New_York" => {
            if in_us_dst(7, 6) {
                -240
            } else {
                -300
            }
        }
        "America/Chicago" => {
            if in_us_dst(8, 7) {
                -300
            } else {
                -360
            }
        }
        "America/Los_Angeles" => {
            if in_us_dst(10, 9) {
                -420
            } else {
                -480
            }
        }
        "Asia/Dubai" => 240,
        "Asia/Tokyo" => 540,
        "Australia/Sydney" => {
            let start = utc_ts(year, 10, nth_sunday_day(year, 10, 1), 16);
            let end = utc_ts(year, 4, nth_sunday_day(year, 4, 1), 16);
            if unix_secs >= start || unix_secs < end {
                660
            } else {
                600
            }
        }
        _ => 0,
    }
}

pub fn now_local() -> DateTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    DateTime::from_unix(secs, local_utc_offset_minutes(secs))
}

pub fn month_name(month: u8) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    NAMES
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("")
}

pub fn short_month_name(month: u8) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    NAMES
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("")
}

pub fn weekday_name(weekday: u8) -> &'static str {
    const NAMES: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    NAMES.get(weekday as usize).copied().unwrap_or("")
}

pub fn short_weekday_name(weekday: u8) -> &'static str {
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    NAMES.get(weekday as usize).copied().unwrap_or("")
}

pub fn parse_iso_date(value: &str) -> Option<(i32, u8, u8)> {
    let value = value.trim();
    let mut parts = value.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    DateTime::new(year, month, day, 0, 0, 0)?;
    Some((year, month, day))
}

pub fn parse_iso_minute(value: &str) -> Option<u16> {
    let time = value.trim().split(['T', ' ']).nth(1)?;
    parse_hhmm(time)
}

pub fn parse_hhmm(value: &str) -> Option<u16> {
    let mut parts = value.trim().split(':');
    let hour: u16 = parts.next()?.parse().ok()?;
    let minute: u16 = parts.next()?.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

pub fn format_clock_minute(minute_of_day: u16, use_24h: bool) -> String {
    let minute_of_day = minute_of_day.min(23 * 60 + 59);
    let hour24 = minute_of_day / 60;
    let minute = minute_of_day % 60;
    if use_24h {
        format!("{hour24:02}:{minute:02}")
    } else {
        let suffix = if hour24 < 12 { "AM" } else { "PM" };
        let hour12 = match hour24 % 12 {
            0 => 12,
            h => h,
        };
        format!("{hour12}:{minute:02} {suffix}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateMark {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarCell {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub other_month: bool,
    pub today: bool,
    pub marked: bool,
}

impl CalendarCell {
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub fn has_mark(marks: &[DateMark], year: i32, month: u8, day: u8) -> bool {
    marks
        .iter()
        .any(|mark| mark.year == year && mark.month == month && mark.day == day)
}

pub fn month_cells(
    year: i32,
    month: u8,
    today: DateTime,
    monday_first: bool,
    marks: &[DateMark],
) -> Vec<CalendarCell> {
    if !(1..=12).contains(&month) {
        return Vec::new();
    }
    let first = DateTime::new(year, month, 1, 0, 0, 0).unwrap_or_default();
    let lead = if monday_first {
        first.weekday() as i64
    } else {
        (first.weekday() + 1) as i64 % 7
    };
    let mut out = Vec::with_capacity(42);
    for index in 0..42i64 {
        let date = first.add_days(index - lead);
        let other_month = date.month != month;
        let is_today =
            date.year == today.year && date.month == today.month && date.day == today.day;
        out.push(CalendarCell {
            year: date.year,
            month: date.month,
            day: date.day,
            other_month,
            today: is_today,
            marked: has_mark(marks, date.year, date.month, date.day),
        });
    }
    out
}

pub fn week_cells(today: DateTime, monday_first: bool, marks: &[DateMark]) -> Vec<CalendarCell> {
    let lead = if monday_first {
        i64::from(today.weekday())
    } else {
        i64::from((today.weekday() + 1) % 7)
    };
    let start = today.add_days(-lead);
    (0..7i64)
        .map(|index| {
            let date = start.add_days(index);
            CalendarCell {
                year: date.year,
                month: date.month,
                day: date.day,
                other_month: false,
                today: date.year == today.year
                    && date.month == today.month
                    && date.day == today.day,
                marked: has_mark(marks, date.year, date.month, date.day),
            }
        })
        .collect()
}

pub fn clock_hour_text(now: DateTime, four_digit: bool) -> String {
    if four_digit {
        format!("{:02}", now.hour)
    } else {
        let hour = match now.hour % 12 {
            0 => 12,
            h => h,
        };
        hour.to_string()
    }
}

pub fn clock_minute_text(now: DateTime) -> String {
    format!("{:02}", now.minute)
}

pub fn clock_use_24h(mode: HourMode, world_24h: bool) -> bool {
    match mode {
        HourMode::TwentyFour => true,
        HourMode::Twelve => false,
        HourMode::Auto => world_24h,
    }
}

pub const SECOND_HAND_TRANSITION_MS: f32 = 260.0;
pub const SECOND_HAND_OVERSHOOT: f32 = 2.2;

pub fn ease_out_back(t: f32) -> f32 {
    glint::motion::active_style().back_out_curve(t, SECOND_HAND_OVERSHOOT)
}

pub fn eased_second_angle_deg(second: u8, ms_into_second: u32, reduced: bool) -> f32 {
    let s = f32::from(second);
    if reduced {
        return s * 6.0;
    }
    let ms = ms_into_second.min(999) as f32;
    let dur = (SECOND_HAND_TRANSITION_MS * glint::motion::active_style().duration_scale()).max(1.0);
    if ms >= dur {
        return s * 6.0;
    }
    (s - 1.0 + ease_out_back(ms / dur)) * 6.0
}

pub fn analog_hand_quad(cx: f32, cy: f32, angle_deg: f32, len: f32, thick: f32) -> [(f32, f32); 4] {
    let a = angle_deg.to_radians();
    let dir = (a.sin(), -a.cos());
    let perp = (-dir.1, dir.0);
    let half = thick * 0.5;
    let tip = (cx + dir.0 * len, cy + dir.1 * len);
    [
        (cx - perp.0 * half, cy - perp.1 * half),
        (tip.0 - perp.0 * half, tip.1 - perp.1 * half),
        (tip.0 + perp.0 * half, tip.1 + perp.1 * half),
        (cx + perp.0 * half, cy + perp.1 * half),
    ]
}

#[cfg(test)]
mod second_hand_tests {
    use super::*;

    #[test]
    fn ease_out_back_overshoots_then_settles() {
        assert_eq!(ease_out_back(0.0), 0.0);
        assert_eq!(ease_out_back(1.0), 1.0);
        let mid = ease_out_back(0.5);
        assert!(mid > 1.1 && mid < 1.2, "mid-transition overshoot: {mid}");
        assert!(
            ease_out_back(0.25) > 0.85,
            "fast attack: {}",
            ease_out_back(0.25)
        );
    }

    #[test]
    fn eased_second_angle_glides_then_rests_on_the_second() {

        assert_eq!(eased_second_angle_deg(11, 0, false), 60.0);

        let mid = eased_second_angle_deg(11, 130, false);
        assert!(mid > 64.0 && mid < 68.0, "mid-transition angle: {mid}");

        assert_eq!(eased_second_angle_deg(11, 260, false), 66.0);
        assert_eq!(eased_second_angle_deg(11, 900, false), 66.0);

        let wrap = eased_second_angle_deg(0, 130, false);
        assert!(wrap > -1.0 && wrap < 1.0, "wrap transition: {wrap}");
        assert_eq!(eased_second_angle_deg(0, 300, false), 0.0);

        assert_eq!(eased_second_angle_deg(11, 0, true), 66.0);
        assert_eq!(eased_second_angle_deg(11, 130, true), 66.0);
    }
}
