// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Thermal widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `ThermalWidget.qml`: a centred detail column with a
//! big tinted temperature head, equal-column stat rows over 4dp meters and
//! content-width chips; 250-degree gauges with the value inside for rings;
//! label-over-value tinted cells for compact.

use super::*;

fn fmt_temp(v: Option<f32>) -> String {
    v.map(|t| format!("{}°", t.round() as i64))
        .unwrap_or_else(|| "—".to_string())
}

/// Lucid `tempTint`: error at 85+, warning at 72+, else the accent.
fn temp_tint(ctx: &PaintContext<'_>, style: &Style, temp: Option<f32>) -> Rgba {
    match temp {
        Some(t) if t >= 85.0 => rgba(ctx.theme.error, 1.0),
        Some(t) if t >= 72.0 => rgba(
            lucid_warning(ctx.theme, lucid_tone_of(ctx.theme.surface) > 50.0),
            1.0,
        ),
        _ => style.accent,
    }
}

/// Lucid `rpmShort`: fan speeds as "3.1k" over 1000.
fn rpm_short(rpm: f32) -> String {
    if rpm >= 1000.0 {
        format!("{:.1}k", rpm / 1000.0)
    } else {
        format!("{}", rpm.round() as i64)
    }
}

/// Lucid `gpuShort`: strip the NVIDIA/GeForce prefix and soften the suffix.
fn gpu_short(name: &str) -> String {
    let mut out = name.trim().to_string();
    for prefix in ["NVIDIA GeForce ", "NVIDIA "] {
        if let Some(rest) = out.strip_prefix(prefix) {
            out = rest.to_string();
            break;
        }
    }
    out.replace(" Laptop GPU", " Laptop")
        .replace(" Laptop GPU", " Laptop")
}

struct Stat {
    label: String,
    value: String,
    level: f32,
    tint: Rgba,
}

fn paint_stat_row(canvas: &mut Canvas, style: &Style, x: f32, y: f32, w: f32, stats: &[Stat]) {
    if stats.is_empty() {
        return;
    }
    let col_w = w / stats.len() as f32;
    for (i, s) in stats.iter().enumerate() {
        let cx = x + col_w * i as f32;
        canvas.tracked_tabular_text_at(
            cx,
            y + line_height(canvas.u(9.0)) * 0.5,
            s.label.clone(),
            canvas.u(9.0),
            700,
            style.dim,
            TextAnchor::Start,
            Some((col_w - canvas.u(8.0)).max(1.0)),
            0.1,
        );
        let vy = y + line_height(canvas.u(9.0)) + canvas.u(3.0) + line_height(canvas.u(13.0)) * 0.5;
        canvas.text_at(
            cx,
            vy,
            s.value.clone(),
            canvas.u(13.0),
            700,
            style.ink,
            TextAnchor::Start,
            Some((col_w - canvas.u(8.0)).max(1.0)),
        );
        // Meter: 4dp track with a fill of the same height (Lucid Meter).
        let my = y
            + line_height(canvas.u(9.0))
            + canvas.u(3.0)
            + line_height(canvas.u(13.0))
            + canvas.u(3.0);
        let mw = (col_w - canvas.u(12.0)).max(1.0);
        let mh = canvas.u(4.0);
        canvas.rect(cx, my, mw, mh, mh * 0.5, track_color(style));
        let fw = (mw * s.level.clamp(0.0, 1.0)).max(if s.level > 0.0 { mh } else { 0.0 });
        if fw > 0.0 {
            canvas.rect(cx, my, fw.min(mw), mh, mh * 0.5, s.tint);
        }
    }
}

fn stat_row_height(canvas: &Canvas) -> f32 {
    line_height(canvas.u(9.0))
        + canvas.u(3.0)
        + line_height(canvas.u(13.0))
        + canvas.u(3.0)
        + canvas.u(4.0)
}

