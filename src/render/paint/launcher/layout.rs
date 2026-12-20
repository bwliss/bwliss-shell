// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher constants, model types, layout computation and hit testing.

use super::*;

pub const LAUNCHER_MAX_W: f32 = 560.0;
pub const LAUNCHER_MAX_H: f32 = 680.0;
pub const LAUNCHER_ROW_H: f32 = 54.0;
pub const LAUNCHER_ROW_GAP: f32 = 4.0;
pub const LAUNCHER_ROW_CALC_H: f32 = 96.0;
pub const LAUNCHER_SEARCH_H: f32 = 56.0;
pub const LAUNCHER_PAD: f32 = 18.0;
pub(super) const LAUNCHER_EMPTY_MIN_H: f32 = 190.0;
pub(super) const LAUNCHER_MORPH_BLUR: f32 = 28.0;

/// Painted scrollbar geometry (panel-space rects) plus raw progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherScrollbarRect {
    pub track: Rect,
    pub thumb: Rect,
    pub offset: f32,
    pub max_offset: f32,
}

/// Mixed-height scroll viewport for an arbitrary row slice. Offsets and
/// visible rows are relative to the slice; the painter adds the list origin.
#[derive(Clone, Debug, PartialEq)]
pub struct LauncherScrollView {
    pub offset: f32,
    pub max_offset: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub visible: Vec<(usize, Rect)>,
    pub row_heights: Vec<f32>,
    pub row_tops: Vec<f32>,
    pub scrollbar: Option<LauncherScrollbar>,
}

pub const LAUNCHER_POWER_CHIPS: [(PowerAction, &str); 5] = [
    (PowerAction::Lock, "lock"),
    (PowerAction::Suspend, "dark_mode"),
    (PowerAction::Logout, "logout"),
    (PowerAction::Reboot, "restart_alt"),
    (PowerAction::Shutdown, "power_settings_new"),
];

