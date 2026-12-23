// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Lyrics widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `LyricsWidget.qml` + `lucidui/Lyrics.js` +
//! `LyricLine.qml`: words pop in as sung on centred balanced rows cut
//! into pages (unsung words keep their space but stay invisible),
//! karaoke fills letter by letter at a sung pace with ghost/next-line
//! transitions, and classic anchors the sung line at 42% height.
//! Empty lines are three filling pause dots. Transitions are derived
//! deterministically from the position inside each word/line, so a
//! static frame lands exactly where Lucid's behaviours pass through.

use super::*;
use crate::render::TextGlow;
use crate::status::{
    interlude_dot_fill, interlude_dot_swell, line_has_word_timings, lyric_line_bg_words,
    lyric_line_words, word_glow_pulse, LyricLine, LyricWord,
};

pub fn lyrics_showing(ctx: &PaintContext<'_>, _variant: &str) -> bool {
    matches!(&ctx.data.lyrics, Some(lyrics) if !lyrics.is_empty())
}

/// Interpolated playback position in ms: prefer the media animator's
/// live position (Lucid's FrameAnimation) over the stepped snapshot.
fn media_position_ms(ctx: &PaintContext<'_>) -> u64 {
    if let Some(anim) = ctx.media_animation {
        return (anim.live_position_secs.max(0.0) * 1000.0) as u64;
    }
    ctx.data
        .media
        .as_ref()
        .map_or(0, |m| (m.position_secs.max(0.0) * 1000.0) as u64)
}

fn letters_sung(word: &LyricWord, pos_ms: u64) -> f32 {
    let chars: Vec<char> = word.text.chars().collect();
    let n = chars.len();
    if n == 0 || pos_ms <= word.start_ms {
        return 0.0;
    }
    let d = word.end_ms.saturating_sub(word.start_ms);
    if d == 0 || pos_ms >= word.end_ms {
        return n as f32;
    }
    const PACE_MS: u64 = 70;
    let mut hold = d.saturating_sub(n as u64 * PACE_MS);
    let mut pace = if hold > 0 { PACE_MS } else { d / n as u64 };
    let mut held: Option<usize> = None;
    if hold > 0 {
        const VOWELS: &str = "aeiouyàáâãäåèéêëìíîïòóôõöùúûüýæœAEIOUYÀÁÂÃÄÅÈÉÊËÌÍÎÏÒÓÔÕÖÙÚÛÜÝÆŒ";
        for i in (0..n).rev() {
            if VOWELS.contains(chars[i]) {
                held = Some(i);
                break;
            }
        }
        if held.is_none() {
            pace = d / n as u64;
            hold = 0;
        }
    }
    let mut at = pos_ms - word.start_ms;
    for k in 0..n {
        let slot = pace + if held == Some(k) { hold } else { 0 };
        if slot == 0 {
            return n as f32;
        }
        if at < slot {
            return k as f32 + at as f32 / slot as f32;
        }
        at -= slot;
    }
    n as f32
}

/// Sung prefix clipped to the interpolated advance width (Lucid fillW).
fn sung_prefix(word: &LyricWord, sung: f32, size: f32, weight: u16) -> String {
    let chars: Vec<char> = word.text.chars().collect();
    if sung <= 0.0 || chars.is_empty() {
        return String::new();
    }
    if sung >= chars.len() as f32 {
        return word.text.clone();
    }
    let whole = sung.floor() as usize;
    let frac = sung - whole as f32;
    let prefix: String = chars.iter().take(whole).collect();
    let next: String = prefix.clone() + &chars[whole].to_string();
    let w0 = text_width(&prefix, size, weight);
    let w1 = text_width(&next, size, weight);
    fit_text_clip(&word.text, size, weight, w0 + (w1 - w0) * frac)
}

