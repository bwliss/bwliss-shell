// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Lyrics widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Lyrics
// ---------------------------------------------------------------------------

pub fn lyrics_showing(ctx: &PaintContext<'_>, variant: &str) -> bool {
    match &ctx.data.lyrics {
        Some(lyrics) if !lyrics.is_empty() => ctx.data.lyrics_synced || variant == "classic",
        _ => false,
    }
}

fn media_position_ms(ctx: &PaintContext<'_>) -> u64 {
    ctx.data
        .media
        .as_ref()
        .map_or(0, |m| (m.position_secs.max(0.0) * 1000.0) as u64)
}

struct EffWord {
    text: String,
    start_ms: u64,
    end_ms: u64,
}

fn effective_words(line: &crate::status::LyricLine) -> Vec<EffWord> {
    if !line.words.is_empty() {
        return line
            .words
            .iter()
            .map(|w| EffWord {
                text: w.text.clone(),
                start_ms: w.start_ms,
                end_ms: w.end_ms,
            })
            .collect();
    }
    let parts: Vec<&str> = line.text.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let span = line.end_ms.saturating_sub(line.start_ms).max(1);
    let per = span / parts.len() as u64;
    parts
        .iter()
        .enumerate()
        .map(|(i, t)| EffWord {
            text: t.to_string(),
            start_ms: line.start_ms + per * i as u64,
            end_ms: line.start_ms + per * (i as u64 + 1),
        })
        .collect()
}

fn paint_lyrics_words(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, fg: Rgba, fg_lit: Rgba, fg_faint: Rgba) {
    let lyrics = ctx.data.lyrics.as_ref();
    let pos = media_position_ms(ctx);
    let idx = lyrics.and_then(|l| l.line_index_at(pos));
    let line = lyrics.and_then(|l| idx.and_then(|i| l.lines.get(i)));
    let pad = canvas.u(20.0);
    if line.is_none() {
        paint_lyrics_waiting(canvas, style, ctx, fg_faint);
        return;
    }
    let line = line.unwrap();
    let words = effective_words(line);
    let two_rows = inst.opts.lyrics_two_lines;
    let px = (canvas.h * if two_rows { 0.30 } else { 0.42 }).clamp(canvas.u(16.0), canvas.u(72.0));
    // Split into rows by width (Lucid splitRows: balanced halves).
    let avail = canvas.w - pad * 2.0;
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut row_w = 0.0f32;
    for (wi, w) in words.iter().enumerate() {
        let ww = text_width(&w.text, px, 640) + text_width(" ", px, 640);
        if !rows.last().unwrap().is_empty() && row_w + ww > avail && (!two_rows || rows.len() < 2) {
            rows.push(Vec::new());
            row_w = 0.0;
        }
        if two_rows && rows.len() == 2 && row_w + ww > avail {
            break;
        }
        rows.last_mut().unwrap().push(wi);
        row_w += ww;
    }
    if rows.len() > 2 {
        rows.truncate(2);
    }
    let hollow_idx = if inst.opts.lyrics_outline && words.len() > 3 {
        Some((idx.unwrap_or(0) * 2 + 1) % words.len())
    } else {
        None
    };
    let total_h = line_height(px) * rows.len() as f32;
    let mut y = (canvas.h - total_h) * 0.5;
    for row in &rows {
        let mut x = pad;
        for &wi in row {
            let w = &words[wi];
            let sung = pos >= w.start_ms;
            let now = sung && pos < w.end_ms;
            let size = if now { px * 1.12 } else { px };
            let color = if hollow_idx == Some(wi) {
                fg_faint
            } else if sung {
                fg_lit
            } else {
                fg
            };
            let wy = y + line_height(px) * 0.5;
            if hollow_idx == Some(wi) {
                // Outline stand-in: offset ghost in faint ink.
                canvas.text_at(x + 1.5, wy + 1.5, w.text.clone(), size, 640, with_alpha(fg, 0.35), TextAnchor::Start, None);
            }
            canvas.text_at(x, wy, w.text.clone(), size, 640, color, TextAnchor::Start, None);
            x += text_width(&w.text, px, 640) + text_width(" ", px, 640);
        }
        y += line_height(px);
    }
    if two_rows {
        if let Some(next) = lyrics.and_then(|l| idx.and_then(|i| l.lines.get(i + 1))) {
            if !next.text.trim().is_empty() {
                canvas.text_at(
                    pad,
                    canvas.h - canvas.u(18.0),
                    next.text.clone(),
                    canvas.u(14.0),
                    520,
                    fg_faint,
                    TextAnchor::Start,
                    Some(avail),
                );
            }
        }
    }
}

