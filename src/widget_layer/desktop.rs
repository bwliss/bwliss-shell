// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop interaction state and sheet geometry: the widget options sheet,
//! the widget panel, the empty-desktop menu and the immersive toolbar.
//! Pure layout/state only — routing lives in `input.rs`, painting in
//! `sheet.rs`. All sizes are Lucid `Theme.dp` values at the shell's
//! interface scale (`scale` == LookConfig.ui_scale).

#![allow(dead_code)]

use crate::render::paint::Rect;
use bwliss_shell::widgets::{
    bounded_text, variant_matches_query, Tone, WidgetBoard, WidgetInstance, WidgetKind,
};

/// Cubic-bezier control points `[x1, y1, x2, y2]` (Lucid Theme curves).
pub const CURVE_DEFAULT_SPATIAL: [f32; 4] = [0.38, 1.21, 0.22, 1.0];
pub const CURVE_FAST_SPATIAL: [f32; 4] = [0.42, 1.67, 0.21, 0.9];
pub const CURVE_EMPHASIZED_DECEL: [f32; 4] = [0.05, 0.7, 0.1, 1.0];
pub const CURVE_EMPHASIZED_ACCEL: [f32; 4] = [0.3, 0.0, 0.8, 0.15];
pub const CURVE_OUT_CUBIC: [f32; 4] = [0.215, 0.61, 0.355, 1.0];
pub const CURVE_IN_CUBIC: [f32; 4] = [0.55, 0.0, 1.0, 0.45];

/// Durations in authored milliseconds (Lucid Theme.dur* at motionScale 1).
pub const DUR_MENU_ENTER: f32 = 500.0;
pub const DUR_MENU_EXIT: f32 = 150.0;
pub const DUR_PANEL_ENTER: f32 = 400.0;
pub const DUR_PANEL_EXIT: f32 = 190.0;
pub const DUR_DESKTOP_ENTER: f32 = 320.0;
pub const DUR_DESKTOP_EXIT: f32 = 120.0;
pub const DUR_SHADE: f32 = 280.0;
pub const DUR_GHOST_LIFT: f32 = 350.0;
pub const DUR_GHOST_OUT: f32 = 180.0;

/// Eased 0..1 reveal with Lucid enter/exit durations and curves.
#[derive(Clone, Debug, PartialEq)]
pub struct Reveal {
    pub value: f32,
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
}

impl Default for Reveal {
    fn default() -> Self {
        Self {
            value: 0.0,
            from: 0.0,
            to: 0.0,
            elapsed: 0.0,
            duration: 0.0,
        }
    }
}

impl Reveal {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            elapsed: 0.0,
            duration: 0.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.to > 0.5
    }

    pub fn settled(&self) -> bool {
        (self.value - self.to).abs() <= 1e-4 && self.elapsed >= self.duration
    }

    /// Retargets the animation. `enter_ms`/`exit_ms` are authored
    /// durations; `secs_per_ms` folds motion scale and reduced motion.
    pub fn retarget(&mut self, to: f32, enter_ms: f32, exit_ms: f32, secs_per_ms: f32) {
        if (self.to - to).abs() <= 1e-4 {
            return;
        }
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = (if to > self.from { enter_ms } else { exit_ms }) * secs_per_ms;
        if self.duration <= 1e-5 {
            self.value = to;
            self.from = to;
        }
    }

    pub fn snap_to(&mut self, value: f32) {
        self.value = value;
        self.from = value;
        self.to = value;
        self.elapsed = 0.0;
        self.duration = 0.0;
    }

    /// Advances; returns true while still moving.
    pub fn step(&mut self, dt: f32, enter_curve: [f32; 4], exit_curve: [f32; 4]) -> bool {
        if self.duration <= 1e-5 || (self.value - self.to).abs() <= 1e-4 {
            self.value = self.to;
            return false;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= self.duration {
            self.value = self.to;
            self.from = self.to;
            return false;
        }
        let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let curve = if self.to > self.from {
            enter_curve
        } else {
            exit_curve
        };
        let eased = super::cubic_bezier_ease(t, curve[0], curve[1], curve[2], curve[3]);
        self.value = self.from + (self.to - self.from) * eased;
        true
    }
}

/// One clickable target inside the widget options sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuHit {
    Close,
    Lock,
    Variant(String),
    Tone(Tone),
    Zoom(f32),
    FullWidth,
    ResetSize,
    Bool(String),
    Choice(String, String),
    Screen(String),
    Duplicate,
    Remove,
}

/// Open options-sheet state for one card.
#[derive(Clone, Debug)]
pub struct MenuState {
    /// False while the sheet fades out (state drops at reveal 0).
    pub open: bool,
    pub uid: String,
    /// Right-click point in screen coordinates.
    pub anchor: (f32, f32),
    pub reveal: Reveal,
    pub scroll: f32,
    pub hover: Option<MenuHit>,
    pub pressed: Option<MenuHit>,
}

impl MenuState {
    pub fn new(uid: String, anchor: (f32, f32)) -> Self {
        Self {
            open: true,
            uid,
            anchor,
            reveal: Reveal::default(),
            scroll: 0.0,
            hover: None,
            pressed: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelTab {
    #[default]
    Add,
    Placed,
    Layouts,
}

/// A card being carried out of the panel gallery (Lucid's ghost).
#[derive(Clone, Debug)]
pub struct Ghost {
    pub kind: WidgetKind,
    pub variant: String,
    /// Natural (landed) size in screen pixels.
    pub nat_w: f32,
    pub nat_h: f32,
    pub grab_x: f32,
    pub grab_y: f32,
    pub x: f32,
    pub y: f32,
    /// Preview size against landed size, where the ghost starts from.
    pub from_scale: f32,
    /// 0 on the preview, 1 lifted at full size.
    pub lift: f32,
    pub fade: f32,
    pub carried: bool,
    pub guide_x: Option<f32>,
    pub guide_y: Option<f32>,
}

impl Ghost {
    pub fn scale(&self) -> f32 {
        self.from_scale + (1.03 - self.from_scale) * self.lift
    }
}

/// One clickable target inside the widget panel.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelHit {
    Close,
    Tab(PanelTab),
    Chip(String),
    /// Gallery tile press origin, for click-add vs drag-carry.
    Tile(WidgetKind, String),
    Row(String),
    RowLock(String),
    RowRemove(String),
    Behavior(String),
    RemoveAll,
    Search,
    Settings,
    Done,
    LayoutSave,
    LayoutLast,
    LayoutPreset(String),
    LayoutDelete(String),
    LayoutDeleteKeep,
    LayoutDeleteDrop,
    /// Pane scrollbar track/thumb (drag to scroll).
    Scrollbar,
}

/// Widget panel state (Lucid `WidgetPanel`).
#[derive(Clone, Debug)]
pub struct PanelState {
    pub open: bool,
    pub reveal: Reveal,
    pub tab: PanelTab,
    /// Horizontal slide view over the three tab panes `[Add, Placed,
    /// Layouts]` (Lucid StackLayout + Behavior on currentIndex). Drives the
    /// sliding tab pill and the paged pane content; `switch_tab` retargets
    /// it and `advance_desktop` steps it each frame.
    pub slides: glint::SlideView,
    /// Active tab's scroll offset (mirror of `scrolls[tab]`; kept in sync
    /// by `switch_tab` so paint/layouts read one field).
    pub scroll: f32,
    /// Per-tab scroll offsets `[add, placed, layouts]` (Lucid keeps one
    /// `contentY` per pane).
    pub scrolls: [f32; 3],
    /// Wheel targets the current offset eases toward each tick
    /// (Lucid `contentY` flick targets), so touchpad micro-events
    /// arrive smooth instead of jumping per event.
    pub scroll_target: f32,
    pub scroll_targets: [f32; 3],
    pub chip_scroll: f32,
    pub chip_scroll_target: f32,
    /// Lowercased, trimmed search text (applied immediately in Bwliss;
    /// Lucid debounces by 140ms).
    pub query: String,
    /// Shared edit caret/anchor byte indices into `query`.
    pub query_cursor: usize,
    pub query_anchor: usize,
    /// Persisted undo/redo stacks for the search field.
    pub query_history: glint::text_input::TextEditHistory,
    /// Category filter kind id, or `None` for All.
    pub category: Option<WidgetKind>,
    /// Continuous category-chip index (`0` = All, then `WidgetKind::ALL`
    /// order): drives the sliding chip pill like Configure System's nav
    /// rail. Retargeted by `begin_chip_transition`, stepped each frame.
    pub chip_pos: glint::motion::Spring,
    /// Gallery content enter progress for category changes (0 just
    /// switched .. 1 settled); paired with `cat_dir` for the slide.
    pub cat_enter: glint::motion::Spring,
    /// Content slide direction of the last category change (+1 next
    /// category, -1 previous).
    pub cat_dir: f32,
    pub search_focus: bool,
    /// Kept for compatibility; selection is represented by `query_anchor`.
    pub search_select_all: bool,
    pub clear_armed: bool,
    pub clear_timer: f32,
    pub hover: Option<PanelHit>,
    pub pressed: Option<PanelHit>,
    /// Saved layout awaiting delete confirmation `(id, name)`.
    pub doomed: Option<(String, String)>,
    pub ghost: Option<Ghost>,
    /// Tile press awaiting the carry threshold: `(kind, variant, press_x,
    /// press_y, preview_rect)` in panel coordinates.
    pub tile_press: Option<(WidgetKind, String, f32, f32, Rect)>,
    /// Extra top/bottom clearance so the sheet sits below/above the bar.
    pub top_inset: f32,
    pub bottom_inset: f32,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            open: false,
            reveal: Reveal::default(),
            tab: PanelTab::Add,
            slides: glint::SlideView::horizontal(3),
            scroll: 0.0,
            scrolls: [0.0; 3],
            scroll_target: 0.0,
            scroll_targets: [0.0; 3],
            chip_scroll: 0.0,
            chip_scroll_target: 0.0,
            query: String::new(),
            query_cursor: 0,
            query_anchor: 0,
            query_history: glint::text_input::TextEditHistory::default(),
            category: None,
            chip_pos: glint::design::spatial(0.0, glint::motion::MotionRole::FastSpatial),
            cat_enter: glint::design::effects(1.0, glint::motion::MotionRole::FastEffects),
            cat_dir: 1.0,
            search_focus: false,
            search_select_all: false,
            clear_armed: false,
            clear_timer: 0.0,
            hover: None,
            pressed: None,
            doomed: None,
            ghost: None,
            tile_press: None,
            top_inset: 0.0,
            bottom_inset: 0.0,
        }
    }
}

