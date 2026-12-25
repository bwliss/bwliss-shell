// SPDX-License-Identifier: MPL-2.0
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

/// Wallpaper picker horizontal scrollbar dimensions, shared by the
/// painter and the shell's pointer-drag hit testing so the grabbable
/// band always matches the painted track/thumb.
pub const WALLPAPER_SCROLLBAR_TRACK_H: f32 = 12.0;
pub const WALLPAPER_SCROLLBAR_MIN_THUMB_W: f32 = 64.0;
/// Interactive band height for the picker scrollbar: the thumb grows
/// past the thin track line on hover/press (Settings-style), and the
/// whole band is the grabbable/hoverable area.
pub const WALLPAPER_SCROLLBAR_BAND_H: f32 = 18.0;

/// Scrollbar band rect (panel space) shared by the painter and the
/// shell's hover/drag hit-testing.
#[must_use]
pub fn wallpaper_scrollbar_band(
    area_w: f32,
    area_bottom: f32,
    area_x: f32,
    look: &LookConfig,
) -> Rect {
    let metrics = LauncherRowMetrics::from_look(look);
    let px = |value: f32| look.dp(value * metrics.scale);
    let track_w = wallpaper_scrollbar_track_w(area_w, look);
    let track_y = wallpaper_scrollbar_track_y(area_bottom, look);
    let center_y = track_y + px(WALLPAPER_SCROLLBAR_TRACK_H) * 0.5;
    let band_h = px(WALLPAPER_SCROLLBAR_BAND_H);
    Rect {
        x: area_x + (area_w - track_w) * 0.5,
        y: center_y - band_h * 0.5,
        w: track_w,
        h: band_h,
    }
}

/// Track width for the wallpaper picker scrollbar under the caption.
#[must_use]
pub fn wallpaper_scrollbar_track_w(area_w: f32, look: &LookConfig) -> f32 {
    let metrics = LauncherRowMetrics::from_look(look);
    let px = |value: f32| look.dp(value * metrics.scale);
    let max_w = (area_w - px(48.0)).max(px(80.0));
    (area_w * 0.85).min(max_w).max(px(220.0).min(max_w))
}

/// Track top (panel space) for the wallpaper picker scrollbar: below
/// the caption line under `area_bottom`.
#[must_use]
pub fn wallpaper_scrollbar_track_y(area_bottom: f32, look: &LookConfig) -> f32 {
    let metrics = LauncherRowMetrics::from_look(look);
    let px = |value: f32| look.dp(value * metrics.scale);
    area_bottom + px(12.0) + crate::render::line_height(look.dp(15.0)) + px(6.0)
}

/// Interactive vertical scrollbar band rect (panel space) placed at the far
/// right side of the launcher panel when the wallpaper picker uses vertical
/// scrolling.
#[must_use]
pub fn wallpaper_scrollbar_band_vertical(
    area: Rect,
    panel: Rect,
    look: &LookConfig,
) -> Rect {
    let metrics = LauncherRowMetrics::from_look(look);
    let px = |value: f32| look.dp(value * metrics.scale);
    let band_w = px(WALLPAPER_SCROLLBAR_BAND_H);
    let right_pad = px(10.0);
    let top = area.y + px(8.0);
    let h = (area.h - px(16.0)).max(px(48.0));
    Rect {
        x: panel.right() - right_pad - band_w,
        y: top,
        w: band_w,
        h,
    }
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
    /// Raster preview filling the badge (clipboard image entries). Painted
    /// rounded and cover-cropped, unlike the square app-icon path.
    pub thumb: Option<Arc<IconAsset>>,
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
    EntryRemove(usize),
    Mode(LauncherMode),
    Home,
    Back,
    Clear,
    ClipboardClear,
    PowerChip(PowerAction),
}

/// One wallpaper in the immersive picker: its result row, display name
/// (filename stem, as Lucid's caption), decoded thumbnail when ready and
/// whether it is the wallpaper currently applied.
#[derive(Clone, Debug)]
pub struct WallpaperPickerItem {
    pub result_index: usize,
    pub name: String,
    pub thumb: Option<Arc<IconAsset>>,
    pub applied: bool,
}

/// The immersive wallpaper picker state carried by [`LauncherModel`]: the
/// filtered wallpaper list in picker order, the selected position within
/// it, and the layout configuration from Settings → Theme.
#[derive(Clone, Debug)]
pub struct WallpaperPickerModel {
    pub config: bwliss_shell::launcher::WallpaperPickerConfig,
    pub items: Vec<WallpaperPickerItem>,
    /// Index into `items` of the selected wallpaper.
    pub current: usize,
}

/// One settled picker card: panel-space rect, corner radius and opacity
/// (0 when parked off-stage, kept so transitions can grow it in).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallpaperSlot {
    pub result_index: usize,
    pub item_index: usize,
    pub rect: Rect,
    pub radius: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug)]
