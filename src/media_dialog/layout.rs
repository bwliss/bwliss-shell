// SPDX-License-Identifier: LicenseRef-Unknown

//! Panel, page and hit-test geometry for the media dialog.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsWordBox {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsRowBox {
    pub rect: Rect,
    pub words: Vec<LyricsWordBox>,
    pub fade: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsLineBox {
    pub index: usize,
    pub start_ms: u64,
    pub rect: Rect,
    pub current: bool,
    pub opposite_voice: bool,
    pub rows: Vec<LyricsRowBox>,
    pub sub_rows: Vec<LyricsRowBox>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsInterludeBox {
    pub rect: Rect,
    pub start_ms: u64,
    pub end_ms: u64,
    pub current: bool,
    pub fade: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsViewGeometry {
    pub area: Rect,
    pub line_height: f32,
    pub sub_line_height: f32,
    pub rows: usize,
    pub start_index: usize,
    pub lines: Vec<LyricsLineBox>,
    pub interludes: Vec<LyricsInterludeBox>,
    pub font_size: f32,
    pub sub_font_size: f32,
    pub scroll: f32,
}

pub const LYRICS_WEIGHT: u16 = 700;
pub const LYRICS_SUB_WEIGHT: u16 = 600;
pub const LYRICS_FONT_DP: f32 = 25.0;
const LYRICS_SUB_SCALE: f32 = 0.64;

pub fn lyrics_font_size(area: Rect, look: &LookConfig) -> f32 {
    let width_scale = (area.w / 368.0).clamp(0.8, 1.1);
    let base = look.fs(LYRICS_FONT_DP * width_scale).max(look.fs(14.0));
    let cap = (area.h * 0.21).max(look.fs(12.0));
    base.min(cap).max(look.fs(12.0))
}

struct LyricsLineMetrics {
    index: usize,
    start_ms: u64,
    rows: Vec<Vec<LyricWord>>,
    sub_rows: Vec<Vec<LyricWord>>,
    top: f32,
    height: f32,
    opposite_voice: bool,
}

struct LyricsInterludeMetrics {
    start_ms: u64,
    end_ms: u64,
    top: f32,
    height: f32,
}

struct LyricsMetricsLayout {
    font_size: f32,
    sub_font_size: f32,
    row_h: f32,
    sub_row_h: f32,
    lines: Vec<LyricsLineMetrics>,
    interludes: Vec<LyricsInterludeMetrics>,
    line_tops: Vec<Option<f32>>,
}

fn wrap_lyrics_words(
    words: Vec<LyricWord>,
    font_size: f32,
    weight: u16,
    max_w: f32,
    space_w: f32,
) -> Vec<Vec<LyricWord>> {
    let mut rows: Vec<Vec<LyricWord>> = Vec::new();
    let mut cur: Vec<LyricWord> = Vec::new();
    let mut cur_w = 0.0f32;
    for word in words {
        let ww = text_width_weighted(&word.text, font_size, weight);
        let add = if cur.is_empty() {
            ww
        } else if cur.last().is_some_and(|prev: &LyricWord| prev.space_after) {
            space_w + ww
        } else {
            ww
        };
        if !cur.is_empty() && cur_w + add > max_w {
            rows.push(std::mem::take(&mut cur));
            cur_w = ww;
        } else {
            cur_w += add;
        }
        cur.push(word);
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

fn lyrics_metrics(area: Rect, state: &LyricsState, look: &LookConfig) -> LyricsMetricsLayout {
    let font_size = lyrics_font_size(area, look);
    let sub_font_size = (font_size * LYRICS_SUB_SCALE).max(look.fs(10.0));
    let row_h = line_height(font_size);
    let sub_row_h = line_height(sub_font_size);
    let line_gap = look.dp(10.0) + font_size * 0.22;
    let sub_gap = look.dp(2.0).max(1.0);
    let inset = look.dp(2.0);
    let max_w = (area.w - inset * 2.0).max(1.0);
    let space_w = text_width_weighted(" ", font_size, LYRICS_WEIGHT).max(font_size * 0.22);
    let sub_space_w =
        text_width_weighted(" ", sub_font_size, LYRICS_SUB_WEIGHT).max(sub_font_size * 0.22);
    let mut lines = Vec::with_capacity(state.lyrics.lines.len());
    let mut line_tops = vec![None; state.lyrics.lines.len()];
    let mut interludes = Vec::new();
    let mut pending = if state.lyrics.synced {
        std::collections::VecDeque::from(status::lyric_interludes(&state.lyrics.lines))
    } else {
        std::collections::VecDeque::new()
    };
    let mut top = 0.0f32;
    for (index, line) in state.lyrics.lines.iter().enumerate() {
        while let Some((start_ms, end_ms)) = pending
            .front()
            .copied()
            .filter(|(_, end)| *end <= line.start_ms)
        {
            pending.pop_front();
            let height = row_h;
            interludes.push(LyricsInterludeMetrics {
                start_ms,
                end_ms,
                top,
                height,
            });
            top += height + line_gap;
        }
        if line.text.trim().is_empty() {
            continue;
        }
        let mut raw_words = status::lyric_line_words(line);
        // If a provider split a word into syllable tokens (e.g. "Chris" +
        // "tensen", "nekro" + "man" + "tik") while flagging `space_after: true`,
        // reconcile case-insensitively against `line.text` so joined syllables
        // never get a word gap.
        if !line.text.is_empty() && raw_words.len() > 1 {
            let lower_line = line.text.to_lowercase();
            let mut search_from = 0usize;
            for i in 0..raw_words.len() - 1 {
                let a = raw_words[i].text.to_lowercase();
                let b = raw_words[i + 1].text.to_lowercase();
                let joined = format!("{a}{b}");
                if let Some(pos) = lower_line[search_from..].find(&joined) {
                    raw_words[i].space_after = false;
                    search_from += pos + a.len();
                } else if let Some(pos) = lower_line[search_from..].find(&a) {
                    search_from += pos + a.len();
                }
            }
        }
        let rows = wrap_lyrics_words(raw_words, font_size, LYRICS_WEIGHT, max_w, space_w);
        let sub_words = status::lyric_line_bg_words(line);
        let sub_rows = if sub_words.is_empty() {
            Vec::new()
        } else {
            wrap_lyrics_words(
                sub_words,
                sub_font_size,
                LYRICS_SUB_WEIGHT,
                max_w,
                sub_space_w,
            )
        };
        let height = rows.len() as f32 * row_h
            + if sub_rows.is_empty() {
                0.0
            } else {
                sub_gap + sub_rows.len() as f32 * sub_row_h
            };
        line_tops[index] = Some(top);
        lines.push(LyricsLineMetrics {
            index,
            start_ms: line.start_ms,
            rows,
            sub_rows,
            top,
            height,
            opposite_voice: line.opposite_voice,
        });
        top += height + line_gap;
    }
    while let Some((start_ms, end_ms)) = pending.pop_front() {
        let height = row_h;
        interludes.push(LyricsInterludeMetrics {
            start_ms,
            end_ms,
            top,
            height,
        });
        top += height + line_gap;
    }
    LyricsMetricsLayout {
        font_size,
        sub_font_size,
        row_h,
        sub_row_h,
        lines,
        interludes,
        line_tops,
    }
}

fn lyrics_fade_zone(area: Rect, look: &LookConfig) -> f32 {
    look.dp(46.0).min(area.h * 0.22).max(1.0)
}

fn centered_scroll(area: Rect, top: f32, height: f32, look: &LookConfig) -> f32 {
    let zone = lyrics_fade_zone(area, look);
    let anchor = area.h * 0.42;
    let mut center = anchor;
    if height <= (area.h - 2.0 * zone).max(0.0) {
        center = anchor.clamp(zone + height * 0.5, area.h - zone - height * 0.5);
    }
    top + height * 0.5 - center
}

fn lyrics_scroll_for_metrics(
    area: Rect,
    state: &LyricsState,
    scroll_override: Option<usize>,
    metrics: &LyricsMetricsLayout,
    look: &LookConfig,
) -> f32 {
    if state.lyrics.synced {
        if let Some((start_ms, end_ms)) = state.current_interlude {
            if let Some(interlude) = metrics
                .interludes
                .iter()
                .find(|interlude| interlude.start_ms == start_ms && interlude.end_ms == end_ms)
            {
                return centered_scroll(area, interlude.top, interlude.height, look);
            }
        }
        let index = state
            .current_index
            .or_else(|| {
                // Avoid snapping back to line 0 during brief gaps right after
                // an interlude/pause ends: hold the nearest line at or before
                // `position_ms`, or the first upcoming line.
                let pos = state.position_ms;
                state
                    .lyrics
                    .lines
                    .iter()
                    .rposition(|l| l.start_ms <= pos)
                    .or_else(|| state.lyrics.lines.iter().position(|l| l.start_ms > pos))
            })
            .unwrap_or(0)
            .min(state.lyrics.lines.len().saturating_sub(1));
        let line = metrics
            .lines
            .iter()
            .find(|line| line.index == index)
            .or_else(|| metrics.lines.first());
        let Some(line) = line else {
            return 0.0;
        };
        centered_scroll(area, line.top, line.height, look)
    } else {
        let index = scroll_override
            .unwrap_or(0)
            .min(state.lyrics.lines.len().saturating_sub(1));
        let top = metrics
            .line_tops
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(0.0);
        let total_h = metrics
            .lines
            .last()
            .map_or(0.0, |line| line.top + line.height);
        let max_scroll = (total_h - area.h).max(0.0);
        top.min(max_scroll)
    }
}

pub fn lyrics_scroll_target(
    area: Rect,
    state: &LyricsState,
    scroll_override: Option<usize>,
    look: &LookConfig,
) -> f32 {
    let metrics = lyrics_metrics(area, state, look);
    lyrics_scroll_for_metrics(area, state, scroll_override, &metrics, look)
}

pub fn lyrics_scroll_target_for(
    model: &MediaDialogModel,
    state: &LyricsState,
    scroll_lines: usize,
    look: &LookConfig,
) -> f32 {
    let layout = media_dialog_layout(model, look);
    let body = page_body_rect(&layout, look);
    let plain = if state.lyrics.synced {
        None
    } else {
        Some(scroll_lines)
    };
    lyrics_scroll_target(body, state, plain, look)
}

fn lyrics_edge_fade(row: Rect, area: Rect, look: &LookConfig) -> f32 {
    let zone = lyrics_fade_zone(area, look);
    let top = (row.y - area.y) / zone;
    let bottom = (area.bottom() - row.bottom()) / zone;
    let t = top.min(bottom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn row_word_boxes(
    words: &[LyricWord],
    row_y: f32,
    row_h: f32,
    area: Rect,
    inset: f32,
    max_w: f32,
    font_size: f32,
    weight: u16,
    space_w: f32,
    align_end: bool,
) -> Vec<LyricsWordBox> {
    let row_w: f32 = words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            text_width_weighted(&word.text, font_size, weight)
                + if index > 0 && words[index - 1].space_after {
                    space_w
                } else {
                    0.0
                }
        })
        .sum();
    let mut x = if align_end {
        (area.x + inset + max_w - row_w).max(area.x + inset)
    } else {
        area.x + inset
    };
    let mut boxes = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        // Measure contiguous syllable runs (`space_after == false`) as a
        // single string prefix diff so kerning matches Mixtapes with zero
        // extra gap between syllables.
        let run_start = i;
        while i + 1 < words.len() && !words[i].space_after {
            i += 1;
        }
        let run_end = i;
        if run_start == run_end {
            let word = &words[run_start];
            let ww = text_width_weighted(&word.text, font_size, weight);
            boxes.push(LyricsWordBox {
                text: word.text.clone(),
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                rect: Rect {
                    x,
                    y: row_y,
                    w: ww,
                    h: row_h,
                },
            });
            x += ww + if word.space_after { space_w } else { 0.0 };
        } else {
            let mut joined = String::new();
            let mut prev_w = 0.0f32;
            let last_idx = run_end - run_start;
            for (idx, word) in words[run_start..=run_end].iter().enumerate() {
                joined.push_str(&word.text);
                // The lightweight `desktop_widgets::text_width` estimate runs
                // slightly wide on Google Sans Flex; tighten inter-syllable
                // splits slightly so joined syllables never show a gap.
                let raw_next = text_width_weighted(&joined, font_size, weight);
                let next_w = if idx < last_idx {
                    raw_next * 0.96
                } else {
                    raw_next
                };
                let ww = (next_w - prev_w).max(0.0);
                boxes.push(LyricsWordBox {
                    text: word.text.clone(),
                    start_ms: word.start_ms,
                    end_ms: word.end_ms,
                    rect: Rect {
                        x: x + prev_w,
                        y: row_y,
                        w: ww,
                        h: row_h,
                    },
                });
                prev_w = next_w;
            }
            let last_space = words[run_end].space_after;
            x += prev_w + if last_space { space_w } else { 0.0 };
        }
        i += 1;
    }
    boxes
}

pub fn lyrics_view_geometry(
    area: Rect,
    state: &LyricsState,
    scroll_override: Option<usize>,
    look: &LookConfig,
) -> LyricsViewGeometry {
    lyrics_view_geometry_with_scroll(area, state, scroll_override, None, look)
}

pub fn lyrics_view_geometry_with_scroll(
    area: Rect,
    state: &LyricsState,
    scroll_override: Option<usize>,
    scroll_px: Option<f32>,
    look: &LookConfig,
) -> LyricsViewGeometry {
    let metrics = lyrics_metrics(area, state, look);
    let font_size = metrics.font_size;
    let sub_font_size = metrics.sub_font_size;
    let row_h = metrics.row_h;
    let sub_row_h = metrics.sub_row_h;
    let target = lyrics_scroll_for_metrics(area, state, scroll_override, &metrics, look);
    let scroll = scroll_px.filter(|v| v.is_finite()).unwrap_or(target);
    let inset = look.dp(2.0);
    let max_w = (area.w - inset * 2.0).max(1.0);
    let space_w = text_width_weighted(" ", font_size, LYRICS_WEIGHT).max(font_size * 0.22);
    let sub_space_w =
        text_width_weighted(" ", sub_font_size, LYRICS_SUB_WEIGHT).max(sub_font_size * 0.22);
    let sub_gap = look.dp(2.0).max(1.0);
    let mut lines = Vec::new();
    let mut interludes = Vec::new();
    let mut start_index = 0usize;
    let mut first = true;
    for (index, line) in metrics.lines.iter().enumerate() {
        let screen_top = area.y + line.top - scroll;
        let full = Rect {
            x: area.x + inset,
            y: screen_top,
            w: max_w,
            h: line.height,
        };
        let vis_x0 = full.x.max(area.x);
        let vis_y0 = full.y.max(area.y);
        let vis_x1 = full.right().min(area.right());
        let vis_y1 = full.bottom().min(area.bottom());
        if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
            continue;
        }
        if first {
            start_index = index;
            first = false;
        }
        let mut rows = Vec::with_capacity(line.rows.len());
        for (r, words) in line.rows.iter().enumerate() {
            let row_y = screen_top + r as f32 * row_h;
            let row_rect = Rect {
                x: area.x + inset,
                y: row_y,
                w: max_w,
                h: row_h,
            };
            rows.push(LyricsRowBox {
                rect: row_rect,
                words: row_word_boxes(
                    words,
                    row_y,
                    row_h,
                    area,
                    inset,
                    max_w,
                    font_size,
                    LYRICS_WEIGHT,
                    space_w,
                    line.opposite_voice,
                ),
                fade: lyrics_edge_fade(row_rect, area, look),
            });
        }
        let sub_top = screen_top + line.rows.len() as f32 * row_h + sub_gap;
        let mut sub_rows = Vec::with_capacity(line.sub_rows.len());
        for (r, words) in line.sub_rows.iter().enumerate() {
            let row_y = sub_top + r as f32 * sub_row_h;
            let row_rect = Rect {
                x: area.x + inset,
                y: row_y,
                w: max_w,
                h: sub_row_h,
            };
            sub_rows.push(LyricsRowBox {
                rect: row_rect,
                words: row_word_boxes(
                    words,
                    row_y,
                    sub_row_h,
                    area,
                    inset,
                    max_w,
                    sub_font_size,
                    LYRICS_SUB_WEIGHT,
                    sub_space_w,
                    line.opposite_voice,
                ),
                fade: lyrics_edge_fade(row_rect, area, look),
            });
        }
        let current = state.lyrics.synced
            && state.current_interlude.is_none()
            && state
                .current_index
                .is_some_and(|cur| state.lyrics.line_group(cur).contains(&line.index));
        lines.push(LyricsLineBox {
            index: line.index,
            start_ms: line.start_ms,
            rect: Rect {
                x: vis_x0,
                y: vis_y0,
                w: vis_x1 - vis_x0,
                h: vis_y1 - vis_y0,
            },
            current,
            opposite_voice: line.opposite_voice,
            rows,
            sub_rows,
        });
    }
    for interlude in &metrics.interludes {
        let screen_top = area.y + interlude.top - scroll;
        let full = Rect {
            x: area.x + inset,
            y: screen_top,
            w: max_w,
            h: interlude.height,
        };
        let vis_x0 = full.x.max(area.x);
        let vis_y0 = full.y.max(area.y);
        let vis_x1 = full.right().min(area.right());
        let vis_y1 = full.bottom().min(area.bottom());
        if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
            continue;
        }
        let current = state.current_interlude == Some((interlude.start_ms, interlude.end_ms));
        interludes.push(LyricsInterludeBox {
            rect: Rect {
                x: vis_x0,
                y: vis_y0,
                w: vis_x1 - vis_x0,
                h: vis_y1 - vis_y0,
            },
            start_ms: interlude.start_ms,
            end_ms: interlude.end_ms,
            current,
            fade: lyrics_edge_fade(full, area, look),
        });
    }
    let rows = lines.len().max(1);
    LyricsViewGeometry {
        area,
        line_height: row_h,
        sub_line_height: sub_row_h,
        rows,
        start_index,
        lines,
        interludes,
        font_size,
        sub_font_size,
        scroll,
    }
}

/// Pure geometry for the queue/player switcher page.
#[derive(Clone, Debug, PartialEq)]
pub struct QueueViewLayout {
    pub area: Rect,
    pub row_height: f32,
    pub player_rows: Vec<Rect>,
    pub queue_rows: Vec<Rect>,
    pub queue_start: usize,
}

pub fn queue_view_layout(
    area: Rect,
    player_count: usize,
    queue_len: usize,
    queue_current: Option<usize>,
    look: &LookConfig,
) -> QueueViewLayout {
    let row_height = look.dp(26.0).max(20.0);
    let total_rows = ((area.h / row_height).floor() as usize).max(1);
    let reserve = if queue_len > 0 {
        total_rows.saturating_sub(1)
    } else {
        total_rows
    };
    let player_slots = player_count.min(3).min(reserve);
    let queue_slots = total_rows.saturating_sub(player_slots);
    let player_rows = (0..player_slots)
        .map(|slot| Rect {
            x: area.x,
            y: area.y + slot as f32 * row_height,
            w: area.w,
            h: row_height,
        })
        .collect::<Vec<_>>();
    let queue_start = if queue_slots == 0 || queue_len == 0 {
        0
    } else {
        let current = queue_current.unwrap_or(0).min(queue_len - 1);
        current
            .saturating_sub(queue_slots / 3)
            .min(queue_len.saturating_sub(queue_slots))
    };
    let queue_top = area.y + player_slots as f32 * row_height;
    let visible_queue = queue_slots.min(queue_len.saturating_sub(queue_start));
    let queue_rows = (0..visible_queue)
        .map(|slot| Rect {
            x: area.x,
            y: queue_top + slot as f32 * row_height,
            w: area.w,
            h: row_height,
        })
        .collect();
    QueueViewLayout {
        area,
        row_height,
        player_rows,
        queue_rows,
        queue_start,
    }
}

/// Folds arbitrary visualiser bands into `count` evenly spaced bar rects.
pub fn visualizer_bar_rects(area: Rect, levels: &[f32], count: usize) -> Vec<Rect> {
    if count == 0 || area.w <= 0.0 || area.h <= 0.0 || levels.is_empty() {
        return Vec::new();
    }
    let gap = (area.w * 0.02).clamp(1.0, 3.0);
    let bar_w = ((area.w - gap * (count.saturating_sub(1)) as f32) / count as f32).max(1.0);
    let mut bars = Vec::with_capacity(count);
    for index in 0..count {
        let start = index * levels.len() / count;
        let end = (((index + 1) * levels.len() / count).max(start + 1)).min(levels.len());
        let peak = levels[start..end]
            .iter()
            .copied()
            .filter(|value| value.is_finite())
            .fold(0.0f32, f32::max)
            .clamp(0.0, 1.0);
        if peak <= 0.0 {
            continue;
        }
        let height = (peak * area.h).max(1.0);
        bars.push(Rect {
            x: area.x + index as f32 * (bar_w + gap),
            y: area.bottom() - height,
            w: bar_w,
            h: height,
        });
    }
    bars
}

/// Vertically centered dots/bars for the Lucid viz strip. Silent bands render
/// as `bar_w × bar_w` dots so the strip reads cleanly at rest.
pub fn visualizer_centered_bar_rects(
    area: Rect,
    levels: &[f32],
    count: usize,
    bar_w: f32,
) -> Vec<Rect> {
    if count == 0 || area.w <= 0.0 || area.h <= 0.0 {
        return Vec::new();
    }
    let bar_w = bar_w.max(1.0).min(area.h).min(area.w);
    let spacing = if count > 1 {
        ((area.w - count as f32 * bar_w) / (count - 1) as f32).max(0.0)
    } else {
        0.0
    };
    let cy = area.cy();
    let mut bars = Vec::with_capacity(count);
    for index in 0..count {
        let peak = if levels.is_empty() {
            0.0
        } else {
            let start = index * levels.len() / count;
            let end = (((index + 1) * levels.len() / count).max(start + 1)).min(levels.len());
            levels[start..end]
                .iter()
                .copied()
                .filter(|value| value.is_finite())
                .fold(0.0f32, f32::max)
                .clamp(0.0, 1.0)
        };
        let height = (peak * area.h).clamp(bar_w, area.h);
        bars.push(Rect {
            x: area.x + index as f32 * (bar_w + spacing),
            y: cy - height * 0.5,
            w: bar_w,
            h: height,
        });
    }
    bars
}

/// Evenly spaced progress-ring dots with a minimum gap at any scale.
pub fn vinyl_ring_dots(area: Rect, look: &LookConfig) -> Vec<(f32, f32, f32)> {
    let dot = look.dp(2.0).max(0.5);
    let gap = look.dp(1.5).max(0.5);
    let radius = (area.w.min(area.h) * 0.5 - dot).max(0.0);
    if radius <= dot {
        return Vec::new();
    }
    // Chord distance, rather than arc length, guarantees the visible gap.
    let minimum = 2.0 * dot + gap;
    let angle = 2.0 * (minimum / (2.0 * radius)).clamp(0.0, 1.0).asin();
    let count = (std::f32::consts::TAU / angle).floor().clamp(1.0, 120.0) as usize;
    (0..count)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / count as f32 - std::f32::consts::FRAC_PI_2;
            (
                area.cx() + radius * a.cos(),
                area.cy() + radius * a.sin(),
                dot,
            )
        })
        .collect()
}

