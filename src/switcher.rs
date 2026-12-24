// SPDX-License-Identifier: LicenseRef-Unknown
//! Alt-Tab live window switcher model and scene builder matching Lucid's
//! `Switcher.qml`: recency-ranked rows, grid fit, cycling, commit/cancel,
//! delete-to-close, workspace badges and hit testing.

use std::collections::{HashMap, HashSet};

use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{
    icon_vcenter, line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor,
};

pub const SWITCHER_OPEN_MS: f32 = 180.0;
pub const SWITCHER_CLOSE_MS: f32 = 90.0;
/// Upper bound for rows kept in one switcher session.
pub const MAX_SWITCHER_ROWS: usize = 128;
const MAX_STAMPS: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherWindow {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub app_name: String,
    /// Optional icon name/path; scenes fall back to a generic glyph.
    pub icon: Option<String>,
    /// Workspace id; `None` for special workspaces without a numeric id.
    pub workspace: Option<u32>,
    /// Optional raw workspace name (`"special:scratchpad"`).
    pub workspace_name: Option<String>,
    pub monitor: Option<String>,
    pub focused: bool,
    /// Hyprland-style focus history id; smaller is more recent.
    pub focus_history: u64,
    /// Window aspect ratio for cropping previews.
    pub aspect: f32,
}

impl SwitcherWindow {
    pub fn new(id: u64, title: impl Into<String>, app_id: impl Into<String>) -> Self {
        let app_id = app_id.into();
        let app_name = prettify_app_id(&app_id);
        Self {
            id,
            title: title.into(),
            app_id,
            app_name,
            icon: None,
            workspace: Some(1),
            workspace_name: None,
            monitor: None,
            focused: false,
            focus_history: 1_000_000,
            aspect: 1.6,
        }
    }

    pub fn label(&self) -> String {
        let title = self.title.trim();
        if !title.is_empty() {
            title.to_owned()
        } else if !self.app_name.trim().is_empty() {
            self.app_name.clone()
        } else {
            self.app_id.clone()
        }
    }

    pub fn valid_workspace(&self) -> bool {
        self.workspace.is_some()
            || self
                .workspace_name
                .as_deref()
                .is_some_and(|n| !n.is_empty())
    }

    pub fn is_special(&self) -> bool {
        self.workspace_name
            .as_deref()
            .is_some_and(|name| name.starts_with("special:"))
    }

    pub fn workspace_badge(&self) -> Option<String> {
        if let Some(name) = self.workspace_name.as_deref() {
            if let Some(rest) = name.strip_prefix("special:") {
                let pretty = prettify_app_id(rest);
                return Some(if pretty.is_empty() {
                    "Special".into()
                } else {
                    pretty
                });
            }
            if !name.trim().is_empty() && self.workspace.is_none() {
                return Some(name.trim().to_owned());
            }
        }
        self.workspace.map(|id| format!("Workspace {id}"))
    }

    fn aspect_or_default(&self) -> f32 {
        if self.aspect.is_finite() && self.aspect > 0.05 {
            self.aspect.clamp(0.1, 10.0)
        } else {
            1.6
        }
    }
}

