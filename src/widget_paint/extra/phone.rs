// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the KDE Connect / phone widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `KdeconnectWidget.qml`: a cookie9 mark and signal
//! bars in the header, an unconditional 34dp battery ring, a tight
//! square action group at the foot, a now-playing box with transport on
//! remote, a one-row compact face, and a centred disconnected column.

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
        out.push(("clipboard", "content_paste_go"));
    }
    if inst.opts.show_browse && inst.variant != "compact" {
        out.push(("browse", "folder_open"));
    }
    // Ping is always available in Lucid. (The swap-to-another-phone
    // button needs a paired count the model does not carry yet.)
    out.push(("ping", "notifications_active"));
    out
}

/// Lucid Mark: the phone glyph inside a cookie9 shape (accent when
/// connected, faint with phonelink_off otherwise).
fn paint_phone_mark(
    canvas: &mut Canvas,
    style: &Style,
    cx: f32,
    cy: f32,
    d: f32,
    phone: Option<&PhoneInfo>,
) {
    let connected = phone.is_some_and(|p| p.connected);
    let fill = if connected {
        style.accent
    } else {
        with_alpha(style.ink, 0.10)
    };
    paint_shape(canvas, MaterialShape::Cookie9Sided, cx, cy, d, 0.0, fill);
    let glyph = if connected {
        phone.map(|p| p.glyph()).unwrap_or("smartphone")
    } else {
        "phonelink_off"
    };
    let color = if connected {
        style.fg_accent
    } else {
        style.dim
    };
    canvas.icon_centered(glyph, cx, cy, d * 0.48, color, 1.0);
}

/// Lucid BatteryRing: 34dp, 3.5 stroke, bare percent (or "?") inside,
/// error tint at 15% or below while not charging.
fn paint_phone_battery_ring(
    canvas: &mut Canvas,
    style: &Style,
    ctx: &PaintContext<'_>,
    phone: &PhoneInfo,
    cx: f32,
    cy: f32,
) {
    let d = canvas.u(34.0);
    let (frac, label, hue) = match phone.battery_percent {
        Some(p) => {
            let hue = if p <= 15 && !phone.battery_charging {
                error_color(ctx)
            } else {
                style.accent
            };
            (p as f32 / 100.0, p.to_string(), hue)
        }
        None => (0.0, "?".to_string(), style.accent),
    };
    canvas.circular_progress(
        cx,
        cy,
        d,
        canvas.u(3.5),
        frac,
        hue,
        with_alpha(style.ink, 0.12),
        false,
    );
    canvas.tabular_text_at(
        cx,
        cy,
        label,
        canvas.u(11.0),
        680,
        style.ink,
        TextAnchor::Center,
        None,
    );
}

fn paint_phone_disconnected(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    phone: Option<&PhoneInfo>,
) {
    let _ = inst;
    let mark_d = canvas.u(56.0).min(canvas.h * 0.34).max(canvas.u(20.0));
    let title_size = canvas.u(14.0);
    let body_size = canvas.u(12.0);
    let show_body = canvas.h > canvas.u(130.0);
    let show_button = canvas.h > canvas.u(150.0);
    let body_text = "Open KDE Connect on your phone, or pair one in Settings";
    let body_w = (canvas.w - canvas.u(32.0)).max(1.0);
    let body_lines = if show_body {
        wrap_text(body_text, body_size, 520, body_w).len().max(1)
    } else {
        0
    };
    let btn_h = canvas.u(32.0);
    let mut total = mark_d
        + canvas.u(8.0)
        + line_height(title_size)
        + if show_body {
            canvas.u(8.0) + line_height(body_size) * body_lines as f32
        } else {
            0.0
        }
        + if show_button {
            canvas.u(8.0) + btn_h
        } else {
            0.0
        };
    if total < mark_d {
        total = mark_d;
    }
    let mut y = ((canvas.h - total) * 0.5).max(0.0);
    paint_phone_mark(
        canvas,
        style,
        canvas.w * 0.5,
        y + mark_d * 0.5,
        mark_d,
        phone,
    );
    y += mark_d + canvas.u(8.0);
    canvas.text_at(
        canvas.w * 0.5,
        y + line_height(title_size) * 0.5,
        "No phone nearby",
        title_size,
        600,
        style.ink,
        TextAnchor::Center,
        Some(body_w),
    );
    y += line_height(title_size);
    if show_body {
        y += canvas.u(8.0);
        for (i, line) in wrap_text(body_text, body_size, 520, body_w)
            .iter()
            .enumerate()
        {
            canvas.text_at(
                canvas.w * 0.5,
                y + line_height(body_size) * (i as f32 + 0.5),
                line.clone(),
                body_size,
                520,
                style.dim,
                TextAnchor::Center,
                None,
            );
        }
        y += line_height(body_size) * body_lines as f32;
    }
    if show_button {
        y += canvas.u(8.0);
        let label = "Look again";
        let icon_d = canvas.u(16.0);
        let w = icon_d + canvas.u(6.0) + text_width(label, canvas.u(12.0), 620) + canvas.u(24.0);
        let x = (canvas.w - w) * 0.5;
        canvas.rect(x, y, w, btn_h, btn_h * 0.5, with_alpha(style.ink, 0.10));
        canvas.icon_centered(
            "refresh",
            x + canvas.u(12.0) + icon_d * 0.5,
            y + btn_h * 0.5,
            icon_d,
            style.ink,
            1.0,
        );
        canvas.text_at(
            x + canvas.u(12.0) + icon_d + canvas.u(6.0),
            y + btn_h * 0.5,
            label,
            canvas.u(12.0),
            620,
            style.ink,
            TextAnchor::Start,
            None,
        );
        canvas.widget_target(WidgetAction::PhoneAction("rescan"), x, y, w, btn_h);
    }
}