/// Page-switch buttons stacked vertically below the close button along the
/// right edge (matching Lucid's Mpris header so titles keep full width).
pub fn player_page_buttons(layout: &MediaDialogLayout, look: &LookConfig) -> (Rect, Rect) {
    let size = layout.close.w;
    let gap = look.dp(4.0);
    if layout.hero_area.is_some() {
        let queue = Rect {
            x: layout.close.x - gap - size,
            y: layout.close.y,
            w: size,
            h: size,
        };
        let lyrics = Rect {
            x: queue.x - gap - size,
            y: layout.close.y,
            w: size,
            h: size,
        };
        return (lyrics, queue);
    }
    let x = layout.close.x;
    let lyrics = Rect {
        x,
        y: layout.close.bottom() + gap,
        w: size,
        h: size,
    };
    let queue = Rect {
        x,
        y: lyrics.bottom() + gap,
        w: size,
        h: size,
    };
    (lyrics, queue)
}

pub fn page_content_rect(layout: &MediaDialogLayout) -> Rect {
    Rect {
        x: layout.panel.x + layout.pad,
        y: layout.panel.y + layout.pad,
        w: layout.content_w,
        h: (layout.panel.h - layout.pad * 2.0).max(1.0),
    }
}

pub fn back_button_rect(layout: &MediaDialogLayout, look: &LookConfig) -> Rect {
    let content = page_content_rect(layout);
    let size = look.dp(30.0).max(24.0).min(content.h);
    Rect {
        x: content.x,
        y: content.y,
        w: size,
        h: size,
    }
}

