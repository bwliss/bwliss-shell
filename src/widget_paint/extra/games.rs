// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Games widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Games
// ---------------------------------------------------------------------------

fn ordered_games(inst: &WidgetInstance, ctx: &PaintContext<'_>) -> Vec<GameInfo> {
    games_ordered(&ctx.data.games, inst.opts.games_by_name)
}

fn paint_games_empty(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    let text = if ctx.data.games_found {
        "No games installed yet"
    } else {
        "Steam is not installed"
    };
    canvas.icon_centered("sports_esports", canvas.w * 0.5, canvas.h * 0.38, canvas.u(34.0), style.faint, 1.0);
    canvas.text_at(canvas.w * 0.5, canvas.h * 0.62, text, canvas.u(15.0), 560, style.dim, TextAnchor::Center, None);
}

fn game_meta(g: &GameInfo, now_secs: i64) -> String {
    let mut parts = Vec::new();
    let ago = days_ago_label(g.last_played as i64, now_secs);
    if !ago.is_empty() {
        parts.push(format!("Last played {ago}"));
    }
    if g.playtime_minutes >= 60 {
        parts.push(format!("{} h played", g.playtime_minutes / 60));
    }
    parts.join(" · ")
}

fn paint_games_shelf(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let pad = canvas.u(16.0);
    let gap = canvas.u(10.0);
    let focus = match ctx.hovered_action {
        Some(WidgetAction::GameLaunch(i)) if i < games.len() => i,
        _ => 0,
    };
    let g = &games[focus];
    // Focus panel: capsule cover left, title + meta right.
    let cover_h = canvas.u(96.0);
    let cover_w = cover_h * 2.0 / 3.0;
    let art = if !g.capsule.is_empty() { &g.capsule } else { &g.header };
    if !art.is_empty() {
        canvas.items.push(DrawItem::Image {
            x: pad,
            y: pad,
            w: cover_w,
            h: cover_h,
            source: art.clone(),
            shape: None,
            corner: canvas.u(12.0),
            alpha: 1.0,
        });
    } else {
        canvas.rect(pad, pad, cover_w, cover_h, canvas.u(12.0), with_alpha(style.accent, 0.25));
        canvas.text_at(pad + cover_w * 0.5, pad + cover_h * 0.5, g.name.chars().next().map(|c| c.to_string()).unwrap_or_else(|| "?".to_string()), canvas.u(30.0), 700, style.ink, TextAnchor::Center, None);
    }
    canvas.text_at(
        pad + cover_w + canvas.u(14.0),
        pad + canvas.u(30.0),
        g.name.clone(),
        canvas.u(19.0),
        640,
        style.ink,
        TextAnchor::Start,
        Some((canvas.w - pad * 2.0 - cover_w - canvas.u(14.0)).max(1.0)),
    );
    let meta = game_meta(g, ctx.data.now.naive_unix_seconds());
    if !meta.is_empty() {
        canvas.text_at(
            pad + cover_w + canvas.u(14.0),
            pad + canvas.u(56.0),
            meta,
            canvas.u(13.0),
            520,
            style.dim,
            TextAnchor::Start,
            Some((canvas.w - pad * 2.0 - cover_w - canvas.u(14.0)).max(1.0)),
        );
    }
    // Shelf strip.
    let strip_y = pad + cover_h + canvas.u(14.0);
    let strip_h = canvas.h - strip_y - pad;
    if strip_h > canvas.u(30.0) {
        let tw = strip_h * 2.0 / 3.0;
        let fits = ((canvas.w - pad * 2.0 + gap) / (tw + gap)).floor().max(1.0) as usize;
        for (i, game) in games.iter().take(fits).enumerate() {
            let x = pad + i as f32 * (tw + gap);
            let source = if !game.capsule.is_empty() { &game.capsule } else { &game.header };
            if !source.is_empty() {
                canvas.items.push(DrawItem::Image {
                    x,
                    y: strip_y,
                    w: tw,
                    h: strip_h,
                    source: source.clone(),
                    shape: None,
                    corner: canvas.u(10.0),
                    alpha: 1.0,
                });
            } else {
                canvas.rect(x, strip_y, tw, strip_h, canvas.u(10.0), with_alpha(style.ink, 0.10));
                canvas.text_at(x + tw * 0.5, strip_y + strip_h * 0.5, game.name.chars().next().map(|c| c.to_string()).unwrap_or_else(|| "?".to_string()), canvas.u(20.0), 700, style.ink, TextAnchor::Center, None);
            }
            if i == focus {
                canvas.rect_radii(x, strip_y, tw, strip_h, [canvas.u(10.0); 4], with_alpha(style.accent, 0.0));
                canvas.items.push(DrawItem::Rect {
                    x,
                    y: strip_y,
                    w: tw,
                    h: strip_h,
                    radii: [canvas.u(10.0); 4],
                    fill: CLEAR,
                    border: Some((2.0, style.accent)),
                });
            }
            canvas.widget_target(WidgetAction::GameLaunch(i), x, strip_y, tw, strip_h);
        }
    }
    canvas.widget_target(WidgetAction::GameLaunch(focus), pad, pad, cover_w, cover_h);
}