impl PanelState {
    pub fn tab_index(tab: PanelTab) -> usize {
        match tab {
            PanelTab::Add => 0,
            PanelTab::Placed => 1,
            PanelTab::Layouts => 2,
        }
    }

    /// Full chip-rail index of a category (`0` = All, then ALL order).
    pub fn chip_category_index(category: Option<WidgetKind>) -> usize {
        match category {
            None => 0,
            Some(kind) => WidgetKind::ALL
                .iter()
                .position(|candidate| *candidate == kind)
                .map_or(0, |index| index + 1),
        }
    }

    /// Full chip-rail index of a chip id (`"all"` or a kind id).
    pub fn chip_id_index(id: &str) -> usize {
        if id == "all" {
            0
        } else {
            WidgetKind::parse(id)
                .and_then(|kind| Self::chip_category_index(Some(kind)).checked_sub(1))
                .map_or(0, |index| index + 1)
        }
    }

    /// Starts the category-chip transition to `next`: the pill spring
    /// retargets (continuing from its painted position if interrupted,
    /// like `SettingsMotion::change_page`) and the gallery content
    /// restarts its enter slide/fade from the travel direction.
    pub fn begin_chip_transition(&mut self, next: Option<WidgetKind>) {
        let from = Self::chip_category_index(self.category);
        let to = Self::chip_category_index(next);
        if from == to {
            return;
        }
        self.cat_dir = if to > from { 1.0 } else { -1.0 };
        self.chip_pos.retarget(to as f32);
        self.cat_enter.value = 0.0;
        self.cat_enter.velocity = 0.0;
        self.cat_enter.retarget(1.0);
    }

    /// Switches tabs keeping each pane's scroll (Lucid `onTabChanged` also
    /// disarms remove-all).
    pub fn switch_tab(&mut self, tab: PanelTab) {
        if tab == self.tab {
            return;
        }
        let old = Self::tab_index(self.tab);
        self.scrolls[old] = self.scroll;
        self.scroll_targets[old] = self.scroll_target;
        self.tab = tab;
        self.scroll = self.scrolls[Self::tab_index(tab)];
        self.scroll_target = self.scroll_targets[Self::tab_index(tab)];
        self.slides.set_page(Self::tab_index(tab));
        self.clear_armed = false;
        self.clear_timer = 0.0;
    }

    /// Slides back out while a card is carried, dragged, showing its sheet,
    /// or being text-edited (Lucid `away`).
    pub fn away(&self, live_drag: bool, menu_open: bool, text_editing: bool) -> bool {
        self.open
            && (self.ghost.as_ref().is_some_and(|ghost| ghost.carried)
                || live_drag
                || menu_open
                || text_editing)
    }

    pub fn reset_transient(&mut self) {
        self.tab = PanelTab::Add;
        self.slides.snap_to(0);
        self.scroll = 0.0;
        self.scrolls = [0.0; 3];
        self.scroll_target = 0.0;
        self.scroll_targets = [0.0; 3];
        self.chip_scroll = 0.0;
        self.chip_scroll_target = 0.0;
        self.query.clear();
        self.query_cursor = 0;
        self.query_anchor = 0;
        self.query_history = glint::text_input::TextEditHistory::default();
        self.category = None;
        self.chip_pos.value = 0.0;
        self.chip_pos.velocity = 0.0;
        self.chip_pos.retarget(0.0);
        self.cat_enter.value = 1.0;
        self.cat_enter.velocity = 0.0;
        self.cat_enter.retarget(1.0);
        self.cat_dir = 1.0;
        self.search_focus = false;
        self.search_select_all = false;
        self.clear_armed = false;
        self.clear_timer = 0.0;
        self.doomed = None;
        self.ghost = None;
        self.tile_press = None;
        self.hover = None;
        self.pressed = None;
    }
}

/// One row of the empty-desktop menu. `id` is the shell action key the
/// wayland glue interprets (`widgets`, `wallpaper`, ...).
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopRow {
    pub id: String,
    pub label: String,
    pub glyph: &'static str,
    pub checked: bool,
    pub disabled: bool,
    pub divider: bool,
}

impl DesktopRow {
    pub fn new(id: &str, label: &str, glyph: &'static str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            glyph,
            checked: false,
            disabled: false,
            divider: false,
        }
    }

    pub fn with_divider(mut self) -> Self {
        self.divider = true;
        self
    }

    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Empty-desktop menu state (single level; Bwliss has no desktop icons to
/// cascade from). Painting goes through libglint's shared menu core
/// (`DesktopContextMenu`): `rows` remain the routing model (indices the
/// input layer activates), `menu` is their popup-menu projection.
#[derive(Clone, Debug)]
pub struct DesktopMenuState {
    pub open: bool,
    pub reveal: Reveal,
    pub anchor: (f32, f32),
    pub rows: Vec<DesktopRow>,
    /// libglint popup projection of `rows` (separator entries inserted
    /// for divider rows, so entry indices lead row indices by the
    /// number of dividers above them).
    pub menu: glint::context_menu::DesktopContextMenu,
    pub lit: Option<usize>,
    pub pressed: Option<usize>,
}

impl Default for DesktopMenuState {
    fn default() -> Self {
        Self {
            open: false,
            reveal: Reveal::default(),
            anchor: (0.0, 0.0),
            rows: Vec::new(),
            menu: glint::context_menu::DesktopContextMenu::default(),
            lit: None,
            pressed: None,
        }
    }
}

impl DesktopMenuState {
    /// Rebuilds the libglint menu projection from `rows`.
    pub fn sync_menu(&mut self) {
        let mut entries = Vec::with_capacity(self.rows.len() + 2);
        for row in &self.rows {
            if row.divider {
                entries.push(glint::menu::MenuEntry::separator());
            }
            entries.push(
                glint::menu::MenuEntry::item_icon(&row.id, &row.label, row.glyph)
                    .checked(row.checked)
                    .disabled(row.disabled),
            );
        }
        self.menu = glint::context_menu::DesktopContextMenu::new(entries);
    }

    /// Menu-entry index for routing row `row_index`.
    pub fn entry_for_row(&self, row_index: usize) -> usize {
        // sync_menu inserts each row's separator immediately before that row.
        row_index
            + self
                .rows
                .iter()
                .take(row_index.saturating_add(1))
                .filter(|r| r.divider)
                .count()
    }
}

/// Live marquee box (press origin + current corner, screen coordinates).
#[derive(Clone, Debug)]
pub struct MarqueeState {
    pub ax: f32,
    pub ay: f32,
    pub bx: f32,
    pub by: f32,
    pub additive: bool,
    pub dragging: bool,
}

impl MarqueeState {
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (
            self.ax.min(self.bx),
            self.ay.min(self.by),
            (self.bx - self.ax).abs(),
            (self.by - self.ay).abs(),
        )
    }
}

