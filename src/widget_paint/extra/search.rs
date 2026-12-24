// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Search widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `SearchWidget.qml`: a pill with the Lucida mark,
//! placeholder and two quick-mode shapes blooming under the pointer;
//! and a field pill over five mode shapes that turn solid and rotate
//! on hover. Pressed states are not in the draw list.

use super::*;

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

const SEARCH_MODES: [(&'static str, &'static str, &'static str, MaterialShape); 5] = [
    ("web", "public", "Web", MaterialShape::Cookie4Sided),
    ("emoji", "mood", "Emoji", MaterialShape::Clover4Leaf),
    (
        "clipboard",
        "content_paste",
        "Clipboard",
        MaterialShape::Sunny,
    ),
    (
        "wallpaper",
        "wallpaper",
        "Wallpapers",
        MaterialShape::Pentagon,
    ),
    ("command", "terminal", "Commands", MaterialShape::Gem),
];

fn search_hover(ctx: &PaintContext<'_>, inst: &WidgetInstance, key: &str) -> f32 {
    if ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action
            == Some(WidgetAction::SearchMode(match key {
                "web" => "web",
                "emoji" => "emoji",
                "clipboard" => "clipboard",
                "wallpaper" => "wallpaper",
                "command" => "command",
                _ => "",
            }))
    {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    }
}

/// Lucida mark: accent ring with a four-point star (Lucid LucidaMark).
fn paint_search_mark(canvas: &mut Canvas, cx: f32, cy: f32, size: f32, ring: Rgba, star: Rgba) {
    let x = cx - size * 0.5;
    let y = cy - size * 0.5;
    canvas.items.push(DrawItem::Rect {
        x,
        y,
        w: size,
        h: size,
        radii: [size * 0.5; 4],
        fill: CLEAR,
        border: Some((canvas.u(2.4), ring)),
    });
    let outer = size * 0.30;
    let inner = size * 0.12;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let (radius, deg) = if i % 2 == 0 {
            (outer, -90.0 + i as f32 * 45.0)
        } else {
            (inner, -90.0 + i as f32 * 45.0)
        };
        let a = deg.to_radians();
        pts.push((cx + radius * a.cos(), cy + radius * a.sin()));
    }
    canvas.polygon(pts, star, None);
}

fn paint_search_pill(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let cy = canvas.h * 0.5;
    paint_search_mark(
        canvas,
        canvas.u(35.0),
        cy,
        canvas.u(30.0),
        style.accent,
        style.ink,
    );
    canvas.text_at(
        canvas.u(64.0),
        cy,
        "Search",
        canvas.u(16.0),
        560,
        style.dim,
        TextAnchor::Start,
        Some((canvas.w - canvas.u(64.0) - canvas.u(120.0)).max(1.0)),
    );
    // Quick modes at the right (13dp margin, 6dp spacing, 46dp boxes).
    let modes: Vec<(&'static str, &'static str, MaterialShape)> = ["emoji", "clipboard"]
        .iter()
        .map(|key| {
            let m = SEARCH_MODES.iter().find(|m| m.0 == *key).unwrap();
            (m.0, m.1, m.3)
        })
        .collect();
    let d = canvas.u(46.0).min(canvas.h).max(1.0);
    for (i, (key, icon, shape)) in modes.iter().enumerate() {
        let cx = canvas.w - canvas.u(36.0) - i as f32 * (d + canvas.u(6.0));
        let prog = search_hover(ctx, inst, key);
        let fill = mix(
            with_alpha(style.accent, 0.12),
            with_alpha(style.accent, 0.22),
            prog,
        );
        if prog > 0.01 {
            let mut points = shape_outline_points(
                MaterialShape::Circle,
                *shape,
                prog,
                cx - d * 0.5,
                cy - d * 0.5,
                d,
            );
            let a = (20.0 * prog).to_radians();
            let (sin, cos) = a.sin_cos();
            for p in &mut points {
                let (dx, dy) = (p.0 - cx, p.1 - cy);
                *p = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
            }
            canvas.polygon(
                points,
                fill,
                Some(DrawItem::Rect {
                    x: cx - d * 0.5,
                    y: cy - d * 0.5,
                    w: d,
                    h: d,
                    radii: [d * 0.5; 4],
                    fill,
                    border: None,
                }),
            );
        } else {
            canvas.circle(cx, cy, d * 0.5, fill);
        }
        canvas.icon_centered(icon, cx, cy, canvas.u(22.0), style.accent, 1.0);
        canvas.widget_target(
            WidgetAction::SearchMode(key),
            cx - d * 0.5,
            cy - d * 0.5,
            d,
            d,
        );
    }
    canvas.widget_target(WidgetAction::SearchMode(""), 0.0, 0.0, canvas.w, canvas.h);
}