pub fn page_body_rect(layout: &MediaDialogLayout, look: &LookConfig) -> Rect {
    let content = page_content_rect(layout);
    let header = look.dp(34.0).max(28.0);
    let gap = look.dp(6.0).max(4.0);
    Rect {
        x: content.x,
        y: content.y + header + gap,
        w: content.w,
        h: (content.h - header - gap).max(1.0),
    }
}

/// Routes clicks on the additive lyrics/queue pages. Player-page clicks keep
/// using [`hit_media_dialog`].
#[allow(dead_code)]
pub fn hit_media_dialog_extras(
    layout: &MediaDialogLayout,
    extras: &MediaDialogExtras,
    look: &LookConfig,
    x: f32,
    y: f32,
) -> MediaDialogExtraAction {
    match extras.page {
        MediaDialogPage::Player => {
            if extras.players.len() > 1 {
                let chip = if let Some(identity) = extras
                    .controls
                    .identity
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let source_size = look.fs(12.0).max(9.5);
                    let pad_x = look.dp(SOURCE_PAD_X).max(4.0);
                    let icon_reserve = look.dp(SOURCE_ICON_GAP + SOURCE_ICON_SIZE);
                    let label_w = text_width_weighted(identity, source_size, 560);
                    let max_w = (layout.header_w + pad_x * 2.0).max(20.0);
                    Rect {
                        x: layout.source_chip.x,
                        y: layout.source_chip.y,
                        w: (pad_x * 2.0 + label_w + icon_reserve).min(max_w),
                        h: layout.source_chip.h,
                    }
                } else {
                    layout.source_chip
                };
                if chip.contains(x, y) {
                    return MediaDialogExtraAction::CyclePlayer;
                }
            }
            let (lyrics, queue) = player_page_buttons(layout, look);
            if lyrics.contains(x, y) {
                return MediaDialogExtraAction::OpenLyrics;
            }
            if queue.contains(x, y) {
                return MediaDialogExtraAction::OpenQueue;
            }
            MediaDialogExtraAction::None
        }
        MediaDialogPage::Equalizer => hit_eq_sheet(layout, look, x, y),
        MediaDialogPage::Lyrics | MediaDialogPage::Queue => {
            if back_button_rect(layout, look).contains(x, y) {
                return MediaDialogExtraAction::Back;
            }
            let body = page_body_rect(layout, look);
            if extras.page == MediaDialogPage::Lyrics {
                let Some(state) = extras.lyrics.as_ref() else {
                    return MediaDialogExtraAction::None;
                };
                if state.lyrics.synced {
                    let geometry = lyrics_view_geometry_with_scroll(
                        body,
                        state,
                        None,
                        extras.lyrics_scroll_px,
                        look,
                    );
                    for line in geometry.lines {
                        if line.rect.contains(x, y) {
                            if let Some(entry) = state.lyrics.lines.get(line.index) {
                                return MediaDialogExtraAction::SeekLyricMs(entry.start_ms);
                            }
                        }
                    }
                    for interlude in geometry.interludes {
                        if interlude.rect.contains(x, y) {
                            return MediaDialogExtraAction::SeekLyricMs(interlude.start_ms);
                        }
                    }
                }
            } else {
                let entries = extras
                    .queue
                    .as_ref()
                    .map(|queue| queue.entries.as_slice())
                    .unwrap_or(&[]);
                let layout = queue_view_layout(
                    body,
                    extras.players.len(),
                    entries.len(),
                    extras.queue.as_ref().and_then(|queue| queue.current),
                    look,
                );
                for (index, row) in layout.player_rows.iter().enumerate() {
                    if row.contains(x, y) {
                        return MediaDialogExtraAction::SelectPlayer(index);
                    }
                }
                for (slot, row) in layout.queue_rows.iter().enumerate() {
                    if row.contains(x, y) {
                        return MediaDialogExtraAction::SelectQueueEntry(layout.queue_start + slot);
                    }
                }
            }
            MediaDialogExtraAction::None
        }
    }
}

