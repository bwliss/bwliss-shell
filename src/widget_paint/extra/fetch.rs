// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Fetch widget kind (extracted from `extra.rs`).
//!
//! Card follows Lucid `FetchWidget.qml`: Bwliss mark + who-you-are head,
//! labelled rows in a 70dp key column, fixed-size swatch chips at the
//! foot. Terminal prints a prompt, user@host, a rule and inline
//! `Key: value` rows (mono is not expressible in the draw list yet, so
//! terminal text uses the sans family at mono sizes).

use super::*;

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

fn fetch_colors(ctx: &PaintContext<'_>) -> [[u8; 3]; 8] {
    let t = ctx.theme;
    [
        t.primary,
        t.secondary,
        t.tertiary,
        t.error,
        t.primary_container,
        t.secondary_container,
        t.tertiary_container,
        t.surface_container_highest,
    ]
}

fn paint_fetch_card(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let info = ctx.data.fetch.clone().unwrap_or_else(FetchInfo::sample);
    let pad = canvas.u(18.0);
    // Bwliss mark: accent ring with star, in place of Lucid's LucidaMark.
    let mark_d = canvas.u(46.0);
    let mx = pad + mark_d * 0.5;
    let my = pad + mark_d * 0.5;
    canvas.items.push(DrawItem::Rect {
        x: pad,
        y: pad,
        w: mark_d,
        h: mark_d,
        radii: [mark_d * 0.5; 4],
        fill: CLEAR,
        border: Some((2.0, style.accent)),
    });
    canvas.text_at(
        mx,
        my,
        "B",
        mark_d * 0.52,
        700,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let col_x = pad + mark_d + canvas.u(14.0);
    let user_host = format!("{}@{}", info.user, info.host);
    let title_size = canvas.u(16.0);
    let sub_size = canvas.u(12.0);
    let col_h = line_height(title_size) - canvas.u(3.0) + line_height(sub_size);
    let col_top = pad + (mark_d - col_h) * 0.5;
    let max_w = (canvas.w - pad - col_x).max(1.0);
    canvas.text_at(
        col_x,
        col_top + line_height(title_size) * 0.5,
        user_host,
        title_size,
        640,
        style.ink,
        TextAnchor::Start,
        Some(max_w),
    );
    canvas.text_at(
        col_x,
        col_top + line_height(title_size) - canvas.u(3.0) + line_height(sub_size) * 0.5,
        format!(
            "Bwliss on {}",
            if info.os.is_empty() {
                "Linux"
            } else {
                &info.os
            }
        ),
        sub_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some(max_w),
    );
    // Labelled rows: 16dp icon, 70dp key column, value after it.
    let rows = info.rows();
    let mut y = pad + mark_d + canvas.u(14.0);
    let key_x = pad + canvas.u(16.0) + canvas.u(10.0);
    let val_x = key_x + canvas.u(70.0);
    let row_h = canvas.u(20.0);
    for (icon, key, value) in rows.iter().skip(1) {
        if y + row_h > canvas.h - canvas.u(18.0) - canvas.u(14.0) - canvas.u(5.0) {
            break;
        }
        let cy = y + row_h * 0.5;
        canvas.icon_centered(
            icon,
            pad + canvas.u(8.0),
            cy,
            canvas.u(16.0),
            style.accent,
            1.0,
        );
        canvas.text_at(
            key_x,
            cy,
            *key,
            canvas.u(14.0),
            560,
            style.dim,
            TextAnchor::Start,
            Some(canvas.u(70.0)),
        );
        canvas.text_at(
            val_x,
            cy,
            value.clone(),
            canvas.u(14.0),
            520,
            style.ink,
            TextAnchor::Start,
            Some((canvas.w - pad - val_x).max(1.0)),
        );
        y += row_h + canvas.u(5.0);
    }
    // Swatches: fixed 22x14 chips, 4dp spacing, end radii 7 / inner 3,
    // anchored left at the foot of the 18dp margin box.
    let colors = fetch_colors(ctx);
    let sw_w = canvas.u(22.0);
    let sw_h = canvas.u(14.0);
    let sy = canvas.h - pad - sw_h;
    for (i, rgb) in colors.iter().enumerate() {
        let x = pad + i as f32 * (sw_w + canvas.u(4.0));
        let r_end = canvas.u(7.0);
        let r_in = canvas.u(3.0);
        let first = i == 0;
        let last = i + 1 == colors.len();
        canvas.rect_radii(
            x,
            sy,
            sw_w,
            sw_h,
            [
                if first { r_end } else { r_in },
                if last { r_end } else { r_in },
                if last { r_end } else { r_in },
                if first { r_end } else { r_in },
            ],
            rgba(*rgb, 1.0),
        );
    }
}

fn paint_fetch_terminal(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let _ = inst;
    let info = ctx.data.fetch.clone().unwrap_or_else(FetchInfo::sample);
    let pad = canvas.u(16.0);
    let size = canvas.u(13.0);
    let lh = line_height(size);
    let mut y = pad + lh * 0.5;
    // Prompt: accent ❯ + dim command name.
    let prompt = "❯";
    canvas.text_at(
        pad,
        y,
        prompt,
        size,
        560,
        style.accent,
        TextAnchor::Start,
        None,
    );
    let px = pad + text_width(prompt, size, 560) + text_width(" ", size, 560);
    canvas.text_at(
        px,
        y,
        "bwliss-fetch",
        size,
        560,
        style.dim,
        TextAnchor::Start,
        None,
    );
    y += lh + canvas.u(2.0) + canvas.u(6.0);
    let user_host = format!("{}@{}", info.user, info.host);
    canvas.text_at(
        pad,
        y + lh * 0.5,
        user_host.clone(),
        size,
        700,
        style.accent,
        TextAnchor::Start,
        None,
    );
    y += lh;
    let sep_len = user_host.chars().count().max(4);
    canvas.text_at(
        pad,
        y + lh * 0.5,
        "─".repeat(sep_len),
        size,
        520,
        style.faint,
        TextAnchor::Start,
        None,
    );
    y += lh;
    let rows = info.rows();
    for (_icon, key, value) in rows.iter() {
        if y + lh > canvas.h - pad - canvas.u(12.0) - canvas.u(6.0) {
            break;
        }
        let line_y = y + lh * 0.5;
        let key_text = format!("{key}:");
        canvas.text_at(
            pad,
            line_y,
            key_text.clone(),
            size,
            700,
            style.accent,
            TextAnchor::Start,
            None,
        );
        let vx = pad + text_width(&key_text, size, 700) + text_width(" ", size, 520);
        canvas.text_at(
            vx,
            line_y,
            value.clone(),
            size,
            520,
            style.ink,
            TextAnchor::Start,
            Some((canvas.w - pad - vx).max(1.0)),
        );
        y += lh + canvas.u(2.0);
    }
    // Swatches: 20x12 squares, no spacing, at the foot.
    let colors = fetch_colors(ctx);
    let sy = canvas.h - pad - canvas.u(12.0);
    for (i, rgb) in colors.iter().enumerate() {
        canvas.rect(
            pad + i as f32 * canvas.u(20.0),
            sy,
            canvas.u(20.0),
            canvas.u(12.0),
            0.0,
            rgba(*rgb, 1.0),
        );
    }
}

pub fn paint_fetch(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    if inst.variant == "terminal" {
        paint_fetch_terminal(canvas, inst, style, ctx);
    } else {
        paint_fetch_card(canvas, inst, style, ctx);
    }
}