/// Shell actions the desktop input routing asks the wayland glue to run.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    OpenSettings(&'static str),
    /// Open the bar or dock options without leaving desktop edit mode.
    SurfaceOptions(&'static str),
    SurfaceUndo,
    SurfaceRevert,
    Screenshot,
    LauncherQuery(&'static str),
    /// A GitHub username was committed; refresh its contributions now.
    GithubUserCommitted(String),
    /// Immersive edit toggled off (Done / Escape chain / desktop menu).
    ExitImmersive,
    /// Behaviour preference toggled (`widgetsSnap` and friends): the glue
    /// persists it and applies the live effect.
    BehaviorToggle(&'static str),
    /// Open a desktop icon's path: files with their default app,
    /// folders (and Home) in Files.
    OpenDesktopPath(std::path::PathBuf),
    /// Open the Trash in Files.
    OpenDesktopTrash,
    /// Copy a desktop icon's path to the clipboard.
    CopyDesktopPath(std::path::PathBuf),
    /// Move a desktop icon's path to the Trash (recoverable).
    TrashDesktopPath(std::path::PathBuf),
    /// Delete desktop paths for good (after the confirm dialog).
    DeleteDesktopForever(Vec<std::path::PathBuf>),
    /// Move dragged files into a folder (drop target key for the
    /// fly-to animation and gulp).
    MoveDesktopPaths(Vec<std::path::PathBuf>, std::path::PathBuf, String),
    /// Open dragged files with an app launcher (drop onto an app icon).
    OpenDesktopWith(Vec<std::path::PathBuf>, std::path::PathBuf),
    /// Empty the Trash for good (after the confirm dialog).
    EmptyDesktopTrash,
}

/// Result of one routed pointer/key event.
#[derive(Clone, Debug, Default)]
pub struct RouteResult {
    pub actions: Vec<UiAction>,
    /// The board changed and must be saved.
    pub board_changed: bool,
    /// A drag actually moved a card: suppress the click action that the
    /// press would otherwise have fired on release.
    pub suppress_click: bool,
    /// Open the empty-desktop menu here (rows supplied by the glue).
    pub desktop_menu_at: Option<(f32, f32)>,
    /// Open the context menu for the hit desktop icon here (rows are
    /// built by the glue for `WidgetInput::icon_menu_key`).
    pub icon_menu_at: Option<(f32, f32)>,
    /// Consumed by the desktop layer (glue must not fall through).
    pub consumed: bool,
    /// The press reached a card: the glue should also record it with the
    /// calendar input (click-without-travel still selects days/pages).
    pub calendar_press: bool,
    /// Text copied from an inline/widget-panel field (glue writes `wl-copy`).
    pub clipboard_copy: Option<String>,
}

/// Immersive toolbar tools, left to right after the lead block (Lucid
/// order). Bar and Dock open their inline options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarTool {
    Bar,
    Dock,
    Widgets,
    Wallpaper,
    Undo,
    Revert,
    Done,
}

impl ToolbarTool {
    pub const ALL: [Self; 7] = [
        Self::Bar,
        Self::Dock,
        Self::Widgets,
        Self::Wallpaper,
        Self::Undo,
        Self::Revert,
        Self::Done,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Dock => "Dock",
            Self::Widgets => "Widgets",
            Self::Wallpaper => "Wallpaper",
            Self::Undo => "Undo",
            Self::Revert => "Revert",
            Self::Done => "Done",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Bar => "toolbar",
            Self::Dock => "dock_to_bottom",
            Self::Widgets => "widgets",
            Self::Wallpaper => "wallpaper",
            Self::Undo => "undo",
            Self::Revert => "history",
            Self::Done => "check",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ToolbarLayout {
    pub pill: Rect,
    pub lead: Rect,
    pub tools: Vec<(ToolbarTool, Rect)>,
    pub disabled: Vec<bool>,
}

/// Toolbar geometry: Lucid's floating 60dp pill on the edge away from the
/// bar, clear of the dock. `top_clear`/`bottom_clear` are reserved strips
/// in screen pixels.
pub fn toolbar_layout(
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    bar_bottom: bool,
    top_clear: f32,
    bottom_clear: f32,
    can_undo: bool,
    changed: bool,
) -> ToolbarLayout {
    let dp = |px: f32| (px * scale).round();
    // Lucid sizes the lead to its content (`lead.implicitWidth + dp(18)`):
    // x offset 4 + 38dp circle + 12dp spacing + the wider of the title /
    // subtext runs. A fixed width let the subtext run under the Bar tool.
    let sub_w = bwliss_shell::widget_paint::text_width(
        "Drag to move · right-click for options",
        dp(11.0).max(8.0),
        400,
    );
    let title_w = bwliss_shell::widget_paint::text_width("Edit mode", dp(14.0).max(10.0), 600);
    let lead_w = dp(4.0) + dp(38.0) + dp(12.0) + sub_w.max(title_w) + dp(18.0);
    let size = dp(14.0).max(10.0);
    let tool_gap = dp(4.0);
    let tool_widths: Vec<f32> = ToolbarTool::ALL
        .iter()
        .map(|tool| {
            let text_w = tool.label().chars().count() as f32 * size * 0.58;
            let pad_h = if *tool == ToolbarTool::Done {
                dp(18.0)
            } else {
                dp(14.0)
            };
            (dp(20.0) + dp(8.0) + text_w + pad_h * 2.0).round()
        })
        .collect();
    let sep_w = dp(13.0);
    let pad_x = dp(10.0);
    let h = dp(60.0);
    // Bar, Dock, Widgets, Wallpaper | Undo, Revert, Done (Lucid order).
    let tools_sum: f32 =
        tool_widths.iter().sum::<f32>() + tool_gap * (tool_widths.len().saturating_sub(1) as f32);
    let total = pad_x * 2.0 + lead_w + sep_w + tools_sum + sep_w;
    let w = total.min((screen_w - dp(16.0)).max(dp(240.0)));
    let x = ((screen_w - w) * 0.5).max(dp(8.0));
    let y = if bar_bottom {
        (top_clear + dp(20.0)).min((screen_h - h - dp(20.0)).max(dp(8.0)))
    } else {
        (screen_h - bottom_clear - dp(20.0) - h).max(dp(8.0))
    };
    let pill = Rect { x, y, w, h };
    let mut cursor = x + pad_x;
    let lead = Rect {
        x: cursor,
        y: y + dp(8.0),
        w: lead_w,
        h: h - dp(16.0),
    };
    cursor += lead_w + sep_w;
    let mut tools = Vec::new();
    let mut disabled = Vec::new();
    for (index, tool) in ToolbarTool::ALL.iter().enumerate() {
        if index == 4 {
            cursor += sep_w;
        }
        let tw = tool_widths[index];
        let rect = Rect {
            x: cursor,
            y: y + dp(8.0),
            w: tw,
            h: h - dp(16.0),
        };
        tools.push((*tool, rect));
        disabled.push(match tool {
            ToolbarTool::Undo => !can_undo,
            ToolbarTool::Revert => !changed,
            _ => false,
        });
        cursor += tw + tool_gap;
    }
    ToolbarLayout {
        pill,
        lead,
        tools,
        disabled,
    }
}

/// Reserved strips for menu clamping, in the order `[left, top, right,
/// bottom]` (Lucid's monitor `reserved`).
pub fn reserved_strips(
    scale: f32,
    bar_bottom: bool,
    bar_clear: f32,
    dock_reserve: f32,
) -> [f32; 4] {
    let _ = scale;
    if bar_bottom {
        [0.0, 0.0, 0.0, bar_clear.max(dock_reserve)]
    } else {
        [0.0, bar_clear, 0.0, dock_reserve]
    }
}

/// Computed widget-sheet geometry for one frame (hit-test and paint agree).
#[derive(Clone, Debug)]
pub struct MenuLayout {
    pub card: Rect,
    pub radius: f32,
    pub pad: f32,
    pub content_w: f32,
    pub content_h: f32,
    pub visible_h: f32,
    pub header_y: f32,
    pub style_tiles: Vec<(String, Rect, bool)>,
    pub tones: Vec<(Tone, Rect)>,
    pub zoom_buttons: Vec<(f32, Rect)>,
    pub full_width: Option<Rect>,
    pub reset_size: Option<Rect>,
    pub size_note: Option<Rect>,
    pub bools: Vec<(String, Rect, Rect)>,
    pub choices: Vec<(String, Vec<(String, Rect)>, Rect)>,
    pub screens: Vec<(String, Rect)>,
    pub duplicate: Rect,
    pub remove: Rect,
    pub lock_btn: Rect,
    pub close_btn: Rect,
    pub resizable: bool,
    pub bare: bool,
}

const ZOOM_STEPS: [f32; 4] = [0.75, 1.0, 1.25, 1.5];

/// Options-sheet layout for `inst` opened at screen `anchor`.
#[allow(clippy::too_many_arguments)]
pub fn menu_layout(
    inst: &WidgetInstance,
    anchor: (f32, f32),
    field_w: f32,
    field_h: f32,
    scale: f32,
    screens: &[String],
    primary_screen: &str,
    reveal: f32,
    scroll: f32,
) -> MenuLayout {
    let dp = |px: f32| (px * scale).round();
    let panel_w = dp(320.0);
    let edge = dp(8.0);
    let pad = dp(16.0);
    let body_w = (panel_w - pad * 2.0).max(1.0);
    let spacing = dp(18.0);
    let label_h = dp(18.0);
    let section_gap = dp(8.0);
    let bare = inst.kind.bare_variant(&inst.variant);
    let resizable = inst.kind.is_resizable_variant(&inst.variant);
    let options = inst.kind.options_for(&inst.variant);
    let bool_count = options.iter().filter(|option| option.is_bool()).count();
    let choice_count = options.iter().filter(|option| !option.is_bool()).count();
    let variants = inst.kind.variants();
    let show_style = variants.len() > 1;
    let show_colour = !bare;
    let show_options = !options.is_empty();
    let show_screens = screens.len() > 1;

    // Authored content height (Lucid Column of sections).
    let header_h = dp(44.0);
    let tile_w = (body_w - dp(12.0)) / 3.0;
    let tile_h = tile_w * 0.78 + dp(24.0);
    let style_rows = (variants.len() + 2) / 3;
    let style_h = if show_style {
        label_h
            + section_gap
            + style_rows as f32 * tile_h
            + (style_rows.saturating_sub(1)) as f32 * dp(6.0)
    } else {
        0.0
    };
    let colour_h = if show_colour {
        label_h + section_gap + dp(44.0) + dp(4.0) + dp(14.0)
    } else {
        0.0
    };
    let size_h = if resizable {
        label_h + section_gap + dp(18.0) + dp(8.0) + dp(32.0)
    } else {
        label_h + section_gap + dp(32.0)
    };
    let bools_h = if bool_count > 0 {
        bool_count as f32 * dp(50.0) + (bool_count.saturating_sub(1)) as f32 * dp(2.0)
    } else {
        0.0
    };
    let options_h = if show_options {
        label_h
            + section_gap
            + bools_h
            + choice_count as f32 * (dp(4.0) + dp(20.0) + dp(6.0) + dp(32.0))
    } else {
        0.0
    };
    let screens_h = if show_screens {
        label_h + section_gap + dp(32.0)
    } else {
        0.0
    };
    let footer_h = dp(40.0);
    let mut sections: Vec<f32> = vec![header_h];
    for (present, h) in [
        (show_style, style_h),
        (show_colour, colour_h),
        (true, size_h),
        (show_options, options_h),
        (show_screens, screens_h),
        (true, footer_h),
    ] {
        if present {
            sections.push(h);
        }
    }
    let content_h: f32 =
        sections.iter().sum::<f32>() + spacing * (sections.len().saturating_sub(1)) as f32;
    let full_h = (content_h + pad * 2.0).min((field_h - edge * 2.0).max(dp(120.0)));
    let height = full_h * (0.86 + 0.14 * reveal.clamp(0.0, 1.0));
    let to_right = anchor.0 + panel_w + edge <= field_w;
    let to_down = anchor.1 + full_h + edge <= field_h;
    let want_x = if to_right {
        anchor.0
    } else {
        anchor.0 - panel_w
    };
    let hi_x = (field_w - panel_w - edge).max(edge);
    let x = want_x.clamp(edge, hi_x);
    let want_y = if to_down { anchor.1 } else { anchor.1 - height };
    let hi_y = (field_h - height - edge).max(edge);
    let y = want_y.clamp(edge, hi_y);
    let card = Rect {
        x,
        y,
        w: panel_w,
        h: height,
    };
    let visible_h = (height - pad * 2.0).max(1.0);
    let max_scroll = (content_h - visible_h).max(0.0);
    let scroll = scroll.clamp(0.0, max_scroll);

    // Walk sections, shifting by scroll.
    let mut cursor = y + pad - scroll;
    let next_y = |cursor: &mut f32, h: f32| -> f32 {
        let top = *cursor;
        *cursor += h + spacing;
        top
    };
    let header_y = next_y(&mut cursor, header_h);
    let head_btn = dp(36.0);
    let lock_btn = Rect {
        x: x + panel_w - pad - head_btn * 2.0 - dp(2.0),
        y: header_y + (header_h - head_btn) * 0.5,
        w: head_btn,
        h: head_btn,
    };
    let close_btn = Rect {
        x: x + panel_w - pad - head_btn,
        y: lock_btn.y,
        w: head_btn,
        h: head_btn,
    };

    let mut style_tiles = Vec::new();
    if show_style {
        let top = next_y(&mut cursor, style_h) + label_h + section_gap;
        for (index, info) in variants.iter().enumerate() {
            let col = (index % 3) as f32;
            let row = (index / 3) as f32;
            let rect = Rect {
                x: x + pad + col * (tile_w + dp(6.0)),
                y: top + row * (tile_h + dp(6.0)),
                w: tile_w,
                h: tile_h,
            };
            style_tiles.push((info.id.to_string(), rect, info.id == inst.variant));
        }
    }
    let mut tones = Vec::new();
    if show_colour {
        let top = next_y(&mut cursor, colour_h) + label_h + section_gap;
        let keys = [
            Tone::Auto,
            Tone::Surface,
            Tone::Primary,
            Tone::Secondary,
            Tone::Tertiary,
        ];
        let gap = (body_w - 5.0 * dp(44.0)) / 4.0;
        for (index, tone) in keys.iter().enumerate() {
            let rect = Rect {
                x: x + pad + index as f32 * (dp(44.0) + gap),
                y: top,
                w: dp(44.0),
                h: dp(44.0) + dp(4.0) + dp(14.0),
            };
            tones.push((*tone, rect));
        }
    }
    let size_top = next_y(&mut cursor, size_h) + label_h + section_gap;
    let mut zoom_buttons = Vec::new();
    let mut full_width = None;
    let mut reset_size = None;
    let mut size_note = None;
    if resizable {
        size_note = Some(Rect {
            x: x + pad,
            y: size_top,
            w: body_w,
            h: dp(18.0),
        });
        let btn_y = size_top + dp(18.0) + dp(8.0);
        let fw_w = dp(128.0);
        full_width = Some(Rect {
            x: x + pad,
            y: btn_y,
            w: fw_w,
            h: dp(32.0),
        });
        reset_size = Some(Rect {
            x: x + pad + fw_w + dp(8.0),
            y: btn_y,
            w: dp(92.0),
            h: dp(32.0),
        });
    } else {
        let bw = body_w / 4.0;
        for (index, zoom) in ZOOM_STEPS.iter().enumerate() {
            zoom_buttons.push((
                *zoom,
                Rect {
                    x: x + pad + index as f32 * bw,
                    y: size_top,
                    w: bw,
                    h: dp(32.0),
                },
            ));
        }
    }
    let mut bools = Vec::new();
    let mut choices: Vec<(String, Vec<(String, Rect)>, Rect)> = Vec::new();
    if show_options {
        let mut opt_cursor = next_y(&mut cursor, options_h) + label_h + section_gap;
        for option in options.iter().filter(|option| option.is_bool()) {
            let row = Rect {
                x: x + pad,
                y: opt_cursor,
                w: body_w,
                h: dp(50.0),
            };
            let switch = Rect {
                x: row.right() - dp(12.0) - dp(52.0),
                y: row.y + (row.h - dp(32.0)) * 0.5,
                w: dp(52.0),
                h: dp(32.0),
            };
            bools.push((option.key.to_string(), row, switch));
            opt_cursor += dp(50.0) + dp(2.0);
        }
        if bool_count > 0 && (opt_cursor - dp(2.0)) > 0.0 {
            // Last bool row spacing is swallowed by the next section top.
            opt_cursor -= dp(2.0);
        }
        for option in options.iter().filter(|option| !option.is_bool()) {
            opt_cursor += dp(4.0);
            let label = Rect {
                x: x + pad,
                y: opt_cursor,
                w: body_w,
                h: dp(20.0),
            };
            opt_cursor += dp(20.0) + dp(6.0);
            let picks = option.choices.unwrap_or(&[]);
            let bw = body_w / (picks.len().max(1)) as f32;
            let rects = picks
                .iter()
                .enumerate()
                .map(|(index, choice)| {
                    (
                        choice.key.to_string(),
                        Rect {
                            x: x + pad + index as f32 * bw,
                            y: opt_cursor,
                            w: bw,
                            h: dp(32.0),
                        },
                    )
                })
                .collect();
            choices.push((option.key.to_string(), rects, label));
            opt_cursor += dp(32.0);
        }
    }
    let mut screen_rects = Vec::new();
    if show_screens {
        let top = next_y(&mut cursor, screens_h) + label_h + section_gap;
        let bw = body_w / screens.len().max(1) as f32;
        for (index, name) in screens.iter().enumerate() {
            let label = if name.is_empty() {
                primary_screen.to_string()
            } else {
                name.clone()
            };
            screen_rects.push((
                name.clone(),
                Rect {
                    x: x + pad + index as f32 * bw,
                    y: top,
                    w: bw,
                    h: dp(32.0),
                },
            ));
            let _ = label;
        }
    }
    let foot_top = next_y(&mut cursor, footer_h);
    let btn_w = (body_w - dp(8.0)) * 0.5;
    let duplicate = Rect {
        x: x + pad,
        y: foot_top,
        w: btn_w,
        h: footer_h,
    };
    let remove = Rect {
        x: x + pad + btn_w + dp(8.0),
        y: foot_top,
        w: btn_w,
        h: footer_h,
    };

    MenuLayout {
        card,
        radius: dp(28.0),
        pad,
        content_w: body_w,
        content_h,
        visible_h,
        header_y,
        style_tiles,
        tones,
        zoom_buttons,
        full_width,
        reset_size,
        size_note,
        bools,
        choices,
        screens: screen_rects,
        duplicate,
        remove,
        lock_btn,
        close_btn,
        resizable,
        bare,
    }
}

/// Hit at a point inside a computed menu layout.
pub fn menu_hit(layout: &MenuLayout, x: f32, y: f32) -> Option<MenuHit> {
    if layout.close_btn.contains(x, y) {
        return Some(MenuHit::Close);
    }
    if layout.lock_btn.contains(x, y) {
        return Some(MenuHit::Lock);
    }
    for (id, rect, _) in &layout.style_tiles {
        if rect.contains(x, y) {
            return Some(MenuHit::Variant(id.clone()));
        }
    }
    for (tone, rect) in &layout.tones {
        if rect.contains(x, y) {
            return Some(MenuHit::Tone(*tone));
        }
    }
    for (zoom, rect) in &layout.zoom_buttons {
        if rect.contains(x, y) {
            return Some(MenuHit::Zoom(*zoom));
        }
    }
    if layout.full_width.is_some_and(|rect| rect.contains(x, y)) {
        return Some(MenuHit::FullWidth);
    }
    if layout.reset_size.is_some_and(|rect| rect.contains(x, y)) {
        return Some(MenuHit::ResetSize);
    }
    for (key, row, switch) in &layout.bools {
        if switch.contains(x, y) || row.contains(x, y) {
            return Some(MenuHit::Bool(key.clone()));
        }
    }
    for (key, picks, _) in &layout.choices {
        for (value, rect) in picks {
            if rect.contains(x, y) {
                return Some(MenuHit::Choice(key.clone(), value.clone()));
            }
        }
    }
    for (name, rect) in &layout.screens {
        if rect.contains(x, y) {
            return Some(MenuHit::Screen(name.clone()));
        }
    }
    if layout.duplicate.contains(x, y) {
        return Some(MenuHit::Duplicate);
    }
    if layout.remove.contains(x, y) {
        return Some(MenuHit::Remove);
    }
    None
}

/// Every activatable target in reading order, with its rect (keyboard
/// navigation walks this list; the pointer path uses `menu_hit`).
pub fn menu_hits(layout: &MenuLayout) -> Vec<(MenuHit, Rect)> {
    let mut hits = Vec::new();
    hits.push((MenuHit::Lock, layout.lock_btn));
    hits.push((MenuHit::Close, layout.close_btn));
    for (id, rect, _) in &layout.style_tiles {
        hits.push((MenuHit::Variant(id.clone()), *rect));
    }
    for (tone, rect) in &layout.tones {
        hits.push((MenuHit::Tone(*tone), *rect));
    }
    for (zoom, rect) in &layout.zoom_buttons {
        hits.push((MenuHit::Zoom(*zoom), *rect));
    }
    if let Some(rect) = layout.full_width {
        hits.push((MenuHit::FullWidth, rect));
    }
    if let Some(rect) = layout.reset_size {
        hits.push((MenuHit::ResetSize, rect));
    }
    for (key, row, _) in &layout.bools {
        hits.push((MenuHit::Bool(key.clone()), *row));
    }
    for (key, picks, _) in &layout.choices {
        for (value, rect) in picks {
            hits.push((MenuHit::Choice(key.clone(), value.clone()), *rect));
        }
    }
    for (name, rect) in &layout.screens {
        hits.push((MenuHit::Screen(name.clone()), *rect));
    }
    hits.push((MenuHit::Duplicate, layout.duplicate));
    hits.push((MenuHit::Remove, layout.remove));
    hits
}

/// Computed panel geometry for one frame.
#[derive(Clone, Debug)]
pub struct PanelLayout {
    pub sheet: Rect,
    pub radius: f32,
    pub pad: f32,
    pub inner_w: f32,
    pub sheet_w: f32,
    pub close_btn: Rect,
    pub search: Rect,
    pub tabs: Vec<(PanelTab, Rect)>,
    pub foot_h: f32,
    pub settings_btn: Rect,
    pub done_btn: Rect,
    /// Scrollable panes area (between tabs and foot).
    pub panes: Rect,
    /// Pane scrollbar track (hit area along the panes' right edge).
    pub scrollbar: Rect,
    pub content_h: f32,
    pub tile_w: f32,
    pub tile_h: f32,
    /// Gallery tiles with scroll applied, `(kind, variant, rect)`.
    pub tiles: Vec<(WidgetKind, String, Rect)>,
    /// Category chips with horizontal scroll applied.
    pub chips: Vec<(String, Rect)>,
    /// Placed rows `(uid, row, lock, remove)`.
    pub rows: Vec<(String, Rect, Rect, Rect)>,
    pub remove_all: Option<Rect>,
    /// Behaviour rows `(pref key, row, switch)`.
    pub behaviors: Vec<(String, Rect, Rect)>,
    /// Layouts tab tiles `(preset id, rect)`; empty outside the tab.
    pub layouts: Vec<(String, Rect)>,
    pub layout_last: Option<Rect>,
    pub layout_save: Option<Rect>,
    /// Delete-confirmation bar (layouts tab, while a saved layout is doomed).
    pub layout_confirm: Option<Rect>,
    pub tile_gap: f32,
}

pub const PANEL_BEHAVIORS: [(&'static str, &'static str, &'static str); 4] = [
    (
        "widgetsSnap",
        "Snap while dragging",
        "Catch on edges, centres and each other",
    ),
    (
        "widgetsPinAll",
        "Pin everything",
        "Nothing moves until you turn this off",
    ),
    (
        "widgetsAbove",
        "Keep above windows",
        "Float over everything, not just the desktop",
    ),
    (
        "widgetsHideFullscreen",
        "Hide for fullscreen windows",
        "Step aside while something runs fullscreen",
    ),
];

/// Panel sheet geometry (position follows reveal; content follows tab,
/// query, category and scroll).
#[allow(clippy::too_many_arguments)]
pub fn panel_layout(
    panel: &PanelState,
    board: &WidgetBoard,
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    primary_screen: &str,
) -> PanelLayout {
    let dp = |px: f32| (px * scale).round();
    let edge = dp(12.0);
    let pad = dp(20.0);
    let sheet_w = dp(452.0).min((screen_w - edge * 2.0).max(dp(200.0)));
    let top_y = edge + panel.top_inset;
    let bot_gap = edge + panel.bottom_inset;
    let sheet_h = (screen_h - top_y - bot_gap).max(1.0);
    let reveal = panel.reveal.value.clamp(0.0, 1.0);
    let x = edge - (1.0 - reveal) * (sheet_w + edge + dp(24.0));
    let sheet = Rect {
        x,
        y: top_y,
        w: sheet_w,
        h: sheet_h,
    };
    let inner_w = (sheet_w - pad * 2.0).max(1.0);
    let tiles_x = sheet.x + pad;
    // Header (48): cookie mark, titles, close.
    let close_btn = Rect {
        x: sheet.right() - pad - dp(40.0),
        y: sheet.y + pad + dp(4.0),
        w: dp(40.0),
        h: dp(40.0),
    };
    let search_y = sheet.y + pad + dp(48.0) + dp(14.0);
    let search = Rect {
        x: tiles_x,
        y: search_y,
        w: inner_w,
        h: dp(48.0),
    };
    let tabs_y = search.bottom() + dp(6.0);
    let tab_w = inner_w / 3.0;
    let tabs = vec![
        (
            PanelTab::Add,
            Rect {
                x: tiles_x,
                y: tabs_y,
                w: tab_w,
                h: dp(36.0),
            },
        ),
        (
            PanelTab::Placed,
            Rect {
                x: tiles_x + tab_w,
                y: tabs_y,
                w: tab_w,
                h: dp(36.0),
            },
        ),
        (
            PanelTab::Layouts,
            Rect {
                x: tiles_x + tab_w * 2.0,
                y: tabs_y,
                w: tab_w,
                h: dp(36.0),
            },
        ),
    ];
    let foot_h = dp(68.0);
    let panes = Rect {
        x: sheet.x,
        y: tabs_y + dp(36.0),
        w: sheet_w,
        h: (sheet.bottom() - foot_h - (tabs_y + dp(36.0))).max(1.0),
    };
    let scrollbar = Rect {
        x: sheet.right() - dp(28.0),
        y: panes.y + dp(8.0),
        w: dp(16.0),
        h: (panes.h - dp(16.0)).max(1.0),
    };
    let settings_btn = Rect {
        x: sheet.x + pad - dp(6.0),
        y: sheet.bottom() - foot_h + dp(14.0),
        w: dp(128.0),
        h: dp(40.0),
    };
    let done_btn = Rect {
        x: sheet.right() - pad - dp(108.0),
        y: settings_btn.y,
        w: dp(108.0),
        h: dp(40.0),
    };
    let tile_w = ((inner_w - dp(10.0)) / 2.0).floor().max(dp(80.0));
    // 190dp: 10dp inset + 106dp preview stage + name + up to two blurb
    // lines, with the last line's box still inside the card. (178 clipped
    // the second blurb line over the card's bottom edge.)
    let tile_h = dp(190.0);
    let tile_gap = dp(10.0);

    let mut tiles = Vec::new();
    let mut chips = Vec::new();
    let mut rows = Vec::new();
    let mut behaviors = Vec::new();
    let mut layouts = Vec::new();
    let mut layout_last = None;
    let mut layout_save = None;
    let mut remove_all = None;
    let layout_confirm = if panel.tab == PanelTab::Layouts && panel.doomed.is_some() {
        Some(Rect {
            x: tiles_x,
            y: sheet.bottom() - foot_h - dp(64.0),
            w: inner_w,
            h: dp(56.0),
        })
    } else {
        None
    };
    let content_h: f32;

    match panel.tab {
        PanelTab::Add => {
            // Chips row (horizontal scroll).
            let chip_y = panes.y + dp(14.0);
            let mut chip_x = tiles_x - panel.chip_scroll;
            let mut chip_entries: Vec<(String, f32)> = vec![("all".to_string(), dp(52.0))];
            for kind in WidgetKind::ALL {
                chip_entries.push((
                    kind.as_str().to_string(),
                    dp(30.0) + kind.display_name().chars().count() as f32 * dp(7.5),
                ));
            }
            for (id, w) in chip_entries {
                let rect = Rect {
                    x: chip_x,
                    y: chip_y,
                    w,
                    h: dp(32.0),
                };
                // Keep chips strictly inside the panel's inner horizontal bounds.
                if rect.x >= tiles_x - 0.5 && rect.right() <= tiles_x + inner_w + 0.5 {
                    chips.push((id, rect));
                }
                chip_x += w + dp(6.0);
            }
            // Gallery groups.
            let mut cursor = chip_y + dp(32.0) + dp(10.0) + dp(8.0);
            let query = panel.query.as_str();
            for kind in WidgetKind::ALL {
                if panel.category.is_some_and(|cat| cat != kind) {
                    continue;
                }
                let shown: Vec<_> = kind
                    .variants()
                    .iter()
                    .filter(|variant| {
                        query.is_empty() || variant_matches_query(kind, variant, query)
                    })
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                cursor += dp(22.0) + dp(10.0);
                for (index, variant) in shown.iter().enumerate() {
                    let col = (index % 2) as f32;
                    let row = (index / 2) as f32;
                    let rect = Rect {
                        x: tiles_x + col * (tile_w + tile_gap),
                        y: cursor - panel.scroll + row * (tile_h + tile_gap),
                        w: tile_w,
                        h: tile_h,
                    };
                    tiles.push((kind, variant.id.to_string(), rect));
                }
                let rows_n = (shown.len() + 1) / 2;
                cursor += rows_n as f32 * tile_h
                    + (rows_n.saturating_sub(1)) as f32 * tile_gap
                    + dp(22.0);
            }
            content_h = (cursor - panes.y).max(panes.h);
            let _ = primary_screen;
        }
        PanelTab::Placed => {
            let mut cursor = panes.y + dp(14.0);
            let live: Vec<&WidgetInstance> = board
                .instances
                .iter()
                .filter(|inst| query_matches(inst, &panel.query))
                .collect();
            if !live.is_empty() {
                remove_all = Some(Rect {
                    x: sheet.right() - pad - dp(120.0),
                    y: cursor,
                    w: dp(120.0),
                    h: dp(36.0),
                });
                cursor += dp(36.0) + dp(18.0);
                let total = live.len();
                for (index, inst) in live.iter().enumerate() {
                    let _ = (index, total);
                    let row = Rect {
                        x: tiles_x,
                        y: cursor - panel.scroll,
                        w: inner_w,
                        h: dp(64.0),
                    };
                    let lock = Rect {
                        x: row.right() - dp(8.0) - dp(40.0) - dp(36.0) - dp(2.0),
                        y: row.y + dp(16.0),
                        w: dp(36.0),
                        h: dp(32.0),
                    };
                    let remove = Rect {
                        x: row.right() - dp(8.0) - dp(36.0),
                        y: row.y + dp(16.0),
                        w: dp(36.0),
                        h: dp(32.0),
                    };
                    rows.push((inst.uid.clone(), row, lock, remove));
                    cursor += dp(64.0) + dp(2.0);
                }
                if !rows.is_empty() {
                    cursor -= dp(2.0);
                }
                cursor += dp(18.0);
            }
            cursor += dp(22.0) + dp(8.0);
            for (key, _, _) in PANEL_BEHAVIORS {
                let row = Rect {
                    x: tiles_x,
                    y: cursor - panel.scroll,
                    w: inner_w,
                    h: dp(60.0),
                };
                let switch = Rect {
                    x: row.right() - dp(12.0) - dp(52.0),
                    y: row.y + (row.h - dp(32.0)) * 0.5,
                    w: dp(52.0),
                    h: dp(32.0),
                };
                behaviors.push((key.to_string(), row, switch));
                cursor += dp(60.0) + dp(2.0);
            }
            content_h = (cursor - panes.y).max(panes.h);
        }
        PanelTab::Layouts => {
            let mut cursor = panes.y + dp(14.0);
            cursor += dp(22.0) + dp(12.0);
            let tile_h2 = tile_w * 0.62 + dp(44.0);
            let mut slot = 0usize;
            let place = |slot: &mut usize, cursor_top: f32| -> Rect {
                let col = (*slot % 2) as f32;
                let row = (*slot / 2) as f32;
                *slot += 1;
                Rect {
                    x: tiles_x + col * (tile_w + tile_gap),
                    y: cursor_top + row * (tile_h2 + tile_gap),
                    w: tile_w,
                    h: tile_h2,
                }
            };
            if panel.query.is_empty() {
                layout_save = Some(place(&mut slot, cursor - panel.scroll));
            }
            if can_restore(board) && panel.query.is_empty() {
                layout_last = Some(place(&mut slot, cursor - panel.scroll));
            }
            for preset in user_presets(board) {
                if !panel.query.is_empty()
                    && !preset.name.to_ascii_lowercase().contains(&panel.query)
                {
                    continue;
                }
                let rect = place(&mut slot, cursor - panel.scroll);
                layouts.push((preset.id.clone(), rect));
            }
            for preset in builtin_presets() {
                if !panel.query.is_empty()
                    && !preset.name.to_ascii_lowercase().contains(&panel.query)
                    && !preset.blurb.to_ascii_lowercase().contains(&panel.query)
                {
                    continue;
                }
                let rect = place(&mut slot, cursor - panel.scroll);
                layouts.push((preset.id.to_string(), rect));
            }
            let rows_n = (slot + 1) / 2;
            cursor +=
                rows_n as f32 * tile_h2 + (rows_n.saturating_sub(1)) as f32 * tile_gap + dp(34.0);
            content_h = (cursor - panes.y).max(panes.h);
        }
    }

    PanelLayout {
        sheet,
        radius: dp(28.0),
        pad,
        inner_w,
        sheet_w,
        close_btn,
        search,
        tabs,
        foot_h,
        settings_btn,
        done_btn,
        panes,
        scrollbar,
        content_h,
        tile_w,
        tile_h,
        tiles,
        chips,
        rows,
        remove_all,
        behaviors,
        layouts,
        layout_last,
        layout_save,
        layout_confirm,
        tile_gap,
    }
}

fn query_matches(inst: &WidgetInstance, query: &str) -> bool {
    // Lucid `PanelRow.visible` / `cardMatches`: the row's own face must
    // match (the variant haystack already carries the kind's keywords).
    variant_matches_query(inst.kind, &inst.kind.variant_info(&inst.variant), query)
}

/// Whether the stashed last layout can come back (Lucid `canRestore`).
pub fn can_restore(board: &WidgetBoard) -> bool {
    !board.last.is_empty() && (!board.preset.is_empty() || board.instances.is_empty())
}

/// One saved user layout as the panel lists it.
#[derive(Clone, Debug)]
pub struct UserPreset {
    pub id: String,
    pub name: String,
    pub saved_ms: i64,
}

/// User presets from the board's `saved` entries (Lucid shape).
pub fn user_presets(board: &WidgetBoard) -> Vec<UserPreset> {
    board
        .saved
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?.to_string();
            if id.is_empty() {
                return None;
            }
            Some(UserPreset {
                name: entry
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Layout")
                    .to_string(),
                saved_ms: entry
                    .get("saved")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
                id,
            })
        })
        .collect()
}

/// One card of a preset/layout entry.
#[derive(Clone, Debug)]
pub struct PresetCard {
    pub kind: WidgetKind,
    pub variant: String,
    pub wx: f32,
    pub wy: f32,
    pub bw: f32,
    pub bh: f32,
    pub zoom: f32,
    pub pinned: bool,
    pub opts: serde_json::Value,
    pub stretch: bool,
}

/// Reads preset cards from a Lucid-shaped entry list. Unknown kinds are
/// skipped so foreign boards degrade gracefully.
pub fn preset_cards(entries: &[serde_json::Value]) -> Vec<PresetCard> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(kind) = entry
            .get("type")
            .and_then(serde_json::Value::as_str)
            .and_then(WidgetKind::parse)
        else {
            continue;
        };
        let variant = entry
            .get("variant")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| kind.default_variant())
            .to_string();
        let variant = if kind.supports_variant(&variant) {
            variant
        } else {
            kind.default_variant().to_string()
        };
        let num = |key: &str, fallback: f32| {
            entry
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .filter(|value| value.is_finite())
                .map_or(fallback, |value| value as f32)
        };
        let (def_w, def_h) = kind.default_size(&variant);
        out.push(PresetCard {
            kind,
            variant,
            wx: num("wx", num("x", 0.0)),
            wy: num("wy", num("y", 0.0)),
            bw: num("bw", num("w", def_w)),
            bh: num("bh", num("h", def_h)),
            zoom: num("zoom", 1.0),
            pinned: entry
                .get("pinned")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            opts: entry
                .get("opts")
                .cloned()
                .unwrap_or(serde_json::Value::Object(Default::default())),
            stretch: entry
                .get("stretch")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        });
    }
    out
}