fn paint_lyrics_karaoke(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, fg: Rgba, fg_lit: Rgba, fg_faint: Rgba) {
    let _ = inst;
    let lyrics = ctx.data.lyrics.as_ref();
    let pos = media_position_ms(ctx);
    let idx = lyrics.and_then(|l| l.line_index_at(pos));
    let line = lyrics.and_then(|l| idx.and_then(|i| l.lines.get(i)));
    let pad = canvas.u(20.0);
    if line.is_none() {
        paint_lyrics_waiting(canvas, style, ctx, fg_faint);
        return;
    }
    let line = line.unwrap();
    let px = (canvas.h * 0.30).clamp(canvas.u(15.0), canvas.u(56.0));
    let cy = canvas.h * 0.5;
    let text = if line.text.trim().is_empty() { "•••".to_string() } else { line.text.clone() };
    // Fraction sung through the line, by words when timed else by span.
    let words = effective_words(line);
    let frac = if !words.is_empty() {
        let mut sung_chars = 0usize;
        let mut total = 0usize;
        for w in &words {
            total += w.text.chars().count() + 1;
            if pos >= w.end_ms {
                sung_chars += w.text.chars().count() + 1;
            } else if pos >= w.start_ms && w.end_ms > w.start_ms {
                let f = (pos - w.start_ms) as f32 / (w.end_ms - w.start_ms) as f32;
                sung_chars += (w.text.chars().count() as f32 * f) as usize;
                break;
            } else {
                break;
            }
        }
        if total > 0 { sung_chars as f32 / total as f32 } else { 0.0 }
    } else if line.end_ms > line.start_ms {
        ((pos.saturating_sub(line.start_ms)) as f32 / (line.end_ms - line.start_ms) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sung_count = (frac * text.chars().count() as f32).ceil() as usize;
    let prefix: String = text.chars().take(sung_count).collect();
    canvas.text_at(pad, cy, text.clone(), px, 680, fg, TextAnchor::Start, Some(canvas.w - pad * 2.0));
    if !prefix.is_empty() {
        canvas.text_at(pad, cy, prefix, px, 680, fg_lit, TextAnchor::Start, Some(canvas.w - pad * 2.0));
    }
}

fn paint_lyrics_classic(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, fg: Rgba, fg_lit: Rgba, fg_faint: Rgba) {
    let _ = inst;
    let lyrics = ctx.data.lyrics.as_ref();
    let pad = canvas.u(20.0);
    match lyrics {
        None => {
            paint_lyrics_waiting(canvas, style, ctx, fg_faint);
            return;
        }
        Some(l) if l.is_empty() => {
            paint_lyrics_waiting(canvas, style, ctx, fg_faint);
            return;
        }
        _ => {}
    }
    let lyrics = lyrics.unwrap();
    let pos = media_position_ms(ctx);
    let idx = lyrics.line_index_at(pos).unwrap_or(0);
    let px = (canvas.h * 0.09).clamp(canvas.u(14.0), canvas.u(24.0));
    let lh = line_height(px);
    let rows = ((canvas.h - canvas.u(24.0)) / lh).floor().max(1.0) as usize;
    let anchor = (rows / 3).max(1);
    let start = crate::status::lyrics_scroll_start(lyrics.lines.len(), Some(idx), rows, anchor);
    for (off, line) in lyrics.lines.iter().skip(start).take(rows).enumerate() {
        let li = start + off;
        let cy = canvas.u(12.0) + lh * off as f32 + lh * 0.5;
        let is_current = li == idx;
        let text = if line.text.trim().is_empty() { "•••".to_string() } else { line.text.clone() };
        canvas.text_at(
            pad,
            cy,
            text,
            if is_current { px * 1.15 } else { px },
            if is_current { 680 } else { 520 },
            if is_current { fg_lit } else if (li as i64 - idx as i64).abs() <= 1 { fg } else { fg_faint },
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0),
        );
    }
}

fn paint_lyrics_waiting(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>, fg_faint: Rgba) {
    let _ = style;
    let (icon, text) = match &ctx.data.lyrics {
        Some(l) if l.instrumental => ("music_note", "Instrumental"),
        _ => match &ctx.data.media {
            Some(m) if m.playing => ("search", "Finding the words…"),
            Some(_) => ("music_note", "Paused"),
            None => ("music_note", "Nothing playing"),
        },
    };
    canvas.icon_centered(icon, canvas.w * 0.5, canvas.h * 0.38, canvas.u(30.0), fg_faint, 0.9);
    canvas.text_at(
        canvas.w * 0.5,
        canvas.h * 0.62,
        text,
        canvas.u(15.0),
        560,
        fg_faint,
        TextAnchor::Center,
        Some(canvas.w - canvas.u(40.0)),
    );
    let _ = ctx;
}

pub fn paint_lyrics(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let card_on = inst.opts.lyrics_card;
    let (fg, fg_lit, fg_faint) = if card_on {
        (style.ink, style.accent, style.faint)
    } else {
        (WHITE, style.accent, with_alpha(WHITE, 0.5))
    };
    match inst.variant.as_str() {
        "karaoke" => paint_lyrics_karaoke(canvas, inst, style, ctx, fg, fg_lit, fg_faint),
        "classic" => paint_lyrics_classic(canvas, inst, style, ctx, fg, fg_lit, fg_faint),
        _ => paint_lyrics_words(canvas, inst, style, ctx, fg, fg_lit, fg_faint),
    }
}

