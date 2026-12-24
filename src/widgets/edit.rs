// SPDX-License-Identifier: LicenseRef-Unknown
//! Snapping and the widget edit hit-test / drag-resize state machine.

use super::*;
use std::time::Instant;

// ---------------------------------------------------------------------------
// Snapping (Lucid WidgetFrame.snapBox / Widgets.qml snapBox)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapResult {
    pub x: f32,
    pub y: f32,
    pub guide_x: Option<f32>,
    pub guide_y: Option<f32>,
}

pub fn nearest_snap(pos: f32, candidates: &[(f32, Option<f32>)]) -> Option<(f32, Option<f32>)> {
    let mut best: Option<(f32, Option<f32>)> = None;
    let mut best_dist = SNAP_THRESHOLD;
    for &(value, guide) in candidates {
        if !value.is_finite() {
            continue;
        }
        let dist = (pos - value).abs();
        if dist < best_dist {
            best_dist = dist;
            best = Some((value, guide));
        }
    }
    best
}

/// Where a dragged card settles: screen edges/centre lines, other cards'
/// edges/centres and 16px gaps beside them. `others` are `(x, y, w, h)` in the
/// same coordinate space as `nx`/`ny`.
pub fn snap_widget_position(
    screen_w: f32,
    screen_h: f32,
    w: f32,
    h: f32,
    nx: f32,
    ny: f32,
    others: &[(f32, f32, f32, f32)],
    snap_enabled: bool,
) -> SnapResult {
    let screen_w = if screen_w.is_finite() && screen_w > 0.0 {
        screen_w
    } else {
        LAYOUT_REF_W
    };
    let screen_h = if screen_h.is_finite() && screen_h > 0.0 {
        screen_h
    } else {
        LAYOUT_REF_H
    };
    let w = if w.is_finite() && w > 0.0 { w } else { 0.0 };
    let h = if h.is_finite() && h > 0.0 { h } else { 0.0 };
    let nx = if nx.is_finite() { nx } else { 0.0 };
    let ny = if ny.is_finite() { ny } else { 0.0 };
    let max_x = (screen_w - w).max(0.0);
    let max_y = (screen_h - h).max(0.0);
    let nx = nx.clamp(0.0, max_x);
    let ny = ny.clamp(0.0, max_y);
    if !snap_enabled {
        return SnapResult {
            x: nx,
            y: ny,
            guide_x: None,
            guide_y: None,
        };
    }
    let mut xs: Vec<(f32, Option<f32>)> = vec![
        (SNAP_MARGIN, Some(SNAP_MARGIN)),
        (screen_w - SNAP_MARGIN - w, Some(screen_w - SNAP_MARGIN)),
        ((screen_w - w) * 0.5, Some(screen_w * 0.5)),
    ];
    let mut ys: Vec<(f32, Option<f32>)> = vec![
        (SNAP_MARGIN, Some(SNAP_MARGIN)),
        (screen_h - SNAP_MARGIN - h, Some(screen_h - SNAP_MARGIN)),
        ((screen_h - h) * 0.5, Some(screen_h * 0.5)),
    ];
    for &(ox, oy, ow, oh) in others {
        if !(ox.is_finite() && oy.is_finite() && ow.is_finite() && oh.is_finite()) {
            continue;
        }
        xs.push((ox, Some(ox)));
        xs.push((ox + ow - w, Some(ox + ow)));
        xs.push((ox + (ow - w) * 0.5, Some(ox + ow * 0.5)));
        xs.push((ox + ow + SNAP_GAP, None));
        xs.push((ox - SNAP_GAP - w, None));
        ys.push((oy, Some(oy)));
        ys.push((oy + oh - h, Some(oy + oh)));
        ys.push((oy + (oh - h) * 0.5, Some(oy + oh * 0.5)));
        ys.push((oy + oh + SNAP_GAP, None));
        ys.push((oy - SNAP_GAP - h, None));
    }
    let sx = nearest_snap(nx, &xs);
    let sy = nearest_snap(ny, &ys);
    SnapResult {
        x: sx.map_or(nx, |(v, _)| v).clamp(0.0, max_x),
        y: sy.map_or(ny, |(v, _)| v).clamp(0.0, max_y),
        guide_x: sx.and_then(|(_, g)| g),
        guide_y: sy.and_then(|(_, g)| g),
    }
}

