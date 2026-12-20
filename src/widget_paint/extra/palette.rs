// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Palette widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

fn palette_roles(ctx: &PaintContext<'_>) -> [PaletteRole; 6] {
    let t = ctx.theme;
    let secondary_fill = lucid_container_fill(t.secondary, lucid_tone_of(t.secondary_container), 0.22);
    let tertiary_fill = lucid_container_fill(t.tertiary, lucid_tone_of(t.tertiary_container), 0.22);
    [
        PaletteRole { name: "Primary", rgb: t.primary, on_rgb: t.on_primary, shape: "cookie9" },
        PaletteRole { name: "Secondary", rgb: secondary_fill, on_rgb: t.on_secondary_container, shape: "clover4" },
        PaletteRole { name: "Tertiary", rgb: tertiary_fill, on_rgb: t.on_tertiary_container, shape: "sunny" },
        PaletteRole { name: "Container", rgb: t.primary_container, on_rgb: t.on_primary_container, shape: "pentagon" },
        PaletteRole { name: "Surface", rgb: t.surface_container_highest, on_rgb: t.on_surface, shape: "square" },
        PaletteRole { name: "Error", rgb: t.error, on_rgb: t.on_error, shape: "gem" },
    ]
}

fn paint_palette_header(canvas: &mut Canvas, style: &Style) {
    canvas.icon("palette", canvas.u(18.0), canvas.u(12.0), canvas.u(18.0), style.accent, 1.0);
    canvas.text_at(
        canvas.u(44.0),
        canvas.u(21.0),
        "Palette",
        canvas.u(15.0),
        620,
        style.ink,
        TextAnchor::Start,
        None,
    );
}

fn paint_palette_swatches(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    paint_palette_header(canvas, style);
    let roles = palette_roles(ctx);
    let top = canvas.u(42.0);
    let cols = 3usize;
    let rows = 2usize;
    let cell_w = canvas.w / cols as f32;
    let cell_h = (canvas.h - top) / rows as f32;
    for (i, role) in roles.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = col * cell_w;
        let y = top + row * cell_h;
        let d = (cell_w - canvas.u(20.0)).min(cell_h - if inst.opts.show_hex { canvas.u(40.0) } else { canvas.u(24.0) }).max(1.0);
        let cx = x + cell_w * 0.5;
        let cy = y + d * 0.5 + canvas.u(4.0);
        paint_shape(canvas, shape_from_id(role.shape), cx, cy, d, 0.0, rgba(role.rgb, 1.0));
        canvas.text_at(cx, cy, role.name, canvas.u(12.5), 620, rgba(role.on_rgb, 1.0), TextAnchor::Center, Some(d * 0.9));
        if inst.opts.show_hex {
            canvas.text_at(cx, cy + d * 0.5 + canvas.u(16.0), rgb_to_hex(role.rgb), canvas.u(10.5), 520, style.dim, TextAnchor::Center, None);
        }
        canvas.widget_target(WidgetAction::PaletteCopy(i), x, y, cell_w, cell_h);
    }
}

fn paint_palette_ramp(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    paint_palette_header(canvas, style);
    let primary = ctx.theme.primary;
    let pad = canvas.u(16.0);
    let top = canvas.u(48.0);
    let bar_w = (canvas.w - pad * 2.0) / PALETTE_TONES.len() as f32;
    let bar_h = canvas.h - top - if inst.opts.show_hex { canvas.u(34.0) } else { canvas.u(14.0) };
    for (i, tone) in PALETTE_TONES.iter().enumerate() {
        let rgb = lucid_at_tone(primary, *tone);
        let x = pad + i as f32 * bar_w;
        let radius = canvas.u(6.0);
        canvas.rect(x + canvas.u(1.5), top, (bar_w - canvas.u(3.0)).max(1.0), bar_h, radius, rgba(rgb, 1.0));
        if inst.opts.show_hex {
            canvas.text_at(
                x + bar_w * 0.5,
                canvas.h - canvas.u(12.0),
                rgb_to_hex(rgb).trim_start_matches('#').to_string(),
                canvas.u(9.0),
                520,
                style.dim,
                TextAnchor::Center,
                Some(bar_w + canvas.u(6.0)),
            );
        }
        canvas.widget_target(WidgetAction::PaletteCopy(100 + i), x, top, bar_w, bar_h);
    }
}

fn paint_palette_scheme(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    paint_palette_header(canvas, style);
    let t = ctx.theme;
    let families: [(&str, [u8; 3]); 4] = [
        ("Primary", t.primary),
        ("Secondary", lucid_secondary(t)),
        ("Tertiary", lucid_tertiary(t, lucid_tone_of(t.surface) > 50.0)),
        ("Error", t.error),
    ];
    let pad = canvas.u(16.0);
    let top = canvas.u(48.0);
    let col_w = (canvas.w - pad * 2.0) / families.len() as f32;
    let chip_h = (canvas.h - top - canvas.u(30.0)) / PALETTE_SCHEME_STEPS.len() as f32;
    for (fi, (name, seed)) in families.iter().enumerate() {
        let x = pad + fi as f32 * col_w;
        canvas.text_at(x + col_w * 0.5, top + canvas.u(2.0), *name, canvas.u(12.0), 600, style.ink, TextAnchor::Center, Some(col_w));
        for (si, tone) in PALETTE_SCHEME_STEPS.iter().enumerate() {
            let rgb = lucid_at_tone(*seed, *tone);
            let y = top + canvas.u(18.0) + si as f32 * chip_h;
            canvas.rect_radii(
                x + canvas.u(3.0),
                y,
                (col_w - canvas.u(6.0)).max(1.0),
                (chip_h - canvas.u(4.0)).max(1.0),
                [canvas.u(8.0); 4],
                rgba(rgb, 1.0),
            );
            canvas.widget_target(WidgetAction::PaletteCopy(200 + fi * 8 + si), x, y, col_w, chip_h);
        }
    }
    let _ = inst;
}

pub fn paint_palette(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "ramp" => paint_palette_ramp(canvas, inst, style, ctx),
        "scheme" => paint_palette_scheme(canvas, inst, style, ctx),
        _ => paint_palette_swatches(canvas, inst, style, ctx),
    }
}