fn paint_chip(
    canvas: &mut Canvas,
    style: &Style,
    x: f32,
    y: f32,
    icon: &'static str,
    label: &str,
) -> f32 {
    let icon_d = canvas.u(15.0);
    let text_w = text_width(label, canvas.u(12.0), 700);
    let w = icon_d + canvas.u(6.0) + text_w + canvas.u(24.0);
    let h = canvas.u(30.0);
    canvas.rect(x, y, w, h, h * 0.5, with_alpha(style.ink, 0.07));
    let ix = x + canvas.u(12.0);
    canvas.icon_centered(icon, ix + icon_d * 0.5, y + h * 0.5, icon_d, style.ink, 1.0);
    canvas.text_at(
        ix + icon_d + canvas.u(6.0),
        y + h * 0.5,
        label.to_string(),
        canvas.u(12.0),
        700,
        style.ink,
        TextAnchor::Start,
        None,
    );
    w
}

fn paint_thermal_detail(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let th = &ctx.data.thermal;
    let pad = canvas.u(18.0);
    let content_w = canvas.w - pad * 2.0;

    let fan_tint = if style.tonal {
        style.secondary
    } else {
        style.dim
    };
    let mut gpu_stats: Vec<Stat> = Vec::new();
    if th.has_gpu() {
        if let Some(load) = th.gpu_load {
            gpu_stats.push(Stat {
                label: "LOAD".to_string(),
                value: format!("{}%", (load.clamp(0.0, 1.0) * 100.0).round() as i64),
                level: load,
                tint: style.accent,
            });
        }
        if th.vram_total_gb > 0.0 {
            gpu_stats.push(Stat {
                label: "MEMORY".to_string(),
                value: format!("{:.1} / {:.1} GB", th.vram_used_gb, th.vram_total_gb),
                level: if th.vram_total_gb > 0.0 {
                    th.vram_used_gb / th.vram_total_gb
                } else {
                    0.0
                },
                tint: style.secondary,
            });
        }
        if let Some(cpu) = th.cpu_temp_c {
            gpu_stats.push(Stat {
                label: "CPU".to_string(),
                value: fmt_temp(Some(cpu)),
                level: (cpu / 100.0).clamp(0.0, 1.0),
                tint: temp_tint(ctx, style, Some(cpu)),
            });
        }
    }
    let fan_stats: Vec<Stat> = if inst.opts.show_fans {
        th.fans
            .iter()
            .take(3)
            .map(|f| Stat {
                label: f.name.to_uppercase(),
                value: format!("{} rpm", f.rpm.round() as i64),
                level: f.level(),
                tint: fan_tint,
            })
            .collect()
    } else {
        Vec::new()
    };

    let show_controls = inst.opts.show_controls;
    let head_h = canvas.u(44.0);
    let row_h = stat_row_height(canvas);
    let chip_h = canvas.u(30.0);
    let spacing = canvas.u(13.0);
    let mut total = head_h;
    if !gpu_stats.is_empty() {
        total += spacing + row_h;
    }
    if !fan_stats.is_empty() {
        total += spacing + row_h;
    }
    if show_controls {
        total += spacing + chip_h;
    }
    let mut y = ((canvas.h - total) * 0.5).max(pad);

    // Header: big tinted temperature, GRAPHICS/PROCESSOR over the short
    // name, and the power draw at the right.
    let (head_temp, head_tint) = if th.has_gpu() {
        (
            fmt_temp(th.gpu_temp_c),
            temp_tint(ctx, style, th.gpu_temp_c),
        )
    } else {
        (
            fmt_temp(th.cpu_temp_c),
            temp_tint(ctx, style, th.cpu_temp_c),
        )
    };
    let temp_size = canvas.u(38.0);
    canvas.tabular_text_at(
        pad,
        y + head_h * 0.5,
        head_temp,
        temp_size,
        700,
        head_tint,
        TextAnchor::Start,
        None,
    );
    let temp_w = text_width(
        &fmt_temp(if th.has_gpu() {
            th.gpu_temp_c
        } else {
            th.cpu_temp_c
        }),
        temp_size,
        700,
    );
    let mid_x = pad + temp_w + canvas.u(12.0);
    let draw_w = if th.gpu_power_w.is_some() {
        text_width("DRAW", canvas.u(9.0), 700) + canvas.u(20.0)
    } else {
        0.0
    };
    let mid_right = if draw_w > 0.0 {
        canvas.w - pad - draw_w
    } else {
        canvas.w - pad
    };
    canvas.tracked_tabular_text_at(
        mid_x,
        y + head_h * 0.5 - canvas.u(8.0),
        if th.has_gpu() {
            "GRAPHICS"
        } else {
            "PROCESSOR"
        },
        canvas.u(10.0),
        700,
        style.accent,
        TextAnchor::Start,
        Some((mid_right - mid_x).max(1.0)),
        0.14,
    );
    canvas.text_at(
        mid_x,
        y + head_h * 0.5 + canvas.u(9.0),
        if th.has_gpu() {
            let short = gpu_short(&th.gpu_name);
            if short.is_empty() {
                "GPU".to_string()
            } else {
                short
            }
        } else {
            "Temperature".to_string()
        },
        canvas.u(13.0),
        520,
        style.ink,
        TextAnchor::Start,
        Some((mid_right - mid_x).max(1.0)),
    );
    if let Some(power) = th.gpu_power_w {
        let value = if power < 10.0 {
            format!("{power:.1} W")
        } else {
            format!("{power:.0} W")
        };
        canvas.tracked_tabular_text_at(
            canvas.w - pad,
            y + head_h * 0.5 - canvas.u(8.0),
            "DRAW",
            canvas.u(9.0),
            700,
            style.dim,
            TextAnchor::End,
            None,
            0.1,
        );
        canvas.tabular_text_at(
            canvas.w - pad,
            y + head_h * 0.5 + canvas.u(9.0),
            value,
            canvas.u(13.0),
            700,
            style.ink,
            TextAnchor::End,
            None,
        );
    }
    y += head_h;

    if !gpu_stats.is_empty() {
        y += spacing;
        paint_stat_row(canvas, style, pad, y, content_w, &gpu_stats);
        y += row_h;
    }
    if !fan_stats.is_empty() {
        y += spacing;
        paint_stat_row(canvas, style, pad, y, content_w, &fan_stats);
        y += row_h;
    }
    if show_controls {
        y += spacing;
        let mut cx = pad;
        let w1 = paint_chip(canvas, style, cx, y, "speed", "Performance");
        cx += w1 + canvas.u(8.0);
        paint_chip(canvas, style, cx, y, "gamepad", "Game Mode");
    }
}

