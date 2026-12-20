// SPDX-License-Identifier: LicenseRef-Unknown
//! System widget painting.
//!
//! Transcribed from Lucid `lucidwidgets/SystemWidget.qml`: tiles as
//! before, plus meters (bars), rings, graph (cpu spark + chips),
//! network (down/up sparks) and the compact ring strip. Metric values
//! are tabular LText in Lucid; details/shorts/labels are not.

use super::*;
use crate::widgets::format_rate;

// ---------------------------------------------------------------------------
// System
// ---------------------------------------------------------------------------

pub struct Metric {
    pub key: &'static str,
    pub label: &'static str,
    pub short: &'static str,
    pub icon: &'static str,
    pub value: f32,
    pub text: String,
    pub detail: String,
}

pub fn system_metrics(inst: &WidgetInstance, info: &SystemInfo) -> Vec<Metric> {
    let opts = &inst.opts;
    let mut out = Vec::new();
    if opts.show_cpu {
        let value = clamp01(info.cpu);
        let detail = match info.cpu_mhz {
            Some(mhz) if mhz > 0.0 && mhz.is_finite() => format!("{:.1} GHz", mhz / 1000.0),
            _ => String::new(),
        };
        out.push(Metric {
            key: "cpu",
            label: "Processor",
            short: "CPU",
            icon: "memory",
            value,
            text: format!("{}%", (value * 100.0).round() as i32),
            detail,
        });
    }
    if opts.show_ram {
        let value = clamp01(info.ram);
        let detail = if info.ram_total_gb > 0.0 {
            format!(
                "{:.1} of {} GB",
                info.ram_used_gb,
                info.ram_total_gb.round() as i64
            )
        } else {
            String::new()
        };
        out.push(Metric {
            key: "ram",
            label: "Memory",
            short: "RAM",
            icon: "memory_alt",
            value,
            text: format!("{}%", (value * 100.0).round() as i32),
            detail,
        });
    }
    if opts.show_disk {
        let value = clamp01(info.disk);
        let detail = if info.disk_total_gb > 0.0 {
            format!("{} GB free", info.disk_free_gb.round() as i64)
        } else {
            String::new()
        };
        out.push(Metric {
            key: "disk",
            label: "Disk",
            short: "Disk",
            icon: "hard_drive",
            value,
            text: format!("{}%", (value * 100.0).round() as i32),
            detail,
        });
    }
    if opts.show_temp {
        if let Some(temp) = info
            .temp_c
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            let value = clamp01(temp / 100.0);
            out.push(Metric {
                key: "temp",
                label: "Temperature",
                short: "Temp",
                icon: "thermostat",
                value,
                text: format!("{}°", temp.round() as i32),
                detail: if temp > 80.0 {
                    "Running hot".to_string()
                } else {
                    "CPU package".to_string()
                },
            });
        }
    }
    if opts.show_gpu {
        if let Some(gpu) = info.gpu.filter(|value| value.is_finite() && *value >= 0.0) {
            let value = clamp01(gpu);
            out.push(Metric {
                key: "gpu",
                label: "Graphics",
                short: "GPU",
                icon: "developer_board",
                value,
                text: format!("{}%", (value * 100.0).round() as i32),
                detail: match info.gpu_temp_c {
                    Some(t) if t.is_finite() && t >= 0.0 => format!("{}°", t.round() as i32),
                    _ => String::new(),
                },
            });
        }
    }
    out
}

pub fn metric_tint(key: &str, value: f32, style: &Style, theme: &ThemePalette) -> Rgba {
    let critical = value > 0.9 || (key == "temp" && value > 0.85);
    if critical {
        return rgba(theme.error, 1.0);
    }
    if key == "temp" && value > 0.7 {
        // Lucid `Theme.warning` (statusHue 45), not the tertiary family.
        return rgba(lucid_warning(theme, lucid_tone_of(theme.surface) > 50.0), 1.0);
    }
    match key {
        "ram" | "gpu" => {
            if style.tonal {
                style.accent
            } else {
                // `Theme.secondary`: hue-walked off the primary, not the
                // raw matugen secondary role.
                style.secondary
            }
        }
        "disk" | "temp" => {
            if style.tonal {
                style.accent
            } else {
                style.tertiary
            }
        }
        _ => style.accent,
    }
}

fn hover_state(ctx: &PaintContext<'_>, inst: &WidgetInstance) -> (Option<WidgetAction>, f32) {
    let here = ctx.hovered_uid == Some(inst.uid.as_str());
    (
        if here { ctx.hovered_action } else { None },
        if here { clamp01(ctx.hover_progress) } else { 0.0 },
    )
}

