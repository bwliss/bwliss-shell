// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Toggles widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `TogglesWidget.qml`: shapes morph circle→lit shape
//! as they come on (static end-states here; the morph/spin-in needs
//! toggle animation state), row buttons morph circle→square, and tiles
//! are solid accent pills while on. Hover swell uses hover_progress.

use super::*;

// ---------------------------------------------------------------------------
// Toggles
// ---------------------------------------------------------------------------

fn default_toggle_info(key: &str) -> ToggleInfo {
    let (icon, state) = match key {
        "wifi" => ("wifi_off", "Off"),
        "bluetooth" => ("bluetooth_disabled", "Off"),
        "dnd" => ("do_not_disturb_on", "Off"),
        "awake" => ("coffee", "Off"),
        "dark" => ("light_mode", "Off"),
        "nightlight" => ("nightlight", "Off"),
        "sound" => ("volume_off", "Muted"),
        "mic" => ("mic_off", "Muted"),
        _ => ("toggle_on", "Off"),
    };
    ToggleInfo {
        key: match key {
            "wifi" => "wifi",
            "bluetooth" => "bluetooth",
            "dnd" => "dnd",
            "awake" => "awake",
            "dark" => "dark",
            "nightlight" => "nightlight",
            "sound" => "sound",
            "mic" => "mic",
            _ => "wifi",
        },
        icon,
        label: toggle_label(key),
        on: false,
        state: state.to_string(),
    }
}

fn resolved_toggles(inst: &WidgetInstance, ctx: &PaintContext<'_>) -> Vec<ToggleInfo> {
    let keys = toggle_set_keys(&inst.opts.toggle_set);
    keys.iter()
        .map(|k| {
            ctx.data
                .toggles
                .iter()
                .find(|t| t.key == *k)
                .cloned()
                .unwrap_or_else(|| default_toggle_info(k))
        })
        .collect()
}

const LIT_SHAPES: [MaterialShape; 4] = [
    MaterialShape::Cookie9Sided,
    MaterialShape::Clover4Leaf,
    MaterialShape::Sunny,
    MaterialShape::Flower,
];

fn toggle_hover(
    canvas: &Canvas,
    ctx: &PaintContext<'_>,
    inst: &WidgetInstance,
    key: &'static str,
) -> f32 {
    let _ = canvas;
    if ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action == Some(WidgetAction::Toggle(key))
    {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    }
}

fn mix_rgba_toggle(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn paint_toggles_shapes(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let infos = resolved_toggles(inst, ctx);
    let gap = canvas.u(10.0);
    // Lucid cell comes from the width only: floor((w - spacing) / 2).
    let cell = ((canvas.w - gap) * 0.5).floor().max(1.0);
    let grid_w = cell * 2.0 + gap;
    let ox = (canvas.w - grid_w) * 0.5;
    let oy = (canvas.h - grid_w) * 0.5;
    for (i, info) in infos.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = ox + col * (cell + gap);
        let y = oy + row * (cell + gap);
        let cx = x + cell * 0.5;
        let cy = y + cell * 0.5;
        let prog = toggle_hover(canvas, ctx, inst, info.key);
        let t = ctx.toggle_morph(info.key, info.on);
        let size = cell * (1.0 + 0.04 * prog);
        let fill = mix_rgba_toggle(style.card_fill, style.accent, t);
        let rot = -60.0 * (1.0 - t.clamp(0.0, 1.0));
        paint_shape_morph(
            canvas,
            MaterialShape::Circle,
            LIT_SHAPES[i % LIT_SHAPES.len()],
            t,
            cx,
            cy,
            size,
            rot,
            fill,
        );
        let ink = mix_rgba_toggle(style.ink, style.fg_accent, t);
        canvas.icon_centered(info.icon, cx, cy, (cell * 0.34).round().max(1.0), ink, 1.0);
        canvas.widget_target(WidgetAction::Toggle(info.key), x, y, cell, cell);
    }
}

