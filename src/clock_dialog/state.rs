// SPDX-License-Identifier: MPL-2.0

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
    CalDay {
        year: i32,
        month: u8,
        day: u8,
    },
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
    WorldToggleSearch,
    WorldCloseSearch,
    /// The chooser search field (its own hit so panel hover never
    /// highlights the input box).
    WorldSearchField,
    WorldAddZone(String),
    /// Background of the chooser grid: swallows clicks and starts paging drags.
    WorldGrid,
    WorldPrevPage,
    WorldNextPage,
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
                    && weekday_mon0(year, month, day)
                        == weekday_mon0(self.year, self.month, self.day)
            }
            _ => (self.year, self.month, self.day) == (year, month, day),
        }
    }
}

/// Eased per-second rotation for analog dials, matching Lucid
/// `AnalogClock.qml`: on each wall-second tick the hand glides to the new
/// second over 260ms with `Easing.OutBack` (overshoot 2.2), then rests
/// exactly on the second. Driven by `tick(dt)` so intermediate frames are
/// painted while the transition runs; reduced motion snaps instantly.
#[derive(Clone, Debug, Default)]
pub struct SecondHandAnim {
    angle_deg: f32,
    from_deg: f32,
    delta_deg: f32,
    elapsed_s: f32,
    last_total_sec: i64,
    synced: bool,
}

