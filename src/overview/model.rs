// SPDX-License-Identifier: LicenseRef-Unknown
//! Overview model: windows, monitors, workspace groups and drag state.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewWindow {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub icon: Option<String>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub workspace: u32,
    pub monitor: String,
    /// Compositor stacking index (`0` = bottommost).
    pub z_order: u32,
}

impl OverviewWindow {
    pub fn new(
        id: u64,
        title: impl Into<String>,
        app_id: impl Into<String>,
        workspace: u32,
        monitor: impl Into<String>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            app_id: app_id.into(),
            icon: None,
            x: 0.0,
            y: 0.0,
            w: 960.0,
            h: 540.0,
            workspace,
            monitor: monitor.into(),
            z_order: 0,
        }
    }

    pub fn with_rect(mut self, x: f32, y: f32, w: f32, h: f32) -> Self {
        self.x = x;
        self.y = y;
        self.w = w;
        self.h = h;
        self
    }

    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_z_order(mut self, z_order: u32) -> Self {
        self.z_order = z_order;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewMonitor {
    /// Output key/name used to match `OverviewWindow::monitor`.
    pub key: String,
    /// Friendly heading shown in multi-display overviews.
    pub label: String,
    /// Logical dimensions of the output.
    pub width: f32,
    pub height: f32,
    /// Workspace ids that belong to this display (empty = infer/assign).
    pub workspaces: Vec<u32>,
    pub focused: bool,
}

impl OverviewMonitor {
    pub fn new(key: impl Into<String>, label: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            width,
            height,
            workspaces: Vec::new(),
            focused: false,
        }
    }

    pub fn with_workspaces(mut self, workspaces: impl IntoIterator<Item = u32>) -> Self {
        self.workspaces = workspaces.into_iter().collect();
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn logical_size(&self) -> (f32, f32) {
        let w = if self.width.is_finite() && self.width > 0.0 {
            self.width
        } else {
            1920.0
        };
        let h = if self.height.is_finite() && self.height > 0.0 {
            self.height
        } else {
            1080.0
        };
        (w, h)
    }
}

/// Clamped preview geometry of one window inside its workspace tile.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowPreviewModel {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub icon: Option<String>,
    /// Source geometry clamped to monitor bounds.
    pub clamped: [f32; 4],
    /// Normalized `[x, y, w, h]` within the monitor (`0..=1`).
    pub norm: [f32; 4],
    pub z_order: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTileModel {
    pub workspace: Option<u32>,
    pub plus: bool,
    pub monitor: String,
    pub label: String,
    pub active: bool,
    pub occupied: bool,
    pub windows: Vec<WindowPreviewModel>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewGroup {
    pub key: String,
    pub label: String,
    /// Indices into `OverviewModel::tiles` for regular workspace tiles.
    pub slots: Vec<usize>,
    /// Index of the new-workspace "+" tile in shared multi-display mode.
    pub plus: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewModel {
    pub windows: Vec<OverviewWindow>,
    pub monitors: Vec<OverviewMonitor>,
    pub active_workspace: u32,
    /// Minimum number of regular workspace slots shown (`workspacesShown`).
    pub workspace_count: usize,
    pub focused_monitor: Option<String>,
    pub multi_display: bool,
    pub workspaces_split: bool,
    pub groups: Vec<OverviewGroup>,
    pub tiles: Vec<WorkspaceTileModel>,
}

pub fn clamp_preview(
    window: &OverviewWindow,
    monitor_size: (f32, f32),
) -> Option<WindowPreviewModel> {
    let (mw, mh) = monitor_size;
    if !mw.is_finite() || !mh.is_finite() || mw <= 0.0 || mh <= 0.0 {
        return None;
    }
    let sanitize = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
    let x = sanitize(window.x, 0.0);
    let y = sanitize(window.y, 0.0);
    let w = sanitize(window.w, 0.0);
    let h = sanitize(window.h, 0.0);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let x0 = x.clamp(0.0, mw);
    let y0 = y.clamp(0.0, mh);
    let x1 = (x + w).clamp(x0, mw);
    let y1 = (y + h).clamp(y0, mh);
    let cw = x1 - x0;
    let ch = y1 - y0;
    if cw <= 0.5 || ch <= 0.5 {
        return None;
    }
    let norm = [
        (x0 / mw).clamp(0.0, 1.0),
        (y0 / mh).clamp(0.0, 1.0),
        (cw / mw).clamp(0.0, 1.0),
        (ch / mh).clamp(0.0, 1.0),
    ];
    Some(WindowPreviewModel {
        id: window.id,
        title: window.title.clone(),
        app_id: window.app_id.clone(),
        icon: window.icon.clone(),
        clamped: [x0, y0, cw, ch],
        norm,
        z_order: window.z_order,
    })
}

impl OverviewModel {
    /// Builds a workspace grid from the current windows and displays.
    ///
    /// `workspace_count` is the minimum number of regular workspace slots
    /// (Lucid's `workspacesShown`). Displays are shown per-group in split mode
    /// (default when more than one monitor exists); call
    /// [`Self::with_workspaces_split`] to use shared workspaces instead.
    pub fn from_windows(
        windows: &[OverviewWindow],
        monitors: &[OverviewMonitor],
        active_workspace: u32,
        workspace_count: usize,
    ) -> Self {
        let monitors = sanitize_monitors(windows, monitors);
        let multi_display = monitors.len() > 1;
        let mut model = Self {
            windows: windows.to_vec(),
            monitors,
            active_workspace: active_workspace.max(1),
            workspace_count: workspace_count.max(1),
            focused_monitor: None,
            multi_display,
            workspaces_split: multi_display,
            groups: Vec::new(),
            tiles: Vec::new(),
        };
        model.rebuild();
        model
    }

    pub fn with_workspaces_split(mut self, split: bool) -> Self {
        self.workspaces_split = split;
        self.rebuild();
        self
    }

    pub fn with_active_workspace(mut self, active_workspace: u32) -> Self {
        self.active_workspace = active_workspace.max(1);
        self.rebuild();
        self
    }

    pub fn monitor(&self, key: &str) -> Option<&OverviewMonitor> {
        self.monitors.iter().find(|m| m.key == key)
    }

    pub fn tile_for_workspace(&self, workspace: u32) -> Option<&WorkspaceTileModel> {
        self.tiles
            .iter()
            .find(|tile| tile.workspace == Some(workspace))
    }

    pub fn free_workspace_id(&self) -> u32 {
        let used: HashSet<u32> = self
            .tiles
            .iter()
            .filter_map(|tile| tile.workspace)
            .chain(self.windows.iter().map(|w| w.workspace.max(1)))
            .collect();
        let mut id = 1u32;
        while used.contains(&id) {
            id += 1;
        }
        id
    }

    fn focused_monitor_index(&self) -> usize {
        self.monitors.iter().position(|m| m.focused).unwrap_or(0)
    }

    fn rebuild(&mut self) {
        // Keep monitors sanitized and identify the focused display.
        if self.monitors.is_empty() {
            self.monitors = sanitize_monitors(&self.windows, &[]);
        }
        self.multi_display = self.monitors.len() > 1;
        let focused_idx = self.focused_monitor_index();
        self.focused_monitor = Some(self.monitors[focused_idx].key.clone());

        let mut slot_count = self.workspace_count.max(1);
        for monitor in &self.monitors {
            for id in &monitor.workspaces {
                slot_count = slot_count.max((*id).max(1) as usize);
            }
        }
        for window in &self.windows {
            slot_count = slot_count.max(window.workspace.max(1) as usize);
        }
        // No explicit workspace_count is stored beyond the observed ids;
        // callers pass `workspace_count` via from_windows which extends through
        // this field's minimum via monitors/windows. Keep at least the active.
        slot_count = slot_count.max(self.active_workspace as usize);

        let mut assigned: Vec<usize> = vec![focused_idx; slot_count + 1];
        for id in 1..=slot_count as u32 {
            let mut found = None;
            for (idx, monitor) in self.monitors.iter().enumerate() {
                if monitor.workspaces.contains(&id) {
                    found = Some(idx);
                    break;
                }
            }
            if found.is_none() {
                if let Some(win) = self
                    .windows
                    .iter()
                    .find(|w| w.workspace.max(1) == id && !w.monitor.is_empty())
                {
                    if let Some(idx) = self.monitors.iter().position(|m| m.key == win.monitor) {
                        found = Some(idx);
                    }
                }
            }
            if found.is_none() {
                found = Some(focused_idx);
            }
            assigned[id as usize] = found.unwrap_or(0);
        }

        self.groups.clear();
        self.tiles.clear();
        if !self.multi_display {
            let group_idx = 0usize;
            let mut slots = Vec::new();
            for id in 1..=slot_count as u32 {
                slots.push(self.push_regular_tile(id, group_idx));
            }
            self.groups.push(OverviewGroup {
                key: self.monitors[0].key.clone(),
                label: String::new(),
                slots,
                plus: None,
            });
            return;
        }

        if self.workspaces_split {
            for group_idx in 0..self.monitors.len() {
                let mut slots = Vec::new();
                for id in 1..=slot_count as u32 {
                    if assigned[id as usize] == group_idx {
                        slots.push(self.push_regular_tile(id, group_idx));
                    }
                }
                let key = self.monitors[group_idx].key.clone();
                let label = self.monitors[group_idx].label.clone();
                self.groups.push(OverviewGroup {
                    key,
                    label,
                    slots,
                    plus: None,
                });
            }
        } else {
            // Shared workspaces: show workspaces that exist (have windows or
            // are listed on the display) plus the active one; each display ends
            // its block with a new-workspace "+" tile.
            let existing: HashSet<u32> = self
                .windows
                .iter()
                .map(|w| w.workspace.max(1))
                .chain(
                    self.monitors
                        .iter()
                        .flat_map(|m| m.workspaces.iter().copied()),
                )
                .chain(std::iter::once(self.active_workspace))
                .collect();
            for group_idx in 0..self.monitors.len() {
                let mut slots = Vec::new();
                let mut ids: Vec<u32> = (1..=slot_count as u32)
                    .filter(|id| assigned[*id as usize] == group_idx && existing.contains(id))
                    .collect();
                ids.sort_unstable();
                for id in ids {
                    slots.push(self.push_regular_tile(id, group_idx));
                }
                let plus = self.push_plus_tile(group_idx);
                let key = self.monitors[group_idx].key.clone();
                let label = self.monitors[group_idx].label.clone();
                self.groups.push(OverviewGroup {
                    key,
                    label,
                    slots,
                    plus: Some(plus),
                });
            }
        }
    }

    fn push_regular_tile(&mut self, id: u32, monitor_idx: usize) -> usize {
        let monitor = &self.monitors[monitor_idx];
        let tile_monitor = if self.multi_display {
            monitor.key.clone()
        } else {
            String::new()
        };
        let mut previews = Vec::new();
        for window in self.windows.iter().filter(|w| w.workspace.max(1) == id) {
            let size = self
                .monitor(&window.monitor)
                .map(OverviewMonitor::logical_size)
                .unwrap_or_else(|| monitor.logical_size());
            if let Some(preview) = clamp_preview(window, size) {
                previews.push(preview);
            }
        }
        previews.sort_by_key(|p| (p.z_order, p.id));
        let active = id == self.active_workspace;
        let occupied = !previews.is_empty();
        let index = self.tiles.len();
        self.tiles.push(WorkspaceTileModel {
            workspace: Some(id),
            plus: false,
            monitor: tile_monitor,
            label: format!("{id}"),
            active,
            occupied,
            windows: previews,
        });
        index
    }

    fn push_plus_tile(&mut self, monitor_idx: usize) -> usize {
        let monitor = &self.monitors[monitor_idx];
        let index = self.tiles.len();
        self.tiles.push(WorkspaceTileModel {
            workspace: None,
            plus: true,
            monitor: if self.multi_display {
                monitor.key.clone()
            } else {
                String::new()
            },
            label: "+".into(),
            active: false,
            occupied: false,
            windows: Vec::new(),
        });
        index
    }
}

pub fn sanitize_monitors(
    windows: &[OverviewWindow],
    monitors: &[OverviewMonitor],
) -> Vec<OverviewMonitor> {
    if monitors.is_empty() {
        let mut width = 1920.0_f32;
        let mut height = 1080.0_f32;
        for window in windows {
            if window.x.is_finite() && window.w.is_finite() && window.w > 0.0 {
                width = width.max(window.x + window.w);
            }
            if window.y.is_finite() && window.h.is_finite() && window.h > 0.0 {
                height = height.max(window.y + window.h);
            }
        }
        return vec![OverviewMonitor::new("", "Display", width, height).focused(true)];
    }
    let mut out: Vec<OverviewMonitor> = monitors
        .iter()
        .enumerate()
        .map(|(i, monitor)| {
            let (w, h) = monitor.logical_size();
            let key = if monitor.key.is_empty() {
                if i == 0 {
                    String::new()
                } else {
                    format!("display-{}", i + 1)
                }
            } else {
                monitor.key.clone()
            };
            OverviewMonitor {
                key,
                label: if monitor.label.is_empty() {
                    format!("Display {}", i + 1)
                } else {
                    monitor.label.clone()
                },
                width: w,
                height: h,
                workspaces: monitor.workspaces.clone(),
                focused: monitor.focused,
            }
        })
        .collect();
    if !out.iter().any(|m| m.focused) {
        if let Some(first) = out.first_mut() {
            first.focused = true;
        }
    }
    out
}

/// Free-function alias for [`OverviewModel::from_windows`].
pub fn model_from_windows(
    windows: &[OverviewWindow],
    monitors: &[OverviewMonitor],
    active_workspace: u32,
    workspace_count: usize,
) -> OverviewModel {
    OverviewModel::from_windows(windows, monitors, active_workspace, workspace_count)
}

// ---------------------------------------------------------------------------
// Pending optimistic operations and drag state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct PendingMove {
    pub window: u64,
    pub to_workspace: u32,
    pub to_monitor: Option<String>,
    pub at_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingSwap {
    pub window: u64,
    pub rect: [f32; 4],
    pub at_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DragOutcome {
    None,
    Pressed {
        window: u64,
    },
    Dragging {
        window: u64,
        target_tile: Option<usize>,
        swap_window: Option<u64>,
    },
    Moved {
        window: u64,
        from_workspace: u32,
        to_workspace: u32,
        to_monitor: Option<String>,
    },
    Swapped {
        a: u64,
        b: u64,
    },
    Clicked {
        window: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum OverviewOutcome {
    FocusWorkspace {
        workspace: u32,
        monitor: Option<String>,
    },
    NewWorkspace {
        monitor: Option<String>,
        workspace: u32,
    },
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DragMachine {
    window: u64,
    origin_tile: usize,
    start: (f32, f32),
    pointer: (f32, f32),
    target_tile: Option<usize>,
    swap_window: Option<u64>,
    active: bool,
}

impl DragMachine {
    fn new(window: u64, origin_tile: usize, start: (f32, f32)) -> Self {
        Self {
            window,
            origin_tile,
            start,
            pointer: start,
            target_tile: None,
            swap_window: None,
            active: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewState {
    pub open: bool,
    pub model: OverviewModel,
    pub selected: Option<usize>,
    pub hovered_tile: Option<usize>,
    pub hovered_window: Option<u64>,
    tile_growth: Vec<f32>,
    hover_frame_ms: Option<u64>,
    pub opened_at_ms: u64,
    pub closed_at_ms: Option<u64>,
    pub opened_at: Option<Instant>,
    pub closed_at: Option<Instant>,
    /// Bar workspaces pill rect in screen coordinates, used as the morph origin.
    pub anchor: Option<Rect>,
    pub pending_moves: Vec<PendingMove>,
    pub pending_swaps: Vec<PendingSwap>,
    drag: Option<DragMachine>,
}

impl OverviewState {
    pub fn new(model: OverviewModel) -> Self {
        let selected =
            model
                .tiles
                .iter()
                .position(|tile| tile.active)
                .or(if model.tiles.is_empty() {
                    None
                } else {
                    Some(0)
                });
        Self {
            open: false,
            model,
            selected,
            hovered_tile: None,
            hovered_window: None,
            tile_growth: Vec::new(),
            hover_frame_ms: None,
            opened_at_ms: 0,
            closed_at_ms: None,
            opened_at: None,
            closed_at: None,
            anchor: None,
            pending_moves: Vec::new(),
            pending_swaps: Vec::new(),
            drag: None,
        }
    }

    pub fn advance_tile_hover(&mut self, now_ms: u64, look: &LookConfig, reduced: bool) {
        let dt = self
            .hover_frame_ms
            .replace(now_ms)
            .map_or(0.0, |last| now_ms.saturating_sub(last).min(34) as f32);
        self.tile_growth.resize(self.model.tiles.len() + 1, 0.0);
        let hovered = if self.is_dragging() {
            None
        } else {
            self.hovered_tile
        };
        let blend = if reduced || look.ms(1.0) <= 0.001 {
            1.0
        } else {
            1.0 - (-dt / look.ms(48.0)).exp()
        };
        for (index, value) in self.tile_growth.iter_mut().enumerate() {
            let target = f32::from(hovered == Some(index));
            *value += (target - *value) * blend;
            if (target - *value).abs() < 0.001 {
                *value = target;
            }
        }
    }

    pub fn tile_growth(&self, index: usize) -> f32 {
        self.tile_growth.get(index).copied().unwrap_or_default()
    }

    pub fn open_at(&mut self, now_ms: u64) {
        self.tile_growth.clear();
        self.hover_frame_ms = Some(now_ms);
        self.open = true;
        self.closed_at_ms = None;
        self.opened_at_ms = now_ms;
        self.opened_at = None;
        self.closed_at = None;
        self.drag = None;
        self.hovered_tile = None;
        self.hovered_window = None;
        self.selected = self.model.tiles.iter().position(|tile| tile.active).or(
            if self.model.tiles.is_empty() {
                None
            } else {
                Some(0)
            },
        );
    }

    pub fn open_at_instant(&mut self, now_ms: u64, now: Instant, anchor: Option<Rect>) {
        self.open_at(now_ms);
        self.opened_at = Some(now);
        self.anchor = anchor;
    }

    pub fn close(&mut self, now_ms: u64) {
        if !self.open && self.closed_at_ms.is_some() {
            return;
        }
        self.open = false;
        self.closed_at_ms = Some(now_ms);
        self.closed_at = None;
        self.drag = None;
        self.hovered_tile = None;
        self.hovered_window = None;
    }

    pub fn close_at_instant(&mut self, now_ms: u64, now: Instant) {
        let was_open = self.open;
        self.close(now_ms);
        if was_open || self.closed_at.is_none() {
            self.closed_at = Some(now);
        }
    }

    pub fn toggle(&mut self, now_ms: u64) {
        if self.open {
            self.close(now_ms);
        } else {
            self.open_at(now_ms);
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.active)
    }

    pub fn dragged_window(&self) -> Option<u64> {
        self.drag.as_ref().filter(|d| d.active).map(|d| d.window)
    }

    pub fn drag_pointer(&self) -> Option<(f32, f32)> {
        self.drag.as_ref().filter(|d| d.active).map(|d| d.pointer)
    }

    pub fn drag_target(&self) -> Option<(Option<usize>, Option<u64>)> {
        self.drag
            .as_ref()
            .filter(|d| d.active)
            .map(|d| (d.target_tile, d.swap_window))
    }

    /// 0 → 1 reveal driven by elapsed time (uses `Instant` when available for
    /// sub-millisecond smoothness, else falls back to `now_ms`).
    pub fn reveal_at(&self, now_ms: u64, look: &LookConfig) -> f32 {
        if self.open {
            let dur_ms = look.ms(OVERVIEW_OPEN_MS).max(1.0);
            let elapsed_ms = if let Some(opened) = self.opened_at {
                opened.elapsed().as_secs_f32() * 1000.0
            } else {
                now_ms.saturating_sub(self.opened_at_ms) as f32
            };
            (elapsed_ms / dur_ms).clamp(0.0, 1.0)
        } else if let Some(closed) = self.closed_at_ms {
            let dur_ms = look.ms(OVERVIEW_CLOSE_MS).max(1.0);
            let elapsed_ms = if let Some(closed_at) = self.closed_at {
                closed_at.elapsed().as_secs_f32() * 1000.0
            } else {
                now_ms.saturating_sub(closed) as f32
            };
            1.0 - (elapsed_ms / dur_ms).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn is_visible(&self, now_ms: u64, look: &LookConfig) -> bool {
        self.open || self.reveal_at(now_ms, look) > 0.005
    }

    /// Evaluates a damped spring from `0 -> 1` using `libglint`'s M3 Expressive
    /// spatial/effects parameters so the overview morph feels fluid and settled.
    fn eval_spring(
        elapsed_secs: f32,
        scheme: glint::motion::MotionScheme,
        role: glint::motion::MotionRole,
    ) -> f32 {
        if elapsed_secs <= 0.0 {
            return 0.0;
        }
        let mut spring = glint::motion::Spring::spatial(0.0, scheme, role).with_target(1.0);
        let steps = (elapsed_secs / (1.0 / 240.0)).ceil().clamp(1.0, 320.0) as usize;
        let dt = elapsed_secs / steps as f32;
        for _ in 0..steps {
            spring.step(dt);
        }
        spring.value
    }

    /// Entrance/exit animation frame derived from the reveal driver + M3
    /// Expressive springs for pill-to-card morphing.
    pub fn frame(&self, now_ms: u64, look: &LookConfig) -> OverviewFrame {
        let reveal = self.reveal_at(now_ms, look).clamp(0.0, 1.0);
        let scrim = if look.blur > 0.0 { 0.36 } else { 0.56 };
        let morph = if self.open {
            let dur_s = (look.ms(OVERVIEW_OPEN_MS).max(1.0) / 1000.0).max(0.05);
            let elapsed_s = if let Some(opened) = self.opened_at {
                opened.elapsed().as_secs_f32()
            } else {
                now_ms.saturating_sub(self.opened_at_ms) as f32 / 1000.0
            };
            // Time-scale slightly to land cleanly at `reveal == 1.0`.
            if reveal >= 1.0 {
                1.0
            } else {
                let speed = 0.36 / dur_s;
                Self::eval_spring(
                    elapsed_s * speed,
                    glint::motion::MotionScheme::Expressive,
                    glint::motion::MotionRole::DefaultSpatial,
                )
                .clamp(0.0, 1.035)
            }
        } else {
            // Smooth monotonic ease-in-out on close back into the bar pill.
            let t = reveal;
            t * t * (3.0 - 2.0 * t)
        };
        // Delay and smoothstep the backdrop scrim on open so the bar pill
        // pulls away brightly before the screen dims around it.
        let scrim_t = if self.open {
            let t = ((reveal - 0.16) / 0.84).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            reveal * reveal
        };
        // Keep the morphing pill crisp and solid right out of the bar so the
        // expansion reads as a physical object instead of fading in late.
        let card_alpha = if self.anchor.is_some() {
            if self.open {
                (reveal / 0.14).clamp(0.0, 1.0)
            } else {
                (reveal / 0.28).clamp(0.0, 1.0)
            }
        } else if self.open {
            1.0 - (1.0 - reveal).powi(3)
        } else {
            reveal * reveal
        };
        let content_alpha = if self.open {
            ((reveal - 0.26) / 0.46).clamp(0.0, 1.0)
        } else {
            ((reveal - 0.42) / 0.58).clamp(0.0, 1.0)
        };
        OverviewFrame {
            reveal,
            morph,
            scrim_alpha: scrim * scrim_t,
            card_alpha,
            content_alpha,
            card_scale: 0.94 + 0.06 * morph.min(1.0),
            y_offset: (1.0 - morph.min(1.0)) * look.dp(12.0),
            blur_radius: look.blur * 64.0 * scrim_t,
        }
    }

    /// Stagger factor for one tile in visual order (`Workspaces.qml::stagger`).
    pub fn stagger(&self, reveal: f32, rank: usize, order_len: usize) -> f32 {
        let start = 0.12 + rank as f32 / order_len.max(1) as f32 * 0.34;
        let t = ((reveal - start) / 0.34).clamp(0.0, 1.0);
        // C² quintic smootherstep for silky tile arrival.
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    /// Base windows with pending moves/swaps overlaid (optimistic preview).
    pub fn effective_windows(&self) -> Vec<OverviewWindow> {
        let mut windows = self.model.windows.clone();
        for window in &mut windows {
            if let Some(mv) = self
                .pending_moves
                .iter()
                .rev()
                .find(|mv| mv.window == window.id)
            {
                window.workspace = mv.to_workspace;
                if let Some(monitor) = &mv.to_monitor {
                    window.monitor = monitor.clone();
                }
            }
            if let Some(sw) = self
                .pending_swaps
                .iter()
                .rev()
                .find(|sw| sw.window == window.id)
            {
                window.x = sw.rect[0];
                window.y = sw.rect[1];
                window.w = sw.rect[2];
                window.h = sw.rect[3];
            }
        }
        windows
    }

    /// Drops pending entries once the compositor reports the target state or
    /// after [`PENDING_TIMEOUT_MS`]. Returns true when anything was removed.
    pub fn prune_pending(&mut self, now_ms: u64) -> bool {
        let before = self.pending_moves.len() + self.pending_swaps.len();
        let windows = self.model.windows.clone();
        self.pending_moves.retain(|mv| {
            if now_ms.saturating_sub(mv.at_ms) > PENDING_TIMEOUT_MS {
                return false;
            }
            match windows.iter().find(|w| w.id == mv.window) {
                Some(w) => {
                    let ws_done = w.workspace == mv.to_workspace;
                    let mon_done = mv
                        .to_monitor
                        .as_deref()
                        .is_none_or(|monitor| w.monitor == monitor);
                    !(ws_done && mon_done)
                }
                None => false,
            }
        });
        self.pending_swaps.retain(|sw| {
            if now_ms.saturating_sub(sw.at_ms) > PENDING_TIMEOUT_MS {
                return false;
            }
            match windows.iter().find(|w| w.id == sw.window) {
                Some(w) => {
                    let same = (w.x - sw.rect[0]).abs() < 0.5
                        && (w.y - sw.rect[1]).abs() < 0.5
                        && (w.w - sw.rect[2]).abs() < 0.5
                        && (w.h - sw.rect[3]).abs() < 0.5;
                    !same
                }
                None => false,
            }
        });
        let after = self.pending_moves.len() + self.pending_swaps.len();
        before != after
    }

    fn push_pending_move(&mut self, mv: PendingMove) {
        self.pending_moves
            .retain(|existing| existing.window != mv.window);
        if self.pending_moves.len() >= MAX_PENDING {
            self.pending_moves.remove(0);
        }
        self.pending_moves.push(mv);
    }

    fn push_pending_swap(&mut self, sw: PendingSwap) {
        self.pending_swaps
            .retain(|existing| existing.window != sw.window);
        if self.pending_swaps.len() >= MAX_PENDING {
            self.pending_swaps.remove(0);
        }
        self.pending_swaps.push(sw);
    }

    pub fn free_workspace_id(&self) -> u32 {
        self.model.free_workspace_id()
    }

    /// Hover update when no drag is in progress. Returns the hovered window.
    pub fn set_hover(&mut self, x: f32, y: f32, layout: &OverviewLayout) -> Option<u64> {
        if self.is_dragging() {
            return None;
        }
        self.hovered_tile = layout.tile_at(x, y);
        self.hovered_window = layout.window_at(x, y).map(|(_, id)| id);
        self.hovered_window
    }

    pub fn pointer_press(
        &mut self,
        x: f32,
        y: f32,
        layout: &OverviewLayout,
        now_ms: u64,
    ) -> DragOutcome {
        self.prune_pending(now_ms);
        if let Some((tile, window)) = layout.window_at(x, y) {
            self.selected = Some(tile);
            self.hovered_tile = Some(tile);
            self.hovered_window = Some(window);
            self.drag = Some(DragMachine::new(window, tile, (x, y)));
            return DragOutcome::Pressed { window };
        }
        if let Some(tile) = layout.tile_at(x, y) {
            self.selected = Some(tile);
            self.hovered_tile = Some(tile);
        } else {
            self.hovered_tile = None;
            self.hovered_window = None;
        }
        self.drag = None;
        DragOutcome::None
    }

    pub fn pointer_move(
        &mut self,
        x: f32,
        y: f32,
        layout: &OverviewLayout,
        now_ms: u64,
    ) -> DragOutcome {
        let _ = now_ms;
        let Some(drag) = self.drag.clone() else {
            self.set_hover(x, y, layout);
            return DragOutcome::None;
        };
        let hover_tile = layout.tile_at(x, y);
        if !drag.active {
            let travel = (x - drag.start.0).abs() + (y - drag.start.1).abs();
            if travel <= DRAG_THRESHOLD_PX {
                return DragOutcome::None;
            }
            let mut next = drag;
            next.active = true;
            next.pointer = (x, y);
            next.target_tile = hover_tile.filter(|tile| *tile != next.origin_tile);
            next.swap_window = next.target_tile.and_then(|tile| {
                layout
                    .window_at_in_tile(x, y, tile)
                    .filter(|id| *id != next.window)
            });
            self.hovered_tile = hover_tile;
            self.hovered_window = next.swap_window;
            let outcome = DragOutcome::Dragging {
                window: next.window,
                target_tile: next.target_tile,
                swap_window: next.swap_window,
            };
            self.drag = Some(next);
            return outcome;
        }
        let mut next = drag;
        next.pointer = (x, y);
        next.target_tile = hover_tile.filter(|tile| *tile != next.origin_tile);
        next.swap_window = next.target_tile.and_then(|tile| {
            layout
                .window_at_in_tile(x, y, tile)
                .filter(|id| *id != next.window)
        });
        self.hovered_tile = hover_tile;
        self.hovered_window = next.swap_window;
        let outcome = DragOutcome::Dragging {
            window: next.window,
            target_tile: next.target_tile,
            swap_window: next.swap_window,
        };
        self.drag = Some(next);
        outcome
    }

    pub fn pointer_release(
        &mut self,
        x: f32,
        y: f32,
        layout: &OverviewLayout,
        now_ms: u64,
    ) -> DragOutcome {
        let Some(drag) = self.drag.take() else {
            return DragOutcome::None;
        };
        if !drag.active {
            return DragOutcome::Clicked {
                window: drag.window,
            };
        }
        let effective = self.effective_windows();
        let Some(source) = effective.iter().find(|w| w.id == drag.window).cloned() else {
            return DragOutcome::None;
        };
        let Some(target_tile) = layout.tile_at(x, y) else {
            return DragOutcome::None;
        };
        if target_tile == drag.origin_tile {
            return DragOutcome::None;
        }
        let Some(tile) = layout.tiles.get(target_tile) else {
            return DragOutcome::None;
        };
        let swap_target = layout
            .window_at_in_tile(x, y, target_tile)
            .filter(|id| *id != drag.window);
        if let Some(other_id) = swap_target {
            let Some(other) = effective.iter().find(|w| w.id == other_id).cloned() else {
                return DragOutcome::None;
            };
            let source_rect = [source.x, source.y, source.w, source.h];
            let other_rect = [other.x, other.y, other.w, other.h];
            self.push_pending_swap(PendingSwap {
                window: source.id,
                rect: other_rect,
                at_ms: now_ms,
            });
            self.push_pending_swap(PendingSwap {
                window: other.id,
                rect: source_rect,
                at_ms: now_ms,
            });
            self.selected = Some(target_tile);
            return DragOutcome::Swapped {
                a: source.id,
                b: other.id,
            };
        }
        let to_monitor = (!tile.monitor.is_empty()).then(|| tile.monitor.clone());
        let to_workspace = if tile.plus {
            self.free_workspace_id()
        } else {
            match tile.workspace {
                Some(id) => id,
                None => return DragOutcome::None,
            }
        };
        let same_ws = source.workspace == to_workspace;
        let same_monitor = to_monitor
            .as_deref()
            .is_none_or(|monitor| source.monitor == monitor);
        if same_ws && same_monitor {
            return DragOutcome::None;
        }
        self.push_pending_move(PendingMove {
            window: source.id,
            to_workspace,
            to_monitor: to_monitor.clone(),
            at_ms: now_ms,
        });
        self.selected = Some(target_tile);
        DragOutcome::Moved {
            window: source.id,
            from_workspace: source.workspace,
            to_workspace,
            to_monitor,
        }
    }

    /// Keyboard navigation across the visual grid (`Workspaces.moveSelection`).
    pub fn move_selection(&mut self, dx: i32, dy: i32, layout: &OverviewLayout) {
        let order = &layout.visual_order;
        if order.is_empty() {
            return;
        }
        let n = order.len();
        let active_idx = self.model.tiles.iter().position(|t| t.active);
        let cur = self
            .selected
            .filter(|selected| order.contains(selected))
            .or(active_idx.filter(|idx| order.contains(idx)))
            .unwrap_or(order[0]);
        if dx != 0 {
            let pos = order.iter().position(|idx| *idx == cur).unwrap_or(0) as i32;
            let next = (pos + dx).rem_euclid(n as i32) as usize;
            self.selected = Some(order[next]);
            return;
        }
        if dy != 0 {
            let mut rows: Vec<i32> = Vec::new();
            for idx in order {
                let y = layout.tiles[*idx].tile.y.round() as i32;
                if !rows.contains(&y) {
                    rows.push(y);
                }
            }
            rows.sort_unstable();
            let cur_y = layout.tiles[cur].tile.y.round() as i32;
            let row_pos = rows.iter().position(|y| *y == cur_y).unwrap_or(0) as i32;
            let target_y = rows[(row_pos + dy).rem_euclid(rows.len() as i32) as usize];
            let cur_x = layout.tiles[cur].tile.x;
            let mut best = cur;
            let mut best_dist = f32::INFINITY;
            for idx in order {
                let tile = &layout.tiles[*idx].tile;
                if tile.y.round() as i32 == target_y {
                    let dist = (tile.x - cur_x).abs();
                    if dist < best_dist {
                        best_dist = dist;
                        best = *idx;
                    }
                }
            }
            self.selected = Some(best);
        }
    }

    pub fn hover_tile(&mut self, tile: Option<usize>) {
        self.hovered_tile = tile.filter(|i| *i < self.model.tiles.len());
        self.hovered_window = None;
    }

    pub fn select(&mut self, tile: usize) {
        if tile < self.model.tiles.len() {
            self.selected = Some(tile);
        }
    }

    /// Enter/Space/click on a tile: focuses a workspace or creates a new one.
    pub fn activate_tile(&mut self, tile: usize, now_ms: u64) -> Option<OverviewOutcome> {
        let model_tile = self.model.tiles.get(tile)?;
        let outcome = if model_tile.plus {
            OverviewOutcome::NewWorkspace {
                monitor: (!model_tile.monitor.is_empty()).then(|| model_tile.monitor.clone()),
                workspace: self.free_workspace_id(),
            }
        } else {
            OverviewOutcome::FocusWorkspace {
                workspace: model_tile.workspace?,
                monitor: (!model_tile.monitor.is_empty()).then(|| model_tile.monitor.clone()),
            }
        };
        self.selected = Some(tile);
        self.close(now_ms);
        Some(outcome)
    }

    pub fn activate_selection(
        &mut self,
        layout: &OverviewLayout,
        now_ms: u64,
    ) -> Option<OverviewOutcome> {
        let tile = self
            .selected
            .filter(|i| *i < self.model.tiles.len())
            .or_else(|| self.model.tiles.iter().position(|t| t.active))
            .or_else(|| {
                if self.model.tiles.is_empty() {
                    None
                } else {
                    Some(0)
                }
            })?;
        let _ = layout;
        self.activate_tile(tile, now_ms)
    }

    pub fn activate_hovered_or_selected(
        &mut self,
        layout: &OverviewLayout,
        now_ms: u64,
    ) -> Option<OverviewOutcome> {
        if let Some(tile) = self.hovered_tile.or(self.selected) {
            return self.activate_tile(tile, now_ms);
        }
        self.activate_selection(layout, now_ms)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewFrame {
    pub reveal: f32,
    pub morph: f32,
    pub scrim_alpha: f32,
    pub card_alpha: f32,
    pub content_alpha: f32,
    pub card_scale: f32,
    pub y_offset: f32,
    pub blur_radius: f32,
}
