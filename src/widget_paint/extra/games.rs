// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Games widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `GamesWidget.qml`: a shelf of portrait covers
//! under an eyebrow header with the focused game's detail in the foot;
//! a hero face with a left-side gradient, logo-or-name and a Play chip;
//! and a list with wide covers, hover play affordance and Lucid's
//! ago/hours detail strings.

use super::*;

// ---------------------------------------------------------------------------
// Games
// ---------------------------------------------------------------------------

fn ordered_games(inst: &WidgetInstance, ctx: &PaintContext<'_>) -> Vec<GameInfo> {
    games_ordered(&ctx.data.games, inst.opts.games_by_name)
}

fn paint_games_empty(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    // Lucid: one centred dim line, no glyph.
    let text = if ctx.data.games_found {
        "No games installed yet"
    } else {
        "Steam is not installed"
    };
    canvas.text_at(
        canvas.w * 0.5,
        canvas.h * 0.5,
        text,
        canvas.u(13.0),
        520,
        style.dim,
        TextAnchor::Center,
        Some((canvas.w - canvas.u(40.0)).max(1.0)),
    );
}

/// Lucid `ago(ts)` relative play time.
fn game_ago(last_played_secs: i64, now_secs: i64) -> String {
    if last_played_secs <= 0 {
        return "Not played yet".to_string();
    }
    let s = (now_secs - last_played_secs).max(0);
    if s < 3600 {
        return "Played just now".to_string();
    }
    if s < 86_400 {
        return format!("Played {} h ago", s / 3600);
    }
    let d = s / 86_400;
    if d == 1 {
        "Played yesterday".to_string()
    } else if d < 14 {
        format!("Played {d} days ago")
    } else if d < 60 {
        format!("Played {} weeks ago", d / 7)
    } else if d < 730 {
        format!("Played {} months ago", d / 30)
    } else {
        format!("Played {} years ago", d / 365)
    }
}

/// Lucid `hours(minutes)`.
fn game_hours(minutes: u64) -> String {
    if minutes == 0 {
        return String::new();
    }
    if minutes < 60 {
        return format!("{minutes} min");
    }
    let h = minutes as f32 / 60.0;
    if h < 10.0 {
        format!("{h:.1} h")
    } else {
        format!("{} h", h.round() as i64)
    }
}

fn game_meta(g: &GameInfo, now_secs: i64) -> String {
    let ago = game_ago(g.last_played as i64, now_secs);
    let hours = game_hours(g.playtime_minutes);
    if hours.is_empty() {
        ago
    } else {
        format!("{ago} · {hours}")
    }
}

/// Lucid stable per-title tint for covers without artwork.
fn game_tint(name: &str, style: &Style) -> Rgba {
    let mut n: u32 = 0;
    for ch in name.encode_utf16() {
        n = (n.wrapping_mul(31).wrapping_add(u32::from(ch))) % 997;
    }
    match n % 3 {
        0 => style.accent,
        1 => style.secondary,
        _ => style.tertiary,
    }
}

fn game_hover(ctx: &PaintContext<'_>, inst: &WidgetInstance, index: usize) -> f32 {
    if ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action == Some(WidgetAction::GameLaunch(index))
    {
        clamp01(ctx.hover_progress)
    } else {
        0.0
    }
}

fn paint_game_cover(
    canvas: &mut Canvas,
    style: &Style,
    g: &GameInfo,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    wide: bool,
) {
    let source = if wide {
        [&g.header, &g.capsule]
    } else {
        [&g.capsule, &g.header]
    }
    .iter()
    .find(|s| !s.is_empty())
    .copied()
    .map(|s| s.as_str())
    .unwrap_or("");
    let radius = canvas.u(10.0);
    if !source.is_empty() {
        canvas.items.push(DrawItem::Image {
            x,
            y,
            w,
            h,
            source: source.to_string(),
            shape: None,
            corner: radius,
            alpha: 1.0,
        });
    } else {
        canvas.rect(
            x,
            y,
            w,
            h,
            radius,
            with_alpha(game_tint(&g.name, style), 0.24),
        );
        let margin = if wide { canvas.u(4.0) } else { canvas.u(8.0) };
        let size = if wide { canvas.u(9.0) } else { canvas.u(12.0) };
        let lines = wrap_text(&g.name, size, 700, (w - margin * 2.0).max(1.0));
        let shown: Vec<&String> = lines.iter().take(3).collect();
        let lh = line_height(size);
        let mut ly = y + h * 0.5 - lh * shown.len().max(1) as f32 * 0.5 + lh * 0.5;
        for line in &shown {
            canvas.text_at(
                x + w * 0.5,
                ly,
                (*line).clone(),
                size,
                700,
                style.ink,
                TextAnchor::Center,
                Some(w - margin * 2.0),
            );
            ly += lh;
        }
    }
}

