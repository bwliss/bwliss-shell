// SPDX-License-Identifier: LicenseRef-Unknown
//! Native Lucid-style Clock dialog (`Today`, `Calendar`, `Timer`, `Stopwatch`, `World`).

use std::f32::consts::{FRAC_PI_2, TAU};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bwliss_shell::design::{STATE_HOVER, STATE_PRESSED};
use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::{Cubic, MaterialShape, ShapeGeometry};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widgets::{days_in_month, local_utc_offset_minutes, DateTime, WeatherInfo};
use serde::{Deserialize, Serialize};

use crate::render::paint::{cubic_bezier_ease, Rect};
use crate::render::{text_vcenter, with_alpha, FontFamily, MaterialRipple, Rgba, Scene, TextAnchor};

mod calendar;
mod state;
mod timers;
mod today;
mod world;

pub use calendar::*;
pub use state::*;
pub use timers::*;
pub use today::*;
pub use world::*;

const PANEL_MAX_W: f32 = 720.0;
const PANEL_PAD: f32 = 16.0;
const TABS_H: f32 = 46.0;
const VIEWPORT_H: f32 = 404.0;
const TAB_GAP: f32 = 10.0;
const TIMER_PRESETS: &[(u64, &str)] = &[
    (60, "1 min"),
    (300, "5 min"),
    (600, "10 min"),
    (900, "15 min"),
    (1500, "25 min"),
    (3600, "1 h"),
];
const WORLD_PRESETS: &[(&str, i32)] = &[
    ("UTC", 0),
    ("Europe/London", 0),
    ("Europe/Paris", 60),
    ("Europe/Berlin", 60),
    ("Europe/Moscow", 180),
    ("America/New_York", -300),
    ("America/Chicago", -360),
    ("America/Denver", -420),
    ("America/Los_Angeles", -480),
    ("America/Sao_Paulo", -180),
    ("Asia/Dubai", 240),
    ("Asia/Kolkata", 330),
    ("Asia/Singapore", 480),
    ("Asia/Tokyo", 540),
    ("Asia/Seoul", 540),
    ("Australia/Sydney", 660),
    ("Pacific/Auckland", 780),
];

pub struct ClockUi {
    pub scene: Scene,
    pub sliding_content: Option<Scene>,
    #[allow(dead_code)]
    pub panel: Rect,
    hits: Vec<(Rect, ClockHit)>,
}

impl ClockUi {
    pub fn ripple_at(&self, x: f32, y: f32, look: &LookConfig) -> Option<MaterialRipple> {
        let (rect, hit) = self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y))?;
        (!matches!(hit, ClockHit::Outside | ClockHit::Panel))
            .then(|| MaterialRipple::new(*rect, (x, y), look.rad(12.0).min(rect.h * 0.5)))
    }

    pub fn hit(&self, x: f32, y: f32) -> ClockHit {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map_or(ClockHit::Outside, |(_, hit)| hit.clone())
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn weather_icon_and_label(code: u16, is_day: bool) -> (&'static str, &'static str) {
    // Bands follow Lucid `WeatherSource.kindFor` thresholds (see
    // `widgets::weather_kind`); only the badge glyph names and labels
    // are local to this dialog.
    match code {
        0 => (if is_day { "sunny" } else { "clear_night" }, "Clear"),
        1..=3 => (if is_day { "partly_cloudy_day" } else { "partly_cloudy_night" }, "Partly cloudy"),
        4..=48 => ("foggy", "Fog"),
        49..=67 => ("rainy", "Rain"),
        68..=77 => ("weather_snowy", "Snow"),
        78..=82 => ("rainy", "Rain"),
        83..=86 => ("weather_snowy", "Snow"),
        87..=99 => ("thunderstorm", "Storm"),
        _ => ("cloud", "Cloudy"),
    }
}

fn ring_arc(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    start_angle: f32,
    sweep_angle: f32,
    color: Rgba,
) {
    if sweep_angle.abs() < 0.01 || radius <= thickness {
        return;
    }
    let steps = ((sweep_angle.abs() / TAU) * 64.0).ceil().clamp(4.0, 64.0) as usize;
    let r_out = radius;
    let r_in = (radius - thickness).max(1.0);
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity((steps + 1) * 2);
    for i in 0..=steps {
        let a = start_angle + sweep_angle * (i as f32 / steps as f32);
        pts.push((cx + a.cos() * r_out, cy + a.sin() * r_out));
    }
    for i in (0..=steps).rev() {
        let a = start_angle + sweep_angle * (i as f32 / steps as f32);
        pts.push((cx + a.cos() * r_in, cy + a.sin() * r_in));
    }
    let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);
    let mut cubics = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        cubics.push(Cubic::straight_line(
            (a.0 - min_x) / w,
            (a.1 - min_y) / h,
            (b.0 - min_x) / w,
            (b.1 - min_y) / h,
        ));
    }
    scene.shape_outline(
        min_x,
        min_y,
        w,
        h,
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5])),
        color,
    );
}