fn metric_target(canvas: &mut Canvas, key: &str, x: f32, y: f32, w: f32, h: f32) {
    if let Some(metric) = SystemMetric::from_key(key) {
        canvas.widget_target(WidgetAction::SystemMetric(metric), x, y, w, h);
    }
}

/// Lucid `Spark`: polyline over `samples` (0..=1 or auto-scaled to the
/// peak), optionally filled to the baseline. Returns the peak used
/// (auto-scale: max * 1.15, or 1 when empty/flat), for the network
/// up-line that shares the down-line's scale.
#[allow(clippy::too_many_arguments)]
pub fn paint_spark(
    canvas: &mut Canvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    samples: &[f32],
    auto_scale: bool,
    line_color: Rgba,
    line_width: f32,
    filled: bool,
) -> f32 {
    let peak = if auto_scale {
        let m = samples.iter().copied().fold(0.0f32, f32::max);
        if m > 0.0 { m * 1.15 } else { 1.0 }
    } else {
        1.0
    };
    if samples.len() < 2 || w <= 0.0 || h <= 0.0 {
        return peak;
    }
    let half = line_width * 0.5;
    let points: Vec<(f32, f32)> = samples
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let px = x + half + (w - line_width) * (i as f32 / (samples.len() - 1) as f32);
            let norm = (v.max(0.0) / peak).clamp(0.0, 1.0);
            let py = y + h - half - norm * (h - line_width).max(0.0);
            (px, py)
        })
        .collect();
    if filled {
        let mut area = points.clone();
        area.push((x + w, y + h + 2.0));
        area.push((x, y + h + 2.0));
        // Spark.qml fills with a vertical gradient fading to clear at
        // the top; DrawItem has no gradient, so a flat wash stands in.
        canvas.polygon(area, with_alpha(line_color, 0.18), None);
    }
    canvas.items.push(DrawItem::Polyline {
        points,
        width: line_width,
        color: line_color,
        closed: false,
        fill: None,
        fallback: None,
    });
    peak
}