/// Shared geometry for the Material 3 Expressive Equalizer bottom sheet
/// (drag handle, "Go back" breadcrumb, 10 vertical sliders, 2×4 presets, preamp).
#[derive(Clone, Debug)]
pub struct EqViewLayout {
    pub sheet: Rect,
    pub drag_handle: Rect,
    pub back_btn: Rect,
    pub power_switch: Rect,
    pub reset_btn: Rect,
    pub open_ee_btn: Rect,
    pub curve_card: Rect,
    pub fader_area: Rect,
    pub band_slots: [Rect; status::equalizer::EQ_BANDS],
    pub band_tracks: [Rect; status::equalizer::EQ_BANDS],
    pub label_y: f32,
    pub preset_rects: [Rect; 8],
    pub preamp_row: Rect,
    pub preamp_track: Rect,
    pub preamp_hit: Rect,
}

pub fn eq_view_layout(layout: &MediaDialogLayout, look: &LookConfig) -> EqViewLayout {
    let sheet = layout.panel;
    let pad = layout.pad;
    let handle_w = look.dp(36.0).max(28.0);
    let handle_h = look.dp(4.0).max(3.0);
    let drag_handle = Rect {
        x: sheet.cx() - handle_w * 0.5,
        y: sheet.y + look.dp(7.0),
        w: handle_w,
        h: handle_h,
    };

    let header_h = look.dp(30.0).max(26.0);
    let header_y = drag_handle.bottom() + look.dp(4.0);
    let header_cy = header_y + header_h * 0.5;
    let left = sheet.x + pad;
    let right = sheet.right() - pad;

    let back_size = look.fs(12.5).max(10.5);
    let back_w = look.dp(18.0) + text_width_weighted("Go back", back_size, 620) + look.dp(16.0);
    let back_btn = Rect {
        x: left,
        y: header_y,
        w: back_w.min(sheet.w * 0.42),
        h: header_h,
    };

    let switch_w = look.dp(38.0).max(32.0);
    let switch_h = look.dp(23.0).max(19.0);
    let power_switch = Rect {
        x: right - switch_w,
        y: header_cy - switch_h * 0.5,
        w: switch_w,
        h: switch_h,
    };
    let btn_sz = look.dp(26.0).max(22.0);
    let btn_gap = look.dp(4.0);
    let reset_btn = Rect {
        x: power_switch.x - btn_gap - btn_sz,
        y: header_cy - btn_sz * 0.5,
        w: btn_sz,
        h: btn_sz,
    };
    let open_ee_btn = Rect {
        x: reset_btn.x - btn_gap - btn_sz,
        y: header_cy - btn_sz * 0.5,
        w: btn_sz,
        h: btn_sz,
    };

    let body_top = header_y + header_h + look.dp(8.0);
    let body_bottom = sheet.bottom() - pad * 0.85;
    let body = Rect {
        x: left,
        y: body_top,
        w: (right - left).max(80.0),
        h: (body_bottom - body_top).max(140.0),
    };
    let section_gap = look.dp(8.0);
    let preamp_h = look.dp(28.0).max(24.0);
    let preset_gap = look.dp(6.0);
    let preset_h = look.dp(26.0).max(22.0);
    let presets_total_h = preset_h * 2.0 + preset_gap;

    let card_h = (body.h - presets_total_h - preamp_h - section_gap * 2.0).max(96.0);
    let curve_card = Rect {
        x: body.x,
        y: body.y,
        w: body.w,
        h: card_h,
    };

    let inner_pad_x = look.dp(10.0);
    let inner_pad_top = look.dp(16.0);
    let label_h = look.dp(16.0);
    let inner_pad_bot = look.dp(7.0);
    let fader_area = Rect {
        x: curve_card.x + inner_pad_x,
        y: curve_card.y + inner_pad_top,
        w: (curve_card.w - inner_pad_x * 2.0).max(40.0),
        h: (curve_card.h - inner_pad_top - label_h - inner_pad_bot).max(52.0),
    };
    let label_y = fader_area.bottom() + look.dp(3.0);

    let zero_rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };
    let mut band_slots = [zero_rect; status::equalizer::EQ_BANDS];
    let mut band_tracks = [zero_rect; status::equalizer::EQ_BANDS];
    let col_w = fader_area.w / status::equalizer::EQ_BANDS as f32;
    let track_w = look.dp(8.0).max(6.0).min(col_w * 0.42);
    for i in 0..status::equalizer::EQ_BANDS {
        let sx = fader_area.x + col_w * i as f32;
        band_slots[i] = Rect {
            x: sx,
            y: fader_area.y - look.dp(8.0),
            w: col_w,
            h: fader_area.h + label_h + look.dp(8.0),
        };
        band_tracks[i] = Rect {
            x: sx + (col_w - track_w) * 0.5,
            y: fader_area.y,
            w: track_w,
            h: fader_area.h,
        };
    }

    let presets_y = curve_card.bottom() + section_gap;
    let chip_w = (body.w - preset_gap * 3.0) / 4.0;
    let mut preset_rects = [zero_rect; 8];
    for row in 0..2 {
        for col in 0..4 {
            let idx = row * 4 + col;
            preset_rects[idx] = Rect {
                x: body.x + (chip_w + preset_gap) * col as f32,
                y: presets_y + (preset_h + preset_gap) * row as f32,
                w: chip_w,
                h: preset_h,
            };
        }
    }

    let preamp_y = presets_y + presets_total_h + section_gap;
    let preamp_row = Rect {
        x: body.x,
        y: preamp_y,
        w: body.w,
        h: preamp_h,
    };
    let preamp_label_w = look.dp(50.0);
    let preamp_val_w = look.dp(56.0);
    let track_h = look.dp(6.0).max(4.5);
    let preamp_track = Rect {
        x: preamp_row.x + preamp_label_w,
        y: preamp_row.cy() - track_h * 0.5,
        w: (preamp_row.w - preamp_label_w - preamp_val_w).max(40.0),
        h: track_h,
    };
    let preamp_hit = Rect {
        x: preamp_track.x - look.dp(6.0),
        y: preamp_row.y,
        w: preamp_track.w + look.dp(12.0),
        h: preamp_row.h,
    };

    EqViewLayout {
        sheet,
        drag_handle,
        back_btn,
        power_switch,
        reset_btn,
        open_ee_btn,
        curve_card,
        fader_area,
        band_slots,
        band_tracks,
        label_y,
        preset_rects,
        preamp_row,
        preamp_track,
        preamp_hit,
    }
}