impl SecondHandAnim {
    const DURATION_S: f32 = 0.260;

    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Current hand angle in degrees clockwise from 12 (may overshoot the
    /// rest angle slightly mid-transition).
    pub fn angle_deg(&self) -> f32 {
        self.angle_deg
    }

    pub fn is_animating(&self) -> bool {
        self.delta_deg != 0.0 && self.elapsed_s < Self::DURATION_S
    }

    /// Advances by `dt` seconds against wall time `now`. Returns true when
    /// the displayed angle changed (new transition started or in flight).
    pub fn advance(&mut self, dt: f32, now: DateTime, reduced: bool) -> bool {
        let total = now.naive_unix_seconds();
        let target = (total.rem_euclid(60) as f32) * 6.0;
        if !self.synced {
            self.angle_deg = target;
            self.from_deg = target;
            self.delta_deg = 0.0;
            self.elapsed_s = Self::DURATION_S;
            self.last_total_sec = total;
            self.synced = true;
            return true;
        }
        let mut changed = false;
        if total != self.last_total_sec {
            self.from_deg = self.angle_deg.rem_euclid(360.0);
            let delta = (target - self.from_deg).rem_euclid(360.0);
            if reduced || delta == 0.0 || delta > 12.0 {
                // Reduced motion, same second revisited (fall-back), or a
                // discontinuous jump: land exactly on the second.
                self.angle_deg = target;
                self.from_deg = target;
                self.delta_deg = 0.0;
                self.elapsed_s = Self::DURATION_S;
            } else {
                self.delta_deg = delta;
                self.elapsed_s = 0.0;
                self.angle_deg = self.from_deg;
            }
            self.last_total_sec = total;
            changed = true;
        }
        if self.delta_deg != 0.0 && self.elapsed_s < Self::DURATION_S {
            self.elapsed_s += dt.max(0.0);
            let t = (self.elapsed_s / Self::DURATION_S).clamp(0.0, 1.0);
            self.angle_deg =
                self.from_deg + self.delta_deg * bwliss_shell::widgets::ease_out_back(t);
            if t >= 1.0 {
                self.angle_deg = (self.from_deg + self.delta_deg).rem_euclid(360.0);
                self.delta_deg = 0.0;
            }
            changed = true;
        }
        changed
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
    tab_indicator_elapsed: f32,
    tab_indicator_animating: bool,
    /// Horizontal slide view for the five tab pages.
    pub tab_slides: glint::SlideView,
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
    /// Shared edit caret/anchor byte indices into `draft_title`.
    pub draft_cursor: usize,
    pub draft_anchor: usize,
    pub draft_history: glint::text_input::TextEditHistory,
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
    /// Configured phase lengths (`pomodoroFocus`/`pomodoroBreak`
    /// minutes, synced from prefs by the shell) and whether the
    /// next phase auto-starts (`clockPomodoroAutoStart`).
    pub pomo_focus_secs: f32,
    pub pomo_break_secs: f32,
    pub pomo_auto_start: bool,
    pub sw_running: bool,
    pub sw_elapsed_secs: f64,
    pub sw_laps: Vec<f64>,
    pub zones: Vec<String>,
    /// Chooser visibility: stays true through the slide-out, so dismissal is
    /// deferred until the slide reaches the bottom.
    pub world_searching: bool,
    pub world_query: String,
    /// Shared edit caret/anchor byte indices into `world_query`.
    pub world_cursor: usize,
    pub world_anchor: usize,
    pub world_history: glint::text_input::TextEditHistory,
    /// Target of the chooser slide: `true` while the chooser should be open.
    pub world_open: bool,
    /// Vertical open/close slide for the chooser sheet (page 0 closed, 1 open).
    pub world_sheet: glint::SlideView,
    /// Horizontal pager for the 3×4 city chooser gallery.
    pub world_pager: glint::SlideView,
    pub zone_catalog: Vec<String>,
    pub zone_catalog_source: String,
    pub zone_catalog_at: i64,
    zone_fetcher: ZoneFetcher,
    offset_prefetcher: OffsetPrefetcher,
    zone_offsets: std::collections::HashMap<String, (i64, i32)>,
    second_hand: SecondHandAnim,
    pub hover: Option<ClockHit>,
    pub pressed: Option<ClockHit>,
    /// In-flight press ripple (hit, press point relative to the hit rect,
    /// tween), baked into paint by `state_overlay` so it follows its
    /// parent element through slides/drags/entrance transforms.
    pub ripple: Option<(ClockHit, (f32, f32), glint::widgets::RippleTween)>,
    /// Blink phase shared by the dialog's editable fields.
    pub caret_blink: glint::widgets::CaretBlink,
}

impl ClockDialogState {
    pub fn new(now: DateTime, zones_csv: &str) -> Self {
        let reminders = load_reminders();
        let next_reminder_id = reminders.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        let zones = parse_zones(zones_csv);
        let catalog = ZoneCatalog::load();
        let zone_catalog = merge_zones(&[&zones, &catalog.zones]);
        let zone_fetcher = ZoneFetcher::default();
        let mut offset_prefetcher = OffsetPrefetcher::default();
        offset_prefetcher.ensure_fresh(&zone_catalog, unix_now_secs(), false);
        let default_hour = if now.hour < 9 { 9 } else { (now.hour + 1) % 24 };
        Self {
            tab: ClockTab::Today,
            tab_indicator_pos: 0.0,
            tab_indicator_from: 0.0,
            tab_indicator_elapsed: 1.0,
            tab_indicator_animating: false,
            tab_slides: glint::SlideView::horizontal(ClockTab::ALL.len()),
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
            draft_cursor: 0,
            draft_anchor: 0,
            draft_history: glint::text_input::TextEditHistory::default(),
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
            pomo_focus_secs: 25.0 * 60.0,
            pomo_break_secs: 5.0 * 60.0,
            pomo_auto_start: false,
            sw_running: false,
            sw_elapsed_secs: 0.0,
            sw_laps: Vec::new(),
            zones,
            world_searching: false,
            world_open: false,
            world_sheet: glint::SlideView::vertical(2),
            world_pager: glint::SlideView::horizontal(1),
            world_query: String::new(),
            world_cursor: 0,
            world_anchor: 0,
            world_history: glint::text_input::TextEditHistory::default(),
            zone_catalog,
            zone_catalog_source: catalog.source,
            zone_catalog_at: catalog.fetched_at,
            zone_fetcher,
            offset_prefetcher,
            zone_offsets: std::collections::HashMap::new(),
            second_hand: SecondHandAnim::default(),
            hover: None,
            pressed: None,
            ripple: None,
            caret_blink: glint::widgets::CaretBlink::new(),
        }
    }

    /// Starts (or restarts) a press ripple for `hit` at `local` (press
    /// point relative to the hit rect). `scale` is the look's motion scale
    /// (`look.ms(1000)/1000`); reduced motion suppresses the ripple.
    pub fn start_ripple(&mut self, hit: ClockHit, local: (f32, f32), reduced: bool, scale: f32) {
        if reduced {
            self.ripple = None;
            return;
        }
        let mut tween = glint::widgets::RippleTween::new();
        tween.duration_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        tween.start();
        self.ripple = Some((hit, local, tween));
    }

    pub fn ripple_active(&self) -> bool {
        self.ripple
            .as_ref()
            .is_some_and(|(_, _, tween)| tween.is_active())
    }

    pub fn caret_visible(&self) -> bool {
        self.caret_blink.visible()
    }

    pub fn reset_caret_blink(&mut self) {
        self.caret_blink.reset(unix_ms_now());
    }

    pub fn update_caret_blink(&mut self) -> bool {
        self.caret_blink.tick(unix_ms_now())
    }

    pub fn draft_edit(&self) -> glint::text_input::TextEdit {
        glint::text_input::TextEdit::from_parts_with_history(
            self.draft_title.clone(),
            self.draft_cursor,
            self.draft_anchor,
            self.draft_history.clone(),
        )
    }

    pub fn store_draft_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let changed = text != self.draft_title;
        self.draft_title = text;
        self.draft_cursor = cursor;
        self.draft_anchor = anchor;
        self.draft_history = history;
        changed
    }

    pub fn world_edit(&self) -> glint::text_input::TextEdit {
        glint::text_input::TextEdit::from_parts_with_history(
            self.world_query.clone(),
            self.world_cursor,
            self.world_anchor,
            self.world_history.clone(),
        )
    }

    pub fn store_world_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let changed = text != self.world_query;
        self.world_query = text;
        self.world_cursor = cursor;
        self.world_anchor = anchor;
        self.world_history = history;
        if changed {
            self.world_pager
                .set_page_count(self.world_page_count().max(1));
            self.world_pager.snap_to(0);
        }
        changed
    }

