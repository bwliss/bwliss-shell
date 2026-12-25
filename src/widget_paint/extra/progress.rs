// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Progress widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `ProgressWidget.qml`: a wavy ring filling the card
//! minus 14dp with a centred pct/of/remaining stack, four static wavy
//! bars, and a year of dots with a maximum-pitch column choice. The
//! bars never animate: hover used to flow them (phase from the frame
//! clock), which made mere pointer movement crawl across the card.

use super::*;

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

fn paint_progress_ring(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let now = ctx.data.now;
    let frac = progress_fraction(now, inst.opts.span, ctx.data.week_starts_monday);
    // Lucid: CircularProgress fills the card with 14dp margins.
    let d = (canvas.w.min(canvas.h) - canvas.u(28.0)).max(canvas.u(40.0));
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(14.0),
        frac,
        style.accent,
        with_alpha(style.ink, 0.12),
        true,
    );
    // Centre column, spacing -2dp: pct 44/640, of-label, remaining.
    let pct_size = canvas.u(44.0);
    let of_size = canvas.u(14.0); // labelLarge
    let rem_size = canvas.u(12.0); // labelMedium
    let pct_lh = line_height(pct_size);
    let of_lh = line_height(of_size);
    let rem_lh = line_height(rem_size);
    let total_h = pct_lh - canvas.u(2.0) + of_lh - canvas.u(2.0) + canvas.u(4.0) + rem_lh;
    let top = cy - total_h * 0.5;
    canvas.tabular_text_at(
        cx,
        top + pct_lh * 0.5,
        format!("{}%", progress_pct_floor(frac)),
        pct_size,
        640,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let of_y = top + pct_lh - canvas.u(2.0);
    canvas.text_at(
        cx,
        of_y + of_lh * 0.5,
        progress_of_text(now, inst.opts.span),
        of_size,
        560,
        style.dim,
        TextAnchor::Center,
        None,
    );
    let rem_y = of_y + of_lh - canvas.u(2.0) + canvas.u(4.0);
    canvas.text_at(
        cx,
        rem_y + rem_lh * 0.5,
        progress_remaining(now, inst.opts.span, ctx.data.week_starts_monday),
        rem_size,
        520,
        style.faint,
        TextAnchor::Center,
        None,
    );
}

fn paint_progress_bars(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let spans = [
        ProgressSpan::Day,
        ProgressSpan::Week,
        ProgressSpan::Month,
        ProgressSpan::Year,
    ];
    let pad = canvas.u(18.0);
    let title_size = canvas.u(14.0); // titleSmall
    let title_lh = line_height(title_size);
    let bar_h = canvas.u(5.0);
    // Column spacing 10, per-bar spacing 4: four (title + 4 + bar) blocks.
    let block_h = title_lh + canvas.u(4.0) + bar_h;
    let total_h = block_h * 4.0 + canvas.u(10.0) * 3.0;
    let mut y = ((canvas.h - total_h) * 0.5).max(pad);
    // Always static: the wave phase is pinned at 0 regardless of
    // hover or the frame clock, so resting and hovered paints are
    // byte-identical.
    let phase = 0.0;
    for span in spans.iter() {
        let frac = progress_fraction(ctx.data.now, *span, ctx.data.week_starts_monday);
        canvas.text_at(
            pad,
            y + title_lh * 0.5,
            progress_title(ctx.data.now, *span),
            title_size,
            600,
            style.ink,
            TextAnchor::Start,
            None,
        );
        canvas.tabular_text_at(
            canvas.w - pad,
            y + title_lh * 0.5,
            format!("{}%", progress_pct_floor(frac)),
            title_size,
            600,
            style.accent,
            TextAnchor::End,
            None,
        );
        let bar_y = y + title_lh + canvas.u(4.0) + bar_h * 0.5;
        draw_linear_progress(
            canvas,
            pad,
            bar_y,
            canvas.w - pad * 2.0,
            frac,
            bar_h,
            canvas.u(2.5),
            canvas.u(22.0),
            phase,
            with_alpha(style.ink, 0.12),
            style.accent,
        );
        y += block_h + canvas.u(10.0);
    }
}

fn paint_progress_dots(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let now = ctx.data.now;
    let (doy, total) = year_day_index(now);
    let pad = canvas.u(18.0);
    let title_size = canvas.u(19.0); // titleLarge
    let title_lh = line_height(title_size);
    let sub_size = canvas.u(12.0); // bodySmall
    let sub_lh = line_height(sub_size);
    canvas.tabular_text_at(
        pad,
        canvas.u(18.0) + title_lh * 0.5,
        now.year.to_string(),
        title_size,
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let frac = progress_fraction(now, ProgressSpan::Year, ctx.data.week_starts_monday);
    canvas.tabular_text_at(
        canvas.w - pad,
        canvas.u(18.0) + title_lh * 0.5,
        format!("{}%", progress_pct_floor(frac)),
        title_size,
        600,
        style.accent,
        TextAnchor::End,
        None,
    );
    let sub_y = canvas.u(18.0) + title_lh - canvas.u(1.0);
    canvas.text_at(
        pad,
        sub_y + sub_lh * 0.5,
        format!(
            "Day {} · {}",
            doy + 1,
            progress_remaining(now, ProgressSpan::Year, ctx.data.week_starts_monday)
        ),
        sub_size,
        520,
        style.dim,
        TextAnchor::Start,
        None,
    );
    let field_y = sub_y + sub_lh + canvas.u(10.0);
    let field_h = (canvas.h - field_y - pad).max(1.0);
    let field_w = canvas.w - pad * 2.0;
    // Column count that leaves the biggest dots (7..=60 search).
    let mut cols = 7usize;
    let mut best_pitch = 0.0f32;
    for c in 7..=60usize {
        let rows = total.div_ceil(c).max(1) as f32;
        let p = (field_w / c as f32).min(field_h / rows);
        if p > best_pitch {
            best_pitch = p;
            cols = c;
        }
    }
    let rows = total.div_ceil(cols).max(1) as f32;
    let pitch = (field_w / cols as f32).min(field_h / rows).max(2.0);
    let off_x = pad + (field_w - cols as f32 * pitch) * 0.5;
    for idx in 0..total {
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        let cx = off_x + col * pitch + pitch * 0.5;
        let cy = field_y + row * pitch + pitch * 0.5;
        if idx == doy {
            canvas.circle(cx, cy, (pitch * 0.5).max(0.6), style.accent);
        } else if idx < doy {
            canvas.circle(cx, cy, (pitch * 0.32).max(0.6), with_alpha(style.ink, 0.78));
        } else {
            let month = month_of_year_day(now.year, idx);
            let alpha = if month % 2 == 0 { 0.13 } else { 0.24 };
            canvas.circle(
                cx,
                cy,
                (pitch * 0.32).max(0.6),
                with_alpha(style.ink, alpha),
            );
        }
    }
}

pub fn paint_progress(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "bars" => paint_progress_bars(canvas, inst, style, ctx),
        "dots" => paint_progress_dots(canvas, inst, style, ctx),
        _ => paint_progress_ring(canvas, inst, style, ctx),
    }
}
