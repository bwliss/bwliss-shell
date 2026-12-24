// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Timer widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `TimerWidget.qml`: a thick countdown ring over a
//! slowly turning cookie12 (sunny when done), a Fab-centred control row,
//! one-tap preset chips when nothing is set; pomodoro phase title over a
//! cookie/clover backdrop with pill round dots; stopwatch with accent
//! hundredths and replay/Fab/flag controls. Ring and pomodoro control
//! keys are distinct from the stopwatch lap/reset keys (the live
//! handler maps only those two today).

use super::*;

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

/// Lucid `Chrono.label(sec)` default timer name.
fn timer_default_label(total_ms: u64) -> String {
    let secs = total_ms as f32 / 1000.0;
    if secs >= 3600.0 {
        let h = (secs / 360.0).round() / 10.0;
        if (h - h.round()).abs() < 0.01 {
            format!("{} h timer", h.round() as i64)
        } else {
            format!("{h:.1} h timer")
        }
    } else {
        format!("{} min timer", (secs / 60.0).round() as i64)
    }
}

/// Lucid Fab: a 46dp pill (1.25x wide, half height radius) with a filled
/// glyph. Returns its width.
fn paint_fab(
    canvas: &mut Canvas,
    style: &Style,
    cx: f32,
    cy: f32,
    icon: &'static str,
    action: WidgetAction,
) -> f32 {
    let d = canvas.u(46.0);
    let w = d * 1.25;
    let x = cx - w * 0.5;
    canvas.rect(x, cy - d * 0.5, w, d, d * 0.5, style.accent);
    canvas.icon_centered(icon, cx, cy, d * 0.46, style.fg_accent, 1.0);
    canvas.widget_target(action, x, cy - d * 0.5, w, d);
    w
}

/// Lucid IconButton "s": 36dp box, 20dp ink glyph. Returns its width.
fn paint_icon_button(
    canvas: &mut Canvas,
    style: &Style,
    x: f32,
    cy: f32,
    icon: &'static str,
    action: WidgetAction,
) -> f32 {
    let d = canvas.u(36.0);
    canvas.icon_centered(icon, x + d * 0.5, cy, canvas.u(20.0), style.ink, 1.0);
    canvas.widget_target(action, x, cy - d * 0.5, d, d);
    d
}

fn paint_timer_presets(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style) {
    let presets = parse_timer_presets(&inst.opts.presets);
    let presets: Vec<u32> = presets.into_iter().take(4).collect();
    let icon_d = canvas.u(30.0);
    let title_size = canvas.u(14.0);
    let chip_w = canvas.u(64.0);
    let chip_h = canvas.u(40.0);
    let gap = canvas.u(6.0);
    let cols = 2usize;
    let rows = presets.len().div_ceil(cols).max(1);
    let col_h = icon_d
        + canvas.u(12.0)
        + line_height(title_size)
        + canvas.u(12.0)
        + chip_h * rows as f32
        + gap * (rows - 1) as f32;
    let mut y = ((canvas.h - col_h) * 0.5).max(0.0);
    canvas.icon_centered(
        "timer",
        canvas.w * 0.5,
        y + icon_d * 0.5,
        icon_d,
        style.accent,
        1.0,
    );
    y += icon_d + canvas.u(12.0);
    canvas.text_at(
        canvas.w * 0.5,
        y + line_height(title_size) * 0.5,
        "Start a timer",
        title_size,
        600,
        style.ink,
        TextAnchor::Center,
        None,
    );
    y += line_height(title_size) + canvas.u(12.0);
    let grid_w = chip_w * cols as f32 + gap * (cols as f32 - 1.0);
    let gx = (canvas.w - grid_w) * 0.5;
    for (i, mins) in presets.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = gx + col * (chip_w + gap);
        let cy = y + row * (chip_h + gap);
        canvas.rect(
            x,
            cy,
            chip_w,
            chip_h,
            chip_h * 0.5,
            with_alpha(style.accent, 0.16),
        );
        canvas.tabular_text_at(
            x + chip_w * 0.5,
            cy + chip_h * 0.5,
            format!("{mins} min"),
            canvas.u(14.0),
            660,
            style.ink,
            TextAnchor::Center,
            None,
        );
        canvas.widget_target(WidgetAction::TimerPreset(*mins), x, cy, chip_w, chip_h);
    }
}