    pub fn sync_zones(&mut self, zones_csv: &str) {
        self.zones = parse_zones(zones_csv);
        // Saved zones are always searchable, even before any catalog load.
        let zones = self.zones.clone();
        self.zone_catalog = merge_zones(&[&zones, &self.zone_catalog]);
    }

    /// Search results for the chooser grid: ranked matches for the current
    /// query, or the first catalog zones (browse) while the field is empty.
    pub fn world_results(&self, limit: usize) -> Vec<String> {
        if self.world_query.trim().is_empty() {
            self.zone_catalog
                .iter()
                .filter(|zone| !self.zones.contains(zone))
                .take(limit)
                .cloned()
                .collect()
        } else {
            search_zones(&self.zone_catalog, &self.world_query, &self.zones, limit)
        }
    }

    /// Total chooser matches (drives the footer count and page count).
    pub fn world_match_count(&self) -> usize {
        if self.world_query.trim().is_empty() {
            self.zone_catalog
                .iter()
                .filter(|zone| !self.zones.contains(zone))
                .count()
        } else {
            search_zones(
                &self.zone_catalog,
                &self.world_query,
                &self.zones,
                usize::MAX,
            )
            .len()
        }
    }

    /// 3 columns × 4 rows of zones per gallery page.
    pub const WORLD_PAGE_SIZE: usize = 12;

    /// Number of gallery pages (never zero).
    pub fn world_page_count(&self) -> usize {
        (self.world_match_count() + Self::WORLD_PAGE_SIZE - 1) / Self::WORLD_PAGE_SIZE
    }

