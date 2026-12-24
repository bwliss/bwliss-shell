// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Sun widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `SunWidget.qml`: dashed arc with a rotating sunny
//! shape and three text blocks on arc; shape marks plus a centred wavy
//! divider on times; shape plus two-line countdown on compact.

use super::*;

// ---------------------------------------------------------------------------
// Sun
// ---------------------------------------------------------------------------

fn sun_times(ctx: &PaintContext<'_>) -> Option<(u16, u16, u16)> {
    let w = ctx.data.weather.as_ref()?;
    let rise = w.sunrise_minute?;
    let set = w.sunset_minute?;
    Some((rise, set, rise))
}

fn paint_sun_arc(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let pad = canvas.u(18.0);
    let sun_d = canvas.u(30.0);
    let horizon = canvas
        .u(112.0)
        .min((canvas.h - canvas.u(44.0)).max(canvas.u(40.0)));
    let rx = ((canvas.w - pad * 2.0 - sun_d) * 0.5).max(1.0);
    let ry = (horizon - pad - sun_d * 0.5).max(canvas.u(20.0));
    let cx0 = canvas.w * 0.5;
    match sun_times(ctx) {
        None => {
            canvas.text_at(
                canvas.w * 0.5,
                canvas.h * 0.5,
                "Sun times unavailable",
                canvas.u(14.0),
                560,
                style.dim,
                TextAnchor::Center,
                None,
            );
        }
        Some((rise, set, tomorrow_rise)) => {
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            let arc_point = |t: f32| {
                let a = std::f32::consts::PI * (1.0 + t);
                (cx0 + a.cos() * rx, horizon + a.sin() * ry)
            };
            // Dashed backdrop arc (2dp dash, 3dp gap, ink at 0.24).
            let r_avg = ((rx + ry) * 0.5).max(1.0);
            let dash = canvas.u(2.0) / r_avg / std::f32::consts::PI;
            let gap = canvas.u(3.0) / r_avg / std::f32::consts::PI;
            let mut t = 0.0f32;
            while t < 1.0 {
                let end = (t + dash).min(1.0);
                let mut seg = Vec::new();
                let steps = 3usize;
                for i in 0..=steps {
                    seg.push(arc_point(t + (end - t) * i as f32 / steps as f32));
                }
                canvas.items.push(DrawItem::Polyline {
                    points: seg,
                    width: canvas.u(2.0),
                    color: with_alpha(style.ink, 0.24),
                    closed: false,
                    fill: None,
                    fallback: None,
                });
                t = end + gap;
            }
            canvas.rect(
                pad,
                horizon,
                canvas.w - pad * 2.0,
                1.0,
                0.5,
                with_alpha(style.ink, 0.28),
            );
            // Lit portion already travelled (4dp, round caps in Lucid).
            if pos.up && pos.day_pos > 0.005 {
                let mut lit = Vec::new();
                let steps = 40usize;
                for i in 0..=steps {
                    lit.push(arc_point(pos.day_pos * i as f32 / steps as f32));
                }
                canvas.items.push(DrawItem::Polyline {
                    points: lit,
                    width: canvas.u(4.0),
                    color: style.accent,
                    closed: false,
                    fill: None,
                    fallback: None,
                });
            }
            // The sun: a sunny shape turning with the day, half-sunk and
            // faded when it is down.
            let (sx, sy) = if pos.up {
                arc_point(pos.day_pos)
            } else {
                let since_set = wrap_minutes(now_min as i32 - set as i32);
                let side = if since_set < 720 { 1.0 } else { -1.0 };
                (cx0 + side * rx, horizon)
            };
            paint_shape(
                canvas,
                MaterialShape::Sunny,
                sx,
                sy,
                sun_d,
                pos.day_pos * 360.0,
                with_alpha(style.accent, if pos.up { 1.0 } else { 0.55 }),
            );
            // Centre countdown above the horizon, inside the arc.
            let next_label_size = canvas.u(12.0);
            let span_size = canvas.u(19.0);
            let col_h = line_height(next_label_size) - canvas.u(2.0) + line_height(span_size);
            let col_top = horizon - col_h - canvas.u(10.0);
            canvas.text_at(
                cx0,
                col_top + line_height(next_label_size) * 0.5,
                if pos.next_is_sunset {
                    "Sunset in"
                } else {
                    "Sunrise in"
                },
                next_label_size,
                520,
                style.dim,
                TextAnchor::Center,
                None,
            );
            canvas.tabular_text_at(
                cx0,
                col_top + line_height(next_label_size) - canvas.u(2.0)
                    + line_height(span_size) * 0.5,
                sun_span(pos.next_in_min),
                span_size,
                600,
                style.ink,
                TextAnchor::Center,
                None,
            );
            // Sunrise/Sunset label+time pairs at both ends, daylight span
            // centred, all under the horizon.
            let end_label = canvas.u(12.0);
            let end_time = canvas.u(16.0);
            let end_col_h = line_height(end_label) - canvas.u(1.0) + line_height(end_time);
            let end_top = horizon + canvas.u(10.0);
            canvas.text_at(
                pad,
                end_top + line_height(end_label) * 0.5,
                "Sunrise",
                end_label,
                520,
                style.dim,
                TextAnchor::Start,
                None,
            );
            canvas.tabular_text_at(
                pad,
                end_top + line_height(end_label) - canvas.u(1.0) + line_height(end_time) * 0.5,
                format_clock_minute(rise, ctx.data.use_24h),
                end_time,
                600,
                style.ink,
                TextAnchor::Start,
                None,
            );
            canvas.text_at(
                canvas.w - pad,
                end_top + line_height(end_label) * 0.5,
                "Sunset",
                end_label,
                520,
                style.dim,
                TextAnchor::End,
                None,
            );
            canvas.tabular_text_at(
                canvas.w - pad,
                end_top + line_height(end_label) - canvas.u(1.0) + line_height(end_time) * 0.5,
                format_clock_minute(set, ctx.data.use_24h),
                end_time,
                600,
                style.ink,
                TextAnchor::End,
                None,
            );
            let _ = end_col_h;
            let day_len = wrap_minutes(set as i32 - rise as i32) as u16;
            let cen_top = horizon + canvas.u(12.0);
            canvas.text_at(
                cx0,
                cen_top + line_height(end_label) * 0.5,
                sun_span(day_len),
                end_label,
                600,
                style.ink,
                TextAnchor::Center,
                None,
            );
            canvas.text_at(
                cx0,
                cen_top + line_height(end_label) - canvas.u(1.0)
                    + line_height(canvas.u(11.0)) * 0.5,
                "of daylight",
                canvas.u(11.0),
                520,
                style.faint,
                TextAnchor::Center,
                None,
            );
        }
    }
}

