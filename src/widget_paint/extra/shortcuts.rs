// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Shortcuts widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `ShortcutsWidget.qml`: expressive shapes straight
//! on the wallpaper with mixed atTone fills (or the picked tone), a row
//! of circular chips blooming into cookie9 under the pointer, and a
//! folder grid with faint accent shapes and names. Hover rotation/scale
//! use ctx.hover_progress (pressed states are not in the draw list).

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

/// Lucid mixed fills/inks per index, or the picked tone for every shape.
fn shortcut_fill(
    i: usize,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) -> (Rgba, Rgba) {
    if inst.opts.tone != Tone::Auto {
        return (with_alpha(style.card_fill, 1.0), style.ink);
    }
    let t = ctx.theme;
    let light = lucid_tone_of(t.surface) > 50.0;
    let step = if light { 80.0 } else { 42.0 };
    let ink_tone = if light { 20.0 } else { 94.0 };
    match i % 4 {
        0 => (
            rgba(t.primary_container, 1.0),
            rgba(t.on_primary_container, 1.0),
        ),
        1 => (
            rgba(lucid_at_tone(t.tertiary, step), 1.0),
            rgba(lucid_at_tone(t.tertiary, ink_tone), 1.0),
        ),
        2 => (
            rgba(lucid_at_tone(t.primary, step), 1.0),
            rgba(lucid_at_tone(t.primary, ink_tone), 1.0),
        ),
        _ => (
            rgba(t.tertiary_container, 1.0),
            rgba(t.on_tertiary_container, 1.0),
        ),
    }
}

fn shortcut_letter(name: &str) -> String {
    name.chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map_or_else(|| "?".to_string(), |c| c.to_ascii_uppercase().to_string())
}

fn shortcut_hover(ctx: &PaintContext<'_>, inst: &WidgetInstance, global: usize) -> f32 {
    if ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action == Some(WidgetAction::ShortcutLaunch(global))
    {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    }
}

fn paint_shortcuts_empty(canvas: &mut Canvas, style: &Style, bare_white: bool) {
    let size = canvas.u(14.0);
    let lines = wrap_text(
        "Pin apps to the dock and they show up here.",
        size,
        520,
        (canvas.w - canvas.u(32.0)).max(1.0),
    );
    let total = line_height(size) * lines.len().max(1) as f32;
    let mut y = canvas.h * 0.5 - total * 0.5 + line_height(size) * 0.5;
    let color = if bare_white { WHITE } else { style.dim };
    for line in &lines {
        canvas.text_at(
            canvas.w * 0.5,
            y,
            line.clone(),
            size,
            520,
            color,
            TextAnchor::Center,
            Some(canvas.w - canvas.u(32.0)),
        );
        y += line_height(size);
    }
}

/// App glyph in a `box_d` square: themed image when the icon is a path,
/// otherwise the initial letter (Lucid AppGlyph).
fn paint_app_glyph(
    canvas: &mut Canvas,
    app: &ShortcutApp,
    cx: f32,
    cy: f32,
    box_d: f32,
    ink: Rgba,
    image_radius: f32,
) {
    if app.icon.contains('/') {
        canvas.items.push(DrawItem::Image {
            x: cx - box_d * 0.5,
            y: cy - box_d * 0.5,
            w: box_d,
            h: box_d,
            source: app.icon.clone(),
            shape: None,
            corner: image_radius,
            alpha: 1.0,
        });
    } else {
        canvas.text_at(
            cx,
            cy,
            shortcut_letter(&app.name),
            box_d * 0.56,
            640,
            ink,
            TextAnchor::Center,
            None,
        );
    }
}

fn paint_shortcuts_shapes(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let apps = shortcut_slice(inst, ctx);
    if apps.is_empty() {
        paint_shortcuts_empty(canvas, style, true);
        return;
    }
    let gap = canvas.u(10.0);
    let cell = ((canvas.w.min(canvas.h) - gap) * 0.5).max(1.0);
    let grid_w = cell * 2.0 + gap;
    let ox = (canvas.w - grid_w) * 0.5;
    let oy = (canvas.h - grid_w) * 0.5;
    for (i, app) in apps.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = ox + col * (cell + gap);
        let y = oy + row * (cell + gap);
        let cx = x + cell * 0.5;
        let cy = y + cell * 0.5;
        let global = inst.opts.shortcut_start as usize + i;
        let prog = shortcut_hover(ctx, inst, global);
        let (fill, ink) = shortcut_fill(i, inst, style, ctx);
        let size = cell * (1.0 + 0.04 * prog);
        paint_shape(
            canvas,
            SHORTCUT_SHAPES[i % 4],
            cx,
            cy,
            size,
            24.0 * prog,
            fill,
        );
        let glyph_d = (cell * 0.42).round().max(1.0);
        paint_app_glyph(canvas, app, cx, cy, glyph_d, ink, glyph_d * 0.5);
        canvas.widget_target(WidgetAction::ShortcutLaunch(global), x, y, cell, cell);
    }
}