pub fn paint_system(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "bars" => return paint_system_bars(canvas, inst, style, ctx),
        "rings" => return paint_system_rings(canvas, inst, style, ctx),
        "graph" => return paint_system_graph(canvas, inst, style, ctx),
        "compact" => return paint_system_compact(canvas, inst, style, ctx),
        "network" => return paint_system_network(canvas, inst, style, ctx),
        _ => {}
    }
    let metrics = system_metrics(inst, &ctx.data.system);
    if metrics.is_empty() {
        return;
    }
    let (hover_action, hover) = hover_state(ctx, inst);
    let margin = canvas.u(10.0);
    let gap = canvas.u(6.0);
    let content_w = (canvas.w - margin * 2.0).max(1.0);
    let content_h = (canvas.h - margin * 2.0).max(1.0);
    let count = metrics.len();
    let cols = if count > 2 { 2 } else { count };
    let rows = count.div_ceil(cols);
    let tile_h = ((content_h - gap * (rows.saturating_sub(1)) as f32) / rows as f32).max(1.0);
    let base_w = ((content_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(1.0);
    let radius = canvas.u(18.0);
    let icon_size = canvas.u(20.0);
    let value_size = canvas.u(22.0);
    let label_size = canvas.u(12.0);
    let value_lh = line_height(value_size);
    let label_lh = line_height(label_size);
    for (index, metric) in metrics.iter().enumerate() {
        let col = index % cols;
        let row = index / cols;
        let spans = cols == 2 && index + 1 == count && count % 2 == 1;
        let width = if spans { content_w } else { base_w };
        let x = margin + col as f32 * (base_w + gap);
        let y = margin + row as f32 * (tile_h + gap);
        let tint = metric_tint(metric.key, metric.value, style, ctx.theme);
        metric_target(canvas, metric.key, x, y, width, tile_h);
        canvas.rect(x, y, width, tile_h, radius, with_alpha(tint, 0.14));
        if let Some(system_metric) = SystemMetric::from_key(metric.key) {
            let action = WidgetAction::SystemMetric(system_metric);
            if hover_action == Some(action) && hover > 0.01 {
                canvas.rect(x, y, width, tile_h, radius, with_alpha(tint, 0.10 * hover));
            }
        }
        if metric.value > 0.0 {
            canvas.items.push(DrawItem::TileFill {
                bounds: WidgetBounds { x, y, w: width, h: tile_h },
                radius,
                fraction: metric.value,
                fill: with_alpha(tint, 0.22),
            });
        }
        canvas.icon(
            metric.icon,
            x + canvas.u(14.0),
            y + canvas.u(12.0),
            icon_size,
            tint,
            1.0,
        );
        // The column is bottom-anchored with negative spacing (-3dp).
        let label_bottom = y + tile_h - canvas.u(10.0);
        let label_center = label_bottom - label_lh * 0.5;
        let spacing = -canvas.u(3.0);
        let value_center = label_bottom - label_lh - spacing - value_lh * 0.5;
        let text_x = x + canvas.u(14.0);
        let max_w = (width - canvas.u(28.0)).max(1.0);
        let label_center = label_center.max(y + canvas.u(34.0) + label_lh * 0.5);
        let value_center = value_center
            .max(y + canvas.u(34.0) + value_lh * 0.5)
            .min(label_center - label_lh * 0.5 - spacing - value_lh * 0.5);
        // Lucid tiles value: headlineSmall, weight 680, tabular.
        canvas.tabular_text_at(
            text_x,
            value_center,
            metric.text.clone(),
            value_size,
            680,
            style.ink,
            TextAnchor::Start,
            Some(max_w),
        );
        canvas.text_at(
            text_x,
            label_center,
            metric.label,
            label_size,
            560,
            style.dim,
            TextAnchor::Start,
            Some(max_w),
        );
    }
}

/// Lucid meters ("bars"): a labelled row per reading over a thick bar.
pub fn paint_system_bars(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let metrics = system_metrics(inst, &ctx.data.system);
    if metrics.is_empty() {
        return;
    }
    let margin = canvas.u(18.0);
    let content_w = (canvas.w - margin * 2.0).max(1.0);
    let header_h = canvas.u(20.0);
    let bar_h = canvas.u(8.0);
    let meter_h = header_h + canvas.u(6.0) + bar_h;
    let mut y = margin;
    for metric in &metrics {
        let tint = metric_tint(metric.key, metric.value, style, ctx.theme);
        metric_target(canvas, metric.key, margin, y, content_w, meter_h);
        let header_cy = y + header_h * 0.5;
        canvas.icon(
            metric.icon,
            margin,
            header_cy - canvas.u(18.0) * 0.5,
            canvas.u(18.0),
            tint,
            1.0,
        );
        let label_x = margin + canvas.u(18.0) + canvas.u(8.0);
        canvas.text_at(
            label_x,
            header_cy,
            metric.label,
            canvas.u(13.0),
            560,
            style.ink,
            TextAnchor::Start,
            None,
        );
        // Value at the right edge first; detail sits 8dp left of it.
        let value_size = canvas.u(13.0);
        let value_w = text_width(&metric.text, value_size, 680);
        let value_x = margin + content_w;
        if !metric.detail.is_empty() {
            canvas.text_at(
                value_x - value_w - canvas.u(8.0),
                header_cy,
                metric.detail.clone(),
                canvas.u(12.0),
                560,
                style.faint,
                TextAnchor::End,
                None,
            );
        }
        canvas.tabular_text_at(
            value_x,
            header_cy,
            metric.text.clone(),
            value_size,
            680,
            style.ink,
            TextAnchor::End,
            None,
        );
        draw_linear_progress(
            canvas,
            margin,
            y + header_h + canvas.u(6.0) + bar_h * 0.5,
            content_w,
            metric.value,
            bar_h,
            0.0,
            canvas.u(18.0).max(1.0),
            0.0,
            with_alpha(style.ink, 0.1),
            tint,
        );
        y += meter_h + canvas.u(12.0);
    }
}

/// Lucid rings: one thick ring per reading, icon inside, number under.
pub fn paint_system_rings(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let metrics = system_metrics(inst, &ctx.data.system);
    if metrics.is_empty() {
        return;
    }
    let count = metrics.len() as f32;
    let d = canvas
        .u(84.0)
        .min(((canvas.w - canvas.u(28.0)) / count.max(1.0) - canvas.u(10.0)).max(1.0));
    let cell_w = d + canvas.u(10.0);
    let cell_h = d + canvas.u(42.0);
    let total_w = cell_w * count;
    let left = (canvas.w - total_w) * 0.5;
    let top = (canvas.h - cell_h) * 0.5;
    let value_size = canvas.u(14.0);
    let short_size = canvas.u(11.0);
    let value_lh = line_height(value_size);
    let short_lh = line_height(short_size);
    for (index, metric) in metrics.iter().enumerate() {
        let tint = metric_tint(metric.key, metric.value, style, ctx.theme);
        let x = left + index as f32 * cell_w;
        metric_target(canvas, metric.key, x, top, cell_w, cell_h);
        let cx = x + cell_w * 0.5;
        let ring_cy = top + d * 0.5;
        canvas.circular_progress(
            cx,
            ring_cy,
            d,
            canvas.u(8.0),
            metric.value,
            tint,
            with_alpha(style.ink, 0.1),
            true,
        );
        canvas.icon_centered(metric.icon, cx, ring_cy, (d * 0.34).round(), tint, 1.0);
        let value_cy = top + d + canvas.u(6.0) + value_lh * 0.5;
        canvas.tabular_text_at(
            cx,
            value_cy,
            metric.text.clone(),
            value_size,
            680,
            style.ink,
            TextAnchor::Center,
            None,
        );
        let short_cy = value_cy + value_lh * 0.5 - canvas.u(2.0) + short_lh * 0.5;
        canvas.text_at(
            cx,
            short_cy,
            metric.short,
            short_size,
            560,
            style.dim,
            TextAnchor::Center,
            None,
        );
    }
}

/// Lucid graph: processor head + load, cpu spark, chips for the rest.
pub fn paint_system_graph(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let metrics = system_metrics(inst, &ctx.data.system);
    if metrics.is_empty() {
        return;
    }
    let info = &ctx.data.system;
    let margin = canvas.u(18.0);
    let content_w = (canvas.w - margin * 2.0).max(1.0);
    let cpu_value = clamp01(info.cpu);
    let cpu_tint = metric_tint("cpu", cpu_value, style, ctx.theme);

    let label_size = canvas.u(13.0);
    let label_lh = line_height(label_size);
    let value_size = canvas.u(32.0);
    let value_lh = line_height(value_size);
    let head_h = label_lh - canvas.u(4.0) + value_lh;
    canvas.text_at(
        margin,
        margin + label_lh * 0.5,
        "Processor",
        label_size,
        560,
        style.dim,
        TextAnchor::Start,
        None,
    );
    canvas.tabular_text_at(
        margin,
        margin + label_lh - canvas.u(4.0) + value_lh * 0.5,
        format!("{}%", (cpu_value * 100.0).round() as i64),
        value_size,
        640,
        style.ink,
        TextAnchor::Start,
        None,
    );
    canvas.text_at(
        margin + content_w,
        margin + line_height(canvas.u(12.0)) * 0.5,
        format!("load {:.1}", info.load1),
        canvas.u(12.0),
        560,
        style.faint,
        TextAnchor::End,
        None,
    );
    metric_target(canvas, "cpu", margin, margin, content_w, head_h);

    // Chips along the bottom for every non-cpu metric.
    let chip_h = canvas.u(28.0);
    let chip_y = canvas.h - margin - chip_h;
    let spark_top = margin + head_h + canvas.u(4.0);
    let spark_bottom = chip_y - canvas.u(10.0);
    paint_spark(
        canvas,
        margin,
        spark_top,
        content_w,
        (spark_bottom - spark_top).max(1.0),
        &info.cpu_history,
        false,
        cpu_tint,
        2.5,
        true,
    );

    let mut chip_x = margin;
    let text_size = canvas.u(12.0);
    for metric in metrics.iter().filter(|m| m.key != "cpu") {
        let tint = metric_tint(metric.key, metric.value, style, ctx.theme);
        let text_w = text_width(&metric.text, text_size, 640);
        let chip_w = canvas.u(15.0) + canvas.u(6.0) + text_w + canvas.u(20.0);
        metric_target(canvas, metric.key, chip_x, chip_y, chip_w, chip_h);
        canvas.rect(chip_x, chip_y, chip_w, chip_h, chip_h * 0.5, with_alpha(style.ink, 0.08));
        let row_w = canvas.u(15.0) + canvas.u(6.0) + text_w;
        let row_x = chip_x + (chip_w - row_w) * 0.5;
        canvas.icon(
            metric.icon,
            row_x,
            chip_y + chip_h * 0.5 - canvas.u(15.0) * 0.5,
            canvas.u(15.0),
            tint,
            1.0,
        );
        canvas.tabular_text_at(
            row_x + canvas.u(15.0) + canvas.u(6.0),
            chip_y + chip_h * 0.5,
            metric.text.clone(),
            text_size,
            640,
            style.ink,
            TextAnchor::Start,
            None,
        );
        chip_x += chip_w + canvas.u(6.0);
    }
}

/// Lucid compact: first three readings as ring + value/short cells.
pub fn paint_system_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let metrics = system_metrics(inst, &ctx.data.system);
    if metrics.is_empty() {
        return;
    }
    let ring = canvas.u(34.0);
    let value_size = canvas.u(14.0);
    let short_size = canvas.u(11.0);
    let value_lh = line_height(value_size);
    let short_lh = line_height(short_size);
    let col_h = value_lh - canvas.u(3.0) + short_lh;
    let cell_h = ring.max(col_h);
    let cells: Vec<(&Metric, f32)> = metrics
        .iter()
        .take(3)
        .map(|m| {
            let text_w = text_width(&m.text, value_size, 680).max(text_width(m.short, short_size, 560));
            (m, ring + canvas.u(8.0) + text_w)
        })
        .collect();
    let gap = canvas.u(16.0);
    let total_w: f32 =
        cells.iter().map(|(_, w)| *w).sum::<f32>() + gap * (cells.len().saturating_sub(1) as f32);
    let mut x = (canvas.w - total_w) * 0.5;
    let top = (canvas.h - cell_h) * 0.5;
    for (metric, cell_w) in cells {
        let tint = metric_tint(metric.key, metric.value, style, ctx.theme);
        metric_target(canvas, metric.key, x, top, cell_w, cell_h);
        let ring_cx = x + ring * 0.5;
        let ring_cy = top + cell_h * 0.5;
        canvas.circular_progress(
            ring_cx,
            ring_cy,
            ring,
            canvas.u(4.0),
            metric.value,
            tint,
            with_alpha(style.ink, 0.1),
            true,
        );
        canvas.icon_centered(metric.icon, ring_cx, ring_cy, canvas.u(15.0), tint, 1.0);
        let col_x = x + ring + canvas.u(8.0);
        let col_top = top + (cell_h - col_h) * 0.5;
        canvas.tabular_text_at(
            col_x,
            col_top + value_lh * 0.5,
            metric.text.clone(),
            value_size,
            680,
            style.ink,
            TextAnchor::Start,
            None,
        );
        canvas.text_at(
            col_x,
            col_top + value_lh - canvas.u(3.0) + short_lh * 0.5,
            metric.short,
            short_size,
            560,
            style.dim,
            TextAnchor::Start,
            None,
        );
        x += cell_w + gap;
    }
}

