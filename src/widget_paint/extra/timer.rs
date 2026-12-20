// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Timer widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

fn paint_timer_presets(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style) {
    let presets = parse_timer_presets(&inst.opts.presets);
    let pad = canvas.u(18.0);
    canvas.text_at(pad, canvas.u(30.0), "Timer", canvas.u(16.0), 620, style.ink, TextAnchor::Start, None);
    canvas.text_at(pad, canvas.u(52.0), "Tap a length to start", canvas.u(12.5), 520, style.dim, TextAnchor::Start, None);
    let gap = canvas.u(10.0);
    let chip_w = (canvas.w - pad * 2.0 - gap * 3.0) / 4.0;
    let chip_h = canvas.u(44.0);
    let y = (canvas.h - chip_h) * 0.62;
    for (i, mins) in presets.iter().take(4).enumerate() {
        let x = pad + i as f32 * (chip_w + gap);
        canvas.rect(x, y, chip_w, chip_h, canvas.u(14.0), with_alpha(style.accent, 0.16));
        canvas.tabular_text_at(x + chip_w * 0.5, y + chip_h * 0.5, format!("{mins}m"), canvas.u(16.0), 640, style.accent, TextAnchor::Center, None);
        canvas.widget_target(WidgetAction::TimerPreset(*mins), x, y, chip_w, chip_h);
    }
    if presets.len() > 4 {
        canvas.text_at(canvas.w * 0.5, y + chip_h + canvas.u(22.0), format!("+{} more", presets.len() - 4), canvas.u(12.0), 520, style.faint, TextAnchor::Center, None);
    }
}

fn paint_timer_ring(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let t = &ctx.data.timer;
    if t.total_ms == 0 {
        paint_timer_presets(canvas, inst, style);
        return;
    }
    let frac = if t.total_ms > 0 { (t.remaining_ms as f32 / t.total_ms as f32).clamp(0.0, 1.0) } else { 0.0 };
    let d = (canvas.w.min(canvas.h) - canvas.u(56.0)).max(canvas.u(60.0));
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.44;
    let hue = if t.done {
        let pulse = 0.7 + 0.3 * (ctx.frame_seconds * 4.0).sin();
        with_alpha(style.accent, pulse.clamp(0.3, 1.0))
    } else {
        style.accent
    };
    canvas.circular_progress(cx, cy, d, canvas.u(12.0), frac, hue, track_color(style), true);
    canvas.tabular_text_at(
        cx,
        cy,
        format_countdown_ms(t.remaining_ms),
        canvas.u(32.0),
        660,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let label = if t.done {
        "Done"
    } else if t.running {
        "Running"
    } else {
        "Paused"
    };
    canvas.text_at(cx, canvas.h - canvas.u(24.0), label, canvas.u(13.0), 560, style.dim, TextAnchor::Center, None);
}

fn paint_timer_pomodoro(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let t = &ctx.data.timer;
    let _ = inst;
    let d = (canvas.w.min(canvas.h) - canvas.u(64.0)).max(canvas.u(60.0));
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.40;
    let frac = if t.pomo_total_ms > 0 {
        (t.pomo_remaining_ms as f32 / t.pomo_total_ms as f32).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let hue = if t.pomo_focus { style.accent } else { style.tertiary };
    canvas.circular_progress(cx, cy, d, canvas.u(12.0), frac, hue, track_color(style), true);
    canvas.tabular_text_at(cx, cy, format_countdown_ms(t.pomo_remaining_ms), canvas.u(30.0), 660, style.ink, TextAnchor::Center, None);
    canvas.text_at(
        cx,
        cy + canvas.u(28.0),
        if t.pomo_focus { "Focus" } else { "Break" },
        canvas.u(13.0),
        560,
        style.dim,
        TextAnchor::Center,
        None,
    );
    // Round dots.
    let rounds = t.pomo_rounds.max(1) as usize;
    let done = (t.pomo_round as usize) % rounds;
    let dot_d = canvas.u(12.0);
    let gap = canvas.u(8.0);
    let total_w = dot_d * rounds as f32 + gap * (rounds as f32 - 1.0);
    let ox = (canvas.w - total_w) * 0.5;
    let oy = canvas.h - canvas.u(36.0);
    for i in 0..rounds {
        let x = ox + i as f32 * (dot_d + gap);
        let fill = if i < done {
            hue
        } else if i == done && t.pomo_focus {
            with_alpha(hue, 0.45 + 0.3 * (ctx.frame_seconds * 2.0).sin())
        } else {
            track_color(style)
        };
        canvas.circle(x + dot_d * 0.5, oy + dot_d * 0.5, dot_d * 0.5, fill);
    }
}

fn paint_timer_stopwatch(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let t = &ctx.data.timer;
    let pad = canvas.u(18.0);
    canvas.text_at(pad, canvas.u(28.0), "Stopwatch", canvas.u(15.0), 620, style.ink, TextAnchor::Start, None);
    canvas.tabular_text_at(
        canvas.w * 0.5,
        canvas.h * 0.46,
        format_stopwatch_ms(t.stopwatch_ms),
        canvas.u(38.0),
        680,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let btn_h = canvas.u(36.0);
    let btn_y = canvas.h - pad - btn_h;
    let gap = canvas.u(10.0);
    let btn_w = (canvas.w - pad * 2.0 - gap) * 0.5;
    canvas.rect(pad, btn_y, btn_w, btn_h, btn_h * 0.5, with_alpha(style.ink, 0.10));
    canvas.text_at(pad + btn_w * 0.5, btn_y + btn_h * 0.5, "Lap", canvas.u(13.5), 600, style.ink, TextAnchor::Center, None);
    canvas.widget_target(WidgetAction::TimerControl("lap"), pad, btn_y, btn_w, btn_h);
    let reset_x = pad + btn_w + gap;
    canvas.rect(reset_x, btn_y, btn_w, btn_h, btn_h * 0.5, with_alpha(style.accent, 0.18));
    canvas.text_at(reset_x + btn_w * 0.5, btn_y + btn_h * 0.5, "Reset", canvas.u(13.5), 600, style.accent, TextAnchor::Center, None);
    canvas.widget_target(WidgetAction::TimerControl("reset"), reset_x, btn_y, btn_w, btn_h);
}

pub fn paint_timer(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "pomodoro" => paint_timer_pomodoro(canvas, inst, style, ctx),
        "stopwatch" => paint_timer_stopwatch(canvas, inst, style, ctx),
        _ => paint_timer_ring(canvas, inst, style, ctx),
    }
}