/// Snapshot of the primary-screen cards as preset entries.
pub fn snapshot_cards(board: &WidgetBoard, primary_screen: &str) -> Vec<serde_json::Value> {
    board
        .instances
        .iter()
        .filter(|inst| inst.screen_name.is_empty() || inst.screen_name == primary_screen)
        .map(|inst| {
            serde_json::json!({
                "type": inst.kind.as_str(),
                "variant": inst.variant,
                "x": inst.wx,
                "y": inst.wy,
                "w": inst.bw,
                "h": inst.bh,
                "zoom": inst.zoom,
                "pinned": inst.pinned,
                "opts": inst.opts.to_value(inst.kind),
            })
        })
        .collect()
}

/// A built-in layout the panel offers. Only layouts made entirely of
/// kinds Bwliss paints are listed; the rest of Lucid's catalogue preset
/// list is a documented gap.
#[derive(Clone, Copy, Debug)]
pub struct BuiltinPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub cards: &'static [BuiltinCard],
}

#[derive(Clone, Copy, Debug)]
pub struct BuiltinCard {
    pub kind: WidgetKind,
    pub variant: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub zoom: f32,
    pub pinned: bool,
    pub stretch: bool,
}

const FOOT_BARS: BuiltinCard = BuiltinCard {
    kind: WidgetKind::Visualiser,
    variant: "bars",
    x: 0.0,
    y: 940.0,
    w: 1920.0,
    h: 140.0,
    zoom: 1.0,
    pinned: true,
    stretch: true,
};

