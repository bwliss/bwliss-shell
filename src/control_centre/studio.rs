// SPDX-License-Identifier: MPL-2.0
//! PanelStudio: control-centre block grid, tile configuration and persistence.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ControlCentreBlockKind, GaugeRole, LookConfig, PanelStudioLayout, Rect, SliderRole};

const MAX_CONFIG_BYTES: usize = 256 * 1024;
const GRID_COLS: u16 = 16;
static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn default_lie() -> bool {
    true
}

fn default_blocks() -> Vec<ControlCentreBlockKind> {
    vec![
        ControlCentreBlockKind::Sliders,
        ControlCentreBlockKind::BigTiles,
        ControlCentreBlockKind::Tiles,
        ControlCentreBlockKind::Media,
        ControlCentreBlockKind::Gauges,
    ]
}

fn default_sliders() -> Vec<SliderRole> {
    vec![SliderRole::Brightness, SliderRole::Volume]
}

fn default_gauges() -> Vec<GaugeRole> {
    GaugeRole::ALL.to_vec()
}

fn tile_config(key: &str, label: &str, icon: &str, big: bool) -> PanelTileConfig {
    PanelTileConfig {
        key: key.to_owned(),
        label: label.to_owned(),
        icon: icon.to_owned(),
        big,
        custom: false,
        on_command: String::new(),
        off_command: String::new(),
        status_command: String::new(),
    }
}

/// Lucid's fresh defaults (`Prefs.qml`): Wi-Fi/Bluetooth big, then the
/// twelve small tiles in `systemTiles` order.
fn default_tiles() -> Vec<PanelTileConfig> {
    vec![
        tile_config("wifi", "Wi-Fi", "wifi", true),
        tile_config("bluetooth", "Bluetooth", "bluetooth", true),
        tile_config("dnd", "Silence", "do_not_disturb_on", false),
        tile_config("awake", "Awake", "coffee", false),
        tile_config("dark", "Dark", "dark_mode", false),
        tile_config("airplane", "Airplane", "flight", false),
        tile_config("location", "Location", "location_on", false),
        tile_config("mic", "Mic", "mic", false),
        tile_config("capture", "Capture", "screenshot_region", false),
        tile_config("record", "Record", "screen_record", false),
        tile_config("picker", "Picker", "colorize", false),
        tile_config("keyboard", "Keyboard", "keyboard", false),
        tile_config("timer", "Timer", "timer", false),
        tile_config("session", "Session", "power_settings_new", false),
    ]
}

/// The pre-parity built-in column (Wi-Fi/Bluetooth big; DND/Mic/Sound
/// small). Configs saved by that layout keep its exact legacy painting.
fn is_legacy_tiles(tiles: &[PanelTileConfig]) -> bool {
    let keys: Vec<(&str, bool)> = tiles.iter().map(|t| (t.key.as_str(), t.big)).collect();
    keys == [
        ("wifi", true),
        ("bluetooth", true),
        ("dnd", false),
        ("mic", false),
        ("sound", false),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelGridSpot {
    #[serde(default)]
    pub x: u16,
    #[serde(default)]
    pub y: u16,
    #[serde(default = "default_w")]
    pub w: u16,
    #[serde(default = "default_h")]
    pub h: u16,
    #[serde(default = "default_lie")]
    pub lie: bool,
}

fn default_w() -> u16 {
    6
}

fn default_h() -> u16 {
    1
}

impl Default for PanelGridSpot {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 6,
            h: 1,
            lie: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridSpotEntry {
    pub block: ControlCentreBlockKind,
    #[serde(flatten)]
    pub spot: PanelGridSpot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelTileConfig {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub big: bool,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub on_command: String,
    #[serde(default)]
    pub off_command: String,
    #[serde(default)]
    pub status_command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelConfig {
    #[serde(default = "default_blocks")]
    pub blocks: Vec<ControlCentreBlockKind>,
    #[serde(default)]
    pub grid: Vec<GridSpotEntry>,
    #[serde(default = "default_sliders")]
    pub sliders: Vec<SliderRole>,
    #[serde(default = "default_gauges")]
    pub gauges: Vec<GaugeRole>,
    #[serde(default = "default_tiles")]
    pub tiles: Vec<PanelTileConfig>,
    #[serde(default)]
    pub block_styles: BTreeMap<String, String>,
    #[serde(default)]
    pub cards: bool,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            blocks: default_blocks(),
            grid: Vec::new(),
            sliders: default_sliders(),
            gauges: default_gauges(),
            tiles: default_tiles(),
            block_styles: BTreeMap::new(),
            cards: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPreset {
    Column,
    Pair,
    Wide,
}

impl PanelPreset {
    pub const ALL: [Self; 3] = [Self::Column, Self::Pair, Self::Wide];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Column => "Column",
            Self::Pair => "Two columns",
            Self::Wide => "Wide",
        }
    }
}

/// Active shelf tab inside PanelStudio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StudioTab {
    #[default]
    Blocks,
    Tiles,
    Sliders,
    Gauges,
}

/// Editable text field inside the PanelStudio custom tile editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CustomTileField {
    #[default]
    Label,
    Icon,
    OnCommand,
    OffCommand,
    StatusCommand,
}

impl CustomTileField {
    pub const ALL: [Self; 5] = [
        Self::Label,
        Self::Icon,
        Self::OnCommand,
        Self::OffCommand,
        Self::StatusCommand,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Label => "Label",
            Self::Icon => "Material icon",
            Self::OnCommand => "On command",
            Self::OffCommand => "Off command",
            Self::StatusCommand => "Status command",
        }
    }

    pub const fn placeholder(self) -> &'static str {
        match self {
            Self::Label => "My tile",
            Self::Icon => "star",
            Self::OnCommand => "e.g. notify-send on",
            Self::OffCommand => "e.g. notify-send off",
            Self::StatusCommand => "exit 0 = active",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Label => Self::Icon,
            Self::Icon => Self::OnCommand,
            Self::OnCommand => Self::OffCommand,
            Self::OffCommand => Self::StatusCommand,
            Self::StatusCommand => Self::Label,
        }
    }
}

/// Live editing state for a custom tile in PanelStudio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomTileEditorState {
    pub tile_index: usize,
    pub field: CustomTileField,
    pub cursor: usize,
    pub anchor: usize,
    pub history: glint::text_input::TextEditHistory,
}

impl CustomTileEditorState {
    pub fn new(tile_index: usize, initial_len: usize) -> Self {
        Self {
            tile_index,
            field: CustomTileField::Label,
            cursor: initial_len,
            anchor: initial_len,
            history: glint::text_input::TextEditHistory::default(),
        }
    }
}

/// Curated Material icon chips offered inside the custom tile editor.
pub const STUDIO_QUICK_ICONS: &[&str] = &[
    "star",
    "bolt",
    "terminal",
    "palette",
    "nightlight",
    "coffee",
    "headphones",
    "rocket_launch",
    "favorite",
    "vpn_key",
    "translate",
    "tune",
];