fn paint_timer_ring(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let t = &ctx.data.timer;
    if t.total_ms == 0 {
        paint_timer_presets(canvas, inst, style);
        return;
    }
    let frac = (t.remaining_ms as f32 / t.total_ms as f32).clamp(0.0, 1.0);
    // Lucid dial: min(w-32, h-84) at y=12, centred horizontally.
    let d = (canvas.w - canvas.u(32.0))
        .min(canvas.h - canvas.u(84.0))
        .max(canvas.u(40.0));
    let cx = canvas.w * 0.5;
    let cy = canvas.u(12.0) + d * 0.5;
    // Backdrop shape turning behind the ring (40s cookie, 6s sunny done).
    let spinning = t.running || t.done;
    let rotation = if spinning {
        let period = if t.done { 6.0 } else { 40.0 };
        (ctx.frame_seconds * 360.0 / period) % 360.0
    } else {
        0.0
    };
    paint_shape(
        canvas,
        if t.done {
            MaterialShape::Sunny
        } else {
            MaterialShape::Cookie12Sided
        },
        cx,
        cy,
        (d - canvas.u(30.0)).max(1.0),
        rotation,
        with_alpha(style.accent, if t.done { 0.30 } else { 0.10 }),
    );
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(9.0),
        frac,
        style.accent,
        with_alpha(style.ink, 0.10),
        true,
    );
    // Centre column: timer label over the countdown (or Done).
    let label_size = canvas.u(12.0);
    let big_size = ((d * if t.remaining_ms >= 3_600_000 {
        0.20
    } else {
        0.25
    })
    .round())
    .max(canvas.u(14.0));
    let col_h = line_height(label_size) - canvas.u(4.0) + line_height(big_size);
    let top = cy - col_h * 0.5;
    canvas.text_at(
        cx,
        top + line_height(label_size) * 0.5,
        timer_default_label(t.total_ms),
        label_size,
        520,
        style.dim,
        TextAnchor::Center,
        Some(d),
    );
    canvas.tabular_text_at(
        cx,
        top + line_height(label_size) - canvas.u(4.0) + line_height(big_size) * 0.5,
        if t.done {
            "Done".to_string()
        } else {
            format_countdown_ms(t.remaining_ms)
        },
        big_size,
        640,
        style.ink,
        TextAnchor::Center,
        Some(d),
    );
    // Controls: replay / Fab / extend-or-dismiss, centred at the foot.
    let btn_cy = canvas.h - canvas.u(12.0) - canvas.u(23.0);
    let fab_w = canvas.u(46.0) * 1.25;
    let ib_w = canvas.u(36.0);
    let total_w = ib_w + canvas.u(8.0) + fab_w + canvas.u(8.0) + ib_w;
    let mut x = (canvas.w - total_w) * 0.5;
    paint_icon_button(
        canvas,
        style,
        x,
        btn_cy,
        "replay",
        WidgetAction::TimerControl("timer_reset"),
    );
    x += ib_w + canvas.u(8.0);
    let fab_icon = if t.running {
        "pause"
    } else if t.done {
        "replay"
    } else {
        "play_arrow"
    };
    paint_fab(
        canvas,
        style,
        x + fab_w * 0.5,
        btn_cy,
        fab_icon,
        WidgetAction::TimerControl("timer_toggle"),
    );
    x += fab_w + canvas.u(8.0);
    if t.done {
        paint_icon_button(
            canvas,
            style,
            x,
            btn_cy,
            "close",
            WidgetAction::TimerControl("timer_close"),
        );
    } else {
        paint_icon_button(
            canvas,
            style,
            x,
            btn_cy,
            "more_time",
            WidgetAction::TimerControl("timer_extend"),
        );
    }
}