const MINIMAL_CARDS: &[BuiltinCard] = &[
    FOOT_BARS,
    BuiltinCard {
        kind: WidgetKind::Clock,
        variant: "minimal",
        x: 56.0,
        y: 756.0,
        w: 0.0,
        h: 0.0,
        zoom: 1.75,
        pinned: false,
        stretch: false,
    },
];

const STUDIO_CARDS: &[BuiltinCard] = &[
    BuiltinCard {
        kind: WidgetKind::Visualiser,
        variant: "wave",
        x: 422.0,
        y: 930.0,
        w: 1498.0,
        h: 150.0,
        zoom: 1.0,
        pinned: true,
        stretch: true,
    },
    BuiltinCard {
        kind: WidgetKind::Media,
        variant: "art",
        x: 40.0,
        y: 674.0,
        w: 0.0,
        h: 0.0,
        zoom: 1.5,
        pinned: false,
        stretch: false,
    },
];

pub fn builtin_presets() -> Vec<BuiltinPreset> {
    vec![
        BuiltinPreset {
            id: "minimal",
            name: "Minimal",
            blurb: "Just the time on the wallpaper, and the music along the bottom.",
            cards: MINIMAL_CARDS,
        },
        BuiltinPreset {
            id: "studio",
            name: "Studio",
            blurb: "Big cover art, and the sound as one flowing wave beside it.",
            cards: STUDIO_CARDS,
        },
    ]
}

