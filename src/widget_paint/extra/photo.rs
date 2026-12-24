// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Photo widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `PhotoWidget.qml`: full-bleed frame clipped to the
//! card corner with a 300ms crossfade on rotation and a translucent date
//! chip; a centred square shape cut straight on the wallpaper; and a
//! polaroid print (faint ink wash, date caption under it).

use super::*;

// ---------------------------------------------------------------------------
// Photo
// ---------------------------------------------------------------------------

fn current_photo<'a>(inst: &WidgetInstance, ctx: &PaintContext<'a>) -> Option<&'a PhotoItem> {
    let count = ctx.data.photos.len();
    if count == 0 {
        return None;
    }
    if let Some((_, index)) = ctx.photo_overrides.iter().find(|(uid, _)| uid == &inst.uid) {
        return ctx.data.photos.get(index % count);
    }
    let now_secs = ctx.data.now.naive_unix_seconds();
    let pick = photo_pick(count, now_secs, inst.opts.photo_every_mins);
    ctx.data.photos.get(pick)
}

/// Previous photo during the 300ms crossfade after a rotation boundary,
/// with the incoming alpha. `None` when settled (or when the user just
/// clicked to the next frame via an override).
fn photo_crossfade<'a>(
    inst: &WidgetInstance,
    ctx: &PaintContext<'a>,
) -> Option<(&'a PhotoItem, f32)> {
    let count = ctx.data.photos.len();
    let every = inst.opts.photo_every_mins;
    if count < 2 || every == 0 {
        return None;
    }
    if ctx.photo_overrides.iter().any(|(uid, _)| uid == &inst.uid) {
        return None;
    }
    let step_ms = u64::from(every) * 60_000;
    let now_ms = if ctx.data.frame_ms > 0 {
        ctx.data.frame_ms
    } else {
        (ctx.data.now.naive_unix_seconds().max(0) as u64) * 1000
    };
    let spent = now_ms % step_ms;
    if spent >= 300 {
        return None;
    }
    let now_secs = ctx.data.now.naive_unix_seconds();
    let cur = photo_pick(count, now_secs, every);
    let step = (now_secs.max(0) as u64) / (u64::from(every) * 60);
    let prev = ((step + count as u64 - 1) % count as u64) as usize;
    if prev == cur {
        return None;
    }
    ctx.data.photos.get(prev).map(|p| (p, spent as f32 / 300.0))
}

fn paint_photo_empty(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style) {
    // Centred column: glyph over a wrapped "No pictures in {folder}".
    let icon_d = canvas.u(30.0);
    let text_size = canvas.u(12.0);
    let folder_text = crate::widgets::photo_folder(&inst.opts.photo_source)
        .map(|p| {
            let s = p.to_string_lossy().to_string();
            match std::env::var_os("HOME") {
                Some(home) => {
                    let home = home.to_string_lossy().to_string();
                    s.strip_prefix(&home)
                        .map(|rest| format!("~{rest}"))
                        .unwrap_or(s)
                }
                None => s,
            }
        })
        .unwrap_or_else(|| "Pictures".to_string());
    let text = format!("No pictures in {folder_text}");
    let avail_w = (canvas.w - canvas.u(32.0)).max(1.0);
    let lines = wrap_text(&text, text_size, 520, avail_w);
    let col_h = icon_d + canvas.u(6.0) + line_height(text_size) * lines.len().max(1) as f32;
    let top = ((canvas.h - col_h) * 0.5).max(0.0);
    canvas.icon_centered(
        "photo_library",
        canvas.w * 0.5,
        top + icon_d * 0.5,
        icon_d,
        style.faint,
        1.0,
    );
    let mut y = top + icon_d + canvas.u(6.0) + line_height(text_size) * 0.5;
    for line in &lines {
        canvas.text_at(
            canvas.w * 0.5,
            y,
            line.clone(),
            text_size,
            520,
            style.dim,
            TextAnchor::Center,
            Some(avail_w),
        );
        y += line_height(text_size);
    }
}

fn photo_image(
    canvas: &mut Canvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    source: &str,
    shape: Option<String>,
    corner: f32,
    alpha: f32,
) {
    canvas.items.push(DrawItem::Image {
        x,
        y,
        w,
        h,
        source: source.to_string(),
        shape,
        corner,
        alpha,
    });
}

fn card_corner(canvas: &Canvas) -> f32 {
    if canvas.radius > 0.0 {
        canvas.radius
    } else {
        canvas.u(28.0)
    }
}