fn paint_games_shelf(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let pad = canvas.u(16.0);
    let gap = canvas.u(10.0);
    let inner_w = (canvas.w - pad * 2.0).max(1.0);
    let head_size = canvas.u(10.0);
    let head_lh = line_height(head_size);
    let title = if inst.opts.games_by_name {
        "LIBRARY"
    } else {
        "RECENTLY PLAYED"
    };
    canvas.tracked_tabular_text_at(
        pad,
        pad + head_lh * 0.5,
        title,
        head_size,
        700,
        style.accent,
        TextAnchor::Start,
        Some(inner_w * 0.7),
        0.14,
    );
    let count = format!(
        "{} {}",
        games.len(),
        if games.len() == 1 { "game" } else { "games" }
    );
    canvas.tabular_text_at(
        canvas.w - pad,
        pad + head_lh * 0.5,
        count,
        head_size,
        700,
        style.dim,
        TextAnchor::End,
        None,
    );
    let name_size = canvas.u(13.0);
    let detail_size = canvas.u(11.0);
    let foot_h = line_height(name_size) + canvas.u(1.0) + line_height(detail_size);
    // Covers fill what's between head (11dp gap) and foot (22dp slack).
    let cover_h = (canvas.h - pad * 2.0 - head_lh - canvas.u(11.0) - foot_h - canvas.u(22.0))
        .max(canvas.u(60.0));
    let cover_w = (cover_h * 2.0 / 3.0).round().max(1.0);
    let fits = (((inner_w + gap) / (cover_w + gap)).floor() as usize).max(1);
    let shown = fits.min(games.len());
    let row_w = cover_w * shown as f32 + gap * (shown.saturating_sub(1)) as f32;
    let row_x = (canvas.w - row_w) * 0.5;
    let row_y = pad + head_lh + canvas.u(11.0);
    let mut focus = 0usize;
    for (i, g) in games.iter().take(shown).enumerate() {
        let prog = game_hover(ctx, inst, i);
        if prog > 0.01 {
            focus = i;
        }
        let scale = 1.0 + 0.04 * prog;
        let w = cover_w * scale;
        let h = cover_h * scale;
        let x = row_x + i as f32 * (cover_w + gap) + (cover_w - w) * 0.5;
        let y = row_y + (cover_h - h) * 0.5;
        paint_game_cover(canvas, style, g, x, y, w, h, false);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let badge_a = prog.max(
            if ctx.data.games_launching.as_deref() == Some(g.id.as_str()) {
                1.0
            } else {
                0.0
            },
        );
        if badge_a > 0.01 {
            let bd = canvas.u(42.0);
            canvas.circle(cx, cy, bd * 0.5, with_alpha(style.accent, badge_a));
            canvas.icon_centered(
                "play_arrow",
                cx,
                cy,
                canvas.u(22.0),
                with_alpha(style.fg_accent, badge_a),
                badge_a,
            );
        }
        canvas.widget_target(
            WidgetAction::GameLaunch(i),
            row_x + i as f32 * (cover_w + gap),
            row_y,
            cover_w,
            cover_h,
        );
    }
    // Foot: focused game's name + detail at the bottom margin.
    let g = &games[focus];
    let foot_y = canvas.h - pad - foot_h;
    let launching = ctx.data.games_launching.as_deref() == Some(g.id.as_str());
    canvas.text_at(
        pad,
        foot_y + line_height(name_size) * 0.5,
        if launching {
            format!("Starting {}…", g.name)
        } else {
            g.name.clone()
        },
        name_size,
        700,
        style.ink,
        TextAnchor::Start,
        Some(inner_w),
    );
    canvas.text_at(
        pad,
        foot_y + line_height(name_size) + canvas.u(1.0) + line_height(detail_size) * 0.5,
        game_meta(g, ctx.data.now.naive_unix_seconds()),
        detail_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some(inner_w),
    );
}