    /// Zones on the current page, already clamped to the available pages.
    #[cfg(test)]
    pub fn world_page_results(&self) -> Vec<String> {
        let all = self.world_results(usize::MAX);
        let start = self
            .world_pager
            .page()
            .min(self.world_page_count().saturating_sub(1))
            * Self::WORLD_PAGE_SIZE;
        all.into_iter()
            .skip(start)
            .take(Self::WORLD_PAGE_SIZE)
            .collect()
    }

    /// Clamps the current page after the query or catalog changes.
    pub fn clamp_world_page(&mut self) {
        let pages = self.world_page_count().max(1);
        self.world_pager.set_page_count(pages);
    }

    fn set_world_page(&mut self, page: isize, reduced: bool) -> bool {
        let pages = self.world_page_count().max(1);
        self.world_pager.set_page_count(pages);
        self.world_pager.reduced_motion = reduced;
        let target = page.clamp(0, pages as isize - 1) as usize;
        self.world_pager.set_page(target)
    }

    pub fn world_next_page(&mut self, reduced: bool) -> bool {
        self.set_world_page(self.world_pager.page() as isize + 1, reduced)
    }

    pub fn world_prev_page(&mut self, reduced: bool) -> bool {
        self.set_world_page(self.world_pager.page() as isize - 1, reduced)
    }

    #[cfg(test)]
    pub fn world_goto_page(&mut self, page: usize, reduced: bool) -> bool {
        self.set_world_page(page as isize, reduced)
    }

    pub fn begin_world_drag(&mut self, x: f32, page_w: f32) {
        // Dragging only makes sense on the settled-open chooser; a grab
        // mid-settle finishes that settle instantly (position snaps to the
        // target page, a sub-page jump the user immediately overrides).
        if !self.world_open || self.world_slide() < 0.999 || page_w <= 0.0 {
            return;
        }
        self.world_pager.begin_drag(x, page_w);
    }

    pub fn update_world_drag(&mut self, x: f32, reduced: bool) -> bool {
        self.world_pager.reduced_motion = reduced;
        self.world_pager.update_drag(x)
    }

    /// Releases a drag: past `threshold` px it settles onto the neighbouring
    /// page, otherwise it settles back. The painted position continues from
    /// wherever the finger left it — no snap. Returns true when the target
    /// page actually changed.
    pub fn end_world_drag(&mut self, threshold: f32, _page_w: f32, reduced: bool) -> bool {
        self.world_pager.reduced_motion = reduced;
        self.world_pager.end_drag(threshold)
    }

    /// Abandons a drag (pointer leave / cancelled press): the gallery
    /// settles smoothly back to the current page from the live position.
    pub fn cancel_world_drag(&mut self, reduced: bool) {
        self.world_pager.reduced_motion = reduced;
        self.world_pager.cancel_drag();
    }

    /// Cached UTC offset (minutes) for a zone, refreshed hourly in `tick`.
    pub fn zone_offset(&self, zone: &str) -> Option<i32> {
        self.zone_offsets.get(zone).map(|(_, offset)| *offset)
    }

    fn refresh_zone_offsets(&mut self, now: DateTime) {
        let stamp = now.naive_unix_seconds().div_euclid(3600);
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let mut wanted: Vec<String> = self.zones.clone();
        if self.world_searching {
            wanted.extend(self.world_results(12));
        }
        for zone in wanted {
            let fresh = self
                .zone_offsets
                .get(&zone)
                .is_some_and(|(at, _)| *at == stamp);
            if !fresh {
                if let Some(offset) = offset_minutes_at(&zone, unix) {
                    self.zone_offsets.insert(zone, (stamp, offset));
                }
            }
        }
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
        self.world_searching = false;
        self.world_open = false;
        self.world_sheet.snap_to(0);
        self.world_query.clear();
        self.world_cursor = 0;
        self.world_anchor = 0;
        self.world_history = glint::text_input::TextEditHistory::default();
        self.world_pager
            .set_page_count(self.world_page_count().max(1));
        self.world_pager.snap_to(0);
        self.hover = None;
        self.pressed = None;
        self.ripple = None;
        self.reset_caret_blink();
        let tab_index = self.tab.index() as f32;
        self.tab_slides.snap_to(self.tab.index());
        self.tab_indicator_pos = tab_index;
        self.tab_indicator_from = tab_index;
        self.tab_indicator_elapsed = 1.0;
        self.tab_indicator_animating = false;
    }