pub fn builtin_preset(id: &str) -> Option<BuiltinPreset> {
    builtin_presets().into_iter().find(|preset| preset.id == id)
}

/// Saved-layout entry for the board's `saved` list.
pub fn make_user_preset(
    id: &str,
    name: &str,
    saved_ms: i64,
    cards: Vec<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "name": name,
        "saved": saved_ms,
        "cards": cards,
    })
}

/// Cards a preset carries that hold user content (Lucid holds them back in
/// the stash rather than deleting them with the layout).
pub fn holds_content(inst: &WidgetInstance) -> bool {
    match inst.kind {
        WidgetKind::Github => !inst.opts.user.trim().is_empty(),
        WidgetKind::Notes => !inst.opts.note_text.trim().is_empty(),
        WidgetKind::Todo => !inst.opts.todo_items.is_empty(),
        _ => false,
    }
}

/// Instance-shaped stash entry for a card a preset took off.
pub fn stash_entry(inst: &WidgetInstance) -> serde_json::Value {
    serde_json::json!({
        "uid": inst.uid,
        "type": inst.kind.as_str(),
        "variant": inst.variant,
        "wx": inst.wx,
        "wy": inst.wy,
        "bw": inst.bw,
        "bh": inst.bh,
        "zoom": inst.zoom,
        "pinned": inst.pinned,
        "zOrder": inst.z_order,
        "screenName": inst.screen_name,
        "opts": inst.opts.to_value(inst.kind),
    })
}