pub fn prettify_app_id(id: &str) -> String {
    let cleaned = id
        .rsplit(['.', '/'])
        .next()
        .unwrap_or(id)
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    cleaned
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherKey {
    Escape,
    Tab,
    BackTab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Enter,
    Space,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// Focus this window id after the switcher releases the keyboard.
    Focus(u64),
    /// Close this window id.
    Close(u64),
    /// Escape / release without accepting.
    Cancelled,
}

impl SwitcherEvent {
    pub fn window_id(self) -> Option<u64> {
        match self {
            Self::Focus(id) | Self::Close(id) => Some(id),
            Self::Cancelled => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherState {
    pub open: bool,
    /// Window ids in recency order.
    pub rows: Vec<u64>,
    /// Snapshot of windows captured at open / refresh.
    pub windows: Vec<SwitcherWindow>,
    pub focused_workspace: Option<u32>,
    pub index: usize,
    pub opened_back: bool,
    /// True once the selection was moved by keys or live pointer.
    pub moved: bool,
    pub opened_at_ms: u64,
    pub closed_at_ms: Option<u64>,
    /// Focus stamps seen during this shell lifetime (higher = more recent).
    stamps: HashMap<u64, u64>,
    tick: u64,
    pointer_live: bool,
    pointer_start: Option<(f32, f32)>,
}

impl Default for SwitcherState {
    fn default() -> Self {
        Self::new()
    }
}

impl SwitcherState {
    pub fn new() -> Self {
        Self {
            open: false,
            rows: Vec::new(),
            windows: Vec::new(),
            focused_workspace: None,
            index: 0,
            opened_back: false,
            moved: false,
            opened_at_ms: 0,
            closed_at_ms: None,
            stamps: HashMap::new(),
            tick: 0,
            pointer_live: false,
            pointer_start: None,
        }
    }

    /// Records that a window just received focus (Hyprland `activewindowv2`).
    pub fn note_focus(&mut self, id: u64) {
        self.tick = self.tick.wrapping_add(1).max(1);
        self.stamps.insert(id, self.tick);
        if self.stamps.len() > MAX_STAMPS {
            if let Some((&oldest, _)) = self.stamps.iter().min_by_key(|(_, stamp)| **stamp) {
                self.stamps.remove(&oldest);
            }
        }
    }

    pub fn forget_window(&mut self, id: u64) {
        self.stamps.remove(&id);
    }

    fn stamp(&self, id: u64) -> u64 {
        self.stamps.get(&id).copied().unwrap_or(0)
    }

    /// Recency order: focus seen by the shell first, then `focus_history`,
    /// then id for determinism.
    pub fn ranked_ids(&self, windows: &[SwitcherWindow]) -> Vec<u64> {
        let mut list: Vec<&SwitcherWindow> = windows
            .iter()
            .filter(|window| window.valid_workspace())
            .collect();
        list.sort_by(|a, b| {
            let sa = self.stamp(a.id);
            let sb = self.stamp(b.id);
            sb.cmp(&sa)
                .then_with(|| a.focus_history.cmp(&b.focus_history))
                .then_with(|| a.id.cmp(&b.id))
        });
        list.into_iter()
            .take(MAX_SWITCHER_ROWS)
            .map(|window| window.id)
            .collect()
    }

    fn start_index(&self) -> usize {
        let count = self.rows.len();
        if count == 0 {
            return 0;
        }
        if self.opened_back {
            return count - 1;
        }
        if count < 2 {
            return 0;
        }
        let top = self.rows.first().and_then(|id| self.window(*id));
        match top {
            Some(window)
                if window.focused
                    && window.workspace.is_some()
                    && window.workspace == self.focused_workspace =>
            {
                1.min(count - 1)
            }
            _ => 0,
        }
    }

    /// Opens the switcher with a fresh recency snapshot.
    pub fn open(
        &mut self,
        windows: &[SwitcherWindow],
        back: bool,
        focused_workspace: Option<u32>,
        now_ms: u64,
    ) {
        self.windows = windows.to_vec();
        self.focused_workspace = focused_workspace;
        self.rows = self.ranked_ids(&self.windows);
        self.opened_back = back;
        self.moved = false;
        self.pointer_live = false;
        self.pointer_start = None;
        self.index = self.start_index();
        self.open = true;
        self.closed_at_ms = None;
        self.opened_at_ms = now_ms;
    }

    /// Alt+Tab pressed: opens on first press, then cycles while open.
    pub fn step(
        &mut self,
        windows: &[SwitcherWindow],
        delta: i32,
        focused_workspace: Option<u32>,
        now_ms: u64,
    ) {
        if self.open {
            self.move_by(delta);
        } else {
            self.open(windows, delta < 0, focused_workspace, now_ms);
        }
    }

    pub fn move_by(&mut self, delta: i32) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        self.moved = true;
        self.index = (self.index as i32 + delta).rem_euclid(count as i32) as usize;
    }

    pub fn move_line(&mut self, delta: i32, cols: usize) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let cols = cols.max(1);
        let lines = count.div_ceil(cols);
        self.moved = true;
        let to = self.index as i32 + delta * cols as i32;
        if to >= 0 && (to as usize) < count {
            self.index = to as usize;
        } else if delta > 0 && self.index / cols + 1 < lines {
            self.index = count - 1;
        }
    }

    pub fn jump(&mut self, index: usize) {
        if self.rows.is_empty() {
            return;
        }
        self.moved = true;
        self.index = index.min(self.rows.len() - 1);
    }

    pub fn selected_id(&self) -> Option<u64> {
        self.rows.get(self.index).copied()
    }

    pub fn window(&self, id: u64) -> Option<&SwitcherWindow> {
        self.windows.iter().find(|window| window.id == id)
    }

    pub fn row_of(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|row| *row == id)
    }

    /// Commits the selection (or `index`) and hides.
    pub fn commit(&mut self, index: Option<usize>, now_ms: u64) -> Option<SwitcherEvent> {
        let idx = index.unwrap_or(self.index);
        let id = self.rows.get(idx).copied();
        self.hide(now_ms);
        id.map(SwitcherEvent::Focus)
    }

    /// Closes the selected (or `index`) window without hiding the switcher.
    pub fn close_at(&mut self, index: Option<usize>) -> Option<SwitcherEvent> {
        let idx = index.unwrap_or(self.index);
        self.rows.get(idx).copied().map(SwitcherEvent::Close)
    }

    pub fn hide(&mut self, now_ms: u64) {
        if !self.open {
            return;
        }
        self.open = false;
        self.closed_at_ms = Some(now_ms);
        self.pointer_live = false;
        self.pointer_start = None;
    }

    /// Alt released: accepts the current selection, or cancels if `accept` is
    /// false. A hidden switcher emits nothing.
    pub fn release(&mut self, accept: bool, now_ms: u64) -> Option<SwitcherEvent> {
        if !self.open {
            return None;
        }
        if accept {
            self.commit(None, now_ms)
        } else {
            self.hide(now_ms);
            Some(SwitcherEvent::Cancelled)
        }
    }

    pub fn cancel(&mut self, now_ms: u64) -> Option<SwitcherEvent> {
        if !self.open {
            return None;
        }
        self.hide(now_ms);
        Some(SwitcherEvent::Cancelled)
    }

    pub fn handle_key(
        &mut self,
        key: SwitcherKey,
        cols: usize,
        now_ms: u64,
    ) -> Option<SwitcherEvent> {
        if !self.open {
            return None;
        }
        match key {
            SwitcherKey::Escape => self.cancel(now_ms),
            SwitcherKey::Tab | SwitcherKey::Right => {
                self.move_by(1);
                None
            }
            SwitcherKey::BackTab | SwitcherKey::Left => {
                self.move_by(-1);
                None
            }
            SwitcherKey::Down => {
                self.move_line(1, cols);
                None
            }
            SwitcherKey::Up => {
                self.move_line(-1, cols);
                None
            }
            SwitcherKey::Home => {
                self.jump(0);
                None
            }
            SwitcherKey::End => {
                self.jump(usize::MAX);
                None
            }
            SwitcherKey::Enter | SwitcherKey::Space => self.commit(None, now_ms),
            SwitcherKey::Delete => self.close_at(None),
        }
    }

    /// Pointer travel gate: hover only takes over once the pointer moved more
    /// than 6 px from where the switcher opened.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        if self.pointer_live {
            return true;
        }
        match self.pointer_start {
            None => {
                self.pointer_start = Some((x, y));
                false
            }
            Some((sx, sy)) => {
                if (x - sx).abs() + (y - sy).abs() > 6.0 {
                    self.pointer_live = true;
                }
                self.pointer_live
            }
        }
    }

    pub fn pointer_hover(&mut self, index: usize, x: f32, y: f32) {
        if !self.pointer_moved(x, y) {
            return;
        }
        if index < self.rows.len() {
            self.moved = true;
            self.index = index;
        }
    }

    pub fn click(&mut self, index: usize, now_ms: u64) -> Option<SwitcherEvent> {
        if !self.open {
            return None;
        }
        self.commit(Some(index), now_ms)
    }

    pub fn middle_click(&mut self, index: usize) -> Option<SwitcherEvent> {
        if !self.open {
            return None;
        }
        self.close_at(Some(index))
    }

    /// Removes windows that closed while the switcher is up, keeping the
    /// current selection on the same window when it still exists.
    pub fn prune(&mut self, live_ids: &HashSet<u64>) {
        let keep = self.selected_id();
        let before = self.rows.len();
        self.rows.retain(|id| live_ids.contains(id));
        if self.rows.len() == before {
            return;
        }
        if let Some(keep) = keep.and_then(|id| self.row_of(id)) {
            self.index = keep;
        } else if self.rows.is_empty() {
            self.index = 0;
        } else {
            self.index = self.index.min(self.rows.len() - 1);
        }
    }

    /// Reorders rows after a refresh without admitting new windows, preserving
    /// a manual selection (matching `Switcher.reorder`).
    pub fn reorder(&mut self, windows: &[SwitcherWindow], focused_workspace: Option<u32>) {
        self.windows = windows.to_vec();
        self.focused_workspace = focused_workspace;
        let have: HashSet<u64> = self.rows.iter().copied().collect();
        let order: Vec<u64> = self
            .ranked_ids(&self.windows)
            .into_iter()
            .filter(|id| have.contains(id))
            .collect();
        if order == self.rows {
            return;
        }
        let keep = self.selected_id();
        self.rows = order;
        self.index = if self.moved {
            keep.and_then(|id| self.row_of(id)).unwrap_or(0)
        } else {
            self.start_index()
        };
    }

    /// 0 → 1 reveal factor (`Switcher.qml` reveal transition).
    pub fn reveal_at(&self, now_ms: u64, look: &LookConfig) -> f32 {
        if self.open {
            let dur = look.ms(SWITCHER_OPEN_MS).max(1.0);
            let t = (now_ms.saturating_sub(self.opened_at_ms) as f32 / dur).clamp(0.0, 1.0);
            1.0 - (1.0 - t).powi(3)
        } else if let Some(closed) = self.closed_at_ms {
            let dur = look.ms(SWITCHER_CLOSE_MS).max(1.0);
            let t = (now_ms.saturating_sub(closed) as f32 / dur).clamp(0.0, 1.0);
            (1.0 - t).powi(3)
        } else {
            0.0
        }
    }

    pub fn is_visible(&self, now_ms: u64, look: &LookConfig) -> bool {
        self.open || self.reveal_at(now_ms, look) > 0.01
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitcherFit {
    pub tile_w: f32,
    pub thumb_h: f32,
    pub tile_h: f32,
    pub cols: usize,
    pub lines: usize,
    pub avail_h: f32,
    pub full_w: f32,
    pub full_h: f32,
    pub view_h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherTile {
    pub index: usize,
    pub id: u64,
    /// Full tile hit rect (preview + caption).
    pub rect: Rect,
    pub thumb: Rect,
    pub shot: Rect,
    pub caption: Rect,
    pub badge: Option<Rect>,
    pub close: Option<Rect>,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherLayout {
    pub screen_w: f32,
    pub screen_h: f32,
    pub card: Rect,
    pub view: Rect,
    pub fit: SwitcherFit,
    pub tiles: Vec<SwitcherTile>,
    pub reveal: f32,
    pub scroll_y: f32,
    pub pad: f32,
    pub foot_h: f32,
    pub footer: Rect,
    pub empty: bool,
    pub inner_w: f32,
    /// Effective window aspect used to crop previews.
    pub aspect: f32,
}

impl SwitcherLayout {
    pub fn hit_test(&self, x: f32, y: f32) -> SwitcherHit {
        let mut hit = if self.card.contains(x, y) {
            SwitcherHit::Card
        } else {
            SwitcherHit::Backdrop
        };
        for tile in &self.tiles {
            if let Some(close) = tile.close {
                if close.contains(x, y) {
                    return SwitcherHit::Close(tile.index);
                }
            }
            if tile.rect.contains(x, y) {
                hit = SwitcherHit::Tile(tile.index);
            }
        }
        hit
    }

    /// Column count needed for up/down keyboard navigation.
    pub fn cols(&self) -> usize {
        self.fit.cols.max(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherHit {
    Tile(usize),
    Close(usize),
    /// Inside the card but not on a tile.
    Card,
    Backdrop,
}

/// Computes card/tile geometry matching `Switcher.qml`'s `fit` search.
pub fn switcher_layout(
    state: &SwitcherState,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> SwitcherLayout {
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
    let pad = look.dp(16.0).max(4.0);
    let gap = look.dp(18.0).max(4.0);
    let foot_h = look.dp(40.0).max(16.0);
    let small_gap = look.dp(12.0);
    let count = state.rows.len();
    let n = count.max(1);
    let aspect = if width > 0.0 && height > 0.0 {
        (width / height).clamp(1.3, 2.4)
    } else {
        1.78
    };
    let thumb_h = |w: f32| (w / aspect).round().max(1.0);
    let tile_h = |w: f32| thumb_h(w) + look.dp(8.0) + look.dp(20.0);

    let avail_w = (width - look.dp(160.0)).max(look.dp(360.0)) - pad * 2.0 - small_gap;
    let avail_h = (height * 0.8).max(look.dp(260.0)) - pad * 2.0 - foot_h - small_gap;
    let min_w = look.dp(168.0).max(32.0);
    let max_w = look.dp(264.0).max(min_w);
    let step = look.dp(8.0).max(1.0);

    let mut w = max_w;
    let mut iterations = 0usize;
    let fit = loop {
        let h = tile_h(w);
        let cols = (((avail_w + gap) / (w + gap)).floor().max(1.0) as usize)
            .min(n)
            .max(1);
        let lines = count.div_ceil(cols);
        let full_w = cols as f32 * w + (cols.saturating_sub(1)) as f32 * gap;
        let full_h = if lines == 0 {
            0.0
        } else {
            lines as f32 * h + (lines.saturating_sub(1)) as f32 * gap
        };
        let view_h = full_h.min(avail_h);
        let candidate = SwitcherFit {
            tile_w: w,
            thumb_h: thumb_h(w),
            tile_h: h,
            cols,
            lines,
            avail_h,
            full_w,
            full_h,
            view_h,
        };
        if full_h <= avail_h + 0.001 || w - step < min_w || iterations >= 200 {
            break candidate;
        }
        w -= step;
        iterations += 1;
    };

    // Keep the selected tile in view when the grid overflows vertically.
    let mut scroll_y = 0.0_f32;
    let content_h = (fit.full_h + small_gap).max(0.0);
    let view_content_h = (fit.view_h + small_gap).max(0.0);
    if count > 0 && content_h > view_content_h + 1.0 {
        let selected = state.index.min(count - 1);
        let cols = fit.cols.max(1);
        let top = (selected / cols) as f32 * (fit.tile_h + gap);
        let bottom = top + fit.tile_h + small_gap;
        if top < scroll_y {
            scroll_y = top;
        } else if bottom > scroll_y + fit.view_h + small_gap {
            scroll_y = bottom - (fit.view_h + small_gap);
        }
        let max_scroll = (content_h - view_content_h).max(0.0);
        scroll_y = scroll_y.clamp(0.0, max_scroll);
    }

    let inner_w = (fit.full_w + small_gap).max(look.dp(520.0)).max(1.0);
    let card_w = (inner_w + pad * 2.0).round();
    let body_h = if count > 0 {
        fit.view_h + small_gap
    } else {
        look.dp(132.0)
    };
    let card_h = (body_h + pad * 2.0 + foot_h).round();
    let card = Rect {
        x: ((width - card_w) * 0.5).round(),
        y: ((height - card_h) * 0.5).round(),
        w: card_w,
        h: card_h,
    };
    let view = Rect {
        x: card.x + pad + ((inner_w - fit.full_w - small_gap) * 0.5).round(),
        y: card.y + pad,
        w: fit.full_w + small_gap,
        h: fit.view_h + small_gap,
    };
    let grid_x = view.x + look.dp(6.0);
    let grid_y = view.y + look.dp(6.0) - scroll_y;
    let cols = fit.cols.max(1);
    let mut tiles = Vec::with_capacity(count);
    for (index, id) in state.rows.iter().enumerate() {
        let line = index / cols;
        let in_line = cols.min(count.saturating_sub(line * cols)).max(1);
        let cell_x = (cols - in_line) as f32 * (fit.tile_w + gap) * 0.5
            + (index % cols) as f32 * (fit.tile_w + gap);
        let cell_y = line as f32 * (fit.tile_h + gap);
        let rect = Rect {
            x: grid_x + cell_x,
            y: grid_y + cell_y,
            w: fit.tile_w,
            h: fit.tile_h,
        };
        let thumb = Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: fit.thumb_h,
        };
        let inset = look.dp(5.0);
        let shot = Rect {
            x: thumb.x + inset,
            y: thumb.y + inset,
            w: (thumb.w - inset * 2.0).max(1.0),
            h: (thumb.h - inset * 2.0).max(1.0),
        };
        let selected = index == state.index;
        let window = state.window(*id);
        let badge = window.and_then(|w| w.workspace_badge()).map(|label| {
            let badge_h = look.dp(22.0);
            let badge_size = look.fs(11.0).max(8.0);
            let badge_w = (label.chars().count() as f32 * badge_size * 0.56 + look.dp(14.0))
                .max(look.dp(28.0))
                .min(shot.w - look.dp(12.0));
            let bx = if shot.w >= badge_w + look.dp(12.0) {
                shot.x + look.dp(6.0)
            } else {
                (shot.x + (shot.w - badge_w) * 0.5).round()
            };
            Rect {
                x: bx,
                y: shot.y + shot.h - badge_h - look.dp(6.0),
                w: badge_w,
                h: badge_h,
            }
        });
        let close = selected.then(|| {
            let size = look.dp(24.0);
            Rect {
                x: shot.x + shot.w - size - look.dp(6.0),
                y: shot.y + look.dp(6.0),
                w: size,
                h: size,
            }
        });
        let caption_y = thumb.y + thumb.h + look.dp(8.0);
        let caption = Rect {
            x: rect.x,
            y: caption_y,
            w: rect.w,
            h: look.dp(20.0),
        };
        tiles.push(SwitcherTile {
            index,
            id: *id,
            rect,
            thumb,
            shot,
            caption,
            badge,
            close,
            selected,
        });
    }
    let footer = Rect {
        x: card.x + pad + look.dp(8.0),
        y: card.y + card.h - pad - foot_h,
        w: (card.w - pad * 2.0 - look.dp(16.0)).max(1.0),
        h: foot_h,
    };
    SwitcherLayout {
        screen_w: width,
        screen_h: height,
        card,
        view,
        fit,
        tiles,
        reveal: state.reveal_at(now_ms, look),
        scroll_y,
        pad,
        foot_h,
        footer,
        empty: count == 0,
        inner_w,
        aspect,
    }
}

#[derive(Clone, Debug)]
pub struct SwitcherUi {
    pub scene: Scene,
    pub layout: SwitcherLayout,
    /// Blur strength for the card region.
    pub blur_radius: f32,
    /// Card region (in screen coordinates) that receives the blur.
    pub blur_region: Rect,
}

impl SwitcherUi {
    pub fn hit_test(&self, x: f32, y: f32) -> SwitcherHit {
        self.layout.hit_test(x, y)
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, color[3] * alpha.clamp(0.0, 1.0))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".into();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Builds the full-output switcher overlay scene.
pub fn build_switcher_ui(
    state: &SwitcherState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> SwitcherUi {
    let layout = switcher_layout(state, look, width, height, now_ms);
    let width = layout.screen_w;
    let height = layout.screen_h;
    let reveal = layout.reveal.clamp(0.0, 1.0);
    let mut scene = Scene::new([0.0; 4]);

    let scrim_alpha = if look.blur > 0.0 { 0.28 } else { 0.45 };
    scene.vignette(
        0.0,
        0.0,
        width,
        height,
        color_alpha(rgba(theme.scrim, 1.0), scrim_alpha * reveal),
        0.80,
    );
    if reveal <= 0.001 {
        return SwitcherUi {
            scene,
            layout,
            blur_radius: 0.0,
            blur_region: Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
        };
    }

    let card = layout.card;
    let card_fill = color_alpha(
        rgba(theme.surface_container, 1.0),
        look.glass_alpha.max(0.9) * reveal,
    );
    let card_border = color_alpha(rgba(theme.outline_variant, 1.0), 0.35 * reveal);
    scene.outlined_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        look.rad(28.0),
        1.0,
        card_fill,
        card_border,
    );

    let slide = (1.0 - reveal) * look.dp(10.0);
    let caption_size = look.dp(13.0).max(9.0);
    let badge_size = look.fs(11.0).max(8.0);

    for tile in &layout.tiles {
        let Some(window) = state.window(tile.id) else {
            continue;
        };
        let selected = tile.selected;
        let scale = if selected { 1.03 } else { 1.0 };
        let scale_rect = |rect: Rect| -> Rect {
            Rect {
                x: rect.cx() - rect.w * scale * 0.5,
                y: rect.cy() - rect.h * scale * 0.5 + slide,
                w: rect.w * scale,
                h: rect.h * scale,
            }
        };
        let thumb = scale_rect(tile.thumb);
        let shot = scale_rect(tile.shot);
        let radius = if selected {
            look.rad(18.0)
        } else {
            look.rad(12.0)
        };
        let thumb_fill = if selected {
            rgba(theme.surface_container_highest, 1.0)
        } else {
            rgba(theme.surface_container_high, 1.0)
        };
        let thumb_fill = color_alpha(thumb_fill, reveal);
        if selected {
            scene.outlined_round_rect(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                radius,
                3.0,
                thumb_fill,
                color_alpha(rgba(theme.primary, 1.0), reveal),
            );
        } else {
            scene.round_rect(thumb.x, thumb.y, thumb.w, thumb.h, radius, thumb_fill);
        }

        let shot_radius = (radius - look.dp(5.0)).max(look.dp(6.0));
        let shot_fill = color_alpha(rgba(theme.surface_container_lowest, 1.0), 0.95 * reveal);
        let shot_border = if selected {
            color_alpha(rgba(theme.primary, 1.0), reveal)
        } else {
            color_alpha(rgba(theme.on_surface, 1.0), 0.25 * reveal)
        };
        scene.outlined_round_rect(
            shot.x,
            shot.y,
            shot.w,
            shot.h,
            shot_radius,
            if selected { 2.0 } else { 1.0 },
            shot_fill,
            shot_border,
        );

        // Window preview proxy: a cropped inner rectangle with the app glyph.
        // Real live thumbnails are composited by the Wayland layer over the
        // returned layout tile rects (`tiles[i].shot`).
        let inner_margin = look.dp(14.0);
        let icon_size = (shot.h * 0.42).min(look.dp(56.0)).max(14.0);
        scene.text_anchored(
            shot.cx(),
            icon_vcenter(shot.cy() - look.dp(6.0), icon_size),
            "select_window",
            icon_size,
            400,
            color_alpha(rgba(theme.on_surface_variant, 1.0), 0.45 * reveal),
            FontFamily::Icons,
            TextAnchor::Center,
        );

        // Workspace badge (chip). Anchor to the painted shot, not the
        // layout rect: on the selected tile the shot scales up around its
        // centre, so a layout-anchored chip floats too high inside it.
        if let Some(tile_badge) = tile.badge {
            let badge = Rect {
                x: if shot.w >= tile_badge.w + look.dp(12.0) {
                    shot.x + look.dp(6.0)
                } else {
                    shot.cx() - tile_badge.w * 0.5
                },
                y: shot.y + shot.h - tile_badge.h - look.dp(6.0),
                w: tile_badge.w,
                h: tile_badge.h,
            };
            if badge.w > look.dp(20.0) && badge.h > 0.0 {
                let here =
                    window.workspace.is_some() && window.workspace == state.focused_workspace;
                let fill = if here {
                    color_alpha(rgba(theme.primary, 1.0), reveal)
                } else {
                    color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92 * reveal)
                };
                scene.round_rect(badge.x, badge.y, badge.w, badge.h, badge.h * 0.5, fill);
                let text_color = if here {
                    color_alpha(rgba(theme.on_primary, 1.0), reveal)
                } else {
                    color_alpha(rgba(theme.on_surface, 1.0), reveal)
                };
                if let Some(label) = window.workspace_badge() {
                    let max_chars = ((badge.w - look.dp(10.0)) / (badge_size * 0.56))
                        .floor()
                        .max(1.0) as usize;
                    let label = truncate_chars(&label, max_chars);
                    scene.text_anchored(
                        badge.cx(),
                        text_vcenter(badge.cy(), badge_size),
                        label,
                        badge_size,
                        500,
                        text_color,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
            }
        }

        // Caption: icon glyph + elided window title, centered under the thumb.
        let label = truncate_chars(
            &window.label(),
            ((tile.rect.w - look.dp(22.0)) / (caption_size * 0.56))
                .floor()
                .max(1.0) as usize,
        );
        let label_color = if selected {
            color_alpha(rgba(theme.primary, 1.0), reveal)
        } else {
            color_alpha(rgba(theme.on_surface_variant, 1.0), reveal)
        };
        let caption_cy = tile.caption.cy() + slide;
        let icon_box = look.dp(16.0);
        let gap = look.dp(6.0);
        let text_w = crate::render::paint::full_text_width(&label, caption_size, 0.0)
            .min((tile.rect.w - icon_box - gap).max(0.0));
        let row_x = tile.rect.cx() - (icon_box + gap + text_w) * 0.5;
        let icon_x = row_x + icon_box * 0.5;
        scene.text_anchored(
            icon_x,
            icon_vcenter(caption_cy, icon_box),
            "select_window",
            icon_box,
            400,
            label_color,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text_anchored(
            row_x + icon_box + gap,
            text_vcenter(caption_cy, caption_size),
            label,
            caption_size,
            if selected { 620 } else { 480 },
            label_color,
            FontFamily::Sans,
            TextAnchor::Start,
        );

        // Selected tile shows a close button (top-right of the preview),
        // anchored to the painted shot like the badge above.
        if let Some(tile_close) = tile.close {
            let close = Rect {
                x: shot.x + shot.w - tile_close.w - look.dp(6.0),
                y: shot.y + look.dp(6.0),
                w: tile_close.w,
                h: tile_close.h,
            };
            scene.round_rect(
                close.x,
                close.y,
                close.w,
                close.h,
                close.w * 0.5,
                color_alpha(rgba(theme.surface_container_highest, 1.0), 0.96 * reveal),
            );
            let glyph = look.dp(14.0);
            scene.text_anchored(
                close.cx(),
                icon_vcenter(close.cy(), glyph),
                "close",
                glyph,
                400,
                color_alpha(rgba(theme.on_surface, 1.0), reveal),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        let _ = inner_margin;
    }

    // Empty state.
    if layout.empty {
        let icon_size = look.dp(36.0);
        let center_x = card.cx();
        let center_y = card.y + layout.pad + (card.h - layout.pad * 2.0 - layout.foot_h) * 0.5;
        scene.text_anchored(
            center_x,
            icon_vcenter(center_y - look.dp(14.0), icon_size),
            "select_window",
            icon_size,
            400,
            color_alpha(rgba(theme.on_surface_variant, 1.0), reveal),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let title_size = look.fs(16.0).max(12.0);
        scene.text_anchored(
            center_x,
            text_vcenter(center_y + look.dp(24.0), title_size),
            "No windows open",
            title_size,
            500,
            color_alpha(rgba(theme.on_surface_variant, 1.0), reveal),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // Footer: window count + shortcut hint.
    let footer = layout.footer;
    let foot_label = look.fs(12.0).max(9.0);
    let count_text = if layout.tiles.len() == 1 {
        "1 window".to_owned()
    } else {
        format!("{} windows", layout.tiles.len())
    };
    let count_cy =
        card.y + card.h - (layout.foot_h + layout.pad * 0.5) * 0.5 - layout.pad * 0.25 + slide;
    let foot_icon = look.dp(16.0);
    scene.text(
        footer.x,
        icon_vcenter(count_cy, foot_icon),
        "select_window",
        foot_icon,
        400,
        color_alpha(rgba(theme.on_surface_variant, 1.0), reveal),
        FontFamily::Icons,
    );
    scene.text(
        footer.x + look.dp(22.0),
        text_vcenter(count_cy, foot_label),
        count_text,
        foot_label,
        500,
        color_alpha(rgba(theme.on_surface_variant, 1.0), reveal),
        FontFamily::Sans,
    );
    let hint = if layout.empty {
        "Esc to close"
    } else {
        "Tab to move  ·  Enter to switch  ·  Del to close  ·  Esc to cancel"
    };
    scene.text_anchored(
        footer.right(),
        text_vcenter(count_cy, foot_label),
        hint,
        foot_label,
        450,
        color_alpha(rgba(theme.on_surface_variant, 1.0), 0.72 * reveal),
        FontFamily::Sans,
        TextAnchor::End,
    );
    let _ = line_height(foot_label);
    let _ = height;

    SwitcherUi {
        scene,
        blur_radius: look.blur * 64.0 * reveal,
        blur_region: Rect {
            x: card.x,
            y: card.y,
            w: card.w,
            h: card.h,
        },
        layout,
    }
}

// Keep `Scene` text helper import used across configurations.
#[allow(dead_code)]
fn _switcher_text_metrics(size: f32) -> f32 {
    line_height(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> LookConfig {
        let mut look = LookConfig::default();
        look.blur = 0.5;
        look.glass_alpha = 0.6;
        look
    }

    fn window(id: u64, title: &str, ws: u32, focused: bool, history: u64) -> SwitcherWindow {
        let mut w = SwitcherWindow::new(id, title, "org.example.App");
        w.workspace = Some(ws);
        w.focused = focused;
        w.focus_history = history;
        w.aspect = 1.6;
        w
    }

    fn sample_windows() -> Vec<SwitcherWindow> {
        vec![
            window(1, "Editor", 1, true, 10),
            window(2, "Browser", 1, false, 4),
            window(3, "Terminal", 2, false, 7),
            window(4, "Music", 2, false, 2),
            window(5, "Scratch", 1, false, 1),
        ]
    }

    #[test]
    fn recency_order_uses_stamps_then_history() {
        let look = look();
        let mut state = SwitcherState::new();
        let mut windows = sample_windows();
        windows[4].workspace = None;
        windows[4].workspace_name = Some("special:scratch".into());
        let order = state.ranked_ids(&windows);
        // No stamps yet: focus history ascending, id tiebreak. Special still valid.
        assert_eq!(order, vec![5, 4, 2, 3, 1]);
        state.note_focus(3);
        state.note_focus(1);
        let order = state.ranked_ids(&windows);
        assert_eq!(&order[..2], &[1, 3]);
        // Windows without any workspace are skipped.
        windows.push({
            let mut w = window(6, "Ghost", 1, false, 0);
            w.workspace = None;
            w
        });
        assert!(!state.ranked_ids(&windows).contains(&6));
        // Open sets rows and reveal transitions.
        state.open(&windows, false, Some(1), 0);
        assert!(state.open);
        assert_eq!(state.rows.len(), 5);
        assert_eq!(state.reveal_at(0, &look), 0.0);
        assert!(state.reveal_at(50, &look) > 0.0);
        assert!((state.reveal_at(5_000, &look) - 1.0).abs() < 1e-6);
        state.hide(5_000);
        assert!(state.is_visible(5_010, &look));
        assert_eq!(state.reveal_at(6_000, &look), 0.0);
    }

    #[test]
    fn start_index_skips_current_and_back_opens_last() {
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        // Rows without stamps: 5,4,2,3,1. Top row is id 5 (not focused) -> index 0.
        state.open(&windows, false, Some(1), 0);
        assert_eq!(state.selected_id(), Some(5));
        // Make focused window top row and on the focused workspace -> start at 1.
        let mut ws = sample_windows();
        ws[0].focus_history = 0;
        state.open(&ws, false, Some(1), 0);
        assert_eq!(state.rows[0], 1);
        assert_eq!(state.index, 1); // skips itself to the next recent window
        assert_eq!(state.selected_id(), Some(5));
        // Focused top row on another workspace starts at 0.
        state.open(&ws, false, Some(2), 0);
        assert_eq!(state.index, 0);
        // Backwards open begins on the last row.
        state.open(&ws, true, Some(1), 0);
        assert_eq!(state.index, state.rows.len() - 1);
        // Single window.
        state.open(&ws[..1], false, Some(1), 0);
        assert_eq!(state.index, 0);
    }

    #[test]
    fn cycling_commit_cancel_and_release() {
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        let n = state.rows.len();
        assert_eq!(n, 5);
        let first = state.selected_id().unwrap();
        state.move_by(1);
        assert_ne!(state.selected_id().unwrap(), first);
        assert!(state.moved);
        state.move_by(-1);
        assert_eq!(state.selected_id().unwrap(), first);
        // Wrap backwards.
        state.move_by(-1);
        assert_eq!(state.index, n - 1);
        // Commit returns selected id and hides.
        let expected = state.selected_id().unwrap();
        assert_eq!(
            state.commit(None, 100),
            Some(SwitcherEvent::Focus(expected))
        );
        assert!(!state.open);
        // Release after hidden emits nothing.
        assert_eq!(state.release(true, 200), None);
        // Step opens when closed.
        state.step(&windows, 1, Some(1), 300);
        assert!(state.open);
        // Tab cycles forward, Shift+Tab / Backtab backward.
        let start = state.index;
        assert_eq!(state.handle_key(SwitcherKey::Tab, 3, 310), None);
        assert_eq!(state.index, (start + 1) % n);
        assert_eq!(state.handle_key(SwitcherKey::BackTab, 3, 320), None);
        assert_eq!(state.index, start);
        assert_eq!(state.handle_key(SwitcherKey::Left, 3, 330), None);
        assert_eq!(state.index, (start + n - 1) % n);
        // Escape cancels.
        assert_eq!(
            state.handle_key(SwitcherKey::Escape, 3, 340),
            Some(SwitcherEvent::Cancelled)
        );
        assert!(!state.open);
        // Release accepts the current selection.
        state.open(&windows, false, Some(1), 400);
        state.move_by(2);
        let picked = state.selected_id().unwrap();
        assert_eq!(state.release(true, 450), Some(SwitcherEvent::Focus(picked)));
        // Release accept=false cancels.
        state.open(&windows, false, Some(1), 500);
        assert_eq!(state.release(false, 550), Some(SwitcherEvent::Cancelled));
        assert!(!state.open);
    }

    #[test]
    fn home_end_enter_delete_and_close_flow() {
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        state.handle_key(SwitcherKey::End, 3, 1);
        assert_eq!(state.index, state.rows.len() - 1);
        state.handle_key(SwitcherKey::Home, 3, 2);
        assert_eq!(state.index, 0);
        // Delete reports the close request but keeps switcher open.
        let victim = state.selected_id().unwrap();
        assert_eq!(
            state.handle_key(SwitcherKey::Delete, 3, 3),
            Some(SwitcherEvent::Close(victim))
        );
        assert!(state.open);
        // Middle click closes a specific tile.
        assert_eq!(
            state.middle_click(1),
            Some(SwitcherEvent::Close(state.rows[1]))
        );
        // Enter commits.
        let expected = state.selected_id().unwrap();
        assert_eq!(
            state.handle_key(SwitcherKey::Enter, 3, 4),
            Some(SwitcherEvent::Focus(expected))
        );
        assert!(!state.open);
    }

    #[test]
    fn line_movement_and_wrap_edges() {
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        state.index = 0;
        state.move_line(1, 3);
        assert_eq!(state.index, 3);
        state.move_line(1, 3); // would be 6 >= 5 and on last line -> stays
        assert_eq!(state.index, 3);
        state.move_line(1, 3); // on last line? 3/3=1, lines=2 -> no move
        assert_eq!(state.index, 3);
        state.index = 0;
        state.move_line(-1, 3); // above first row -> stays
        assert_eq!(state.index, 0);
        state.index = 3;
        state.move_line(-1, 3);
        assert_eq!(state.index, 0);
        state.move_line(1, 3);
        state.index = 1;
        state.move_line(1, 3); // 4 < 5
        assert_eq!(state.index, 4);
    }

    #[test]
    fn prune_and_reorder_preserve_selection() {
        let mut windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        state.move_by(2);
        let keep = state.selected_id().unwrap();
        // Close a different window while open.
        let live: HashSet<u64> = state.rows.iter().copied().filter(|id| *id != 4).collect();
        state.prune(&live);
        assert_eq!(state.selected_id(), Some(keep));
        assert!(!state.rows.contains(&4));
        // Closing the selected window moves selection to a valid row.
        let selected = state.selected_id().unwrap();
        let live: HashSet<u64> = state
            .rows
            .iter()
            .copied()
            .filter(|id| *id != selected)
            .collect();
        state.prune(&live);
        assert!(state.selected_id().is_some());
        assert!(state.index < state.rows.len());

        // Reorder: new focus stamp moves window 3 to top, manual selection kept.
        state.open(&windows, false, Some(1), 0);
        state.move_by(1);
        let keep = state.selected_id().unwrap();
        state.note_focus(3);
        state.reorder(&windows, Some(1));
        assert_eq!(state.selected_id(), Some(keep));
        windows.push(window(9, "New", 1, false, 0));
        state.reorder(&windows, Some(1));
        assert!(!state.rows.contains(&9)); // new windows wait for next open
    }

    #[test]
    fn layout_grid_fit_and_hit_testing() {
        let look = look();
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        let layout = switcher_layout(&state, &look, 1920.0, 1080.0, 500);
        assert_eq!(layout.tiles.len(), 5);
        assert!(!layout.empty);
        assert!(layout.fit.tile_w >= look.dp(168.0) - 0.01);
        assert!(layout.fit.tile_w <= look.dp(264.0) + 0.01);
        assert!(layout.fit.cols >= 1);
        assert!(layout.fit.lines * layout.fit.cols >= 5);
        // Tiles don't overlap.
        for (i, a) in layout.tiles.iter().enumerate() {
            for b in layout.tiles.iter().skip(i + 1) {
                let overlap = a.rect.x < b.rect.right()
                    && b.rect.x < a.rect.right()
                    && a.rect.y < b.rect.bottom()
                    && b.rect.y < a.rect.bottom();
                assert!(!overlap, "tiles {i} and {} overlap", b.index);
            }
        }
        // Card centered and contains the view.
        assert!((layout.card.cx() - 960.0).abs() <= 1.0);
        assert!((layout.card.cy() - 540.0).abs() <= 1.0);
        assert!(layout.card.x <= layout.view.x);
        // Hit test: center of each tile, close button on selected, card gaps, backdrop.
        for tile in &layout.tiles {
            assert_eq!(
                layout.hit_test(tile.rect.cx(), tile.rect.cy()),
                SwitcherHit::Tile(tile.index)
            );
        }
        let selected = layout.tiles.iter().find(|t| t.selected).unwrap();
        let close = selected.close.unwrap();
        assert_eq!(
            layout.hit_test(close.cx(), close.cy()),
            SwitcherHit::Close(selected.index)
        );
        assert_eq!(
            layout.hit_test(layout.card.x + 2.0, layout.card.y + 2.0),
            SwitcherHit::Card
        );
        assert_eq!(layout.hit_test(5.0, 5.0), SwitcherHit::Backdrop);
    }

    #[test]
    fn layout_handles_many_windows_and_empty_state() {
        let look = look();
        let mut windows: Vec<SwitcherWindow> = (0..40)
            .map(|i| window(i + 1, &format!("Window {i}"), (i % 4 + 1) as u32, i == 0, i))
            .collect();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        let layout = switcher_layout(&state, &look, 1366.0, 768.0, 500);
        assert_eq!(layout.tiles.len(), 40);
        // Overflow scrolls to keep the selected tile inside the view.
        state.jump(39);
        let layout = switcher_layout(&state, &look, 1366.0, 768.0, 500);
        assert!(layout.fit.full_h > layout.fit.view_h);
        let selected = layout.tiles.iter().find(|t| t.selected).unwrap();
        assert!(selected.rect.y >= layout.view.y - 0.5);
        assert!(selected.rect.bottom() <= layout.view.bottom() + 0.5);

        // Empty state.
        state.open(&windows[..0], false, Some(1), 0);
        let layout = switcher_layout(&state, &look, 1920.0, 1080.0, 500);
        assert!(layout.empty);
        assert!(layout.tiles.is_empty());
        let ui = build_switcher_ui(&state, &ThemePalette::default(), &look, 1920.0, 1080.0, 500);
        assert_eq!(ui.hit_test(5.0, 5.0), SwitcherHit::Backdrop);
        assert!(ui.scene.texts.iter().any(|t| t.text == "No windows open"));
        windows.clear();
    }

    #[test]
    fn scene_paints_tiles_badges_and_close_button() {
        let look = look();
        let theme = ThemePalette::default();
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        state.jump(2);
        let ui = build_switcher_ui(&state, &theme, &look, 1920.0, 1080.0, 500);
        assert!(!ui.scene.rects.is_empty());
        assert!(!ui.scene.texts.is_empty());
        assert!(ui.scene.texts.iter().any(|t| t.text == "Terminal"));
        assert!(ui.scene.texts.iter().any(|t| t.text.contains("windows")));
        assert!(ui.scene.texts.iter().any(|t| t.text == "Workspace 2"));
        assert!(ui.blur_radius > 0.0);
        // Special workspace badge label.
        let mut special = SwitcherWindow::new(9, "Scratch", "kit.scratch");
        special.workspace = None;
        special.workspace_name = Some("special:scratchpad".into());
        assert_eq!(special.workspace_badge().as_deref(), Some("Scratchpad"));
        assert!(special.is_special());
        assert_eq!(special.label(), "Scratch");
        let empty_title = SwitcherWindow::new(10, "", "org.gnome.Calculator");
        assert_eq!(empty_title.label(), "Calculator");
    }

    #[test]
    fn pointer_travel_gate_and_hover() {
        let windows = sample_windows();
        let mut state = SwitcherState::new();
        state.open(&windows, false, Some(1), 0);
        let start_index = state.index;
        state.pointer_hover(2, 100.0, 100.0);
        assert_eq!(state.index, start_index); // just resting at open
        state.pointer_hover(2, 103.0, 102.0); // travel 5 <= 6
        assert_eq!(state.index, start_index);
        state.pointer_hover(2, 110.0, 100.0); // travel 10 > 6 -> live
        assert_eq!(state.index, 2);
        assert_eq!(
            state.click(2, 1000),
            Some(SwitcherEvent::Focus(state.rows[2]))
        );
    }
}