fn paint_thermal_rings(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let th = &ctx.data.thermal;
    struct Gauge {
        short: &'static str,
        frac: f32,
        text: String,
        tint: Rgba,
    }
    let mut gauges: Vec<Gauge> = Vec::new();
    if th.has_gpu() {
        gauges.push(Gauge {
            short: "GPU",
            frac: th
                .gpu_temp_c
                .map(|t| (t / 100.0).clamp(0.0, 1.0))
                .unwrap_or(0.0),
            text: fmt_temp(th.gpu_temp_c),
            tint: temp_tint(ctx, style, th.gpu_temp_c),
        });
        gauges.push(Gauge {
            short: "LOAD",
            frac: th.gpu_load.unwrap_or(0.0).clamp(0.0, 1.0),
            text: th
                .gpu_load
                .map(|v| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as i64))
                .unwrap_or_else(|| "—".to_string()),
            tint: style.secondary,
        });
    }
    if let Some(cpu) = th.cpu_temp_c {
        gauges.push(Gauge {
            short: "CPU",
            frac: (cpu / 100.0).clamp(0.0, 1.0),
            text: fmt_temp(Some(cpu)),
            tint: temp_tint(ctx, style, Some(cpu)),
        });
    }
    if inst.opts.show_fans && !th.fans.is_empty() {
        gauges.push(Gauge {
            short: "FANS",
            frac: th.fan_level(),
            text: rpm_short(th.fan_rpm()),
            tint: if style.tonal {
                style.secondary
            } else {
                style.dim
            },
        });
    }
    let n = gauges.len().max(1) as f32;
    let row_w = canvas.w - canvas.u(20.0);
    let cell_w = row_w / n;
    let d = canvas.u(70.0).min(cell_w);
    let label_h = line_height(canvas.u(10.0));
    let total_h = d + canvas.u(8.0) + label_h;
    let top = ((canvas.h - total_h) * 0.5).max(0.0);
    for (i, g) in gauges.iter().enumerate() {
        let cx = canvas.u(10.0) + cell_w * i as f32 + cell_w * 0.5;
        let cy = top + d * 0.5;
        // Lucid Gauge: 250-degree sweep with the gap at the bottom
        // (startAngle -215 in Qt arc terms, i.e. 235deg clockwise from
        // twelve in our convention), 7dp stroke on a 70dp face.
        canvas.gauge_arc(
            cx,
            cy,
            d,
            canvas.u(7.0),
            g.frac,
            g.tint,
            with_alpha(style.ink, 0.12),
            235.0,
            250.0,
        );
        canvas.tabular_text_at(
            cx,
            cy - canvas.u(3.0),
            g.text.clone(),
            canvas.u(17.0),
            700,
            style.ink,
            TextAnchor::Center,
            Some(d),
        );
        canvas.tracked_tabular_text_at(
            cx,
            top + d + canvas.u(8.0) + label_h * 0.5,
            g.short,
            canvas.u(10.0),
            700,
            style.dim,
            TextAnchor::Center,
            None,
            0.12,
        );
    }
}

