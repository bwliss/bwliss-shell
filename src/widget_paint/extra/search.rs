// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Search widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

const SEARCH_MODES: [(&'static str, &'static str, &'static str, MaterialShape); 5] = [
    ("web", "public", "Web", MaterialShape::Cookie4Sided),
    ("emoji", "mood", "Emoji", MaterialShape::Clover4Leaf),
    ("clipboard", "content_paste", "Clipboard", MaterialShape::Sunny),
    ("wallpaper", "wallpaper", "Wallpapers", MaterialShape::Pentagon),
    ("command", "terminal", "Commands", MaterialShape::Gem),
];

fn paint_search_pill(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, _ctx: &PaintContext<'_>) {
    let _ = inst;
    let cy = canvas.h * 0.5;
    canvas.icon_centered("search", canvas.u(34.0), cy, canvas.u(24.0), style.dim, 1.0);
    canvas.text_at(
        canvas.u(58.0),
        cy,
        "Search",
        canvas.u(16.0),
        520,
        style.faint,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(150.0)),
    );
    for (i, mode) in ["emoji", "clipboard"].iter().enumerate() {
        let icon = SEARCH_MODES.iter().find(|m| m.0 == *mode).unwrap().1;
        let cx = canvas.w - canvas.u(72.0) + i as f32 * canvas.u(36.0);
        canvas.icon_centered(icon, cx, cy, canvas.u(20.0), style.dim, 1.0);
        canvas.widget_target(WidgetAction::SearchMode(mode), cx - canvas.u(16.0), cy - canvas.u(16.0), canvas.u(32.0), canvas.u(32.0));
    }
    canvas.widget_target(WidgetAction::SearchMode(""), 0.0, 0.0, canvas.w, canvas.h);
    let _ = style;
}

fn paint_search_bar(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, _ctx: &PaintContext<'_>) {
    let pill_h = canvas.u(56.0);
    // The pill face on the card top (the frame already drew the card).
    let cy = pill_h * 0.5 + canvas.u(8.0);
    canvas.icon_centered("search", canvas.u(34.0), cy, canvas.u(24.0), style.dim, 1.0);
    canvas.text_at(canvas.u(58.0), cy, "Search", canvas.u(16.0), 520, style.faint, TextAnchor::Start, Some(canvas.w - canvas.u(58.0)));
    canvas.widget_target(WidgetAction::SearchMode(""), 0.0, canvas.u(8.0), canvas.w, pill_h);
    let _ = inst;
    // Modes row on shapes.
    let modes_y = pill_h + canvas.u(24.0);
    let modes_h = canvas.h - modes_y - canvas.u(10.0);
    let n = SEARCH_MODES.len() as f32;
    let cell_w = canvas.w / n;
    let shape_d = (cell_w * 0.62).min(modes_h - canvas.u(24.0)).max(1.0);
    for (i, (key, icon, label, shape)) in SEARCH_MODES.iter().enumerate() {
        let cx = cell_w * i as f32 + cell_w * 0.5;
        let cy = modes_y + shape_d * 0.5;
        paint_shape(canvas, *shape, cx, cy, shape_d, 0.0, with_alpha(style.accent, 0.18));
        canvas.icon_centered(icon, cx, cy, shape_d * 0.5, style.accent, 1.0);
        canvas.text_at(cx, modes_y + shape_d + canvas.u(14.0), *label, canvas.u(11.0), 560, style.dim, TextAnchor::Center, Some(cell_w));
        canvas.widget_target(WidgetAction::SearchMode(key), cell_w * i as f32, modes_y, cell_w, modes_h);
    }
}

pub fn paint_search(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    if inst.variant == "bar" {
        paint_search_bar(canvas, inst, style, ctx);
    } else {
        paint_search_pill(canvas, inst, style, ctx);
    }
}

