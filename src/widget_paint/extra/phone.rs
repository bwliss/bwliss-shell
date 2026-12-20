// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the KDE Connect / phone widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Phone (KDE Connect)
// ---------------------------------------------------------------------------

fn phone_actions(inst: &WidgetInstance) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if inst.opts.show_share {
        out.push(("share", "upload_file"));
    }
    if inst.opts.show_ring {
        out.push(("ring", "ring_volume"));
    }
    if inst.opts.show_clipboard {
        out.push(("clipboard", "content_paste"));
    }
    if inst.opts.show_browse && inst.variant != "compact" {
        out.push(("browse", "folder_open"));
    }
    out
}

fn paint_phone_empty(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let _ = ctx;
    let compact = inst.variant == "compact";
    canvas.icon_centered("smartphone", canvas.u(30.0), canvas.h * 0.5, canvas.u(26.0), style.dim, 1.0);
    canvas.text_at(
        canvas.u(54.0),
        canvas.h * 0.5,
        if compact { "No phone".to_string() } else { "No phone paired".to_string() },
        canvas.u(14.5),
        600,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(70.0)),
    );
    if !compact {
        canvas.text_at(
            canvas.u(54.0),
            canvas.h * 0.5 + canvas.u(20.0),
            "Pair a phone with KDE Connect",
            canvas.u(12.0),
            520,
            style.dim,
            TextAnchor::Start,
            Some(canvas.w - canvas.u(70.0)),
        );
    }
}

fn paint_phone_actions_row(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, y: f32, h: f32) {
    let actions = phone_actions(inst);
    if actions.is_empty() {
        return;
    }
    let pad = canvas.u(14.0);
    let gap = canvas.u(8.0);
    let btn_w = (canvas.w - pad * 2.0 - gap * (actions.len() as f32 - 1.0)) / actions.len() as f32;
    for (i, (key, icon)) in actions.iter().enumerate() {
        let x = pad + i as f32 * (btn_w + gap);
        canvas.rect(x, y, btn_w, h, h * 0.5, with_alpha(style.accent, 0.16));
        canvas.icon_centered(icon, x + btn_w * 0.5, y + h * 0.5, canvas.u(20.0), style.accent, 1.0);
        canvas.widget_target(WidgetAction::PhoneAction(key), x, y, btn_w, h);
    }
}

pub fn paint_kdeconnect(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let phone = match &ctx.data.phone {
        Some(p) => p,
        None => {
            paint_phone_empty(canvas, inst, style, ctx);
            return;
        }
    };
    let pad = canvas.u(16.0);
    if inst.variant == "compact" {
        canvas.icon_centered(phone.glyph(), pad + canvas.u(14.0), canvas.h * 0.5, canvas.u(26.0), style.accent, 1.0);
        canvas.text_at(
            pad + canvas.u(34.0),
            canvas.h * 0.5,
            if phone.name.is_empty() { "Phone".to_string() } else { phone.name.clone() },
            canvas.u(14.5),
            600,
            style.ink,
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0 - canvas.u(110.0)),
        );
        if let Some(pct) = phone.battery_percent {
            canvas.tabular_text_at(
                canvas.w - pad - canvas.u(44.0),
                canvas.h * 0.5,
                format!("{pct}%"),
                canvas.u(14.0),
                620,
                style.ink,
                TextAnchor::End,
                None,
            );
        }
        let actions = phone_actions(inst);
        if inst.opts.show_ring && actions.iter().any(|a| a.0 == "ring") {
            let d = canvas.u(36.0);
            let x = canvas.w - pad - d;
            let y = (canvas.h - d) * 0.5;
            canvas.circle(x + d * 0.5, y + d * 0.5, d * 0.5, with_alpha(style.accent, 0.18));
            canvas.icon_centered("ring_volume", x + d * 0.5, y + d * 0.5, canvas.u(19.0), style.accent, 1.0);
            canvas.widget_target(WidgetAction::PhoneAction("ring"), x, y, d, d);
        }
        return;
    }
    // Card / remote header.
    canvas.icon_centered(phone.glyph(), pad + canvas.u(16.0), canvas.u(32.0), canvas.u(28.0), style.accent, 1.0);
    canvas.text_at(
        pad + canvas.u(40.0),
        canvas.u(26.0),
        if phone.name.is_empty() { "Phone".to_string() } else { phone.name.clone() },
        canvas.u(15.5),
        620,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - canvas.u(40.0) - canvas.u(70.0)),
    );
    canvas.text_at(
        pad + canvas.u(40.0),
        canvas.u(46.0),
        phone.status_line(),
        canvas.u(12.5),
        520,
        style.dim,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - canvas.u(40.0)),
    );
    if inst.opts.show_ring {
        if let Some(pct) = phone.battery_percent {
            let d = canvas.u(48.0);
            let cx = canvas.w - pad - d * 0.5;
            let cy = canvas.u(18.0) + d * 0.5;
            canvas.circular_progress(cx, cy, d, canvas.u(5.0), pct as f32 / 100.0, style.accent, track_color(style), false);
            canvas.tabular_text_at(cx, cy, format!("{pct}%"), canvas.u(11.0), 640, style.ink, TextAnchor::Center, None);
        }
    }
    let mut y = canvas.u(66.0);
    if phone.connected {
        if let Some(sig) = phone.signal_strength {
            let sig_text = if phone.signal_type.is_empty() {
                format!("Signal {sig}%")
            } else {
                format!("{} · {sig}%", phone.signal_type)
            };
            canvas.text_at(pad, y + canvas.u(10.0), sig_text, canvas.u(12.5), 540, style.dim, TextAnchor::Start, None);
            y += canvas.u(24.0);
        }
    }
    if inst.variant == "remote" {
        if phone.media_playing || !phone.media_title.is_empty() {
            let box_h = canvas.u(52.0);
            canvas.rect(pad, y, canvas.w - pad * 2.0, box_h, canvas.u(14.0), with_alpha(style.ink, 0.07));
            canvas.icon_centered(
                if phone.media_playing { "pause" } else { "play_arrow" },
                pad + canvas.u(22.0),
                y + box_h * 0.5,
                canvas.u(22.0),
                style.accent,
                1.0,
            );
            canvas.text_at(
                pad + canvas.u(44.0),
                y + box_h * 0.5 - canvas.u(8.0),
                phone.media_title.clone(),
                canvas.u(13.5),
                600,
                style.ink,
                TextAnchor::Start,
                Some(canvas.w - pad * 2.0 - canvas.u(44.0)),
            );
            if !phone.media_artist.is_empty() {
                canvas.text_at(
                    pad + canvas.u(44.0),
                    y + box_h * 0.5 + canvas.u(10.0),
                    phone.media_artist.clone(),
                    canvas.u(12.0),
                    520,
                    style.dim,
                    TextAnchor::Start,
                    Some(canvas.w - pad * 2.0 - canvas.u(44.0)),
                );
            }
            y += box_h + canvas.u(10.0);
        } else {
            canvas.text_at(pad, y + canvas.u(12.0), "Nothing playing on the phone", canvas.u(12.5), 520, style.faint, TextAnchor::Start, None);
            y += canvas.u(26.0);
        }
    }
    let btn_h = canvas.u(38.0);
    let btn_y = (canvas.h - pad - btn_h).max(y);
    paint_phone_actions_row(canvas, inst, style, btn_y, btn_h);
}