/// Hit-tests the open Equalizer bottom sheet.
pub fn hit_eq_sheet(
    layout: &MediaDialogLayout,
    look: &LookConfig,
    x: f32,
    y: f32,
) -> MediaDialogExtraAction {
    let eq = eq_view_layout(layout, look);
    if eq.back_btn.contains(x, y) {
        return MediaDialogExtraAction::Back;
    }
    if eq.power_switch.contains(x, y) {
        return MediaDialogExtraAction::EqToggleEnabled;
    }
    if eq.reset_btn.contains(x, y) {
        return MediaDialogExtraAction::EqReset;
    }
    if eq.open_ee_btn.contains(x, y) {
        return MediaDialogExtraAction::EqOpenEasyEffects;
    }
    for (i, slot) in eq.band_slots.iter().enumerate() {
        if slot.contains(x, y) {
            return MediaDialogExtraAction::EqBand(i);
        }
    }
    for (i, chip) in eq.preset_rects.iter().enumerate() {
        if chip.contains(x, y) {
            return MediaDialogExtraAction::EqPreset(i);
        }
    }
    if eq.preamp_hit.contains(x, y) {
        return MediaDialogExtraAction::EqPreamp;
    }
    MediaDialogExtraAction::None
}

/// Converts a pointer y inside `track` to an EQ gain in `-12..=+12 dB`.
pub fn eq_db_at_y(track: Rect, y: f32) -> f32 {
    if track.h <= 1.0 {
        return 0.0;
    }
    let t = ((track.bottom() - y) / track.h).clamp(0.0, 1.0);
    let raw = status::equalizer::EQ_MIN_DB
        + t * (status::equalizer::EQ_MAX_DB - status::equalizer::EQ_MIN_DB);
    // Subtle magnetic detent right around 0 dB so centering by hand feels effortless.
    if raw.abs() < 0.35 {
        0.0
    } else {
        (raw * 2.0).round() * 0.5
    }
}

