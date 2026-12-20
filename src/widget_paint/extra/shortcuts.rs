// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Shortcuts widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Shortcuts
// ---------------------------------------------------------------------------

fn shortcut_slice(inst: &WidgetInstance, ctx: &PaintContext<'_>) -> Vec<ShortcutApp> {
    let start = inst.opts.shortcut_start as usize;
    ctx.data
        .shortcuts
        .iter()
        .skip(start)
        .take(4)
        .cloned()
        .collect()
}

const SHORTCUT_SHAPES: [MaterialShape; 4] = [
    MaterialShape::Cookie9Sided,
    MaterialShape::Clover4Leaf,
    MaterialShape::Sunny,
    MaterialShape::Pentagon,
];

fn shortcut_fill(i: usize, style: &Style, ctx: &PaintContext<'_>) -> (Rgba, Rgba) {
    let (fill, ink) = match i % 4 {
        0 => (rgba(ctx.theme.primary_container, 1.0), rgba(ctx.theme.on_primary_container, 1.0)),
        1 => (style.tertiary, style.fg_accent),
        2 => (style.accent, style.fg_accent),
        _ => (rgba(ctx.theme.tertiary_container, 1.0), rgba(ctx.theme.on_tertiary_container, 1.0)),
    };
    if style.tonal {
        (fill, ink)
    } else {
        (fill, ink)
    }
}

fn shortcut_letter(name: &str) -> String {
    name.chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map_or_else(|| "?".to_string(), |c| c.to_ascii_uppercase().to_string())
}

fn paint_shortcuts_shapes(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let apps = shortcut_slice(inst, ctx);
    let gap = canvas.u(10.0);
    let cell = ((canvas.w.min(canvas.h) - gap) * 0.5).max(1.0);
    let grid_w = cell * 2.0 + gap;
    let ox = (canvas.w - grid_w) * 0.5;
    let oy = (canvas.h - grid_w) * 0.5;
    for i in 0..4 {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = ox + col * (cell + gap);
        let y = oy + row * (cell + gap);
        let cx = x + cell * 0.5;
        let cy = y + cell * 0.5;
        let global = inst.opts.shortcut_start as usize + i;
        match apps.get(i) {
            Some(app) => {
                let (fill, ink) = shortcut_fill(i, style, ctx);
                paint_shape(canvas, SHORTCUT_SHAPES[i % 4], cx, cy, cell, 0.0, fill);
                if app.icon.contains('/') {
                    canvas.items.push(DrawItem::Image {
                        x: cx - cell * 0.3,
                        y: cy - cell * 0.3,
                        w: cell * 0.6,
                        h: cell * 0.6,
                        source: app.icon.clone(),
                        shape: None,
                        corner: cell * 0.3,
                        alpha: 1.0,
                    });
                } else {
                    canvas.text_at(cx, cy, shortcut_letter(&app.name), cell * 0.42, 700, ink, TextAnchor::Center, None);
                }
                canvas.widget_target(WidgetAction::ShortcutLaunch(global), x, y, cell, cell);
            }
            None => {
                canvas.circle(cx, cy, cell * 0.5, with_alpha(style.ink, 0.08));
            }
        }
    }
}

fn paint_shortcuts_row(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let apps = shortcut_slice(inst, ctx);
    let n = 4usize;
    let inset = canvas.u(10.0);
    let gap = canvas.u(8.0);
    let cell = ((canvas.w - inset * 2.0 - gap * (n as f32 - 1.0)) / n as f32).min(canvas.h - inset * 2.0);
    let total = cell * n as f32 + gap * (n as f32 - 1.0);
    let ox = (canvas.w - total) * 0.5;
    let oy = (canvas.h - cell) * 0.5;
    for i in 0..n {
        let global = inst.opts.shortcut_start as usize + i;
        let x = ox + i as f32 * (cell + gap);
        let cx = x + cell * 0.5;
        let cy = oy + cell * 0.5;
        let hovered = ctx.hovered_action == Some(WidgetAction::ShortcutLaunch(global));
        let bloom = if hovered { 1.0 + 0.12 * ctx.hover_progress } else { 1.0 };
        let d = cell * bloom;
        match apps.get(i) {
            Some(app) => {
                let (fill, ink) = shortcut_fill(i, style, ctx);
                canvas.circle(cx, cy, d * 0.5, fill);
                if app.icon.contains('/') {
                    canvas.items.push(DrawItem::Image {
                        x: cx - d * 0.3,
                        y: cy - d * 0.3,
                        w: d * 0.6,
                        h: d * 0.6,
                        source: app.icon.clone(),
                        shape: None,
                        corner: d * 0.3,
                        alpha: 1.0,
                    });
                } else {
                    canvas.text_at(cx, cy, shortcut_letter(&app.name), d * 0.4, 700, ink, TextAnchor::Center, None);
                }
                canvas.widget_target(WidgetAction::ShortcutLaunch(global), x, oy, cell, cell);
            }
            None => {
                canvas.circle(cx, cy, d * 0.5, with_alpha(style.ink, 0.08));
            }
        }
    }
}

fn paint_shortcuts_folder(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let apps = shortcut_slice(inst, ctx);
    let pad = canvas.u(12.0);
    let gap = canvas.u(10.0);
    let cell_w = (canvas.w - pad * 2.0 - gap) * 0.5;
    let cell_h = (canvas.h - pad * 2.0 - gap) * 0.5;
    for i in 0..4 {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = pad + col * (cell_w + gap);
        let y = pad + row * (cell_h + gap);
        let global = inst.opts.shortcut_start as usize + i;
        if let Some(app) = apps.get(i) {
            let icon_d = (cell_h - canvas.u(30.0)).min(cell_w);
            let cx = x + cell_w * 0.5;
            let cy = y + icon_d * 0.5 + canvas.u(2.0);
            let (fill, ink) = shortcut_fill(i, style, ctx);
            paint_shape(canvas, SHORTCUT_SHAPES[i % 4], cx, cy, icon_d, 0.0, fill);
            if app.icon.contains('/') {
                canvas.items.push(DrawItem::Image {
                    x: cx - icon_d * 0.3,
                    y: cy - icon_d * 0.3,
                    w: icon_d * 0.6,
                    h: icon_d * 0.6,
                    source: app.icon.clone(),
                    shape: None,
                    corner: icon_d * 0.3,
                    alpha: 1.0,
                });
            } else {
                canvas.text_at(cx, cy, shortcut_letter(&app.name), icon_d * 0.4, 700, ink, TextAnchor::Center, None);
            }
            canvas.text_at(
                cx,
                y + icon_d + canvas.u(16.0),
                app.name.clone(),
                canvas.u(12.0),
                560,
                style.ink,
                TextAnchor::Center,
                Some(cell_w),
            );
            canvas.widget_target(WidgetAction::ShortcutLaunch(global), x, y, cell_w, cell_h);
        }
    }
}

pub fn paint_shortcuts(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "row" => paint_shortcuts_row(canvas, inst, style, ctx),
        "folder" => paint_shortcuts_folder(canvas, inst, style, ctx),
        _ => paint_shortcuts_shapes(canvas, inst, style, ctx),
    }
}