#[derive(Clone, Debug)]
pub struct LauncherRow {
    /// Index into the launcher's current result list, stable across filtering.
    pub result_index: usize,
    pub name: String,
    pub comment: String,
    pub icon: Option<Arc<IconAsset>>,
    pub glyph: Option<String>,
    pub emoji: Option<String>,
    pub trailing: Option<String>,
    pub header: bool,
    pub selectable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherHit {
    Outside,
    Panel,
    Entry(usize),
    Mode(LauncherMode),
    Home,
    Back,
    Clear,
    PowerChip(PowerAction),
}

#[derive(Clone, Debug)]
pub struct LauncherModel {
    pub width: f32,
    pub height: f32,
    pub query: String,
    pub mode: LauncherMode,
    pub rows: Vec<LauncherRow>,
    pub selected_entry: Option<usize>,
    pub hover: Option<LauncherHit>,
    pub pressed: Option<LauncherHit>,
    pub loading: bool,
    pub error: Option<String>,
    pub total_matches: usize,
    pub focused: bool,
    pub empty_label: Option<String>,
    pub empty_hint: Option<String>,
    pub armed_power: Option<PowerAction>,
}

#[derive(Clone, Debug)]
pub struct LauncherLayout {
    pub panel: Rect,
    pub mode_bar: Rect,
    pub home: Rect,
    pub mode_tabs: Vec<(LauncherMode, Rect)>,
    pub search: Rect,
    pub back: Option<Rect>,
    pub clear: Option<Rect>,
    pub power_chips: Vec<(PowerAction, Rect)>,
    pub header: Option<Rect>,
    pub row_rects: Vec<(usize, Rect)>,
    pub footer: Rect,
    pub row_capacity: usize,
    pub row_h: f32,
    /// Pixel scroll offset applied to the result list (0 when everything fits).
    pub scroll_offset: f32,
    pub max_scroll: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    /// Indices into the supplied `row_entries` of the visible window.
    pub visible_start: usize,
    pub visible_end: usize,
    pub scrollbar: Option<LauncherScrollbarRect>,
}

pub(super) fn launcher_content_scale(look: &LookConfig) -> f32 {
    look.launcher.content_scale.clamp(0.8, 1.4)
}

pub(super) fn launcher_home_rect(bar: Rect, metrics: &LauncherRowMetrics, look: &LookConfig) -> Rect {
    let px = |value: f32| look.dp(value * metrics.scale);
    let pill = px(34.0).min(bar.h.max(1.0)).max(1.0);
    let center_x = bar.x + metrics.edge_space + metrics.lead_slot * 0.5;
    Rect {
        x: center_x - pill * 0.5,
        y: bar.cy() - pill * 0.5,
        w: pill,
        h: pill,
    }
}

pub(super) fn launcher_mode_tabs(
    _bar: Rect,
    home: Rect,
    active: LauncherMode,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) -> Vec<(LauncherMode, Rect)> {
    let px = |value: f32| look.dp(value * metrics.scale);
    let pill_h = home.h;
    let glyph = px(20.0);
    let label_size = (13.0 * metrics.scale * look.type_scale).round().max(1.0);
    let leading = px(12.0);
    let gap = px(7.0);
    let trailing = px(14.0);
    let mut x = home.right() + px(10.0);
    let mut tabs = Vec::with_capacity(LauncherMode::TABS.len());
    for mode in LauncherMode::TABS {
        let on = mode == active;
        let label_w = mode.label().chars().count() as f32 * label_size * TEXT_CHAR_WIDTH;
        let w = if on {
            leading + glyph + gap + label_w + trailing
        } else {
            pill_h
        };
        tabs.push((
            mode,
            Rect {
                x,
                y: home.y,
                w,
                h: pill_h,
            },
        ));
        x += w + look.dp(4.0);
    }
    tabs
}

pub(super) fn launcher_power_chips(search: Rect, query_empty: bool, look: &LookConfig) -> Vec<(PowerAction, Rect)> {
    if !query_empty {
        return Vec::new();
    }
    let scale = launcher_content_scale(look);
    let px = |value: f32| look.dp(value * scale);
    let size = px(36.0);
    let gap = look.dp(2.0);
    let right = search.right() - look.dp(8.0);
    let count = LAUNCHER_POWER_CHIPS.len();
    let mut chips = Vec::with_capacity(count);
    for (slot, (action, _)) in LAUNCHER_POWER_CHIPS.iter().enumerate() {
        let x = right - size - (count - 1 - slot) as f32 * (size + gap);
        chips.push((
            *action,
            Rect {
                x,
                y: search.cy() - size * 0.5,
                w: size,
                h: size,
            },
        ));
    }
    chips
}

pub(super) fn launcher_row_height_metrics(row: &LauncherRow, metrics: &LauncherRowMetrics) -> f32 {
    if row.header {
        metrics.row_header
    } else if launcher_row_is_calc(row) {
        metrics.row_calc
    } else if row.comment.is_empty() {
        metrics.row_one
    } else {
        metrics.row_two
    }
}

/// Tallest panel the launcher may occupy at an output height.
#[must_use]
pub fn launcher_max_panel_height(height: f32, look: &LookConfig) -> f32 {
    let height = height.max(1.0);
    let metrics = LauncherRowMetrics::from_look(look);
    let px = |value: f32| look.dp(value * metrics.scale);
    (height - px(48.0))
        .min(px(LAUNCHER_MAX_H))
        .max(280.0)
}

/// Pixel height available to the scrolling result list at an output height.
/// Pair with `Launcher::visible_results_window(&LauncherRowMetrics::from_look(look),
/// launcher_list_viewport_height(height, look), 0)` to expose mixed-height
/// rows and the scroll offset to the shell.
#[must_use]
pub fn launcher_list_viewport_height(height: f32, look: &LookConfig) -> f32 {
    let metrics = LauncherRowMetrics::from_look(look);
    let fixed = metrics.pad
        + metrics.mode_h
        + metrics.mode_gap
        + metrics.search_h
        + metrics.content_gap
        + metrics.footer_h
        + metrics.pad;
    (launcher_max_panel_height(height, look) - fixed).max(0.0)
}

#[must_use]
pub fn launcher_row_is_calc(row: &LauncherRow) -> bool {
    row.glyph.as_deref() == Some(CALC_GLYPH)
}

/// Mixed-height height of one painted row.
#[must_use]
pub fn launcher_row_height(row: &LauncherRow, look: &LookConfig) -> f32 {
    let metrics = LauncherRowMetrics::from_look(look);
    launcher_row_height_metrics(row, &metrics)
}

/// Pure mixed-height scroll viewport for a list of rows. `selected_entry` is a
/// row `result_index`; `visible` rects are relative to the viewport origin.
#[must_use]
pub fn launcher_scroll_view(
    row_entries: &[LauncherRow],
    look: &LookConfig,
    viewport_height: f32,
    selected_entry: Option<usize>,
    current_offset: f32,
    max_rows: usize,
) -> LauncherScrollView {
    let metrics = LauncherRowMetrics::from_look(look);
    let row_heights: Vec<f32> = row_entries
        .iter()
        .map(|row| launcher_row_height_metrics(row, &metrics))
        .collect();
    let result_indices: Vec<usize> = row_entries.iter().map(|row| row.result_index).collect();
    let window = launcher_scroll_window(
        &row_heights,
        &result_indices,
        metrics.row_gap,
        0.0,
        viewport_height,
        selected_entry,
        current_offset,
        max_rows,
    );
    let mut visible = Vec::new();
    for (index, row) in row_entries.iter().enumerate() {
        if !window.indices.contains(&row.result_index) {
            continue;
        }
        let Some(top) = window.row_tops.get(index).copied() else {
            continue;
        };
        visible.push((
            row.result_index,
            Rect {
                x: 0.0,
                y: top - window.offset,
                w: 0.0,
                h: row_heights[index],
            },
        ));
    }
    visible.sort_by(|left, right| left.1.y.total_cmp(&right.1.y));
    LauncherScrollView {
        offset: window.offset,
        max_offset: window.max_offset,
        content_height: window.content_height,
        viewport_height: window.viewport_height,
        visible,
        row_heights,
        row_tops: window.row_tops,
        scrollbar: window.scrollbar,
    }
}

#[allow(dead_code)]
pub fn launcher_layout(width: f32, height: f32, row_entries: &[LauncherRow]) -> LauncherLayout {
    launcher_layout_look(
        width,
        height,
        row_entries,
        &LookConfig::default(),
        LauncherMode::Apps,
        false,
    )
}

/// Layout with an explicit selected result and prior scroll offset, used by
/// keyboard scroll-into-view and by the painter.
pub fn launcher_layout_selected_look(
    width: f32,
    height: f32,
    row_entries: &[LauncherRow],
    look: &LookConfig,
    mode: LauncherMode,
    query_empty: bool,
    selected_entry: Option<usize>,
    current_offset: f32,
) -> LauncherLayout {
    let width = width.max(1.0);
    let height = height.max(1.0);
    let metrics = LauncherRowMetrics::from_look(look);
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let pad = metrics.pad;
    let mode_visible = look.launcher.mode_bar;
    let mode_h = metrics.mode_h;
    let mode_gap = metrics.mode_gap;
    let search_h = metrics.search_h;
    let content_gap = metrics.content_gap;
    let row_h = metrics.row_one;
    let row_gap = metrics.row_gap;
    let footer_h = metrics.footer_h;
    let fixed = pad + mode_h + mode_gap + search_h + content_gap + footer_h + pad;
    let max_panel_h = launcher_max_panel_height(height, look);
    let available_h = launcher_list_viewport_height(height, look);
    let row_capacity = if max_panel_h > fixed {
        (((max_panel_h - fixed) + row_gap) / (metrics.row_two + row_gap))
            .floor()
            .max(0.0) as usize
    } else {
        0
    };
    let heights: Vec<f32> = row_entries
        .iter()
        .map(|row| launcher_row_height_metrics(row, &metrics))
        .collect();
    let raw_rows_h = if heights.is_empty() {
        0.0
    } else {
        heights.iter().sum::<f32>() + row_gap * (heights.len() - 1) as f32
    };
    let (viewport_h, scroll_window) = if row_entries.is_empty() {
        (px(LAUNCHER_EMPTY_MIN_H).min(available_h), None)
    } else if raw_rows_h <= available_h {
        let indices: Vec<usize> = row_entries.iter().map(|row| row.result_index).collect();
        let window = launcher_scroll_window(
            &heights,
            &indices,
            row_gap,
            0.0,
            raw_rows_h.max(1.0),
            selected_entry,
            current_offset,
            0,
        );
        (raw_rows_h, Some(window))
    } else {
        let viewport = available_h.max(1.0);
        let indices: Vec<usize> = row_entries.iter().map(|row| row.result_index).collect();
        let window = launcher_scroll_window(
            &heights,
            &indices,
            row_gap,
            0.0,
            viewport,
            selected_entry,
            current_offset,
            0,
        );
        (viewport, Some(window))
    };
    let scroll = scroll_window.unwrap_or(LauncherScrollWindow {
        start: 0,
        end: 0,
        indices: Vec::new(),
        offset: 0.0,
        max_offset: 0.0,
        content_height: raw_rows_h,
        viewport_height: viewport_h,
        row_heights: heights.clone(),
        row_tops: Vec::new(),
        scrollbar: None,
    });
    let base_w = match look.launcher.width.as_str() {
        "compact" => 460.0,
        "wide" => 680.0,
        _ => LAUNCHER_MAX_W,
    };
    let panel_w = px(base_w)
        .min((width - px(48.0)).max(280.0))
        .min(width);
    let panel_h = (fixed + viewport_h).min(max_panel_h).min(height);
    let panel = Rect {
        x: ((width - panel_w) * 0.5).max(0.0),
        y: ((height - panel_h) * 0.5).max(0.0),
        w: panel_w.max(1.0),
        h: panel_h.max(1.0),
    };
    let content_x = panel.x + pad;
    let content_w = (panel.w - pad * 2.0).max(1.0);
    let mode_bar = Rect {
        x: content_x,
        y: panel.y + pad,
        w: content_w,
        h: mode_h,
    };
    let home = if mode_visible {
        launcher_home_rect(mode_bar, &metrics, look)
    } else {
        Rect {
            x: mode_bar.x,
            y: mode_bar.y,
            w: 0.0,
            h: 0.0,
        }
    };
    let mode_tabs = if mode_visible {
        launcher_mode_tabs(mode_bar, home, mode, look, &metrics)
    } else {
        Vec::new()
    };
    let after_head = mode_bar.bottom() + mode_gap;
    let search_top = look.launcher.search_position == "top";
    let search = Rect {
        x: content_x,
        y: after_head + if search_top { 0. } else { viewport_h + content_gap },
        w: content_w,
        h: search_h,
    };
    let back = (mode != LauncherMode::Apps).then(|| Rect {
        x: search.x + px(8.0),
        y: search.cy() - px(20.0),
        w: px(40.0),
        h: px(40.0),
    });
    let clear = (!query_empty).then(|| Rect {
        x: search.right() - look.dp(8.0) - px(40.0),
        y: search.cy() - px(20.0),
        w: px(40.0),
        h: px(40.0),
    });
    let power_chips = if mode == LauncherMode::Apps {
        launcher_power_chips(search, query_empty, look)
    } else {
        Vec::new()
    };
    let list_top = if search_top { search.bottom() + content_gap } else { after_head };
    let footer = Rect {
        x: content_x,
        y: panel.bottom() - pad - footer_h,
        w: content_w,
        h: footer_h,
    };
    let header = mode_visible.then(|| Rect {
        x: content_x,
        y: mode_bar.bottom() + mode_gap * 0.5,
        w: content_w,
        h: 1.0,
    });
    let has_scrollbar = scroll.scrollbar.is_some();
    let gutter = if has_scrollbar { look.dp(14.0) } else { 0.0 };
    let row_w = (content_w - gutter).max(1.0);
    let mut row_rects = Vec::with_capacity(scroll.indices.len());
    let mut first_visible = usize::MAX;
    let mut last_visible = 0usize;
    for (position, row) in row_entries.iter().enumerate() {
        if !scroll.indices.contains(&row.result_index) {
            continue;
        }
        let Some(top) = scroll.row_tops.get(position).copied() else {
            continue;
        };
        let Some(height) = heights.get(position).copied() else {
            continue;
        };
        first_visible = first_visible.min(position);
        last_visible = last_visible.max(position + 1);
        row_rects.push((
            row.result_index,
            Rect {
                x: content_x,
                y: list_top + top - scroll.offset,
                w: row_w,
                h: height,
            },
        ));
    }
    if first_visible == usize::MAX {
        first_visible = 0;
    }
    let scrollbar = scroll.scrollbar.map(|bars| {
        let track = Rect {
            x: content_x + content_w - look.dp(8.0),
            y: list_top,
            w: look.dp(8.0),
            h: viewport_h,
        };
        let thumb_w = look.dp(5.0).max(2.0);
        let thumb = Rect {
            x: track.cx() - thumb_w * 0.5,
            y: track.y + bars.thumb_y,
            w: thumb_w,
            h: bars.thumb_h.max(2.0),
        };
        LauncherScrollbarRect {
            track,
            thumb,
            offset: bars.offset,
            max_offset: bars.max_offset,
        }
    });
    let shown = row_rects.len();
    LauncherLayout {
        panel,
        mode_bar,
        home,
        mode_tabs,
        search,
        back,
        clear,
        power_chips,
        header,
        row_rects,
        footer,
        row_capacity: if shown < row_entries.len() { shown } else { row_capacity },
        row_h,
        scroll_offset: scroll.offset,
        max_scroll: scroll.max_offset,
        content_height: scroll.content_height,
        viewport_height: viewport_h,
        visible_start: first_visible,
        visible_end: last_visible,
        scrollbar,
    }
}

pub fn launcher_layout_look(
    width: f32,
    height: f32,
    row_entries: &[LauncherRow],
    look: &LookConfig,
    mode: LauncherMode,
    query_empty: bool,
) -> LauncherLayout {
    launcher_layout_selected_look(
        width,
        height,
        row_entries,
        look,
        mode,
        query_empty,
        None,
        0.0,
    )
}

pub(super) fn launcher_layout_for_model(model: &LauncherModel, look: &LookConfig) -> LauncherLayout {
    launcher_layout_selected_look(
        model.width,
        model.height,
        &model.rows,
        look,
        model.mode,
        model.query.is_empty(),
        model.selected_entry,
        0.0,
    )
}

#[allow(dead_code)]
pub fn launcher_hit(model: &LauncherModel, x: f32, y: f32) -> LauncherHit {
    launcher_hit_look(model, x, y, &LookConfig::default())
}

pub fn launcher_hit_look(model: &LauncherModel, x: f32, y: f32, look: &LookConfig) -> LauncherHit {
    let layout = launcher_layout_for_model(model, look);
    for (mode, rect) in &layout.mode_tabs {
        if rect.contains(x, y) {
            return LauncherHit::Mode(*mode);
        }
    }
    if layout.home.contains(x, y) {
        return LauncherHit::Home;
    }
    if let Some(back) = layout.back {
        if back.contains(x, y) {
            return LauncherHit::Back;
        }
    }
    if let Some(clear) = layout.clear {
        if clear.contains(x, y) {
            return LauncherHit::Clear;
        }
    }
    for (action, rect) in &layout.power_chips {
        if rect.contains(x, y) {
            return LauncherHit::PowerChip(*action);
        }
    }
    for (result_index, rect) in &layout.row_rects {
        if rect.contains(x, y) {
            let selectable = model
                .rows
                .iter()
                .find(|row| row.result_index == *result_index)
                .is_some_and(|row| row.selectable && !row.header);
            return if selectable {
                LauncherHit::Entry(*result_index)
            } else {
                LauncherHit::Panel
            };
        }
    }
    if layout.panel.contains(x, y) {
        LauncherHit::Panel
    } else {
        LauncherHit::Outside
    }
}