pub fn paint_photo(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let photo = current_photo(inst, ctx);
    let Some(photo) = photo else {
        paint_photo_empty(canvas, inst, style);
        return;
    };
    let source = photo.path.to_string_lossy().to_string();
    let fade = photo_crossfade(inst, ctx);
    match inst.variant.as_str() {
        "shape" => {
            // Centred square cut, straight on the wallpaper, with a
            // surface fallback under the image.
            let side = canvas.w.min(canvas.h).max(1.0);
            let x = (canvas.w - side) * 0.5;
            let y = (canvas.h - side) * 0.5;
            let shape_name = inst.opts.shape.clone();
            paint_shape(
                canvas,
                shape_from_id(&shape_name),
                x + side * 0.5,
                y + side * 0.5,
                side,
                0.0,
                rgba(ctx.theme.surface_container_highest, 1.0),
            );
            if let Some((prev, alpha)) = fade {
                let prev_source = prev.path.to_string_lossy().to_string();
                photo_image(
                    canvas,
                    x,
                    y,
                    side,
                    side,
                    &prev_source,
                    Some(shape_name.clone()),
                    0.0,
                    1.0 - alpha,
                );
            }
            photo_image(
                canvas,
                x,
                y,
                side,
                side,
                &source,
                Some(shape_name),
                0.0,
                1.0,
            );
        }
        "polaroid" => {
            // Print card with a faint ink wash (the card shows through),
            // date caption in ink under it. No crossfade geometry here
            // beyond the incoming fade subtracted below.
            let margin = canvas.u(12.0);
            let strip = canvas.u(34.0);
            let print_h = (canvas.h - margin * 2.0 - strip).max(1.0);
            canvas.rect(
                margin,
                margin,
                canvas.w - margin * 2.0,
                print_h,
                canvas.u(10.0),
                with_alpha(style.ink, 0.06),
            );
            if let Some((prev, alpha)) = fade {
                let prev_source = prev.path.to_string_lossy().to_string();
                photo_image(
                    canvas,
                    margin,
                    margin,
                    canvas.w - margin * 2.0,
                    print_h,
                    &prev_source,
                    None,
                    canvas.u(10.0),
                    1.0 - alpha,
                );
            }
            photo_image(
                canvas,
                margin,
                margin,
                canvas.w - margin * 2.0,
                print_h,
                &source,
                None,
                canvas.u(10.0),
                1.0,
            );
            let label = photo_date_label(photo.modified_secs);
            if !label.is_empty() {
                let cap_y = margin + print_h + canvas.u(6.0) + line_height(canvas.u(14.0)) * 0.5;
                canvas.text_at(
                    canvas.w * 0.5,
                    cap_y,
                    label,
                    canvas.u(14.0),
                    520,
                    style.ink,
                    TextAnchor::Center,
                    Some(canvas.w - margin * 2.0),
                );
            }
        }
        _ => {
            // Frame: full-bleed, card-corner clip, faint wash behind,
            // translucent date chip at the bottom-left.
            let corner = card_corner(canvas);
            canvas.rect(
                0.0,
                0.0,
                canvas.w,
                canvas.h,
                corner,
                with_alpha(style.ink, 0.06),
            );
            if let Some((prev, alpha)) = fade {
                let prev_source = prev.path.to_string_lossy().to_string();
                photo_image(
                    canvas,
                    0.0,
                    0.0,
                    canvas.w,
                    canvas.h,
                    &prev_source,
                    None,
                    corner,
                    1.0 - alpha,
                );
            }
            photo_image(
                canvas, 0.0, 0.0, canvas.w, canvas.h, &source, None, corner, 1.0,
            );
            if inst.opts.photo_show_date {
                let label = photo_date_label(photo.modified_secs);
                if !label.is_empty() {
                    let chip_w = text_width(&label, canvas.u(12.0), 560) + canvas.u(20.0);
                    let chip_h = canvas.u(26.0);
                    let x = canvas.u(12.0);
                    let y = canvas.h - chip_h - canvas.u(12.0);
                    canvas.rect(
                        x,
                        y,
                        chip_w,
                        chip_h,
                        chip_h * 0.5,
                        with_alpha(style.card_fill, 0.78),
                    );
                    canvas.text_at(
                        x + chip_w * 0.5,
                        y + chip_h * 0.5,
                        label,
                        canvas.u(12.0),
                        560,
                        style.ink,
                        TextAnchor::Center,
                        None,
                    );
                }
            }
        }
    }
    canvas.widget_target(WidgetAction::PhotoNext, 0.0, 0.0, canvas.w, canvas.h);
}
