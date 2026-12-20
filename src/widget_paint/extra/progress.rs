// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Progress widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

fn paint_progress_ring(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let now = ctx.data.now;
    let frac = progress_fraction(now, inst.opts.span, ctx.data.week_starts_monday);
    let d = (canvas.w.min(canvas.h) - canvas.u(24.0)).max(canvas.u(40.0));
    let cx;
    let cy;
    if canvas.h > canvas.w {
        cx = canvas.w * 0.5;
        cy = canvas.h * 0.42;
    } else {
        cx = canvas.w * 0.5;
        cy = canvas.h * 0.5;
    }
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(14.0),
        frac,
        style.accent,
        track_color(style),
        true,
    );
    let pct = format!("{}%", (frac * 100.0).round() as i64);
    canvas.tabular_text_at(
        cx,
        cy - canvas.u(2.0),
        pct,
        canvas.u(34.0),
        640,
        style.ink,
        TextAnchor::Center,
        None,
    );
    canvas.text_at(
        cx,
        cy + canvas.u(28.0),
        inst.opts.span.label(),
        canvas.u(14.0),
        520,
        style.dim,
        TextAnchor::Center,
        None,
    );
}

fn paint_progress_bars(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let spans = [
        ProgressSpan::Day,
        ProgressSpan::Week,
        ProgressSpan::Month,
        ProgressSpan::Year,
    ];
    let pad = canvas.u(20.0);
    let row_h = (canvas.h - canvas.u(36.0)) / 4.0;
    for (i, span) in spans.iter().enumerate() {
        let frac = progress_fraction(ctx.data.now, *span, ctx.data.week_starts_monday);
        let y = canvas.u(18.0) + i as f32 * row_h;
        let cy = y + row_h * 0.5;
        canvas.text_at(
            pad,
            cy - canvas.u(9.0),
            span.label(),
            canvas.u(14.0),
            560,
            style.ink,
            TextAnchor::Start,
            None,
        );
        let bar_y = cy + canvas.u(6.0);
        let bar_w = canvas.w - pad * 2.0 - canvas.u(52.0);
        let bar_h = canvas.u(10.0);
        canvas.rect(pad, bar_y, bar_w, bar_h, bar_h * 0.5, track_color(style));
        if frac > 0.001 {
            canvas.rect(
                pad,
                bar_y,
                (bar_w * frac).max(bar_h),
                bar_h,
                bar_h * 0.5,
                style.accent,
            );
        }
        canvas.tabular_text_at(
            canvas.w - pad,
            bar_y + bar_h * 0.5,
            format!("{}%", (frac * 100.0).round() as i64),
            canvas.u(13.0),
            600,
            style.dim,
            TextAnchor::End,
            None,
        );
    }
}

fn paint_progress_dots(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let (doy, total) = year_day_index(ctx.data.now);
    let pad = canvas.u(18.0);
    let avail_w = canvas.w - pad * 2.0;
    let avail_h = canvas.h - canvas.u(52.0);
    let cols = ((avail_w / canvas.u(11.0)) as usize).clamp(12, 64).min(total);
    let rows = total.div_ceil(cols.max(1));
    let pitch_w = avail_w / cols as f32;
    let pitch_h = (avail_h / rows as f32).min(pitch_w);
    let pitch = pitch_w.min(pitch_h).max(2.0);
    let grid_w = pitch * cols as f32;
    let grid_h = pitch * rows as f32;
    let ox = (canvas.w - grid_w) * 0.5;
    let oy = canvas.u(40.0) + (avail_h - grid_h).max(0.0) * 0.5;
    canvas.text_at(
        pad,
        canvas.u(24.0),
        "Year",
        canvas.u(15.0),
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let frac = progress_fraction(ctx.data.now, ProgressSpan::Year, ctx.data.week_starts_monday);
    canvas.tabular_text_at(
        canvas.w - pad,
        canvas.u(24.0),
        format!("{}%", (frac * 100.0).round() as i64),
        canvas.u(14.0),
        600,
        style.dim,
        TextAnchor::End,
        None,
    );
    let dot = (pitch * 0.58).max(1.2);
    let pulse = 1.0 + 0.25 * (ctx.frame_seconds * 3.0).sin();
    for idx in 0..total {
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        let cx = ox + col * pitch + pitch * 0.5;
        let cy = oy + row * pitch + pitch * 0.5;
        if idx == doy {
            canvas.circle(cx, cy, dot * 0.85 * pulse, with_alpha(style.accent, 0.35));
            canvas.circle(cx, cy, dot * 0.5, style.accent);
        } else if idx < doy {
            canvas.circle(cx, cy, dot * 0.5, style.accent);
        } else {
            canvas.circle(cx, cy, dot * 0.5, track_color(style));
        }
    }
}

pub fn paint_progress(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "bars" => paint_progress_bars(canvas, inst, style, ctx),
        "dots" => paint_progress_dots(canvas, inst, style, ctx),
        _ => paint_progress_ring(canvas, inst, style, ctx),
    }
}