pub struct LauncherModel {
    pub width: f32,
    pub height: f32,
    pub query: String,
    /// Caret/anchor byte indices into `query` (shared TextEdit state).
    pub query_cursor: usize,
    pub query_anchor: usize,
    /// Blink phase of the focused query caret.
    pub caret_visible: bool,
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
    /// Immersive wallpaper picker, present in Wallpapers mode when the
    /// filtered list is non-empty; the painter draws cards instead of rows.
    pub wallpaper_picker: Option<WallpaperPickerModel>,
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
    pub clipboard_clear: Option<Rect>,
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
    /// Settled immersive-picker cards (panel-space), empty outside
    /// Wallpapers mode. Mirrors `row_rects` for hit testing.
    pub picker_slots: Vec<WallpaperSlot>,
    /// Picker stage/grid area in panel space (caption sits below it).
    pub picker_area: Rect,
    /// Settled tiles-grid horizontal scroll offset.
    pub picker_scroll_x: f32,
    /// Uniform fit scale applied to the whole mode-tab row (1 at normal
    /// widths). Below 1 the glyph, label and paddings shrink with the tab
    /// rects so every tab stays inside the bar on narrow windows.
    pub mode_tab_scale: f32,
    /// Settled gap between mode tabs, already multiplied by `mode_tab_scale`.
    pub mode_tab_gap: f32,
}

pub(super) fn launcher_content_scale(look: &LookConfig) -> f32 {
    look.launcher.content_scale.clamp(0.8, 1.4)
}

