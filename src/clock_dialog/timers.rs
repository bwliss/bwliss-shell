// SPDX-License-Identifier: LicenseRef-Unknown

//! Timer and stopwatch page painters for the clock dialog.

use super::*;
use crate::render::icon_vcenter;

pub fn paint_timers(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    vp: Rect,
    state: &ClockDialogState,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let gap = look.dp(12.0);
    let left_w = look.dp(312.0).min(vp.w * 0.48);
    let dial_card = Rect {
        x: vp.x,
        y: vp.y,
        w: left_w,
        h: vp.h,
    };
    let pomo_h = look.dp(176.0);
    let pomo = Rect {
        x: dial_card.right() + gap,
        y: vp.y,
        w: (vp.w - left_w - gap).max(160.0),
        h: pomo_h,
    };
    let list = Rect {
        x: pomo.x,
        y: pomo.bottom() + gap,
        w: pomo.w,
        h: (vp.h - pomo_h - gap).max(120.0),
    };
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.96);

    scene.round_rect(
        dial_card.x,
        dial_card.y,
        dial_card.w,
        dial_card.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
    let focused = state
        .focused_timer
        .and_then(|id| state.timers.iter().find(|t| t.id == id));
    let title = focused.map_or("New timer", |t| t.label.as_str());
    scene.text(
        dial_card.x + look.dp(20.0),
        dial_card.y + look.dp(18.0),
        title,
        look.fs(15.5),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );

    let dial_s = look.dp(190.0).min(dial_card.w - look.dp(40.0));
    let dcx = dial_card.cx();
    let dcy = dial_card.y + look.dp(48.0) + dial_s * 0.5;
    let inner_s = dial_s * 0.86;
    let progress = focused.map_or(1.0, |t| {
        if t.total_secs == 0 {
            0.0
        } else {
            (t.remaining_secs / t.total_secs as f32).clamp(0.0, 1.0)
        }
    });
    let angle = focused
        .filter(|t| t.running)
        .map_or(0.0, |t| t.remaining_secs * 10.0);
    scene.material_shape_rotated(
        dcx - inner_s * 0.5,
        dcy - inner_s * 0.5,
        inner_s,
        inner_s,
        MaterialShape::Cookie12Sided,
        angle,
        if focused.is_some_and(|t| t.running) {
            with_alpha(rgba(theme.primary, 1.0), 0.14)
        } else {
            rgba(theme.surface_container_highest, 1.0)
        },
    );
    ring_arc(
        scene,
        dcx,
        dcy,
        dial_s * 0.5,
        look.dp(10.0),
        0.0,
        TAU,
        rgba(theme.surface_container_highest, 1.0),
    );
    let arc_color = if focused.is_some_and(|t| t.done) {
        rgba(theme.error, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    ring_arc(
        scene,
        dcx,
        dcy,
        dial_s * 0.5,
        look.dp(10.0),
        -FRAC_PI_2,
        TAU * progress,
        arc_color,
    );
    let readout = focused.map_or_else(
        || format_countdown(state.timer_setup_secs as f32),
        |t| format_countdown(t.remaining_secs),
    );
    scene.text_anchored(
        dcx,
        text_vcenter(dcy - look.dp(6.0), look.fs(38.0)),
        readout,
        look.fs(38.0),
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Mono,
        TextAnchor::Center,
    );
    let sub = if let Some(t) = focused {
        if t.done {
            "Done"
        } else if t.running {
            "Running"
        } else {
            "Paused"
        }
    } else {
        "Pick a preset"
    };
    scene.text_anchored(
        dcx,
        text_vcenter(dcy + look.dp(28.0), look.fs(12.0)),
        sub,
        look.fs(12.0),
        500,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );

    if focused.is_none() {
        let chip_w = (dial_card.w - look.dp(48.0) - look.dp(12.0)) / 3.0;
        let py = dial_card.bottom() - look.dp(146.0);
        for (i, (secs, label)) in TIMER_PRESETS.iter().enumerate() {
            let row = (i / 3) as f32;
            let col = (i % 3) as f32;
            let cr = Rect {
                x: dial_card.x + look.dp(24.0) + col * (chip_w + look.dp(6.0)),
                y: py + row * look.dp(36.0),
                w: chip_w,
                h: look.dp(30.0),
            };
            let hit = ClockHit::TimerPreset(*secs);
            let active = state.timer_setup_secs == *secs;
            scene.round_rect(
                cr.x,
                cr.y,
                cr.w,
                cr.h,
                look.rad(10.0),
                if active {
                    rgba(theme.secondary_container, 1.0)
                } else {
                    rgba(theme.surface_container_highest, 1.0)
                },
            );
            state_overlay(scene, cr, look.rad(10.0), theme, &hit, state);
            scene.text_anchored(
                cr.cx(),
                text_vcenter(cr.cy(), look.fs(12.0)),
                *label,
                look.fs(12.0),
                560,
                if active {
                    rgba(theme.on_secondary_container, 1.0)
                } else {
                    rgba(theme.on_surface, 1.0)
                },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            hits.push((cr, hit));
        }
    }

    let cy_btn = dial_card.bottom() - look.dp(44.0);
    let primary = Rect {
        x: dial_card.cx() - look.dp(36.0),
        y: cy_btn - look.dp(28.0),
        w: look.dp(72.0),
        h: look.dp(56.0),
    };
    let primary_hit = ClockHit::TimerPrimary;
    let p_rad = if state.pressed.as_ref() == Some(&primary_hit) {
        look.rad(16.0)
    } else {
        look.dp(28.0)
    };
    scene.round_rect(
        primary.x,
        primary.y,
        primary.w,
        primary.h,
        p_rad,
        rgba(theme.primary, 1.0),
    );
    state_overlay(scene, primary, p_rad, theme, &primary_hit, state);
    scene.text_anchored(
        primary.cx(),
        icon_vcenter(primary.cy(), look.dp(28.0)),
        if focused.is_some_and(|t| t.running) {
            "pause"
        } else {
            "play_arrow"
        },
        look.dp(28.0),
        400,
        rgba(theme.on_primary, 1.0),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }
    hits.push((primary, primary_hit));
    let left_btn = Rect {
        x: primary.x - look.dp(46.0),
        y: cy_btn - look.dp(18.0),
        w: look.dp(36.0),
        h: look.dp(36.0),
    };
    let right_btn = Rect {
        x: primary.right() + look.dp(10.0),
        y: cy_btn - look.dp(18.0),
        w: look.dp(36.0),
        h: look.dp(36.0),
    };
    let (lh, li) = if focused.is_some() {
        (ClockHit::TimerResetFocused, "replay")
    } else {
        (ClockHit::TimerSetupDelta(-60), "remove")
    };
    let rh = if focused.is_some() {
        ClockHit::TimerExtendFocused(60)
    } else {
        ClockHit::TimerSetupDelta(60)
    };
    for (br, icon, hit) in [(left_btn, li, lh), (right_btn, "add", rh)] {
        scene.round_rect(
            br.x,
            br.y,
            br.w,
            br.h,
            look.dp(18.0),
            rgba(theme.secondary_container, 1.0),
        );
        state_overlay(scene, br, look.dp(18.0), theme, &hit, state);
        scene.text_anchored(
            br.cx(),
            icon_vcenter(br.cy(), look.dp(19.0)),
            icon,
            look.dp(19.0),
            400,
            rgba(theme.on_secondary_container, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((br, hit));
    }

    // Pomodoro card.
    scene.round_rect(
        pomo.x,
        pomo.y,
        pomo.w,
        pomo.h,
        card_r,
        if state.pomo_running {
            rgba(theme.tertiary_container, card_glass)
        } else {
            rgba(theme.surface_container_high, card_glass)
        },
    );
    scene.text(
        pomo.x + look.dp(20.0),
        pomo.y + look.dp(18.0),
        if state.pomo_focus {
            "Focus · Pomodoro"
        } else {
            "Break · Pomodoro"
        },
        look.fs(15.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    scene.text(
        pomo.x + look.dp(20.0),
        pomo.y + look.dp(40.0),
        format!(
            "Round {} of {} · 25 / 5",
            state.pomo_round, state.pomo_rounds
        ),
        look.fs(12.0),
        450,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    scene.text(
        pomo.x + look.dp(20.0),
        pomo.bottom() - look.dp(74.0),
        format_countdown(state.pomo_remaining_secs),
        look.fs(38.0),
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Mono,
    );
    let mut dot_x = pomo.x + look.dp(22.0);
    for r in 1..=state.pomo_rounds {
        let w = if r == state.pomo_round {
            look.dp(22.0)
        } else {
            look.dp(8.0)
        };
        scene.round_rect(
            dot_x,
            pomo.bottom() - look.dp(26.0),
            w,
            look.dp(8.0),
            look.dp(4.0),
            if r <= state.pomo_round {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.surface_container_highest, 1.0)
            },
        );
        dot_x += w + look.dp(6.0);
    }
    let pomo_play = Rect {
        x: pomo.right() - look.dp(64.0),
        y: pomo.bottom() - look.dp(64.0),
        w: look.dp(48.0),
        h: look.dp(48.0),
    };
    let pp_hit = ClockHit::PomoToggle;
    scene.round_rect(
        pomo_play.x,
        pomo_play.y,
        pomo_play.w,
        pomo_play.h,
        look.dp(24.0),
        rgba(theme.primary, 1.0),
    );
    state_overlay(scene, pomo_play, look.dp(24.0), theme, &pp_hit, state);
    scene.text_anchored(
        pomo_play.cx(),
        icon_vcenter(pomo_play.cy(), look.dp(24.0)),
        if state.pomo_running {
            "pause"
        } else {
            "play_arrow"
        },
        look.dp(24.0),
        400,
        rgba(theme.on_primary, 1.0),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    hits.push((pomo_play, pp_hit));
    for (offset, icon, hit) in [
        (106.0, "skip_next", ClockHit::PomoSkip),
        (144.0, "replay", ClockHit::PomoReset),
    ] {
        let br = Rect {
            x: pomo.right() - look.dp(offset),
            y: pomo.bottom() - look.dp(56.0),
            w: look.dp(34.0),
            h: look.dp(34.0),
        };
        state_overlay(scene, br, look.dp(17.0), theme, &hit, state);
        scene.text_anchored(
            br.cx(),
            icon_vcenter(br.cy(), look.dp(19.0)),
            icon,
            look.dp(19.0),
            400,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((br, hit));
    }

    // Active timers list.
    scene.round_rect(
        list.x,
        list.y,
        list.w,
        list.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
    scene.text(
        list.x + look.dp(20.0),
        list.y + look.dp(16.0),
        if state.timers.is_empty() {
            "No timers running"
        } else {
            "Timers"
        },
        look.fs(13.5),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    if state.timers.iter().any(|t| t.done) {
        let clr = Rect {
            x: list.right() - look.dp(96.0),
            y: list.y + look.dp(10.0),
            w: look.dp(82.0),
            h: look.dp(28.0),
        };
        let clr_hit = ClockHit::TimerClearDone;
        state_overlay(scene, clr, look.dp(14.0), theme, &clr_hit, state);
        scene.text_anchored(
            clr.cx(),
            text_vcenter(clr.cy(), look.fs(12.0)),
            "Clear done",
            look.fs(12.0),
            600,
            rgba(theme.primary, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        hits.push((clr, clr_hit));
    }
    let mut ty = list.y + look.dp(44.0);
    for t in state.timers.iter().take(3) {
        let tr = Rect {
            x: list.x + look.dp(10.0),
            y: ty,
            w: list.w - look.dp(20.0),
            h: look.dp(50.0),
        };
        let is_f = state.focused_timer == Some(t.id);
        let rad = if is_f { look.dp(25.0) } else { look.rad(12.0) };
        scene.round_rect(
            tr.x,
            tr.y,
            tr.w,
            tr.h,
            rad,
            if is_f {
                rgba(theme.secondary_container, 1.0)
            } else {
                rgba(theme.surface_container_highest, 1.0)
            },
        );
        let sel_hit = ClockHit::TimerSelect(t.id);
        state_overlay(scene, tr, rad, theme, &sel_hit, state);
        scene.text(
            tr.x + look.dp(16.0),
            text_vcenter(tr.cy() - look.dp(8.0), look.fs(13.5)),
            format_countdown(t.remaining_secs),
            look.fs(13.5),
            640,
            rgba(theme.on_surface, 1.0),
            FontFamily::Mono,
        );
        scene.text(
            tr.x + look.dp(16.0),
            text_vcenter(tr.cy() + look.dp(9.0), look.fs(11.5)),
            if t.done { "Done" } else { &t.label },
            look.fs(11.5),
            440,
            if t.done {
                rgba(theme.error, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
        );
        hits.push((tr, sel_hit));
        let tog_r = Rect {
            x: tr.right() - look.dp(68.0),
            y: tr.cy() - look.dp(15.0),
            w: look.dp(30.0),
            h: look.dp(30.0),
        };
        let del_r = Rect {
            x: tr.right() - look.dp(36.0),
            y: tr.cy() - look.dp(15.0),
            w: look.dp(30.0),
            h: look.dp(30.0),
        };
        for (br, icon, hit) in [
            (
                tog_r,
                if t.running {
                    "pause"
                } else if t.done {
                    "replay"
                } else {
                    "play_arrow"
                },
                ClockHit::TimerToggle(t.id),
            ),
            (del_r, "close", ClockHit::TimerDelete(t.id)),
        ] {
            state_overlay(scene, br, look.dp(15.0), theme, &hit, state);
            scene.text_anchored(
                br.cx(),
                icon_vcenter(br.cy(), look.dp(18.0)),
                icon,
                look.dp(18.0),
                400,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            hits.push((br, hit));
        }
        ty += look.dp(54.0);
    }
}

pub fn paint_stopwatch(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    vp: Rect,
    state: &ClockDialogState,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let gap = look.dp(12.0);
    let left_w = look.dp(360.0).min(vp.w * 0.54);
    let face = Rect {
        x: vp.x,
        y: vp.y,
        w: left_w,
        h: vp.h,
    };
    let laps = Rect {
        x: face.right() + gap,
        y: vp.y,
        w: (vp.w - left_w - gap).max(160.0),
        h: vp.h,
    };
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.96);
    scene.round_rect(
        face.x,
        face.y,
        face.w,
        face.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
    scene.round_rect(
        laps.x,
        laps.y,
        laps.w,
        laps.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );

    let dial_s = look.dp(240.0).min(face.w - look.dp(40.0));
    let dcx = face.cx();
    let dcy = face.y + look.dp(30.0) + dial_s * 0.5;
    let inner_s = dial_s * 0.82;
    scene.material_shape_rotated(
        dcx - inner_s * 0.5,
        dcy - inner_s * 0.5,
        inner_s,
        inner_s,
        MaterialShape::Sunny,
        ((state.sw_elapsed_secs % 60.0) * 6.0) as f32,
        if state.sw_running {
            with_alpha(rgba(theme.primary, 1.0), 0.14)
        } else {
            rgba(theme.surface_container_highest, 1.0)
        },
    );
    ring_arc(
        scene,
        dcx,
        dcy,
        dial_s * 0.5,
        look.dp(8.0),
        0.0,
        TAU,
        rgba(theme.surface_container_highest, 1.0),
    );
    let frac = ((state.sw_elapsed_secs % 60.0) / 60.0) as f32;
    ring_arc(
        scene,
        dcx,
        dcy,
        dial_s * 0.5,
        look.dp(8.0),
        -FRAC_PI_2,
        TAU * frac,
        rgba(theme.primary, 1.0),
    );
    let whole = state.sw_elapsed_secs.floor() as u64;
    let hundredths = ((state.sw_elapsed_secs.fract()) * 100.0).floor() as u64;
    scene.text_anchored(
        dcx,
        text_vcenter(dcy - look.dp(8.0), look.fs(44.0)),
        format!("{:02}:{:02}", whole / 60, whole % 60),
        look.fs(44.0),
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Mono,
        TextAnchor::Center,
    );
    scene.text_anchored(
        dcx,
        text_vcenter(dcy + look.dp(30.0), look.fs(17.0)),
        format!(".{hundredths:02}"),
        look.fs(17.0),
        600,
        rgba(theme.primary, 1.0),
        FontFamily::Mono,
        TextAnchor::Center,
    );

    let btn_cy = face.bottom() - look.dp(46.0);
    let primary = Rect {
        x: face.cx() - look.dp(38.0),
        y: btn_cy - look.dp(29.0),
        w: look.dp(76.0),
        h: look.dp(58.0),
    };
    let pp_hit = ClockHit::SwToggle;
    let pr = if state.pressed.as_ref() == Some(&pp_hit) {
        look.rad(16.0)
    } else {
        look.dp(29.0)
    };
    scene.round_rect(
        primary.x,
        primary.y,
        primary.w,
        primary.h,
        pr,
        if state.sw_running {
            rgba(theme.secondary_container, 1.0)
        } else {
            rgba(theme.primary, 1.0)
        },
    );
    state_overlay(scene, primary, pr, theme, &pp_hit, state);
    scene.text_anchored(
        primary.cx(),
        icon_vcenter(primary.cy(), look.dp(28.0)),
        if state.sw_running {
            "pause"
        } else {
            "play_arrow"
        },
        look.dp(28.0),
        400,
        if state.sw_running {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.on_primary, 1.0)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    hits.push((primary, pp_hit));

    let lap_btn = Rect {
        x: primary.x - look.dp(88.0),
        y: btn_cy - look.dp(18.0),
        w: look.dp(76.0),
        h: look.dp(36.0),
    };
    let rst_btn = Rect {
        x: primary.right() + look.dp(12.0),
        y: btn_cy - look.dp(18.0),
        w: look.dp(76.0),
        h: look.dp(36.0),
    };
    for (br, label, enabled, hit) in [
        (lap_btn, "Lap", state.sw_running, ClockHit::SwLap),
        (
            rst_btn,
            "Reset",
            state.sw_elapsed_secs > 0.0 || !state.sw_laps.is_empty(),
            ClockHit::SwReset,
        ),
    ] {
        scene.round_rect(
            br.x,
            br.y,
            br.w,
            br.h,
            look.dp(18.0),
            rgba(theme.secondary_container, if enabled { 1.0 } else { 0.45 }),
        );
        if enabled {
            state_overlay(scene, br, look.dp(18.0), theme, &hit, state);
        }
        scene.text_anchored(
            br.cx(),
            text_vcenter(br.cy(), look.fs(12.5)),
            label,
            look.fs(12.5),
            600,
            with_alpha(
                rgba(theme.on_secondary_container, 1.0),
                if enabled { 1.0 } else { 0.45 },
            ),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        if enabled {
            hits.push((br, hit));
        }
    }

    scene.text(
        laps.x + look.dp(20.0),
        laps.y + look.dp(16.0),
        if state.sw_laps.is_empty() {
            "Laps".to_owned()
        } else {
            format!(
                "{} {}",
                state.sw_laps.len(),
                if state.sw_laps.len() == 1 {
                    "lap"
                } else {
                    "laps"
                }
            )
        },
        look.fs(14.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    if state.sw_laps.is_empty() {
        scene.text_anchored(
            laps.cx(),
            icon_vcenter(laps.cy() - look.dp(10.0), look.dp(30.0)),
            "flag",
            look.dp(30.0),
            400,
            rgba(theme.on_surface_variant, 0.5),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text_anchored(
            laps.cx(),
            text_vcenter(laps.cy() + look.dp(22.0), look.fs(13.0)),
            "Laps you take land here",
            look.fs(13.0),
            450,
            rgba(theme.on_surface_variant, 0.8),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    } else {
        let splits: Vec<f64> = state
            .sw_laps
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                if i == 0 {
                    t
                } else {
                    (t - state.sw_laps[i - 1]).max(0.0)
                }
            })
            .collect();
        let min_s = splits.iter().copied().fold(f64::INFINITY, f64::min);
        let max_s = splits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut ly = laps.y + look.dp(46.0);
        for (i, &total) in state.sw_laps.iter().enumerate().rev().take(7) {
            let split = splits[i];
            let lr = Rect {
                x: laps.x + look.dp(10.0),
                y: ly,
                w: laps.w - look.dp(20.0),
                h: look.dp(44.0),
            };
            scene.round_rect(
                lr.x,
                lr.y,
                lr.w,
                lr.h,
                look.rad(12.0),
                rgba(theme.surface_container_highest, 1.0),
            );
            scene.text(
                lr.x + look.dp(14.0),
                text_vcenter(lr.cy(), look.fs(12.5)),
                format!("Lap {}", i + 1),
                look.fs(12.5),
                560,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Sans,
            );
            let split_col = if splits.len() >= 2 && (split - min_s).abs() < 1e-4 {
                rgba(theme.primary, 1.0)
            } else if splits.len() >= 2 && (split - max_s).abs() < 1e-4 {
                rgba(theme.error, 1.0)
            } else {
                rgba(theme.on_surface, 1.0)
            };
            scene.text_anchored(
                lr.cx() + look.dp(8.0),
                text_vcenter(lr.cy(), look.fs(13.0)),
                format!("{:.2}s", split),
                look.fs(13.0),
                620,
                split_col,
                FontFamily::Mono,
                TextAnchor::Center,
            );
            scene.text_anchored(
                lr.right() - look.dp(14.0),
                text_vcenter(lr.cy(), look.fs(11.5)),
                format!("{:.2}s", total),
                look.fs(11.5),
                450,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Mono,
                TextAnchor::End,
            );
            ly += look.dp(46.0);
        }
    }
}
