// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Thermal widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Thermal
// ---------------------------------------------------------------------------

fn fmt_temp(v: Option<f32>) -> String {
    v.map(|t| format!("{}°", t.round() as i64)).unwrap_or_else(|| "—".to_string())
}

fn paint_thermal_detail(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let th = &ctx.data.thermal;
    let pad = canvas.u(18.0);
    let mut y = canvas.u(16.0);
    canvas.icon("thermostat", pad, y, canvas.u(20.0), style.accent, 1.0);
    canvas.text_at(
        pad + canvas.u(28.0),
        y + canvas.u(10.0),
        if th.gpu_name.is_empty() { "GPU".to_string() } else { th.gpu_name.clone() },
        canvas.u(15.0),
        620,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - canvas.u(28.0)),
    );
    y += canvas.u(34.0);
    let stat = |canvas: &mut Canvas, y: f32, key: &str, value: String| {
        canvas.text_at(pad, y, key, canvas.u(13.0), 520, style.dim, TextAnchor::Start, None);
        canvas.tabular_text_at(
            canvas.w - pad,
            y,
            value,
            canvas.u(14.0),
            620,
            style.ink,
            TextAnchor::End,
            None,
        );
    };
    if th.has_gpu() {
        stat(canvas, y, "Temperature", fmt_temp(th.gpu_temp_c));
        y += canvas.u(24.0);
        stat(
            canvas,
            y,
            "Load",
            th.gpu_load.map(|v| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as i64)).unwrap_or_else(|| "—".to_string()),
        );
        y += canvas.u(24.0);
        if th.vram_total_gb > 0.0 {
            stat(canvas, y, "VRAM", format!("{:.1} / {:.1} GB", th.vram_used_gb, th.vram_total_gb));
            y += canvas.u(22.0);
        }
        if let Some(power) = th.gpu_power_w {
            stat(canvas, y, "Power", format!("{power:.0} W"));
            y += canvas.u(24.0);
        }
    } else {
        stat(canvas, y, "GPU", "Not reporting".to_string());
        y += canvas.u(24.0);
    }
    stat(canvas, y, "CPU", fmt_temp(th.cpu_temp_c));
    y += canvas.u(24.0);
    if inst.opts.show_fans {
        for fan in th.fans.iter().take(3) {
            stat(canvas, y, &fan.name, format!("{} rpm", fan.rpm.round() as i64));
            y += canvas.u(24.0);
        }
    }
    let _ = y;
    if inst.opts.show_controls {
        let chip_h = canvas.u(30.0);
        let chip_y = canvas.h - pad - chip_h;
        let chip_w = (canvas.w - pad * 2.0 - canvas.u(10.0)) * 0.5;
        for (i, label) in ["Performance", "Game Mode"].iter().enumerate() {
            let x = pad + i as f32 * (chip_w + canvas.u(10.0));
            canvas.rect(x, chip_y, chip_w, chip_h, chip_h * 0.5, with_alpha(style.accent, if i == 0 { 0.22 } else { 0.10 }));
            canvas.text_at(
                x + chip_w * 0.5,
                chip_y + chip_h * 0.5,
                *label,
                canvas.u(12.0),
                560,
                if i == 0 { style.ink } else { style.dim },
                TextAnchor::Center,
                None,
            );
        }
    }
}

fn paint_thermal_rings(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let th = &ctx.data.thermal;
    let mut gauges: Vec<(&'static str, f32, String, Rgba)> = Vec::new();
    if th.has_gpu() {
        gauges.push((
            "thermostat",
            th.gpu_temp_c.map(|t| (t / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0),
            fmt_temp(th.gpu_temp_c),
            style.accent,
        ));
        gauges.push((
            "speed",
            th.gpu_load.unwrap_or(0.0).clamp(0.0, 1.0),
            th.gpu_load.map(|v| format!("{}%", (v * 100.0).round() as i64)).unwrap_or_else(|| "—".to_string()),
            style.secondary,
        ));
    }
    gauges.push((
        "memory",
        th.cpu_temp_c.map(|t| (t / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0),
        fmt_temp(th.cpu_temp_c),
        style.tertiary,
    ));
    if inst.opts.show_fans && !th.fans.is_empty() {
        gauges.push((
            "fan",
            th.fan_level(),
            format!("{} rpm", th.fan_rpm().round() as i64),
            style.accent,
        ));
    }
    let n = gauges.len().max(1) as f32;
    let cell_w = canvas.w / n;
    let d = cell_w.min(canvas.h - canvas.u(44.0)).min(canvas.u(84.0)).max(1.0);
    for (i, (icon, frac, value, hue)) in gauges.iter().enumerate() {
        if i >= 4 {
            break;
        }
        let cx = cell_w * i as f32 + cell_w * 0.5;
        let cy = canvas.u(18.0) + d * 0.5;
        canvas.circular_progress(cx, cy, d, canvas.u(9.0), *frac, *hue, track_color(style), false);
        canvas.icon_centered(icon, cx, cy, canvas.u(20.0), *hue, 1.0);
        canvas.tabular_text_at(cx, cy + d * 0.5 + canvas.u(16.0), value.clone(), canvas.u(13.0), 620, style.ink, TextAnchor::Center, None);
    }
}

fn paint_thermal_compact(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let th = &ctx.data.thermal;
    let mut cells: Vec<(&'static str, String)> = vec![
        ("GPU", fmt_temp(th.gpu_temp_c)),
        ("CPU", fmt_temp(th.cpu_temp_c)),
    ];
    if inst.opts.show_fans && !th.fans.is_empty() {
        cells.push(("Fan", format!("{} rpm", th.fan_rpm().round() as i64)));
    }
    let n = cells.len().max(1) as f32;
    let cell_w = canvas.w / n;
    for (i, (label, value)) in cells.iter().enumerate() {
        let cx = cell_w * i as f32 + cell_w * 0.5;
        canvas.tabular_text_at(cx, canvas.h * 0.42, value.clone(), canvas.u(20.0), 640, style.ink, TextAnchor::Center, None);
        canvas.text_at(cx, canvas.h * 0.72, *label, canvas.u(11.0), 560, style.dim, TextAnchor::Center, None);
    }
}

pub fn paint_thermal(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "rings" => paint_thermal_rings(canvas, inst, style, ctx),
        "compact" => paint_thermal_compact(canvas, inst, style, ctx),
        _ => paint_thermal_detail(canvas, inst, style, ctx),
    }
}

