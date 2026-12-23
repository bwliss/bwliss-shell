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
    let accent_rgb: [u8; 3] = style.accent[..3]
        .iter()
        .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect::<Vec<u8>>()
        .try_into()
        .unwrap_or([255, 255, 255]);
    let accent_tone = lucid_tone_of(accent_rgb);
    let tint_at = |index: usize| -> Rgba {
        let base = match opts.tint {
            VisualiserTint::Mono => with_alpha(WHITE, 0.92),
            VisualiserTint::Gradient => {
                let t = index as f32 / (count.saturating_sub(1).max(1)) as f32;
                let a = style.accent;
                let b = style.tertiary;
                // Lucid pins the gradient to the accent's tone so the
                // ramp does not drift brighter/darker than the accent.
                let mixed = mix(a, b, t);
                let mixed_rgb: [u8; 3] = mixed[..3]
                    .iter()
                    .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
                    .collect::<Vec<u8>>()
                    .try_into()
                    .unwrap_or(accent_rgb);
                rgba(lucid_at_tone(mixed_rgb, accent_tone), a[3])
            }
            VisualiserTint::Accent => style.accent,
        };
        if opts.frost {
            // Lucid draws the bars at 0.55 opacity over the frost glass.
            mul_alpha(base, 0.55)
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
            // Horizontal gradient fill (Lucid stops .34/.30/.20),
            // approximated with 16 vertical slices under the curve.
            let y_at_x = |x: f32| -> f32 {
                if x <= line[0].0 {
                    return line[0].1;
                }
                for pair in line.windows(2) {
                    let (x0, y0) = pair[0];
                    let (x1, y1) = pair[1];
                    if x <= x1 {
                        let t = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.0 };
                        return y0 + (y1 - y0) * t.clamp(0.0, 1.0);
                    }
                }
                line[line.len() - 1].1
            };
            for slice in 0..16usize {
                let frac0 = slice as f32 / 16.0;
                let frac1 = (slice + 1) as f32 / 16.0;
                let x0 = canvas.w * frac0;
                let x1 = canvas.w * frac1;
                let frac = (frac0 + frac1) * 0.5;
                let alpha = if frac < 0.55 {
                    0.34 + (0.30 - 0.34) * (frac / 0.55)
                } else {
                    0.30 + (0.20 - 0.30) * ((frac - 0.55) / 0.45)
                };
                let base = tint_at(((count - 1) as f32 * frac).round() as usize);
                let fill = [base[0], base[1], base[2], alpha * base[3]];
                canvas.polygon(
                    vec![(x0, y_at_x(x0)), (x1, y_at_x(x1)), (x1, edge), (x0, edge)],
                    fill,
                    None,
                );
            }
            let mid = tint_at(count / 2);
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