pub(super) fn launcher_home_rect(
    bar: Rect,
    metrics: &LauncherRowMetrics,
    look: &LookConfig,
) -> Rect {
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

/// Natural (unscaled) mode-tab measurements shared by the settled layout,
/// the animated tab rects and the painter, so all three agree on the glyph,
/// label size and paddings of the expanded pill.
pub(super) struct LauncherModeTabMetrics {
    /// Height of the pill row (the home mark's size).
    pub pill_h: f32,
    pub glyph: f32,
    pub label_size: f32,
    pub leading: f32,
    pub label_gap: f32,
    pub trailing: f32,
    /// Gap between neighbouring tabs (Lucid `4 * launcherScale`).
    pub gap: f32,
    /// Margin between the home mark and the first tab.
    pub home_margin: f32,
}

pub(super) fn launcher_mode_tab_metrics(
    home: Rect,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) -> LauncherModeTabMetrics {
    let px = |value: f32| look.dp(value * metrics.scale);
    LauncherModeTabMetrics {
        pill_h: home.h,
        glyph: px(20.0),
        label_size: (13.0 * metrics.scale * look.type_scale).round().max(1.0),
        leading: px(12.0),
        label_gap: px(7.0),
        trailing: px(14.0),
        gap: px(4.0),
        home_margin: px(10.0),
    }
}

/// Width of one tab's label at the tab label size. The per-glyph bar measure
/// tracks the rendered advances (plus labelLarge tracking) far closer than a
/// flat per-character estimate: "Commands" at weight 560 is ~12% wider than
/// `chars * size * 0.56`, which left its pill short of the text.
pub(super) fn launcher_tab_label_width(mode: LauncherMode, label_size: f32) -> f32 {
    full_text_width(mode.label(), label_size, 0.2)
}

/// Natural expanded width of `mode`'s tab: leading pad, glyph, label gap,
/// measured label and trailing pad (Lucid `LauncherHead` item width).
#[must_use]
pub(super) fn launcher_tab_active_width(mode: LauncherMode, tab: &LauncherModeTabMetrics) -> f32 {
    (tab.leading
        + tab.glyph
        + tab.label_gap
        + launcher_tab_label_width(mode, tab.label_size)
        + tab.trailing)
        .max(tab.pill_h)
}

/// Settled mode-tab rects. `right_limit` is the rightmost x the row may
/// reach (the bar's right edge minus the count readout's reservation). When
/// the natural row does not fit, the whole row — margin, gaps, glyph and
/// label — scales down uniformly (`mode_tab_scale` in the layout) so every
/// tab stays inside the bar, non-overlapping and hittable at any content
/// scale or window width.
pub(super) fn launcher_mode_tabs(
    home: Rect,
    active: LauncherMode,
    right_limit: f32,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) -> (Vec<(LauncherMode, Rect)>, f32, f32) {
    let tab = launcher_mode_tab_metrics(home, look, metrics);
    let natural: Vec<f32> = LauncherMode::TABS
        .iter()
        .map(|mode| {
            if *mode == active {
                launcher_tab_active_width(*mode, &tab)
            } else {
                tab.pill_h
            }
        })
        .collect();
    let gaps_total = tab.gap * (natural.len().saturating_sub(1) as f32);
    let natural_total: f32 = natural.iter().sum::<f32>() + gaps_total + tab.home_margin;
    let available = (right_limit - home.right()).max(0.0);
    let scale = if natural_total > 0.0 && available > 0.0 {
        (available / natural_total).min(1.0)
    } else if available <= 0.0 {
        0.0
    } else {
        1.0
    };
    let gap = tab.gap * scale;
    let mut x = home.right() + tab.home_margin * scale;
    let mut tabs = Vec::with_capacity(LauncherMode::TABS.len());
    for (mode, width) in LauncherMode::TABS.iter().zip(natural.iter()) {
        tabs.push((
            *mode,
            Rect {
                x,
                y: home.y,
                w: width * scale,
                h: tab.pill_h,
            },
        ));
        x += width * scale + gap;
    }
    (tabs, scale, gap)
}

/// Width reserved at the bar's trailing edge for the count readout: its
/// measured text, an 8px gap, and the 6px inset the painter anchors it at.
/// With no matches only the inset is reserved.
pub(super) fn launcher_mode_bar_count_reserve(
    total_matches: usize,
    mode: LauncherMode,
    query_empty: bool,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) -> f32 {
    let px = |value: f32| look.dp(value * metrics.scale);
    let inset = px(6.0);
    if total_matches == 0 {
        return inset;
    }
    let count = if mode == LauncherMode::Apps && query_empty {
        format!("{total_matches} apps")
    } else {
        format!(
            "{total_matches} result{}",
            if total_matches == 1 { "" } else { "s" }
        )
    };
    let size = (11.0 * metrics.scale * look.type_scale).round().max(1.0);
    inset + px(8.0) + full_text_width(&count, size, 0.2)
}

/// Per-frame tab rects for the sliding transition: each tab's width is
/// interpolated between its collapsed pill and its natural expanded width by
/// its expansion fraction (which may overshoot slightly), and neighbours are
/// laid out cumulatively so they slide as a tab grows or shrinks. The first
/// tab keeps its settled x. Painting draws these rects and
/// [`launcher_hit_animated_look`] hit-tests them, so what is seen is what
/// is clicked even mid-slide; the settled layout remains the fallback when
/// no animation state is carried.
pub fn launcher_animated_mode_tabs(
    layout: &LauncherLayout,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
    active: LauncherMode,
    expansions: &[(LauncherMode, f32)],
) -> Vec<(LauncherMode, Rect)> {
    let Some((_, first)) = layout.mode_tabs.first() else {
        return Vec::new();
    };
    let tab = launcher_mode_tab_metrics(layout.home, look, metrics);
    let inactive_w = tab.pill_h * layout.mode_tab_scale;
    let mut x = first.x;
    let mut rects = Vec::with_capacity(layout.mode_tabs.len());
    for (mode, settled) in &layout.mode_tabs {
        let expansion = expansions
            .iter()
            .find(|(candidate, _)| candidate == mode)
            .map_or(if *mode == active { 1.0 } else { 0.0 }, |(_, value)| *value)
            .clamp(-0.05, 1.12);
        let active_w = launcher_tab_active_width(*mode, &tab) * layout.mode_tab_scale;
        let w = (inactive_w + expansion * (active_w - inactive_w)).max(1.0);
        rects.push((
            *mode,
            Rect {
                x,
                y: settled.y,
                w,
                h: settled.h,
            },
        ));
        x += w + layout.mode_tab_gap;
    }
    rects
}

pub(super) fn launcher_power_chips(
    search: Rect,
    query_empty: bool,
    look: &LookConfig,
) -> Vec<(PowerAction, Rect)> {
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
    (height - px(48.0)).min(px(LAUNCHER_MAX_H)).max(280.0)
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

/// Picker panel/content metrics (Lucid `Dock.qml` `wallHeroW`…`menuWidth`):
/// hero card size, the panel width the style asks for, the content viewport
/// height, and the tiles grid's tile/cell sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallpaperPickerMetrics {
    pub hero_w: f32,
    pub hero_h: f32,
    pub panel_w: f32,
    pub viewport_h: f32,
    pub tile: f32,
    pub cell_w: f32,
}

#[must_use]
pub fn wallpaper_picker_metrics(
    config: &bwliss_shell::launcher::WallpaperPickerConfig,
    count: usize,
    width: f32,
    height: f32,
    look: &LookConfig,
) -> WallpaperPickerMetrics {
    let metrics = LauncherRowMetrics::from_look(look);
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let gap = px(10.0);
    let hero_w = px(420.0).min((width * 0.177).round()).max(px(280.0));
    let hero_h = (hero_w * 0.62).round();
    let (mid_share, small_share) = config.strip_step_shares();
    let base_w =
        hero_w + 2.0 * ((hero_w * 0.70).round() + gap) + 2.0 * ((hero_w * 0.44).round() + gap);
    let strip_w = hero_w
        + 2.0 * ((hero_w * mid_share).round() + gap)
        + 2.0 * ((hero_w * small_share).round() + gap)
        + if config.strip_sides == 3 {
            2.0 * (((hero_w * small_share).round() * 0.68).round() + gap)
        } else {
            0.0
        };
    let rows = config.tiles_rows_clamped() as f32;
    let tile_base = (hero_h * 0.5).round();
    let content_max = (height * 0.62).round().max(px(400.0));
    let tile = px(40.0).max(tile_base.min(((content_max - px(56.0)) / rows).floor()));
    let cell_w = if config.tiles_aspect == "wide" {
        (tile * 16.0 / 9.0).round()
    } else {
        tile
    };
    let cols = ((count as f32) / rows).ceil().max(1.0);
    let tiles_w = cols * cell_w + px(24.0);
    let pills_w = {
        let slims = count.saturating_sub(1) as f32;
        let row = match config.pills_shape.as_str() {
            "full" => {
                (hero_w + slims * (px(64.0) + gap)).max((slims * (px(64.0) + gap) / 0.6).ceil())
            }
            "wave" => (hero_w * 0.9).round() + slims * (px(40.0) + gap),
            _ => hero_w + slims * (px(52.0) + gap),
        };
        (base_w + px(12.0)).min(row)
    };
    let style_w = match config.style.as_str() {
        "tiles" => tiles_w,
        "pills" => pills_w,
        "strip" => strip_w,
        _ => base_w,
    };
    let panel_w = (style_w + metrics.pad * 2.0)
        .min((width - px(48.0)).max(280.0))
        .min(width)
        .max(1.0);
    // Caption plus the thick picker scrollbar sit below the picker
    // area inside this reservation (vertical mode moves the scrollbar to
    // the right edge, so it only needs room for the caption line).
    let viewport_h = if config.is_tiles() {
        rows * tile + px(74.0)
    } else if config.scroll_axis == "vertical" {
        (hero_h * 1.65).clamp(px(360.0), px(480.0)) + px(48.0)
    } else {
        hero_h + px(80.0)
    };
    WallpaperPickerMetrics {
        hero_w,
        hero_h,
        panel_w,
        viewport_h,
        tile,
        cell_w,
    }
}

/// Settled horizontal scroll for the tiles grid: keep the current cell
/// contained (`GridView.Contain`), centred while the grid fits.
#[must_use]
pub fn wallpaper_tiles_scroll(picker: &WallpaperPickerModel, area_w: f32, cell_w: f32) -> f32 {
    let rows = picker.config.tiles_rows_clamped() as usize;
    let count = picker.items.len();
    if count == 0 || rows == 0 {
        return 0.0;
    }
    let cols = (count + rows - 1) / rows;
    let content_w = cols as f32 * cell_w;
    if content_w <= area_w {
        return 0.0;
    }
    let col = (picker.current / rows) as f32;
    let cell_x = col * cell_w;
    // Contain the current cell with the smallest move from rest at its
    // column start; the painter's transition carries the scroll smoothly.
    cell_x.min((content_w - area_w).max(0.0))
}

/// One slot-style card's settled rect/radius/opacity for `offset` places
/// from the selected wallpaper, relative to the stage's top-left. Ports
/// Lucid `WallpaperBento.slotRect`, `WallpaperStrip` tiers and
/// `WallpaperPills.slotRect`.
#[allow(clippy::too_many_arguments)]
fn wallpaper_slot_for_offset(
    config: &bwliss_shell::launcher::WallpaperPickerConfig,
    offset: i32,
    current: usize,
    count: usize,
    stage_w: f32,
    stage_h: f32,
    hero_w: f32,
    hero_h: f32,
    look: &LookConfig,
    scale: f32,
) -> (Rect, f32, f32) {
    let px = |value: f32| look.dp(value * scale);
    let rad = |value: f32| look.rad(value * scale);
    let cell = |x: f32, y: f32, w: f32, h: f32, r: f32, o: f32| {
        (
            Rect {
                x,
                y,
                w: w.max(0.0),
                h: h.max(0.0),
            },
            r,
            o,
        )
    };
    match config.style.as_str() {
        "bento" => {
            let gap = px(8.0);
            let show_prev = config.bento_prev;
            let prev_w = if show_prev {
                (stage_w * 0.11).round()
            } else {
                0.0
            };
            let main_w = (stage_w * config.bento_hero_share()).round();
            let rest_w = stage_w - prev_w - main_w - if show_prev { 4.0 } else { 3.0 } * gap;
            let a_w = (rest_w * 0.4).round();
            let b_w = (rest_w * 0.3).round();
            let c_w = rest_w - a_w - b_w;
            let x_main = if show_prev { prev_w + gap } else { 0.0 };
            let x_a = x_main + main_w + gap;
            let x_b = x_a + a_w + gap;
            let x_c = x_b + b_w + gap;
            let half = (stage_h - gap) / 2.0;
            let tall = ((stage_h - gap) * 0.58).round();
            let short = (stage_h - gap) - tall;
            match offset {
                0 => cell(x_main, 0.0, main_w, stage_h, rad(28.0), 1.0),
                1 => cell(x_a, 0.0, a_w, stage_h, rad(20.0), 0.95),
                2 => cell(x_b, 0.0, b_w, tall, rad(16.0), 0.9),
                3 => cell(x_b, tall + gap, b_w, short, rad(16.0), 0.9),
                4 => cell(x_c, 0.0, c_w, short, rad(16.0), 0.85),
                5 => cell(x_c, short + gap, c_w, tall, rad(16.0), 0.85),
                -1 if show_prev => cell(0.0, 0.0, prev_w, half, rad(16.0), 0.8),
                -2 if show_prev => cell(0.0, half + gap, prev_w, half, rad(16.0), 0.7),
                _ => cell(
                    if offset > 0 { stage_w } else { -main_w },
                    0.0,
                    c_w,
                    half,
                    rad(16.0),
                    0.0,
                ),
            }
        }
        "pills" => {
            let shape = config.pills_shape.as_str();
            let gap = px(10.0);
            let pill_w = if shape == "wave" { px(40.0) } else { px(52.0) };
            let open_w = if shape == "full" {
                hero_w.max((stage_w * 0.4).round())
            } else if shape == "wave" {
                (hero_w * 0.9).round()
            } else {
                hero_w
            };
            let slims = (count.saturating_sub(1) as i32).min(if shape == "full" {
                16
            } else {
                (((stage_w - open_w + gap) / (pill_w + gap)).floor() as i32).max(2)
            });
            let slims = slims.max(0);
            let slim_w = if shape == "full" {
                px(8.0).max(
                    px(64.0).min((stage_w - open_w - slims as f32 * gap) / (slims.max(1) as f32)),
                )
            } else {
                pill_w
            };
            let row_start = ((stage_w - open_w - slims as f32 * (slim_w + gap)) / 2.0).round();
            let max_first = (count as i32 - 1 - slims).max(0);
            let first = (current as i32 - slims / 2).clamp(0, max_first);
            let index = current as i32 + offset;
            let k = index - first;
            let x = if k < 0 {
                -slim_w
            } else if k > slims {
                stage_w
            } else {
                row_start
                    + k as f32 * (slim_w + gap)
                    + if offset > 0 { open_w - slim_w } else { 0.0 }
            };
            let open = offset == 0;
            let h = if shape == "uniform" {
                if open {
                    hero_h
                } else {
                    (hero_h * 0.62).round()
                }
            } else if shape == "wave" && !open {
                (stage_h * (0.2 + 0.58 * ((-(offset.pow(2) as f32)) / (2.0 * 3.2 * 3.2)).exp()))
                    .round()
            } else {
                stage_h
            };
            let fade = if shape == "full" {
                0.06
            } else if shape == "wave" {
                0.07
            } else {
                0.045
            };
            let n = offset.abs();
            let opacity = if index < first || index > first + slims {
                0.0
            } else if open {
                1.0
            } else {
                (0.92 - fade * (n - 1).max(0) as f32).max(0.4)
            };
            cell(
                x,
                ((stage_h - h) / 2.0).round(),
                if open { open_w } else { slim_w },
                h,
                if open {
                    rad(28.0)
                } else {
                    look.pill(slim_w.min(h))
                },
                opacity,
            )
        }
        _ => {
            // Strip / 3D tiers, centred on the stage with breathing room
            // so perspective-rotated flanking cards never overlap.
            let is_3d = config.style == "3d";
            let sides = config.strip_sides.clamp(2, 3) as i32;
            let gap = if is_3d { px(22.0) } else { px(10.0) };
            let (mid_share, small_share) = config.strip_step_shares();
            let raw_tier_w = |tier: i32| -> f32 {
                match tier {
                    0 => hero_w,
                    1 => (hero_w * mid_share).round(),
                    2 => (hero_w * small_share).round(),
                    _ => ((hero_w * small_share).round() * 0.68).round(),
                }
            };
            let mut raw_total = 0.0;
            for o in -sides..=sides {
                raw_total += raw_tier_w(o.abs()) + gap;
            }
            raw_total -= gap;
            // Scale widths uniformly if the wings + gaps exceed stage_w so
            // cards never pile up on the right edge.
            let fit = if raw_total > stage_w && raw_total > 1.0 {
                let gaps_total = gap * (sides * 2) as f32;
                let cards_total = (raw_total - gaps_total).max(1.0);
                ((stage_w - gaps_total).max(1.0) / cards_total).clamp(0.62, 1.0)
            } else {
                1.0
            };
            let tier_w = |tier: i32| -> f32 { (raw_tier_w(tier) * fit).round() };
            let tier_h = |tier: i32| -> f32 {
                match tier {
                    0 => (hero_h * fit).round(),
                    1 => (tier_w(1) * 0.62).round(),
                    2 => (tier_w(2) * 0.62).round(),
                    _ => (tier_w(3) * 0.62).round(),
                }
            };
            let tier_r = |tier: i32| -> f32 {
                match tier {
                    0 => rad(32.0),
                    1 => rad(20.0),
                    2 => rad(16.0),
                    _ => rad(12.0),
                }
            };
            let tier_o = |tier: i32| -> f32 {
                match tier {
                    0 => 1.0,
                    1 => 0.78,
                    2 => 0.5,
                    _ => 0.36,
                }
            };
            let placed = offset.abs() <= sides;
            let tier = offset.abs().min(sides.max(3));
            let w = tier_w(tier);
            let h = tier_h(tier);
            let mut total = 0.0;
            for o in -sides..=sides {
                total += tier_w(o.abs()) + gap;
            }
            total -= gap;
            let start_x = (stage_w - total) * 0.5;
            let mut x = start_x;
            if !placed {
                // Place exiting cards one step past the outermost wing so
                // they glide smoothly along the flow as they fade out.
                let extra = (offset.abs() - sides) as f32 * (w * 0.65 + gap);
                x = if offset > 0 {
                    start_x + total + extra
                } else {
                    start_x - extra - w * 0.35
                };
            } else {
                for o in -sides..offset {
                    x += tier_w(o.abs()) + gap;
                }
            }
            cell(
                x,
                ((stage_h - h) / 2.0).round(),
                w,
                h,
                tier_r(tier),
                if placed { tier_o(tier) } else { 0.0 },
            )
        }
    }
}

/// Settled picker cards for every item, in panel space. Slot styles place
/// cards by their offset from `current_override` (defaults to the picker's
/// selected item); tiles lay out the grid at `scroll_x`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn wallpaper_picker_slots(
    picker: &WallpaperPickerModel,
    area: Rect,
    metrics: WallpaperPickerMetrics,
    current_override: Option<usize>,
    scroll_x: f32,
    look: &LookConfig,
) -> Vec<WallpaperSlot> {
    let scale = LauncherRowMetrics::from_look(look).scale;
    let px = |value: f32| look.dp(value * scale);
    let config = &picker.config;
    let count = picker.items.len();
    if count == 0 || area.w <= 0.0 || area.h <= 0.0 {
        return Vec::new();
    }
    let current = current_override.unwrap_or(picker.current).min(count - 1);
    let mut slots = Vec::with_capacity(count);
    if config.is_tiles() {
        let rows = config.tiles_rows_clamped() as usize;
        let cols = (count + rows - 1) / rows;
        let content_w = cols as f32 * metrics.cell_w;
        let start_x = if content_w < area.w {
            (area.w - content_w) / 2.0
        } else {
            -scroll_x
        };
        let inset = px(5.0);
        for (index, item) in picker.items.iter().enumerate() {
            let col = (index / rows) as f32;
            let row = (index % rows) as f32;
            let rect = Rect {
                x: area.x + start_x + col * metrics.cell_w + inset,
                y: area.y + row * metrics.tile + inset,
                w: (metrics.cell_w - inset * 2.0).max(1.0),
                h: (metrics.tile - inset * 2.0).max(1.0),
            };
            if rect.right() <= area.x || rect.x >= area.right() {
                continue;
            }
            // Cut peeking columns cleanly at the inset viewport edge
            // (the scene clip is the panel, so slots themselves clip).
            let rect = Rect {
                x: rect.x.max(area.x),
                y: rect.y,
                w: rect.right().min(area.right()) - rect.x.max(area.x),
                h: rect.h,
            };
            slots.push(WallpaperSlot {
                result_index: item.result_index,
                item_index: index,
                rect,
                radius: look.rad(16.0 * scale),
                opacity: 1.0,
            });
        }
        return slots;
    }
    if config.scroll_axis == "vertical" && !config.is_tiles() {
        let gap = px(16.0);
        // Larger, cinematic hero card with peeking top/bottom wings (fewer
        // visible at once so every card reads crisply).
        let tile_h = ((area.h - gap) / 1.75).clamp(px(140.0), px(252.0));
        let tile_w = (tile_h * (16.0 / 9.0)).min((area.w - px(80.0)).max(px(160.0)));
        let step = tile_h + gap;
        let center_y = area.cy();
        for (index, item) in picker.items.iter().enumerate() {
            let offset = (index as f32) - (current as f32);
            let abs = offset.abs();
            let scale_f = if abs < 0.01 {
                1.0
            } else {
                (1.0 - abs * 0.14).clamp(0.72, 0.94)
            };
            let w = tile_w * scale_f;
            let h = tile_h * scale_f;
            let cy = center_y + offset * step;
            let rect = Rect {
                x: area.cx() - w * 0.5,
                y: cy - h * 0.5,
                w,
                h,
            };
            if abs > 2.6 {
                continue;
            }
            let off_edge = rect.bottom() <= area.y || rect.y >= area.bottom();
            let opacity = if off_edge {
                0.0
            } else {
                (1.0 - (abs - 1.0).max(0.0) * 0.45).clamp(0.0, 1.0)
            };
            slots.push(WallpaperSlot {
                result_index: item.result_index,
                item_index: index,
                rect,
                radius: look.rad(16.0 * scale),
                opacity,
            });
        }
        return slots;
    }
    for (index, item) in picker.items.iter().enumerate() {
        let offset = index as i32 - current as i32;
        let (rel, radius, opacity) = wallpaper_slot_for_offset(
            config,
            offset,
            current,
            count,
            area.w,
            area.h,
            metrics.hero_w,
            metrics.hero_h,
            look,
            scale,
        );
        slots.push(WallpaperSlot {
            result_index: item.result_index,
            item_index: index,
            rect: Rect {
                x: area.x + rel.x,
                y: area.y + rel.y,
                w: rel.w,
                h: rel.h,
            },
            radius,
            opacity,
        });
    }
    slots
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
#[allow(clippy::too_many_arguments)]
pub fn launcher_layout_selected_look(
    width: f32,
    height: f32,
    row_entries: &[LauncherRow],
    look: &LookConfig,
    mode: LauncherMode,
    query_empty: bool,
    selected_entry: Option<usize>,
    current_offset: f32,
    count_reserve: f32,
    picker: Option<&WallpaperPickerModel>,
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
    let picker_metrics = picker
        .filter(|p| mode == LauncherMode::Wallpapers && !p.items.is_empty())
        .map(|p| wallpaper_picker_metrics(&p.config, p.items.len(), width, height, look));
    let viewport_h = match picker_metrics {
        Some(m) => m.viewport_h.min(available_h.max(1.0)),
        None => viewport_h,
    };
    let base_w = match look.launcher.width.as_str() {
        "compact" => 460.0,
        "wide" => 680.0,
        _ => LAUNCHER_MAX_W,
    };
    let panel_w = match picker_metrics {
        Some(m) => m.panel_w,
        None => px(base_w).min((width - px(48.0)).max(280.0)).min(width),
    };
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
    let (mode_tabs, mode_tab_scale, mode_tab_gap) = if mode_visible {
        let right_limit = mode_bar.right() - count_reserve.max(0.0);
        launcher_mode_tabs(home, mode, right_limit, look, &metrics)
    } else {
        (Vec::new(), 1.0, 0.0)
    };
    let after_head = mode_bar.bottom() + mode_gap;
    let search_top = look.launcher.search_position == "top";
    let search = Rect {
        x: content_x,
        y: after_head
            + if search_top {
                0.
            } else {
                viewport_h + content_gap
            },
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
    let list_top = if search_top {
        search.bottom() + content_gap
    } else {
        after_head
    };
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
    let has_scrollbar = picker_metrics.is_none() && scroll.scrollbar.is_some();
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
    let scrollbar = if picker_metrics.is_some() {
        None
    } else {
        scroll.scrollbar.map(|bars| {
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
        })
    };
    // Immersive picker: settled cards replace row rects (hit testing and
    // hover share the Entry path), and the list scrollbar goes away.
    let (picker_slots, picker_area, picker_scroll_x) = match (picker, picker_metrics) {
        (Some(picker_model), Some(pm)) => {
            let area = if picker_model.config.is_tiles() {
                let rows = picker_model.config.tiles_rows_clamped() as f32;
                // Lucid's grid view sits inside the panel with margins, so
                // scrolling peeks never touch the panel edge.
                Rect {
                    x: content_x + px(12.0),
                    y: list_top + px(6.0),
                    w: (content_w - px(24.0)).max(1.0),
                    h: (rows * pm.tile).max(1.0),
                }
            } else if picker_model.config.scroll_axis == "vertical" {
                Rect {
                    x: content_x,
                    y: list_top,
                    w: content_w,
                    h: (panel.bottom() - pad - list_top - px(48.0)).max(pm.hero_h + px(24.0)),
                }
            } else {
                Rect {
                    x: content_x,
                    y: list_top,
                    w: content_w,
                    h: (pm.hero_h + px(24.0)).max(1.0),
                }
            };
            let scroll_x = if picker_model.config.is_tiles() {
                wallpaper_tiles_scroll(picker_model, area.w, pm.cell_w)
            } else {
                0.0
            };
            let slots = wallpaper_picker_slots(picker_model, area, pm, None, scroll_x, look);
            (slots, area, scroll_x)
        }
        _ => (Vec::new(), Rect::default(), 0.0),
    };
    let row_rects = if picker_metrics.is_some() {
        picker_slots
            .iter()
            .filter(|slot| slot.opacity > 0.01 && slot.rect.w > 1.0 && slot.rect.h > 1.0)
            .map(|slot| (slot.result_index, slot.rect))
            .collect()
    } else {
        row_rects
    };
    let clipboard_clear =
        if mode == LauncherMode::Clipboard && !row_entries.is_empty() && mode_bar.h > 0.0 {
            let btn_h = (mode_bar.h - px(6.0)).clamp(px(28.0), px(34.0));
            let btn_w = px(92.0);
            Some(Rect {
                x: mode_bar.right() - btn_w - px(2.0),
                y: mode_bar.cy() - btn_h * 0.5,
                w: btn_w,
                h: btn_h,
            })
        } else {
            None
        };
    let shown = row_rects.len();
    LauncherLayout {
        panel,
        mode_bar,
        home,
        mode_tabs,
        search,
        back,
        clear,
        clipboard_clear,
        power_chips,
        header,
        row_rects,
        footer,
        row_capacity: if shown < row_entries.len() {
            shown
        } else {
            row_capacity
        },
        row_h,
        scroll_offset: scroll.offset,
        max_scroll: scroll.max_offset,
        content_height: scroll.content_height,
        viewport_height: viewport_h,
        visible_start: first_visible,
        visible_end: last_visible,
        scrollbar,
        picker_slots,
        picker_area,
        picker_scroll_x,
        mode_tab_scale,
        mode_tab_gap,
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
    let metrics = LauncherRowMetrics::from_look(look);
    // No count text is known on this path; reserve only the trailing inset.
    let count_reserve = launcher_mode_bar_count_reserve(0, mode, query_empty, look, &metrics);
    launcher_layout_selected_look(
        width,
        height,
        row_entries,
        look,
        mode,
        query_empty,
        None,
        0.0,
        count_reserve,
        None,
    )
}

/// Settled layout for a model, with the count readout's reservation applied
/// to the tab row. Painting and hit testing both go through here so the
/// rects a tab is drawn in are the rects it is clicked in.
pub fn launcher_layout_for_model(model: &LauncherModel, look: &LookConfig) -> LauncherLayout {
    let metrics = LauncherRowMetrics::from_look(look);
    // The picker mode shows no count readout (Lucid `countLabel`).
    let total = if model.wallpaper_picker.is_some() {
        0
    } else {
        model.total_matches
    };
    let count_reserve =
        launcher_mode_bar_count_reserve(total, model.mode, model.query.is_empty(), look, &metrics);
    launcher_layout_selected_look(
        model.width,
        model.height,
        &model.rows,
        look,
        model.mode,
        model.query.is_empty(),
        model.selected_entry,
        0.0,
        count_reserve,
        model.wallpaper_picker.as_ref(),
    )
}

/// Screen-space text origin, available text width and font size of the
/// launcher query field. Shared by painting and pointer hit/caret placement
/// so click selection, drag and the painted caret use one geometry.
pub fn launcher_search_text_metrics(layout: &LauncherLayout, look: &LookConfig) -> (f32, f32, f32) {
    let metrics = LauncherRowMetrics::from_look(look);
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let text_x = layout.search.x + px(50.0);
    let trailing_w = if let Some((_, first_chip)) = layout.power_chips.first() {
        (layout.search.right() - first_chip.x + px(4.0)).max(0.0)
    } else if layout.clear.is_some() {
        px(48.0)
    } else {
        0.0
    };
    let text_w = (layout.search.right() - text_x - px(18.0) - trailing_w).max(20.0);
    let query_size = (16.0 * scale * look.type_scale).round().max(1.0);
    (text_x, text_w, query_size)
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
    if let Some(cb_clear) = layout.clipboard_clear {
        if cb_clear.contains(x, y) {
            return LauncherHit::ClipboardClear;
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
            if selectable {
                if model.mode == LauncherMode::Clipboard {
                    let metrics = LauncherRowMetrics::from_look(look);
                    let px = |value: f32| look.dp(value * metrics.scale);
                    let rm_size = px(32.0);
                    let rm = Rect {
                        x: rect.right() - px(12.0) - rm_size,
                        y: rect.cy() - rm_size * 0.5,
                        w: rm_size,
                        h: rm_size,
                    };
                    if rm.contains(x, y) {
                        return LauncherHit::EntryRemove(*result_index);
                    }
                }
                return LauncherHit::Entry(*result_index);
            } else {
                return LauncherHit::Panel;
            }
        }
    }
    if layout.panel.contains(x, y) {
        LauncherHit::Panel
    } else {
        LauncherHit::Outside
    }
}

/// Hit test against the tabs as currently drawn: expansion springs and the
/// staggered entrance scale move the pills, so a point is tested against
/// the animated (and entrance-scaled) rects first. Non-tab targets keep
/// their settled rects; a point inside a settled tab rect but outside its
/// animated rect is panel, not that tab. With a settled snapshot this
/// agrees exactly with [`launcher_hit_look`].
pub fn launcher_hit_animated_look(
    model: &LauncherModel,
    x: f32,
    y: f32,
    look: &LookConfig,
    anim: &LauncherAnim,
) -> LauncherHit {
    let layout = launcher_layout_for_model(model, look);
    let metrics = LauncherRowMetrics::from_look(look);
    let animated =
        launcher_animated_mode_tabs(&layout, look, &metrics, model.mode, &anim.tab_expansions);
    for (mode, rect) in &animated {
        let rect = match anim.tab_entrance(*mode) {
            Some((entrance_scale, _))
                if entrance_scale > 0.0 && (entrance_scale - 1.0).abs() > 1e-4 =>
            {
                let w = rect.w * entrance_scale;
                let h = rect.h * entrance_scale;
                Rect {
                    x: rect.cx() - w * 0.5,
                    y: rect.cy() - h * 0.5,
                    w,
                    h,
                }
            }
            _ => *rect,
        };
        if rect.contains(x, y) {
            return LauncherHit::Mode(*mode);
        }
    }
    match launcher_hit_look(model, x, y, look) {
        LauncherHit::Mode(_) => LauncherHit::Panel,
        hit => hit,
    }
}
