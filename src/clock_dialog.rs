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

use crate::render::paint::{cubic_bezier_ease, paint_inline_text_edit, Rect};
use crate::render::{line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

mod calendar;
mod state;
mod timers;
mod timezones;
mod today;
mod world;

pub use calendar::*;
pub use state::*;
pub use timers::*;
pub use timezones::*;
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
// World-clock zones and offsets come from the timezone catalog in
// `timezones.rs` (IANA online cache + system tzdata), never a short
// hardcoded list.

pub struct ClockUi {
    pub scene: Scene,
    pub sliding_content: Option<Scene>,
    /// Saved-layer scene composited *below* `sliding_content` (World
    /// chooser transitions only; see `paint_world`).
    pub under_content: Option<Scene>,
    #[allow(dead_code)]
    pub panel: Rect,
    /// Page viewport the tab/chooser layers are clipped to.
    pub vp: Rect,
    hits: Vec<(Rect, ClockHit)>,
}

impl ClockUi {
    /// Topmost hit entry (rect + hit) at a point, for press-ripple capture
    /// (the rect is the parent element's painted bounds at press time).
    pub fn hit_entry(&self, x: f32, y: f32) -> Option<(Rect, ClockHit)> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(rect, hit)| (*rect, hit.clone()))
    }

    pub fn hit(&self, x: f32, y: f32) -> ClockHit {
        self.hit_entry(x, y)
            .map_or(ClockHit::Outside, |(_, hit)| hit)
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

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn weather_icon_and_label(code: u16, is_day: bool) -> (&'static str, &'static str) {
    // Bands follow Lucid `WeatherSource.kindFor` thresholds (see
    // `widgets::weather_kind`); only the badge glyph names and labels
    // are local to this dialog.
    match code {
        0 => (if is_day { "sunny" } else { "clear_night" }, "Clear"),
        1..=3 => (
            if is_day {
                "partly_cloudy_day"
            } else {
                "partly_cloudy_night"
            },
            "Partly cloudy",
        ),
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
    mut sweep_angle: f32,
    color: Rgba,
) {
    if sweep_angle.abs() < 0.01 || radius <= thickness {
        return;
    }
    let mut start = start_angle;
    if sweep_angle < 0.0 {
        start += sweep_angle;
        sweep_angle = -sweep_angle;
    }
    scene.ring_arc(
        cx - radius,
        cy - radius,
        radius * 2.0,
        radius * 2.0,
        thickness,
        start,
        sweep_angle,
        color,
    );
}

fn state_overlay(
    scene: &mut Scene,
    r: Rect,
    rad: f32,
    theme: &ThemePalette,
    hit: &ClockHit,
    state: &ClockDialogState,
) {
    let alpha = if state.pressed.as_ref() == Some(hit) {
        STATE_PRESSED
    } else if state.hover.as_ref() == Some(hit) {
        STATE_HOVER
    } else {
        0.0
    };
    if alpha > 0.0 {
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            with_alpha(rgba(theme.on_surface, 1.0), alpha),
        );
    }
    paint_ripple(scene, r, rad, theme, hit, state);
}

/// Paints the in-flight press ripple for `hit` clipped to this element's
/// exact rect/radius (Lucid `StateLayer`, mirroring Configure System):
/// the wave grows from the press point recorded relative to the parent
/// rect, so it tracks the parent through chooser slides, paging drags,
/// settles and the dialog entrance transform — never an overlay orphan.
fn paint_ripple(
    scene: &mut Scene,
    r: Rect,
    rad: f32,
    theme: &ThemePalette,
    hit: &ClockHit,
    state: &ClockDialogState,
) {
    let Some((ripple_hit, local, tween)) = &state.ripple else {
        return;
    };
    if ripple_hit != hit {
        return;
    }
    let (grow, fade) = tween.progress();
    glint::widgets::press_ripple(
        scene,
        r,
        [rad; 4],
        *local,
        grow,
        fade,
        0.12,
        rgba(theme.on_surface, 1.0),
    );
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
    let panel_w = look
        .dp(PANEL_MAX_W)
        .min((screen_w - look.dp(34.0)).max(320.0));
    let panel_h = (pad + tabs_h + tab_gap + view_h + pad)
        .min((screen_h - bar_offset - look.dp(16.0)).max(260.0));
    let panel_x = anchor
        .map_or((screen_w - panel_w) * 0.5, |a| a.cx() - panel_w * 0.5)
        .clamp(
            look.dp(12.0),
            (screen_w - panel_w - look.dp(12.0)).max(look.dp(12.0)),
        );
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
    // Match the control centre panel opacity exactly (shared glass level).
    let glass = if look.glass_alpha.is_finite() {
        look.glass_alpha.clamp(0.0, 1.0)
    } else {
        0.32
    };

    let mut scene = Scene::new([0.0; 4]);
    let mut hits = vec![
        (
            Rect {
                x: 0.0,
                y: 0.0,
                w: screen_w,
                h: screen_h,
            },
            ClockHit::Outside,
        ),
        (panel, ClockHit::Panel),
    ];
    scene.outlined_round_rect_radii(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        look.bar_panel_radii(
            radius,
            (panel.x, panel.right()),
            anchor.map(|r| (r.x, r.right())),
        ),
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
        state_overlay(&mut scene, rect, look.rad(12.0), theme, &hit, state);
        // Ink follows the same source/destination blend as the icon
        // fill, so pass-through tabs never flash accent mid-switch.
        let fill = state.tab_icon_fill(idx);
        let ink = mix_rgba(
            rgba(theme.on_surface_variant, 1.0),
            rgba(theme.primary, 1.0),
            fill,
        );
        let icon_s = look.dp(20.0);
        let label_s = look.fs(13.5);
        let total_w = icon_s + look.dp(8.0) + tab.label().chars().count() as f32 * label_s * 0.52;
        let start_x = rect.cx() - total_w * 0.5;
        glint::navigation::paint_tab_glyph_label(
            &mut scene,
            Some(start_x + icon_s * 0.5),
            start_x + icon_s + look.dp(8.0),
            rect.cy(),
            Some(tab.icon()),
            tab.label(),
            icon_s,
            400,
            label_s,
            (500.0 + 100.0 * fill).round() as u16,
            ink,
            ink,
        );
        if let Some(item) = scene
            .texts
            .iter_mut()
            .rev()
            .find(|t| t.family == FontFamily::Icons)
        {
            item.icon_fill = Some(fill);
        }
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
    let sliding = state.tab_slides.is_animating();
    // The World chooser slides through the bottom of the viewport. Paint it
    // into the clipped page layer (never the base scene) so partially
    // intersecting controls are cropped by the scissor, not culled. The
    // saved layer goes into a separate under-layer (same clip) composited
    // below the chooser layer, so the sliding sheet truly covers it —
    // within one scene, batched texts/shapes would draw over the sheet.
    let world_chooser_visible =
        state.world_searching && (state.world_open || state.world_slide() > 0.001);
    let clipped = sliding || world_chooser_visible;
    let mut pages = Scene::new([0.0; 4]);
    pages.clip = Some([vp.x, vp.y, vp.w, vp.h]);
    let mut under = Scene::new([0.0; 4]);
    under.clip = Some([vp.x, vp.y, vp.w, vp.h]);
    let visible_tabs = state.tab_slides.visible_range();
    for tab in ClockTab::ALL {
        if !visible_tabs.contains(&tab.index()) || (!sliding && tab != state.tab) {
            continue;
        }
        let offset = state.tab_slides.offset(tab.index(), vp.w);
        let page_rect = Rect {
            x: vp.x + offset,
            ..vp
        };
        let mut page_hits = Vec::new();
        let target = if clipped { &mut pages } else { &mut scene };
        match tab {
            ClockTab::Today => paint_today(
                target,
                &mut page_hits,
                page_rect,
                state,
                now,
                weather,
                theme,
                look,
            ),
            ClockTab::Calendar => {
                paint_calendar(target, &mut page_hits, page_rect, state, now, theme, look)
            }
            ClockTab::Timer => paint_timers(target, &mut page_hits, page_rect, state, theme, look),
            ClockTab::Stopwatch => {
                paint_stopwatch(target, &mut page_hits, page_rect, state, theme, look)
            }
            ClockTab::World => paint_world(
                target,
                world_chooser_visible.then_some(&mut under),
                &mut page_hits,
                page_rect,
                state,
                now,
                theme,
                look,
            ),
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
    let under_content = world_chooser_visible
        && !(under.rects.is_empty() && under.texts.is_empty() && under.shapes.is_empty());
    ClockUi {
        scene,
        sliding_content: clipped.then_some(pages),
        under_content: under_content.then_some(under),
        panel,
        vp,
        hits,
    }
}

pub fn clock_entrance_frame(
    scene: Scene,
    face: Rect,
    anchor: Option<Rect>,
    shown_at: Instant,
    closing_at: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> (Scene, bool, bool) {
    // Control-centre rect morph (matching `panel_transition` in the
    // shell): the panel rect grows/shrinks between the anchor pill and
    // its settled rect (right edge pinned, radius morphing) while the
    // unscaled content fades in behind a delay and is clipped to the
    // morphing rect; 220ms emphasized-accel exit. The scene clip is
    // intersected with the morph rect so clipped page layers never
    // spill outside the animated panel.
    if reduced {
        return (scene, false, closing_at.is_some());
    }
    let fraction = |elapsed_ms: f32, duration_ms: f32| -> f32 {
        if duration_ms <= 0.0 {
            if elapsed_ms >= 0.0 {
                1.0
            } else {
                0.0
            }
        } else {
            (elapsed_ms / duration_ms).clamp(0.0, 1.0)
        }
    };
    let morph_ms = look.bar_ms(360.0);
    let (duration_ms, elapsed_ms) = if let Some(closed) = closing_at {
        (
            look.bar_ms(200.0),
            now.saturating_duration_since(closed).as_secs_f32() * 1000.0,
        )
    } else {
        (
            morph_ms,
            now.saturating_duration_since(shown_at).as_secs_f32() * 1000.0,
        )
    };
    if closing_at.is_some() && elapsed_ms >= duration_ms {
        return (Scene::new([0.0; 4]), false, true);
    }
    if closing_at.is_none() && elapsed_ms >= morph_ms.max(look.bar_ms(70.0) + look.bar_ms(180.0)) {
        return (scene, false, false);
    }
    let linear = fraction(elapsed_ms, duration_ms);
    let p = if closing_at.is_some() {
        (1.0 - cubic_bezier_ease(linear, 0.3, 0.0, 0.8, 0.15)).clamp(0.0, 1.0)
    } else {
        cubic_bezier_ease(linear, 0.05, 0.7, 0.1, 1.12).max(0.0)
    };
    let face_radius = face_rect_radius(&scene, face);
    let start = anchor.unwrap_or(Rect {
        x: face.cx() - face.w * 0.5,
        y: face.y - look.dp(8.0),
        w: face.w,
        h: look.dp(30.0),
    });
    let mix = |from: f32, to: f32| from + (to - from) * p;
    let w = mix(start.w, face.w);
    let h = mix(start.h, face.h);
    let morph_rect = Rect {
        x: mix(start.x + start.w, face.x + face.w) - w,
        y: if look.bar.position == "bottom" {
            mix(start.bottom(), face.bottom()) - h
        } else {
            mix(start.y, face.y)
        },
        w,
        h,
    };
    let morph_radius = mix((start.h * 0.5).min(face_radius), face_radius);
    let content_alpha = if closing_at.is_some() {
        p.powf(1.4)
    } else {
        let t = fraction(elapsed_ms - look.bar_ms(70.0), look.bar_ms(180.0));
        1.0 - (1.0 - t).powi(3)
    };
    let blur = if closing_at.is_some() {
        look.dp(16.0) * (1.0 - p)
    } else {
        look.dp(16.0) * (1.0 - fraction(elapsed_ms, look.bar_ms(200.0)))
    };

    let orig_clip = scene.clip;
    let mut content = scene;
    let face_index = content.rects.iter().position(|rect| {
        (rect.x - face.x).abs() < 1.0
            && (rect.y - face.y).abs() < 1.0
            && (rect.w - face.w).abs() < 1.0
            && (rect.h - face.h).abs() < 1.0
    });
    let mut frame = Scene::new([0.0; 4]);
    if let Some(face_index) = face_index {
        let face_rect = content.rects.remove(face_index);
        let radii = face_rect.radii.map(|r| mix((start.h * 0.5).min(r), r));
        if let Some((width, ink)) = face_rect.border {
            frame.outlined_round_rect_radii(
                morph_rect.x,
                morph_rect.y,
                morph_rect.w,
                morph_rect.h,
                radii,
                width,
                face_rect.fill,
                ink,
            );
        } else {
            frame.round_rect(
                morph_rect.x,
                morph_rect.y,
                morph_rect.w,
                morph_rect.h,
                morph_radius,
                face_rect.fill,
            );
        }
    }
    frame.append_transformed(&content, (0.0, 0.0), content_alpha);
    frame.clip = Some(match orig_clip {
        Some([cx, cy, cw, ch]) => {
            let x0 = morph_rect.x.max(cx);
            let y0 = morph_rect.y.max(cy);
            let x1 = morph_rect.right().min(cx + cw);
            let y1 = morph_rect.bottom().min(cy + ch);
            [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
        }
        None => [morph_rect.x, morph_rect.y, morph_rect.w, morph_rect.h],
    });
    (frame.blurred(blur), true, false)
}

fn face_rect_radius(scene: &Scene, face: Rect) -> f32 {
    scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - face.x).abs() < 1.0
                && (rect.y - face.y).abs() < 1.0
                && (rect.w - face.w).abs() < 1.0
                && (rect.h - face.h).abs() < 1.0
        })
        .map_or(look_radius_default(), |rect| rect.radii[0])
}

fn look_radius_default() -> f32 {
    28.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_all_five_tabs_and_routes_hits() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = ClockDialogState::new(now, "Europe/London,Asia/Tokyo");
        for tab in ClockTab::ALL {
            state.set_tab(tab, true);
            let ui =
                build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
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
    fn tab_icons_morph_fill_from_indicator_position() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = ClockDialogState::new(now, "Europe/London");
        let fill_for = |state: &ClockDialogState, tab: ClockTab| -> f32 {
            let ui = build_clock_dialog(state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            ui.scene
                .texts
                .iter()
                .find(|text| text.family == FontFamily::Icons && text.text == tab.icon())
                .and_then(|text| text.icon_fill)
                .unwrap_or(-1.0)
        };

        // Settled on Today: exact 1/0 outlines for the five tab icons.
        state.tab_indicator_pos = 0.0;
        assert_eq!(fill_for(&state, ClockTab::Today), 1.0);
        assert_eq!(fill_for(&state, ClockTab::Calendar), 0.0);
        assert_eq!(fill_for(&state, ClockTab::Timer), 0.0);
        assert_eq!(fill_for(&state, ClockTab::Stopwatch), 0.0);
        assert_eq!(fill_for(&state, ClockTab::World), 0.0);

        // Mid-slide between Today and Calendar both icons are half filled.
        state.set_tab(ClockTab::Calendar, false);
        state.tab_indicator_pos = 0.5;
        assert!((fill_for(&state, ClockTab::Today) - 0.5).abs() < 1e-4);
        assert!((fill_for(&state, ClockTab::Calendar) - 0.5).abs() < 1e-4);
        assert_eq!(fill_for(&state, ClockTab::Timer), 0.0);

        // Today -> Timer: the pass-through Calendar tab stays unfilled
        // even while the indicator travels over it.
        let mut state = ClockDialogState::new(now, "Europe/London");
        state.set_tab(ClockTab::Timer, false);
        state.tab_indicator_pos = 1.0;
        assert_eq!(fill_for(&state, ClockTab::Calendar), 0.0);
        assert!((fill_for(&state, ClockTab::Today) - 0.5).abs() < 1e-4);
        assert!((fill_for(&state, ClockTab::Timer) - 0.5).abs() < 1e-4);
        state.tab_indicator_pos = 1.08;
        assert_eq!(fill_for(&state, ClockTab::Calendar), 0.0);
        assert!((fill_for(&state, ClockTab::Timer) - 0.54).abs() < 1e-4);
        assert_eq!(fill_for(&state, ClockTab::World), 0.0);

        // Reduced-motion tab switches land on the exact target position.
        state.set_tab(ClockTab::World, true);
        assert_eq!(state.tab_indicator_pos, ClockTab::World.index() as f32);
        assert_eq!(fill_for(&state, ClockTab::World), 1.0);
        assert_eq!(fill_for(&state, ClockTab::Today), 0.0);
    }

    #[test]
    fn world_search_finds_catalog_zone_and_adds_it() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = ClockDialogState::new(now, "Europe/London");
        if state.zone_catalog.len() <= 100 {
            return; // no system tzdata on this machine
        }
        assert!(state.zone_catalog.iter().any(|z| z == "Asia/Tokyo"));
        state.activate(ClockHit::WorldToggleSearch, now, true);
        state.world_query = "tokyo".to_owned();
        assert_eq!(
            state.world_results(3).first().map(String::as_str),
            Some("Asia/Tokyo")
        );
        assert!(state.world_match_count() >= 1);
        state.set_tab(ClockTab::World, true);
        state.tick(0.0, now, &look, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert!(
            ui.hits
                .iter()
                .any(|(_, hit)| matches!(hit, ClockHit::WorldAddZone(z) if z == "Asia/Tokyo")),
            "search grid exposes the Tokyo result as a hit"
        );
        let saved = state.activate(ClockHit::WorldAddZone("Asia/Tokyo".to_owned()), now, true);
        assert_eq!(saved.as_deref(), Some("Europe/London,Asia/Tokyo"));
        assert!(!state.world_searching);
        assert!(state.world_query.is_empty());
        if std::path::Path::new("/usr/share/zoneinfo/Asia/Tokyo").exists() {
            assert_eq!(state.zone_offset("Asia/Tokyo"), Some(540));
        }
        // Duplicate adds are no-ops and keep the persisted CSV unchanged.
        assert!(state
            .activate(ClockHit::WorldAddZone("Asia/Tokyo".to_owned()), now, true)
            .is_none());
    }

    fn world_state() -> ClockDialogState {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let mut state = ClockDialogState::new(now, "");
        state.zones.clear();
        state.zone_catalog = (0..30).map(|i| format!("Test/Zone{i:02}")).collect();
        state.zone_catalog_source = "test".to_owned();
        state
    }

    /// True when `expected` is painted as centre-anchored text whose
    /// anchor point sits on the page viewport's horizontal centre.
    fn centred_page_label(ui: &ClockUi, expected: &str) -> bool {
        [
            Some(&ui.scene),
            ui.sliding_content.as_ref(),
            ui.under_content.as_ref(),
        ]
        .into_iter()
        .flatten()
        .flat_map(|scene| scene.texts.iter())
        .any(|t| {
            t.text == expected && t.anchor == TextAnchor::Center && (t.x - ui.vp.cx()).abs() < 1.0
        })
    }

    #[test]
    fn world_gallery_pages_and_resets() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let mut state = world_state();
        assert_eq!(state.world_match_count(), 30);
        assert_eq!(state.world_page_count(), 3); // 30 zones / 12 = 3 pages
        assert_eq!(state.world_page_results().len(), 12);
        assert!(state.world_next_page(true) && state.world_next_page(true));
        assert_eq!(state.world_pager.page(), 2);
        assert_eq!(state.world_page_results().len(), 6);
        assert!(!state.world_next_page(true), "page is clamped at the end");
        assert_eq!(state.world_pager.page(), 2);
        assert!(state.world_prev_page(true));
        assert_eq!(state.world_pager.page(), 1);
        assert!(state.world_goto_page(99, true));
        assert_eq!(state.world_pager.page(), 2);
        assert!(state.world_goto_page(0, true));
        assert_eq!(state.world_pager.page(), 0);
        // Typing a new query returns to the first page.
        state.world_goto_page(2, true);
        let edit = glint::text_input::TextEdit::from_parts("Zone1".to_owned(), 5, 5);
        assert!(state.store_world_edit(edit));
        assert_eq!(state.world_pager.page(), 0);
        // Opening the dialog resets paging and the slide.
        state.world_goto_page(1, true);
        state.reset_on_open(now);
        assert_eq!(state.world_pager.page(), 0);
        assert_eq!(state.world_slide(), 0.0);
        assert!(!state.world_open);

        // The painted chooser exposes both chevrons and a centred
        // page label (no dot row).
        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert!(ui
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, ClockHit::WorldPrevPage)));
        assert!(ui
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, ClockHit::WorldNextPage)));
        assert!(
            centred_page_label(&ui, "Page 1 of 3"),
            "page label must be centred"
        );
    }

    #[test]
    fn world_slide_targets_and_deferred_dismissal() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let look = LookConfig::default();
        let mut state = world_state();
        state.set_tab(ClockTab::World, true);

        state.activate(ClockHit::WorldToggleSearch, now, false);
        assert!(state.world_open && state.world_searching);
        assert_eq!(state.world_slide(), 0.0);
        assert!(state.tick(0.05, now, &look, false));
        assert!(state.world_slide() > 0.0 && state.world_slide() < 1.0);

        let edit = glint::text_input::TextEdit::from_parts("Zone1".to_owned(), 5, 5);
        assert!(state.store_world_edit(edit));
        // Close (X / Escape route to the same hit) defers dismissal.
        state.activate(ClockHit::WorldCloseSearch, now, false);
        assert!(!state.world_open);
        assert!(
            state.world_searching,
            "chooser stays visible while sliding out"
        );
        assert_eq!(state.world_query, "Zone1");
        assert!(state.tick(0.05, now, &look, false));
        assert!(state.world_slide() > 0.0);
        // Reduced motion snaps the slide home and clears the query.
        state.tick(0.05, now, &look, true);
        assert_eq!(state.world_slide(), 0.0);
        assert!(!state.world_searching && state.world_query.is_empty());
        assert_eq!(state.world_pager.page(), 0);

        // Adding a zone also slides out, but persists the CSV immediately.
        state.activate(ClockHit::WorldToggleSearch, now, true);
        assert_eq!(state.world_slide(), 1.0);
        let saved = state.activate(ClockHit::WorldAddZone("Test/Zone00".to_owned()), now, false);
        assert_eq!(saved.as_deref(), Some("Test/Zone00"));
        assert!(!state.world_open && state.world_searching);
        state.tick(0.05, now, &look, true);
        assert!(!state.world_searching);
    }

    #[test]
    fn world_drag_follow_and_page_snap() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let mut state = world_state();
        state.activate(ClockHit::WorldToggleSearch, now, true);
        state.begin_world_drag(100.0, 600.0);
        assert!(state.update_world_drag(20.0, false));
        assert_eq!(state.world_pager.drag_offset(), -80.0);
        assert!(state.end_world_drag(48.0, 600.0, true));
        assert_eq!(state.world_pager.page(), 1);
        assert_eq!(
            state.world_pager.position(),
            1.0,
            "reduced release lands exactly"
        );
        assert_eq!(state.world_pager.drag_offset(), 0.0);
        // Dragging right goes back; a short drag does not change pages.
        state.begin_world_drag(20.0, 600.0);
        state.update_world_drag(100.0, false);
        assert!(state.end_world_drag(48.0, 600.0, true));
        assert_eq!(state.world_pager.page(), 0);
        state.begin_world_drag(100.0, 600.0);
        state.update_world_drag(90.0, false);
        assert!(!state.end_world_drag(48.0, 600.0, true));
        assert_eq!(state.world_pager.page(), 0);
        // Reduced motion has no live follow, only the release snap.
        state.begin_world_drag(100.0, 600.0);
        state.update_world_drag(20.0, true);
        assert_eq!(state.world_pager.drag_offset(), 0.0);
        state.cancel_world_drag(true);
    }

    #[test]
    fn world_chooser_has_no_dot_row_with_many_pages() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_state();
        state.zone_catalog = (0..600).map(|i| format!("Test/Zone{i:03}")).collect();
        assert_eq!(state.world_page_count(), 50);

        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        state.world_goto_page(49, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        // The footer is just the centred page label: no dot row is
        // painted or hit-tested no matter how many pages there are.
        assert!(
            centred_page_label(&ui, "Page 50 of 50"),
            "page label must be centred"
        );
        assert!(ui
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, ClockHit::WorldPrevPage)));
        assert!(ui
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, ClockHit::WorldNextPage)));
    }

    #[test]
    fn world_chooser_slide_frames_stay_inside_viewport() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_state();
        state.zone_catalog = (0..600).map(|i| format!("Test/Zone{i:03}")).collect();
        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        let mut saw_partial = false;
        for slide in [1.0, 0.75, 0.5, 0.25, 0.05, 0.0] {
            state.world_sheet.seek(slide);
            let ui =
                build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            // The chooser must live in a clipped layer, never the base scene.
            let layer = ui
                .sliding_content
                .as_ref()
                .expect("chooser visible => clipped page layer");
            let clip = layer.clip.expect("chooser layer has a viewport clip");
            assert!(clip[2] > 0.0 && clip[3] > 0.0);
            let clip_bottom = clip[1] + clip[3];
            if slide < 1.0 && slide > 0.0 {
                // A partially intersecting element survives painting (it is
                // cropped by the layer clip rather than culled in the painter).
                let partial = layer
                    .rects
                    .iter()
                    .any(|r| r.y < clip_bottom && r.y + r.h > clip_bottom && r.x + r.w > clip[0]);
                if partial {
                    saw_partial = true;
                }
            }
            for (r, hit) in &ui.hits {
                if !matches!(
                    hit,
                    ClockHit::WorldAddZone(_)
                        | ClockHit::WorldPrevPage
                        | ClockHit::WorldNextPage
                        | ClockHit::WorldGrid
                        | ClockHit::WorldCloseSearch
                ) {
                    continue;
                }
                let x = r.x.max(clip[0]);
                let y = r.y.max(clip[1]);
                let w = (r.x + r.w).min(clip[0] + clip[2]) - x;
                let h = (r.y + r.h).min(clip_bottom) - y;
                assert!(
                    w > 0.0 && h > 0.0,
                    "live chooser hit outside clip at slide {slide}"
                );
            }
        }
        assert!(
            saw_partial,
            "expected a partially intersecting chooser element to survive for clipping"
        );
    }

    fn world_four_saved_state() -> ClockDialogState {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let mut state = ClockDialogState::new(
            now,
            "Europe/London,Asia/Tokyo,America/New_York,Australia/Sydney",
        );
        state.zone_catalog = (0..30).map(|i| format!("Test/Zone{i:02}")).collect();
        state.zone_catalog_source = "test".to_owned();
        state.set_tab(ClockTab::World, true);
        state
    }

    fn layer_texts(ui: &ClockUi) -> Vec<String> {
        // All layers composited for the frame: base, saved under-layer,
        // chooser layer (closed frames have only the base scene).
        let mut out: Vec<String> = ui.scene.texts.iter().map(|t| t.text.clone()).collect();
        if let Some(under) = &ui.under_content {
            out.extend(under.texts.iter().map(|t| t.text.clone()));
        }
        if let Some(content) = &ui.sliding_content {
            out.extend(content.texts.iter().map(|t| t.text.clone()));
        }
        out
    }

    #[test]
    fn world_saved_clocks_visible_throughout_chooser_slide() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_four_saved_state();

        // Slide-in: saved clocks + "Add a city" header stay painted (under
        // the sheet) from the first frame, never vanishing at toggle time.
        state.activate(ClockHit::WorldToggleSearch, now, false);
        assert!(state.world_open && state.world_searching);
        for slide in [0.0, 0.25, 0.5, 0.75] {
            state.world_sheet.seek(slide);
            let ui =
                build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            let texts = layer_texts(&ui);
            assert!(
                texts.iter().any(|t| t == "London"),
                "saved London missing at slide {slide}: {texts:?}"
            );
            assert!(
                texts.iter().any(|t| t == "Add a city"),
                "saved header missing at slide {slide}"
            );
            if slide >= 0.25 {
                assert!(
                    texts.iter().any(|t| t == "Zone00"),
                    "chooser chip missing at slide {slide}: {texts:?}"
                );
            }
            if slide == 0.5 {
                // Saved cards live in the under-layer; the chooser sheet in
                // the layer above it (composited base → under → chooser, so
                // the sheet truly covers saved texts/dials — within one
                // scene the renderer's kind-batching would draw saved
                // texts over the sheet).
                let under = ui
                    .under_content
                    .as_ref()
                    .expect("saved under-layer at slide 0.5");
                assert!(
                    under.texts.iter().any(|t| t.text == "London"),
                    "saved texts must be in the under-layer, not the chooser layer"
                );
                let layer = ui.sliding_content.as_ref().unwrap();
                assert!(
                    !layer.texts.iter().any(|t| t.text == "London"),
                    "saved texts must not be in the chooser layer"
                );
                assert!(
                    under
                        .rects
                        .iter()
                        .any(|r| (r.h - look.dp(140.0)).abs() < 0.01),
                    "saved card rects must be in the under-layer"
                );
                let chooser_top = ui.vp.y + 0.5 * ui.vp.h;
                let sheet = layer
                    .rects
                    .iter()
                    .find(|r| (r.y - chooser_top).abs() < 0.01 && (r.x - ui.vp.x).abs() < 0.01)
                    .expect("chooser sheet rect");
                // Full-height sheet travelling with the content; its lower
                // part extends past the viewport foot and is clip-cropped.
                assert!(
                    (sheet.h - ui.vp.h).abs() < 0.01,
                    "sheet must be full viewport height: {sheet:?}"
                );
                assert!(
                    sheet.y + sheet.h > ui.vp.bottom(),
                    "sheet slides with content past the foot"
                );
            }
        }
        // Settled open: saved layer gone entirely.
        state.world_sheet.seek(1.0);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let texts = layer_texts(&ui);
        assert!(
            !texts.iter().any(|t| t == "London"),
            "saved layer must be gone when settled open"
        );
        assert!(!texts.iter().any(|t| t == "Add a city"));
        assert!(texts.iter().any(|t| t == "Zone00"));

        // Slide-out: saved layer is revealed progressively underneath while
        // the chooser is still visible.
        state.activate(ClockHit::WorldCloseSearch, now, false);
        assert!(!state.world_open && state.world_searching);
        for slide in [0.75, 0.5, 0.25] {
            state.world_sheet.seek(slide);
            let ui =
                build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            let texts = layer_texts(&ui);
            assert!(
                texts.iter().any(|t| t == "London"),
                "saved London missing on slide-out {slide}"
            );
            assert!(
                texts.iter().any(|t| t == "Zone00"),
                "chooser missing on slide-out {slide}"
            );
        }
        // Fully closed: chooser gone, saved layer settled.
        state.tick(0.05, now, &look, true);
        assert!(!state.world_searching && state.world_slide() == 0.0);
        state.set_tab(ClockTab::World, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert!(
            ui.scene.texts.iter().any(|t| t.text == "London")
                || layer_texts(&ui).iter().any(|t| t == "London"),
            "saved London missing when closed"
        );
        assert!(
            !layer_texts(&ui).iter().any(|t| t == "Zone00"),
            "chooser must be gone when closed"
        );
    }

    #[test]
    fn world_chooser_input_only_when_settled_and_saved_hits_uncovered() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_four_saved_state();
        state.activate(ClockHit::WorldToggleSearch, now, false);

        let chooser_hits = |ui: &ClockUi| {
            ui.hits
                .iter()
                .filter(|(_, hit)| {
                    matches!(
                        hit,
                        ClockHit::WorldAddZone(_)
                            | ClockHit::WorldPrevPage
                            | ClockHit::WorldNextPage
                            | ClockHit::WorldCloseSearch
                            | ClockHit::WorldGrid
                    )
                })
                .count()
        };
        for slide in [0.25, 0.5, 0.75] {
            state.world_sheet.seek(slide);
            let ui =
                build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
            assert_eq!(
                chooser_hits(&ui),
                0,
                "chooser must not accept input mid-slide at {slide}"
            );
        }
        // Saved remove hits: row 0 stays live while the sheet top is below
        // it, row 1 (covered at slide 0.5) must not be clickable.
        state.world_sheet.seek(0.5);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert!(
            ui.hits
                .iter()
                .any(|(_, h)| matches!(h, ClockHit::WorldRemove(z) if z == "Europe/London")),
            "uncovered row-0 remove must stay live"
        );
        assert!(
            !ui.hits
                .iter()
                .any(|(_, h)| matches!(h, ClockHit::WorldRemove(z) if z == "Australia/Sydney")),
            "sheet-covered remove must not accept hits"
        );
        assert!(
            ui.hits
                .iter()
                .any(|(_, h)| matches!(h, ClockHit::WorldToggleSearch)),
            "uncovered Add button must stay live during slide-in"
        );
        // Slide-out mid-way: still no chooser input.
        state.activate(ClockHit::WorldCloseSearch, now, false);
        state.world_sheet.seek(0.5);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert_eq!(
            chooser_hits(&ui),
            0,
            "chooser must not accept input while sliding out"
        );
        // Settled open: chips and chevrons live; saved hits gone.
        state.activate(ClockHit::WorldToggleSearch, now, true);
        assert_eq!(state.world_slide(), 1.0);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert_eq!(
            ui.hits
                .iter()
                .filter(|(_, h)| matches!(h, ClockHit::WorldAddZone(_)))
                .count(),
            ClockDialogState::WORLD_PAGE_SIZE,
            "settled chooser exposes the full page of chips"
        );
        assert!(!ui
            .hits
            .iter()
            .any(|(_, h)| matches!(h, ClockHit::WorldRemove(_))));
    }

    #[test]
    fn world_drag_paints_adjacent_page_and_settles_without_snapping() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_state();
        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let page_w = ui.vp.w;
        assert!(page_w > 0.0);

        // Mid-drag: current and next pages both paint, sliding together.
        state.begin_world_drag(500.0, page_w);
        state.update_world_drag(380.0, false);
        assert_eq!(state.world_pager.drag_offset(), -120.0);
        let cont = state.world_pager.position();
        assert!(cont > 0.15 && cont < 0.21, "drag cont {cont}");
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let texts = layer_texts(&ui);
        assert!(
            texts.iter().any(|t| t == "Zone00"),
            "current page must paint mid-drag: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Zone12"),
            "next page must slide in mid-drag: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t == "Zone24"),
            "page after next must not paint"
        );

        // Release past threshold: target page flips but the painted
        // position continues from the finger and settles smoothly.
        assert!(state.end_world_drag(48.0, page_w, false));
        assert_eq!(state.world_pager.page(), 1);
        assert!(
            state.world_pager.position() > 0.15 && state.world_pager.position() < 0.21,
            "settle must continue from drag, got {}",
            state.world_pager.position()
        );
        assert!(state.world_pager.is_animating());
        state.tick(0.05, now, &look, false);
        assert!(
            state.world_pager.position() > 0.21 && state.world_pager.position() < 1.0,
            "settle intermediate {}",
            state.world_pager.position()
        );
        for _ in 0..8 {
            state.tick(0.05, now, &look, false);
        }
        assert_eq!(state.world_pager.position(), 1.0);
        assert!(!state.world_pager.is_animating());

        // Short drag settles back to the same page without a page change.
        state.begin_world_drag(500.0, page_w);
        state.update_world_drag(530.0, false);
        assert!(!state.end_world_drag(48.0, page_w, false));
        assert_eq!(state.world_pager.page(), 1);
        assert!(
            state.world_pager.position() < 1.0 && state.world_pager.position() > 0.9,
            "settle-back start {}",
            state.world_pager.position()
        );
        for _ in 0..20 {
            state.tick(0.05, now, &look, false);
        }
        assert_eq!(state.world_pager.position(), 1.0);

        // Chevron jumps settle too; reduced motion snaps exactly.
        assert!(state.world_next_page(false));
        assert_eq!(state.world_pager.position(), 1.0);
        assert!(state.world_pager.is_animating());
        state.tick(0.05, now, &look, true);
        assert_eq!(state.world_pager.position(), 2.0);
        assert!(!state.world_pager.is_animating());
    }

    #[test]
    fn world_ripple_is_baked_into_parent_and_follows_drag() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_state();
        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let page_w = ui.vp.w;
        let chip_hit = ClockHit::WorldAddZone("Test/Zone00".to_owned());
        let (chip_rect, _) = ui
            .hits
            .iter()
            .find(|(_, h)| h == &chip_hit)
            .map(|(r, h)| (*r, h.clone()))
            .unwrap();

        // Press on the chip: ripple baked into the chooser layer at the
        // chip's own rect with the press point local to it.
        state.start_ripple(chip_hit.clone(), (10.0, 12.0), false, 1.0);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let layer = ui.sliding_content.as_ref().unwrap();
        let ripple_rect = layer
            .rects
            .iter()
            .find(|r| matches!(r.mask, glint::render::RectMask::Circle { center, .. } if center == (10.0, 12.0)))
            .expect("baked ripple rect with local press point");
        assert!(
            (ripple_rect.x - chip_rect.x).abs() < 0.1 && (ripple_rect.y - chip_rect.y).abs() < 0.1,
            "ripple must sit on its parent chip: {ripple_rect:?} vs {chip_rect:?}"
        );
        assert!(
            (ripple_rect.w - chip_rect.w).abs() < 0.1 && (ripple_rect.h - chip_rect.h).abs() < 0.1
        );

        // Drag the gallery: the parent chip (and its ripple) move together.
        state.begin_world_drag(500.0, page_w);
        state.update_world_drag(380.0, false);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let layer = ui.sliding_content.as_ref().unwrap();
        let ripple_rect = layer
            .rects
            .iter()
            .find(|r| matches!(r.mask, glint::render::RectMask::Circle { center, .. } if center == (10.0, 12.0)))
            .expect("ripple must follow the dragged chip");
        assert!(
            (ripple_rect.x - (chip_rect.x - 120.0)).abs() < 0.01,
            "ripple x {} must track chip x {} under drag",
            ripple_rect.x,
            chip_rect.x - 120.0
        );

        // Tween advances with tick in real time and clears when finished;
        // reduced motion snaps it off immediately.
        assert!(state.ripple_active());
        state.tick(0.05, now, &look, false);
        assert!(state.ripple_active());
        state.tick(0.05, now, &look, true);
        assert!(
            !state.ripple_active(),
            "reduced tick must snap the ripple off"
        );
        state.start_ripple(chip_hit, (10.0, 12.0), true, 1.0);
        assert!(
            !state.ripple_active(),
            "reduced press must not start a ripple"
        );
    }

    #[test]
    fn world_chevrons_reserve_grid_space() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state = world_state();
        state.set_tab(ClockTab::World, true);
        state.activate(ClockHit::WorldToggleSearch, now, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let chip = ui
            .hits
            .iter()
            .find_map(|(r, h)| matches!(h, ClockHit::WorldAddZone(_)).then_some(*r))
            .expect("first chip hit");
        let nav = ui
            .hits
            .iter()
            .find_map(|(r, h)| matches!(h, ClockHit::WorldPrevPage).then_some(*r))
            .expect("prev chevron hit");
        assert!(
            chip.x >= nav.right(),
            "first chip must start right of the reserved chevron space (chip {}, nav right {})",
            chip.x,
            nav.right()
        );
        let last = ui
            .hits
            .iter()
            .filter_map(|(r, h)| matches!(h, ClockHit::WorldAddZone(_)).then_some(*r))
            .last()
            .unwrap();
        let next = ui
            .hits
            .iter()
            .find_map(|(r, h)| matches!(h, ClockHit::WorldNextPage).then_some(*r))
            .unwrap();
        assert!(
            last.right() <= next.x,
            "last chip must end left of the next chevron"
        );
        // Chevrons are vertically centred on the four-row grid, not on one row.
        let chips: Vec<Rect> = ui
            .hits
            .iter()
            .filter_map(|(r, h)| matches!(h, ClockHit::WorldAddZone(_)).then_some(*r))
            .collect();
        let grid_top = chips.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
        let grid_bottom = chips
            .iter()
            .map(|r| r.bottom())
            .fold(f32::NEG_INFINITY, f32::max);
        let grid_cy = (grid_top + grid_bottom) * 0.5;
        assert!(
            (nav.cy() - grid_cy).abs() < 0.5,
            "chevron centre {} must match grid centre {grid_cy}",
            nav.cy()
        );
        // Footer label sits under the grid (not floating at the bottom) and
        // the query match count is end-anchored inside the viewport.
        let label = ui
            .sliding_content
            .as_ref()
            .unwrap()
            .texts
            .iter()
            .find(|t| t.text.starts_with("Page "))
            .expect("page label");
        assert!(
            label.y > grid_bottom && label.y < grid_bottom + look.dp(28.0),
            "footer label y {}",
            label.y
        );
        let edit = glint::text_input::TextEdit::from_parts("Zone1".to_owned(), 5, 5);
        assert!(state.store_world_edit(edit));
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        let layer = ui.sliding_content.as_ref().unwrap();
        let count = layer
            .texts
            .iter()
            .find(|t| t.text.ends_with("matches") || t.text == "1 match")
            .expect("match count");
        assert_eq!(count.anchor, TextAnchor::End);
        assert!(
            (count.x - (ui.vp.right() - look.dp(18.0))).abs() < 0.5,
            "match count right edge {} (inset from the sheet edge)",
            count.x
        );
    }

    #[test]
    fn clock_entrance_frame_preserves_transformed_clip() {
        use std::time::Duration;
        let look = LookConfig::default();
        let anchor = Rect {
            x: 600.0,
            y: 40.0,
            w: 120.0,
            h: 24.0,
        };
        let mut clipped = Scene::new([0.0; 4]);
        clipped.clip = Some([300.0, 120.0, 688.0, 440.0]);
        clipped.rect(300.0, 120.0, 688.0, 440.0, [1.0, 0.0, 0.0, 1.0]);
        let now = Instant::now();

        // Opening mid-flight: clip survives, scaled toward the anchor.
        let (frame, animating, _) = clock_entrance_frame(
            clipped.clone(),
            Rect {
                x: 300.0,
                y: 120.0,
                w: 688.0,
                h: 440.0,
            },
            Some(anchor),
            now - Duration::from_millis(40),
            None,
            now,
            &look,
            false,
        );
        assert!(animating);
        let clip = frame
            .clip
            .expect("opening frame must keep the viewport clip");
        assert!(
            clip[2] > 200.0 && clip[2] < 688.0,
            "opening clip is the morph rect: {clip:?}"
        );
        assert!(
            clip[3] > 100.0 && clip[3] < 440.0,
            "opening clip height morphs: {clip:?}"
        );

        // Closing mid-flight: clip likewise preserved and transformed.
        let (frame, animating, _) = clock_entrance_frame(
            clipped.clone(),
            Rect {
                x: 300.0,
                y: 120.0,
                w: 688.0,
                h: 440.0,
            },
            Some(anchor),
            now - Duration::from_secs(5),
            Some(now - Duration::from_millis(40)),
            now,
            &look,
            false,
        );
        assert!(animating);
        let clip = frame
            .clip
            .expect("closing frame must keep the viewport clip");
        assert!(
            clip[2] < 688.0 && clip[2] > 600.0,
            "closing clip scaled: {clip:?}"
        );

        // The wayland combine step (base + clipped content, then entrance)
        // must also end up clipped — this mirrors `render_clock_dialog`.
        let mut base = Scene::new([0.0; 4]);
        base.rect(280.0, 60.0, 720.0, 560.0, [0.0, 1.0, 0.0, 1.0]);
        let mut combined = base;
        combined.append_transformed(&clipped, (0.0, 0.0), 1.0);
        combined.clip = clipped.clip;
        let (frame, animating, _) = clock_entrance_frame(
            combined,
            Rect {
                x: 280.0,
                y: 60.0,
                w: 720.0,
                h: 560.0,
            },
            Some(anchor),
            now - Duration::from_millis(40),
            None,
            now,
            &look,
            false,
        );
        assert!(animating);
        assert!(
            frame.clip.is_some(),
            "combined entrance frame must stay clipped"
        );

        // Settled: the original scene and clip pass through untouched.
        let (frame, animating, _) = clock_entrance_frame(
            clipped.clone(),
            Rect {
                x: 300.0,
                y: 120.0,
                w: 688.0,
                h: 440.0,
            },
            Some(anchor),
            now - Duration::from_secs(5),
            None,
            now,
            &look,
            false,
        );
        assert!(!animating);
        assert_eq!(frame.clip, Some([300.0, 120.0, 688.0, 440.0]));
    }

    #[test]
    fn world_cards_keep_long_names_and_remove_target_inside_insets() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second: 45,
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let mut state =
            ClockDialogState::new(now, "Europe/London,America/Argentina/Comodoro_Rivadavia");
        state.set_tab(ClockTab::World, true);
        state.tick(0.0, now, &look, true);
        let ui = build_clock_dialog(&state, now, None, &theme, &look, 1280.0, 800.0, None, 54.0);
        assert!(!ui.scene.rects.is_empty());
        // Every remove target is comfortably sized and inset from its card's
        // bottom-right corner arc (no glyph touching the curved edge).
        let removes: Vec<&Rect> = ui
            .hits
            .iter()
            .filter_map(|(rect, hit)| matches!(hit, ClockHit::WorldRemove(_)).then_some(rect))
            .collect();
        assert_eq!(
            removes.len(),
            2,
            "one remove target per saved card: {removes:?}"
        );
        for rect in removes {
            assert!(
                rect.w >= 28.0 && rect.h >= 28.0,
                "remove target too small: {rect:?}"
            );
        }
        // Long city names paint truncated rather than overflowing the card.
        let texts: Vec<&str> = ui.scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(
            texts.iter().any(|t| t.contains('…')),
            "expected an elided long city name, got {texts:?}"
        );
        assert!(!texts
            .iter()
            .any(|t| t.contains("Comodoro Rivadavia") && !t.ends_with('…')));
    }

    #[test]
    fn second_hand_glides_over_260ms_with_overshoot_and_snaps_when_reduced() {
        let at = |second: u8| DateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour: 15,
            minute: 30,
            second,
        };
        let mut anim = SecondHandAnim::new();
        assert!(anim.advance(0.0, at(10), false));
        assert_eq!(anim.angle_deg(), 60.0);
        assert!(!anim.is_animating());
        // Entering second 11 starts the transition from 60°.
        assert!(anim.advance(0.0, at(11), false));
        assert_eq!(anim.angle_deg(), 60.0);
        assert!(anim.is_animating());
        // Halfway through (130ms) the OutBack hand is already past the
        // midpoint and slightly overshot — an intermediate frame value,
        // not a snapped step.
        assert!(anim.advance(0.13, at(11), false));
        let mid = anim.angle_deg();
        assert!(mid > 64.0 && mid < 68.0, "intermediate angle {mid}");
        assert!(anim.is_animating());
        // At 260ms it lands exactly on the second and rests.
        assert!(anim.advance(0.13, at(11), false));
        assert!((anim.angle_deg() - 66.0).abs() < 0.01);
        assert!(!anim.is_animating());
        assert!(
            !anim.advance(0.5, at(11), false),
            "resting hand does not repaint"
        );
        // Reduced motion snaps straight to the new second.
        let mut reduced = SecondHandAnim::new();
        reduced.advance(0.0, at(10), true);
        assert!(reduced.advance(0.0, at(11), true));
        assert_eq!(reduced.angle_deg(), 66.0);
        assert!(!reduced.is_animating());
        // Minute wrap glides clockwise across 360 instead of jumping back.
        let mut wrap = SecondHandAnim::new();
        wrap.advance(
            0.0,
            DateTime {
                second: 59,
                ..at(10)
            },
            false,
        );
        wrap.advance(
            0.26,
            DateTime {
                second: 0,
                minute: 31,
                ..at(10)
            },
            false,
        );
        assert_eq!(wrap.angle_deg(), 0.0);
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
    fn today_weather_paints_forecast_without_cached_report_text() {
        let now = DateTime {
            year: 2026,
            month: 12,
            day: 21,
            hour: 6,
            minute: 11,
            second: 26,
        };
        let mut state = ClockDialogState::new(now, "");
        state.set_tab(ClockTab::Today, true);
        let day = |date: &str, mx: i16, mn: i16| bwliss_shell::widgets::WeatherDay {
            date: date.to_owned(),
            code: 3,
            max_c: mx,
            max_f: mx * 9 / 5 + 32,
            min_c: mn,
            min_f: mn * 9 / 5 + 32,
            pop: 10,
        };
        let weather = WeatherInfo {
            code: 45,
            temp_c: 1,
            temp_f: 34,
            is_day: false,
            sunrise_minute: Some(490),
            sunset_minute: Some(998),
            pop: 10,
            feels_c: 0,
            feels_f: 32,
            humidity: 90,
            wind_kmph: 5.0,
            wind_mph: 3.0,
            wind_dir: "N".to_owned(),
            uv: 0,
            precip: 0.0,
            pressure: 1013,
            place: "Berlin".to_owned(),
            days: vec![
                day("2026-12-21", 3, -1),
                day("2026-12-22", 4, 0),
                day("2026-12-23", 5, 1),
                day("2026-12-24", 6, 2),
                day("2026-12-25", 7, 3),
                day("2026-12-26", 8, 4),
            ],
            hours: (0..21)
                .map(|i| bwliss_shell::widgets::WeatherHour {
                    time: format!("2026-12-21T{i:02}:00"),
                    code: 3,
                    temp_c: i as i16,
                    temp_f: 30 + i as i16,
                    pop: 0,
                    is_day: true,
                })
                .collect(),
        };
        let theme = ThemePalette::default();
        let look = LookConfig::default();
        let ui = build_clock_dialog(
            &state,
            now,
            Some(&weather),
            &theme,
            &look,
            1280.0,
            800.0,
            None,
            54.0,
        );
        let texts: Vec<&str> = [
            Some(&ui.scene),
            ui.sliding_content.as_ref(),
            ui.under_content.as_ref(),
        ]
        .into_iter()
        .flatten()
        .flat_map(|scene| scene.texts.iter().map(|t| t.text.as_str()))
        .collect();
        assert!(
            texts.iter().all(|t| !t.contains("cached report")),
            "cached-report text must be gone"
        );
        // Today's hi/lo rides on the condition label (Lucid ClockToday).
        assert!(
            texts.iter().any(|t| t.contains("3° / -1°")),
            "today hi/lo missing: {texts:?}"
        );
        // Hourly strip starts at Now; daily strip shows the next five days.
        assert!(
            texts.iter().any(|t| *t == "Now"),
            "hourly Now label missing"
        );
        assert!(
            texts.iter().any(|t| *t == "Tue"),
            "daily Tue missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| *t == "4° 0°"),
            "daily range missing: {texts:?}"
        );
        assert!(texts.iter().any(|t| *t == "Sat"), "daily Sat missing");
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
