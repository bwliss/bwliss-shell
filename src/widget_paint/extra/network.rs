// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Network widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `NetworkWidget.qml`: a shared head (16dp icon, bold
//! title, shield-or-signal badge), DOWN/UP rate cells, edge-to-edge sparks
//! on the graph face, right-aligned facts plus a foot rate row on detail,
//! and two stacked rate cells on compact.

use super::*;

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

fn up_tint(style: &Style) -> Rgba {
    if style.tonal {
        style.secondary
    } else {
        style.dim
    }
}

fn paint_rate_cell(
    canvas: &mut Canvas,
    style: &Style,
    x: f32,
    y: f32,
    icon: &'static str,
    label: &str,
    value: &str,
    tint: Rgba,
    big: f32,
) {
    // Label row: 11dp tinted arrow + 10dp letterspaced dim label.
    canvas.icon(icon, x, y, canvas.u(11.0), tint, 1.0);
    canvas.tracked_tabular_text_at(
        x + canvas.u(11.0) + canvas.u(3.0),
        y + canvas.u(11.0) * 0.5,
        label,
        canvas.u(10.0),
        700,
        style.dim,
        TextAnchor::Start,
        None,
        0.12,
    );
    let vy = y + canvas.u(11.0) + canvas.u(1.0) + line_height(big) * 0.5;
    canvas.tabular_text_at(
        x,
        vy,
        value.to_string(),
        big,
        700,
        tint,
        TextAnchor::Start,
        None,
    );
}

fn rate_cell_height(canvas: &Canvas, big: f32) -> f32 {
    canvas.u(11.0) + canvas.u(1.0) + line_height(big)
}

