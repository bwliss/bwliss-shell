// SPDX-License-Identifier: LicenseRef-Unknown

//! The Calendar page painter for the clock dialog.

use super::*;
use crate::render::icon_vcenter;

#[allow(clippy::too_many_arguments)]
pub fn paint_calendar(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    vp: Rect,
    state: &ClockDialogState,
    now: DateTime,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let gap = look.dp(12.0);
    let left_w = look.dp(312.0).min(vp.w * 0.48);
    let left = Rect {
        x: vp.x,
        y: vp.y,
        w: left_w,
        h: vp.h,
    };
    let right = Rect {
        x: left.right() + gap,
        y: vp.y,
        w: (vp.w - left_w - gap).max(160.0),
        h: vp.h,
    };
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.96);
    scene.round_rect(
        left.x,
        left.y,
        left.w,
        left.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
    scene.round_rect(
        right.x,
        right.y,
        right.w,
        right.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );

    // Month header + navigation.
    let cell = look.dp(40.0).min((left.w - look.dp(32.0)) / 7.0);
    let grid_w = cell * 7.0;
    let gx = left.cx() - grid_w * 0.5;
    let hy = left.y + look.dp(20.0);
    let month_label = month_name(state.view_month);
    scene.text(
        gx + look.dp(6.0),
        text_vcenter(hy + look.dp(18.0), look.fs(15.5)),
        format!("{month_label} {}", state.view_year),
        look.fs(15.5),
        620,
        rgba(theme.primary, 1.0),
        FontFamily::Display,
    );
    let nav_s = look.dp(30.0);
    let next_r = Rect {
        x: gx + grid_w - nav_s,
        y: hy + look.dp(3.0),
        w: nav_s,
        h: nav_s,
    };
    let prev_r = Rect {
        x: next_r.x - nav_s - look.dp(2.0),
        y: next_r.y,
        w: nav_s,
        h: nav_s,
    };
    let today_r = Rect {
        x: prev_r.x - nav_s - look.dp(2.0),
        y: next_r.y,
        w: nav_s,
        h: nav_s,
    };
    for (rect, icon, hit) in [
        (prev_r, "chevron_left", ClockHit::CalPrev),
        (next_r, "chevron_right", ClockHit::CalNext),
    ] {
        state_overlay(scene, rect, nav_s * 0.5, theme, &hit, state);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), look.dp(19.0)),
            icon,
            look.dp(19.0),
            400,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((rect, hit));
    }
    if (state.view_year, state.view_month) != (now.year, now.month) {
        let hit = ClockHit::CalToday;
        state_overlay(scene, today_r, nav_s * 0.5, theme, &hit, state);
        scene.text_anchored(
            today_r.cx(),
            icon_vcenter(today_r.cy(), look.dp(18.0)),
            "today",
            look.dp(18.0),
            400,
            rgba(theme.primary, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((today_r, hit));
    }

    let wd_y = hy + look.dp(46.0);
    let headers = if look.week_start_monday {
        ["M", "T", "W", "T", "F", "S", "S"]
    } else {
        ["S", "M", "T", "W", "T", "F", "S"]
    };
    for (col, label) in headers.iter().enumerate() {
        let weekend = if look.week_start_monday {
            col >= 5
        } else {
            col == 0 || col == 6
        };
        scene.text_anchored(
            gx + col as f32 * cell + cell * 0.5,
            text_vcenter(wd_y, look.fs(11.5)),
            *label,
            look.fs(11.5),
            600,
            if weekend {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    let first_mon0 = weekday_mon0(state.view_year, state.view_month, 1);
    let lead = if look.week_start_monday {
        first_mon0
    } else {
        (first_mon0 + 1) % 7
    } as i32;
    let cur_dim = days_in_month(state.view_year, state.view_month) as i32;
    let (py, pm) = shift_year_month(state.view_year, state.view_month, -1);
    let prev_dim = days_in_month(py, pm) as i32;
    let (ny, nm) = shift_year_month(state.view_year, state.view_month, 1);
    let grid_y = wd_y + look.dp(18.0);
    let slide_alpha = (1.0 - state.month_slide_x.abs() / 60.0).clamp(0.15, 1.0);
    for row in 0..6 {
        for col in 0..7 {
            let slot = row * 7 + col - lead;
            let (dy, dm, dd, in_month) = if slot < 0 {
                (py, pm, (prev_dim + slot + 1) as u8, false)
            } else if slot >= cur_dim {
                (ny, nm, (slot - cur_dim + 1) as u8, false)
            } else {
                (state.view_year, state.view_month, (slot + 1) as u8, true)
            };
            let rect = Rect {
                x: gx + col as f32 * cell + state.month_slide_x,
                y: grid_y + row as f32 * cell,
                w: cell,
                h: cell,
            };
            let hit = ClockHit::CalDay {
                year: dy,
                month: dm,
                day: dd,
            };
            let is_today = (dy, dm, dd) == (now.year, now.month, now.day);
            let is_sel = (dy, dm, dd) == (state.sel_year, state.sel_month, state.sel_day);
            if is_today {
                let s = cell * (1.0 + 0.1 * state.today_hover_t);
                let rot = -12.0 * state.today_hover_t;
                scene.material_shape_rotated(
                    rect.cx() - s * 0.5,
                    rect.cy() - s * 0.5,
                    s,
                    s,
                    MaterialShape::Pentagon,
                    rot,
                    with_alpha(rgba(theme.primary, 1.0), slide_alpha),
                );
            } else if is_sel {
                let d = cell - look.dp(4.0);
                scene.circle(
                    rect.cx(),
                    rect.cy(),
                    d * 0.5,
                    with_alpha(rgba(theme.secondary_container, 1.0), slide_alpha),
                );
            } else {
                state_overlay(scene, rect, cell * 0.5, theme, &hit, state);
            }
            let text_alpha = if in_month {
                slide_alpha
            } else {
                0.35 * slide_alpha
            };
            let ink = if is_today {
                rgba(theme.on_primary, text_alpha)
            } else if is_sel {
                rgba(theme.on_secondary_container, text_alpha)
            } else {
                rgba(theme.on_surface, text_alpha)
            };
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), look.fs(12.5)),
                dd.to_string(),
                look.fs(12.5),
                if is_today || is_sel { 650 } else { 480 },
                ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            if state.reminders.iter().any(|r| r.occurs_on(dy, dm, dd)) {
                scene.circle(
                    rect.cx(),
                    rect.bottom() - look.dp(5.0),
                    look.dp(2.5),
                    if is_today {
                        rgba(theme.on_primary, slide_alpha)
                    } else {
                        rgba(theme.tertiary, slide_alpha)
                    },
                );
            }
            hits.push((rect, hit));
        }
    }

    // Right side: day detail + reminder composer.
    let rx = right.x + look.dp(18.0);
    let rw = right.w - look.dp(36.0);
    let sel_mon0 = weekday_mon0(state.sel_year, state.sel_month, state.sel_day);
    let day_items: Vec<&Reminder> = state
        .reminders
        .iter()
        .filter(|r| r.occurs_on(state.sel_year, state.sel_month, state.sel_day))
        .collect();
    scene.text(
        rx,
        right.y + look.dp(18.0),
        weekday_name(sel_mon0),
        look.fs(19.0),
        580,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    scene.text(
        rx,
        right.y + look.dp(42.0),
        format!(
            "{} {} {} · {} {}",
            state.sel_day,
            month_name(state.sel_month),
            state.sel_year,
            day_items.len(),
            if day_items.len() == 1 {
                "reminder"
            } else {
                "reminders"
            }
        ),
        look.fs(12.5),
        450,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    let mut ly = right.y + look.dp(72.0);
    if day_items.is_empty() {
        scene.text_anchored(
            right.cx(),
            icon_vcenter(ly + look.dp(44.0), look.dp(30.0)),
            "event_available",
            look.dp(30.0),
            400,
            rgba(theme.on_surface_variant, 0.55),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text_anchored(
            right.cx(),
            text_vcenter(ly + look.dp(76.0), look.fs(13.0)),
            "A free day",
            look.fs(13.0),
            480,
            rgba(theme.on_surface_variant, 0.8),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    } else {
        for (i, r) in day_items.iter().take(3).enumerate() {
            let item_r = Rect {
                x: rx,
                y: ly,
                w: rw,
                h: look.dp(48.0),
            };
            let rad = if day_items.len() == 1 {
                look.rad(16.0)
            } else if i == 0 {
                look.rad(16.0)
            } else {
                look.dp(8.0)
            };
            scene.round_rect(
                item_r.x,
                item_r.y,
                item_r.w,
                item_r.h,
                rad,
                rgba(theme.surface_container_highest, card_glass),
            );
            scene.text(
                item_r.x + look.dp(14.0),
                text_vcenter(item_r.cy() - look.dp(8.0), look.fs(13.0)),
                &r.title,
                look.fs(13.0),
                580,
                rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
            );
            let rep = if r.repeat.is_empty() {
                "Once"
            } else {
                &r.repeat
            };
            scene.text(
                item_r.x + look.dp(14.0),
                text_vcenter(item_r.cy() + look.dp(9.0), look.fs(11.5)),
                format!(
                    "{} · {rep}",
                    format_clock_hm(r.hour, r.minute, look.bar.clock_24h)
                ),
                look.fs(11.5),
                420,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Sans,
            );
            let del_r = Rect {
                x: item_r.right() - look.dp(34.0),
                y: item_r.cy() - look.dp(14.0),
                w: look.dp(28.0),
                h: look.dp(28.0),
            };
            let del_hit = ClockHit::ReminderDelete(r.id);
            state_overlay(scene, del_r, look.dp(14.0), theme, &del_hit, state);
            scene.text_anchored(
                del_r.cx(),
                icon_vcenter(del_r.cy(), look.dp(17.0)),
                "delete",
                look.dp(17.0),
                400,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            hits.push((del_r, del_hit));
            ly += item_r.h + look.dp(4.0);
        }
    }

    // Add reminder form.
    let add_y = right.bottom() - look.dp(52.0);
    let rep_y = add_y - look.dp(38.0);
    let field_y = rep_y - look.dp(52.0);
    scene.round_rect(
        rx,
        field_y,
        rw,
        look.dp(42.0),
        look.rad(12.0),
        rgba(theme.surface_container_highest, 1.0),
    );
    paint_inline_text_edit(
        scene,
        &state.draft_title,
        state.draft_cursor,
        state.draft_anchor,
        rx + look.dp(14.0),
        field_y + look.dp(21.0),
        look.fs(13.0),
        450,
        (rw - look.dp(28.0)).max(20.0),
        "New reminder (type when open)…",
        rgba(theme.on_surface, 1.0),
        rgba(theme.on_surface_variant, 0.7),
        with_alpha(rgba(theme.primary, 1.0), 0.35),
        rgba(theme.on_surface, 1.0),
        state.caret_visible(),
    );
    let repeats = [
        ("", "Once"),
        ("daily", "Daily"),
        ("weekdays", "Weekdays"),
        ("weekly", "Weekly"),
    ];
    let seg_w = (rw - look.dp(6.0)) / 4.0;
    for (i, (val, label)) in repeats.iter().enumerate() {
        let sr = Rect {
            x: rx + i as f32 * (seg_w + look.dp(2.0)),
            y: rep_y,
            w: seg_w,
            h: look.dp(30.0),
        };
        let hit = ClockHit::ReminderRepeat(val);
        let active = state.draft_repeat == *val;
        scene.round_rect(
            sr.x,
            sr.y,
            sr.w,
            sr.h,
            if active { look.dp(15.0) } else { look.dp(8.0) },
            if active {
                rgba(theme.secondary_container, 1.0)
            } else {
                rgba(theme.surface_container_highest, 0.85)
            },
        );
        state_overlay(scene, sr, look.dp(10.0), theme, &hit, state);
        scene.text_anchored(
            sr.cx(),
            text_vcenter(sr.cy(), look.fs(11.5)),
            *label,
            look.fs(11.5),
            if active { 620 } else { 500 },
            if active {
                rgba(theme.on_secondary_container, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
        hits.push((sr, hit));
    }
    let time_pill = Rect {
        x: rx,
        y: add_y,
        w: look.dp(168.0),
        h: look.dp(36.0),
    };
    scene.round_rect(
        time_pill.x,
        time_pill.y,
        time_pill.w,
        time_pill.h,
        look.dp(18.0),
        rgba(theme.surface_container_highest, 1.0),
    );
    let hm_btn = |scene: &mut Scene,
                  hits: &mut Vec<(Rect, ClockHit)>,
                  x: f32,
                  label: &str,
                  hit: ClockHit| {
        let br = Rect {
            x,
            y: time_pill.y + look.dp(4.0),
            w: look.dp(28.0),
            h: look.dp(28.0),
        };
        state_overlay(scene, br, look.dp(14.0), theme, &hit, state);
        scene.text_anchored(
            br.cx(),
            text_vcenter(br.cy(), look.fs(14.0)),
            label,
            look.fs(14.0),
            600,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Mono,
            TextAnchor::Center,
        );
        hits.push((br, hit));
    };
    hm_btn(
        scene,
        hits,
        time_pill.x + look.dp(4.0),
        "-",
        ClockHit::ReminderHour(-1),
    );
    hm_btn(
        scene,
        hits,
        time_pill.x + look.dp(32.0),
        "+",
        ClockHit::ReminderHour(1),
    );
    scene.text_anchored(
        time_pill.cx(),
        text_vcenter(time_pill.cy(), look.fs(13.0)),
        format!("{:02}:{:02}", state.draft_hour, state.draft_minute),
        look.fs(13.0),
        640,
        rgba(theme.on_surface, 1.0),
        FontFamily::Mono,
        TextAnchor::Center,
    );
    hm_btn(
        scene,
        hits,
        time_pill.right() - look.dp(60.0),
        "-",
        ClockHit::ReminderMinute(-5),
    );
    hm_btn(
        scene,
        hits,
        time_pill.right() - look.dp(32.0),
        "+",
        ClockHit::ReminderMinute(5),
    );

    let add_btn = Rect {
        x: right.right() - look.dp(18.0) - look.dp(88.0),
        y: add_y,
        w: look.dp(88.0),
        h: look.dp(36.0),
    };
    let add_hit = ClockHit::ReminderAdd;
    let can_add = !state.draft_title.trim().is_empty();
    scene.round_rect(
        add_btn.x,
        add_btn.y,
        add_btn.w,
        add_btn.h,
        look.dp(18.0),
        if can_add {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.surface_container_highest, 0.7)
        },
    );
    if can_add {
        state_overlay(scene, add_btn, look.dp(18.0), theme, &add_hit, state);
    }
    scene.text_anchored(
        add_btn.cx(),
        text_vcenter(add_btn.cy(), look.fs(13.0)),
        "Add",
        look.fs(13.0),
        600,
        if can_add {
            rgba(theme.on_primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.5)
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if can_add {
        hits.push((add_btn, add_hit));
    }
}
