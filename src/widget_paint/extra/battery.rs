// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Battery widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `BatteryWidget.qml`: centre-stacked ring with small
//! baseline percent, flush stadium bar with in-cell readout and nub,
//! detail head with icon box + wavy-while-charging bar + bottom stats,
//! and device rows with the computer first.

use super::*;

// ---------------------------------------------------------------------------
// Battery
// ---------------------------------------------------------------------------

fn battery_tint(
    batt: Option<&BatteryInfo>,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) -> Rgba {
    // Lucid `low`: warnLow on, not charging/held, level at most 20%.
    // Presence is not part of the test, so an absent battery tints error.
    let (frac, charging, held) = match batt {
        Some(b) => (
            b.fraction(),
            b.charging,
            b.state == BatteryState::PendingCharge,
        ),
        None => (0.0, false, false),
    };
    if inst.opts.warn_low && !charging && !held && frac <= 0.2 {
        error_color(ctx)
    } else {
        style.accent
    }
}

fn battery_is_low(batt: Option<&BatteryInfo>, inst: &WidgetInstance) -> bool {
    let (frac, charging, held) = match batt {
        Some(b) => (
            b.fraction(),
            b.charging,
            b.state == BatteryState::PendingCharge,
        ),
        None => (0.0, false, false),
    };
    inst.opts.warn_low && !charging && !held && frac <= 0.2
}

fn battery_state_text(batt: Option<&BatteryInfo>) -> String {
    match batt {
        Some(b) if b.present => b.state.label().to_string(),
        _ => "No battery".to_string(),
    }
}

fn paint_battery_ring(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let batt = ctx.data.battery.as_ref();
    let tint = battery_tint(batt, inst, style, ctx);
    let present = batt.is_some_and(|b| b.present);
    let charging = batt.is_some_and(|b| b.charging);
    let frac = batt.map_or(0.0, |b| b.fraction());
    let d = canvas.w.min(canvas.h) - canvas.u(20.0);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    // Lucid backdrop: circle at alpha .08 idle, cookie9 at .16 turning
    // over 16s while charging.
    if charging {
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
    } else {
        paint_shape(
            canvas,
            MaterialShape::Circle,
            cx,
            cy,
            (d - canvas.u(34.0)).max(1.0),
            0.0,
            with_alpha(tint, 0.08),
        );
    }
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(10.0),
        frac,
        tint,
        with_alpha(style.ink, 0.10),
        true,
    );
    // Centre column (spacing -4dp): icon, percent row, sub-label.
    let icon_name = if charging {
        "bolt"
    } else if battery_is_low(batt, inst) {
        "battery_alert"
    } else {
        "battery_full"
    };
    let icon_d = canvas.u(20.0);
    let pct_size = canvas.u(32.0);
    let pct_lh = line_height(pct_size);
    let small_size = canvas.u(14.0);
    let small_lh = line_height(small_size);
    let sub_size = canvas.u(11.0); // labelSmall
    let sub_lh = line_height(sub_size);
    let total_h = line_height(icon_d) - canvas.u(4.0) + pct_lh - canvas.u(4.0) + sub_lh;
    let mut y = cy - total_h * 0.5;
    canvas.icon_centered(
        icon_name,
        cx,
        y + line_height(icon_d) * 0.5,
        icon_d,
        tint,
        1.0,
    );
    y += line_height(icon_d) - canvas.u(4.0);
    let pct_text = if present {
        batt.map(|b| b.percent.to_string()).unwrap_or_default()
    } else {
        "—".to_string()
    };
    let pct_w = text_width(&pct_text, pct_size, 680);
    let sym_w = if present {
        text_width("%", small_size, 600)
    } else {
        0.0
    };
    let row_w = pct_w + sym_w;
    let pct_cy = y + pct_lh * 0.5;
    canvas.tabular_text_at(
        cx - row_w * 0.5,
        pct_cy,
        pct_text,
        pct_size,
        680,
        style.ink,
        TextAnchor::Start,
        None,
    );
    if present {
        // Baseline-aligned with the big figures.
        let sym_cy = pct_cy + (pct_lh - small_lh) * 0.5;
        canvas.text_at(
            cx - row_w * 0.5 + pct_w,
            sym_cy,
            "%",
            small_size,
            600,
            style.dim,
            TextAnchor::Start,
            None,
        );
    }
    y += pct_lh - canvas.u(4.0);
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
        y + sub_lh * 0.5,
        sub,
        sub_size,
        520,
        style.dim,
        TextAnchor::Center,
        Some(d),
    );
}