fn rotate_points(points: &[(f32, f32)], cx: f32, cy: f32, deg: f32) -> Vec<(f32, f32)> {
    let a = deg.to_radians();
    let (sin, cos) = a.sin_cos();
    points
        .iter()
        .map(|&(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

fn paint_shortcuts_row(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let apps = shortcut_slice(inst, ctx);
    if apps.is_empty() {
        paint_shortcuts_empty(canvas, style, false);
        return;
    }
    let n = apps.len() as f32;
    let gap = canvas.u(10.0);
    let btn = canvas
        .u(60.0)
        .min(((canvas.w - gap * (n - 1.0)) / n).max(1.0));
    let total = btn * n + gap * (n - 1.0);
    let mut x = (canvas.w - total) * 0.5;
    let cy = canvas.h * 0.5;
    for (i, app) in apps.iter().enumerate() {
        let global = inst.opts.shortcut_start as usize + i;
        let cx = x + btn * 0.5;
        let prog = shortcut_hover(ctx, inst, global);
        let fill = mix(
            with_alpha(style.accent, 0.12),
            with_alpha(style.accent, 0.24),
            prog,
        );
        let bx = cx - btn * 0.5;
        let by = cy - btn * 0.5;
        if prog > 0.001 {
            let pts = rotate_points(
                &shape_outline_points(
                    MaterialShape::Circle,
                    MaterialShape::Cookie9Sided,
                    prog,
                    bx,
                    by,
                    btn,
                ),
                cx,
                cy,
                20.0 * prog,
            );
            canvas.polygon(
                pts,
                fill,
                Some(DrawItem::Rect {
                    x: bx,
                    y: by,
                    w: btn,
                    h: btn,
                    radii: [btn * 0.5; 4],
                    fill,
                    border: None,
                }),
            );
        } else {
            canvas.circle(cx, cy, btn * 0.5, fill);
        }
        let glyph_d = canvas.u(34.0).min(btn);
        if app.icon.contains('/') {
            canvas.items.push(DrawItem::MorphImage {
                x: cx - glyph_d * 0.5,
                y: cy - glyph_d * 0.5,
                w: glyph_d,
                h: glyph_d,
                source: app.icon.clone(),
                shape_from: "circle".to_string(),
                shape_to: "cookie9".to_string(),
                morph: prog,
                alpha: 1.0,
            });
        } else {
            canvas.text_at(
                cx,
                cy,
                shortcut_letter(&app.name),
                glyph_d * 0.56,
                640,
                style.ink,
                TextAnchor::Center,
                None,
            );
        }
        canvas.widget_target(
            WidgetAction::ShortcutLaunch(global),
            x,
            cy - btn * 0.5,
            btn,
            btn,
        );
        x += btn + gap;
    }
}

fn paint_shortcuts_folder(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let apps = shortcut_slice(inst, ctx);
    if apps.is_empty() {
        paint_shortcuts_empty(canvas, style, false);
        return;
    }
    let pad = canvas.u(12.0);
    let gap = canvas.u(4.0);
    let cell_w = ((canvas.w - pad * 2.0 - gap) * 0.5).floor().max(1.0);
    let cell_h = ((canvas.h - pad * 2.0 - gap) * 0.5).floor().max(1.0);
    for (i, app) in apps.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let x = pad + col * (cell_w + gap);
        let y = pad + row * (cell_h + gap);
        let cx = x + cell_w * 0.5;
        let global = inst.opts.shortcut_start as usize + i;
        let prog = shortcut_hover(ctx, inst, global);
        if prog > 0.001 {
            canvas.rect(
                x,
                y,
                cell_w,
                cell_h,
                canvas.u(20.0),
                with_alpha(style.ink, 0.06 * prog),
            );
        }
        let name_size = canvas.u(14.0);
        let name_lh = line_height(name_size);
        let icon_d = canvas
            .u(62.0)
            .min(cell_w)
            .min((cell_h - canvas.u(8.0) - name_lh).max(1.0));
        let col_h = icon_d + canvas.u(8.0) + name_lh;
        let top = y + (cell_h - col_h) * 0.5;
        let cy = top + icon_d * 0.5;
        paint_shape(
            canvas,
            SHORTCUT_SHAPES[i % 4],
            cx,
            cy,
            icon_d,
            24.0 * prog,
            with_alpha(style.accent, 0.14),
        );
        let glyph_d = canvas.u(36.0).min(icon_d);
        paint_app_glyph(canvas, app, cx, cy, glyph_d, style.ink, glyph_d * 0.5);
        canvas.text_at(
            cx,
            top + icon_d + canvas.u(8.0) + name_lh * 0.5,
            app.name.clone(),
            name_size,
            560,
            style.ink,
            TextAnchor::Center,
            Some((cell_w - canvas.u(12.0)).max(1.0)),
        );
        canvas.widget_target(WidgetAction::ShortcutLaunch(global), x, y, cell_w, cell_h);
    }
}

pub fn paint_shortcuts(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "row" => paint_shortcuts_row(canvas, inst, style, ctx),
        "folder" => paint_shortcuts_folder(canvas, inst, style, ctx),
        _ => paint_shortcuts_shapes(canvas, inst, style, ctx),
    }
}
