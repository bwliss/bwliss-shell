// SPDX-License-Identifier: LicenseRef-Unknown
//! Visualiser widget painting.

use super::*;

// ---------------------------------------------------------------------------
// Visualiser
// ---------------------------------------------------------------------------

pub fn paint_visualiser(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let opts = &inst.opts;
    let data = &ctx.data.visualiser;
    let count = visualiser_bar_count(canvas.w, opts.density);
    if count == 0 {
        return;
    }
    let levels = fold_visualiser_levels(&data.levels, count);
    let tint_at = |index: usize| -> Rgba {
        let base = match opts.tint {
            VisualiserTint::Mono => with_alpha(WHITE, 0.92),
            VisualiserTint::Gradient => {
                let t = index as f32 / (count.saturating_sub(1).max(1)) as f32;
                let a = style.accent;
                let b = style.tertiary;
                // Keep the ramp at the accent's role and alpha.
                with_alpha(mix(a, b, t), a[3])
            }
            VisualiserTint::Accent => style.accent,
        };
        if opts.frost {
            mul_alpha(base, 0.62)
        } else {
            base
        }
    };

    if inst.variant == "wave" {
        let mut line = Vec::with_capacity(count);
        let base_y = if opts.flip { 0.0 } else { canvas.h };
        let dir = if opts.flip { 1.0 } else { -1.0 };
        for (i, level) in levels.iter().enumerate() {
            let x = if count <= 1 {
                0.0
            } else {
                i as f32 / (count - 1) as f32 * canvas.w
            };
            let amp = clamp01(*level) * (canvas.h - 4.0);
            let y = base_y + dir * amp.max(2.0);
            line.push((x, y));
        }
        if line.len() >= 2 {
            let edge = if opts.flip { -3.0 } else { canvas.h + 3.0 };
            let mut area = line.clone();
            area.push((canvas.w, edge));
            area.push((0.0, edge));
            let mid = tint_at(count / 2);
            canvas.polygon(area, with_alpha(mid, 0.30 * mid[3].max(0.35)), None);
            canvas.items.push(DrawItem::Polyline {
                points: line,
                width: 2.0,
                color: mid,
                closed: false,
                fill: None,
                fallback: None,
            });
        }
        return;
    }

    let slot = canvas.w / count as f32;
    let gap = (slot * opts.density.gap_ratio()).max(1.0);
    let min_bar = canvas
        .u(2.0)
        .max((slot - gap).min(canvas.h * 0.045))
        .max(1.0);
    for (index, level) in levels.iter().enumerate() {
        let bar_h = min_bar.max(clamp01(*level) * canvas.h);
        let left = (index as f32 * slot + gap * 0.5).round();
        let right = (((index + 1) as f32 * slot - gap * 0.5).round()).max(left + 1.0);
        let span = (right - left).max(1.0);
        let y = match inst.variant.as_str() {
            "mirror" => (canvas.h - bar_h) * 0.5,
            _ if opts.flip => 0.0,
            _ => canvas.h - bar_h,
        };
        let radius = if opts.rounded {
            bar_h.min(span) * 0.5
        } else {
            0.0
        };
        canvas.rect(left, y, span, bar_h, radius, tint_at(index));
    }
}