/// Converts an EQ gain in `-12..=+12 dB` to a y coordinate on `track`.
pub fn eq_y_for_db(track: Rect, db: f32) -> f32 {
    let t = ((db - status::equalizer::EQ_MIN_DB)
        / (status::equalizer::EQ_MAX_DB - status::equalizer::EQ_MIN_DB))
        .clamp(0.0, 1.0);
    track.bottom() - t * track.h
}

/// Converts a pointer x inside `track` to preamp gain in `-12..=+12 dB`.
pub fn eq_preamp_at_x(track: Rect, x: f32) -> f32 {
    if track.w <= 1.0 {
        return 0.0;
    }
    let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
    let raw = status::equalizer::EQ_MIN_DB
        + t * (status::equalizer::EQ_MAX_DB - status::equalizer::EQ_MIN_DB);
    if raw.abs() < 0.35 {
        0.0
    } else {
        (raw * 2.0).round() * 0.5
    }
}

/// Resolved dialog geometry in output logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaDialogLayout {
    pub panel: Rect,
    pub radius: f32,
    pub pad: f32,
    pub content_w: f32,
    pub cover: Rect,
    pub cover_radius: f32,
    pub header_y: f32,
    pub hero_area: Option<Rect>,
    pub style: MediaPanelStyle,
    pub close: Rect,
    pub info_x: f32,
    pub info_w: f32,
    pub header_w: f32,
    pub progress: Rect,
    pub time_y: f32,
    pub transport: Rect,
    pub shuffle: Rect,
    pub previous: Rect,
    pub play: Rect,
    pub next: Rect,
    pub repeat: Rect,
    pub volume_mute: Rect,
    pub volume_slider: Rect,
    pub remaining_label: Rect,
    /// Source-player chip under the track header; clicking cycles player.
    pub source_chip: Rect,
    /// Lucid viz strip between header and progress, when shown.
    pub viz_strip: Option<Rect>,
}