// ---------------------------------------------------------------------------
// Lucid widget edit mode: pure hit-testing and drag/resize state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    pub fn horizontal(self) -> i8 {
        match self {
            Self::TopLeft | Self::BottomLeft | Self::Left => -1,
            Self::TopRight | Self::BottomRight | Self::Right => 1,
            Self::Top | Self::Bottom => 0,
        }
    }

    pub fn vertical(self) -> i8 {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => -1,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 1,
            Self::Left | Self::Right => 0,
        }
    }

    pub fn from_direction(h: i8, v: i8) -> Option<Self> {
        Some(match (h.signum(), v.signum()) {
            (-1, -1) => Self::TopLeft,
            (0, -1) => Self::Top,
            (1, -1) => Self::TopRight,
            (1, 0) => Self::Right,
            (1, 1) => Self::BottomRight,
            (0, 1) => Self::Bottom,
            (-1, 1) => Self::BottomLeft,
            (-1, 0) => Self::Left,
            _ => return None,
        })
    }

    /// Centre of this grip for a card rect, used by hit-testing and painting.
    pub fn grip_center(self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        let cx = match self.horizontal() {
            -1 => x,
            1 => x + w,
            _ => x + w * 0.5,
        };
        let cy = match self.vertical() {
            -1 => y,
            1 => y + h,
            _ => y + h * 0.5,
        };
        (cx, cy)
    }

    /// Grip hit area, matching Lucid's edge strips: corner grips are
    /// `grip` squares, edge grips run the full length between them.
    pub fn hit(self, px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, grip: f32) -> bool {
        if !(px.is_finite() && py.is_finite() && w.is_finite() && h.is_finite())
            || w <= 0.0
            || h <= 0.0
        {
            return false;
        }
        let t = grip.max(2.0);
        let left = px >= x && px <= x + t;
        let right = px >= x + w - t && px <= x + w;
        let mid_x = px > x + t && px < x + w - t;
        let top = py >= y && py <= y + t;
        let bottom = py >= y + h - t && py <= y + h;
        let mid_y = py > y + t && py < y + h - t;
        match (self.horizontal(), self.vertical()) {
            (-1, -1) => left && top,
            (0, -1) => mid_x && top,
            (1, -1) => right && top,
            (1, 0) => right && mid_y,
            (1, 1) => right && bottom,
            (0, 1) => mid_x && bottom,
            (-1, 1) => left && bottom,
            (-1, 0) => left && mid_y,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditHit {
    Empty,
    Widget { uid: String, locked: bool },
    Resize { uid: String, handle: ResizeHandle },
}

impl EditHit {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub fn uid(&self) -> Option<&str> {
        match self {
            Self::Empty => None,
            Self::Widget { uid, .. } | Self::Resize { uid, .. } => Some(uid.as_str()),
        }
    }
}

/// One fellow-traveller in a group drag: where its card sat, in board
/// coordinates, when the drag began.
#[derive(Clone, Debug, PartialEq)]
pub struct CrewHome {
    pub uid: String,
    pub wx: f32,
    pub wy: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditDrag {
    Move {
        uid: String,
        press_x: f32,
        press_y: f32,
        start_x: f32,
        start_y: f32,
        fit: f32,
        /// Other selected cards riding along (Lucid `crew`).
        crew: Vec<CrewHome>,
    },
    Resize {
        uid: String,
        handle: ResizeHandle,
        press_x: f32,
        press_y: f32,
        start_x: f32,
        start_y: f32,
        start_w: f32,
        start_h: f32,
        fit: f32,
        zoom: f32,
    },
}

/// Pure edit-mode state shared by the model, input and future Wayland glue.
/// All coordinates are screen coordinates unless a method explicitly says
/// otherwise; persistence divides by the output fit scale.
/// The remove badge Lucid's panel puts on every card (26dp across).
pub const REMOVE_BADGE_SIZE: f32 = 26.0;
/// How far the badge may hang past the card's top-left corner.
pub const REMOVE_BADGE_OVERHANG: f32 = 9.0;
/// Undo history depth, as in Lucid's edit steps.
pub const EDIT_UNDO_CAP: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetEditState {
    pub active: bool,
    pub snap_enabled: bool,
    pub lock_all: bool,
    pub selected: Option<String>,
    /// Multi-selection from the desktop marquee (Lucid `Widgets.selection`).
    pub selection: Vec<String>,
    /// Live marquee box in screen coordinates `(x, y, w, h)`.
    pub marquee: Option<(f32, f32, f32, f32)>,
    pub configuring: Option<String>,
    pub menu: Option<String>,
    pub screen_w: f32,
    pub screen_h: f32,
    /// Name of the screen being painted/edited (`""` = primary).
    pub screen_name: String,
    pub pointer: (f32, f32),
    pub guide_x: Option<f32>,
    pub guide_y: Option<f32>,
    pub drag: Option<EditDrag>,
    pub snapshot: Option<WidgetBoard>,
    /// Boards as they were before each committed edit (Lucid edit steps).
    undo_stack: Vec<(Instant, WidgetBoard)>,
}

impl Default for WidgetEditState {
    fn default() -> Self {
        Self {
            active: false,
            snap_enabled: true,
            lock_all: false,
            selected: None,
            selection: Vec::new(),
            marquee: None,
            configuring: None,
            menu: None,
            screen_w: LAYOUT_REF_W,
            screen_h: LAYOUT_REF_H,
            screen_name: String::new(),
            pointer: (0.0, 0.0),
            guide_x: None,
            guide_y: None,
            drag: None,
            snapshot: None,
            undo_stack: Vec::new(),
        }
    }
}

/// Screen-space rect of a card's remove badge (Lucid pulls it inside the
/// screen when the card sits on its edge): `(x, y, size)`.
pub fn remove_badge_rect(layout_x: f32, layout_y: f32) -> (f32, f32, f32) {
    let dx = (4.0 - layout_x).max(-REMOVE_BADGE_OVERHANG);
    let dy = (4.0 - layout_y).max(-REMOVE_BADGE_OVERHANG);
    (layout_x + dx, layout_y + dy, REMOVE_BADGE_SIZE)
}

/// First free spot for a `w`×`h` card (screen pixels) on the board, walking
/// Lucid's coarse grid clear of every placed card. Reserves and `avoid`
/// are screen pixels; the result is in board coordinates. `avoid` is the
/// widget panel sheet a fresh card must not land under.
pub fn free_spot(
    board: &WidgetBoard,
    w: f32,
    h: f32,
    screen_w: f32,
    screen_h: f32,
    top_reserve: f32,
    bottom_reserve: f32,
    avoid: Option<(f32, f32, f32, f32)>,
) -> (f32, f32) {
    let fit = screen_fit_scale(screen_w, screen_h);
    let fit = if fit.is_finite() && fit > 0.0 {
        fit
    } else {
        1.0
    };
    let board_w = screen_w.max(1.0) / fit;
    let board_h = screen_h.max(1.0) / fit;
    let pad = 28.0f32;
    let step = 24.0f32;
    let top = (top_reserve.max(0.0) / fit) + pad;
    let max_x = (board_w - w - pad).max(pad);
    let max_y = (board_h - bottom_reserve.max(0.0) / fit - h - pad).max(top);
    let mut taken: Vec<(f32, f32, f32, f32)> = board
        .instances
        .iter()
        .map(|inst| {
            let scale = if inst.kind.is_resizable_variant(&inst.variant) {
                1.0
            } else {
                board.laid_scale
            };
            (
                inst.wx,
                inst.wy,
                inst.bw * inst.zoom * scale,
                inst.bh * inst.zoom * scale,
            )
        })
        .collect();
    if let Some((ax, ay, aw, ah)) = avoid {
        taken.push((ax / fit, ay / fit, aw / fit, ah / fit));
    }
    let mut y = top;
    while y <= max_y + 0.01 {
        let mut x = pad;
        while x <= max_x + 0.01 {
            let clear = taken.iter().all(|&(tx, ty, tw, th)| {
                !(x < tx + tw + 18.0
                    && x + w + 18.0 > tx
                    && y < ty + th + 18.0
                    && y + h + 18.0 > ty)
            });
            if clear {
                return (x.round(), y.round());
            }
            x += step;
        }
        y += step;
    }
    let n = board.instances.len();
    let left = avoid
        .map(|(ax, _, aw, _)| ((ax / fit) + aw / fit + pad).min(max_x))
        .unwrap_or(pad);
    (
        (left + (n % 8) as f32 * 34.0).min(max_x).round(),
        (top + (n % 8) as f32 * 34.0).min(max_y).round(),
    )
}

impl WidgetEditState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag_uid(&self) -> Option<&str> {
        match &self.drag {
            Some(EditDrag::Move { uid, .. }) | Some(EditDrag::Resize { uid, .. }) => Some(uid),
            None => None,
        }
    }

    pub fn resize_handle(&self) -> Option<ResizeHandle> {
        match &self.drag {
            Some(EditDrag::Resize { handle, .. }) => Some(*handle),
            _ => None,
        }
    }

    pub fn snapshot(&self) -> Option<&WidgetBoard> {
        self.snapshot.as_ref()
    }

    pub fn enter(&mut self, board: &WidgetBoard, screen_w: f32, screen_h: f32) {
        if !self.active {
            self.snapshot = Some(board.clone());
            self.undo_stack.clear();
        }
        self.active = true;
        if screen_w.is_finite() && screen_w > 0.0 {
            self.screen_w = screen_w;
        }
        if screen_h.is_finite() && screen_h > 0.0 {
            self.screen_h = screen_h;
        }
        self.drag = None;
        self.guide_x = None;
        self.guide_y = None;
    }

    pub fn exit(&mut self) -> bool {
        if !self.active {
            return false;
        }
        self.active = false;
        self.drag = None;
        self.selected = None;
        self.selection.clear();
        self.marquee = None;
        self.configuring = None;
        self.menu = None;
        self.guide_x = None;
        self.guide_y = None;
        true
    }

    pub fn set_screen_name(&mut self, name: &str) {
        self.screen_name = bounded_text(name, 64);
    }

    /// Records the board as it stands before a committed edit (Lucid edit
    /// steps, capped at sixty). Callers invoke this *before* mutating.
    pub fn record_undo(&mut self, board: &WidgetBoard) -> bool {
        if self
            .undo_stack
            .last()
            .is_some_and(|(_, previous)| previous == board)
        {
            return false;
        }
        self.undo_stack.push((Instant::now(), board.clone()));
        if self.undo_stack.len() > EDIT_UNDO_CAP {
            self.undo_stack.remove(0);
        }
        true
    }

    pub fn can_undo(&self) -> bool {
        self.active && !self.undo_stack.is_empty()
    }

    pub fn last_undo_at(&self) -> Option<Instant> {
        self.undo_stack.last().map(|(at, _)| *at)
    }

    /// Steps the board back one committed edit.
    pub fn undo(&mut self, board: &mut WidgetBoard) -> bool {
        if !self.can_undo() {
            return false;
        }
        let Some((_, prev)) = self.undo_stack.pop() else {
            return false;
        };
        if *board == prev {
            return true;
        }
        *board = prev;
        self.drag = None;
        self.guide_x = None;
        self.guide_y = None;
        self.prune_selection(board);
        true
    }

    fn prune_selection(&mut self, board: &WidgetBoard) {
        self.selection.retain(|uid| board.instance(uid).is_some());
        if let Some(selected) = self.selected.clone() {
            if board.instance(&selected).is_none() {
                self.selected = None;
            }
        }
        if let Some(configuring) = self.configuring.clone() {
            if board.instance(&configuring).is_none() {
                self.configuring = None;
            }
        }
        if let Some(menu) = self.menu.clone() {
            if board.instance(&menu).is_none() {
                self.menu = None;
            }
        }
    }

    pub fn is_selected(&self, uid: &str) -> bool {
        self.selection.iter().any(|entry| entry == uid)
    }

    /// Lucid `select(uid, on)`: adds or drops one card in the marquee set.
    pub fn set_selected(&mut self, uid: &str, on: bool) -> bool {
        if on {
            if self.selection.iter().any(|entry| entry == uid) {
                return false;
            }
            self.selection.push(uid.to_string());
            true
        } else {
            let before = self.selection.len();
            self.selection.retain(|entry| entry != uid);
            self.selection.len() != before
        }
    }

    pub fn clear_selection(&mut self) -> bool {
        if self.selection.is_empty() {
            return false;
        }
        self.selection.clear();
        true
    }

    /// Replaces the marquee set with the unlocked cards intersecting
    /// `rect` (screen `(x, y, w, h)`) on the current screen.
    pub fn apply_marquee(
        &mut self,
        board: &WidgetBoard,
        rect: (f32, f32, f32, f32),
        screen_w: f32,
        screen_h: f32,
        corner_scale: f32,
    ) -> bool {
        let (mx, my, mw, mh) = rect;
        if !(mx.is_finite() && my.is_finite() && mw.is_finite() && mh.is_finite()) {
            return false;
        }
        let mut next: Vec<String> = Vec::new();
        for layout in board.layouts(screen_w, screen_h, corner_scale) {
            let Some(inst) = board.instance(&layout.uid) else {
                continue;
            };
            if self.locks(inst) {
                continue;
            }
            let on_screen = inst.screen_name.is_empty()
                || (!self.screen_name.is_empty() && inst.screen_name == self.screen_name);
            if !on_screen {
                continue;
            }
            if mx < layout.x + layout.w
                && mx + mw > layout.x
                && my < layout.y + layout.h
                && my + mh > layout.y
            {
                next.push(layout.uid.clone());
            }
        }
        if next == self.selection {
            return false;
        }
        self.selection = next;
        true
    }

    /// Puts the board back to how it was when edit mode opened (Lucid revert).
    pub fn revert(&mut self, board: &mut WidgetBoard) -> bool {
        let Some(snapshot) = self.snapshot.clone() else {
            return false;
        };
        if *board == snapshot {
            return false;
        }
        *board = snapshot;
        self.drag = None;
        self.guide_x = None;
        self.guide_y = None;
        self.undo_stack.clear();
        self.prune_selection(board);
        true
    }

    pub fn set_snap_enabled(&mut self, enabled: bool) {
        self.snap_enabled = enabled;
        if !enabled {
            self.guide_x = None;
            self.guide_y = None;
        }
    }

    pub fn set_lock_all(&mut self, locked: bool) {
        self.lock_all = locked;
        if locked {
            self.drag = None;
            self.selected = None;
            self.selection.clear();
        }
    }

    pub fn select(&mut self, uid: Option<&str>) -> bool {
        let next = uid.map(str::to_string);
        let set_changed = match &next {
            Some(uid) => {
                if self.selection.len() == 1 && self.selection[0] == *uid {
                    false
                } else {
                    self.selection = vec![uid.clone()];
                    true
                }
            }
            None => {
                if self.selection.is_empty() {
                    false
                } else {
                    self.selection.clear();
                    true
                }
            }
        };
        if self.selected == next {
            return set_changed;
        }
        self.selected = next;
        true
    }

    pub fn configure(&mut self, uid: Option<&str>) -> bool {
        let next = uid.map(str::to_string);
        if self.configuring == next {
            return false;
        }
        self.configuring = next;
        true
    }

    pub fn open_menu(&mut self, uid: Option<&str>) -> bool {
        let next = uid.map(str::to_string);
        if self.menu == next {
            return false;
        }
        self.menu = next;
        true
    }

    pub fn locks(&self, instance: &WidgetInstance) -> bool {
        instance.pinned || self.lock_all
    }

    /// Topmost frame under a point, grips before body within that frame
    /// (Lucid stacks frames by z-order and each frame's grips sit on top).
    /// Grips exist on every unlocked resizable card, selected or not.
    pub fn hit_test(
        &self,
        board: &WidgetBoard,
        px: f32,
        py: f32,
        screen_w: f32,
        screen_h: f32,
        corner_scale: f32,
    ) -> EditHit {
        if !px.is_finite() || !py.is_finite() {
            return EditHit::Empty;
        }
        let layouts = board.layouts(screen_w, screen_h, corner_scale);
        for layout in layouts.iter().rev() {
            let Some(instance) = board.instance(&layout.uid) else {
                continue;
            };
            if !self.locks(instance) && instance.kind.is_resizable_variant(&instance.variant) {
                for handle in ResizeHandle::ALL {
                    if handle.hit(
                        px,
                        py,
                        layout.x,
                        layout.y,
                        layout.w,
                        layout.h,
                        EDIT_GRIP_SIZE,
                    ) {
                        return EditHit::Resize {
                            uid: layout.uid.clone(),
                            handle,
                        };
                    }
                }
            }
            if layout.contains(px, py) {
                return EditHit::Widget {
                    uid: layout.uid.clone(),
                    locked: self.locks(instance),
                };
            }
        }
        EditHit::Empty
    }

    pub fn layout_screen(
        board: &WidgetBoard,
        uid: &str,
        screen_w: f32,
        screen_h: f32,
    ) -> Option<WidgetLayout> {
        let instance = board.instance(uid)?;
        Some(board.layout_of(instance, screen_w, screen_h, 1.0))
    }

    /// Begins a left press: raises the hit card and starts a drag or resize
    /// when it is unlocked. Works outside immersive edit mode too — Lucid
    /// cards are always draggable; `active` only gates the immersive
    /// chrome (shade, outlines, full-screen grab).
    pub fn begin_pointer(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
        corner_scale: f32,
    ) -> EditHit {
        self.pointer = (x, y);
        if screen_w.is_finite() && screen_w > 0.0 {
            self.screen_w = screen_w;
        }
        if screen_h.is_finite() && screen_h > 0.0 {
            self.screen_h = screen_h;
        }
        self.drag = None;
        self.guide_x = None;
        self.guide_y = None;
        let hit = self.hit_test(board, x, y, self.screen_w, self.screen_h, corner_scale);
        match &hit {
            EditHit::Empty => {
                self.selected = None;
                self.selection.clear();
                self.menu = None;
                self.configuring = None;
            }
            EditHit::Widget { uid, locked } => {
                let uid = uid.clone();
                // A press on a card outside the marquee set lets the rest go.
                if !self.is_selected(&uid) {
                    self.selection.clear();
                }
                if *locked {
                    self.selected = None;
                    self.selection.clear();
                    self.configuring = None;
                    self.menu = None;
                    board.raise_widget(&uid);
                    return hit;
                }
                self.selected = Some(uid.clone());
                if !self.is_selected(&uid) {
                    self.selection = vec![uid.clone()];
                }
                board.raise_widget(&uid);
                let crew: Vec<CrewHome> = self
                    .selection
                    .iter()
                    .filter(|entry| **entry != uid)
                    .filter_map(|member| {
                        board.instance(member).map(|inst| CrewHome {
                            uid: member.clone(),
                            wx: inst.wx,
                            wy: inst.wy,
                        })
                    })
                    .collect();
                let fit = screen_fit_scale(self.screen_w, self.screen_h);
                if let Some(layout) = Self::layout_screen(board, &uid, self.screen_w, self.screen_h)
                {
                    self.drag = Some(EditDrag::Move {
                        uid,
                        press_x: x,
                        press_y: y,
                        start_x: layout.x,
                        start_y: layout.y,
                        fit,
                        crew,
                    });
                }
            }
            EditHit::Resize { uid, handle } => {
                let uid = uid.clone();
                let handle = *handle;
                self.selected = Some(uid.clone());
                if !self.is_selected(&uid) {
                    self.selection = vec![uid.clone()];
                }
                board.raise_widget(&uid);
                let fit = screen_fit_scale(self.screen_w, self.screen_h);
                if let Some(layout) = Self::layout_screen(board, &uid, self.screen_w, self.screen_h)
                {
                    self.drag = Some(EditDrag::Resize {
                        uid,
                        handle,
                        press_x: x,
                        press_y: y,
                        start_x: layout.x,
                        start_y: layout.y,
                        start_w: layout.w,
                        start_h: layout.h,
                        fit,
                        zoom: layout.zoom,
                    });
                }
            }
        }
        hit
    }

    pub fn pointer_motion(&mut self, board: &mut WidgetBoard, x: f32, y: f32) -> bool {
        self.pointer = (x, y);
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some(drag) = self.drag.clone() else {
            return false;
        };
        match drag {
            EditDrag::Move {
                uid,
                press_x,
                press_y,
                start_x,
                start_y,
                fit,
                crew,
            } => {
                let Some(layout) = Self::layout_screen(board, &uid, self.screen_w, self.screen_h)
                else {
                    return false;
                };
                let want_x = start_x + (x - press_x);
                let want_y = start_y + (y - press_y);
                let crew_uids: Vec<&str> = crew.iter().map(|member| member.uid.as_str()).collect();
                let others: Vec<(f32, f32, f32, f32)> = board
                    .layouts(self.screen_w, self.screen_h, 1.0)
                    .into_iter()
                    .filter(|other| other.uid != uid && !crew_uids.contains(&other.uid.as_str()))
                    .map(|other| other.rect())
                    .collect();
                let snapped = snap_widget_position(
                    self.screen_w,
                    self.screen_h,
                    layout.w,
                    layout.h,
                    want_x,
                    want_y,
                    &others,
                    self.snap_enabled,
                );
                self.guide_x = snapped.guide_x;
                self.guide_y = snapped.guide_y;
                let fit = if fit.is_finite() && fit > 0.0 {
                    fit
                } else {
                    1.0
                };
                // The group stops at an edge as one, shape unchanged.
                let mut dx = snapped.x - start_x;
                let mut dy = snapped.y - start_y;
                if !crew.is_empty() {
                    let mut left = start_x;
                    let mut top = start_y;
                    let mut right = start_x + layout.w;
                    let mut bottom = start_y + layout.h;
                    for member in &crew {
                        if let Some(member_layout) =
                            Self::layout_screen(board, &member.uid, self.screen_w, self.screen_h)
                        {
                            left = left.min(member_layout.x);
                            top = top.min(member_layout.y);
                            right = right.max(member_layout.x + member_layout.w);
                            bottom = bottom.max(member_layout.y + member_layout.h);
                        }
                    }
                    dx = dx.max(-left).min((self.screen_w - right).max(0.0));
                    dy = dy.max(-top).min((self.screen_h - bottom).max(0.0));
                }
                let wx = ((start_x + dx) / fit).round();
                let wy = ((start_y + dy) / fit).round();
                let leader_home_wx = (start_x / fit).round();
                let leader_home_wy = (start_y / fit).round();
                let delta_x = wx - leader_home_wx;
                let delta_y = wy - leader_home_wy;
                let mut changed = board.set_position(&uid, wx, wy);
                for member in &crew {
                    changed |=
                        board.set_position(&member.uid, member.wx + delta_x, member.wy + delta_y);
                }
                changed
            }
            EditDrag::Resize {
                uid,
                handle,
                press_x,
                press_y,
                start_x,
                start_y,
                start_w,
                start_h,
                fit,
                zoom,
            } => {
                let Some(instance) = board.instance(&uid).cloned() else {
                    return false;
                };
                if !instance.kind.is_resizable_variant(&instance.variant) {
                    return false;
                }
                let (min_w, min_h, max_w, max_h) = instance.kind.size_limits(&instance.variant);
                let fit = if fit.is_finite() && fit > 0.0 {
                    fit
                } else {
                    1.0
                };
                let zoom = if zoom.is_finite() && zoom > 0.0 {
                    zoom
                } else {
                    1.0
                };
                let eff = fit * zoom;
                let dx = x - press_x;
                let dy = y - press_y;
                let mut nx = start_x;
                let mut ny = start_y;
                let mut nw = start_w;
                let mut nh = start_h;
                let min_screen_w = min_w * eff;
                let min_screen_h = min_h * eff;
                let max_screen_w = max_w * eff;
                let max_screen_h = max_h * eff;
                match handle.horizontal() {
                    1 => {
                        nw = (start_w + dx)
                            .min(max_screen_w)
                            .min(self.screen_w - start_x);
                    }
                    -1 => {
                        let right = start_x + start_w;
                        nw = (start_w - dx).min(max_screen_w).min(right);
                    }
                    _ => {}
                }
                match handle.vertical() {
                    1 => {
                        nh = (start_h + dy)
                            .min(max_screen_h)
                            .min(self.screen_h - start_y);
                    }
                    -1 => {
                        let bottom = start_y + start_h;
                        nh = (start_h - dy).min(max_screen_h).min(bottom);
                    }
                    _ => {}
                }
                nw = nw.max(min_screen_w).max(1.0);
                nh = nh.max(min_screen_h).max(1.0);
                if handle.horizontal() < 0 {
                    nx = start_x + start_w - nw;
                }
                if handle.vertical() < 0 {
                    ny = start_y + start_h - nh;
                }
                nx = nx.clamp(0.0, (self.screen_w - nw).max(0.0));
                ny = ny.clamp(0.0, (self.screen_h - nh).max(0.0));
                let bw = (nw / eff).round().clamp(min_w, max_w);
                let bh = (nh / eff).round().clamp(min_h, max_h);
                let wx = (nx / fit).round();
                let wy = (ny / fit).round();
                let mut changed = board.set_size(&uid, bw, bh);
                changed |= board.set_position(&uid, wx, wy);
                changed
            }
        }
    }

    pub fn pointer_release(&mut self, board: &WidgetBoard) -> bool {
        let drag = self.drag.take();
        self.guide_x = None;
        self.guide_y = None;
        // A click that went nowhere lets the marquee selection go (Lucid).
        if let Some(EditDrag::Move {
            uid,
            start_x,
            start_y,
            fit,
            ..
        }) = &drag
        {
            let fit = if fit.is_finite() && *fit > 0.0 {
                *fit
            } else {
                1.0
            };
            let home = ((*start_x / fit).round(), (*start_y / fit).round());
            let stayed = board
                .instance(uid)
                .is_some_and(|inst| inst.wx == home.0 && inst.wy == home.1);
            if stayed {
                self.selection.clear();
                self.selected = None;
            }
        }
        drag.is_some()
    }

    pub fn cancel_drag(&mut self) -> bool {
        let had = self.drag.take().is_some();
        self.guide_x = None;
        self.guide_y = None;
        had
    }

    pub fn add_widget(
        &mut self,
        board: &mut WidgetBoard,
        kind: WidgetKind,
        variant: &str,
        x: f32,
        y: f32,
        screen_name: &str,
    ) -> Option<String> {
        let fit = screen_fit_scale(self.screen_w, self.screen_h);
        let wx = if x.is_finite() {
            (x / fit).round()
        } else {
            0.0
        };
        let wy = if y.is_finite() {
            (y / fit).round()
        } else {
            0.0
        };
        let uid = board.add_widget(kind, variant, wx, wy, screen_name)?;
        self.selected = Some(uid.clone());
        self.selection = vec![uid.clone()];
        Some(uid)
    }

    /// Stretches a resizable card the width of the board (Lucid's menu
    /// Full width shortcut), keeping its row.
    pub fn fill_width(&mut self, board: &mut WidgetBoard, uid: &str) -> bool {
        let Some(inst) = board.instance(uid).cloned() else {
            return false;
        };
        if !inst.kind.is_resizable_variant(&inst.variant) {
            return false;
        }
        let fit = screen_fit_scale(self.screen_w, self.screen_h);
        let fit = if fit.is_finite() && fit > 0.0 {
            fit
        } else {
            1.0
        };
        let zoom = if inst.zoom.is_finite() && inst.zoom > 0.0 {
            inst.zoom
        } else {
            1.0
        };
        let width = self.screen_w / fit / zoom;
        let mut changed = board.set_size(uid, width, inst.bh);
        changed |= board.set_position(uid, 0.0, inst.wy);
        changed
    }

    pub fn remove_widget(&mut self, board: &mut WidgetBoard, uid: &str) -> bool {
        let removed = board.remove_widget(uid);
        if removed {
            if self.selected.as_deref() == Some(uid) {
                self.selected = None;
            }
            if self.configuring.as_deref() == Some(uid) {
                self.configuring = None;
            }
            if self.menu.as_deref() == Some(uid) {
                self.menu = None;
            }
            if self.drag_uid() == Some(uid) {
                self.drag = None;
            }
            self.selection.retain(|entry| entry != uid);
        }
        removed
    }

    pub fn remove_selected(&mut self, board: &mut WidgetBoard) -> bool {
        let Some(uid) = self.selected.clone() else {
            return false;
        };
        self.remove_widget(board, &uid)
    }

    pub fn save(&self, board: &WidgetBoard) -> Result<PathBuf, String> {
        board.save_default()
    }

    pub fn save_to(&self, board: &WidgetBoard, path: &Path) -> Result<(), String> {
        board.save_to(path)
    }
}