/// Applies a preset/layout to the primary screen: stashes held-content
/// cards, removes the rest, then places the preset cards. Returns the
/// number of cards placed. Board coordinates are Lucid's 1920 canvas, so
/// preset `x`/`y` land directly (stretch cards fill the board width).
pub fn apply_layout(
    board: &mut WidgetBoard,
    cards: &[PresetCard],
    primary_screen: &str,
    board_w: f32,
) -> usize {
    let mut stash_add: Vec<serde_json::Value> = Vec::new();
    let mut remove: Vec<String> = Vec::new();
    for inst in &board.instances {
        let on_primary = inst.screen_name.is_empty() || inst.screen_name == primary_screen;
        if !on_primary {
            continue;
        }
        if holds_content(inst) {
            stash_add.push(stash_entry(inst));
        }
        remove.push(inst.uid.clone());
    }
    for uid in &remove {
        board.remove_widget(uid);
    }
    board.stash.extend(stash_add);
    let mut placed = 0;
    for card in cards {
        let (fresh_w, fresh_h) = card.kind.fresh_size(&card.variant, board.laid_scale);
        let bw = if card.stretch && card.bw > 0.0 {
            (board_w / card.zoom.max(0.01)).max(1.0)
        } else if card.bw > 0.0 {
            card.bw
        } else {
            fresh_w
        };
        let bh = if card.bh > 0.0 { card.bh } else { fresh_h };
        let Some(uid) = board.add_widget(card.kind, &card.variant, card.wx, card.wy, "") else {
            continue;
        };
        board.set_size(&uid, bw, bh);
        board.set_position(&uid, card.wx, card.wy);
        board.set_zoom(&uid, card.zoom);
        board.set_pinned(&uid, card.pinned);
        // Merge preset options over defaults, key by key.
        let keys = [
            "tone",
            "showMonthName",
            "showCpu",
            "showRam",
            "showDisk",
            "showTemp",
            "showGpu",
            "interval",
            "artTint",
            "showProgress",
            "scroll",
            "density",
            "tint",
            "frost",
            "rounded",
            "flip",
            "idleFade",
            "hourMode",
            "seconds",
            "dot",
            "showDate",
            "shape",
            "zones",
            "months",
            "user",
            "span",
            "showTime",
            "warnLow",
            "set",
            "showFans",
            "showControls",
            "units",
            "showAddress",
            "card",
            "outline",
            "lines",
            "order",
            "gameModeOnLaunch",
            "start",
            "hideDone",
            "showHex",
            "showShare",
            "showRing",
            "showClipboard",
            "showBrowse",
            "presets",
            "source",
            "every",
        ];
        for key in keys {
            let Some(value) = card.opts.get(key) else {
                continue;
            };
            let text = match value {
                serde_json::Value::Bool(flag) => flag.to_string(),
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Number(number) => number.to_string(),
                _ => continue,
            };
            board.set_option(&uid, key, &text);
        }
        placed += 1;
    }
    placed
}

/// Bounded text for preset/uid-ish strings coming from saved boards.
pub fn preset_text(value: &str, max: usize) -> String {
    bounded_text(value, max)
}

/// Computed empty-desktop menu geometry.
#[derive(Clone, Debug)]
pub struct DesktopLayout {
    pub card: Rect,
    pub radius: f32,
    pub rows: Vec<Rect>,
    pub pad: f32,
}