fn paint_sun_times(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let pad = canvas.u(18.0);
    match sun_times(ctx) {
        None => {
            canvas.text_at(
                canvas.w * 0.5,
                canvas.h * 0.5,
                "Sun times unavailable",
                canvas.u(14.0),
                560,
                style.dim,
                TextAnchor::Center,
                None,
            );
        }
        Some((rise, set, tomorrow_rise)) => {
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            let mark_d = canvas.u(46.0);
            let row_h = canvas.u(58.0);
            let rows = [
                (MaterialShape::Sunny, "Sunrise", rise, !pos.next_is_sunset),
                (MaterialShape::SemiCircle, "Sunset", set, pos.next_is_sunset),
            ];
            for (i, (shape, label, at, is_next)) in rows.iter().enumerate() {
                let row_y = if i == 0 {
                    canvas.u(14.0)
                } else {
                    (canvas.h - canvas.u(14.0) - row_h).max(canvas.u(14.0))
                };
                let cy = row_y + row_h * 0.5;
                paint_shape(
                    canvas,
                    *shape,
                    pad + mark_d * 0.5,
                    cy,
                    mark_d,
                    0.0,
                    if *is_next {
                        style.accent
                    } else {
                        with_alpha(style.accent, 0.45)
                    },
                );
                let col_x = pad + mark_d + canvas.u(14.0);
                let label_size = canvas.u(14.0);
                let time_size = canvas.u(26.0);
                let col_h = line_height(label_size) - canvas.u(2.0) + line_height(time_size);
                let top = cy - col_h * 0.5;
                let label_text = if *is_next {
                    format!("{label} · in {}", sun_span(pos.next_in_min))
                } else {
                    label.to_string()
                };
                canvas.text_at(
                    col_x,
                    top + line_height(label_size) * 0.5,
                    label_text,
                    label_size,
                    560,
                    if *is_next { style.accent } else { style.dim },
                    TextAnchor::Start,
                    Some((canvas.w - pad - col_x).max(1.0)),
                );
                canvas.tabular_text_at(
                    col_x,
                    top + line_height(label_size) - canvas.u(2.0) + line_height(time_size) * 0.5,
                    format_clock_minute(*at, ctx.data.use_24h),
                    time_size,
                    600,
                    style.ink,
                    TextAnchor::Start,
                    Some((canvas.w - pad - col_x).max(1.0)),
                );
            }
            // Centred wavy divider across the middle.
            draw_linear_progress(
                canvas,
                pad,
                canvas.h * 0.5,
                canvas.w - pad * 2.0,
                1.0,
                canvas.u(2.0),
                canvas.u(3.0),
                canvas.u(18.0),
                0.0,
                CLEAR,
                with_alpha(style.ink, 0.22),
            );
        }
    }
}