/// Lucid network: down/up rate cells over two shared-scale sparks.
pub fn paint_system_network(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let info = &ctx.data.system;
    let margin = canvas.u(18.0);
    let content_w = (canvas.w - margin * 2.0).max(1.0);
    let up_color = if style.tonal { style.dim } else { style.tertiary };
    let cells = [
        ("arrow_downward", "Down", info.net_down_bps, style.accent),
        ("arrow_upward", "Up", info.net_up_bps, up_color),
    ];
    let circle = canvas.u(30.0);
    let rate_size = canvas.u(16.0);
    let label_size = canvas.u(11.0);
    let rate_lh = line_height(rate_size);
    let label_lh = line_height(label_size);
    let head_h = circle.max(rate_lh - canvas.u(3.0) + label_lh);
    let mut x = margin;
    for (icon, label, bps, color) in cells {
        let rate = format_rate(bps);
        let rate_w = text_width(&rate, rate_size, 660);
        let cell_w = circle + canvas.u(8.0) + rate_w.max(text_width(label, label_size, 560));
        metric_target(canvas, "cpu", x, margin, cell_w, head_h);
        canvas.circle(x + circle * 0.5, margin + head_h * 0.5, circle * 0.5, with_alpha(color, 0.16));
        canvas.icon_centered(icon, x + circle * 0.5, margin + head_h * 0.5, canvas.u(18.0), color, 1.0);
        let col_x = x + circle + canvas.u(8.0);
        let col_top = margin + (head_h - (rate_lh - canvas.u(3.0) + label_lh)) * 0.5;
        canvas.tabular_text_at(
            col_x,
            col_top + rate_lh * 0.5,
            rate,
            rate_size,
            660,
            style.ink,
            TextAnchor::Start,
            None,
        );
        canvas.text_at(
            col_x,
            col_top + rate_lh - canvas.u(3.0) + label_lh * 0.5,
            label,
            label_size,
            560,
            style.dim,
            TextAnchor::Start,
            None,
        );
        x += cell_w + canvas.u(18.0);
    }
    let spark_top = margin + head_h + canvas.u(10.0);
    let spark_h = (canvas.h - margin - spark_top).max(1.0);
    let peak = paint_spark(
        canvas,
        margin,
        spark_top,
        content_w,
        spark_h,
        &info.down_history,
        true,
        style.accent,
        2.5,
        true,
    );
    let up_samples: Vec<f32> = info
        .up_history
        .iter()
        .map(|v| v / peak.max(1.0))
        .collect();
    paint_spark(
        canvas,
        margin,
        spark_top,
        content_w,
        spark_h,
        &up_samples,
        false,
        up_color,
        canvas.u(2.0),
        false,
    );
    let _ = inst;
}