fn paint_battery_bar(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let batt = ctx.data.battery.as_ref();
    let tint = battery_tint(batt, inst, style, ctx);
    let low = battery_is_low(batt, inst);
    let charging = batt.is_some_and(|b| b.charging);
    let frac = batt.map_or(0.0, |b| b.fraction());
    let pad = canvas.u(18.0);
    let cell_h = canvas.u(46.0);
    let cell_w = (canvas.w - pad * 2.0 - canvas.u(8.0)).max(canvas.u(40.0));
    let x = pad;
    let y = pad;
    let radius = canvas.u(16.0);
    canvas.rect_radii(
        x,
        y,
        cell_w,
        cell_h,
        [radius; 4],
        with_alpha(style.ink, 0.10),
    );
    // Flush fill, at least a 32dp stub (Lucid).
    let fill_w = (cell_w * frac).max(canvas.u(32.0)).min(cell_w);
    canvas.rect_radii(x, y, fill_w, cell_h, [radius; 4], tint);
    // Terminal nub.
    let nub_color = if frac >= 0.999 {
        tint
    } else {
        with_alpha(style.ink, 0.10)
    };
    canvas.rect(
        x + cell_w + canvas.u(3.0),
        y + cell_h * 0.5 - canvas.u(9.0),
        canvas.u(5.0),
        canvas.u(18.0),
        canvas.u(2.5),
        nub_color,
    );
    // In-cell readout: bolt while charging + percent, colours flip on-fill.
    let on_fill = frac > 0.25;
    let read_x = x + canvas.u(14.0);
    let read_cy = y + cell_h * 0.5;
    let mut cur_x = read_x;
    if charging {
        let bolt_color = if on_fill { style.fg_accent } else { style.ink };
        canvas.icon_centered(
            "bolt",
            cur_x + canvas.u(10.0),
            read_cy,
            canvas.u(20.0),
            bolt_color,
            1.0,
        );
        cur_x += canvas.u(20.0) + canvas.u(6.0);
    }
    let read_color = if on_fill {
        if low {
            rgba(ctx.theme.on_error, 1.0)
        } else {
            style.fg_accent
        }
    } else {
        style.ink
    };
    let read_text = match batt {
        Some(b) if b.present => format!("{}%", b.percent),
        _ => "No battery".to_string(),
    };
    canvas.tabular_text_at(
        cur_x,
        read_cy,
        read_text,
        canvas.u(19.0),
        700,
        read_color,
        TextAnchor::Start,
        Some((x + cell_w - cur_x - canvas.u(8.0)).max(1.0)),
    );
    // Bottom row: state left in ink, time right in dim.
    let label_size = canvas.u(14.0);
    let label_lh = line_height(label_size);
    let by = canvas.h - pad - label_lh * 0.5;
    canvas.text_at(
        pad,
        by,
        battery_state_text(batt),
        label_size,
        560,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let time = batt
        .map(|b| b.time_text(inst.opts.show_time))
        .unwrap_or_default();
    if !time.is_empty() {
        canvas.text_at(
            canvas.w - pad,
            by,
            time,
            label_size,
            560,
            style.dim,
            TextAnchor::End,
            None,
        );
    }
}

fn paint_battery_detail(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let batt = ctx.data.battery.as_ref();
    let tint = battery_tint(batt, inst, style, ctx);
    let charging = batt.is_some_and(|b| b.charging);
    let frac = batt.map_or(0.0, |b| b.fraction());
    let pad = canvas.u(18.0);
    let content_w = canvas.w - pad * 2.0;
    // Head: 44dp tinted icon box + percent/state column.
    let box_d = canvas.u(44.0);
    let head_y = pad;
    canvas.rect(
        head_y,
        head_y,
        box_d,
        box_d,
        canvas.u(14.0),
        with_alpha(tint, 0.16),
    );
    let glyph = match batt {
        Some(b) => battery_level_glyph(b.fraction(), b.charging, b.state == BatteryState::Full),
        None => "battery_0_bar",
    };
    canvas.icon_centered(
        glyph,
        head_y + box_d * 0.5,
        head_y + box_d * 0.5,
        canvas.u(24.0),
        tint,
        1.0,
    );
    let col_x = head_y + box_d + canvas.u(12.0);
    let pct_size = canvas.u(26.0);
    let pct_lh = line_height(pct_size);
    let state_size = canvas.u(12.0);
    let state_lh = line_height(state_size);
    let pct_cy = head_y + box_d * 0.5 - (pct_lh - canvas.u(4.0) + state_lh) * 0.5 + pct_lh * 0.5;
    let pct_text = match batt {
        Some(b) if b.present => format!("{}%", b.percent),
        _ => "—".to_string(),
    };
    canvas.tabular_text_at(
        col_x,
        pct_cy,
        pct_text,
        pct_size,
        680,
        style.ink,
        TextAnchor::Start,
        None,
    );
    canvas.text_at(
        col_x,
        pct_cy + pct_lh * 0.5 - canvas.u(4.0) + state_lh * 0.5,
        battery_state_text(batt),
        state_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some((canvas.w - pad - col_x).max(1.0)),
    );
    // Charge bar under the head, wavy while charging.
    let bar_cy = head_y + box_d + canvas.u(14.0) + canvas.u(3.0);
    let phase = if charging {
        ctx.frame_seconds * std::f32::consts::TAU / 1.4
    } else {
        0.0
    };
    draw_linear_progress(
        canvas,
        pad,
        bar_cy,
        content_w,
        frac,
        canvas.u(6.0),
        if charging { canvas.u(3.0) } else { 0.0 },
        canvas.u(28.0),
        phase,
        with_alpha(style.ink, 0.10),
        tint,
    );
    // Stats anchored to the bottom: label over value per column.
    let stats: Vec<(String, String)> = match batt {
        Some(b) if b.present => b
            .stats(inst.opts.show_time)
            .into_iter()
            .map(|(l, v)| (l.to_string(), v))
            .collect(),
        _ => vec![("STATE".to_string(), "No battery".to_string())],
    };
    let label_size = canvas.u(11.0);
    let value_size = canvas.u(14.0);
    let label_lh = line_height(label_size);
    let value_lh = line_height(value_size);
    let stats_h = label_lh + value_lh;
    let stats_y = canvas.h - pad - stats_h;
    let col_w = content_w / stats.len().max(1) as f32;
    for (i, (label, value)) in stats.iter().enumerate() {
        let x = pad + col_w * i as f32;
        canvas.text_at(
            x,
            stats_y + label_lh * 0.5,
            label.clone(),
            label_size,
            560,
            style.faint,
            TextAnchor::Start,
            Some((col_w - canvas.u(8.0)).max(1.0)),
        );
        canvas.tabular_text_at(
            x,
            stats_y + label_lh + value_lh * 0.5,
            value.clone(),
            value_size,
            640,
            style.ink,
            TextAnchor::Start,
            Some((col_w - canvas.u(8.0)).max(1.0)),
        );
    }
}

fn paint_battery_devices(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let pad = canvas.u(14.0);
    let row_h = canvas.u(48.0);
    let gap = canvas.u(4.0);
    struct Row {
        name: String,
        glyph: &'static str,
        frac: f32,
        plugged: bool,
    }
    let mut rows: Vec<Row> = Vec::new();
    let batt = ctx.data.battery.as_ref();
    if let Some(b) = batt {
        if b.present {
            rows.push(Row {
                name: "This computer".to_string(),
                glyph: "laptop_chromebook",
                frac: b.fraction(),
                plugged: b.charging
                    || b.state == BatteryState::PendingCharge
                    || b.state == BatteryState::Full,
            });
        }
        for dev in b.devices.iter().take(3) {
            rows.push(Row {
                name: dev.name.clone(),
                glyph: dev.glyph,
                frac: dev.fraction,
                plugged: dev.plugged,
            });
        }
    }
    let wireless_empty = batt.is_none_or(|b| b.devices.is_empty());
    let n = rows.len();
    for (i, row) in rows.iter().enumerate() {
        let y = pad + i as f32 * (row_h + gap);
        let first = i == 0;
        let last = i + 1 == n && !wireless_empty;
        let radii = [
            if first { canvas.u(18.0) } else { canvas.u(6.0) },
            if first { canvas.u(18.0) } else { canvas.u(6.0) },
            if last { canvas.u(18.0) } else { canvas.u(6.0) },
            if last { canvas.u(18.0) } else { canvas.u(6.0) },
        ];
        canvas.rect_radii(
            pad,
            y,
            canvas.w - pad * 2.0,
            row_h,
            radii,
            with_alpha(style.ink, 0.07),
        );
        let hue = if row.frac <= 0.2 && !row.plugged {
            error_color(ctx)
        } else {
            style.accent
        };
        let ring_d = canvas.u(34.0);
        let rcx = pad + canvas.u(8.0) + ring_d * 0.5;
        let rcy = y + row_h * 0.5;
        canvas.circular_progress(
            rcx,
            rcy,
            ring_d,
            canvas.u(3.5),
            row.frac,
            hue,
            with_alpha(style.ink, 0.12),
            false,
        );
        canvas.icon_centered(row.glyph, rcx, rcy, canvas.u(17.0), style.ink, 1.0);
        let val_text = format!("{}%", (row.frac * 100.0).round() as i64);
        let val_w = text_width(&val_text, canvas.u(14.0), 660)
            + if row.plugged {
                canvas.u(15.0) + canvas.u(2.0)
            } else {
                0.0
            };
        let name_x = rcx + ring_d * 0.5 + canvas.u(12.0);
        canvas.text_at(
            name_x,
            rcy,
            row.name.clone(),
            canvas.u(14.0),
            520,
            style.ink,
            TextAnchor::Start,
            Some((canvas.w - pad - canvas.u(14.0) - val_w - name_x - canvas.u(8.0)).max(1.0)),
        );
        if row.plugged {
            let vx = canvas.w - pad - canvas.u(14.0) - text_width(&val_text, canvas.u(14.0), 660);
            canvas.icon_centered(
                "bolt",
                vx - canvas.u(2.0) - canvas.u(7.5),
                rcy,
                canvas.u(15.0),
                style.accent,
                1.0,
            );
        }
        canvas.tabular_text_at(
            canvas.w - pad - canvas.u(14.0),
            rcy,
            val_text,
            canvas.u(14.0),
            660,
            style.ink,
            TextAnchor::End,
            None,
        );
    }
    if wireless_empty {
        let hint = "Wireless devices show up here when they report a charge";
        let hint_y =
            pad + n as f32 * (row_h + gap) + canvas.u(6.0) + line_height(canvas.u(12.0)) * 0.5;
        for (li, line) in wrap_text(hint, canvas.u(12.0), 520, canvas.w - pad * 2.0)
            .iter()
            .enumerate()
        {
            canvas.text_at(
                canvas.w * 0.5,
                hint_y + li as f32 * line_height(canvas.u(12.0)),
                line.clone(),
                canvas.u(12.0),
                520,
                style.faint,
                TextAnchor::Center,
                None,
            );
        }
    }
    let _ = inst;
}

pub fn paint_battery(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "bar" => paint_battery_bar(canvas, inst, style, ctx),
        "detail" => paint_battery_detail(canvas, inst, style, ctx),
        "devices" => paint_battery_devices(canvas, inst, style, ctx),
        _ => paint_battery_ring(canvas, inst, style, ctx),
    }
}