pub fn paint_kdeconnect(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let phone = ctx.data.phone.as_ref();
    // Nothing reachable (or nothing paired): centred disconnected face
    // on every variant.
    if phone.is_none_or(|p| !p.connected) {
        paint_phone_disconnected(canvas, inst, style, phone);
        return;
    }
    let phone = phone.unwrap();
    let pad = canvas.u(16.0);
    if inst.variant == "compact" {
        // Mark 44, name over pct/charging, tonal ring button at right.
        let mark_d = canvas.u(44.0);
        let mark_cx = canvas.u(14.0) + mark_d * 0.5;
        let cy = canvas.h * 0.5;
        paint_phone_mark(canvas, style, mark_cx, cy, mark_d, Some(phone));
        let ring_d = canvas.u(36.0);
        let ring_x = canvas.w - canvas.u(14.0) - ring_d;
        let col_x = canvas.u(14.0) + mark_d + canvas.u(10.0);
        let col_right = ring_x - canvas.u(6.0);
        let name_size = canvas.u(14.0);
        let sub_size = canvas.u(12.0);
        let col_h = line_height(name_size) - canvas.u(2.0) + line_height(sub_size);
        let top = cy - col_h * 0.5;
        canvas.text_at(
            col_x,
            top + line_height(name_size) * 0.5,
            if phone.name.is_empty() {
                "Phone".to_string()
            } else {
                phone.name.clone()
            },
            name_size,
            600,
            style.ink,
            TextAnchor::Start,
            Some((col_right - col_x).max(1.0)),
        );
        let sub = format!(
            "{}{}",
            phone
                .battery_percent
                .map(|p| format!("{p}%"))
                .unwrap_or_default(),
            if phone.battery_charging {
                " · charging"
            } else {
                ""
            }
        );
        canvas.tabular_text_at(
            col_x,
            top + line_height(name_size) - canvas.u(2.0) + line_height(sub_size) * 0.5,
            sub,
            sub_size,
            520,
            style.dim,
            TextAnchor::Start,
            Some((col_right - col_x).max(1.0)),
        );
        if inst.opts.show_ring {
            canvas.circle(
                ring_x + ring_d * 0.5,
                cy,
                ring_d * 0.5,
                with_alpha(style.ink, 0.10),
            );
            canvas.icon_centered(
                "ring_volume",
                ring_x + ring_d * 0.5,
                cy,
                canvas.u(20.0),
                style.ink,
                1.0,
            );
            canvas.widget_target(
                WidgetAction::PhoneAction("ring"),
                ring_x,
                cy - ring_d * 0.5,
                ring_d,
                ring_d,
            );
        }
        return;
    }
    // Shared header (card/remote): mark 46, name + bars/status, battery ring.
    let head_y = canvas.u(14.0);
    let head_h = canvas.u(48.0);
    let head_cy = head_y + head_h * 0.5;
    let mark_d = canvas.u(46.0);
    paint_phone_mark(
        canvas,
        style,
        pad + mark_d * 0.5,
        head_cy,
        mark_d,
        Some(phone),
    );
    let ring_cx = canvas.w - pad - canvas.u(17.0);
    paint_phone_battery_ring(canvas, style, ctx, phone, ring_cx, head_cy);
    let col_x = pad + mark_d + canvas.u(12.0);
    let col_right = ring_cx - canvas.u(17.0) - canvas.u(8.0);
    let name_size = canvas.u(16.0);
    let status_size = canvas.u(12.0);
    let col_h = line_height(name_size) + line_height(status_size);
    let top = head_cy - col_h * 0.5;
    canvas.text_at(
        col_x,
        top + line_height(name_size) * 0.5,
        if phone.name.is_empty() {
            "Phone".to_string()
        } else {
            phone.name.clone()
        },
        name_size,
        600,
        style.ink,
        TextAnchor::Start,
        Some((col_right - col_x).max(1.0)),
    );
    // Status row: signal bars glyph (when the strength reports) + status.
    let status_y = top + line_height(name_size) + line_height(status_size) * 0.5;
    let mut status_x = col_x;
    if let Some(sig) = phone.signal_strength {
        let bars_idx = if sig > 4 {
            (sig as usize * 4) / 100
        } else {
            sig as usize
        }
        .min(4);
        let bars_name = [
            "signal_cellular_0_bar",
            "signal_cellular_1_bar",
            "signal_cellular_2_bar",
            "signal_cellular_3_bar",
            "signal_cellular_4_bar",
        ][bars_idx];
        canvas.icon_centered(
            bars_name,
            status_x + canvas.u(9.0),
            status_y,
            canvas.u(18.0),
            style.ink,
            1.0,
        );
        status_x += canvas.u(18.0) + canvas.u(6.0);
    }
    canvas.text_at(
        status_x,
        status_y,
        phone.status_line(),
        status_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some((col_right - status_x).max(1.0)),
    );
    if inst.variant == "remote" {
        // Now-playing box under the header (14dp margins, top +12).
        let box_x = canvas.u(14.0);
        let box_y = head_y + head_h + canvas.u(12.0);
        let box_w = (canvas.w - box_x * 2.0).max(1.0);
        let box_h = canvas.u(60.0);
        canvas.rect(
            box_x,
            box_y,
            box_w,
            box_h,
            canvas.u(18.0),
            with_alpha(style.ink, 0.07),
        );
        let has_media = !phone.media_title.is_empty();
        let box_cy = box_y + box_h * 0.5;
        canvas.icon_centered(
            "music_note",
            box_x + canvas.u(14.0) + canvas.u(10.0),
            box_cy,
            canvas.u(20.0),
            style.accent,
            1.0,
        );
        // Transport at the right: xs skip buttons around a 40dp play box.
        let play_d = canvas.u(40.0);
        let xs_d = canvas.u(30.0);
        let ctl_w = xs_d + play_d + xs_d;
        let ctl_x = box_x + box_w - canvas.u(6.0) - ctl_w;
        let title_x = box_x + canvas.u(14.0) + canvas.u(20.0) + canvas.u(10.0);
        let title_right = ctl_x - canvas.u(4.0);
        let t_size = canvas.u(14.0);
        let a_size = canvas.u(12.0);
        let art = !phone.media_artist.is_empty();
        let col_h = line_height(t_size) - if art { canvas.u(2.0) } else { 0.0 }
            + if art { line_height(a_size) } else { 0.0 };
        let t_top = box_cy - col_h * 0.5;
        canvas.text_at(
            title_x,
            t_top + line_height(t_size) * 0.5,
            if has_media {
                phone.media_title.clone()
            } else {
                "Nothing playing".to_string()
            },
            t_size,
            600,
            style.ink,
            TextAnchor::Start,
            Some((title_right - title_x).max(1.0)),
        );
        if art {
            canvas.text_at(
                title_x,
                t_top + line_height(t_size) - canvas.u(2.0) + line_height(a_size) * 0.5,
                phone.media_artist.clone(),
                a_size,
                520,
                style.dim,
                TextAnchor::Start,
                Some((title_right - title_x).max(1.0)),
            );
        }
        canvas.icon_centered(
            "skip_previous",
            ctl_x + xs_d * 0.5,
            box_cy,
            canvas.u(18.0),
            if has_media {
                style.ink
            } else {
                with_alpha(style.ink, 0.38)
            },
            1.0,
        );
        canvas.widget_target(
            WidgetAction::PhoneAction("media_previous"),
            ctl_x,
            box_cy - xs_d * 0.5,
            xs_d,
            xs_d,
        );
        let play_x = ctl_x + xs_d;
        canvas.rect(
            play_x,
            box_cy - play_d * 0.5,
            play_d,
            play_d,
            play_d * 0.5,
            with_alpha(style.accent, if has_media { 1.0 } else { 0.4 }),
        );
        canvas.icon_centered(
            if phone.media_playing {
                "pause"
            } else {
                "play_arrow"
            },
            play_x + play_d * 0.5,
            box_cy,
            canvas.u(22.0),
            style.fg_accent,
            1.0,
        );
        canvas.widget_target(
            WidgetAction::PhoneAction("media_toggle"),
            play_x,
            box_cy - play_d * 0.5,
            play_d,
            play_d,
        );
        let next_x = play_x + play_d;
        canvas.icon_centered(
            "skip_next",
            next_x + xs_d * 0.5,
            box_cy,
            canvas.u(18.0),
            if has_media {
                style.ink
            } else {
                with_alpha(style.ink, 0.38)
            },
            1.0,
        );
        canvas.widget_target(
            WidgetAction::PhoneAction("media_next"),
            next_x,
            box_cy - xs_d * 0.5,
            xs_d,
            xs_d,
        );
        // Action group at the foot of the remote item.
        let btn = canvas
            .u(52.0)
            .min(
                ((canvas.w - canvas.u(28.0))
                    - canvas.u(3.0) * (phone_actions(inst).len().saturating_sub(1)) as f32)
                    / phone_actions(inst).len().max(1) as f32,
            )
            .max(canvas.u(28.0));
        paint_phone_action_group_at(canvas, style, inst, canvas.h - canvas.u(14.0) - btn);
    } else {
        // Card: action group anchored to the bottom (16dp margin).
        let btn = canvas
            .u(52.0)
            .min(
                ((canvas.w - canvas.u(32.0))
                    - canvas.u(3.0) * (phone_actions(inst).len().saturating_sub(1)) as f32)
                    / phone_actions(inst).len().max(1) as f32,
            )
            .max(canvas.u(28.0));
        paint_phone_action_group_at(canvas, style, inst, canvas.h - canvas.u(16.0) - btn);
    }
}