fn paint_games_hero(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let g = &games[0];
    let art = [&g.hero, &g.header, &g.capsule].iter().find(|s| !s.is_empty()).map(|s| (*s).clone());
    match art {
        Some(source) => {
            canvas.items.push(DrawItem::Image {
                x: 0.0,
                y: 0.0,
                w: canvas.w,
                h: canvas.h,
                source,
                shape: None,
                corner: canvas.u(28.0),
                alpha: 1.0,
            });
        }
        None => {
            canvas.rect(0.0, 0.0, canvas.w, canvas.h, canvas.u(28.0), with_alpha(style.accent, 0.30));
        }
    }
    // Bottom scrim + title.
    let scrim_h = canvas.u(64.0);
    canvas.rect_radii(
        0.0,
        canvas.h - scrim_h,
        canvas.w,
        scrim_h,
        [0.0, 0.0, canvas.u(28.0), canvas.u(28.0)],
        with_alpha(style.card_fill, 0.78),
    );
    canvas.text_at(
        canvas.u(18.0),
        canvas.h - scrim_h * 0.5 - canvas.u(10.0),
        g.name.clone(),
        canvas.u(19.0),
        660,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(36.0)),
    );
    let meta = game_meta(g, ctx.data.now.naive_unix_seconds());
    if !meta.is_empty() {
        canvas.text_at(
            canvas.u(18.0),
            canvas.h - scrim_h * 0.5 + canvas.u(14.0),
            meta,
            canvas.u(12.5),
            520,
            style.dim,
            TextAnchor::Start,
            Some(canvas.w - canvas.u(36.0)),
        );
    }
    canvas.widget_target(WidgetAction::GameLaunch(0), 0.0, 0.0, canvas.w, canvas.h);
}

fn paint_games_list(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let pad = canvas.u(14.0);
    let row_h = canvas.u(52.0);
    let visible = ((canvas.h - pad * 2.0) / row_h).floor().max(1.0) as usize;
    for (i, g) in games.iter().take(visible).enumerate() {
        let y = pad + i as f32 * row_h;
        let thumb_w = canvas.u(36.0);
        let thumb_h = canvas.u(28.0);
        let source = if !g.header.is_empty() { &g.header } else { &g.capsule };
        if !source.is_empty() {
            canvas.items.push(DrawItem::Image {
                x: pad,
                y: y + (row_h - thumb_h) * 0.5,
                w: thumb_w,
                h: thumb_h,
                source: source.clone(),
                shape: None,
                corner: canvas.u(6.0),
                alpha: 1.0,
            });
        } else {
            canvas.rect(pad, y + (row_h - thumb_h) * 0.5, thumb_w, thumb_h, canvas.u(6.0), with_alpha(style.ink, 0.10));
        }
        canvas.text_at(
            pad + thumb_w + canvas.u(12.0),
            y + row_h * 0.5 - canvas.u(8.0),
            g.name.clone(),
            canvas.u(14.5),
            600,
            style.ink,
            TextAnchor::Start,
            Some((canvas.w - pad * 2.0 - thumb_w - canvas.u(12.0)).max(1.0)),
        );
        let meta = game_meta(g, ctx.data.now.naive_unix_seconds());
        if !meta.is_empty() {
            canvas.text_at(
                pad + thumb_w + canvas.u(12.0),
                y + row_h * 0.5 + canvas.u(11.0),
                meta,
                canvas.u(12.0),
                500,
                style.dim,
                TextAnchor::Start,
                Some((canvas.w - pad * 2.0 - thumb_w - canvas.u(12.0)).max(1.0)),
            );
        }
        canvas.widget_target(WidgetAction::GameLaunch(i), pad, y, canvas.w - pad * 2.0, row_h);
    }
}

pub fn paint_games(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match inst.variant.as_str() {
        "hero" => paint_games_hero(canvas, inst, style, ctx),
        "list" => paint_games_list(canvas, inst, style, ctx),
        _ => paint_games_shelf(canvas, inst, style, ctx),
    }
}

