// SPDX-License-Identifier: MPL-2.0
//! Overview grid layout computation, hit testing and clipping.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct WindowLayout {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub rect: Rect,
    pub z_order: u32,
    pub hovered: bool,
    pub focused: bool,
    pub dragged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewTileLayout {
    pub index: usize,
    pub workspace: Option<u32>,
    pub plus: bool,
    pub monitor: String,
    pub tile: Rect,
    pub windows: Vec<WindowLayout>,
    pub active: bool,
    pub selected: bool,
    pub hovered: bool,
    pub drop_target: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewGroupLayout {
    pub key: String,
    pub label: String,
    pub heading: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewLayout {
    pub screen_w: f32,
    pub screen_h: f32,
    pub card: Rect,
    pub tiles: Vec<OverviewTileLayout>,
    pub groups: Vec<OverviewGroupLayout>,
    pub visual_order: Vec<usize>,
    pub visual_rank: Vec<usize>,
    pub cols: usize,
    pub rows: usize,
    pub tile_w: f32,
    pub tile_h: f32,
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

/// Workspaces per row, as many as fit the panel's width comfortably.
const PANEL_COLUMNS: usize = 5;
const PANEL_WIDTH_SHARE: f32 = 0.93;
const PANEL_HEIGHT_SHARE: f32 = 0.90;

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

    let focus_size = model
        .focused_monitor
        .as_deref()
        .and_then(|key| model.monitor(key))
        .or_else(|| model.monitors.first())
        .map(OverviewMonitor::logical_size)
        .unwrap_or((1920.0, 1080.0));
    let tile_aspect = (focus_size.0 / focus_size.1).clamp(0.5, 3.6);

    let card_padding = look.dp(14.0).max(6.0);
    let tile_spacing = look.dp(12.0).max(4.0);
    let group_gap = look.dp(32.0).max(8.0);
    let label_height = look.dp(16.0).max(10.0);
    let group_head = if model.multi_display {
        label_height + look.dp(6.0).max(2.0)
    } else {
        0.0
    };

    let groups = &model.groups;
    let group_columns = PANEL_COLUMNS.div_ceil(groups.len().max(1));
    let cells: Vec<Vec<usize>> = groups
        .iter()
        .map(|group| group.slots.iter().copied().chain(group.plus).collect())
        .collect();
    let cols: Vec<usize> = cells
        .iter()
        .map(|cells| cells.len().clamp(1, group_columns))
        .collect();
    let total_cols = cols.iter().sum::<usize>().max(1);
    let rows = cells
        .iter()
        .zip(&cols)
        .map(|(cells, cols)| cells.len().div_ceil(*cols))
        .max()
        .unwrap_or(1)
        .max(1);

    let between = cols
        .iter()
        .map(|cols| (cols - 1) as f32 * tile_spacing)
        .sum::<f32>()
        + groups.len().saturating_sub(1) as f32 * group_gap;
    let row_gaps = (rows - 1) as f32 * tile_spacing;
    let avail_w = width * PANEL_WIDTH_SHARE - card_padding * 2.0 - between;
    let avail_h = (height - state.inset.max(0.0)) * PANEL_HEIGHT_SHARE
        - card_padding * 2.0
        - group_head
        - row_gaps;
    let tile_w = (avail_w / total_cols as f32)
        .min(avail_h / rows as f32 * tile_aspect)
        .floor()
        .max(25.0);
    let tile_h = (tile_w / tile_aspect).round().max(17.0);

    let card_w = tile_w * total_cols as f32 + between + card_padding * 2.0;
    let card_h = tile_h * rows as f32 + row_gaps + group_head + card_padding * 2.0;
    let card = Rect {
        x: ((width - card_w) * 0.5).round(),
        y: if state.from_bottom {
            height - state.inset - card_h
        } else {
            state.inset
        }
        .round(),
        w: card_w,
        h: card_h,
    };
    let content_x = card.x + card_padding;
    let content_y = card.y + card_padding;

    let mut positions: Vec<Option<(f32, f32)>> = vec![None; model.tiles.len()];
    let mut group_layouts = Vec::with_capacity(groups.len());
    let mut box_x = content_x;
    for ((group, cells), cols) in groups.iter().zip(&cells).zip(&cols) {
        let box_w = *cols as f32 * tile_w + (cols - 1) as f32 * tile_spacing;
        for (index, cell) in cells.iter().enumerate() {
            if let Some(position) = positions.get_mut(*cell) {
                *position = Some((
                    box_x + (index % cols) as f32 * (tile_w + tile_spacing),
                    content_y + group_head + (index / cols) as f32 * (tile_h + tile_spacing),
                ));
            }
        }
        group_layouts.push(OverviewGroupLayout {
            key: group.key.clone(),
            label: group.label.clone(),
            heading: Rect {
                x: box_x,
                y: content_y,
                w: box_w,
                h: label_height,
            },
        });
        box_x += box_w + group_gap;
    }

    let mut visual_order: Vec<usize> = (0..model.tiles.len())
        .filter(|index| positions[*index].is_some())
        .collect();
    visual_order.sort_by(|a, b| {
        let a = positions[*a].unwrap_or_default();
        let b = positions[*b].unwrap_or_default();
        a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0))
    });
    let mut visual_rank = vec![0usize; model.tiles.len()];
    for (rank, index) in visual_order.iter().enumerate() {
        visual_rank[*index] = rank;
    }

    let effective_windows = state.effective_windows();
    let dragged = state.dragged_window();
    let drop_tile = state.drag_target();

    let mut tiles = Vec::with_capacity(model.tiles.len());
    for (index, tile_model) in model.tiles.iter().enumerate() {
        let (x, y) = positions[index].unwrap_or((content_x, content_y));
        let tile = Rect {
            x,
            y,
            w: tile_w,
            h: tile_h,
        };
        let mut windows = Vec::new();
        if let Some(workspace) = tile_model.workspace {
            for window in effective_windows
                .iter()
                .filter(|window| window.workspace.max(1) == workspace)
            {
                let size = model
                    .monitor(&window.monitor)
                    .or_else(|| model.monitor(&tile_model.monitor))
                    .map_or(focus_size, OverviewMonitor::logical_size);
                let Some(preview) = clamp_preview(window, size) else {
                    continue;
                };
                windows.push(WindowLayout {
                    id: window.id,
                    title: window.title.clone(),
                    app_id: window.app_id.clone(),
                    rect: Rect {
                        x: tile.x + preview.norm[0] * tile.w,
                        y: tile.y + preview.norm[1] * tile.h,
                        w: (preview.norm[2] * tile.w).max(1.0),
                        h: (preview.norm[3] * tile.h).max(1.0),
                    },
                    z_order: window.z_order,
                    hovered: state.hovered_window == Some(window.id),
                    focused: window.focused,
                    dragged: dragged == Some(window.id),
                });
            }
            windows.sort_by_key(|window| (window.z_order, window.id));
        }
        tiles.push(OverviewTileLayout {
            index,
            workspace: tile_model.workspace,
            plus: tile_model.plus,
            monitor: tile_model.monitor.clone(),
            tile,
            windows,
            active: tile_model.active,
            selected: state.keyboard && state.selected == Some(index),
            hovered: state.hovered_tile == Some(index),
            drop_target: drop_tile == Some(index),
        });
    }

    OverviewLayout {
        screen_w: width,
        screen_h: height,
        card,
        tiles,
        groups: group_layouts,
        visual_order,
        visual_rank,
        cols: total_cols,
        rows,
        tile_w,
        tile_h,
        reveal,
        frame,
    }
}