pub(super) fn block_styles(
    kind: ControlCentreBlockKind,
    standing: bool,
) -> &'static [(&'static str, &'static str)] {
    use ControlCentreBlockKind::*;
    match kind {
        Sliders if !standing => &[("", "Normal"), ("thin", "Thin"), ("bold", "Bold")],
        Tiles => &[
            ("", "Round"),
            ("square", "Square"),
            ("shapes", "Shapes"),
            ("icons", "Icons"),
        ],
        BigTiles => &[("", "Normal"), ("compact", "Compact"), ("shapes", "Shapes")],
        Gauges => &[("", "Rings"), ("compact", "Compact"), ("tiles", "Spaced")],
        Power => &[("", "Full"), ("list", "Compact"), ("icons", "Icons")],
        _ => &[],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudioAction {
    SelectBlock(usize),
    MoveBlockUp(usize),
    MoveBlockDown(usize),
    RemoveBlock(usize),
    AddBlock(ControlCentreBlockKind),
    ToggleBlock(ControlCentreBlockKind),
    NudgeBlock {
        index: usize,
        dx: i8,
        dy: i8,
    },
    ResizeBlock {
        index: usize,
        dw: i8,
        dh: i8,
    },
    PlaceBlock {
        index: usize,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
    },
    ToggleLie(usize),
    ToggleSlider(SliderRole),
    ToggleGauge(GaugeRole),
    ToggleCards,
    SetBlockStyle {
        index: usize,
        style: String,
    },
    ToggleLibrary,
    CloseTools,
    Undo,
    Redo,
    SetTab(StudioTab),
    OpenProperties(usize),
    MoveTileUp(usize),
    MoveTileDown(usize),
    ToggleTileBig(usize),
    RemoveTile(usize),
    RestoreTile(usize),
    AddCustomTile,
    EditCustomTile(usize),
    CloseCustomTileEditor,
    FocusCustomTileField(CustomTileField),
    PickCustomTileIcon(&'static str),
    ScrollTiles(i8),
    ToggleHeaderButton(super::QuickAction),
    ResetLayout,
    Preset(PanelPreset),
}

/// The panel stays in place until the pointer releases the block.
#[derive(Clone, Debug)]
pub struct StudioDrag {
    pub index: usize,
    pub activated: bool,
    pub resizing: bool,
    origin: (f32, f32),
    pointer: (f32, f32),
    source: Rect,
    drop: Option<StudioDrop>,
}

#[derive(Clone, Debug)]
enum StudioDrop {
    Move {
        order: Vec<ControlCentreBlockKind>,
        col: u16,
    },
    Resize(PanelGridSpot),
}

pub(super) fn studio_resize_grip(cell: Rect, look: &LookConfig) -> Rect {
    let radius = look.dp(11.0).min(cell.w * 0.18).min(cell.h * 0.25);
    super::views::rect(
        cell.right() - radius * 1.65,
        cell.bottom() - radius * 1.65,
        radius * 2.0,
        radius * 2.0,
    )
}

/// Floating circular remove (`×`) badge sitting at a widget's top-left corner in edit mode.
pub(super) fn studio_remove_badge_sz(cell: Rect, sz: f32) -> Rect {
    super::views::rect(cell.x - sz * 0.36, cell.y - sz * 0.36, sz, sz)
}

pub(super) fn studio_remove_badge(cell: Rect, look: &LookConfig) -> Rect {
    studio_remove_badge_sz(cell, look.dp(22.0).clamp(18.0, 26.0))
}

/// Floating circular customize (`edit`) badge sitting at a widget's top-right corner in edit mode.
pub(super) fn studio_edit_badge_sz(cell: Rect, sz: f32) -> Rect {
    super::views::rect(cell.right() - sz * 0.64, cell.y - sz * 0.36, sz, sz)
}

pub(super) fn studio_edit_badge(cell: Rect, look: &LookConfig) -> Rect {
    studio_edit_badge_sz(cell, look.dp(22.0).clamp(18.0, 26.0))
}

impl StudioDrag {
    pub(super) fn floating_rect(&self) -> Rect {
        Rect {
            x: self.source.x + self.pointer.0 - self.origin.0,
            y: self.source.y + self.pointer.1 - self.origin.1,
            ..self.source
        }
    }

    pub(super) fn resize_target_spot(&self) -> Option<PanelGridSpot> {
        match self.drop.as_ref()? {
            StudioDrop::Resize(spot) => Some(*spot),
            StudioDrop::Move { .. } => None,
        }
    }

    pub(super) fn has_drop(&self) -> bool {
        self.drop.is_some()
    }

    pub(super) fn draft_panel(&self, original: &PanelConfig) -> Option<PanelConfig> {
        let drop = self.drop.as_ref()?;
        let mut panel = original.clone();
        let kind = original.blocks[self.index];
        match drop {
            StudioDrop::Move { order, col } => {
                if !panel.grid.is_empty() {
                    for (row, &block) in order.iter().enumerate() {
                        let mut spot = panel.spot(block);
                        spot.y = row as u16;
                        if block == kind {
                            spot.x = *col;
                        }
                        panel.set_spot(block, spot);
                    }
                }
                panel.blocks.clone_from(order);
            }
            StudioDrop::Resize(spot) => {
                panel.place_block_with_reflow(self.index, spot.x, spot.y, spot.w, spot.h);
            }
        }
        (panel != *original).then_some(panel)
    }

    fn resize_drop(
        &self,
        panel: &super::PanelConfig,
        cell: Rect,
        look: &LookConfig,
    ) -> Option<StudioDrop> {
        let kind = panel.blocks[self.index];
        let spot = panel.spot(kind);
        let gap = look.dp(12.0).max(6.0);
        let pitch_x = look.dp(52.0).max(36.0) + gap;
        let pitch_y = look.dp(20.0).max(12.0) + gap;
        let width_delta = (self.pointer.0 - self.origin.0 - (cell.x - self.source.x)) / pitch_x;
        let height_delta = (self.pointer.1 - self.origin.1 - (cell.y - self.source.y)) / pitch_y;
        let visible_rows = ((cell.h + gap) / pitch_y).ceil().clamp(1.0, 12.0) as u16;
        let height_delta = height_delta.round() as i16;
        let h = if height_delta == 0 {
            spot.h
        } else {
            visible_rows.saturating_add_signed(height_delta)
        };
        let target = PanelConfig::clamp_spot(
            kind,
            PanelGridSpot {
                w: spot.w.saturating_add_signed(width_delta.round() as i16),
                h,
                ..spot
            },
        );
        (spot != target).then_some(StudioDrop::Resize(target))
    }

    fn move_drop(
        &self,
        panel: &PanelConfig,
        studio: &PanelStudioLayout,
        look: &LookConfig,
    ) -> Option<StudioDrop> {
        let (x, y) = self.pointer;
        // Allow the grabbed block to cross the drawer without treating it as a drop.
        let preview = studio.preview.panel;
        let margin = look.dp(8.0);
        if x < preview.x - margin
            || x > preview.right() + margin
            || y < preview.y - margin
            || y > preview.bottom() + margin
        {
            return None;
        }

        let kind = panel.blocks[self.index];
        let spot = panel.spot(kind);
        let floating = self.floating_rect();
        let mut col = spot.x;
        let grid = studio
            .preview
            .custom
            .as_ref()
            .and_then(|layout| layout.grid.as_ref());
        if let Some(grid) = grid {
            let closest = ((floating.x - grid.x) / grid.pitch).round().max(0.0) as usize;
            col = grid.cols[closest.min(grid.cols.len() - 1)].min(GRID_COLS.saturating_sub(spot.w));
        }

        if col == spot.x
            && studio
                .grid_cells
                .iter()
                .any(|(index, cell)| *index == self.index && cell.contains(x, y))
        {
            return None;
        }
        let original_order = panel.column_order();
        let mut order = original_order.clone();
        order.retain(|block| *block != kind);
        let mut before: Option<(ControlCentreBlockKind, Rect)> = None;
        let mut after: Option<(ControlCentreBlockKind, Rect)> = None;
        for &(index, r) in &studio.grid_cells {
            if index == self.index {
                continue;
            }
            let other = panel.blocks[index];
            let slot = panel.spot(other);
            if grid.is_some() && (slot.x >= col + spot.w || slot.x + slot.w <= col) {
                continue;
            }
            // Blocks in different columns can have different screen positions
            // even when they share a saved row. Use their visible midpoints.
            if y < r.cy() {
                if before.is_none_or(|(_, next)| r.cy() < next.cy()) {
                    before = Some((other, r));
                }
            } else if after.is_none_or(|(_, previous)| r.cy() > previous.cy()) {
                after = Some((other, r));
            }
        }
        let insertion = if let Some((other, _)) = before {
            order.iter().position(|b| *b == other)?
        } else if let Some((other, _)) = after {
            order.iter().position(|b| *b == other)? + 1
        } else {
            original_order.iter().position(|b| *b == kind)?
        };
        order.insert(insertion, kind);
        (order != original_order || col != spot.x).then_some(StudioDrop::Move { order, col })
    }
}

impl super::ControlCentreModel {
    pub fn select_studio_block(&mut self, index: usize) {
        let Some(kind) = self.panel.blocks.get(index) else {
            return;
        };
        self.studio_selected = Some(index);
        self.studio_tile_editor = None;
        self.studio_selected_tile = None;
        self.studio_tab = match kind {
            ControlCentreBlockKind::Sliders => StudioTab::Sliders,
            ControlCentreBlockKind::Tiles | ControlCentreBlockKind::BigTiles => StudioTab::Tiles,
            ControlCentreBlockKind::Gauges => StudioTab::Gauges,
            _ => StudioTab::Blocks,
        };
        if self.studio_tab == StudioTab::Tiles {
            // Custom tiles are pinned at index 0, so always start scrolled to the top.
            self.studio_tile_scroll = 0;
            self.studio_tile_scroll_target = 0.0;
            self.studio_tile_scroll_px = 0.0;
        }
    }

    pub fn close_studio_tools(&mut self) {
        self.studio_properties = None;
        self.studio_library = false;
        self.studio_selected_tile = None;
        self.studio_tile_editor = None;
        self.studio_scrollbar_hover = false;
        self.studio_scrollbar_press = false;
        self.focus = None;
        self.hover_target = None;
        self.pressed_target = None;
    }

    pub fn open_studio_properties(
        &mut self,
        studio: &PanelStudioLayout,
        index: usize,
        x: f32,
        y: f32,
    ) {
        let Some(kind) = self.panel.blocks.get(index).copied() else {
            return;
        };
        self.close_studio_tools();
        self.select_studio_block(index);
        self.studio_properties = Some(kind);
        let tile = studio
            .preview
            .custom
            .as_ref()
            .and_then(|page| page.blocks.iter().find(|block| block.kind == kind))
            .and_then(|block| {
                block
                    .big_tiles
                    .iter()
                    .find(|(_, tile)| tile.rect.contains(x, y))
                    .map(|(tile, _)| tile.tile_index)
                    .or_else(|| {
                        block
                            .small_tiles
                            .iter()
                            .find(|(_, tile)| tile.cell.contains(x, y))
                            .map(|(tile, _)| tile.tile_index)
                    })
            });
        if let Some(tile) = tile {
            let prefer_big = match kind {
                ControlCentreBlockKind::BigTiles => Some(true),
                ControlCentreBlockKind::Tiles => Some(false),
                _ => None,
            };
            let mut order: Vec<usize> = (0..self.panel.tiles.len()).collect();
            order.sort_by_key(|&i| {
                let t = &self.panel.tiles[i];
                let size_mismatch = prefer_big.is_some_and(|want| t.big != want);
                (!t.custom, size_mismatch)
            });
            let pos = order.iter().position(|&i| i == tile).unwrap_or(0);
            self.studio_tile_scroll = pos.min(self.panel.tiles.len().saturating_sub(6));
            let pitch = 37.0_f32;
            self.studio_tile_scroll_target = (pos.saturating_sub(2) as f32) * pitch;
            self.studio_tile_scroll_px = self.studio_tile_scroll_target;
            self.studio_selected_tile = Some(tile);
            if self.panel.tiles[tile].custom {
                self.studio_tile_editor = Some(CustomTileEditorState::new(
                    tile,
                    self.panel.tiles[tile].label.len(),
                ));
            }
        }
    }

    pub fn start_studio_drag(
        &mut self,
        studio: &super::PanelStudioLayout,
        index: usize,
        x: f32,
        y: f32,
        look: &super::LookConfig,
    ) {
        let Some(&(_, r)) = studio.grid_cells.iter().find(|(i, _)| *i == index) else {
            return;
        };
        self.studio_drag = Some(StudioDrag {
            index,
            activated: false,
            resizing: studio_resize_grip(r, look).contains(x, y),
            origin: (x, y),
            pointer: (x, y),
            source: r,
            drop: None,
        });
    }

    pub fn update_studio_drag(
        &mut self,
        studio: &PanelStudioLayout,
        x: f32,
        y: f32,
        look: &LookConfig,
    ) {
        let Some(drag) = self.studio_drag.as_mut() else {
            return;
        };
        let (dx, dy) = (x - drag.origin.0, y - drag.origin.1);
        if !drag.activated && dx.hypot(dy) < look.dp(5.0).max(4.0) {
            return;
        }
        drag.activated = true;
        drag.pointer = (x, y);
        drag.drop = if drag.resizing {
            studio
                .grid_cells
                .iter()
                .find(|(i, _)| *i == drag.index)
                .and_then(|(_, cell)| drag.resize_drop(&self.panel, *cell, look))
        } else {
            drag.move_drop(&self.panel, studio, look)
        };
    }

    pub fn finish_studio_drag(&mut self, cancel: bool) -> bool {
        let Some(drag) = self.studio_drag.take() else {
            return false;
        };
        if cancel {
            return true;
        }
        if !drag.activated {
            self.select_studio_block(drag.index);
        } else if let Some(panel) = drag.draft_panel(&self.panel) {
            let before = std::mem::replace(&mut self.panel, panel);
            self.studio_selected = self.panel.block_index(before.blocks[drag.index]);
            self.push_studio_undo(before);
            self.save_studio_panel("Saved layout");
        }
        true
    }
}

impl PanelConfig {
    pub fn is_default_layout(&self) -> bool {
        *self == Self::default()
    }

    /// True for the old built-in column: the legacy block order with the
    /// Wi-Fi/Bluetooth big tiles and the DND/Mic/Sound small tiles.
    pub fn is_legacy_layout(&self) -> bool {
        self.blocks == default_blocks()
            && is_legacy_tiles(&self.tiles)
            && self.grid.is_empty()
            && self.sliders == default_sliders()
            && self.gauges == default_gauges()
            && !self.cards
            && self.block_styles.is_empty()
    }

    /// The saved grid spot for a block, when the layout carries one.
    pub fn saved_spot(&self, kind: ControlCentreBlockKind) -> Option<PanelGridSpot> {
        self.grid
            .iter()
            .find(|entry| entry.block == kind)
            .map(|entry| entry.spot)
    }

    /// Lucid `systemGridColumnar`: every configured block sits six across
    /// from the left edge, one row tall at most, sliders lying.
    pub fn grid_is_columnar(&self) -> bool {
        self.blocks.iter().all(|kind| {
            let Some(spot) = self.saved_spot(*kind) else {
                return true;
            };
            spot.x == 0
                && spot.w == 6
                && spot.h <= 1
                && (*kind != ControlCentreBlockKind::Sliders || spot.lie)
        })
    }

    /// Lucid `gridLaid`: a saved grid that is more than the single column.
    pub fn grid_laid_out(&self) -> bool {
        !self.grid.is_empty() && !self.grid_is_columnar()
    }

    /// The columns the shown blocks cover, in order (the rest fold away).
    /// A block with no saved spot is fitted six across by Lucid's placer,
    /// so its columns count too.
    pub fn grid_used_cols(&self) -> Vec<u16> {
        let mut cols: Vec<u16> = Vec::new();
        for kind in &self.blocks {
            let spot = self.saved_spot(*kind).unwrap_or(PanelGridSpot {
                x: 0,
                y: 0,
                w: 6,
                h: 1,
                lie: true,
            });
            for col in spot.x..spot.x.saturating_add(spot.w) {
                if !cols.contains(&col) {
                    cols.push(col);
                }
            }
        }
        cols.sort_unstable();
        cols
    }

    pub fn block_index(&self, kind: ControlCentreBlockKind) -> Option<usize> {
        self.blocks.iter().position(|k| *k == kind)
    }

    pub fn block_visible(&self, kind: ControlCentreBlockKind) -> bool {
        self.blocks.contains(&kind)
    }

    pub fn default_spot_for(&self, kind: ControlCentreBlockKind) -> PanelGridSpot {
        let index = self.block_index(kind).unwrap_or(0) as u16;
        let w = match kind {
            ControlCentreBlockKind::Sliders if !self.sliders.is_empty() => 6,
            ControlCentreBlockKind::Agenda => 6,
            _ => 6,
        };
        PanelGridSpot {
            x: 0,
            y: index,
            w,
            h: 1,
            lie: true,
        }
    }

    pub fn spot(&self, kind: ControlCentreBlockKind) -> PanelGridSpot {
        self.grid
            .iter()
            .find(|entry| entry.block == kind)
            .map(|entry| entry.spot)
            .unwrap_or_else(|| self.default_spot_for(kind))
    }

    pub fn set_spot(&mut self, kind: ControlCentreBlockKind, spot: PanelGridSpot) {
        let spot = Self::clamp_spot(kind, spot);
        if let Some(entry) = self.grid.iter_mut().find(|entry| entry.block == kind) {
            entry.spot = spot;
        } else {
            self.grid.push(GridSpotEntry { block: kind, spot });
        }
    }

    /// Strict `(min_w, max_w, min_h, max_h)` grid bounds so widgets stay legible and stable.
    pub const fn size_limits(kind: ControlCentreBlockKind, lie: bool) -> (u16, u16, u16, u16) {
        use ControlCentreBlockKind::*;
        match kind {
            Sliders if !lie => (2, 6, 2, 8),
            Sliders => (4, 12, 1, 4),
            BigTiles => (3, 12, 1, 4),
            Tiles => (4, 12, 1, 5),
            Media => (4, 10, 1, 4),
            Gauges => (3, 10, 1, 4),
            Power => (3, 10, 1, 2),
            Weather => (3, 10, 1, 4),
            Network => (3, 10, 1, 5),
            Agenda => (4, 10, 1, 5),
        }
    }

    pub fn clamp_spot(kind: ControlCentreBlockKind, spot: PanelGridSpot) -> PanelGridSpot {
        let (min_w, max_w, min_h, max_h) = Self::size_limits(kind, spot.lie);
        let w = if kind == ControlCentreBlockKind::BigTiles {
            ((spot.w.saturating_add(1) / 3) * 3).clamp(min_w, max_w)
        } else {
            spot.w.clamp(min_w, max_w)
        };
        let x = spot.x.min(GRID_COLS.saturating_sub(w));
        let h = spot.h.clamp(min_h, max_h);
        PanelGridSpot {
            x,
            y: spot.y.min(64),
            w,
            h,
            lie: spot.lie,
        }
    }

    pub fn sliders_standing(&self) -> bool {
        !self.spot(ControlCentreBlockKind::Sliders).lie
    }

    pub fn column_order(&self) -> Vec<ControlCentreBlockKind> {
        let mut indexed: Vec<(usize, ControlCentreBlockKind, PanelGridSpot)> = self
            .blocks
            .iter()
            .enumerate()
            .map(|(index, kind)| (index, *kind, self.spot(*kind)))
            .collect();
        indexed.sort_by(|a, b| {
            a.2.y
                .cmp(&b.2.y)
                .then_with(|| a.2.x.cmp(&b.2.x))
                .then_with(|| a.0.cmp(&b.0))
        });
        indexed.into_iter().map(|(_, kind, _)| kind).collect()
    }

    /// Places visible blocks in the 16-column grid, nudging down overlaps.
    pub fn grid_placements(&self) -> Vec<(ControlCentreBlockKind, PanelGridSpot)> {
        let mut placed: Vec<(ControlCentreBlockKind, PanelGridSpot)> = Vec::new();
        let mut sorted: Vec<(usize, ControlCentreBlockKind, PanelGridSpot)> = self
            .blocks
            .iter()
            .enumerate()
            .map(|(index, kind)| (index, *kind, Self::clamp_spot(*kind, self.spot(*kind))))
            .collect();
        sorted.sort_by(|a, b| {
            a.2.y
                .cmp(&b.2.y)
                .then_with(|| a.2.x.cmp(&b.2.x))
                .then_with(|| a.0.cmp(&b.0))
        });
        for (_, kind, mut spot) in sorted {
            let overlap = |a: PanelGridSpot, b: PanelGridSpot| {
                a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
            };
            loop {
                let mut pushed = None;
                for (_, other) in placed.iter() {
                    if overlap(spot, *other) {
                        pushed = Some(other.y + other.h);
                    }
                }
                match pushed {
                    Some(y) => spot.y = y,
                    None => break,
                }
            }
            placed.push((kind, spot));
        }
        placed
    }

    fn exchange_blocks(&mut self, a: usize, b: usize) {
        let (first, second) = (self.blocks[a], self.blocks[b]);
        if !self.grid.is_empty() {
            let (left, right) = (self.spot(first), self.spot(second));
            self.set_spot(
                first,
                PanelGridSpot {
                    lie: left.lie,
                    ..right
                },
            );
            self.set_spot(
                second,
                PanelGridSpot {
                    lie: right.lie,
                    ..left
                },
            );
        }
        self.blocks.swap(a, b);
    }

    pub fn move_block_up(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.blocks.len() {
            return false;
        }
        self.exchange_blocks(index - 1, index);
        true
    }

    pub fn move_block_down(&mut self, index: usize) -> bool {
        if index + 1 >= self.blocks.len() {
            return false;
        }
        self.exchange_blocks(index, index + 1);
        true
    }

    pub fn remove_block(&mut self, index: usize) -> bool {
        if index >= self.blocks.len() {
            return false;
        }
        self.blocks.remove(index);
        true
    }

    pub fn add_block(&mut self, kind: ControlCentreBlockKind) -> bool {
        if self.blocks.contains(&kind) {
            return false;
        }
        self.blocks.push(kind);
        true
    }

    pub fn tile_index(&self, key: &str) -> Option<usize> {
        self.tiles.iter().position(|t| t.key == key)
    }

    pub fn missing_tiles(&self) -> impl Iterator<Item = (usize, PanelTileConfig)> + '_ {
        default_tiles()
            .into_iter()
            .enumerate()
            .filter(|(_, t)| self.tile_index(&t.key).is_none())
    }

    fn ensure_tile_block(&mut self, big: bool) {
        self.add_block(if big {
            ControlCentreBlockKind::BigTiles
        } else {
            ControlCentreBlockKind::Tiles
        });
    }

    pub fn move_tile_up(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.tiles.len() {
            return false;
        }
        self.tiles.swap(index - 1, index);
        true
    }

    pub fn move_tile_down(&mut self, index: usize) -> bool {
        if index + 1 >= self.tiles.len() {
            return false;
        }
        self.tiles.swap(index, index + 1);
        true
    }

    pub fn toggle_tile_big(&mut self, index: usize) -> bool {
        let Some(tile) = self.tiles.get_mut(index) else {
            return false;
        };
        tile.big = !tile.big;
        let big = tile.big;
        self.ensure_tile_block(big);
        true
    }

    pub fn remove_tile(&mut self, index: usize) -> bool {
        if index >= self.tiles.len() {
            return false;
        }
        self.tiles.remove(index);
        true
    }

    pub fn next_custom_tile_key(&self) -> String {
        let mut max = 0u32;
        for tile in &self.tiles {
            if let Some(rest) = tile.key.strip_prefix("own") {
                if let Ok(id) = rest.parse::<u32>() {
                    max = max.max(id);
                }
            }
        }
        format!("own{}", max + 1)
    }

    /// Adds a custom small tile and returns its key.
    pub fn add_custom_tile(&mut self) -> String {
        self.ensure_tile_block(false);
        let key = self.next_custom_tile_key();
        self.tiles.push(PanelTileConfig {
            key: key.clone(),
            label: "My tile".to_owned(),
            icon: "star".to_owned(),
            big: false,
            custom: true,
            on_command: String::new(),
            off_command: String::new(),
            status_command: String::new(),
        });
        key
    }

    pub fn set_custom_tile(
        &mut self,
        index: usize,
        label: impl Into<String>,
        icon: impl Into<String>,
        on_command: impl Into<String>,
        off_command: impl Into<String>,
        status_command: impl Into<String>,
    ) -> bool {
        let Some(tile) = self.tiles.get_mut(index) else {
            return false;
        };
        if !tile.custom {
            return false;
        }
        let label = label.into();
        let icon = icon.into();
        if !label.trim().is_empty() {
            tile.label = label.trim().chars().take(48).collect();
        }
        if !icon.trim().is_empty() {
            tile.icon = icon.trim().chars().take(48).collect();
        }
        tile.on_command = on_command.into().chars().take(512).collect();
        tile.off_command = off_command.into().chars().take(512).collect();
        tile.status_command = status_command.into().chars().take(512).collect();
        true
    }

    pub fn custom_tile_command(&self, index: usize, on: bool) -> Option<String> {
        let tile = self.tiles.get(index)?;
        if !tile.custom {
            return None;
        }
        let command = if on {
            if tile.on_command.trim().is_empty() {
                tile.off_command.trim()
            } else {
                tile.on_command.trim()
            }
        } else if tile.off_command.trim().is_empty() {
            tile.on_command.trim()
        } else {
            tile.off_command.trim()
        };
        (!command.is_empty()).then(|| command.to_owned())
    }

    pub fn toggle_slider_role(&mut self, role: SliderRole) -> bool {
        if let Some(index) = self.sliders.iter().position(|r| *r == role) {
            self.sliders.remove(index);
            true
        } else {
            self.sliders.push(role);
            self.sliders.sort();
            true
        }
    }

    pub fn toggle_gauge_role(&mut self, role: GaugeRole) -> bool {
        if let Some(index) = self.gauges.iter().position(|r| *r == role) {
            if self.gauges.len() <= 1 {
                return false;
            }
            self.gauges.remove(index);
            true
        } else {
            self.gauges.push(role);
            self.gauges.sort_by_key(|r| {
                GaugeRole::ALL
                    .iter()
                    .position(|candidate| candidate == r)
                    .unwrap_or(usize::MAX)
            });
            true
        }
    }

    pub fn block_style(&self, kind: ControlCentreBlockKind) -> &str {
        self.block_styles
            .get(kind.key())
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn set_block_style(&mut self, kind: ControlCentreBlockKind, style: &str) -> bool {
        let key = kind.key().to_owned();
        let trimmed = style.trim();
        let current = self
            .block_styles
            .get(&key)
            .map(String::as_str)
            .unwrap_or("");
        if current == trimmed {
            return false;
        }
        if trimmed.is_empty() {
            self.block_styles.remove(&key);
        } else {
            self.block_styles.insert(key, trimmed.to_owned());
        }
        true
    }

    pub fn min_grid_width(kind: ControlCentreBlockKind) -> u16 {
        Self::size_limits(kind, true).0
    }

    /// Places or resizes `blocks[index]` onto `(x, y, w, h)` and pushes any
    /// colliding neighbor blocks smoothly downward via `glint::bento::resolve_overlaps`.
    pub fn place_block_with_reflow(
        &mut self,
        index: usize,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
    ) -> bool {
        let Some(target_kind) = self.blocks.get(index).copied() else {
            return false;
        };
        let target_spot = Self::clamp_spot(
            target_kind,
            PanelGridSpot {
                x,
                y,
                w,
                h,
                lie: self.spot(target_kind).lie,
            },
        );
        let mut slots: Vec<glint::bento::BentoSlot> = self
            .blocks
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                let s = if i == index {
                    target_spot
                } else {
                    Self::clamp_spot(kind, self.spot(kind))
                };
                let (min_w, _, min_h, _) = Self::size_limits(kind, s.lie);
                glint::bento::BentoSlot {
                    id: i as u64,
                    col: s.x,
                    row: s.y,
                    w: s.w,
                    h: s.h,
                    min_w,
                    min_h,
                }
            })
            .collect();
        glint::bento::resolve_overlaps(&mut slots, GRID_COLS, Some(index as u64));

        let mut changed = false;
        for (i, slot) in slots.into_iter().enumerate() {
            let kind = self.blocks[i];
            let prev = self.spot(kind);
            let next = PanelGridSpot {
                x: slot.col,
                y: slot.row,
                w: slot.w,
                h: slot.h,
                lie: prev.lie,
            };
            if prev != next || self.saved_spot(kind).is_none() {
                self.set_spot(kind, next);
                changed = true;
            }
        }
        changed
    }

    pub fn apply_preset(&mut self, preset: PanelPreset) {
        self.grid.clear();
        match preset {
            PanelPreset::Column => {}
            PanelPreset::Pair => {
                let spots = [
                    (ControlCentreBlockKind::Sliders, 0, 0, 6, 2, true),
                    (ControlCentreBlockKind::BigTiles, 0, 2, 6, 1, true),
                    (ControlCentreBlockKind::Tiles, 0, 3, 6, 1, true),
                    (ControlCentreBlockKind::Media, 6, 0, 8, 1, true),
                    (ControlCentreBlockKind::Gauges, 6, 1, 8, 2, true),
                ];
                for (kind, x, y, w, h, lie) in spots {
                    if self.block_visible(kind) {
                        self.set_spot(kind, PanelGridSpot { x, y, w, h, lie });
                    }
                }
            }
            PanelPreset::Wide => {
                let slider_w = if self.sliders.is_empty() {
                    3
                } else {
                    self.sliders.len() as u16 * 2
                }
                .clamp(3, 5);
                let spots = [
                    (ControlCentreBlockKind::Sliders, 0, 0, slider_w, 3, false),
                    (ControlCentreBlockKind::BigTiles, slider_w, 0, 6, 1, true),
                    (ControlCentreBlockKind::Tiles, slider_w, 1, 6, 1, true),
                    (ControlCentreBlockKind::Media, slider_w + 6, 0, 5, 1, true),
                    (ControlCentreBlockKind::Gauges, slider_w + 6, 1, 5, 2, true),
                ];
                for (kind, x, y, w, h, lie) in spots {
                    if self.block_visible(kind) {
                        self.set_spot(kind, PanelGridSpot { x, y, w, h, lie });
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Persistence
    // -----------------------------------------------------------------

    pub fn config_dir() -> Option<PathBuf> {
        config_dir_from(
            env::var_os("XDG_CONFIG_HOME").as_deref(),
            env::var_os("HOME").as_deref(),
        )
    }

    pub fn config_path() -> Option<PathBuf> {
        Some(Self::config_dir()?.join("control_centre.json"))
    }

    pub fn bwliss_prefs_path() -> Option<PathBuf> {
        Some(Self::config_dir()?.join("preferences.json"))
    }

    pub fn lucid_prefs_path() -> Option<PathBuf> {
        let home = env::var_os("HOME").filter(|value| !value.is_empty())?;
        let home = PathBuf::from(home);
        if !home.is_absolute() {
            return None;
        }
        Some(home.join(".config/quickshell/lucidprefs/prefs.json"))
    }

    pub fn load_default() -> Self {
        let config = Self::config_path();
        let prefs = Self::bwliss_prefs_path();
        let lucid = Self::lucid_prefs_path();
        Self::load_from_paths(config.as_deref(), prefs.as_deref(), lucid.as_deref())
    }

    /// Loads the Bwliss panel JSON, then `preferences.json` extra keys, then
    /// Lucid's prefs file read-only. Missing or malformed inputs fall back.
    pub fn load_from_paths(
        config_path: Option<&Path>,
        bwliss_prefs_path: Option<&Path>,
        lucid_prefs_path: Option<&Path>,
    ) -> Self {
        if let Some(path) = config_path {
            if let Some(bytes) = read_bounded(path) {
                if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                    if let Ok(panel) = serde_json::from_value::<PanelConfig>(value) {
                        return panel;
                    }
                }
            }
        }
        if let Some(path) = bwliss_prefs_path {
            if let Some(bytes) = read_bounded(path) {
                if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                    if let Some(panel) = panel_from_preferences_value(&value) {
                        return panel;
                    }
                }
            }
        }
        if let Some(path) = lucid_prefs_path {
            if let Some(bytes) = read_bounded(path) {
                if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                    if has_lucid_panel_keys(&value) {
                        return Self::from_lucid_value(&value);
                    }
                }
            }
        }
        Self::default()
    }

    pub fn save_default(&self) -> Result<(), String> {
        let path = Self::config_path()
            .ok_or_else(|| "neither XDG_CONFIG_HOME nor HOME is set".to_owned())?;
        self.save_to(&path).map_err(|err| err.to_string())
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec_pretty(self)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        if json.len() > MAX_CONFIG_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "panel config is too large",
            ));
        }
        let seq = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("control_centre.json");
        let temp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
        fs::write(&temp, &json)?;
        match fs::rename(&temp, path) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = fs::remove_file(&temp);
                Err(err)
            }
        }
    }

    /// Read-only merge of Lucid prefs JSON (`systemBlocks`, `systemGrid`,
    /// `systemTiles`, `systemOwnTiles`, `systemSliders`, `systemInfo`...).
    pub fn from_lucid_value(value: &Value) -> Self {
        let Some(object) = value.as_object() else {
            return Self::default();
        };
        let mut panel = Self::default();
        let mut touched = false;

        if let Some(blocks_text) = object.get("systemBlocks").and_then(Value::as_str) {
            let mut blocks: Vec<ControlCentreBlockKind> = Vec::new();
            for token in blocks_text.split(',') {
                match token.trim() {
                    "toggles" => {
                        push_unique(&mut blocks, ControlCentreBlockKind::BigTiles);
                        push_unique(&mut blocks, ControlCentreBlockKind::Tiles);
                    }
                    "system" => {
                        push_unique(&mut blocks, ControlCentreBlockKind::Gauges);
                        let info = object.get("systemInfo").and_then(Value::as_str);
                        if info.is_some_and(|text| text.split(',').any(|t| t.trim() == "media")) {
                            push_unique(&mut blocks, ControlCentreBlockKind::Media);
                        }
                    }
                    other => {
                        if let Some(kind) = ControlCentreBlockKind::from_key(other) {
                            push_unique(&mut blocks, kind);
                        }
                    }
                }
            }
            if !blocks.is_empty() {
                panel.blocks = blocks;
                touched = true;
            }
        }

        if let Some(sliders_text) = object.get("systemSliders").and_then(Value::as_str) {
            let roles: Vec<SliderRole> = sliders_text
                .split(',')
                .filter_map(SliderRole::from_key)
                .fold(Vec::new(), |mut acc, role| {
                    push_unique(&mut acc, role);
                    acc
                });
            if !roles.is_empty() || sliders_text.trim().is_empty() {
                panel.sliders = roles;
                touched = true;
            }
        }

        if let Some(info_text) = object.get("systemInfo").and_then(Value::as_str) {
            let gauges: Vec<GaugeRole> = info_text.split(',').filter_map(GaugeRole::from_key).fold(
                Vec::new(),
                |mut acc, role| {
                    push_unique(&mut acc, role);
                    acc
                },
            );
            if !gauges.is_empty() {
                panel.gauges = gauges;
                touched = true;
            }
        }

        // Tiles and own tiles
        let own_value = object
            .get("systemOwnTiles")
            .and_then(parse_json_string_or_value);
        let own_tiles = parse_own_tiles(own_value);

        let radios = object
            .get("systemTilesRadios")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let big_text = object
            .get("systemBigTiles")
            .and_then(Value::as_str)
            .unwrap_or("wifi,bluetooth");
        let big_keys: Vec<&str> = big_text.split(',').map(str::trim).collect();
        let mut tiles: Vec<PanelTileConfig> = Vec::new();
        let tile_text = object.get("systemTiles").and_then(Value::as_str);
        if radios || tile_text.is_some() {
            let mut keys: Vec<String> = Vec::new();
            if !radios {
                keys.push("wifi".to_owned());
                keys.push("bluetooth".to_owned());
            }
            if let Some(text) = tile_text {
                for key in text.split(',').map(str::trim).filter(|k| !k.is_empty()) {
                    if !keys.iter().any(|existing| existing == key) {
                        keys.push(key.to_owned());
                    }
                }
            }
            for key in keys {
                if let Some(own) = own_tiles.iter().find(|tile| tile.key == key) {
                    let mut tile = own.clone();
                    tile.big = big_keys.contains(&key.as_str());
                    tiles.push(tile);
                } else if let Some((label, icon)) = builtin_tile(&key) {
                    tiles.push(PanelTileConfig {
                        key: key.clone(),
                        label: label.to_owned(),
                        icon: icon.to_owned(),
                        big: big_keys.contains(&key.as_str()),
                        custom: false,
                        on_command: String::new(),
                        off_command: String::new(),
                        status_command: String::new(),
                    });
                }
            }
            if !tiles.is_empty() {
                panel.tiles = tiles;
                touched = true;
            }
        }

        if let Some(grid_value) = object
            .get("systemGrid")
            .and_then(parse_json_string_or_value)
        {
            if let Some(grid_object) = grid_value.as_object() {
                let mut grid = Vec::new();
                for (key, spot_value) in grid_object {
                    let Some(kind) = ControlCentreBlockKind::from_key(key) else {
                        continue;
                    };
                    let Some(spot_object) = spot_value.as_object() else {
                        continue;
                    };
                    let number = |name: &str, default: u16| -> u16 {
                        spot_object
                            .get(name)
                            .and_then(Value::as_f64)
                            .filter(|v| v.is_finite())
                            .map(|v| v.max(0.0).round() as u16)
                            .unwrap_or(default)
                    };
                    let spot = PanelGridSpot {
                        x: number("x", 0),
                        y: number("y", 0),
                        w: number("w", 6),
                        h: number("h", 1),
                        lie: spot_object
                            .get("lie")
                            .and_then(Value::as_bool)
                            .unwrap_or(true),
                    };
                    grid.push(GridSpotEntry {
                        block: kind,
                        spot: Self::clamp_spot(kind, spot),
                    });
                }
                if !grid.is_empty() {
                    panel.grid = grid;
                    touched = true;
                }
            }
        }

        if let Some(styles_value) = object
            .get("systemBlockStyles")
            .and_then(parse_json_string_or_value)
        {
            if let Some(styles) = styles_value.as_object() {
                for (key, look) in styles {
                    if let Some(look) = look.as_str() {
                        if !look.is_empty() {
                            panel.block_styles.insert(key.clone(), look.to_owned());
                        }
                    }
                }
                if !panel.block_styles.is_empty() {
                    touched = true;
                }
            }
        }
        if let Some(cards) = object.get("systemBlockCards").and_then(Value::as_bool) {
            panel.cards = cards;
            touched = touched || cards;
        }
        let _ = touched;
        panel
    }
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