fn paint_sun_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    match sun_times(ctx) {
        None => {
            canvas.text_at(
                canvas.w * 0.5,
                canvas.h * 0.5,
                "Sun times unavailable",
                canvas.u(13.0),
                560,
                style.dim,
                TextAnchor::Center,
                None,
            );
        }
        Some((rise, set, tomorrow_rise)) => {
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            let mark_d = canvas.u(46.0);
            let mark_cx = canvas.u(16.0) + mark_d * 0.5;
            let cy = canvas.h * 0.5;
            let shape = if pos.next_is_sunset {
                MaterialShape::SemiCircle
            } else {
                MaterialShape::Sunny
            };
            paint_shape(canvas, shape, mark_cx, cy, mark_d, 0.0, style.accent);
            let col_x = canvas.u(16.0) + mark_d + canvas.u(12.0);
            let label_size = canvas.u(14.0);
            let time_size = canvas.u(28.0);
            let col_h = line_height(label_size) - canvas.u(2.0) + line_height(time_size);
            let top = cy - col_h * 0.5;
            let what = if pos.next_is_sunset {
                "Sunset"
            } else {
                "Sunrise"
            };
            canvas.text_at(
                col_x,
                top + line_height(label_size) * 0.5,
                format!("{what} · in {}", sun_span(pos.next_in_min)),
                label_size,
                560,
                style.dim,
                TextAnchor::Start,
                Some((canvas.w - col_x - canvas.u(12.0)).max(1.0)),
            );
            canvas.tabular_text_at(
                col_x,
                top + line_height(label_size) - canvas.u(2.0) + line_height(time_size) * 0.5,
                format_clock_minute(pos.next_at, ctx.data.use_24h),
                time_size,
                600,
                style.ink,
                TextAnchor::Start,
                Some((canvas.w - col_x - canvas.u(12.0)).max(1.0)),
            );
            let _ = (rise, set, tomorrow_rise);
        }
    }
}

pub fn paint_sun(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "times" => paint_sun_times(canvas, inst, style, ctx),
        "compact" => paint_sun_compact(canvas, inst, style, ctx),
        _ => paint_sun_arc(canvas, inst, style, ctx),
    }
}
