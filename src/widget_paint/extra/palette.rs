// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Palette widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

fn palette_roles(ctx: &PaintContext<'_>) -> [PaletteRole; 6] {
    let t = ctx.theme;
    let secondary_fill =
        lucid_container_fill(t.secondary, lucid_tone_of(t.secondary_container), 0.22);
    let tertiary_fill = lucid_container_fill(t.tertiary, lucid_tone_of(t.tertiary_container), 0.22);
    [
        PaletteRole {
            name: "Primary",
            rgb: t.primary,
            on_rgb: t.on_primary,
            shape: "cookie9",
        },
        PaletteRole {
            name: "Secondary",
            rgb: secondary_fill,
            on_rgb: t.on_secondary_container,
            shape: "clover4",
        },
        PaletteRole {
            name: "Tertiary",
            rgb: tertiary_fill,
            on_rgb: t.on_tertiary_container,
            shape: "sunny",
        },
        PaletteRole {
            name: "Container",
            rgb: t.primary_container,
            on_rgb: t.on_primary_container,
            shape: "pentagon",
        },
        PaletteRole {
            name: "Surface",
            rgb: t.surface_container_highest,
            on_rgb: t.on_surface,
            shape: "square",
        },
        PaletteRole {
            name: "Error",
            rgb: t.error,
            on_rgb: t.on_error,
            shape: "gem",
        },
    ]
}

