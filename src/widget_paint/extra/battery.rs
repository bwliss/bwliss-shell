// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Battery widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Battery
// ---------------------------------------------------------------------------

fn battery_tint(batt: &BatteryInfo, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) -> Rgba {
    if batt.is_low(inst.opts.warn_low) {
        error_color(ctx)
    } else {
        style.accent
    }
}

fn paint_battery_ring(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let batt = ctx.data.battery.as_ref();
    let tint = batt.map_or(style.accent, |b| battery_tint(b, inst, style, ctx));
    let present = batt.is_some_and(|b| b.present);
    let frac = batt.map_or(0.0, |b| b.fraction());
    let d = canvas.w.min(canvas.h) - canvas.u(20.0);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    if present && batt.is_some_and(|b| b.charging) {
        // Lucid: a cookie shape turning slowly behind the ring.
        let rotation = (ctx.frame_seconds * 360.0 / 16.0) % 360.0;
        paint_shape(
            canvas,
            MaterialShape::Cookie9Sided,
            cx,
            cy,
            (d - canvas.u(34.0)).max(1.0),
            rotation,
            with_alpha(tint, 0.16),
        );
    }
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(16.0),
        frac,
        tint,
        track_color(style),
        d >= canvas.u(72.0),
    );
    let centre = match batt {
        Some(b) if b.present => format!("{}%", b.percent),
        _ => "—".to_string(),
    };
    canvas.tabular_text_at(
        cx,
        cy - canvas.u(4.0),
        centre,
        canvas.u(36.0),
        660,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let sub = match batt {
        Some(b) if b.present => {
            let time = b.time_text(inst.opts.show_time);
            if !time.is_empty() && time != "estimating…" {
                time
            } else {
                b.state.label().to_string()
            }
        }
        _ => "No battery".to_string(),
    };
    canvas.text_at(
        cx,
        cy + canvas.u(30.0),
        sub,
        canvas.u(13.0),
        520,
        style.dim,
        TextAnchor::Center,
        Some(d),
    );
}

fn paint_battery_bar(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let batt = ctx.data.battery.as_ref();
    let tint = batt.map_or(style.accent, |b| battery_tint(b, inst, style, ctx));
    let frac = batt.map_or(0.0, |b| b.fraction());
    let pad = canvas.u(20.0);
    let cy = canvas.h * 0.46;
    let cell_h = canvas.u(44.0);
    let nub_w = canvas.u(8.0);
    let nub_h = cell_h * 0.42;
    let cell_w = (canvas.w - pad * 2.0 - nub_w - canvas.u(6.0)).max(canvas.u(40.0));
    let x = pad;
    let y = cy - cell_h * 0.5;
    let radius = canvas.u(12.0);
    canvas.rect_radii(
        x,
        y,
        cell_w,
        cell_h,
        [radius; 4],
        with_alpha(style.ink, 0.10),
    );
    if frac > 0.005 {
        canvas.rect_radii(
            x + canvas.u(4.0),
            y + canvas.u(4.0),
            ((cell_w - canvas.u(8.0)) * frac).max(canvas.u(6.0)),
            cell_h - canvas.u(8.0),
            [(radius - canvas.u(4.0)).max(1.0); 4],
            tint,
        );
    }
    canvas.rect(
        x + cell_w + canvas.u(3.0),
        cy - nub_h * 0.5,
        nub_w,
        nub_h,
        canvas.u(3.0),
        with_alpha(style.ink, 0.35),
    );
    match batt {
        Some(b) if b.present => {
            canvas.tabular_text_at(
                pad,
                cell_h + y + canvas.u(22.0),
                format!("{}%", b.percent),
                canvas.u(20.0),
                640,
                style.ink,
                TextAnchor::Start,
                None,
            );
            let time = b.time_text(inst.opts.show_time);
            let sub = if !time.is_empty() {
                time
            } else {
                b.state.label().to_string()
            };
            canvas.text_at(
                canvas.w - pad,
                cell_h + y + canvas.u(22.0),
                sub,
                canvas.u(13.0),
                520,
                style.dim,
                TextAnchor::End,
                Some(canvas.w * 0.5),
            );
        }
        _ => {
            canvas.text_at(
                pad,
                cell_h + y + canvas.u(22.0),
                "No battery",
                canvas.u(15.0),
                560,
                style.dim,
                TextAnchor::Start,
                None,
            );
        }
    }
}

