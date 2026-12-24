// SPDX-License-Identifier: LicenseRef-Unknown
//! Overview grid layout computation, hit testing and clipping helpers.

use super::*;

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct WindowLayout {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub rect: Rect,
    pub z_order: u32,
    pub hovered: bool,
    pub swap_target: bool,
    pub dragged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewTileLayout {
    pub index: usize,
    pub workspace: Option<u32>,
    pub plus: bool,
    pub monitor: String,
    pub label: String,
    pub tile: Rect,
    pub preview: Rect,
    pub label_rect: Rect,
    pub windows: Vec<WindowLayout>,
    pub active: bool,
    pub selected: bool,
    pub hovered: bool,
    pub drop_target: bool,
    pub enter: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewGroupLayout {
    pub key: String,
    pub label: String,
    pub heading: Rect,
    pub bounds: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewLayout {
    pub screen_w: f32,
    pub screen_h: f32,
    pub card: Rect,
    pub header: Rect,
    pub tiles: Vec<OverviewTileLayout>,
    pub groups: Vec<OverviewGroupLayout>,
    pub visual_order: Vec<usize>,
    pub visual_rank: Vec<usize>,
    pub cols: usize,
    pub rows: usize,
    pub tile_w: f32,
    pub preview_h: f32,
    pub tile_h: f32,
    pub tile_spacing: f32,
    pub card_padding: f32,
    pub group_head: f32,
    pub label_height: f32,
    pub grid_scale: f32,
    pub tile_aspect: f32,
    pub reveal: f32,
    pub frame: OverviewFrame,
}

impl OverviewLayout {
    pub fn tile_at(&self, x: f32, y: f32) -> Option<usize> {
        for idx in self.visual_order.iter().rev() {
            if self
                .tiles
                .get(*idx)
                .is_some_and(|tile| tile.tile.contains(x, y))
            {
                return Some(*idx);
            }
        }
        None
    }

    pub fn window_at_in_tile(&self, x: f32, y: f32, tile: usize) -> Option<u64> {
        let tile = self.tiles.get(tile)?;
        for window in tile.windows.iter().rev() {
            if window.rect.contains(x, y) {
                return Some(window.id);
            }
        }
        None
    }

    pub fn window_at(&self, x: f32, y: f32) -> Option<(usize, u64)> {
        let tile = self.tile_at(x, y)?;
        self.window_at_in_tile(x, y, tile).map(|id| (tile, id))
    }

    pub fn hit_test(&self, x: f32, y: f32) -> OverviewHit {
        if let Some((tile, window)) = self.window_at(x, y) {
            return OverviewHit::Window { tile, window };
        }
        if let Some(tile) = self.tile_at(x, y) {
            if self.tiles[tile].plus {
                return OverviewHit::Plus(tile);
            }
            return OverviewHit::Tile(tile);
        }
        if self.card.contains(x, y) {
            OverviewHit::Card
        } else {
            OverviewHit::Backdrop
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewHit {
    Window { tile: usize, window: u64 },
    Tile(usize),
    Plus(usize),
    Card,
    Backdrop,
}

/// Computes the grid plan, tile rects, clamped window previews and stagger
/// factors. Faithful to `Workspaces.qml`'s `gridPlan` / `slotPos` search.
pub fn overview_layout(
    state: &OverviewState,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> OverviewLayout {
    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        1920.0
    };
    let height = if height.is_finite() && height > 0.0 {
        height
    } else {
        1080.0
    };
    let model = &state.model;
    let frame = state.frame(now_ms, look);
    let reveal = frame.reveal;

    // Tile aspect from the focused monitor (fallback 16:9, clamped 0.5..3.6).
    let focus_monitor = model
        .focused_monitor
        .as_deref()
        .and_then(|key| model.monitor(key))
        .or_else(|| model.monitors.first());
    let tile_aspect = focus_monitor
        .map(OverviewMonitor::logical_size)
        .map(|(w, h)| (w / h).clamp(0.5, 3.6))
        .unwrap_or(16.0 / 9.0);

    let base_preview_h = look.dp(130.0).max(40.0);
    let base_tile_spacing = look.dp(16.0).max(4.0);
    let base_card_padding = look.dp(22.0).max(6.0);
    let base_label_gap = look.dp(6.0).max(2.0);
    let base_label_height = look.dp(16.0).max(8.0);
    let base_group_gap = look.dp(40.0).max(8.0);
    let base_preview_w = base_preview_h * tile_aspect;

    let groups: Vec<OverviewGroup> = model.groups.clone();
    let group_sizes: Vec<usize> = groups
        .iter()
        .map(|g| (g.slots.len() + usize::from(g.plus.is_some())).max(1))
        .collect();
    let most = group_sizes.iter().copied().max().unwrap_or(1).max(1);
    let avail_w = width * 0.86 - base_card_padding * 2.0;
    let avail_h = height * 0.78 - base_card_padding * 2.0;
    let label_block = base_label_gap + base_label_height;
    let head = if model.multi_display {
        label_block
    } else {
        0.0
    };
    let fixed_width = |total: usize| -> f32 {
        let groups_len = groups.len().max(1);
        let between = total.saturating_sub(groups_len) as f32 * base_tile_spacing;
        let group_gaps = groups_len.saturating_sub(1) as f32 * base_group_gap;
        between + group_gaps
    };

    struct Best {
        cols: Vec<usize>,
        total: usize,
        rows: usize,
        preview_w: f32,
        scale: f32,
        score: f32,
    }
    let mut best: Option<Best> = None;
    for k in 1..=most {
        let cols: Vec<usize> = if groups.len() <= 1 {
            vec![k]
        } else {
            group_sizes
                .iter()
                .map(|n| (*n).div_ceil(k).max(1))
                .collect()
        };
        let total = cols.iter().sum::<usize>();
        let rows = cols
            .iter()
            .zip(group_sizes.iter())
            .map(|(c, n)| (*n).div_ceil((*c).max(1)))
            .max()
            .unwrap_or(1)
            .max(1);
        let w_limit = (avail_w - fixed_width(total)) / total.max(1) as f32;
        let h_limit = (avail_h - head - (rows.saturating_sub(1)) as f32 * base_tile_spacing)
            / rows as f32
            - label_block;
        if w_limit <= 24.0 || h_limit <= 16.0 {
            continue;
        }
        let preview_w = w_limit.min(h_limit * tile_aspect).min(base_preview_w);
        let scale = preview_w / base_preview_w.max(1.0);
        let gw = total as f32 * preview_w + fixed_width(total);
        let gh = head
            + rows as f32 * (preview_w / tile_aspect + label_block)
            + (rows.saturating_sub(1)) as f32 * base_tile_spacing;
        let shape_penalty = ((gw / gh.max(1.0)) / tile_aspect).ln().abs();
        let score = scale - shape_penalty * 0.08;
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Best {
                cols,
                total,
                rows,
                preview_w,
                scale,
                score,
            });
        }
    }
    let best = best.unwrap_or_else(|| Best {
        cols: group_sizes.clone(),
        total: group_sizes.iter().sum::<usize>().max(1),
        rows: 1,
        preview_w: 90.0,
        scale: 0.5,
        score: 0.0,
    });

    let grid_scale = best.scale.max(0.5);
    let preview_w = best.preview_w.round().max(1.0);
    let preview_h = (best.preview_w / tile_aspect)
        .round()
        .max(look.dp(24.0))
        .max(1.0);
    let label_gap = look.dp(3.0).max((base_label_gap * grid_scale).round());
    let label_height = look.dp(11.0).max((base_label_height * grid_scale).round());
    let tile_w = preview_w;
    let tile_h = preview_h + label_gap + label_height;
    let tile_spacing = look.dp(8.0).max((base_tile_spacing * grid_scale).round());
    let card_padding = look
        .dp(12.0)
        .max((base_card_padding * (grid_scale + 0.25).min(1.0)).round());
    let group_gap = look.dp(16.0).max((base_group_gap * grid_scale).round());
    let group_head = if model.multi_display {
        label_height + label_gap
    } else {
        0.0
    };
    let grid_columns = best.total.max(1);
    let regular_rows = best.rows.max(1);

    // Display group boxes.
    let mut boxes: Vec<(f32, f32)> = Vec::with_capacity(groups.len());
    let mut cursor_x = 0.0_f32;
    for (idx, _) in groups.iter().enumerate() {
        let c = best.cols.get(idx).copied().unwrap_or(1).max(1);
        let w = c as f32 * tile_w + (c.saturating_sub(1)) as f32 * tile_spacing;
        boxes.push((cursor_x, w));
        cursor_x += w + group_gap;
    }
    let grid_width = boxes.last().map(|(x, w)| x + w).unwrap_or(tile_w);
    let header_h = look.dp(26.0).max(20.0);
    let header_gap = look.dp(10.0).max(6.0);
    let header_block = header_h + header_gap;
    let regular_bottom = group_head + regular_rows as f32 * (tile_h + tile_spacing) - tile_spacing;
    let card_width = (grid_width + card_padding * 2.0).max(1.0).round();
    let card_height = (header_block + regular_bottom.max(tile_h) + card_padding * 2.0)
        .max(1.0)
        .round();
    let card = Rect {
        x: ((width - card_width) * 0.5).round(),
        y: ((height - card_height) * 0.5).round(),
        w: card_width,
        h: card_height,
    };
    let header = Rect {
        x: card.x + card_padding,
        y: card.y + card_padding,
        w: (card.w - card_padding * 2.0).max(1.0),
        h: header_h,
    };
    let content_x = card.x + card_padding;
    let content_y = card.y + card_padding + header_block;
    let step_x = tile_w + tile_spacing;
    let step_y = tile_h + tile_spacing;

    // Per-tile grid positions.
    let mut positions: Vec<Option<(f32, f32)>> = vec![None; model.tiles.len()];
    for (g_idx, group) in groups.iter().enumerate() {
        let Some(&(box_x, _)) = boxes.get(g_idx) else {
            continue;
        };
        let c = best.cols.get(g_idx).copied().unwrap_or(1).max(1);
        let mut cells: Vec<usize> = group.slots.clone();
        if let Some(plus) = group.plus {
            cells.push(plus);
        }
        for (p, cell) in cells.iter().enumerate() {
            if *cell < positions.len() {
                positions[*cell] = Some((
                    content_x + box_x + (p % c) as f32 * step_x,
                    content_y + group_head + (p / c) as f32 * step_y,
                ));
            }
        }
    }

    // Visual order: row-major across blocks.
    let mut visual_order: Vec<usize> = (0..model.tiles.len())
        .filter(|idx| positions.get(*idx).is_some_and(Option::is_some))
        .collect();
    visual_order.sort_by(|a, b| {
        let pa = positions[*a].unwrap();
        let pb = positions[*b].unwrap();
        pa.1.total_cmp(&pb.1).then(pa.0.total_cmp(&pb.0))
    });
    let mut visual_rank = vec![0usize; model.tiles.len()];
    for (rank, idx) in visual_order.iter().enumerate() {
        visual_rank[*idx] = rank;
    }

    let effective_windows = state.effective_windows();
    let dragged = state.dragged_window();
    let (drag_target_tile, drag_swap) = state
        .drag_target()
        .unwrap_or((state.hovered_tile, state.hovered_window));

    let mut tiles = Vec::with_capacity(model.tiles.len());
    for (index, tile_model) in model.tiles.iter().enumerate() {
        let (pos_x, pos_y) = positions[index].unwrap_or((content_x, content_y));
        let enter = state.stagger(reveal, visual_rank[index], visual_order.len());
        let slide_y = (1.0 - enter) * look.dp(12.0);
        let tile_rect = Rect {
            x: pos_x,
            y: pos_y + slide_y,
            w: tile_w,
            h: tile_h,
        };
        let preview_rect = Rect {
            x: tile_rect.x,
            y: tile_rect.y,
            w: tile_w,
            h: preview_h,
        };
        let label_rect = Rect {
            x: tile_rect.x,
            y: preview_rect.bottom() + label_gap,
            w: tile_w,
            h: label_height,
        };
        let mut windows_layout = Vec::new();
        if let Some(ws) = tile_model.workspace {
            let inset = look.dp(5.0).max(1.0);
            let inner = Rect {
                x: preview_rect.x + inset,
                y: preview_rect.y + inset,
                w: (preview_rect.w - inset * 2.0).max(1.0),
                h: (preview_rect.h - inset * 2.0).max(1.0),
            };
            for window in effective_windows
                .iter()
                .filter(|w| w.workspace.max(1) == ws)
            {
                let size = model
                    .monitor(&window.monitor)
                    .map(OverviewMonitor::logical_size)
                    .or_else(|| {
                        (!tile_model.monitor.is_empty())
                            .then(|| model.monitor(&tile_model.monitor))
                            .flatten()
                            .map(OverviewMonitor::logical_size)
                    })
                    .unwrap_or_else(|| {
                        focus_monitor
                            .map(OverviewMonitor::logical_size)
                            .unwrap_or((1920.0, 1080.0))
                    });
                let Some(preview) = clamp_preview(window, size) else {
                    continue;
                };
                let rect = Rect {
                    x: inner.x + preview.norm[0] * inner.w,
                    y: inner.y + preview.norm[1] * inner.h,
                    w: (preview.norm[2] * inner.w).max(2.0),
                    h: (preview.norm[3] * inner.h).max(2.0),
                };
                let rect = Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w.min(inner.right() - rect.x).max(1.0),
                    h: rect.h.min(inner.bottom() - rect.y).max(1.0),
                };
                let swap_target = drag_swap == Some(window.id) && drag_target_tile == Some(index);
                windows_layout.push(WindowLayout {
                    id: window.id,
                    title: window.title.clone(),
                    app_id: window.app_id.clone(),
                    rect,
                    z_order: window.z_order,
                    hovered: state.hovered_window == Some(window.id),
                    swap_target,
                    dragged: dragged == Some(window.id),
                });
            }
            windows_layout.sort_by_key(|w| (w.z_order, w.id));
        }
        tiles.push(OverviewTileLayout {
            index,
            workspace: tile_model.workspace,
            plus: tile_model.plus,
            monitor: tile_model.monitor.clone(),
            label: tile_model.label.clone(),
            tile: tile_rect,
            preview: preview_rect,
            label_rect,
            windows: windows_layout,
            active: tile_model.active,
            selected: state.selected == Some(index),
            hovered: state.hovered_tile == Some(index),
            drop_target: drag_target_tile == Some(index),
            enter,
        });
    }

    let group_layouts: Vec<OverviewGroupLayout> = groups
        .iter()
        .enumerate()
        .map(|(idx, group)| {
            let (box_x, box_w) = boxes.get(idx).copied().unwrap_or((0.0, 0.0));
            OverviewGroupLayout {
                key: group.key.clone(),
                label: group.label.clone(),
                heading: Rect {
                    x: content_x + box_x,
                    y: content_y,
                    w: box_w,
                    h: label_height,
                },
                bounds: Rect {
                    x: content_x + box_x,
                    y: content_y + group_head,
                    w: box_w,
                    h: card.y + card.h - card_padding - (content_y + group_head),
                },
            }
        })
        .collect();

    let _ = focus_monitor;
    OverviewLayout {
        screen_w: width,
        screen_h: height,
        card,
        header,
        tiles,
        groups: group_layouts,
        visual_order,
        visual_rank,
        cols: grid_columns,
        rows: regular_rows,
        tile_w,
        preview_h,
        tile_h,
        tile_spacing,
        card_padding,
        group_head,
        label_height,
        grid_scale,
        tile_aspect,
        reveal,
        frame,
    }
}

impl OverviewTileLayout {
    pub fn swap_target_any(&self) -> bool {
        self.windows.iter().any(|w| w.swap_target)
    }
}

pub fn clamp_to(rect: Rect, bounds: Rect, margin: f32) -> Rect {
    let min_x = bounds.x + margin;
    let min_y = bounds.y + margin;
    let max_x = (bounds.right() - margin).max(min_x);
    let max_y = (bounds.bottom() - margin).max(min_y);
    let x = rect.x.clamp(min_x, max_x);
    let y = rect.y.clamp(min_y, max_y);
    let w = rect.w.min(max_x - x).max(0.0);
    let h = rect.h.min(max_y - y).max(0.0);
    Rect { x, y, w, h }
}