fn parse_json_string_or_value(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                serde_json::from_str::<Value>(trimmed).ok()
            }
        }
        Value::Null => None,
        other => Some(other.clone()),
    }
}

fn parse_own_tiles(value: Option<Value>) -> Vec<PanelTileConfig> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let Some(id) = object
            .get("id")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.round() as u32)
        else {
            continue;
        };
        let text = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(512)
                .collect::<String>()
        };
        let label = text("name");
        let icon = text("icon");
        out.push(PanelTileConfig {
            key: format!("own{id}"),
            label: if label.trim().is_empty() {
                "My tile".to_owned()
            } else {
                label
            },
            icon: if icon.trim().is_empty() {
                "star".to_owned()
            } else {
                icon
            },
            big: false,
            custom: true,
            on_command: text("on"),
            off_command: text("off"),
            status_command: text("status"),
        });
    }
    out
}

fn builtin_tile(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "wifi" => ("Wi-Fi", "wifi"),
        "bluetooth" => ("Bluetooth", "bluetooth"),
        "dnd" => ("Silence", "do_not_disturb_on"),
        "awake" => ("Awake", "coffee"),
        "dark" => ("Dark", "dark_mode"),
        "airplane" => ("Airplane", "flight"),
        "location" => ("Location", "location_on"),
        "mic" => ("Microphone", "mic"),
        "capture" => ("Capture", "screenshot_region"),
        "record" => ("Record", "screen_record"),
        "picker" => ("Picker", "colorize"),
        "keyboard" => ("Keyboard", "keyboard"),
        "timer" => ("Timer", "timer"),
        "session" => ("Session", "power_settings_new"),
        "profile" => ("Power profile", "speed"),
        "gamemode" => ("Game mode", "sports_esports"),
        "nightlight" => ("Night light", "nightlight"),
        "sound" => ("Sound", "volume_up"),
        "vpn" => ("VPN", "vpn_key"),
        "dock" => ("Dock", "dock_to_bottom"),
        "clipboard" => ("Clipboard", "content_paste"),
        "emoji" => ("Emoji", "mood"),
        "wallpaper" => ("Wallpaper", "wallpaper"),
        "theme" => ("Theme", "palette"),
        "widgets" => ("Widgets", "widgets"),
        "lock" => ("Lock", "lock"),
        "screenshot" => ("Screen", "screenshot_monitor"),
        "ocr" => ("Scan text", "document_scanner"),
        "overview" => ("Overview", "grid_view"),
        "scratchpad" => ("Scratch", "stacks"),
        "stopwatch" => ("Stopwatch", "av_timer"),
        "phone" => ("Phone", "phonelink_ring"),
        "keybinds" => ("Shortcuts", "keyboard_command_key"),
        "settings" => ("Settings", "settings"),
        "clear" => ("Clear", "clear_all"),
        _ => return None,
    })
}

