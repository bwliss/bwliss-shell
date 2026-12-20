// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Fetch widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

fn fetch_swatches(canvas: &mut Canvas, ctx: &PaintContext<'_>, x: f32, y: f32, w: f32) {
    let t = ctx.theme;
    let colors = [
        t.primary,
        t.secondary,
        t.tertiary,
        t.error,
        t.primary_container,
        t.secondary_container,
        t.tertiary_container,
        t.surface_container_highest,
    ];
    let n = colors.len() as f32;
    let sw = (w / n).max(1.0);
    let h = canvas.u(12.0);
    for (i, rgb) in colors.iter().enumerate() {
        canvas.rect(x + i as f32 * sw, y, (sw - canvas.u(2.0)).max(1.0), h, canvas.u(3.0), rgba(*rgb, 1.0));
    }
}

fn paint_fetch_card(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let info = ctx.data.fetch.clone().unwrap_or_else(FetchInfo::sample);
    let pad = canvas.u(18.0);
    // Bwliss mark: accent ring with star, in place of Lucid's LucidaMark.
    let mark_d = canvas.u(46.0);
    let mx = pad + mark_d * 0.5;
    let my = pad + canvas.u(4.0) + mark_d * 0.5;
    canvas.items.push(DrawItem::Rect {
        x: pad,
        y: pad + canvas.u(4.0),
        w: mark_d,
        h: mark_d,
        radii: [mark_d * 0.5; 4],
        fill: CLEAR,
        border: Some((2.0, style.accent)),
    });
    canvas.text_at(mx, my, "B", mark_d * 0.52, 700, style.ink, TextAnchor::Center, None);
    let user_host = format!("{}@{}", info.user, info.host);
    canvas.text_at(
        pad + mark_d + canvas.u(14.0),
        pad + canvas.u(22.0),
        user_host,
        canvas.u(16.0),
        640,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - mark_d - canvas.u(14.0)),
    );
    canvas.text_at(
        pad + mark_d + canvas.u(14.0),
        pad + canvas.u(42.0),
        format!("Bwliss on {}", if info.os.is_empty() { "Linux" } else { &info.os }),
        canvas.u(12.5),
        520,
        style.dim,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - mark_d - canvas.u(14.0)),
    );
    let rows = info.rows();
    let mut y = pad + mark_d + canvas.u(20.0);
    for (icon, key, value) in rows.iter().skip(1) {
        canvas.icon_centered(icon, pad + canvas.u(9.0), y, canvas.u(16.0), style.accent, 1.0);
        canvas.text_at(pad + canvas.u(24.0), y, *key, canvas.u(13.0), 560, style.dim, TextAnchor::Start, Some(canvas.u(80.0)));
        canvas.text_at(
            pad + canvas.u(108.0),
            y,
            value.clone(),
            canvas.u(13.0),
            560,
            style.ink,
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0 - canvas.u(108.0)),
        );
        y += canvas.u(24.0);
    }
    fetch_swatches(canvas, ctx, pad, canvas.h - canvas.u(24.0), canvas.w - pad * 2.0);
}

fn paint_fetch_terminal(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = inst;
    let info = ctx.data.fetch.clone().unwrap_or_else(FetchInfo::sample);
    let pad = canvas.u(18.0);
    let rows = info.rows();
    let lh = line_height(canvas.u(14.0));
    let mut y = pad + canvas.u(6.0);
    canvas.text_at(
        pad,
        y,
        format!("{}@{} ~ $ bwliss-fetch", info.user, info.host),
        canvas.u(13.5),
        560,
        style.accent,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0),
    );
    y += lh + canvas.u(8.0);
    for (i, (_icon, key, value)) in rows.iter().enumerate() {
        if y + lh > canvas.h - canvas.u(36.0) {
            break;
        }
        let line_y = y + lh * 0.5;
        canvas.text_at(pad, line_y, format!("{key}:"), canvas.u(13.0), 560, style.accent, TextAnchor::Start, Some(canvas.u(110.0)));
        canvas.text_at(pad + canvas.u(116.0), line_y, value.clone(), canvas.u(13.0), 560, style.ink, TextAnchor::Start, Some(canvas.w - pad * 2.0 - canvas.u(116.0)));
        let _ = i;
        y += lh;
    }
    fetch_swatches(canvas, ctx, pad, canvas.h - canvas.u(22.0), canvas.w - pad * 2.0);
}

pub fn paint_fetch(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    if inst.variant == "terminal" {
        paint_fetch_terminal(canvas, inst, style, ctx);
    } else {
        paint_fetch_card(canvas, inst, style, ctx);
    }
}
