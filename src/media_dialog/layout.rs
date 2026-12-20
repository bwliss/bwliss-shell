// SPDX-License-Identifier: LicenseRef-Unknown

//! Panel, page and hit-test geometry for the media dialog.

use super::*;

/// Pure geometry for the scrolling lyrics page.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricsLineBox {
    pub index: usize,
    pub rect: Rect,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsViewGeometry {
    pub area: Rect,
    pub line_height: f32,
    pub rows: usize,
    pub start_index: usize,
    pub lines: Vec<LyricsLineBox>,
}

/// Computes the visible lyric line boxes. Synced lyrics keep the current line
/// anchored in the upper third; plain lyrics honour `scroll_override`.
pub fn lyrics_view_geometry(
    area: Rect,
    state: &LyricsState,
    scroll_override: Option<usize>,
    look: &LookConfig,
) -> LyricsViewGeometry {
    let font_size = look.fs(16.0).max(12.0);
    let line_height = (line_height(font_size) + look.dp(6.0).max(4.0)).max(1.0);
    let rows = ((area.h / line_height).floor() as usize).max(1);
    let total = state.lyrics.lines.len();
    let start_index = if total == 0 {
        0
    } else if state.lyrics.synced {
        state.scroll_start(rows, (rows / 3).max(1))
    } else {
        scroll_override
            .unwrap_or(0)
            .min(total.saturating_sub(rows))
    };
    let end = total.min(start_index.saturating_add(rows));
    let mut lines = Vec::with_capacity(end.saturating_sub(start_index));
    for index in start_index..end {
        let slot = index - start_index;
        lines.push(LyricsLineBox {
            index,
            rect: Rect {
                x: area.x,
                y: area.y + slot as f32 * line_height,
                w: area.w,
                h: line_height,
            },
            current: state.lyrics.synced && state.current_index == Some(index),
        });
    }
    LyricsViewGeometry {
        area,
        line_height,
        rows,
        start_index,
        lines,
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

/// Page-switch buttons drawn left of the close button on the player page.
pub fn player_page_buttons(layout: &MediaDialogLayout, look: &LookConfig) -> (Rect, Rect) {
    let size = look.dp(30.0).max(24.0);
    let gap = look.dp(4.0);
    let y = layout.close.y + (layout.close.h - size) * 0.5;
    let queue = Rect {
        x: layout.close.x - gap - size,
        y,
        w: size,
        h: size,
    };
    let lyrics = Rect {
        x: queue.x - gap - size,
        y,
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
            if extras.players.len() > 1 && layout.source_chip.contains(x, y) {
                return MediaDialogExtraAction::CyclePlayer;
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
                    let geometry = lyrics_view_geometry(body, state, None, look);
                    for line in geometry.lines {
                        if line.rect.contains(x, y) {
                            if let Some(entry) = state.lyrics.lines.get(line.index) {
                                return MediaDialogExtraAction::SeekLyricMs(entry.start_ms);
                            }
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

/// Resolved dialog geometry in output logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaDialogLayout {
    pub panel: Rect,
    pub radius: f32,
    pub pad: f32,
    pub content_w: f32,
    pub cover: Rect,
    pub cover_radius: f32,
    pub close: Rect,
    pub info_x: f32,
    pub info_w: f32,
    pub header_w: f32,
    pub progress: Rect,
    pub time_y: f32,
    pub transport: Rect,
    pub previous: Rect,
    pub play: Rect,
    pub next: Rect,
    /// Source-player chip under the track header; clicking cycles player.
    pub source_chip: Rect,
}

/// Computes the dialog panel and controls from the bar pill anchor. The panel
/// hangs below the pill, centered on it and clamped inside the output; on
/// narrow outputs its width shrinks to fit the side margin.
pub fn media_dialog_layout(model: &MediaDialogModel, look: &LookConfig) -> MediaDialogLayout {
    let screen_w = finite_positive(model.screen_w).unwrap_or(1280.0);
    let screen_h = finite_positive(model.screen_h).unwrap_or(800.0);
    let side = look.dp(17.0).max(8.0);
    let panel_w = look
        .dp(PANEL_MAX_WIDTH)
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
    let panel_h = pad * 2.0 + cover_size + gap + progress_h + gap + transport_h;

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
    let panel_x = (anchor_cx - panel_w * 0.5).clamp(side, max_x.max(side));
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
    let cover_radius = look.rad(16.0).min(cover_size * 0.5);
    let cover = Rect {
        x: content_x,
        y: content_top,
        w: cover_size,
        h: cover_size,
    };
    let close_size = look.dp(28.0).max(24.0);
    let close = Rect {
        x: panel.right() - pad - close_size,
        y: content_top,
        w: close_size,
        h: close_size,
    };
    let info_x = cover.right() + look.dp(14.0).max(10.0);
    let info_w = (panel.right() - pad - info_x).max(40.0);
    let header_w = (close.x - look.dp(4.0) - info_x).max(40.0);

    let progress_top = cover.bottom() + gap;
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
    let base_side = look.dp(40.0).max(34.0);
    let base_gap = look.dp(12.0).max(8.0);
    let natural_transport = js_round(base_play_h * 1.3) + 2.0 * base_side + 2.0 * base_gap;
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
            Rect { x: info_x, y: cover.y, w: 0.0, h: 0.0 }
        } else {
            let title_size = look.fs(18.0).max(14.0);
            let artist_size = look.fs(13.0).max(10.5);
            let source_size = look.fs(11.0).max(9.0);
            let line_gap = look.dp(3.0).max(2.0);
            let mut stack_h = line_height(title_size);
            if has_artist {
                stack_h += line_gap + line_height(artist_size);
            }
            stack_h += line_gap + line_height(source_size);
            let stack_y = cover.y + ((cover.h - stack_h) * 0.5).max(0.0);
            let source_y = stack_y
                + line_height(title_size)
                + if has_artist {
                    line_gap + line_height(artist_size)
                } else {
                    line_gap
                };
            let chip_w = text_width(&player_name, source_size) + look.dp(28.0).max(18.0);
            Rect {
                x: info_x,
                y: source_y - look.dp(3.0).max(2.0),
                w: chip_w.min(info_w.max(20.0)),
                h: line_height(source_size) + look.dp(6.0).max(4.0),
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
        close,
        info_x,
        info_w,
        header_w,
        progress,
        time_y,
        transport,
        previous,
        play,
        next,
        source_chip,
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

/// Returns the bounds of the bar pill's dedicated play/pause button for the
/// full bar style, or `None` when that button is not painted. The pill itself
/// still opens the dialog when its row or cover is clicked.
pub fn full_bar_media_play_rect(media_pill: Rect, look: &LookConfig) -> Option<Rect> {
    if !look.bar_full() || !look.bar.media_play_button {
        return None;
    }
    let button_w = js_round(look.bar_dp(24.0) * 1.3);
    let button_h = look.bar_dp(24.0);
    if button_w <= 0.0 || button_h <= 0.0 {
        return None;
    }
    // `full_media_spec` centers `row_w` inside `module_w = row_w + bar_dp(20)`,
    // so the play button's trailing edge sits half that padding from the pill.
    let right = media_pill.right() - look.bar_dp(20.0) * 0.5;
    let rect = Rect {
        x: right - button_w,
        y: media_pill.cy() - button_h * 0.5,
        w: button_w,
        h: button_h,
    };
    (rect.w <= media_pill.w && rect.x >= media_pill.x).then_some(rect)
}
