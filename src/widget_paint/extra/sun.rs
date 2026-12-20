// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Sun widget kind (extracted from `extra.rs`).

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

fn paint_sun_arc(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let pad = canvas.u(18.0);
    let sun_d = canvas.u(30.0);
    let horizon = canvas.h - canvas.u(48.0);
    let rx = ((canvas.w - pad * 2.0 - sun_d) * 0.5).max(1.0);
    let ry = (horizon - pad - sun_d * 0.5).max(canvas.u(20.0));
    let cx0 = canvas.w * 0.5;
    match sun_times(ctx) {
        None => {
            canvas.text_at(canvas.w * 0.5, canvas.h * 0.5, "Sun times unavailable", canvas.u(14.0), 560, style.dim, TextAnchor::Center, None);
        }
        Some((rise, set, tomorrow_rise)) => {
            // Arc path.
            let mut pts = Vec::new();
            let steps = 40usize;
            for i in 0..=steps {
                let a = std::f32::consts::PI * (1.0 + i as f32 / steps as f32);
                pts.push((cx0 + a.cos() * rx, horizon + a.sin() * ry));
            }
            canvas.items.push(DrawItem::Polyline {
                points: pts,
                width: 2.0,
                color: with_alpha(style.ink, 0.35),
                closed: false,
                fill: None,
                fallback: None,
            });
            canvas.rect(pad, horizon, canvas.w - pad * 2.0, 1.5, 1.0, with_alpha(style.ink, 0.25));
            // Daylight portion already travelled.
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            if pos.up && pos.day_pos > 0.001 {
                let mut lit = Vec::new();
                let travelled = (pos.day_pos * steps as f32) as usize;
                for i in 0..=travelled.min(steps) {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / steps as f32);
                    lit.push((cx0 + a.cos() * rx, horizon + a.sin() * ry));
                }
                if lit.len() >= 2 {
                    canvas.items.push(DrawItem::Polyline {
                        points: lit,
                        width: 3.0,
                        color: style.accent,
                        closed: false,
                        fill: None,
                        fallback: None,
                    });
                }
            }
            let angle = std::f32::consts::PI * (1.0 + pos.day_pos);
            let (sx, sy) = if pos.up {
                (cx0 + angle.cos() * rx, horizon + angle.sin() * ry)
            } else {
                let since_set = wrap_minutes(now_min as i32 - set as i32);
                let side = if since_set < 720 { 1.0 } else { -1.0 };
                (cx0 + side * rx, horizon)
            };
            canvas.circle(sx, sy, sun_d * 0.5, with_alpha(style.accent, 0.20));
            canvas.circle(sx, sy, sun_d * 0.32, style.accent);
            canvas.text_at(pad, canvas.h - canvas.u(16.0), format_clock_minute(rise, ctx.data.use_24h), canvas.u(13.0), 600, style.ink, TextAnchor::Start, None);
            canvas.text_at(canvas.w - pad, canvas.h - canvas.u(16.0), format_clock_minute(set, ctx.data.use_24h), canvas.u(13.0), 600, style.ink, TextAnchor::End, None);
            let label = if pos.next_is_sunset {
                format!("Sunset in {}", sun_countdown(pos.next_in_min))
            } else {
                format!("Sunrise in {}", sun_countdown(pos.next_in_min))
            };
            canvas.text_at(cx0, canvas.h - canvas.u(16.0), label, canvas.u(12.5), 540, style.dim, TextAnchor::Center, None);
        }
    }
}

fn paint_sun_times(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let pad = canvas.u(18.0);
    match sun_times(ctx) {
        None => {
            canvas.text_at(canvas.w * 0.5, canvas.h * 0.5, "Sun times unavailable", canvas.u(14.0), 560, style.dim, TextAnchor::Center, None);
        }
        Some((rise, set, tomorrow_rise)) => {
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            let rows = [
                ("wb_twilight", "Sunrise", rise, !pos.next_is_sunset && !pos.up),
                ("wb_twilight", "Sunset", set, pos.next_is_sunset),
            ];
            let mut y = canvas.u(26.0);
            for (icon, label, at, is_next) in rows {
                if is_next {
                    canvas.rect(pad - canvas.u(6.0), y - canvas.u(20.0), canvas.w - pad * 2.0 + canvas.u(12.0), canvas.u(40.0), canvas.u(14.0), with_alpha(style.accent, 0.14));
                }
                canvas.icon_centered(icon, pad + canvas.u(14.0), y, canvas.u(24.0), if is_next { style.accent } else { style.dim }, 1.0);
                canvas.text_at(pad + canvas.u(34.0), y, label, canvas.u(15.0), 600, style.ink, TextAnchor::Start, None);
                canvas.tabular_text_at(canvas.w - pad, y, format_clock_minute(at, ctx.data.use_24h), canvas.u(16.0), 640, if is_next { style.accent } else { style.ink }, TextAnchor::End, None);
                y += canvas.u(48.0);
            }
            // Wave between the rows (Lucid wave divider).
            let wave_y = y - canvas.u(18.0);
            let mut pts = Vec::new();
            for i in 0..=40 {
                let t = i as f32 / 40.0;
                pts.push((pad + t * (canvas.w - pad * 2.0), wave_y + (t * std::f32::consts::TAU).sin() * canvas.u(4.0)));
            }
            canvas.items.push(DrawItem::Polyline {
                points: pts,
                width: 1.5,
                color: with_alpha(style.accent, 0.5),
                closed: false,
                fill: None,
                fallback: None,
            });
        }
    }
}

fn paint_sun_compact(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    match sun_times(ctx) {
        None => {
            canvas.text_at(canvas.w * 0.5, canvas.h * 0.5, "Sun times unavailable", canvas.u(13.0), 560, style.dim, TextAnchor::Center, None);
        }
        Some((rise, set, tomorrow_rise)) => {
            let now_min = ctx.data.now.minutes_of_day() as u16;
            let pos = sun_position(now_min, rise, set, tomorrow_rise);
            canvas.icon_centered("wb_twilight", canvas.u(30.0), canvas.h * 0.5, canvas.u(26.0), style.accent, 1.0);
            let (what, at) = if pos.next_is_sunset {
                ("Sunset", set)
            } else {
                ("Sunrise", pos.next_at)
            };
            let _ = rise;
            let text = format!(
                "{} {} · in {}",
                what,
                format_clock_minute(at, ctx.data.use_24h),
                sun_countdown(pos.next_in_min)
            );
            canvas.text_at(
                canvas.u(54.0),
                canvas.h * 0.5,
                text,
                canvas.u(15.0),
                600,
                style.ink,
                TextAnchor::Start,
                Some(canvas.w - canvas.u(70.0)),
            );
        }
    }
}

pub fn paint_sun(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "times" => paint_sun_times(canvas, inst, style, ctx),
        "compact" => paint_sun_compact(canvas, inst, style, ctx),
        _ => paint_sun_arc(canvas, inst, style, ctx),
    }
}