/// Action group with an explicit button size (Lucid binds it per face).
fn paint_phone_action_group_at(
    canvas: &mut Canvas,
    style: &Style,
    inst: &WidgetInstance,
    btn_y: f32,
) {
    let actions = phone_actions(inst);
    if actions.is_empty() {
        return;
    }
    let n = actions.len() as f32;
    let avail = if inst.variant == "remote" {
        canvas.w - canvas.u(28.0)
    } else {
        canvas.w - canvas.u(32.0)
    };
    let btn = canvas
        .u(52.0)
        .min(((avail) - canvas.u(3.0) * (n - 1.0)) / n.max(1.0))
        .max(canvas.u(28.0));
    let total_w = btn * n + canvas.u(3.0) * (n - 1.0);
    let mut x = (canvas.w - total_w) * 0.5;
    for (i, (key, icon)) in actions.iter().enumerate() {
        let first = i == 0;
        let last = i + 1 == actions.len();
        let half = btn * 0.5;
        let inner = canvas.u(10.0);
        canvas.rect_radii(
            x,
            btn_y,
            btn,
            btn,
            [
                if first { half } else { inner },
                if last { half } else { inner },
                if last { half } else { inner },
                if first { half } else { inner },
            ],
            with_alpha(style.ink, 0.09),
        );
        canvas.icon_centered(
            icon,
            x + btn * 0.5,
            btn_y + btn * 0.5,
            canvas.u(20.0),
            style.ink,
            1.0,
        );
        canvas.widget_target(WidgetAction::PhoneAction(key), x, btn_y, btn, btn);
        x += btn + canvas.u(3.0);
    }
}