/// Computes the dialog panel and controls from the bar pill anchor. The panel
/// hangs below the pill, centered on it and clamped inside the output; on
/// narrow outputs its width shrinks to fit the side margin.
pub fn media_dialog_layout(model: &MediaDialogModel, look: &LookConfig) -> MediaDialogLayout {
    let screen_w = finite_positive(model.screen_w).unwrap_or(1280.0);
    let screen_h = finite_positive(model.screen_h).unwrap_or(800.0);
    let side = look.dp(17.0).max(8.0);
    let panel_w = look
        .dp(if model.panel_style == MediaPanelStyle::Mini {
            320.0
        } else {
            PANEL_MAX_WIDTH
        })
        .min((screen_w - side * 2.0).max(200.0))
        .max(160.0);
    let pad = look.dp(16.0).max(12.0);
    let radius = look.rad(28.0).max(look.dp(16.0));
    let gap = look.dp(12.0).max(8.0);
    let content_w_limit = (panel_w - pad * 2.0).max(1.0);
    let cover_size = look
        .dp(ART_SIZE)
        .max(48.0)
        .min((content_w_limit * 0.42).max(40.0));
    let time_size = look.fs(11.0).max(9.5);
    let track_area_h = look.dp(22.0).max(18.0);
    let progress_h = track_area_h + look.dp(2.0) + line_height(time_size);
    let transport_h = look.dp(52.0).max(44.0);
    let viz_h = if model.show_viz_strip {
        gap + look.dp(24.0)
    } else {
        0.0
    };
    let hero = model.panel_style.hero() && model.media.is_some();
    let hero_h = if hero {
        (content_w_limit
            * if model.panel_style == MediaPanelStyle::Cover {
                0.56
            } else {
                0.62
            })
        .round()
        .min(
            (screen_h
                - pad * 2.0
                - look.dp(46.0)
                - viz_h
                - gap * 3.0
                - progress_h
                - transport_h
                - look.dp(16.0))
            .max(look.dp(32.0)),
        )
    } else {
        0.0
    };
    let header_h = if hero { look.dp(46.0) } else { cover_size };
    let content_header_h = header_h + if hero { hero_h + gap } else { 0.0 };
    let panel_h = pad * 2.0 + content_header_h + viz_h + gap + progress_h + gap + transport_h;

    let metrics = crate::render::paint::bar_surface_metrics(look, false);
    // The panel hangs off the pill by the configured pop-up gap (flush in
    // inline-expand and notched pop-up modes); on a bottom bar it stands
    // above the pill instead of below it.
    let popup_gap = look.bar_popup_gap_px();
    let (anchor_cx, anchor_edge) = match model.anchor {
        Some(rect) => (
            rect.cx(),
            if look.bar.position == "bottom" {
                rect.y
            } else {
                rect.bottom()
            },
        ),
        None => (
            screen_w * 0.5,
            if look.bar.position == "bottom" {
                screen_h - metrics.top_margin - metrics.strip_height
            } else {
                metrics.top_margin + metrics.strip_height
            },
        ),
    };
    let max_x = (screen_w - side - panel_w).max(side);
    let panel_x = match model.anchor {
        // Left-aligned to the pill's left edge (Lucid's default popup
        // alignment), so a track-change width spring on the pill does
        // not drag the panel sideways.
        Some(rect) => rect.x.clamp(side, max_x.max(side)),
        None => (anchor_cx - panel_w * 0.5).clamp(side, max_x.max(side)),
    };
    let desired_y = if look.bar.position == "bottom" {
        anchor_edge - popup_gap - panel_h
    } else {
        anchor_edge + popup_gap
    };
    let max_y = (screen_h - panel_h - look.dp(12.0)).max(look.dp(8.0));
    let panel_y = desired_y.min(max_y).max(look.dp(8.0));
    let panel = Rect {
        x: panel_x,
        y: panel_y,
        w: panel_w,
        h: panel_h,
    };

    let content_x = panel.x + pad;
    let content_w = content_w_limit;
    let content_top = panel.y + pad;
    let hero_area = hero.then_some(Rect {
        x: content_x,
        y: content_top,
        w: content_w,
        h: hero_h,
    });
    let header_y = content_top + if hero { hero_h + gap } else { 0.0 };
    let cover = if model.panel_style == MediaPanelStyle::Mini {
        Rect {
            x: content_x,
            y: content_top,
            w: 0.0,
            h: 0.0,
        }
    } else if model.panel_style == MediaPanelStyle::Vinyl && hero {
        let size = (hero_h - look.dp(24.0)).max(1.0);
        Rect {
            x: panel.cx() - size * 0.5,
            y: content_top + (hero_h - size) * 0.5,
            w: size,
            h: size,
        }
    } else if hero {
        hero_area.unwrap()
    } else {
        Rect {
            x: content_x,
            y: content_top,
            w: cover_size,
            h: cover_size,
        }
    };
    let cover_radius = if model.panel_style == MediaPanelStyle::Vinyl && hero {
        cover.w * 0.5
    } else {
        look.rad(16.0).min(cover.h * 0.5)
    };
    let close_size = look.dp(28.0).max(24.0);
    let close = Rect {
        x: panel.right() - pad - close_size,
        y: header_y,
        w: close_size,
        h: close_size,
    };
    let info_x = if hero || model.panel_style == MediaPanelStyle::Mini {
        content_x
    } else {
        cover.right() + look.dp(14.0).max(10.0)
    };
    let info_w = (panel.right() - pad - info_x).max(40.0);
    let header_w = (close.x
        - look.dp(8.0)
        - info_x
        - if hero {
            3.0 * close_size + look.dp(8.0)
        } else {
            0.0
        })
    .max(20.0);
    let header_bottom = header_y + header_h;

    let viz_strip = model.show_viz_strip.then(|| Rect {
        x: content_x,
        y: header_bottom + gap,
        w: content_w,
        h: look.dp(24.0),
    });
    let progress_top = header_bottom + viz_h + gap;
    let track_h = look.dp(4.0).max(3.0);
    let progress = Rect {
        x: content_x,
        y: progress_top + (track_area_h - track_h) * 0.5,
        w: content_w,
        h: track_h,
    };
    let time_y = progress_top + track_area_h + look.dp(2.0);
    let transport_y = progress_top + progress_h + gap;
    let transport = Rect {
        x: content_x,
        y: transport_y,
        w: content_w,
        h: transport_h,
    };
    let base_play_h = look.dp(52.0).min(transport_h).max(36.0);
    // Lucid `Mpris.qml`: bare `IconButton` size "s" (36dp) with 8dp gap around the wide play pill,
    // and `xs` (30dp) shuffle/repeat anchored to the outer edges with -6dp bleed.
    let base_side = look.dp(36.0).max(30.0);
    let base_gap = look.dp(8.0).max(4.0);
    let base_outer = look.dp(30.0).max(24.0);
    let outer_bleed = look.dp(6.0);
    let outer_edge_pad = (pad - outer_bleed).max(look.dp(4.0));
    let natural_transport = js_round(base_play_h * 1.3)
        + 2.0 * base_side
        + 2.0 * base_gap
        + 2.0 * base_outer
        + look.dp(8.0);
    let fit = (content_w / natural_transport.max(1.0)).clamp(0.35, 1.0);
    let play_h = (base_play_h * fit).max(24.0);
    let play_w = js_round(base_play_h * 1.3 * fit).max(play_h);
    let play = Rect {
        x: panel.cx() - play_w * 0.5,
        y: transport_y + (transport_h - play_h) * 0.5,
        w: play_w,
        h: play_h,
    };
    let side_button = (base_side * fit).max(18.0);
    let button_gap = (base_gap * fit).max(2.0);
    let side_y = transport_y + (transport_h - side_button) * 0.5;
    let previous = Rect {
        x: play.x - button_gap - side_button,
        y: side_y,
        w: side_button,
        h: side_button,
    };
    let next = Rect {
        x: play.right() + button_gap,
        y: side_y,
        w: side_button,
        h: side_button,
    };
    let outer_size = (base_outer * fit).max(20.0).min(transport_h);
    let outer_y = transport_y + (transport_h - outer_size) * 0.5;
    let shuffle = Rect {
        x: (panel.x + outer_edge_pad).min((previous.x - outer_size - look.dp(2.0)).max(panel.x)),
        y: outer_y,
        w: outer_size,
        h: outer_size,
    };
    let repeat = Rect {
        x: (panel.right() - outer_edge_pad - outer_size)
            .max((next.right() + look.dp(2.0)).min(panel.right() - outer_size)),
        y: outer_y,
        w: outer_size,
        h: outer_size,
    };

    let vol_h = look.dp(30.0).max(24.0).min(header_h);
    let vol_y = header_bottom - vol_h;
    let vol_x = if hero {
        (close.x - close_size * 3.0 - look.dp(12.0)).max(info_x)
    } else if model.panel_style == MediaPanelStyle::Mini {
        info_x
    } else {
        (info_x - look.dp(6.0)).max(cover.right() + look.dp(2.0))
    };
    let vol_right = if hero {
        vol_x + vol_h
    } else {
        (close.x - look.dp(6.0)).max(vol_x + vol_h)
    };
    let vol_mute_size = vol_h.min((vol_right - vol_x).max(16.0));
    let volume_mute = Rect {
        x: vol_x,
        y: vol_y,
        w: vol_mute_size,
        h: vol_h,
    };
    let vol_gap = look.dp(4.0);
    let volume_slider = Rect {
        x: volume_mute.right() + vol_gap,
        y: vol_y,
        w: (vol_right - (volume_mute.right() + vol_gap)).max(0.0),
        h: vol_h,
    };

    let rem_w = look.dp(48.0).min(content_w * 0.35);
    let rem_pad = look.dp(6.0);
    let remaining_label = Rect {
        x: progress.right() - rem_w - rem_pad,
        y: time_y - rem_pad,
        w: rem_w + rem_pad * 2.0,
        h: line_height(time_size) + rem_pad * 2.0,
    };

    let source_chip = {
        let (has_artist, player_name) = match model.media.as_ref() {
            Some(media) => {
                let name = media.player.trim();
                (
                    !media.artist.trim().is_empty(),
                    if name.is_empty() {
                        "Media player".to_owned()
                    } else {
                        name.to_owned()
                    },
                )
            }
            None => (false, String::new()),
        };
        if player_name.is_empty() {
            Rect {
                x: info_x,
                y: cover.y,
                w: 0.0,
                h: 0.0,
            }
        } else {
            let title_size = look.fs(16.0).max(13.0);
            let artist_size = look.fs(13.0).max(10.5);
            let source_size = look.fs(12.0).max(9.5);
            let line_gap = look.dp(1.0).max(1.0);
            let stack_y = header_y + look.dp(2.0);
            let source_h = look.dp(22.0).max(line_height(source_size) + look.dp(4.0));
            let source_y = (stack_y
                + line_height(title_size)
                + if has_artist {
                    line_gap + line_height(artist_size)
                } else {
                    0.0
                }
                + line_gap)
                .min((vol_y - source_h - look.dp(1.0)).max(stack_y));
            let pad_x = look.dp(SOURCE_PAD_X).max(4.0);
            let icon_reserve = look.dp(SOURCE_ICON_GAP + SOURCE_ICON_SIZE);
            let label_w = text_width_weighted(&player_name, source_size, 560);
            let max_w = (header_w + pad_x * 2.0).max(20.0);
            Rect {
                x: if hero {
                    content_x + look.dp(10.0)
                } else {
                    info_x - pad_x
                },
                y: if hero {
                    content_top + look.dp(10.0)
                } else {
                    source_y
                },
                w: (pad_x * 2.0 + label_w + icon_reserve).min(max_w),
                h: source_h,
            }
        }
    };

    MediaDialogLayout {
        panel,
        radius,
        pad,
        content_w,
        cover,
        cover_radius,
        header_y,
        hero_area,
        style: model.panel_style,
        close,
        info_x,
        info_w,
        header_w,
        progress,
        time_y,
        transport,
        shuffle,
        previous,
        play,
        next,
        repeat,
        volume_mute,
        volume_slider,
        remaining_label,
        source_chip,
        viz_strip,
    }
}