fn paint_thermal_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let th = &ctx.data.thermal;
    struct Cell {
        short: &'static str,
        text: String,
        tint: Rgba,
    }
    let mut cells: Vec<Cell> = Vec::new();
    if th.has_gpu() {
        cells.push(Cell {
            short: "GPU",
            text: fmt_temp(th.gpu_temp_c),
            tint: temp_tint(ctx, style, th.gpu_temp_c),
        });
    }
    if let Some(cpu) = th.cpu_temp_c {
        cells.push(Cell {
            short: "CPU",
            text: fmt_temp(Some(cpu)),
            tint: temp_tint(ctx, style, Some(cpu)),
        });
    }
    if inst.opts.show_fans && !th.fans.is_empty() {
        cells.push(Cell {
            short: "FANS",
            text: rpm_short(th.fan_rpm()),
            tint: if style.tonal {
                style.secondary
            } else {
                style.dim
            },
        });
    }
    if cells.is_empty() {
        cells.push(Cell {
            short: "GPU",
            text: "—".to_string(),
            tint: style.dim,
        });
    }
    let n = cells.len() as f32;
    let row_w = canvas.w - canvas.u(32.0);
    let cell_w = row_w / n;
    let label_lh = line_height(canvas.u(10.0));
    let value_lh = line_height(canvas.u(22.0));
    let total_h = label_lh + canvas.u(1.0) + value_lh;
    let top = ((canvas.h - total_h) * 0.5).max(0.0);
    for (i, cell) in cells.iter().enumerate() {
        let x = canvas.u(16.0) + cell_w * i as f32;
        canvas.tracked_tabular_text_at(
            x,
            top + label_lh * 0.5,
            cell.short,
            canvas.u(10.0),
            700,
            style.dim,
            TextAnchor::Start,
            Some(cell_w),
            0.12,
        );
        canvas.tabular_text_at(
            x,
            top + label_lh + canvas.u(1.0) + value_lh * 0.5,
            cell.text.clone(),
            canvas.u(22.0),
            700,
            cell.tint,
            TextAnchor::Start,
            Some(cell_w),
        );
    }
}

pub fn paint_thermal(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "rings" => paint_thermal_rings(canvas, inst, style, ctx),
        "compact" => paint_thermal_compact(canvas, inst, style, ctx),
        _ => paint_thermal_detail(canvas, inst, style, ctx),
    }
}
