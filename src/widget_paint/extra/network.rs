// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Network widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

fn paint_network_graph(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let net = ctx.data.network.as_ref();
    let pad = canvas.u(18.0);
    let icon = if net.is_some_and(|n| n.wifi) { "wifi" } else { "lan" };
    canvas.icon(icon, pad, canvas.u(14.0), canvas.u(22.0), style.accent, 1.0);
    let title = net.map(|n| n.connection.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Offline".to_string());
    canvas.text_at(
        pad + canvas.u(30.0),
        canvas.u(25.0),
        title.clone(),
        canvas.u(15.0),
        620,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - canvas.u(60.0)),
    );
    if let Some(n) = net {
        if let Some(sig) = n.signal {
            canvas.tabular_text_at(
                canvas.w - pad,
                canvas.u(25.0),
                format!("{sig}%"),
                canvas.u(13.0),
                600,
                style.dim,
                TextAnchor::End,
                None,
            );
        }
    }
    let graph_y = canvas.u(52.0);
    let graph_h = canvas.h - graph_y - canvas.u(46.0);
    let down: Vec<f32> = ctx.data.system.down_history.iter().map(|v| v.max(0.0)).collect();
    let up: Vec<f32> = ctx.data.system.up_history.iter().map(|v| v.max(0.0)).collect();
    canvas.rect(pad, graph_y, canvas.w - pad * 2.0, graph_h, canvas.u(10.0), with_alpha(style.ink, 0.05));
    let peak_floor = 24.0 * 1024.0;
    let peak = down.iter().chain(up.iter()).copied().fold(peak_floor, f32::max);
    let norm = |hist: &[f32]| -> Vec<f32> { hist.iter().map(|v| v / peak).collect() };
    let up_tint = if style.tonal { style.secondary } else { style.dim };
    paint_spark(canvas, pad + canvas.u(6.0), graph_y + canvas.u(6.0), canvas.w - pad * 2.0 - canvas.u(12.0), graph_h - canvas.u(12.0), &norm(&up), false, up_tint, 1.5, true);
    paint_spark(canvas, pad + canvas.u(6.0), graph_y + canvas.u(6.0), canvas.w - pad * 2.0 - canvas.u(12.0), graph_h - canvas.u(12.0), &norm(&down), false, style.accent, 2.0, true);
    let bits = inst.opts.units_bits;
    let down_now = ctx.data.system.net_down_bps;
    let up_now = ctx.data.system.net_up_bps;
    let ly = canvas.h - canvas.u(18.0);
    canvas.circle(pad + canvas.u(5.0), ly, canvas.u(4.0), style.accent);
    canvas.tabular_text_at(pad + canvas.u(14.0), ly, format_network_rate(down_now, bits), canvas.u(13.0), 600, style.ink, TextAnchor::Start, None);
    canvas.circle(pad + canvas.u(110.0), ly, canvas.u(4.0), up_tint);
    canvas.tabular_text_at(pad + canvas.u(119.0), ly, format_network_rate(up_now, bits), canvas.u(13.0), 600, style.ink, TextAnchor::Start, None);
}

fn paint_network_detail(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let net = ctx.data.network.as_ref();
    let pad = canvas.u(18.0);
    let icon = if net.is_some_and(|n| n.wifi) { "wifi" } else { "lan" };
    canvas.icon(icon, pad, canvas.u(14.0), canvas.u(24.0), style.accent, 1.0);
    let title = net.map(|n| n.connection.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Offline".to_string());
    canvas.text_at(
        pad + canvas.u(32.0),
        canvas.u(26.0),
        title,
        canvas.u(16.0),
        640,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad * 2.0 - canvas.u(32.0)),
    );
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
        facts.push(("VPN".into(), if n.vpn.is_empty() { "Off".into() } else { n.vpn.clone() }));
        if !n.internet.is_empty() {
            facts.push(("Internet".into(), n.internet.clone()));
        }
    }
    if facts.is_empty() {
        facts.push(("Connection".into(), "None".into()));
    }
    let mut y = canvas.u(58.0);
    for (label, value) in facts.iter().take(5) {
        canvas.text_at(pad, y, label.clone(), canvas.u(13.0), 520, style.dim, TextAnchor::Start, None);
        canvas.tabular_text_at(canvas.w - pad, y, value.clone(), canvas.u(13.0), 600, style.ink, TextAnchor::End, Some(canvas.w * 0.55));
        y += canvas.u(26.0);
    }
}

fn paint_network_compact(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let bits = inst.opts.units_bits;
    let cells = [
        ("arrow_downward", format_network_rate(ctx.data.system.net_down_bps, bits)),
        ("arrow_upward", format_network_rate(ctx.data.system.net_up_bps, bits)),
    ];
    let cell_w = canvas.w / 2.0;
    for (i, (icon, value)) in cells.iter().enumerate() {
        let cx = cell_w * i as f32 + cell_w * 0.5;
        canvas.icon_centered(icon, cx - canvas.u(34.0), canvas.h * 0.5, canvas.u(20.0), style.accent, 1.0);
        canvas.tabular_text_at(cx + canvas.u(14.0), canvas.h * 0.5, value.clone(), canvas.u(16.0), 640, style.ink, TextAnchor::Center, None);
    }
}

pub fn paint_network(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "detail" => paint_network_detail(canvas, inst, style, ctx),
        "compact" => paint_network_compact(canvas, inst, style, ctx),
        _ => paint_network_graph(canvas, inst, style, ctx),
    }
}