    /// Icon-fill blend for tab `idx`: only the outgoing and incoming
    /// tabs morph (source drains, destination fills); tabs the
    /// indicator merely passes over stay unfilled/inactive. (The old
    /// triangular kernel filled whichever tab the indicator was over,
    /// flashing Calendar accent-coloured on a Today→Timer switch.)
    pub fn tab_icon_fill(&self, idx: usize) -> f32 {
        let dest = self.tab.index() as f32;
        if !self.tab_indicator_animating || (self.tab_indicator_from - dest).abs() < 0.001 {
            return if (idx as f32 - dest).abs() < 0.5 {
                1.0
            } else {
                0.0
            };
        }
        let span = dest - self.tab_indicator_from;
        let p = ((self.tab_indicator_pos - self.tab_indicator_from) / span).clamp(0.0, 1.0);
        let from_idx = self.tab_indicator_from.round();
        if (idx as f32 - from_idx).abs() < 0.5 {
            1.0 - p
        } else if (idx as f32 - dest).abs() < 0.5 {
            p
        } else {
            0.0
        }
    }

    pub fn set_tab(&mut self, next: ClockTab, reduced: bool) {
        if self.tab == next {
            return;
        }
        self.tab_indicator_from = self.tab_indicator_pos;
        self.tab = next;
        self.draft_focused = false;
        self.tab_slides.reduced_motion = reduced;
        self.tab_slides.set_page(next.index());
        if reduced {
            self.tab_indicator_pos = next.index() as f32;
            self.tab_indicator_from = self.tab_indicator_pos;
            self.tab_indicator_elapsed = 1.0;
            self.tab_indicator_animating = false;
        } else {
            self.tab_indicator_elapsed = 0.0;
            self.tab_indicator_animating = true;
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
        self.draft_cursor = 0;
        self.draft_anchor = 0;
        self.draft_history = glint::text_input::TextEditHistory::default();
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

    /// Eased second-hand angle (degrees clockwise from 12) shared by the
    /// Today dial rotation and the World mini-clock second hands.
    pub fn second_angle_deg(&self) -> f32 {
        self.second_hand.angle_deg()
    }

    /// Chooser slide progress: 0 = fully down, 1 = fully up.
    pub fn world_slide(&self) -> f32 {
        self.world_sheet.position()
    }

    pub fn is_animating(&self) -> bool {
        self.second_hand.is_animating()
            || self.sw_running
            || self.pomo_running
            || self.timers.iter().any(|t| t.running)
            || self.tab_slides.is_animating()
            || self.tab_indicator_animating
            || self.month_slide_x.abs() > 0.1
            || (self.tab_indicator_pos - self.tab.index() as f32).abs() > 0.002
            || (self.today_hover_t > 0.002 && self.today_hover_t < 0.998)
            || self.world_sheet.is_animating()
            || self.world_pager.is_animating()
            || self.ripple_active()
    }

    pub fn tick(&mut self, dt: f32, now: DateTime, look: &LookConfig, reduced: bool) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        let mut changed = false;
        // Analog second hands glide over 260ms on the tick (all tabs, so
        // the angle is already synced when switching to Today/World).
        changed |= self.second_hand.advance(dt, now, reduced);
        // Press-ripple tween advances in real time with the frame clock;
        // reduced motion snaps it off. Painting reads the same tween, so
        // the wave always matches the parent element's current rect.
        let mut ripple_finished = false;
        if let Some((_, _, tween)) = &mut self.ripple {
            if reduced {
                tween.snap();
            } else {
                changed |= tween.advance(dt);
            }
            ripple_finished = !tween.is_active();
        }
        if ripple_finished {
            self.ripple = None;
        }
        // Daily background refresh of the IANA catalog and hourly DST-aware
        // prefetch of all zone offsets so the World chooser never stalls on
        // "Looking it up…".
        let unix_now = unix_now_secs();
        self.zone_fetcher.ensure_fresh(self.zone_catalog_at);
        let mut catalog_changed = false;
        if let Some(fresh) = self.zone_fetcher.poll() {
            let merged = merge_zones(&[&self.zone_catalog, &fresh]);
            if merged != self.zone_catalog {
                self.zone_catalog = merged;
                self.zone_catalog_source = "iana.org + system".to_owned();
                catalog_changed = true;
                changed = true;
            }
            // Record the fetch time even when nothing changed, so the
            // daily cadence holds instead of refetching every tick.
            self.zone_catalog_at = unix_now;
            save_catalog(&self.zone_catalog, "iana.org", self.zone_catalog_at);
        }
        self.offset_prefetcher
            .ensure_fresh(&self.zone_catalog, unix_now, catalog_changed);
        if let Some((stamp, batch)) = self.offset_prefetcher.poll() {
            let before = self.zone_offsets.len();
            for (zone, offset) in batch {
                let updated = self
                    .zone_offsets
                    .get(&zone)
                    .is_none_or(|(at, off)| *at != stamp || *off != offset);
                if updated {
                    self.zone_offsets.insert(zone, (stamp, offset));
                    changed = true;
                }
            }
            changed |= self.zone_offsets.len() != before;
        }
        if self.tab == ClockTab::World {
            let offsets_before = self.zone_offsets.len();
            self.refresh_zone_offsets(now);
            changed |= self.zone_offsets.len() != offsets_before;
        }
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
        let tab_dur = if reduced {
            0.0
        } else {
            (look.bar_ms(320.0) / 1000.0).max(0.05)
        };
        self.tab_slides.reduced_motion = reduced;
        self.tab_slides.duration = tab_dur;
        if self.tab_slides.advance(dt) {
            changed = true;
        }
        let target_idx = self.tab.index() as f32;
        if self.tab_indicator_animating {
            if reduced || tab_dur <= 0.0 {
                self.tab_indicator_pos = target_idx;
                self.tab_indicator_from = target_idx;
                self.tab_indicator_elapsed = 1.0;
                self.tab_indicator_animating = false;
            } else {
                self.tab_indicator_elapsed += dt;
                let raw = (self.tab_indicator_elapsed / tab_dur).clamp(0.0, 1.0);
                let spatial = cubic_bezier_ease(raw, 0.42, 1.67, 0.21, 0.9);
                self.tab_indicator_pos =
                    self.tab_indicator_from + (target_idx - self.tab_indicator_from) * spatial;
                if raw >= 1.0 {
                    self.tab_indicator_pos = target_idx;
                    self.tab_indicator_from = target_idx;
                    self.tab_indicator_elapsed = 1.0;
                    self.tab_indicator_animating = false;
                }
            }
            changed = true;
        }
        if self.month_slide_x.abs() > 0.05 {
            let dur = if reduced {
                0.0
            } else {
                (look.ms(320.0) / 1000.0).max(0.05)
            };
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
            let step = if reduced {
                1.0
            } else {
                (dt * 10.0).clamp(0.0, 1.0)
            };
            self.today_hover_t += (today_target - self.today_hover_t) * step;
            changed = true;
        }
        if self.tab == ClockTab::World {
            self.clamp_world_page();
        }
        let world_page_dur = if reduced {
            0.0
        } else {
            (look.bar_ms(220.0) / 1000.0).max(0.05)
        };
        self.world_pager.reduced_motion = reduced;
        self.world_pager.duration = world_page_dur;
        if self.world_pager.advance(dt) {
            changed = true;
        }
        // The chooser slide runs even if the user leaves the World tab mid
        // exit, so deferred dismissal always completes.
        let world_slide_dur = if reduced {
            0.0
        } else {
            (look.bar_ms(280.0) / 1000.0).max(0.05)
        };
        self.world_sheet.reduced_motion = reduced;
        self.world_sheet.duration = world_slide_dur;
        if self.world_sheet.advance(dt) {
            changed = true;
        }
        // Dismissal is deferred: clear the query only once the chooser has
        // finished sliding back down.
        if !self.world_open && self.world_sheet.position() <= 0.001 && self.world_searching {
            self.world_searching = false;
            self.world_query.clear();
            self.world_cursor = 0;
            self.world_anchor = 0;
            self.world_history = glint::text_input::TextEditHistory::default();
            self.world_pager.snap_to(0);
            changed = true;
        }
        changed
    }

    fn start_world_slide(&mut self, open: bool, reduced: bool) {
        self.world_open = open;
        if open {
            self.world_searching = true;
            self.world_pager
                .set_page_count(self.world_page_count().max(1));
            self.world_pager.snap_to(0);
        } else {
            self.world_pager.snap();
        }
        self.world_sheet.reduced_motion = reduced;
        self.world_sheet.set_page(if open { 1 } else { 0 });
    }

    fn close_world_search(&mut self, reduced: bool) {
        if !self.world_open && !self.world_searching {
            return;
        }
        self.start_world_slide(false, reduced);
        if reduced {
            // Reduced motion snaps the slide home, so dismissal is immediate.
            self.world_searching = false;
            self.world_query.clear();
            self.world_cursor = 0;
            self.world_anchor = 0;
            self.world_history = glint::text_input::TextEditHistory::default();
            self.world_pager.snap_to(0);
        }
    }

    pub fn advance_pomo(&mut self) {
        if self.pomo_focus {
            self.pomo_focus = false;
            self.pomo_remaining_secs = if self.pomo_round >= self.pomo_rounds {
                self.pomo_break_secs * 3.0
            } else {
                self.pomo_break_secs
            };
        } else {
            self.pomo_focus = true;
            if self.pomo_round >= self.pomo_rounds {
                self.pomo_round = 1;
            } else {
                self.pomo_round += 1;
            }
            self.pomo_remaining_secs = self.pomo_focus_secs;
        }
        self.pomo_running = self.pomo_auto_start;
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
                self.reset_caret_blink();
            }
            ClockHit::CalPrev => self.page_month(-1, reduced),
            ClockHit::CalNext => self.page_month(1, reduced),
            ClockHit::CalToday => {
                let delta =
                    (now.year - self.view_year) * 12 + (now.month as i32 - self.view_month as i32);
                if delta != 0 {
                    self.page_month(delta, reduced);
                }
                self.sel_year = now.year;
                self.sel_month = now.month;
                self.sel_day = now.day;
            }
            ClockHit::CalDay { year, month, day } => {
                if (year, month) != (self.view_year, self.view_month) {
                    let delta =
                        (year - self.view_year) * 12 + (month as i32 - self.view_month as i32);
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
            ClockHit::WorldToggleSearch => {
                if self.world_open {
                    self.close_world_search(reduced);
                } else {
                    self.start_world_slide(true, reduced);
                    self.reset_caret_blink();
                }
            }
            ClockHit::WorldCloseSearch => self.close_world_search(reduced),
            ClockHit::WorldSearchField => {
                self.world_searching = true;
                self.reset_caret_blink();
            }
            ClockHit::WorldAddZone(tz) => {
                if !self.zones.iter().any(|item| item == &tz) {
                    self.zones.push(tz);
                    self.close_world_search(reduced);
                    return Some(self.zones.join(","));
                }
            }
            ClockHit::WorldGrid => {}
            ClockHit::WorldPrevPage => {
                self.world_prev_page(reduced);
            }
            ClockHit::WorldNextPage => {
                self.world_next_page(reduced);
            }
            ClockHit::Outside | ClockHit::Panel => {}
        }
        None
    }
}

fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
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