/// Lucid shared Head (20dp): icon 16, title 14 bold, badge at right
/// (shield + VPN name in accent, else signal percent in dim).
fn paint_network_head(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>, pad: f32) -> f32 {
    let net = ctx.data.network.as_ref();
    let online = net.is_some_and(|n| n.online());
    let icon = match net {
        Some(n) if n.wifi => "wifi",
        Some(n) if n.online() => "lan",
        _ => "wifi_off",
    };
    let icon_color = if online { style.accent } else { style.dim };
    canvas.icon(
        icon,
        pad,
        canvas.u(18.0) + canvas.u(2.0),
        canvas.u(16.0),
        icon_color,
        1.0,
    );
    let title = net
        .map(|n| n.connection.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Offline".to_string());
    // Reserve room for the badge.
    let badge_w = match net {
        Some(n) if !n.vpn.is_empty() => {
            canvas.u(12.0) + canvas.u(4.0) + text_width(&n.vpn, canvas.u(11.0), 700)
        }
        Some(n) if n.signal.is_some() => {
            text_width(&format!("{}%", n.signal.unwrap()), canvas.u(11.0), 700)
        }
        _ => 0.0,
    };
    canvas.text_at(
        pad + canvas.u(16.0) + canvas.u(8.0),
        canvas.u(18.0) + canvas.u(10.0),
        title,
        canvas.u(14.0),
        700,
        if online { style.ink } else { style.dim },
        TextAnchor::Start,
        Some((canvas.w - pad * 2.0 - canvas.u(24.0) - badge_w - canvas.u(8.0)).max(1.0)),
    );
    if let Some(n) = net {
        if !n.vpn.is_empty() {
            let shield_d = canvas.u(12.0);
            let text_w = text_width(&n.vpn, canvas.u(11.0), 700);
            let sx = canvas.w - pad - shield_d - canvas.u(4.0) - text_w;
            canvas.icon_centered(
                "shield",
                sx + shield_d * 0.5,
                canvas.u(18.0) + canvas.u(10.0),
                shield_d,
                style.accent,
                1.0,
            );
            canvas.tabular_text_at(
                canvas.w - pad,
                canvas.u(18.0) + canvas.u(10.0),
                n.vpn.clone(),
                canvas.u(11.0),
                700,
                style.accent,
                TextAnchor::End,
                None,
            );
        } else if let Some(sig) = n.signal {
            canvas.tabular_text_at(
                canvas.w - pad,
                canvas.u(18.0) + canvas.u(10.0),
                format!("{sig}%"),
                canvas.u(11.0),
                700,
                style.dim,
                TextAnchor::End,
                None,
            );
        }
    }
    canvas.u(20.0)
}

fn paint_network_graph(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let pad = canvas.u(18.0);
    let head_h = paint_network_head(canvas, style, ctx, pad);
    let bits = inst.opts.units_bits;
    let rates_y = canvas.u(18.0) + head_h + canvas.u(10.0);
    let big = canvas.u(22.0);
    paint_rate_cell(
        canvas,
        style,
        pad,
        rates_y,
        "arrow_downward",
        "DOWN",
        &format_network_rate(ctx.data.system.net_down_bps, bits),
        style.accent,
        big,
    );
    let down_w = text_width(
        &format_network_rate(ctx.data.system.net_down_bps, bits),
        big,
        700,
    )
    .max(canvas.u(60.0));
    paint_rate_cell(
        canvas,
        style,
        pad + down_w + canvas.u(24.0),
        rates_y,
        "arrow_upward",
        "UP",
        &format_network_rate(ctx.data.system.net_up_bps, bits),
        up_tint(style),
        big,
    );
    let spark_y = rates_y + rate_cell_height(canvas, big) + canvas.u(10.0);
    let spark_h = (canvas.h - spark_y - canvas.u(18.0)).max(1.0);
    let down: Vec<f32> = ctx
        .data
        .system
        .down_history
        .iter()
        .map(|v| v.max(0.0))
        .collect();
    let up: Vec<f32> = ctx
        .data
        .system
        .up_history
        .iter()
        .map(|v| v.max(0.0))
        .collect();
    let peak_floor = 24.0 * 1024.0;
    let peak = down
        .iter()
        .chain(up.iter())
        .copied()
        .fold(peak_floor, f32::max);
    let norm = |hist: &[f32]| -> Vec<f32> { hist.iter().map(|v| v / peak).collect() };
    paint_spark(
        canvas,
        pad,
        spark_y,
        canvas.w - pad * 2.0,
        spark_h,
        &norm(&up),
        false,
        up_tint(style),
        canvas.u(1.8),
        false,
    );
    paint_spark(
        canvas,
        pad,
        spark_y,
        canvas.w - pad * 2.0,
        spark_h,
        &norm(&down),
        false,
        style.accent,
        canvas.u(2.2),
        true,
    );
}

fn paint_network_detail(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let net = ctx.data.network.as_ref();
    let pad = canvas.u(18.0);
    let head_h = paint_network_head(canvas, style, ctx, pad);
    let mut facts: Vec<(String, String)> = Vec::new();
    if let Some(n) = net {
        if inst.opts.show_address {
            if !n.address.is_empty() {
                facts.push(("Address".into(), n.address.clone()));
            }
            if !n.gateway.is_empty() {
                facts.push(("Gateway".into(), n.gateway.clone()));
            }
        }
        if let Some(sig) = n.signal {
            let value = if n.link_label.is_empty() {
                format!("{sig}%")
            } else {
                format!("{sig}% · {}", n.link_label)
            };
            facts.push(("Signal".into(), value));
        } else if !n.link_label.is_empty() {
            facts.push(("Link".into(), n.link_label.clone()));
        }
    }
    // VPN is always listed, Off when there is none (Lucid facts).
    facts.push((
        "VPN".into(),
        net.map(|n| n.vpn.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Off".to_string()),
    ));
    if let Some(n) = net {
        if !n.internet.is_empty() {
            facts.push(("Internet".into(), n.internet.clone()));
        }
    }
    facts.truncate(5);
    let label_w = facts
        .iter()
        .map(|(l, _)| text_width(l, canvas.u(12.0), 520))
        .fold(0.0f32, f32::max);
    let mut y = canvas.u(18.0) + head_h + canvas.u(10.0);
    for (label, value) in facts.iter() {
        canvas.text_at(
            pad,
            y + canvas.u(11.0),
            label.clone(),
            canvas.u(12.0),
            520,
            style.dim,
            TextAnchor::Start,
            None,
        );
        canvas.text_at(
            canvas.w - pad,
            y + canvas.u(11.0),
            value.clone(),
            canvas.u(12.0),
            700,
            style.ink,
            TextAnchor::End,
            Some((canvas.w - pad * 2.0 - label_w - canvas.u(12.0)).max(1.0)),
        );
        y += canvas.u(22.0);
    }
    // Foot rate row, bottom-left.
    let bits = inst.opts.units_bits;
    let fy = canvas.h - pad;
    let down_text = format_network_rate(ctx.data.system.net_down_bps, bits);
    let up_text = format_network_rate(ctx.data.system.net_up_bps, bits);
    canvas.icon(
        "arrow_downward",
        pad,
        fy - canvas.u(14.0),
        canvas.u(14.0),
        style.accent,
        1.0,
    );
    canvas.tabular_text_at(
        pad + canvas.u(18.0),
        fy - canvas.u(7.0),
        down_text.clone(),
        canvas.u(13.0),
        700,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let up_x = pad + canvas.u(18.0) + text_width(&down_text, canvas.u(13.0), 700) + canvas.u(18.0);
    canvas.icon(
        "arrow_upward",
        up_x,
        fy - canvas.u(14.0),
        canvas.u(14.0),
        up_tint(style),
        1.0,
    );
    canvas.tabular_text_at(
        up_x + canvas.u(18.0),
        fy - canvas.u(7.0),
        up_text,
        canvas.u(13.0),
        700,
        style.ink,
        TextAnchor::Start,
        None,
    );
}

fn paint_network_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let bits = inst.opts.units_bits;
    let big = canvas.u(20.0);
    let row_w = canvas.w - canvas.u(36.0);
    let cell_w = row_w / 2.0;
    let total_h = rate_cell_height(canvas, big);
    let y = ((canvas.h - total_h) * 0.5).max(0.0);
    let x0 = canvas.u(18.0);
    paint_rate_cell(
        canvas,
        style,
        x0,
        y,
        "arrow_downward",
        "DOWN",
        &format_network_rate(ctx.data.system.net_down_bps, bits),
        style.accent,
        big,
    );
    paint_rate_cell(
        canvas,
        style,
        x0 + cell_w,
        y,
        "arrow_upward",
        "UP",
        &format_network_rate(ctx.data.system.net_up_bps, bits),
        up_tint(style),
        big,
    );
}

pub fn paint_network(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "detail" => paint_network_detail(canvas, inst, style, ctx),
        "compact" => paint_network_compact(canvas, inst, style, ctx),
        _ => paint_network_graph(canvas, inst, style, ctx),
    }
}