fn paint_search_bar(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let field_x = canvas.u(14.0);
    let field_y = canvas.u(14.0);
    let field_w = (canvas.w - field_x * 2.0).max(1.0);
    let field_h = canvas.u(56.0);
    let field_cy = field_y + field_h * 0.5;
    let field_prog = search_hover(ctx, inst, "");
    canvas.rect(
        field_x,
        field_y,
        field_w,
        field_h,
        field_h * 0.5,
        with_alpha(style.ink, 0.08 + 0.03 * field_prog),
    );
    paint_search_mark(
        canvas,
        field_x + canvas.u(30.0),
        field_cy,
        canvas.u(28.0),
        style.accent,
        style.ink,
    );
    canvas.text_at(
        field_x + canvas.u(42.0),
        field_cy,
        "Search apps, files and the web",
        canvas.u(16.0),
        560,
        style.dim,
        TextAnchor::Start,
        Some((field_x + field_w - field_x - canvas.u(42.0) - canvas.u(20.0)).max(1.0)),
    );
    canvas.widget_target(
        WidgetAction::SearchMode(""),
        field_x,
        field_y,
        field_w,
        field_h,
    );
    // Modes row: centred cells under the field, 52dp shapes.
    let modes_y = field_y + field_h + canvas.u(12.0);
    let n = SEARCH_MODES.len() as f32;
    let cell_w = ((canvas.w - canvas.u(28.0)) / n).floor().max(1.0);
    let row_w = cell_w * n;
    let row_x = (canvas.w - row_w) * 0.5;
    let shape_d = canvas
        .u(52.0)
        .min(canvas.h - modes_y - canvas.u(30.0))
        .max(1.0);
    for (i, (key, icon, label, shape)) in SEARCH_MODES.iter().enumerate() {
        let cx = row_x + cell_w * i as f32 + cell_w * 0.5;
        let cy = modes_y + shape_d * 0.5;
        let prog = search_hover(ctx, inst, key);
        let fill = mix(with_alpha(style.accent, 0.16), style.accent, prog);
        paint_shape(canvas, *shape, cx, cy, shape_d, 30.0 * prog, fill);
        let icon_color = if prog > 0.5 {
            style.fg_accent
        } else {
            style.accent
        };
        canvas.icon_centered(icon, cx, cy, canvas.u(22.0), icon_color, 1.0);
        canvas.text_at(
            cx,
            modes_y + shape_d + canvas.u(6.0) + line_height(canvas.u(12.0)) * 0.5,
            *label,
            canvas.u(12.0),
            560,
            style.dim,
            TextAnchor::Center,
            Some(cell_w),
        );
        canvas.widget_target(
            WidgetAction::SearchMode(key),
            row_x + cell_w * i as f32,
            modes_y,
            cell_w,
            canvas.u(80.0),
        );
    }
}

pub fn paint_search(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    if inst.variant == "bar" {
        paint_search_bar(canvas, inst, style, ctx);
    } else {
        paint_search_pill(canvas, inst, style, ctx);
    }
}
