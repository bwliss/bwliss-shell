// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Photo widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Photo
// ---------------------------------------------------------------------------

fn current_photo<'a>(inst: &WidgetInstance, ctx: &PaintContext<'a>) -> Option<&'a PhotoItem> {
    let count = ctx.data.photos.len();
    if count == 0 {
        return None;
    }
    if let Some((_, index)) = ctx
        .photo_overrides
        .iter()
        .find(|(uid, _)| uid == &inst.uid)
    {
        return ctx.data.photos.get(index % count);
    }
    let now_secs = ctx.data.now.naive_unix_seconds();
    let pick = photo_pick(count, now_secs, inst.opts.photo_every_mins);
    ctx.data.photos.get(pick)
}

fn paint_photo_empty(canvas: &mut Canvas, style: &Style) {
    canvas.rect(0.0, 0.0, canvas.w, canvas.h, canvas.u(28.0), with_alpha(style.ink, 0.06));
    canvas.icon_centered("photo_library", canvas.w * 0.5, canvas.h * 0.44, canvas.u(36.0), style.faint, 1.0);
    canvas.text_at(canvas.w * 0.5, canvas.h * 0.64, "No pictures found", canvas.u(13.5), 560, style.dim, TextAnchor::Center, None);
}

fn photo_image(canvas: &mut Canvas, x: f32, y: f32, w: f32, h: f32, source: &str, corner: f32) {
    canvas.items.push(DrawItem::Image {
        x,
        y,
        w,
        h,
        source: source.to_string(),
        shape: None,
        corner,
        alpha: 1.0,
    });
}

pub fn paint_photo(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let photo = current_photo(inst, ctx);
    let Some(photo) = photo else {
        paint_photo_empty(canvas, style);
        return;
    };
    let source = photo.path.to_string_lossy().to_string();
    match inst.variant.as_str() {
        "shape" => {
            canvas.items.push(DrawItem::Image {
                x: 0.0,
                y: 0.0,
                w: canvas.w,
                h: canvas.h,
                source,
                shape: Some(inst.opts.shape.clone()),
                corner: 0.0,
                alpha: 1.0,
            });
        }
        "polaroid" => {
            canvas.rect(0.0, 0.0, canvas.w, canvas.h, canvas.u(10.0), [0.97, 0.97, 0.96, 1.0]);
            let inset = canvas.u(12.0);
            let bottom = canvas.u(44.0);
            photo_image(canvas, inset, inset, canvas.w - inset * 2.0, canvas.h - inset - bottom, &source, canvas.u(4.0));
            let label = photo_date_label(photo.modified_secs);
            if !label.is_empty() {
                canvas.text_at(
                    canvas.w * 0.5,
                    canvas.h - bottom * 0.5,
                    label,
                    canvas.u(13.0),
                    520,
                    [0.25, 0.25, 0.27, 1.0],
                    TextAnchor::Center,
                    Some(canvas.w - inset * 2.0),
                );
            }
        }
        _ => {
            photo_image(canvas, 0.0, 0.0, canvas.w, canvas.h, &source, canvas.u(28.0));
            if inst.opts.photo_show_date {
                let label = photo_date_label(photo.modified_secs);
                if !label.is_empty() {
                    let chip_w = text_width(&label, canvas.u(12.0), 560) + canvas.u(20.0);
                    let chip_h = canvas.u(24.0);
                    let x = canvas.u(12.0);
                    let y = canvas.h - chip_h - canvas.u(12.0);
                    canvas.rect(x, y, chip_w, chip_h, chip_h * 0.5, [0.0, 0.0, 0.0, 0.45]);
                    canvas.text_at(x + chip_w * 0.5, y + chip_h * 0.5, label, canvas.u(12.0), 560, WHITE, TextAnchor::Center, None);
                }
            }
        }
    }
    canvas.widget_target(WidgetAction::PhotoNext, 0.0, 0.0, canvas.w, canvas.h);
}