fn paint_timer_pomodoro(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let t = &ctx.data.timer;
    let _ = inst;
    let idle = t.pomo_total_ms == 0 && t.pomo_remaining_ms == 0;
    // Phase title centred at the top.
    let title = if idle {
        "Pomodoro"
    } else if t.pomo_focus {
        "Focus"
    } else {
        "Break"
    };
    canvas.text_at(
        canvas.w * 0.5,
        canvas.u(14.0) + line_height(canvas.u(14.0)) * 0.5,
        title,
        canvas.u(14.0),
        600,
        style.ink,
        TextAnchor::Center,
        None,
    );
    // Dial at y=40: shape backdrop fills it, ring at 78% inside.
    let d = (canvas.w - canvas.u(40.0))
        .min(canvas.h - canvas.u(124.0))
        .max(canvas.u(40.0));
    let cx = canvas.w * 0.5;
    let cy = canvas.u(40.0) + d * 0.5;
    paint_shape(
        canvas,
        if t.pomo_focus || idle {
            MaterialShape::Cookie9Sided
        } else {
            MaterialShape::Clover4Leaf
        },
        cx,
        cy,
        d,
        0.0,
        with_alpha(style.accent, 0.14),
    );
    let frac = if t.pomo_total_ms > 0 && !idle {
        (t.pomo_remaining_ms as f32 / t.pomo_total_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    canvas.circular_progress(
        cx,
        cy,
        d * 0.78,
        canvas.u(6.0),
        frac,
        style.accent,
        with_alpha(style.ink, 0.10),
        true,
    );
    let big_size = (d * 0.2).round().max(canvas.u(14.0));
    let centre_text = if idle {
        "25:00".to_string()
    } else {
        format_countdown_ms(t.pomo_remaining_ms)
    };
    canvas.tabular_text_at(
        cx,
        cy,
        centre_text,
        big_size,
        640,
        style.ink,
        TextAnchor::Center,
        Some(d * 0.78),
    );
    // Round pills under the dial (current round widened, accent).
    let rounds = (t.pomo_rounds.max(1)) as usize;
    let done_rounds = (t.pomo_round as usize) % rounds;
    let pill_h = canvas.u(7.0);
    let pill_wide = canvas.u(18.0);
    let pill_narrow = canvas.u(7.0);
    let spacing = canvas.u(5.0);
    let widths: Vec<f32> = (0..rounds)
        .map(|i| {
            if i == done_rounds && t.pomo_focus && !idle {
                pill_wide
            } else {
                pill_narrow
            }
        })
        .collect();
    let total_w: f32 = widths.iter().sum::<f32>() + spacing * (rounds - 1) as f32;
    let mut x = (canvas.w - total_w) * 0.5;
    let dots_y = cy + d * 0.5 + canvas.u(10.0);
    for (i, w) in widths.iter().enumerate() {
        let current = i == done_rounds && t.pomo_focus && !idle;
        let fill = if i < done_rounds || current {
            style.accent
        } else {
            with_alpha(style.ink, 0.20)
        };
        canvas.rect(x, dots_y, *w, pill_h, pill_h * 0.5, fill);
        x += w + spacing;
    }
    // Controls: stop / Fab / skip at the foot.
    let btn_cy = canvas.h - canvas.u(12.0) - canvas.u(23.0);
    let fab_w = canvas.u(46.0) * 1.25;
    let ib_w = canvas.u(36.0);
    let total_w = ib_w + canvas.u(8.0) + fab_w + canvas.u(8.0) + ib_w;
    let mut x = (canvas.w - total_w) * 0.5;
    paint_icon_button(
        canvas,
        style,
        x,
        btn_cy,
        "stop",
        WidgetAction::TimerControl("pomo_stop"),
    );
    x += ib_w + canvas.u(8.0);
    paint_fab(
        canvas,
        style,
        x + fab_w * 0.5,
        btn_cy,
        if idle { "play_arrow" } else { "pause" },
        WidgetAction::TimerControl("pomo_toggle"),
    );
    x += fab_w + canvas.u(8.0);
    paint_icon_button(
        canvas,
        style,
        x,
        btn_cy,
        "skip_next",
        WidgetAction::TimerControl("pomo_skip"),
    );
}

fn paint_timer_stopwatch(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let t = &ctx.data.timer;
    // Reading row centred: main clock 52/640 ink + accent hundredths
    // baseline-aligned beside it. (No lap line: TimerInfoData carries
    // no laps yet.)
    let full = format_stopwatch_ms(t.stopwatch_ms);
    let (main, hundredths) = match full.split_once('.') {
        Some((m, h)) => (m.to_string(), format!(".{h}")),
        None => (full.clone(), String::new()),
    };
    let main_size = canvas.u(52.0);
    let hund_size = canvas.u(24.0);
    let main_w = text_width(&main, main_size, 640);
    let hund_w = text_width(&hundredths, hund_size, 600);
    let row_w = main_w + hund_w;
    let row_x = (canvas.w - row_w) * 0.5;
    let row_h = line_height(main_size);
    let row_y = ((canvas.h - canvas.u(58.0) - row_h) * 0.5).max(0.0);
    let main_cy = row_y + row_h * 0.5;
    canvas.tabular_text_at(
        row_x,
        main_cy,
        main,
        main_size,
        640,
        style.ink,
        TextAnchor::Start,
        None,
    );
    // Baseline-aligned: drop the smaller run by the cap-height delta.
    let hund_cy = main_cy + (main_size - hund_size) * 0.32;
    canvas.tabular_text_at(
        row_x + main_w,
        hund_cy,
        hundredths,
        hund_size,
        600,
        style.accent,
        TextAnchor::Start,
        None,
    );
    // Controls: replay / Fab / flag, centred at the foot (16dp margin).
    let btn_cy = canvas.h - canvas.u(16.0) - canvas.u(23.0);
    let fab_w = canvas.u(46.0) * 1.25;
    let ib_w = canvas.u(36.0);
    let total_w = ib_w + canvas.u(8.0) + fab_w + canvas.u(8.0) + ib_w;
    let mut x = (canvas.w - total_w) * 0.5;
    paint_icon_button(
        canvas,
        style,
        x,
        btn_cy,
        "replay",
        WidgetAction::TimerControl("reset"),
    );
    x += ib_w + canvas.u(8.0);
    paint_fab(
        canvas,
        style,
        x + fab_w * 0.5,
        btn_cy,
        if t.stopwatch_running {
            "pause"
        } else {
            "play_arrow"
        },
        WidgetAction::TimerControl("toggle"),
    );
    x += fab_w + canvas.u(8.0);
    paint_icon_button(
        canvas,
        style,
        x,
        btn_cy,
        "flag",
        WidgetAction::TimerControl("lap"),
    );
}

pub fn paint_timer(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "pomodoro" => paint_timer_pomodoro(canvas, inst, style, ctx),
        "stopwatch" => paint_timer_stopwatch(canvas, inst, style, ctx),
        _ => paint_timer_ring(canvas, inst, style, ctx),
    }
}