fn paint_games_hero(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let g = &games[0];
    let corner = if canvas.radius > 0.0 {
        canvas.radius
    } else {
        canvas.u(28.0)
    };
    canvas.rect(
        0.0,
        0.0,
        canvas.w,
        canvas.h,
        corner,
        with_alpha(game_tint(&g.name, style), 0.22),
    );
    let art = [&g.hero, &g.header, &g.capsule]
        .iter()
        .find(|s| !s.is_empty())
        .copied()
        .map(|s| s.as_str())
        .unwrap_or("");
    if !art.is_empty() {
        canvas.items.push(DrawItem::Image {
            x: 0.0,
            y: 0.0,
            w: canvas.w,
            h: canvas.h,
            source: art.to_string(),
            shape: None,
            corner,
            alpha: 1.0,
        });
    }
    // Left gradient scrim (Lucid horizontal fade), stepped bands.
    let bands = 20usize;
    for i in 0..bands {
        let frac = (i as f32 + 0.5) / bands as f32;
        let alpha = if frac < 0.55 {
            0.94 + (0.72 - 0.94) * (frac / 0.55)
        } else {
            0.72 + (0.12 - 0.72) * ((frac - 0.55) / 0.45)
        };
        let x0 = canvas.w * i as f32 / bands as f32;
        let w = canvas.w / bands as f32;
        canvas.rect(
            x0,
            0.0,
            w + 1.0,
            canvas.h,
            0.0,
            with_alpha(style.card_fill, alpha),
        );
    }
    // Left column, vertically centred: eyebrow, logo-or-name, detail, chip.
    let col_x = canvas.u(20.0);
    let col_w = (canvas.w * 0.62).max(1.0);
    let eye_size = canvas.u(10.0);
    let name_size = canvas.u(20.0);
    let detail_size = canvas.u(12.0);
    let chip_h = canvas.u(32.0);
    let logo_h = if g.logo.is_empty() {
        0.0
    } else {
        canvas.u(44.0)
    };
    let name_lines = if g.logo.is_empty() {
        wrap_text(&g.name, name_size, 700, col_w)
            .len()
            .min(2)
            .max(1)
    } else {
        0
    };
    let name_h = if g.logo.is_empty() {
        line_height(name_size) * name_lines as f32
    } else {
        logo_h
    };
    let gap6 = canvas.u(6.0);
    let total = line_height(eye_size)
        + gap6
        + name_h
        + gap6
        + line_height(detail_size)
        + canvas.u(2.0)
        + gap6
        + chip_h;
    let mut y = ((canvas.h - total) * 0.5).max(0.0);
    canvas.tracked_tabular_text_at(
        col_x,
        y + line_height(eye_size) * 0.5,
        "LAST PLAYED",
        eye_size,
        700,
        style.accent,
        TextAnchor::Start,
        Some(col_w),
        0.14,
    );
    y += line_height(eye_size) + gap6;
    if !g.logo.is_empty() {
        canvas.items.push(DrawItem::Image {
            x: col_x,
            y,
            w: col_w,
            h: logo_h,
            source: g.logo.clone(),
            shape: None,
            corner: 0.0,
            alpha: 1.0,
        });
        y += logo_h;
    } else {
        let lines = wrap_text(&g.name, name_size, 700, col_w);
        let mut ly = y + line_height(name_size) * 0.5;
        for line in lines.iter().take(2) {
            canvas.text_at(
                col_x,
                ly,
                line.clone(),
                name_size,
                700,
                style.ink,
                TextAnchor::Start,
                Some(col_w),
            );
            ly += line_height(name_size);
        }
        y += name_h;
    }
    y += gap6;
    canvas.text_at(
        col_x,
        y + line_height(detail_size) * 0.5,
        game_meta(g, ctx.data.now.naive_unix_seconds()),
        detail_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some(col_w),
    );
    y += line_height(detail_size) + canvas.u(2.0) + gap6;
    // Play chip (content-width pill; only the chip launches).
    let launching = ctx.data.games_launching.as_deref() == Some(g.id.as_str());
    let label = if launching { "Starting…" } else { "Play" };
    let icon_d = canvas.u(16.0);
    let chip_w = icon_d + canvas.u(6.0) + text_width(label, canvas.u(13.0), 700) + canvas.u(28.0);
    let hovered = game_hover(ctx, inst, 0) > 0.01;
    let chip_fill = if hovered {
        mix(style.accent, WHITE, 0.18)
    } else {
        style.accent
    };
    canvas.rect(col_x, y, chip_w, chip_h, chip_h * 0.5, chip_fill);
    canvas.icon_centered(
        "play_arrow",
        col_x + canvas.u(14.0) + icon_d * 0.5,
        y + chip_h * 0.5,
        icon_d,
        style.fg_accent,
        1.0,
    );
    canvas.text_at(
        col_x + canvas.u(14.0) + icon_d + canvas.u(6.0),
        y + chip_h * 0.5,
        label,
        canvas.u(13.0),
        700,
        style.fg_accent,
        TextAnchor::Start,
        None,
    );
    canvas.widget_target(WidgetAction::GameLaunch(0), col_x, y, chip_w, chip_h);
}