fn paint_battery_detail(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let batt = ctx.data.battery.as_ref();
    let tint = batt.map_or(style.accent, |b| battery_tint(b, inst, style, ctx));
    let pad = canvas.u(20.0);
    match batt {
        Some(b) if b.present => {
            canvas.tabular_text_at(
                pad,
                canvas.u(44.0),
                format!("{}%", b.percent),
                canvas.u(40.0),
                680,
                style.ink,
                TextAnchor::Start,
                None,
            );
            canvas.icon_centered(
                battery_level_glyph(b.fraction(), b.charging, b.state == BatteryState::Full),
                pad + canvas.u(74.0),
                canvas.u(36.0),
                canvas.u(22.0),
                tint,
                1.0,
            );
            canvas.text_at(
                pad,
                canvas.u(72.0),
                b.state.label(),
                canvas.u(14.0),
                540,
                style.dim,
                TextAnchor::Start,
                None,
            );
            // Charge bar.
            let bar_y = canvas.u(88.0);
            let bar_w = canvas.w - pad * 2.0;
            let bar_h = canvas.u(12.0);
            canvas.rect(pad, bar_y, bar_w, bar_h, bar_h * 0.5, track_color(style));
            if b.fraction() > 0.005 {
                canvas.rect(
                    pad,
                    bar_y,
                    (bar_w * b.fraction()).max(bar_h),
                    bar_h,
                    bar_h * 0.5,
                    tint,
                );
            }
            // Stat columns.
            let stats = b.stats(inst.opts.show_time);
            let col_w = bar_w / stats.len().max(1) as f32;
            for (i, (label, value)) in stats.iter().enumerate() {
                let x = pad + i as f32 * col_w;
                canvas.text_at(
                    x,
                    canvas.u(124.0),
                    *label,
                    canvas.u(10.0),
                    600,
                    style.faint,
                    TextAnchor::Start,
                    None,
                );
                canvas.tabular_text_at(
                    x,
                    canvas.u(144.0),
                    value.clone(),
                    canvas.u(15.0),
                    620,
                    style.ink,
                    TextAnchor::Start,
                    Some(col_w - canvas.u(8.0)),
                );
            }
        }
        _ => {
            canvas.icon_centered("battery_0_bar", canvas.w * 0.5, canvas.h * 0.4, canvas.u(34.0), style.dim, 1.0);
            canvas.text_at(
                canvas.w * 0.5,
                canvas.h * 0.62,
                "No battery",
                canvas.u(15.0),
                560,
                style.dim,
                TextAnchor::Center,
                None,
            );
        }
    }
}

fn paint_battery_devices(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let pad = canvas.u(14.0);
    let row_h = canvas.u(48.0);
    let gap = canvas.u(6.0);
    let mut rows: Vec<(String, &'static str, f32, bool)> = Vec::new();
    match ctx.data.battery.as_ref() {
        Some(b) if b.present => rows.push((
            "This computer".to_string(),
            battery_level_glyph(b.fraction(), b.charging, b.state == BatteryState::Full),
            b.fraction(),
            b.charging,
        )),
        _ => rows.push(("No battery".to_string(), "battery_0_bar", 0.0, false)),
    }
    if let Some(b) = ctx.data.battery.as_ref() {
        for dev in &b.devices {
            rows.push((dev.name.clone(), dev.glyph, dev.fraction, dev.plugged));
        }
    }
    let n = rows.len();
    for (i, (name, glyph, frac, plugged)) in rows.iter().enumerate() {
        let y = pad + i as f32 * (row_h + gap);
        let first = i == 0;
        let last = i + 1 == n;
        let radii = [
            if first { canvas.u(18.0) } else { canvas.u(6.0) },
            if first { canvas.u(18.0) } else { canvas.u(6.0) },
            if last { canvas.u(18.0) } else { canvas.u(6.0) },
            if last { canvas.u(18.0) } else { canvas.u(6.0) },
        ];
        canvas.rect_radii(pad, y, canvas.w - pad * 2.0, row_h, radii, with_alpha(style.ink, 0.07));
        let hue = if *frac <= 0.2 && !*plugged {
            error_color(ctx)
        } else {
            style.accent
        };
        let ring_d = canvas.u(34.0);
        let rcx = pad + canvas.u(8.0) + ring_d * 0.5;
        let rcy = y + row_h * 0.5;
        canvas.circular_progress(rcx, rcy, ring_d, canvas.u(3.5), *frac, hue, with_alpha(style.ink, 0.16), false);
        canvas.icon_centered(glyph, rcx, rcy, canvas.u(17.0), style.ink, 1.0);
        canvas.text_at(
            rcx + ring_d * 0.5 + canvas.u(10.0),
            rcy,
            name.clone(),
            canvas.u(14.0),
            520,
            style.ink,
            TextAnchor::Start,
            Some((canvas.w - pad * 2.0 - canvas.u(90.0)).max(1.0)),
        );
        let val_x = canvas.w - pad - canvas.u(14.0);
        canvas.tabular_text_at(
            val_x,
            rcy,
            format!("{}%", (frac * 100.0).round() as i64),
            canvas.u(14.0),
            660,
            style.ink,
            TextAnchor::End,
            None,
        );
        if *plugged {
            canvas.icon_centered("bolt", val_x - canvas.u(34.0), rcy, canvas.u(15.0), style.accent, 1.0);
        }
    }
    let _ = inst;
}

pub fn paint_battery(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "bar" => paint_battery_bar(canvas, inst, style, ctx),
        "detail" => paint_battery_detail(canvas, inst, style, ctx),
        "devices" => paint_battery_devices(canvas, inst, style, ctx),
        _ => paint_battery_ring(canvas, inst, style, ctx),
    }
}