fn state_overlay(scene: &mut Scene, r: Rect, rad: f32, theme: &ThemePalette, hit: &ClockHit, state: &ClockDialogState) {
    let alpha = if state.pressed.as_ref() == Some(hit) {
        STATE_PRESSED
    } else if state.hover.as_ref() == Some(hit) {
        STATE_HOVER
    } else {
        0.0
    };
    if alpha > 0.0 {
        scene.round_rect(r.x, r.y, r.w, r.h, rad, with_alpha(rgba(theme.on_surface, 1.0), alpha));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_clock_dialog(
    state: &ClockDialogState,
    now: DateTime,
    weather: Option<&WeatherInfo>,
    theme: &ThemePalette,
    look: &LookConfig,
    screen_w: f32,
    screen_h: f32,
    anchor: Option<Rect>,
    bar_offset: f32,
) -> ClockUi {
    let pad = look.dp(PANEL_PAD);
    let tabs_h = look.dp(TABS_H);
    let tab_gap = look.dp(TAB_GAP);
    let view_h = look.dp(VIEWPORT_H);
    let panel_w = look.dp(PANEL_MAX_W).min((screen_w - look.dp(34.0)).max(320.0));
    let panel_h = (pad + tabs_h + tab_gap + view_h + pad)
        .min((screen_h - bar_offset - look.dp(16.0)).max(260.0));
    let panel_x = anchor
        .map_or((screen_w - panel_w) * 0.5, |a| a.cx() - panel_w * 0.5)
        .clamp(look.dp(12.0), (screen_w - panel_w - look.dp(12.0)).max(look.dp(12.0)));
    let panel_y = if look.bar.position == "bottom" {
        (screen_h - bar_offset - panel_h).max(look.dp(12.0))
    } else {
        bar_offset.clamp(0.0, (screen_h - panel_h).max(0.0))
    };
    let panel = Rect {
        x: panel_x.round(),
        y: panel_y.round(),
        w: panel_w.round(),
        h: panel_h.round(),
    };
    let radius = look.rad(28.0).min(panel.h * 0.5);
    let glass = look.glass_alpha.clamp(0.86, 0.98);

    let mut scene = Scene::new([0.0; 4]);
    let mut hits = vec![
        (Rect { x: 0.0, y: 0.0, w: screen_w, h: screen_h }, ClockHit::Outside),
        (panel, ClockHit::Panel),
    ];
    scene.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        radius,
        1.0,
        rgba(theme.surface_container, glass),
        rgba(theme.outline_variant, 0.5),
    );

    // Inline M3 tab bar.
    let tabs_x = panel.x + pad;
    let tabs_y = panel.y + look.dp(10.0);
    let tabs_w = panel.w - pad * 2.0;
    let tab_w = tabs_w / ClockTab::ALL.len() as f32;
    scene.rect(
        tabs_x,
        tabs_y + tabs_h - 1.0,
        tabs_w,
        1.0,
        rgba(theme.outline_variant, 0.45),
    );
    for (idx, tab) in ClockTab::ALL.iter().copied().enumerate() {
        let rect = Rect {
            x: tabs_x + idx as f32 * tab_w,
            y: tabs_y,
            w: tab_w,
            h: tabs_h,
        };
        let hit = ClockHit::Tab(tab);
        let active = state.tab == tab;
        state_overlay(&mut scene, rect, look.rad(12.0), theme, &hit, state);
        let ink = if active {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        };
        let icon_s = look.dp(20.0);
        let label_s = look.fs(13.5);
        let total_w = icon_s + look.dp(8.0) + tab.label().chars().count() as f32 * label_s * 0.52;
        let start_x = rect.cx() - total_w * 0.5;
        scene.text_anchored(
            start_x + icon_s * 0.5,
            text_vcenter(rect.cy(), icon_s),
            tab.icon(),
            icon_s,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if active {
            if let Some(last) = scene.texts.last_mut() {
                last.symbol_filled = true;
            }
        }
        scene.text(
            start_x + icon_s + look.dp(8.0),
            text_vcenter(rect.cy(), label_s),
            tab.label(),
            label_s,
            if active { 600 } else { 500 },
            ink,
            FontFamily::Sans,
        );
        hits.push((rect, hit));
    }
    let ind_w = (tab_w * 0.58).max(look.dp(24.0));
    let ind_cx = tabs_x + (state.tab_indicator_pos + 0.5) * tab_w;
    scene.round_rect_radii(
        ind_cx - ind_w * 0.5,
        tabs_y + tabs_h - look.dp(3.0),
        ind_w,
        look.dp(3.0),
        [look.dp(3.0), look.dp(3.0), 0.0, 0.0],
        rgba(theme.primary, 1.0),
    );

    let vp = Rect {
        x: panel.x + pad,
        y: tabs_y + tabs_h + tab_gap,
        w: panel.w - pad * 2.0,
        h: (panel.bottom() - pad - (tabs_y + tabs_h + tab_gap)).max(120.0),
    };
    let sliding = state.tab_slide_t < 1.0;
    let mut pages = Scene::new([0.0; 4]);
    pages.clip = Some([vp.x, vp.y, vp.w, vp.h]);
    for tab in ClockTab::ALL {
        let offset = (tab.index() as f32 - state.tab_page_pos) * vp.w;
        if (!sliding && tab != state.tab) || offset.abs() >= vp.w {
            continue;
        }
        let page_rect = Rect { x: vp.x + offset, ..vp };
        let mut page_hits = Vec::new();
        let target = if sliding { &mut pages } else { &mut scene };
        match tab {
            ClockTab::Today => paint_today(target, &mut page_hits, page_rect, state, now, weather, theme, look),
            ClockTab::Calendar => paint_calendar(target, &mut page_hits, page_rect, state, now, theme, look),
            ClockTab::Timer => paint_timers(target, &mut page_hits, page_rect, state, theme, look),
            ClockTab::Stopwatch => paint_stopwatch(target, &mut page_hits, page_rect, state, theme, look),
            ClockTab::World => paint_world(target, &mut page_hits, page_rect, state, now, theme, look),
        }
        if tab == state.tab {
            hits.extend(page_hits.into_iter().filter_map(|(rect, hit)| {
                let x = rect.x.max(vp.x);
                let y = rect.y.max(vp.y);
                let w = rect.right().min(vp.right()) - x;
                let h = rect.bottom().min(vp.bottom()) - y;
                (w > 0.0 && h > 0.0).then_some((Rect { x, y, w, h }, hit))
            }));
        }
    }
    ClockUi { scene, sliding_content: sliding.then_some(pages), panel, hits }
}

pub fn clock_entrance_frame(
    scene: Scene,
    anchor: Option<Rect>,
    shown_at: Instant,
    closing_at: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> (Scene, bool, bool) {
    if reduced {
        return (scene, false, closing_at.is_some());
    }
    let origin = anchor.map_or((0.0, 0.0), |a| (a.cx(), a.bottom()));
    if let Some(closed) = closing_at {
        let dur = (look.bar_ms(190.0) / 1000.0).max(0.01);
        let elapsed = now.saturating_duration_since(closed).as_secs_f32();
        if elapsed >= dur {
            return (Scene::new([0.0; 4]), false, true);
        }
        let t = (elapsed / dur).clamp(0.0, 1.0);
        let eased = cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15);
        let mut frame = Scene::new([0.0; 4]);
        frame.append_scaled_transformed(
            &scene,
            origin,
            1.0 - 0.08 * eased,
            (0.0, -look.dp(8.0) * eased),
            1.0 - eased,
        );
        return (frame.blurred(eased * look.dp(24.0)), true, false);
    }
    let dur = (look.bar_ms(320.0) / 1000.0).max(0.01);
    let elapsed = now.saturating_duration_since(shown_at).as_secs_f32();
    if elapsed >= dur {
        return (scene, false, false);
    }
    let t = (elapsed / dur).clamp(0.0, 1.0);
    let eased = cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0);
    let mut frame = Scene::new([0.0; 4]);
    frame.append_scaled_transformed(
        &scene,
        origin,
        0.92 + 0.08 * eased,
        (0.0, -look.dp(8.0) * (1.0 - eased)),
        eased,
    );
    (frame.blurred((1.0 - eased) * look.dp(28.0)), true, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_all_five_tabs_and_routes_hits() {
        let now = DateTime { year: 2026, month: 12, day: 19, hour: 15, minute: 30, second: 45 };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = ClockDialogState::new(now, "Europe/London,Asia/Tokyo");
        for tab in ClockTab::ALL {
            state.set_tab(tab, true);
            let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            assert!(!ui.scene.rects.is_empty());
            assert_eq!(ui.hit(4.0, 4.0), ClockHit::Outside);
        }
        state.set_tab(ClockTab::Timer, true);
        state.activate(ClockHit::TimerPreset(60), now, true);
        state.activate(ClockHit::TimerPrimary, now, true);
        assert_eq!(state.timers.len(), 1);
        assert!(state.timers[0].running);
        assert!(state.tick(1.0, now, &look, true));
        assert!(state.timers[0].remaining_secs < 60.0);
    }

    #[test]
    fn weather_bands_match_lucid_kindfor() {
        assert_eq!(weather_icon_and_label(0, true).0, "sunny");
        assert_eq!(weather_icon_and_label(0, false).0, "clear_night");
        for code in 1..=3 {
            assert_eq!(weather_icon_and_label(code, true).0, "partly_cloudy_day");
            assert_eq!(weather_icon_and_label(code, false).0, "partly_cloudy_night");
        }
        assert_eq!(weather_icon_and_label(4, true).0, "foggy");
        assert_eq!(weather_icon_and_label(49, true).0, "rainy");
        assert_eq!(weather_icon_and_label(68, true).0, "weather_snowy");
        assert_eq!(weather_icon_and_label(80, true).0, "rainy");
        assert_eq!(weather_icon_and_label(85, true).0, "weather_snowy");
        assert_eq!(weather_icon_and_label(87, true).0, "thunderstorm");
        assert_eq!(weather_icon_and_label(100, true).0, "cloud");
    }

    #[test]
    fn reminder_repeat_rules_match_expected_days() {
        let r = Reminder {
            id: 1,
            title: "Standup".to_owned(),
            year: 2026,
            month: 12,
            day: 14, // Monday
            hour: 9,
            minute: 30,
            repeat: "weekdays".to_owned(),
        };
        assert!(r.occurs_on(2026, 12, 18)); // Friday
        assert!(!r.occurs_on(2026, 12, 19)); // Saturday
        assert!(!r.occurs_on(2026, 12, 13)); // prior Sunday
    }
}