fn has_lucid_panel_keys(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    [
        "systemBlocks",
        "systemGrid",
        "systemTiles",
        "systemOwnTiles",
        "systemSliders",
        "systemInfo",
    ]
    .iter()
    .any(|key| object.contains_key(*key))
}

fn panel_from_preferences_value(value: &Value) -> Option<PanelConfig> {
    let object = value.as_object()?;
    if let Some(studio) = object.get("panelStudio") {
        match studio {
            Value::Object(_) => {
                if let Ok(panel) = serde_json::from_value::<PanelConfig>(studio.clone()) {
                    return Some(panel);
                }
            }
            Value::String(text) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    if let Ok(panel) = serde_json::from_value::<PanelConfig>(parsed) {
                        return Some(panel);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(extra) = object.get("extra").and_then(Value::as_object) {
        let extra_value = Value::Object(extra.clone());
        if has_lucid_panel_keys(&extra_value) {
            return Some(PanelConfig::from_lucid_value(&extra_value));
        }
    }
    if has_lucid_panel_keys(value) {
        return Some(PanelConfig::from_lucid_value(value));
    }
    None
}

fn config_dir_from(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let base = match xdg_config_home.filter(|value| !value.is_empty()) {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                default_config_base(home)?
            }
        }
        None => default_config_base(home)?,
    };
    Some(base.join("bwliss"))
}

fn default_config_base(home: Option<&OsStr>) -> Option<PathBuf> {
    let home = home.filter(|value| !value.is_empty())?;
    let path = PathBuf::from(home);
    if path.is_absolute() {
        Some(path.join(".config"))
    } else {
        None
    }
}

fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() as usize > MAX_CONFIG_BYTES {
        return None;
    }
    fs::read(path).ok()
}