fn paint_games_list(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let games = ordered_games(inst, ctx);
    if games.is_empty() {
        paint_games_empty(canvas, style, ctx);
        return;
    }
    let head_size = canvas.u(10.0);
    let head_lh = line_height(head_size);
    let head_y = canvas.u(15.0);
    canvas.tracked_tabular_text_at(
        canvas.u(18.0),
        head_y + head_lh * 0.5,
        "GAMES",
        head_size,
        700,
        style.accent,
        TextAnchor::Start,
        None,
        0.14,
    );
    let title_w = text_width("GAMES", head_size, 700) + canvas.u(8.0);
    canvas.tabular_text_at(
        canvas.u(18.0) + title_w,
        head_y + head_lh * 0.5,
        format!("{} installed", games.len()),
        head_size,
        700,
        style.dim,
        TextAnchor::Start,
        None,
    );
    let row_h = canvas.u(52.0);
    let mut y = head_y + head_lh + canvas.u(4.0);
    let bottom = canvas.h - canvas.u(8.0);
    for (i, g) in games.iter().enumerate() {
        if y + row_h > bottom {
            break;
        }
        let prog = game_hover(ctx, inst, i);
        if prog > 0.01 {
            canvas.rect(
                canvas.u(8.0),
                y,
                canvas.w - canvas.u(16.0),
                row_h,
                canvas.u(8.0),
                with_alpha(style.ink, 0.06),
            );
        }
        let cy = y + row_h * 0.5;
        let cover_w = canvas.u(76.0);
        let cover_h = canvas.u(36.0);
        paint_game_cover(
            canvas,
            style,
            g,
            canvas.u(18.0),
            cy - cover_h * 0.5,
            cover_w,
            cover_h,
            true,
        );
        let tx = canvas.u(18.0) + cover_w + canvas.u(12.0);
        let play_d = canvas.u(18.0);
        let text_right = canvas.w - canvas.u(20.0) - play_d - canvas.u(8.0);
        let name_size = canvas.u(13.0);
        let det_size = canvas.u(11.0);
        let col_h = line_height(name_size) + canvas.u(1.0) + line_height(det_size);
        let top = cy - col_h * 0.5;
        canvas.text_at(
            tx,
            top + line_height(name_size) * 0.5,
            g.name.clone(),
            name_size,
            700,
            style.ink,
            TextAnchor::Start,
            Some((text_right - tx).max(1.0)),
        );
        let launching = ctx.data.games_launching.as_deref() == Some(g.id.as_str());
        canvas.text_at(
            tx,
            top + line_height(name_size) + canvas.u(1.0) + line_height(det_size) * 0.5,
            if launching {
                "Starting…".to_string()
            } else {
                game_meta(g, ctx.data.now.naive_unix_seconds())
            },
            det_size,
            520,
            if launching { style.accent } else { style.dim },
            TextAnchor::Start,
            Some((text_right - tx).max(1.0)),
        );
        if prog > 0.01 {
            canvas.icon_centered(
                "play_arrow",
                canvas.w - canvas.u(20.0) - play_d * 0.5,
                cy,
                play_d,
                with_alpha(style.accent, prog),
                prog,
            );
        }
        canvas.widget_target(
            WidgetAction::GameLaunch(i),
            canvas.u(8.0),
            y,
            canvas.w - canvas.u(16.0),
            row_h,
        );
        y += row_h;
    }
}

pub fn paint_games(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "hero" => paint_games_hero(canvas, inst, style, ctx),
        "list" => paint_games_list(canvas, inst, style, ctx),
        _ => paint_games_shelf(canvas, inst, style, ctx),
    }
}