fn paint_palette_header(
    canvas: &mut Canvas,
    style: &Style,
    inst: &WidgetInstance,
    ctx: &PaintContext<'_>,
) {
    let x = canvas.w - canvas.u(39.0);
    let size = canvas.u(29.0);
    let hot = ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action == Some(WidgetAction::OpenPalette);
    let growth = if hot {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    };
    let face = size * (0.9 + 0.1 * growth);
    let cy = canvas.u(21.0);
    let cx = x + size * 0.5;
    canvas.rect(
        cx - face * 0.5,
        cy - face * 0.5,
        face,
        face,
        canvas.u(10.0),
        rgba(ctx.theme.secondary_container, 0.7 + 0.3 * growth),
    );
    canvas.icon_centered(
        "colorize",
        cx,
        cy,
        canvas.u(15.0),
        rgba(ctx.theme.on_secondary_container, 1.0),
        1.0,
    );
    canvas.widget_target(WidgetAction::OpenPalette, x, cy - size * 0.5, size, size);

    canvas.icon(
        "palette",
        canvas.u(18.0),
        canvas.u(12.0),
        canvas.u(18.0),
        style.accent,
        1.0,
    );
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

fn paint_palette_swatches(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    paint_palette_header(canvas, style, inst, ctx);
    let roles = palette_roles(ctx);
    // Lucid grid: 12dp side margins, 2dp spacing, blob `d` from the cell
    // minus the caption column under it.
    let grid_x = canvas.u(12.0);
    let grid_y = canvas.u(42.0);
    let grid_w = canvas.w - grid_x * 2.0;
    let grid_h = (canvas.h - grid_y - canvas.u(12.0)).max(1.0);
    let cols = 3usize;
    let rows = 2usize;
    let cell_w = (grid_w - canvas.u(2.0) * (cols as f32 - 1.0)) / cols as f32;
    let cell_h = (grid_h - canvas.u(2.0) * (rows as f32 - 1.0)) / rows as f32;
    let here = ctx.hovered_uid == Some(inst.uid.as_str());
    for (i, role) in roles.iter().enumerate() {
        let col = (i % cols) as f32;
        let row = (i / cols) as f32;
        let x = grid_x + col * (cell_w + canvas.u(2.0));
        let y = grid_y + row * (cell_h + canvas.u(2.0));
        let d = (cell_w - canvas.u(16.0))
            .min(
                cell_h
                    - if inst.opts.show_hex {
                        canvas.u(34.0)
                    } else {
                        canvas.u(20.0)
                    },
            )
            .max(1.0);
        let cx = x + cell_w * 0.5;
        let cy = y + d * 0.5 + canvas.u(4.0);
        let hot = here && ctx.hovered_action == Some(WidgetAction::PaletteCopy(i));
        let prog = if hot {
            clamp01(ctx.hover_progress)
        } else {
            0.0
        };
        // Hover turns the blob 20 degrees (Lucid behaviour on rotation);
        // the "Aa" label counter-turns in QML — text rotation is not in
        // the draw list, so the label stays upright.
        paint_shape(
            canvas,
            shape_from_id(role.shape),
            cx,
            cy,
            d,
            20.0 * prog,
            rgba(role.rgb, 1.0),
        );
        canvas.text_at(
            cx,
            cy,
            "Aa",
            canvas.u(11.0),
            640,
            rgba(role.on_rgb, 1.0),
            TextAnchor::Center,
            None,
        );
        let cap_y = cy + d * 0.5 + canvas.u(6.0);
        canvas.text_at(
            cx,
            cap_y,
            role.name,
            canvas.u(11.0),
            520,
            style.ink,
            TextAnchor::Center,
            Some(cell_w),
        );
        if inst.opts.show_hex {
            canvas.tabular_text_at(
                cx,
                cap_y + canvas.u(13.0),
                rgb_to_hex(role.rgb).to_uppercase(),
                canvas.u(11.0),
                520,
                style.faint,
                TextAnchor::Center,
                None,
            );
        }
        canvas.widget_target(WidgetAction::PaletteCopy(i), x, y, cell_w, cell_h);
    }
}

fn paint_palette_ramp(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    paint_palette_header(canvas, style, inst, ctx);
    let primary = ctx.theme.primary;
    let margin = canvas.u(14.0);
    let top = canvas.u(48.0);
    let bar_h = (canvas.h - top - margin).max(1.0);
    let spacing = canvas.u(3.0);
    let n = PALETTE_TONES.len() as f32;
    let seg_w = ((canvas.w - margin * 2.0) - spacing * (n - 1.0)) / n;
    let here = ctx.hovered_uid == Some(inst.uid.as_str());
    for (i, tone) in PALETTE_TONES.iter().enumerate() {
        let rgb = lucid_at_tone(primary, *tone);
        let x = margin + i as f32 * (seg_w + spacing);
        let hot = here && ctx.hovered_action == Some(WidgetAction::PaletteCopy(100 + i));
        let prog = if hot {
            clamp01(ctx.hover_progress)
        } else {
            0.0
        };
        // Hover swells the stop slightly (Lucid scale 1.06).
        let grow = 1.0 + 0.06 * prog;
        let (w2, h2) = ((seg_w * grow).max(1.0), (bar_h * grow).max(1.0));
        let cx = x + seg_w * 0.5;
        let cy = top + bar_h * 0.5;
        let radii = [
            if i == 0 {
                canvas.u(16.0)
            } else {
                canvas.u(5.0)
            },
            if i as u32 == PALETTE_TONES.len() as u32 - 1 {
                canvas.u(16.0)
            } else {
                canvas.u(5.0)
            },
            if i as u32 == PALETTE_TONES.len() as u32 - 1 {
                canvas.u(16.0)
            } else {
                canvas.u(5.0)
            },
            if i == 0 {
                canvas.u(16.0)
            } else {
                canvas.u(5.0)
            },
        ];
        canvas.rect_radii(cx - w2 * 0.5, cy - h2 * 0.5, w2, h2, radii, rgba(rgb, 1.0));
        // Tone number inside the foot of the stop; showHex does not gate it.
        let label_color = if *tone > 55.0 {
            [0.0, 0.0, 0.0, 0.7]
        } else {
            [1.0, 1.0, 1.0, 0.8]
        };
        canvas.tabular_text_at(
            cx,
            top + bar_h - canvas.u(8.0) - canvas.u(7.0),
            format!("{}", tone.round() as i64),
            canvas.u(11.0),
            560,
            label_color,
            TextAnchor::Center,
            None,
        );
        canvas.widget_target(WidgetAction::PaletteCopy(100 + i), x, top, seg_w, bar_h);
    }
    let _ = (inst, style);
}

fn paint_palette_scheme(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    paint_palette_header(canvas, style, inst, ctx);
    let t = ctx.theme;
    let families: [(&str, [u8; 3]); 4] = [
        ("Primary", t.primary),
        ("Secondary", lucid_secondary(t)),
        (
            "Tertiary",
            lucid_tertiary(t, lucid_tone_of(t.surface) > 50.0),
        ),
        ("Error", t.error),
    ];
    let margin = canvas.u(14.0);
    let spacing = canvas.u(8.0);
    let col_w = ((canvas.w - margin * 2.0) - spacing * (families.len() as f32 - 1.0))
        / families.len() as f32;
    let label_y = canvas.u(50.0);
    let chips_top = label_y + canvas.u(16.0);
    let chip_h = (((canvas.h - chips_top - margin) - canvas.u(2.0) * 4.0)
        / PALETTE_SCHEME_STEPS.len() as f32)
        .max(1.0);
    let here = ctx.hovered_uid == Some(inst.uid.as_str());
    let rows = PALETTE_SCHEME_STEPS.len();
    for (fi, (name, seed)) in families.iter().enumerate() {
        let x = margin + fi as f32 * (col_w + spacing);
        canvas.text_at(
            x,
            label_y,
            *name,
            canvas.u(11.0),
            520,
            style.dim,
            TextAnchor::Start,
            Some(col_w),
        );
        for (si, tone) in PALETTE_SCHEME_STEPS.iter().enumerate() {
            let rgb = lucid_at_tone(*seed, *tone);
            let y = chips_top + si as f32 * (chip_h + canvas.u(2.0));
            let top_r = if si == 0 {
                canvas.u(12.0)
            } else {
                canvas.u(3.0)
            };
            let bot_r = if si == rows - 1 {
                canvas.u(12.0)
            } else {
                canvas.u(3.0)
            };
            canvas.rect_radii(
                x,
                y,
                col_w.max(1.0),
                chip_h,
                [top_r, top_r, bot_r, bot_r],
                rgba(rgb, 1.0),
            );
            let id = 200 + fi * 8 + si;
            if inst.opts.show_hex
                && here
                && ctx.hovered_action == Some(WidgetAction::PaletteCopy(id))
            {
                let label_color = if *tone > 55.0 {
                    [0.0, 0.0, 0.0, 0.72]
                } else {
                    [1.0, 1.0, 1.0, 0.85]
                };
                canvas.tabular_text_at(
                    x + col_w * 0.5,
                    y + chip_h * 0.5,
                    rgb_to_hex(rgb).to_uppercase(),
                    canvas.u(11.0),
                    560,
                    label_color,
                    TextAnchor::Center,
                    Some(col_w),
                );
            }
            canvas.widget_target(
                WidgetAction::PaletteCopy(id),
                x,
                y,
                col_w,
                chip_h + canvas.u(2.0),
            );
        }
    }
}

pub fn paint_palette(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "ramp" => paint_palette_ramp(canvas, inst, style, ctx),
        "scheme" => paint_palette_scheme(canvas, inst, style, ctx),
        _ => paint_palette_swatches(canvas, inst, style, ctx),
    }
}