fn paint_toggles_row(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let infos = resolved_toggles(inst, ctx);
    let n = infos.len().max(1) as f32;
    let gap = canvas.u(10.0);
    // Centred row of 60dp buttons (shrunk only if the card cannot fit them).
    let btn = canvas
        .u(60.0)
        .min(((canvas.w - gap * (n - 1.0)) / n).max(1.0));
    let total_w = btn * n + gap * (n - 1.0);
    let mut x = (canvas.w - total_w) * 0.5;
    let cy = canvas.h * 0.5;
    for info in infos.iter() {
        let prog = toggle_hover(canvas, ctx, inst, info.key);
        let t = ctx.toggle_morph(info.key, info.on);
        let size = btn * (1.0 + 0.06 * prog);
        let fill = mix_rgba_toggle(with_alpha(style.ink, 0.10), style.accent, t);
        paint_shape_morph(
            canvas,
            MaterialShape::Circle,
            MaterialShape::Square,
            t,
            x + btn * 0.5,
            cy,
            size,
            0.0,
            fill,
        );
        let ink = mix_rgba_toggle(style.ink, style.fg_accent, t);
        canvas.icon_centered(info.icon, x + btn * 0.5, cy, canvas.u(24.0), ink, 1.0);
        canvas.widget_target(WidgetAction::Toggle(info.key), x, cy - btn * 0.5, btn, btn);
        x += btn + gap;
    }
}

fn paint_toggles_tiles(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let infos = resolved_toggles(inst, ctx);
    let pad = canvas.u(14.0);
    let gap = canvas.u(8.0);
    let tile_w = (((canvas.w - pad * 2.0) - gap) * 0.5).floor().max(1.0);
    let tile_h = (((canvas.h - pad * 2.0) - gap) * 0.5).floor().max(1.0);
    for (i, info) in infos.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = pad + col * (tile_w + gap);
        let y = pad + row * (tile_h + gap);
        let cy = y + tile_h * 0.5;
        let (fill, radius) = if info.on {
            (style.accent, canvas.u(18.0))
        } else {
            (with_alpha(style.ink, 0.08), tile_h * 0.5)
        };
        canvas.rect(x, y, tile_w, tile_h, radius.min(tile_h * 0.5), fill);
        // Icon chip: 40dp circle, fg wash while on, ink wash while off.
        let chip = canvas.u(40.0);
        let chip_cx = x + canvas.u(12.0) + chip * 0.5;
        let chip_fill = if info.on {
            with_alpha(style.fg_accent, 0.16)
        } else {
            with_alpha(style.ink, 0.10)
        };
        canvas.circle(chip_cx, cy, chip * 0.5, chip_fill);
        let ink = if info.on { style.fg_accent } else { style.ink };
        canvas.icon_centered(info.icon, chip_cx, cy, canvas.u(20.0), ink, 1.0);
        // Label over state, vertically centred in the tile.
        let text_x = x + canvas.u(12.0) + chip + canvas.u(10.0);
        let text_w = (x + tile_w - canvas.u(12.0) - text_x).max(1.0);
        let label_size = canvas.u(14.0);
        let state_size = canvas.u(12.0);
        let col_h = line_height(label_size) + line_height(state_size);
        let top = cy - col_h * 0.5;
        canvas.text_at(
            text_x,
            top + line_height(label_size) * 0.5,
            info.label,
            label_size,
            600,
            ink,
            TextAnchor::Start,
            Some(text_w),
        );
        let state_color = if info.on {
            with_alpha(style.fg_accent, 0.8)
        } else {
            style.dim
        };
        canvas.text_at(
            text_x,
            top + line_height(label_size) + line_height(state_size) * 0.5,
            info.state.clone(),
            state_size,
            520,
            state_color,
            TextAnchor::Start,
            Some(text_w),
        );
        canvas.widget_target(WidgetAction::Toggle(info.key), x, y, tile_w, tile_h);
    }
}

pub fn paint_toggles(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "row" => paint_toggles_row(canvas, inst, style, ctx),
        "tiles" => paint_toggles_tiles(canvas, inst, style, ctx),
        _ => paint_toggles_shapes(canvas, inst, style, ctx),
    }
}
