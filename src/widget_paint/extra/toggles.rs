// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Toggles widget kind (extracted from `extra.rs`).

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

fn paint_toggles_shapes(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let infos = resolved_toggles(inst, ctx);
    let gap = canvas.u(10.0);
    let cell = ((canvas.w.min(canvas.h) - gap) * 0.5).max(1.0);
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
        let hovered = ctx.hovered_uid == Some(inst.uid.as_str()) && ctx.hovered_action == Some(WidgetAction::Toggle(info.key));
        let scale = if hovered { 1.04 } else { 1.0 };
        let size = cell * scale;
        if info.on {
            paint_shape(canvas, LIT_SHAPES[i % LIT_SHAPES.len()], cx, cy, size, 0.0, style.accent);
        } else {
            // Off: opaque card-toned circle (Lucid offFill on wallpaper).
            canvas.circle(cx, cy, size * 0.5, style.card_fill);
        }
        let ink = if info.on { style.fg_accent } else { style.ink };
        canvas.icon_centered(info.icon, cx, cy, cell * 0.42, ink, 1.0);
        canvas.widget_target(WidgetAction::Toggle(info.key), x, y, cell, cell);
    }
}

fn paint_toggles_row(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let infos = resolved_toggles(inst, ctx);
    let n = infos.len().max(1) as f32;
    let inset = canvas.u(8.0);
    let gap = canvas.u(6.0);
    let btn_w = (canvas.w - inset * 2.0 - gap * (n - 1.0)) / n;
    let btn_h = canvas.h - inset * 2.0;
    for (i, info) in infos.iter().enumerate() {
        let x = inset + i as f32 * (btn_w + gap);
        let y = inset;
        let radius = if info.on { canvas.u(12.0) } else { btn_h * 0.5 };
        let fill = if info.on { style.accent } else { with_alpha(style.ink, 0.10) };
        canvas.rect(x, y, btn_w, btn_h, radius, fill);
        let ink = if info.on { style.fg_accent } else { style.ink };
        canvas.icon_centered(info.icon, x + btn_w * 0.5, y + btn_h * 0.5, canvas.u(24.0), ink, 1.0);
        canvas.widget_target(WidgetAction::Toggle(info.key), x, y, btn_w, btn_h);
    }
}

fn paint_toggles_tiles(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let infos = resolved_toggles(inst, ctx);
    let pad = canvas.u(14.0);
    let gap = canvas.u(10.0);
    let tile_w = (canvas.w - pad * 2.0 - gap) * 0.5;
    let tile_h = (canvas.h - pad * 2.0 - gap) * 0.5;
    for (i, info) in infos.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = pad + col * (tile_w + gap);
        let y = pad + row * (tile_h + gap);
        let fill = if info.on {
            with_alpha(style.accent, 0.20)
        } else {
            with_alpha(style.ink, 0.07)
        };
        canvas.rect(x, y, tile_w, tile_h, canvas.u(18.0), fill);
        let chip = canvas.u(36.0);
        let chip_fill = if info.on { style.accent } else { with_alpha(style.ink, 0.12) };
        canvas.circle(x + canvas.u(12.0) + chip * 0.5, y + canvas.u(14.0) + chip * 0.5, chip * 0.5, chip_fill);
        let ink = if info.on { style.fg_accent } else { style.ink };
        canvas.icon_centered(info.icon, x + canvas.u(12.0) + chip * 0.5, y + canvas.u(14.0) + chip * 0.5, canvas.u(20.0), ink, 1.0);
        canvas.text_at(
            x + canvas.u(12.0) + chip + canvas.u(10.0),
            y + canvas.u(26.0),
            info.label,
            canvas.u(13.0),
            600,
            style.ink,
            TextAnchor::Start,
            Some((tile_w - chip - canvas.u(34.0)).max(1.0)),
        );
        canvas.text_at(
            x + canvas.u(12.0) + chip + canvas.u(10.0),
            y + canvas.u(44.0),
            info.state.clone(),
            canvas.u(12.0),
            520,
            style.dim,
            TextAnchor::Start,
            Some((tile_w - chip - canvas.u(34.0)).max(1.0)),
        );
        canvas.widget_target(WidgetAction::Toggle(info.key), x, y, tile_w, tile_h);
    }
}

pub fn paint_toggles(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "row" => paint_toggles_row(canvas, inst, style, ctx),
        "tiles" => paint_toggles_tiles(canvas, inst, style, ctx),
        _ => paint_toggles_shapes(canvas, inst, style, ctx),
    }
}