/// Text through Lucid's soft shadow when the words sit bare on the
/// wallpaper (card off), plain text on a card.
#[allow(clippy::too_many_arguments)]
fn lyric_text(
    canvas: &mut Canvas,
    shadow: bool,
    x: f32,
    cy: f32,
    text: &str,
    size: f32,
    weight: u16,
    color: Rgba,
    anchor: TextAnchor,
    max_width: Option<f32>,
) {
    if shadow {
        canvas.shadow_text(x, cy, text, size, weight, color, anchor, max_width, true);
    } else {
        canvas.text_at(x, cy, text, size, weight, color, anchor, max_width);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_pause_dots(
    canvas: &mut Canvas,
    anchor_x: f32,
    cy: f32,
    px: f32,
    gap01: f32,
    elapsed_secs: f32,
    accent: Rgba,
    current: bool,
    centered: bool,
) {
    let radius = (px * 0.11).max(1.5);
    let spacing = radius * 3.6;
    let progress = gap01.clamp(0.0, 1.0);
    for index in 0..3 {
        let fill = interlude_dot_fill(progress, index);
        let swell = if current {
            interlude_dot_swell(progress, index, elapsed_secs)
        } else {
            0.0
        };
        let r = (radius * (1.0 + swell)).max(0.4);
        let alpha = if current {
            0.32 + 0.68 * fill
        } else {
            0.32
        };
        let cx = if centered {
            anchor_x + (index as f32 - 1.0) * spacing
        } else {
            anchor_x + index as f32 * spacing
        };
        canvas.circle(cx, cy, r, with_alpha(accent, accent[3] * alpha));
    }
}

fn gap_progress(start_ms: u64, end_ms: u64, pos_ms: u64) -> f32 {
    if end_ms > start_ms {
        ((pos_ms.saturating_sub(start_ms)) as f32 / (end_ms - start_ms) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_widget_word_expr(
    canvas: &mut Canvas,
    shadow: bool,
    x: f32,
    cy: f32,
    word: &LyricWord,
    size: f32,
    weight: u16,
    color: Rgba,
    pos_ms: u64,
    glow_color: Option<Rgba>,
    allow_glow: bool,
) {
    lyric_text(
        canvas,
        shadow,
        x,
        cy,
        &word.text,
        size,
        weight,
        color,
        TextAnchor::Start,
        None,
    );
    if !allow_glow {
        return;
    }
    let pulse = word_glow_pulse(word, pos_ms);
    if pulse <= 0.01 {
        return;
    }
    if let Some(glow) = glow_color {
        canvas.text_glow(TextGlow {
            color: with_alpha(glow, glow[3] * 0.85),
            radius: size * 0.36,
            intensity: (pulse * 2.0).clamp(0.0, 4.0),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_widget_karaoke_word(
    canvas: &mut Canvas,
    shadow: bool,
    x: f32,
    cy: f32,
    word: &LyricWord,
    size: f32,
    weight: u16,
    base: Rgba,
    lit: Rgba,
    glow_color: Rgba,
    pos_ms: u64,
    allow_glow: bool,
) {
    let sung = letters_sung(word, pos_ms);
    if sung <= 0.0 {
        lyric_text(
            canvas,
            shadow,
            x,
            cy,
            &word.text,
            size,
            weight,
            base,
            TextAnchor::Start,
            None,
        );
        return;
    }
    let count = word.text.chars().count();
    lyric_text(
        canvas,
        shadow,
        x,
        cy,
        &word.text,
        size,
        weight,
        base,
        TextAnchor::Start,
        None,
    );
    let lit_text = if sung >= count as f32 {
        word.text.clone()
    } else {
        sung_prefix(word, sung, size, weight)
    };
    if !lit_text.is_empty() {
        lyric_text(
            canvas,
            shadow,
            x,
            cy,
            &lit_text,
            size,
            weight,
            lit,
            TextAnchor::Start,
            None,
        );
    }
    if allow_glow {
        let pulse = word_glow_pulse(word, pos_ms);
        if pulse > 0.01 {
            canvas.text_glow(TextGlow {
                color: with_alpha(glow_color, glow_color[3] * 0.85),
                radius: size * 0.36,
                intensity: (pulse * 2.0).clamp(0.0, 4.0),
            });
        }
    }
}

fn paint_pause_center(
    canvas: &mut Canvas,
    ctx: &PaintContext<'_>,
    px: f32,
    gap01: f32,
    accent: Rgba,
    current: bool,
) {
    let elapsed = ctx.frame_seconds;
    paint_pause_dots(
        canvas,
        canvas.w * 0.5,
        canvas.h * 0.5,
        px,
        gap01,
        elapsed,
        accent,
        current,
        true,
    );
}

fn paint_lyrics_waiting(canvas: &mut Canvas, ctx: &PaintContext<'_>, fg_faint: Rgba, shadow: bool) {
    let text = match &ctx.data.lyrics {
        Some(l) if l.instrumental => "Instrumental",
        _ => match &ctx.data.media {
            Some(_) => "No lyrics for this track",
            None => "Nothing playing",
        },
    };
    lyric_text(
        canvas,
        shadow,
        canvas.w * 0.5,
        canvas.h * 0.5,
        text,
        canvas.u(16.0),
        520,
        fg_faint,
        TextAnchor::Center,
        Some((canvas.w - canvas.u(40.0)).max(1.0)),
    );
}

fn pause_gap01(line: &LyricLine, pos: u64) -> f32 {
    if line.end_ms > line.start_ms && pos >= line.start_ms {
        ((pos - line.start_ms) as f32 / (line.end_ms - line.start_ms) as f32).clamp(0.0, 1.0)
    } else if pos < line.start_ms && line.start_ms > 0 {
        (pos as f32 / line.start_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Lucid `pagesOf`: chunk a line's words into caption pages.
fn lyrics_pages(words: &[LyricWord], two_rows: bool) -> Vec<Vec<usize>> {
    let (char_limit, word_limit) = if two_rows { (34usize, 9usize) } else { (20, 5) };
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut chars = 0usize;
    for (i, w) in words.iter().enumerate() {
        let n = w.text.chars().count();
        if !cur.is_empty() && (chars + n > char_limit || cur.len() >= word_limit) {
            out.push(std::mem::take(&mut cur));
            chars = 0;
        }
        cur.push(i);
        chars += n + 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Lucid `Lyrics.splitRows`: two rows as even as their letters allow.
fn lyrics_split_rows(page: &[usize], words: &[LyricWord]) -> Vec<Vec<usize>> {
    if page.len() < 2 {
        return vec![page.to_vec()];
    }
    let seg_len = |from: usize, to: usize| -> i64 {
        (from..to)
            .map(|k| words[page[k]].text.chars().count() as i64 + if k > from { 1 } else { 0 })
            .sum()
    };
    let mut best = 1usize;
    let mut best_score = f64::INFINITY;
    for k in 1..page.len() {
        let d = seg_len(0, k) - seg_len(k, page.len());
        let score = d.unsigned_abs() as f64 + if d < 0 { 0.5 } else { 0.0 };
        if score < best_score {
            best_score = score;
            best = k;
        }
    }
    vec![page[..best].to_vec(), page[best..].to_vec()]
}

fn paint_lyrics_words(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    _style: &Style,
    ctx: &PaintContext<'_>,
    fg: Rgba,
    fg_lit: Rgba,
    fg_faint: Rgba,
    shadow: bool,
) {
    let lyrics = ctx.data.lyrics.as_ref();
    let pos = media_position_ms(ctx);
    let elapsed = ctx.frame_seconds;
    let pad = canvas.u(20.0);
    let px_intro = (canvas.h * 0.42).clamp(canvas.u(16.0), canvas.u(72.0));
    if let Some((start, end)) = lyrics.and_then(|l| l.interlude_at(pos)) {
        paint_pause_center(
            canvas,
            ctx,
            px_intro,
            gap_progress(start, end, pos),
            fg_lit,
            true,
        );
        return;
    }
    let idx = lyrics.and_then(|l| l.line_index_at(pos));
    let Some((lyrics, idx)) = lyrics.zip(idx) else {
        if let Some(first) = lyrics.and_then(|l| l.lines.first()) {
            let gap = if first.start_ms > 0 {
                (pos as f32 / first.start_ms as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            paint_pause_center(canvas, ctx, px_intro, gap, fg_lit, true);
            return;
        }
        paint_lyrics_waiting(canvas, ctx, fg_faint, shadow);
        return;
    };
    let group = lyrics.line_group(idx);
    let group_lines: Vec<&LyricLine> = group
        .clone()
        .filter_map(|index| lyrics.lines.get(index))
        .filter(|line| !line.text.trim().is_empty())
        .collect();
    let words = lyric_line_words(&lyrics.lines[idx]);
    if words.is_empty() && group_lines.is_empty() {
        paint_pause_center(
            canvas,
            ctx,
            px_intro,
            pause_gap01(&lyrics.lines[idx], pos),
            fg_lit,
            true,
        );
        return;
    }
    let has_bg = group_lines
        .iter()
        .any(|line| !lyric_line_bg_words(line).is_empty());
    if group_lines.len() <= 1 && !has_bg {
        let two_rows = inst.opts.lyrics_two_lines;
        // Without real word timestamps there is no word to page by:
        // show the whole line as one page (words light uniformly via
        // their zero-width timings) instead of flipping pages on
        // invented timings.
        let timed = line_has_word_timings(&lyrics.lines[idx]);
        let word_idx = if timed {
            words.iter().rposition(|w| pos >= w.start_ms).unwrap_or(0)
        } else {
            0
        };
        let pages = if timed {
            lyrics_pages(&words, two_rows)
        } else {
            vec![(0..words.len()).collect::<Vec<usize>>()]
        };
        let page_no = pages.iter().position(|page| page.contains(&word_idx)).unwrap_or(0);
        let shown: Vec<usize> = pages.get(page_no).cloned().unwrap_or_default();
        let hollow: Option<usize> = if inst.opts.lyrics_outline && shown.len() >= 2 {
            let key = format!("{}\u{1}{}", lyrics.lines[idx].text, page_no);
            let mut h: u32 = 5381;
            for unit in key.encode_utf16() {
                h = h.wrapping_mul(33) ^ u32::from(unit);
            }
            if h % 3 == 0 {
                None
            } else {
                let fit: Vec<usize> = shown
                    .iter()
                    .copied()
                    .filter(|&i| words[i].text.chars().count() >= 3)
                    .collect();
                if fit.is_empty() {
                    None
                } else {
                    Some(fit[(h >> 2) as usize % fit.len()])
                }
            }
        } else {
            None
        };
        let rows: Vec<Vec<usize>> = if two_rows {
            lyrics_split_rows(&shown, &words)
        } else {
            vec![shown.clone()]
        };
        let avail_w = (canvas.w - pad * 2.0).max(1.0);
        let avail_h = (canvas.h - pad * 2.0).max(1.0);
        let base_px = (canvas.h * if two_rows { 0.30 } else { 0.42 })
            .clamp(canvas.u(16.0), canvas.u(72.0));
        let measure = |px: f32, row: &[usize]| -> f32 {
            let spacing = (px * 0.28).round();
            let mut total = 0.0;
            for (pos, &wi) in row.iter().enumerate() {
                if pos > 0 && words[row[pos - 1]].space_after {
                    total += spacing;
                }
                total += text_width(&words[wi].text, px, 760);
            }
            total
        };
        let max_row_w = rows.iter().map(|r| measure(base_px, r)).fold(0.0f32, f32::max);
        let raw_h = line_height(base_px) * rows.len() as f32
            - (base_px * 0.12).round() * rows.len().saturating_sub(1) as f32;
        let fit_scale = (avail_w / max_row_w.max(1.0))
            .min(avail_h / raw_h.max(1.0))
            .min(1.0);
        let px = base_px * fit_scale;
        let spacing = (px * 0.28).round();
        let lh = line_height(px);
        let row_gap = -(px * 0.12).round();
        let total_h = lh * rows.len() as f32 + row_gap * rows.len().saturating_sub(1) as f32;
        let mut y = canvas.h * 0.5 - total_h * 0.5 + lh * 0.5;
        for row in &rows {
            let rw = measure(px, row);
            let mut x = (canvas.w - rw) * 0.5;
            for &wi in row {
                let w = &words[wi];
                let ww = text_width(&w.text, px, 760);
                if pos >= w.start_ms {
                    let age = pos - w.start_ms;
                    let opacity = (age as f32 / 180.0).clamp(0.0, 1.0);
                    let now = pos < w.end_ms;
                    let mut color = if hollow == Some(wi) {
                        fg_faint
                    } else if now {
                        fg_lit
                    } else {
                        fg
                    };
                    color = with_alpha(color, color[3] * opacity);
                    let glow = if hollow == Some(wi) || opacity <= 0.001 {
                        None
                    } else {
                        Some(with_alpha(fg_lit, opacity * 0.85))
                    };
                    paint_widget_word_expr(
                        canvas,
                        shadow,
                        x,
                        y,
                        w,
                        px,
                        760,
                        color,
                        pos,
                        glow,
                        true,
                    );
                }
                x += ww + if w.space_after { spacing } else { 0.0 };
            }
            y += lh + row_gap;
        }
        return;
    }
    let two_rows = inst.opts.lyrics_two_lines;
    let base_px = (canvas.h * if group_lines.len() > 1 { 0.24 } else { 0.34 })
        .clamp(canvas.u(15.0), canvas.u(64.0));
    let sub_px = (base_px * 0.58).max(canvas.u(10.0));
    let spacing = (base_px * 0.28).round();
    let sub_spacing = (sub_px * 0.28).round();
    let avail_w = (canvas.w - pad * 2.0).max(1.0);
    let avail_h = (canvas.h - pad * 2.0).max(1.0);
    let row_w = |words: &[LyricWord], px: f32, spacing: f32| -> f32 {
        words
            .iter()
            .enumerate()
            .map(|(index, word)| {
                text_width(&word.text, px, 760)
                    + if index > 0 && words[index - 1].space_after {
                        spacing
                    } else {
                        0.0
                    }
            })
            .sum()
    };
    let mut max_w = 0.0f32;
    let mut raw_h = 0.0f32;
    let lh = line_height(base_px);
    let sub_lh = line_height(sub_px);
    let sub_gap = canvas.u(2.0).max(1.0);
    for line in &group_lines {
        let words = lyric_line_words(line);
        let bg = lyric_line_bg_words(line);
        if !words.is_empty() {
            max_w = max_w.max(row_w(&words, base_px, spacing));
            raw_h += lh;
        }
        if !bg.is_empty() {
            max_w = max_w.max(row_w(&bg, sub_px, sub_spacing));
            raw_h += sub_gap + sub_lh;
        }
    }
    let fit = (avail_w / max_w.max(1.0))
        .min(avail_h / raw_h.max(1.0))
        .min(1.0);
    let px = base_px * fit;
    let sub_px = sub_px * fit;
    let spacing = (px * 0.28).round();
    let sub_spacing = (sub_px * 0.28).round();
    let lh = line_height(px);
    let sub_lh = line_height(sub_px);
    let mut y = canvas.h * 0.5 - raw_h * fit * 0.5;
    for line in &group_lines {
        let words = lyric_line_words(line);
        let bg = lyric_line_bg_words(line);
        if !words.is_empty() {
            let rw = row_w(&words, px, spacing);
            let mut x = if line.opposite_voice {
                (canvas.w - pad - rw).max(pad)
            } else {
                (canvas.w - rw) * 0.5
            };
            let cy = y + lh * 0.5;
            for w in &words {
                let ww = text_width(&w.text, px, 760);
                if pos >= w.start_ms {
                    let age = pos - w.start_ms;
                    let opacity = (age as f32 / 180.0).clamp(0.0, 1.0);
                    let now = pos < w.end_ms;
                    let color = with_alpha(if now { fg_lit } else { fg }, (if now { fg_lit } else { fg })[3] * opacity);
                    let glow = Some(with_alpha(fg_lit, opacity * 0.85));
                    paint_widget_word_expr(
                        canvas,
                        shadow,
                        x,
                        cy,
                        w,
                        px,
                        760,
                        color,
                        pos,
                        glow,
                        opacity > 0.001,
                    );
                }
                x += ww + if w.space_after { spacing } else { 0.0 };
            }
            y += lh;
        }
        if !bg.is_empty() {
            y += sub_gap;
            let rw = row_w(&bg, sub_px, sub_spacing);
            let mut x = if line.opposite_voice {
                (canvas.w - pad - rw).max(pad)
            } else {
                (canvas.w - rw) * 0.5
            };
            let cy = y + sub_lh * 0.5;
            for w in &bg {
                let ww = text_width(&w.text, sub_px, 600);
                paint_widget_karaoke_word(
                    canvas,
                    shadow,
                    x,
                    cy,
                    w,
                    sub_px,
                    600,
                    with_alpha(fg, 0.45),
                    fg_lit,
                    fg_lit,
                    pos,
                    true,
                );
                x += ww + if w.space_after { sub_spacing } else { 0.0 };
            }
            y += sub_lh;
        }
    }
    let _ = (two_rows, elapsed, fg_faint);
}

#[allow(clippy::too_many_arguments)]
fn paint_karaoke_row(
    canvas: &mut Canvas,
    shadow: bool,
    words: &[LyricWord],
    pos: u64,
    px: f32,
    cy: f32,
    cx: f32,
    weight: u16,
    base: Rgba,
    lit: Rgba,
    glow_color: Rgba,
    _lift_now: bool,
    allow_glow: bool,
) {
    let spacing = (px * 0.26).round();
    let mut row_w = 0.0;
    for (index, word) in words.iter().enumerate() {
        if index > 0 && words[index - 1].space_after {
            row_w += spacing;
        }
        row_w += text_width(&word.text, px, weight);
    }
    let mut x = cx - row_w * 0.5;
    for w in words {
        paint_widget_karaoke_word(
            canvas,
            shadow,
            x,
            cy,
            w,
            px,
            weight,
            base,
            lit,
            glow_color,
            pos,
            allow_glow,
        );
        x += text_width(&w.text, px, weight) + if w.space_after { spacing } else { 0.0 };
    }
}

fn paint_lyrics_karaoke(
    canvas: &mut Canvas,
    _inst: &WidgetInstance,
    _style: &Style,
    ctx: &PaintContext<'_>,
    _fg: Rgba,
    fg_lit: Rgba,
    fg_faint: Rgba,
    shadow: bool,
) {
    let lyrics = ctx.data.lyrics.as_ref();
    let pos = media_position_ms(ctx);
    let elapsed = ctx.frame_seconds;
    let base_px = (canvas.h * 0.30).clamp(canvas.u(15.0), canvas.u(56.0));
    let avail_w = (canvas.w - canvas.u(40.0)).max(1.0);
    if let Some((start, end)) = lyrics.and_then(|l| l.interlude_at(pos)) {
        paint_pause_center(
            canvas,
            ctx,
            base_px,
            gap_progress(start, end, pos),
            fg_lit,
            true,
        );
        return;
    }
    let idx = lyrics.and_then(|l| l.line_index_at(pos));
    let line = lyrics.and_then(|l| idx.and_then(|i| l.lines.get(i)));
    let Some((lyrics, idx, line)) = lyrics.zip(idx).zip(line).map(|((l, i), line)| (l, i, line))
    else {
        if let Some(l) = lyrics.filter(|l| !l.lines.is_empty()) {
            let first = &l.lines[0];
            paint_pause_center(
                canvas,
                ctx,
                base_px,
                pause_gap01(first, pos),
                fg_lit,
                true,
            );
            return;
        }
        paint_lyrics_waiting(canvas, ctx, fg_faint, shadow);
        return;
    };
    if line.text.trim().is_empty() {
        paint_pause_center(
            canvas,
            ctx,
            base_px,
            pause_gap01(line, pos),
            fg_lit,
            true,
        );
        return;
    }
    let group = lyrics.line_group(idx);
    let group_lines: Vec<&LyricLine> = group
        .clone()
        .filter_map(|index| lyrics.lines.get(index))
        .filter(|line| !line.text.trim().is_empty())
        .collect();
    let words = lyric_line_words(line);
    if words.is_empty() {
        paint_pause_center(
            canvas,
            ctx,
            base_px,
            pause_gap01(line, pos),
            fg_lit,
            true,
        );
        return;
    }
    let has_bg = group_lines
        .iter()
        .any(|line| !lyric_line_bg_words(line).is_empty());
    if group_lines.len() <= 1 && !has_bg {
        let spacing0 = (base_px * 0.26).round();
        let mut row_w0 = 0.0;
        for (index, word) in words.iter().enumerate() {
            if index > 0 && words[index - 1].space_after {
                row_w0 += spacing0;
            }
            row_w0 += text_width(&word.text, base_px, 720);
        }
        let fit = (avail_w / row_w0.max(1.0)).min(1.0);
        let px_fit = base_px * fit;
        let age = pos.saturating_sub(line.start_ms);
        let t400 = (age as f32 / 400.0).clamp(0.0, 1.0);
        let e400 = glint::motion::out_cubic(t400);
        let px = px_fit * (0.62 + 0.38 * e400);
        let col_spacing = (px_fit * 0.35).round();
        let lh_cur = line_height(px);
        let next_px = px_fit * 0.62;
        let lh_next = line_height(next_px);
        let has_prev = idx > 0;
        let has_next = idx + 1 < lyrics.lines.len();
        let block_h = lh_cur + col_spacing + if has_next { lh_next } else { 0.0 };
        let shift = (1.0 - e400) * (px_fit * 1.3 + col_spacing);
        let block_top = (canvas.h - block_h) * 0.5 + shift;
        let cy = block_top + lh_cur * 0.5;
        if age < 400 && has_prev {
            let prev = &lyrics.lines[idx - 1];
            if !prev.text.trim().is_empty() {
                let ghost_px = px_fit * (1.0 - 0.3 * e400);
                let ghost_cy = cy - px_fit * 1.6 * e400;
                let gcolor = with_alpha(fg_lit, fg_lit[3] * 0.9 * (1.0 - t400));
                lyric_text(
                    canvas,
                    shadow,
                    canvas.w * 0.5,
                    ghost_cy,
                    prev.text.trim(),
                    ghost_px,
                    720,
                    gcolor,
                    TextAnchor::Center,
                    Some(avail_w),
                );
            }
        }
        paint_karaoke_row(
            canvas,
            shadow,
            &words,
            pos,
            px,
            cy,
            canvas.w * 0.5,
            720,
            with_alpha(fg_faint, fg_faint[3] * 0.72),
            fg_lit,
            fg_lit,
            true,
            true,
        );
        if has_next {
            let next = &lyrics.lines[idx + 1];
            if !next.text.trim().is_empty() {
                let e2 = if age <= 180 {
                    0.0
                } else {
                    ((age - 180) as f32 / 280.0).clamp(0.0, 1.0)
                };
                let dy = (1.0 - glint::motion::out_cubic(e2)) * px_fit * 0.5;
                let ncy = block_top + lh_cur + col_spacing + lh_next * 0.5 + dy;
                let ncolor = with_alpha(fg_faint, fg_faint[3] * e2);
                lyric_text(
                    canvas,
                    shadow,
                    canvas.w * 0.5,
                    ncy,
                    next.text.trim(),
                    next_px,
                    600,
                    ncolor,
                    TextAnchor::Center,
                    Some(avail_w),
                );
            }
        }
        return;
    }
    let base_px = (canvas.h * 0.24).clamp(canvas.u(14.0), canvas.u(48.0));
    let sub_px = (base_px * 0.56).max(canvas.u(9.0));
    let row_w = |words: &[LyricWord], px: f32, weight: u16| -> f32 {
        let spacing = (px * 0.26).round();
        words
            .iter()
            .enumerate()
            .map(|(index, word)| {
                text_width(&word.text, px, weight)
                    + if index > 0 && words[index - 1].space_after {
                        spacing
                    } else {
                        0.0
                    }
            })
            .sum()
    };
    let mut max_w = 0.0f32;
    let mut raw_h = 0.0f32;
    let col_gap = canvas.u(6.0).max(2.0);
    let sub_gap = canvas.u(2.0).max(1.0);
    for line in &group_lines {
        let words = lyric_line_words(line);
        let bg = lyric_line_bg_words(line);
        if !words.is_empty() {
            max_w = max_w.max(row_w(&words, base_px, 720));
            raw_h += line_height(base_px);
        }
        if !bg.is_empty() {
            max_w = max_w.max(row_w(&bg, sub_px, 600));
            raw_h += sub_gap + line_height(sub_px);
        }
        raw_h += col_gap;
    }
    let fit = (avail_w / max_w.max(1.0))
        .min((canvas.h - canvas.u(30.0)).max(1.0) / raw_h.max(1.0))
        .min(1.0);
    let px = base_px * fit;
    let sub_px = sub_px * fit;
    let mut y = canvas.h * 0.5 - raw_h * fit * 0.5;
    for line in &group_lines {
        let words = lyric_line_words(line);
        let bg = lyric_line_bg_words(line);
        if !words.is_empty() {
            let lh = line_height(px);
            paint_karaoke_row(
                canvas,
                shadow,
                &words,
                pos,
                px,
                y + lh * 0.5,
                canvas.w * 0.5,
                720,
                with_alpha(fg_faint, fg_faint[3] * 0.72),
                fg_lit,
                fg_lit,
                true,
                true,
            );
            y += lh;
        }
        if !bg.is_empty() {
            y += sub_gap;
            let lh = line_height(sub_px);
            paint_karaoke_row(
                canvas,
                shadow,
                &bg,
                pos,
                sub_px,
                y + lh * 0.5,
                canvas.w * 0.5,
                600,
                with_alpha(fg_lit, fg_lit[3] * 0.35),
                fg_lit,
                fg_lit,
                false,
                true,
            );
            y += lh;
        }
        y += col_gap;
    }
    let _ = (elapsed, _fg);
}

struct ClassicWord {
    word: LyricWord,
    x: f32,
}

struct ClassicRow {
    y: f32,
    words: Vec<ClassicWord>,
}

enum ClassicBlockKind {
    Line(usize),
    Interlude { start_ms: u64, end_ms: u64 },
}

struct ClassicBlock {
    kind: ClassicBlockKind,
    top: f32,
    height: f32,
    rows: Vec<ClassicRow>,
    sub_rows: Vec<ClassicRow>,
}

fn classic_edge_fade(row_top: f32, row_h: f32, fade_zone: f32, height: f32) -> f32 {
    let top_t = row_top / fade_zone;
    let bottom_t = (height - (row_top + row_h)) / fade_zone;
    let t = top_t.min(bottom_t).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn classic_bottom_fade(row_top: f32, row_h: f32, fade_zone: f32, height: f32) -> f32 {
    let t = ((height - (row_top + row_h)) / fade_zone).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn classic_wrap_rows(
    words: Vec<LyricWord>,
    px: f32,
    weight: u16,
    avail_w: f32,
    space_w: f32,
    align_right: bool,
    top: f32,
    row_h: f32,
) -> Vec<ClassicRow> {
    let mut rows: Vec<Vec<LyricWord>> = Vec::new();
    let mut row: Vec<LyricWord> = Vec::new();
    let mut at = 0.0f32;
    for word in words {
        let ww = text_width(&word.text, px, weight);
        let add = if row.is_empty() {
            ww
        } else if row.last().is_some_and(|prev: &LyricWord| prev.space_after) {
            space_w + ww
        } else {
            ww
        };
        if !row.is_empty() && at + add > avail_w {
            rows.push(std::mem::take(&mut row));
            at = ww;
        } else {
            at += add;
        }
        row.push(word);
    }
    if !row.is_empty() {
        rows.push(row);
    }
    let mut out = Vec::with_capacity(rows.len());
    for (r, words) in rows.iter().enumerate() {
        let row_w: f32 = words
            .iter()
            .enumerate()
            .map(|(index, word)| {
                text_width(&word.text, px, weight)
                    + if index > 0 && words[index - 1].space_after {
                        space_w
                    } else {
                        0.0
                    }
            })
            .sum();
        let mut x = if align_right {
            (avail_w - row_w).max(0.0)
        } else {
            0.0
        };
        let mut placed = Vec::with_capacity(words.len());
        for word in words {
            let ww = text_width(&word.text, px, weight);
            placed.push(ClassicWord {
                word: word.clone(),
                x,
            });
            x += ww + if word.space_after { space_w } else { 0.0 };
        }
        out.push(ClassicRow {
            y: top + r as f32 * row_h,
            words: placed,
        });
    }
    out
}

fn paint_lyrics_classic(
    canvas: &mut Canvas,
    _inst: &WidgetInstance,
    _style: &Style,
    ctx: &PaintContext<'_>,
    fg: Rgba,
    fg_lit: Rgba,
    fg_faint: Rgba,
    shadow: bool,
) {
    let Some(lyrics) = ctx.data.lyrics.as_ref() else {
        paint_lyrics_waiting(canvas, ctx, fg_faint, shadow);
        return;
    };
    if lyrics.lines.is_empty() {
        paint_lyrics_waiting(canvas, ctx, fg_faint, shadow);
        return;
    }
    let pos = media_position_ms(ctx);
    let elapsed = ctx.frame_seconds;
    let weight = 700u16;
    let base = (canvas.w * 0.062).clamp(canvas.u(15.0), canvas.u(32.0));
    let cap = (canvas.h * 0.17).max(canvas.u(12.0));
    let px = base.min(cap).max(canvas.u(12.0));
    let sub_px = (px * 0.62).max(canvas.u(9.0));
    let lh = line_height(px);
    let sub_lh = line_height(sub_px);
    let pad = canvas.u(18.0);
    let avail_w = (canvas.w - pad * 2.0).max(1.0);
    let space_w = text_width(" ", px, weight).max(px * 0.22);
    let sub_space_w = text_width(" ", sub_px, 600).max(sub_px * 0.22);
    let line_gap = canvas.u(10.0) + px * 0.24;
    let sub_gap = canvas.u(2.0).max(1.0);
    let synced = lyrics.synced;
    let interludes = if synced {
        lyrics.interludes()
    } else {
        Vec::new()
    };
    let mut pending = std::collections::VecDeque::from(interludes);
    let mut blocks: Vec<ClassicBlock> = Vec::new();
    let mut line_blocks: Vec<Option<usize>> = vec![None; lyrics.lines.len()];
    let mut top = 0.0f32;
    for (index, line) in lyrics.lines.iter().enumerate() {
        while let Some((start_ms, end_ms)) = pending
            .front()
            .copied()
            .filter(|(_, end)| *end <= line.start_ms)
        {
            pending.pop_front();
            blocks.push(ClassicBlock {
                kind: ClassicBlockKind::Interlude { start_ms, end_ms },
                top,
                height: lh,
                rows: Vec::new(),
                sub_rows: Vec::new(),
            });
            top += lh + line_gap;
        }
        if line.text.trim().is_empty() {
            continue;
        }
        let rows = classic_wrap_rows(
            lyric_line_words(line),
            px,
            weight,
            avail_w,
            space_w,
            line.opposite_voice,
            0.0,
            lh,
        );
        let sub_words = lyric_line_bg_words(line);
        let sub_rows = if sub_words.is_empty() {
            Vec::new()
        } else {
            classic_wrap_rows(
                sub_words,
                sub_px,
                600,
                avail_w,
                sub_space_w,
                line.opposite_voice,
                rows.len() as f32 * lh + sub_gap,
                sub_lh,
            )
        };
        let height = rows.len() as f32 * lh
            + if sub_rows.is_empty() {
                0.0
            } else {
                sub_gap + sub_rows.len() as f32 * sub_lh
            };
        line_blocks[index] = Some(blocks.len());
        blocks.push(ClassicBlock {
            kind: ClassicBlockKind::Line(index),
            top,
            height,
            rows,
            sub_rows,
        });
        top += height + line_gap;
    }
    while let Some((start_ms, end_ms)) = pending.pop_front() {
        blocks.push(ClassicBlock {
            kind: ClassicBlockKind::Interlude { start_ms, end_ms },
            top,
            height: lh,
            rows: Vec::new(),
            sub_rows: Vec::new(),
        });
        top += lh + line_gap;
    }
    let canvas_h = canvas.h;
    let fade_zone = canvas.u(46.0).min(canvas_h * 0.22).max(1.0);
    let anchor = canvas_h * 0.42;
    let target_for_block = |block_index: usize| -> f32 {
        let Some(block) = blocks.get(block_index) else {
            return 0.0;
        };
        let mut center = anchor;
        if block.height <= (canvas_h - 2.0 * fade_zone).max(0.0) {
            center = anchor.clamp(
                fade_zone + block.height * 0.5,
                canvas_h - fade_zone - block.height * 0.5,
            );
        }
        block.top + block.height * 0.5 - center
    };
    let interlude = if synced {
        lyrics.interlude_at(pos)
    } else {
        None
    };
    let current_idx = if synced && interlude.is_none() {
        lyrics.line_index_at(pos)
    } else {
        None
    };
    let active_block = if let Some((start, end)) = interlude {
        blocks.iter().position(|block| {
            matches!(block.kind, ClassicBlockKind::Interlude { start_ms, end_ms } if start_ms == start && end_ms == end)
        })
    } else {
        current_idx.and_then(|idx| line_blocks.get(idx).copied().flatten())
    };
    let playing = ctx.data.media.as_ref().is_some_and(|m| m.playing);
    let scroll = match active_block {
        Some(block_index) => {
            let target = target_for_block(block_index);
            let start_ms = match blocks.get(block_index).map(|b| &b.kind) {
                Some(ClassicBlockKind::Interlude { start_ms, .. }) => *start_ms,
                Some(ClassicBlockKind::Line(index)) => lyrics
                    .lines
                    .get(*index)
                    .map_or(0, |line| line.start_ms),
                None => 0,
            };
            let age = pos.saturating_sub(start_ms);
            let duration_ms = 420.0f32;
            if playing && block_index > 0 && (age as f32) < duration_ms {
                let from = target_for_block(block_index - 1);
                let t = glint::motion::out_cubic(age as f32 / duration_ms);
                from + (target - from) * t
            } else {
                target
            }
        }
        None if synced => blocks
            .first()
            .map(|_| target_for_block(0))
            .unwrap_or(-canvas.u(12.0)),
        None => -canvas.u(12.0),
    };
    let active_unsung = with_alpha(fg, fg[3] * 0.34);
    for block in &blocks {
        let top_screen = block.top - scroll;
        if top_screen > canvas_h || top_screen + block.height < 0.0 {
            continue;
        }
        match block.kind {
            ClassicBlockKind::Interlude { start_ms, end_ms } => {
                if !synced {
                    continue;
                }
                let current = interlude == Some((start_ms, end_ms));
                let row_top = top_screen;
                if row_top < -lh || row_top > canvas_h {
                    continue;
                }
                let fade = classic_edge_fade(row_top, lh, fade_zone, canvas_h);
                if fade <= 0.01 {
                    continue;
                }
                let progress = if current {
                    gap_progress(start_ms, end_ms, pos)
                } else {
                    0.0
                };
                let radius = (px * 0.11).max(1.5);
                let color = with_alpha(fg_lit, fg_lit[3] * fade);
                paint_pause_dots(
                    canvas,
                    pad + radius,
                    row_top + lh * 0.5,
                    px,
                    progress,
                    elapsed,
                    color,
                    current,
                    false,
                );
            }
            ClassicBlockKind::Line(index) => {
                if lyrics.lines.get(index).is_none() {
                    continue;
                }
                let active = synced
                    && interlude.is_none()
                    && current_idx.is_some_and(|cur| lyrics.line_group(cur).contains(&index));
                let words_empty = block.rows.iter().all(|r| r.words.is_empty());
                if words_empty {
                    continue;
                }
                for row in &block.rows {
                    let row_top = top_screen + row.y;
                    if row_top < -lh || row_top > canvas_h {
                        continue;
                    }
                    let cy = row_top + lh * 0.5;
                    let fade = if synced {
                        classic_edge_fade(row_top, lh, fade_zone, canvas_h)
                    } else {
                        classic_bottom_fade(row_top, lh, fade_zone, canvas_h)
                    };
                    if fade <= 0.01 {
                        continue;
                    }
                    if active {
                        for placed in &row.words {
                            let word = &placed.word;
                            paint_widget_karaoke_word(
                                canvas,
                                shadow,
                                placed.x,
                                cy,
                                word,
                                px,
                                weight,
                                with_alpha(active_unsung, active_unsung[3] * fade),
                                with_alpha(fg, fg[3] * fade),
                                with_alpha(fg_lit, fg_lit[3] * 0.85 * fade),
                                pos,
                                true,
                            );
                        }
                    } else {
                        let past = current_idx.is_some_and(|idx| index < idx);
                        let alpha = if !synced {
                            0.86
                        } else if interlude.is_some() {
                            0.28
                        } else if current_idx.is_none() {
                            0.86
                        } else if past {
                            0.26
                        } else {
                            0.38
                        };
                        let color = with_alpha(fg, fg[3] * alpha * fade);
                        for placed in &row.words {
                            lyric_text(
                                canvas,
                                shadow,
                                placed.x,
                                cy,
                                &placed.word.text,
                                px,
                                weight,
                                color,
                                TextAnchor::Start,
                                None,
                            );
                        }
                    }
                }
                for row in &block.sub_rows {
                    let row_top = top_screen + row.y;
                    if row_top < -sub_lh || row_top > canvas_h {
                        continue;
                    }
                    let cy = row_top + sub_lh * 0.5;
                    let fade = if synced {
                        classic_edge_fade(row_top, sub_lh, fade_zone, canvas_h)
                    } else {
                        classic_bottom_fade(row_top, sub_lh, fade_zone, canvas_h)
                    };
                    if fade <= 0.01 {
                        continue;
                    }
                    if active {
                        for placed in &row.words {
                            paint_widget_karaoke_word(
                                canvas,
                                shadow,
                                placed.x,
                                cy,
                                &placed.word,
                                sub_px,
                                600,
                                with_alpha(fg_lit, fg_lit[3] * 0.35 * fade),
                                with_alpha(fg_lit, fg_lit[3] * 0.95 * fade),
                                with_alpha(fg_lit, fg_lit[3] * 0.85 * fade),
                                pos,
                                true,
                            );
                        }
                    } else {
                        let past = current_idx.is_some_and(|idx| index < idx);
                        let alpha = if !synced {
                            0.55
                        } else if interlude.is_some() {
                            0.18
                        } else if current_idx.is_none() {
                            0.55
                        } else if past {
                            0.18
                        } else {
                            0.28
                        };
                        let color = with_alpha(fg_lit, fg_lit[3] * alpha * fade);
                        for placed in &row.words {
                            lyric_text(
                                canvas,
                                shadow,
                                placed.x,
                                cy,
                                &placed.word.text,
                                sub_px,
                                600,
                                color,
                                TextAnchor::Start,
                                None,
                            );
                        }
                    }
                }
            }
        }
    }
}

pub fn paint_lyrics(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let card_on = inst.opts.lyrics_card;
    let shadow = !card_on;
    let (fg, fg_lit, fg_faint) = if card_on {
        (style.ink, style.accent, style.faint)
    } else {
        let accent_rgb: [u8; 3] = style.accent[..3]
            .iter()
            .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect::<Vec<u8>>()
            .try_into()
            .unwrap_or([255, 255, 255]);
        (
            WHITE,
            rgba(lucid_at_tone(accent_rgb, 84.0), 1.0),
            with_alpha(WHITE, 0.5),
        )
    };
    if ctx
        .data
        .lyrics
        .as_ref()
        .is_some_and(|lyrics| !lyrics.synced)
    {
        paint_lyrics_classic(canvas, inst, style, ctx, fg, fg_lit, fg_faint, shadow);
        return;
    }
    match inst.variant.as_str() {
        "karaoke" => paint_lyrics_karaoke(canvas, inst, style, ctx, fg, fg_lit, fg_faint, shadow),
        "classic" => paint_lyrics_classic(canvas, inst, style, ctx, fg, fg_lit, fg_faint, shadow),
        _ => paint_lyrics_words(canvas, inst, style, ctx, fg, fg_lit, fg_faint, shadow),
    }
}