/// Applies one studio editor action to the panel config. Returns true when
/// something changed (so the caller can persist).
pub fn apply_studio_action(
    panel: &mut PanelConfig,
    selected: &mut Option<usize>,
    action: &StudioAction,
) -> bool {
    match action.clone() {
        StudioAction::SelectBlock(index) => {
            if index < panel.blocks.len() {
                *selected = Some(index);
            }
            false
        }
        StudioAction::MoveBlockUp(index) => {
            let changed = panel.move_block_up(index);
            if changed {
                *selected = Some(index - 1);
            }
            changed
        }
        StudioAction::MoveBlockDown(index) => {
            let changed = panel.move_block_down(index);
            if changed {
                *selected = Some(index + 1);
            }
            changed
        }
        StudioAction::RemoveBlock(index) => {
            if panel.blocks.len() <= 1 {
                return false;
            }
            let changed = panel.remove_block(index);
            if changed {
                *selected = None;
            }
            changed
        }
        StudioAction::AddBlock(kind) => {
            if panel.add_block(kind) {
                let idx = panel.blocks.len().saturating_sub(1);
                let next_y = panel
                    .grid_placements()
                    .iter()
                    .map(|(_, s)| s.y.saturating_add(s.h))
                    .max()
                    .unwrap_or(0);
                panel.set_spot(
                    kind,
                    PanelGridSpot {
                        x: 0,
                        y: next_y,
                        w: 6,
                        h: 1,
                        lie: true,
                    },
                );
                *selected = Some(idx);
                true
            } else {
                false
            }
        }
        StudioAction::ToggleBlock(kind) => {
            if let Some(idx) = panel.block_index(kind) {
                if panel.blocks.len() <= 1 {
                    return false;
                }
                let changed = panel.remove_block(idx);
                if *selected == Some(idx) {
                    *selected = None;
                } else if let Some(sel) = selected {
                    if *sel > idx {
                        *sel -= 1;
                    }
                }
                changed
            } else {
                apply_studio_action(panel, selected, &StudioAction::AddBlock(kind))
            }
        }
        StudioAction::NudgeBlock { index, dx, dy } => {
            let Some(kind) = panel.blocks.get(index).copied() else {
                return false;
            };
            let mut spot = PanelConfig::clamp_spot(kind, panel.spot(kind));
            let old = spot;
            if dx < 0 {
                spot.x = spot.x.saturating_sub(dx.unsigned_abs() as u16);
            } else {
                spot.x = spot.x.saturating_add(dx as u16);
            }
            if dy < 0 {
                spot.y = spot.y.saturating_sub(dy.unsigned_abs() as u16);
            } else {
                spot.y = spot.y.saturating_add(dy as u16);
            }
            let clamped = PanelConfig::clamp_spot(kind, spot);
            if clamped == old {
                return false;
            }
            panel.place_block_with_reflow(index, clamped.x, clamped.y, clamped.w, clamped.h)
        }
        StudioAction::ResizeBlock { index, dw, dh } => {
            let Some(kind) = panel.blocks.get(index).copied() else {
                return false;
            };
            let mut spot = PanelConfig::clamp_spot(kind, panel.spot(kind));
            let old = spot;
            let dw = if kind == ControlCentreBlockKind::BigTiles {
                dw.saturating_mul(3)
            } else {
                dw
            };
            if dw < 0 {
                spot.w = spot.w.saturating_sub(dw.unsigned_abs() as u16);
            } else {
                spot.w = spot.w.saturating_add(dw as u16);
            }
            if dh < 0 {
                spot.h = spot.h.saturating_sub(dh.unsigned_abs() as u16);
            } else {
                spot.h = spot.h.saturating_add(dh as u16);
            }
            let clamped = PanelConfig::clamp_spot(kind, spot);
            if clamped == old {
                return false;
            }
            panel.place_block_with_reflow(index, clamped.x, clamped.y, clamped.w, clamped.h)
        }
        StudioAction::PlaceBlock { index, x, y, w, h } => {
            *selected = Some(index);
            panel.place_block_with_reflow(index, x, y, w, h)
        }
        StudioAction::ToggleLie(index) => {
            let Some(kind) = panel.blocks.get(index).copied() else {
                return false;
            };
            let mut spot = panel.spot(kind);
            spot.lie = !spot.lie;
            panel.set_spot(kind, spot);
            true
        }
        StudioAction::ToggleSlider(role) => {
            panel.add_block(ControlCentreBlockKind::Sliders);
            panel.toggle_slider_role(role)
        }
        StudioAction::ToggleGauge(role) => {
            let added = panel.add_block(ControlCentreBlockKind::Gauges);
            panel.toggle_gauge_role(role) || added
        }
        StudioAction::ToggleCards => {
            panel.cards = !panel.cards;
            true
        }
        StudioAction::SetBlockStyle { index, style } => {
            let Some(kind) = panel.blocks.get(index).copied() else {
                return false;
            };
            panel.set_block_style(kind, &style)
        }
        StudioAction::MoveTileUp(index) => panel.move_tile_up(index),
        StudioAction::MoveTileDown(index) => panel.move_tile_down(index),
        StudioAction::ToggleTileBig(index) => panel.toggle_tile_big(index),
        StudioAction::RemoveTile(index) => panel.remove_tile(index),
        StudioAction::RestoreTile(index) => {
            let Some(tile) = default_tiles().into_iter().nth(index) else {
                return false;
            };
            if panel.tile_index(&tile.key).is_some() {
                return false;
            }
            panel.ensure_tile_block(tile.big);
            panel.tiles.insert(index.min(panel.tiles.len()), tile);
            true
        }
        StudioAction::AddCustomTile => {
            panel.add_custom_tile();
            true
        }
        StudioAction::ResetLayout => {
            *panel = PanelConfig::default();
            *selected = None;
            true
        }
        StudioAction::Preset(preset) => {
            panel.apply_preset(preset);
            true
        }
        StudioAction::ToggleLibrary
        | StudioAction::CloseTools
        | StudioAction::Undo
        | StudioAction::Redo
        | StudioAction::EditCustomTile(_)
        | StudioAction::CloseCustomTileEditor
        | StudioAction::FocusCustomTileField(_)
        | StudioAction::PickCustomTileIcon(_)
        | StudioAction::SetTab(_)
        | StudioAction::OpenProperties(_)
        | StudioAction::ScrollTiles(_)
        | StudioAction::ToggleHeaderButton(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_panel_matches_lucid_defaults() {
        let panel = PanelConfig::default();
        assert!(panel.is_default_layout());
        assert!(!panel.is_legacy_layout());
        assert_eq!(panel.blocks, default_blocks());
        // Wi-Fi/Bluetooth big, then Lucid's twelve small tiles in order.
        assert_eq!(panel.tiles.len(), 14);
        assert!(panel.tiles[0].big && panel.tiles[1].big);
        let small_keys: Vec<&str> = panel
            .tiles
            .iter()
            .filter(|t| !t.big)
            .map(|t| t.key.as_str())
            .collect();
        assert_eq!(
            small_keys,
            [
                "dnd", "awake", "dark", "airplane", "location", "mic", "capture", "record",
                "picker", "keyboard", "timer", "session"
            ]
        );
        assert_eq!(panel.tiles[2].label, "Silence");
        assert!(panel.spot(ControlCentreBlockKind::Sliders).lie);
    }

    #[test]
    fn legacy_layout_is_the_old_five_tile_column() {
        let mut panel = PanelConfig::default();
        panel.tiles = vec![
            tile_config("wifi", "Wi-Fi", "wifi", true),
            tile_config("bluetooth", "Bluetooth", "bluetooth", true),
            tile_config("dnd", "DND", "notifications", false),
            tile_config("mic", "Mic", "mic", false),
            tile_config("sound", "Sound", "volume_up", false),
        ];
        assert!(panel.is_legacy_layout());
    }

    #[test]
    fn lucid_grid_columnar_and_used_cols() {
        let mut panel = PanelConfig::default();
        assert!(!panel.grid_laid_out());
        panel.grid = vec![
            GridSpotEntry {
                block: ControlCentreBlockKind::Sliders,
                spot: PanelGridSpot {
                    x: 0,
                    y: 0,
                    w: 6,
                    h: 1,
                    lie: true,
                },
            },
            GridSpotEntry {
                block: ControlCentreBlockKind::Power,
                spot: PanelGridSpot {
                    x: 0,
                    y: 23,
                    w: 3,
                    h: 1,
                    lie: true,
                },
            },
            GridSpotEntry {
                block: ControlCentreBlockKind::Network,
                spot: PanelGridSpot {
                    x: 3,
                    y: 18,
                    w: 3,
                    h: 1,
                    lie: true,
                },
            },
        ];
        panel.blocks = vec![
            ControlCentreBlockKind::Sliders,
            ControlCentreBlockKind::Network,
            ControlCentreBlockKind::Power,
        ];
        assert!(panel.grid_laid_out());
        assert_eq!(panel.grid_used_cols(), vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn reorder_and_custom_tile_persist_round_trip() {
        let mut panel = PanelConfig::default();
        assert!(panel.move_block_up(1));
        assert_eq!(panel.blocks[0], ControlCentreBlockKind::BigTiles);
        assert!(panel.remove_tile(0));
        let key = panel.add_custom_tile();
        assert_eq!(key, "own1");
        let last = panel.tiles.len() - 1;
        assert!(panel.set_custom_tile(last, "Night", "nightlight", "true", "false", ""));
        assert_eq!(
            panel.custom_tile_command(last, true).as_deref(),
            Some("true")
        );
        assert_eq!(
            panel.custom_tile_command(last, false).as_deref(),
            Some("false")
        );
        assert!(panel.move_tile_up(last));
        assert!(panel.toggle_tile_big(last - 1));

        let json = serde_json::to_vec(&panel).unwrap();
        let parsed: PanelConfig = serde_json::from_slice(&json).unwrap();
        assert_eq!(parsed, panel);
    }

    #[test]
    fn studio_actions_edit_grid_and_presets_safely() {
        let mut panel = PanelConfig::default();
        let mut selected = None;
        assert!(!apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::SelectBlock(3)
        ));
        assert_eq!(selected, Some(3));
        assert!(apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::ToggleLie(0)
        ));
        assert!(!panel.spot(ControlCentreBlockKind::Sliders).lie);
        assert!(apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::NudgeBlock {
                index: 0,
                dx: 2,
                dy: 1
            }
        ));
        let spot = panel.spot(ControlCentreBlockKind::Sliders);
        assert_eq!((spot.x, spot.y), (2, 1));
        apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::Preset(PanelPreset::Wide),
        );
        assert!(!panel.spot(ControlCentreBlockKind::Sliders).lie);
        // Out-of-bounds actions never panic.
        apply_studio_action(&mut panel, &mut selected, &StudioAction::RemoveBlock(99));
        apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::ResizeBlock {
                index: 99,
                dw: 1,
                dh: 1,
            },
        );
        apply_studio_action(&mut panel, &mut selected, &StudioAction::ResetLayout);
        assert!(panel.is_default_layout());
    }

    #[test]
    fn reads_lucid_preferences_read_only() {
        let lucid = serde_json::json!({
            "systemBlocks": "sliders,tiles,weather",
            "systemSliders": "brightness,volume",
            "systemInfo": "cpu,battery",
            "systemTiles": "dnd,mic",
            "systemTilesRadios": true,
            "systemBigTiles": "mic",
            "systemOwnTiles": "[{\"id\":2,\"name\":\"Lamp\",\"icon\":\"lightbulb\",\"on\":\"lamp on\",\"off\":\"lamp off\"}]",
            "systemGrid": "{\"tiles\":{\"x\":4,\"y\":0,\"w\":6,\"h\":2,\"lie\":true}}",
            "systemBlockStyles": "{\"sliders\":\"bold\"}"
        });
        let panel = PanelConfig::from_lucid_value(&lucid);
        assert_eq!(
            panel.blocks,
            vec![
                ControlCentreBlockKind::Sliders,
                ControlCentreBlockKind::Tiles,
                ControlCentreBlockKind::Weather
            ]
        );
        assert_eq!(
            panel.sliders,
            vec![SliderRole::Brightness, SliderRole::Volume]
        );
        assert_eq!(panel.gauges, vec![GaugeRole::Cpu, GaugeRole::Battery]);
        assert_eq!(panel.tiles.len(), 2);
        assert_eq!(panel.tiles[0].key, "dnd");
        assert!(!panel.tiles[0].big);
        assert_eq!(panel.tiles[1].key, "mic");
        assert!(panel.tiles[1].big);
        assert_eq!(panel.spot(ControlCentreBlockKind::Tiles).x, 4);
        assert_eq!(panel.spot(ControlCentreBlockKind::Tiles).h, 2);
        assert_eq!(
            panel.block_styles.get("sliders").map(String::as_str),
            Some("bold")
        );
    }

    #[test]
    fn persistence_honors_xdg_and_falls_back_read_only() {
        let dir = env::temp_dir().join(format!(
            "bwliss-cc-studio-test-{}-{}",
            std::process::id(),
            SAVE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        let config = dir.join("xdg/bwliss/control_centre.json");
        let prefs = dir.join("xdg/bwliss/preferences.json");
        let lucid = dir.join("lucid/prefs.json");
        fs::create_dir_all(lucid.parent().unwrap()).unwrap();
        fs::write(
            &lucid,
            br#"{"systemBlocks":"media,sliders","systemTilesRadios":true,"systemTiles":"mic"}"#,
        )
        .unwrap();
        let loaded = PanelConfig::load_from_paths(Some(&config), Some(&prefs), Some(&lucid));
        assert_eq!(
            loaded.blocks,
            vec![
                ControlCentreBlockKind::Media,
                ControlCentreBlockKind::Sliders
            ]
        );
        assert_eq!(loaded.tiles.len(), 1);
        assert_eq!(loaded.tiles[0].key, "mic");
        // Lucid file must remain untouched.
        let before = fs::read(&lucid).unwrap();
        let mut changed = loaded.clone();
        changed.move_block_up(1);
        changed.save_to(&config).unwrap();
        assert_eq!(fs::read(&lucid).unwrap(), before);
        let reloaded = PanelConfig::load_from_paths(Some(&config), Some(&prefs), Some(&lucid));
        assert_eq!(reloaded, changed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preferences_extra_panel_studio_overrides_lucid_fallback() {
        let value = serde_json::json!({
                        "systemBlocks": "sliders,media",
            "panelStudio": {
                "blocks": ["tiles", "media"],
                "tiles": []
            }
        });
        let panel = panel_from_preferences_value(&value).unwrap();
        assert_eq!(
            panel.blocks,
            vec![ControlCentreBlockKind::Tiles, ControlCentreBlockKind::Media]
        );
        assert!(panel.tiles.is_empty());
    }
}