/// Routes a pointer in output logical pixels to a media dialog action.
pub fn hit_media_dialog(layout: &MediaDialogLayout, x: f32, y: f32) -> MediaDialogAction {
    if !layout.panel.contains(x, y) {
        return MediaDialogAction::Outside;
    }
    if layout.close.contains(x, y) {
        return MediaDialogAction::Close;
    }
    let hit_half = (layout.progress.h * 2.75).max(11.0);
    if x >= layout.progress.x
        && x <= layout.progress.right()
        && (y - layout.progress.cy()).abs() <= hit_half
    {
        return MediaDialogAction::Seek;
    }
    if layout.play.contains(x, y) {
        return MediaDialogAction::PlayPause;
    }
    if layout.previous.contains(x, y) {
        return MediaDialogAction::Previous;
    }
    if layout.next.contains(x, y) {
        return MediaDialogAction::Next;
    }
    MediaDialogAction::Noop
}

/// Capability-aware hit-testing matching `Mpris.qml`: disabled or unsupported
/// controls fall through to `Noop` instead of triggering actions.
pub fn hit_media_dialog_with_controls(
    layout: &MediaDialogLayout,
    controls: &MediaControls,
    look: &LookConfig,
    x: f32,
    y: f32,
) -> MediaDialogAction {
    if !layout.panel.contains(x, y) {
        return MediaDialogAction::Outside;
    }
    if layout.close.contains(x, y) {
        return MediaDialogAction::Close;
    }
    if controls.volume_supported() {
        if layout.volume_mute.contains(x, y) {
            return if controls.can_set_volume() {
                MediaDialogAction::VolumeMute
            } else {
                MediaDialogAction::Noop
            };
        }
        let vol_pad = look.dp(6.0);
        let vol_hit = Rect {
            x: layout.volume_slider.x,
            y: layout.volume_slider.y - vol_pad,
            w: layout.volume_slider.w,
            h: layout.volume_slider.h + vol_pad * 2.0,
        };
        if layout.volume_slider.w > 4.0 && vol_hit.contains(x, y) {
            return if controls.can_set_volume() {
                MediaDialogAction::VolumeSlider
            } else {
                MediaDialogAction::Noop
            };
        }
    }
    if layout.cover.w > 0.0 && layout.cover.h > 0.0 && layout.cover.contains(x, y) {
        return if (layout.style != MediaPanelStyle::Vinyl && controls.can_raise)
            || controls.can_toggle_playing()
        {
            MediaDialogAction::Cover
        } else {
            MediaDialogAction::Noop
        };
    }
    let hit_half = (layout.progress.h * 2.75).max(11.0);
    if x >= layout.progress.x
        && x <= layout.progress.right()
        && (y - layout.progress.cy()).abs() <= hit_half
    {
        return if controls.can_seek_now() {
            MediaDialogAction::Seek
        } else {
            MediaDialogAction::Noop
        };
    }
    if layout.remaining_label.contains(x, y) {
        return MediaDialogAction::ToggleRemaining;
    }
    if layout.play.contains(x, y) {
        return if controls.can_toggle_playing() {
            MediaDialogAction::PlayPause
        } else {
            MediaDialogAction::Noop
        };
    }
    if layout.previous.contains(x, y) {
        return if controls.can_go_previous_now() {
            MediaDialogAction::Previous
        } else {
            MediaDialogAction::Noop
        };
    }
    if layout.next.contains(x, y) {
        return if controls.can_go_next_now() {
            MediaDialogAction::Next
        } else {
            MediaDialogAction::Noop
        };
    }
    if controls.shuffle_supported() && layout.shuffle.contains(x, y) {
        return if controls.can_set_shuffle() {
            MediaDialogAction::Shuffle
        } else {
            MediaDialogAction::Noop
        };
    }
    if controls.loop_supported() && layout.repeat.contains(x, y) {
        return if controls.can_set_loop() {
            MediaDialogAction::Repeat
        } else {
            MediaDialogAction::Noop
        };
    }
    MediaDialogAction::Noop
}

/// Playback hit regions for the bar media module. Controls are always
/// present in the transport style and precede the track title.
pub fn full_bar_media_play_rect(media_pill: Rect, look: &LookConfig) -> Option<Rect> {
    let transport = look.bar.media_style == "controls";
    if !look.bar.media_play_button && !transport {
        return None;
    }
    let w = js_round(look.bar_dp(24.0) * 1.3);
    let h = look.bar_dp(24.0);
    let pad = look.bar_dp(10.0);
    let x = if transport {
        media_pill.x + pad + look.bar_dp(24.0) + look.bar_dp(2.0)
    } else {
        media_pill.right() - pad - w
    };
    (w > 0.0 && h > 0.0 && x >= media_pill.x && x + w <= media_pill.right()).then_some(Rect {
        x,
        y: media_pill.cy() - h * 0.5,
        w,
        h,
    })
}