pub fn desktop_layout(
    state: &DesktopMenuState,
    field_w: f32,
    field_h: f32,
    scale: f32,
    reserved: [f32; 4],
) -> DesktopLayout {
    let dp = |px: f32| (px * scale).round();
    let edge = dp(10.0);
    let gap = dp(10.0);
    let _ = gap;
    let pad = dp(6.0);
    let row_h = dp(38.0);
    let divider_h = dp(9.0);
    let min_w = dp(200.0);
    let max_w = dp(300.0);
    let label_size = (12.5 * scale).round().max(10.0);
    let want = state
        .rows
        .iter()
        .map(|row| {
            dp(10.0)
                + dp(20.0)
                + dp(12.0)
                + row.label.chars().count() as f32 * label_size * 0.58
                + dp(16.0)
                + pad * 2.0
        })
        .fold(min_w, f32::max);
    let cw = want
        .clamp(min_w, max_w)
        .min((field_w - edge * 2.0).max(dp(160.0)));
    let ch: f32 = state
        .rows
        .iter()
        .map(|row| row_h + if row.divider { divider_h } else { 0.0 })
        .sum::<f32>()
        + pad * 2.0;
    let min_x = edge + reserved[0];
    let min_y = edge + reserved[1];
    let max_x = field_w - edge - reserved[2];
    let max_y = field_h - edge - reserved[3];
    let flip_x = state.anchor.0 + cw > max_x;
    let flip_y = state.anchor.1 + ch > max_y;
    let x = (if flip_x {
        state.anchor.0 - cw
    } else {
        state.anchor.0
    })
    .clamp(min_x, (max_x - cw).max(min_x));
    let y = (if flip_y {
        state.anchor.1 - ch
    } else {
        min_y.max(state.anchor.1.min(max_y - ch))
    })
    .clamp(min_y, (max_y - ch).max(min_y));
    let card = Rect { x, y, w: cw, h: ch };
    let mut rows = Vec::with_capacity(state.rows.len());
    let mut cursor = y + pad;
    for row in &state.rows {
        if row.divider {
            cursor += divider_h;
        }
        rows.push(Rect {
            x: x + pad,
            y: cursor,
            w: cw - pad * 2.0,
            h: row_h,
        });
        cursor += row_h;
    }
    DesktopLayout {
        card,
        radius: dp(16.0),
        rows,
        pad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::widgets::WidgetOptions;

    fn inst(kind: WidgetKind, variant: &str) -> WidgetInstance {
        WidgetInstance {
            uid: "w1".to_string(),
            kind,
            variant: variant.to_string(),
            wx: 0.0,
            wy: 0.0,
            bw: 300.0,
            bh: 200.0,
            zoom: 1.0,
            z_order: 1,
            pinned: false,
            screen_name: String::new(),
            opts: WidgetOptions::default(),
        }
    }

    #[test]
    fn menu_flips_and_clamps_on_screen() {
        let card = inst(WidgetKind::Clock, "stack");
        // Bottom-right anchor: sheet flips left/up, stays on screen.
        let layout = menu_layout(
            &card,
            (1800.0, 1000.0),
            1920.0,
            1080.0,
            1.0,
            &["DP-1".into()],
            "DP-1",
            1.0,
            0.0,
        );
        assert!(layout.card.right() <= 1920.0 - 8.0 + 0.01);
        assert!(layout.card.bottom() <= 1080.0 - 8.0 + 0.01);
        assert!(layout.card.x < 1800.0);
        // Top-left anchor: sheet hangs down-right of the click.
        let layout = menu_layout(
            &card,
            (10.0, 10.0),
            1920.0,
            1080.0,
            1.0,
            &["DP-1".into()],
            "DP-1",
            1.0,
            0.0,
        );
        assert_eq!(layout.card.x, 10.0);
        assert_eq!(layout.card.y, 10.0);
        assert!(!layout.style_tiles.is_empty());
        assert!(layout.tones.len() == 5);
    }

    #[test]
    fn menu_sections_follow_kind() {
        // Bare glance line: no Colour, no options.
        let glance = inst(WidgetKind::Glance, "line");
        let layout = menu_layout(
            &glance,
            (100.0, 100.0),
            1920.0,
            1080.0,
            1.0,
            &["DP-1".into()],
            "DP-1",
            1.0,
            0.0,
        );
        assert!(glance.kind.bare_variant("line"));
        assert!(layout.tones.is_empty());
        assert!(layout.bools.is_empty() && layout.choices.is_empty());
        assert_eq!(layout.zoom_buttons.len(), 4);
        // Visualiser: resizable size section instead of zoom steps.
        let vis = inst(WidgetKind::Visualiser, "bars");
        let layout = menu_layout(
            &vis,
            (100.0, 100.0),
            1920.0,
            1080.0,
            1.0,
            &["DP-1".into()],
            "DP-1",
            1.0,
            0.0,
        );
        assert!(layout.zoom_buttons.is_empty());
        assert!(layout.full_width.is_some() && layout.reset_size.is_some());
        assert!(!layout.bools.is_empty());
        // Hit-testing agrees with painted rects.
        let (key, row, _) = &layout.bools[0];
        assert_eq!(
            menu_hit(&layout, row.cx(), row.cy()),
            Some(MenuHit::Bool(key.clone()))
        );
        assert_eq!(
            menu_hit(&layout, layout.remove.cx(), layout.remove.cy()),
            Some(MenuHit::Remove)
        );
        assert_eq!(
            menu_hit(&layout, layout.close_btn.cx(), layout.close_btn.cy()),
            Some(MenuHit::Close)
        );
    }

    #[test]
    fn panel_layout_tracks_tabs_and_scroll() {
        let mut panel = PanelState::default();
        panel.open = true;
        panel.reveal.snap_to(1.0);
        let board = WidgetBoard::default();
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert_eq!(layout.sheet.x, 12.0);
        assert_eq!(layout.sheet.y, 12.0);
        assert!(!layout.tiles.is_empty());
        assert!(!layout.chips.is_empty());
        assert!(layout.behaviors.is_empty());
        panel.tab = PanelTab::Placed;
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert_eq!(layout.behaviors.len(), 4);
        panel.tab = PanelTab::Add;
        // Closed reveal slides the sheet off the left edge.
        panel.reveal.snap_to(0.0);
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert!(layout.sheet.right() <= 12.0 + 1.0);
        // Search filters tiles.
        panel.reveal.snap_to(1.0);
        panel.query = "banana".to_string();
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert!(layout.tiles.is_empty());
        // Category filter keeps one kind.
        panel.query.clear();
        panel.category = Some(WidgetKind::Clock);
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert!(!layout.tiles.is_empty());
        assert!(layout
            .tiles
            .iter()
            .all(|(kind, _, _)| *kind == WidgetKind::Clock));
    }

    #[test]
    fn desktop_menu_layout_flips_and_reserves() {
        let mut state = DesktopMenuState::default();
        state.anchor = (1900.0, 100.0);
        state.rows = vec![
            DesktopRow::new("widgets", "Widgets", "widgets"),
            DesktopRow::new("wallpaper", "Change Wallpaper", "wallpaper"),
        ];
        let layout = desktop_layout(&state, 1920.0, 1080.0, 1.0, [0.0, 0.0, 0.0, 0.0]);
        assert!(layout.card.right() <= 1920.0 - 10.0 + 0.01);
        assert_eq!(layout.rows.len(), 2);
        // Reserved top strip pushes the card below the bar.
        let layout = desktop_layout(&state, 1920.0, 1080.0, 1.0, [0.0, 120.0, 0.0, 0.0]);
        assert!(layout.card.y >= 130.0 - 0.01);
    }

    #[test]
    fn toolbar_disables_undo_and_revert_honestly() {
        let layout = toolbar_layout(1920.0, 1080.0, 1.0, false, 0.0, 80.0, false, false);
        assert_eq!(layout.tools.len(), 7);
        assert_eq!(layout.tools[0].0, ToolbarTool::Bar);
        assert_eq!(layout.tools[1].0, ToolbarTool::Dock);
        assert!(layout.disabled[4] && layout.disabled[5]);
        let layout = toolbar_layout(1920.0, 1080.0, 1.0, false, 0.0, 80.0, true, true);
        assert!(!layout.disabled[4] && !layout.disabled[5]);
        // Lead is sized to its subtext (Lucid implicit width), so the
        // hint fits before the Bar tool instead of running under it.
        let sub_w = bwliss_shell::widget_paint::text_width(
            "Drag to move · right-click for options",
            11.0,
            400,
        );
        assert!(
            layout.lead.w >= 4.0 + 38.0 + 12.0 + sub_w,
            "lead {} sub {sub_w}",
            layout.lead.w
        );
        // Bottom bar: pill drops from the top edge.
        let top = toolbar_layout(1920.0, 1080.0, 1.0, true, 100.0, 0.0, true, true);
        assert_eq!(top.pill.y, 120.0);
    }

    #[test]
    fn apply_layout_stashes_content_and_places_cards() {
        let mut board = WidgetBoard::default();
        let gh = board
            .add_widget(WidgetKind::Github, "year", 10.0, 10.0, "")
            .unwrap();
        board.set_option(&gh, "user", "octocat");
        board
            .add_widget(WidgetKind::Clock, "stack", 400.0, 10.0, "")
            .unwrap();
        let cards = preset_cards(&[serde_json::json!({
            "type": "glance", "variant": "card", "x": 20, "y": 30,
            "opts": {"tone": "primary"}
        })]);
        let placed = apply_layout(&mut board, &cards, "", 1920.0);
        assert_eq!(placed, 1);
        assert_eq!(board.instances.len(), 1);
        assert_eq!(board.instances[0].kind, WidgetKind::Glance);
        assert_eq!(board.instances[0].opts.tone, Tone::Primary);
        assert_eq!(board.stash.len(), 1);
    }

    #[test]
    fn placed_rows_match_their_own_variant_only() {
        let mut board = WidgetBoard::default();
        board
            .add_widget(WidgetKind::Clock, "stack", 100.0, 100.0, "")
            .unwrap();
        let analog = board
            .add_widget(WidgetKind::Clock, "analog", 600.0, 100.0, "")
            .unwrap();
        let mut panel = PanelState::default();
        panel.open = true;
        panel.reveal.snap_to(1.0);
        panel.tab = PanelTab::Placed;
        panel.query = "analog".to_string();
        let layout = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert_eq!(layout.rows.len(), 1);
        assert_eq!(layout.rows[0].0, analog);
    }

    #[test]
    fn panel_content_height_does_not_grow_with_scroll() {
        let board = WidgetBoard::default();
        let mut panel = PanelState::default();
        panel.open = true;
        panel.reveal.snap_to(1.0);
        let top = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        panel.scroll = 500.0;
        let scrolled = panel_layout(&panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        assert_eq!(scrolled.content_h, top.content_h);
        assert!(top.content_h > top.panes.h);
    }
}
