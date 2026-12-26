// SPDX-License-Identifier: MPL-2.0
//! Desktop icons on the widget surface: scanning, wallpaper.

use super::*;
use bwliss_shell::desktop_icons::{
    layout_icons_positioned, load_positions, luma_cache_key, measure_luma_file, save_positions,
    scan_icons, scan_stamp, DesktopIconItem, IconKind, PlacedIcon,
};

#[derive(Clone, Debug)]
pub struct IconDrag {
    pub keys: Vec<String>,
    pub press: (f32, f32),

    pub origins: Vec<(String, f32, f32)>,

    pub delta: (f32, f32),
    pub started: bool,

    pub started_at: Option<Instant>,

    pub pointer: (f32, f32),

    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconDropKind {

    Trash,

    Folder(PathBuf),

    App(PathBuf),
}

pub fn drop_kind_for(item: &DesktopIconItem, dragged: &[String]) -> Option<IconDropKind> {
    if dragged.iter().any(|k| k == &item.key) {
        return None;
    }
    match item.kind {
        IconKind::Trash => Some(IconDropKind::Trash),
        IconKind::Home => Some(IconDropKind::Folder(item.path.clone())),
        IconKind::File if item.folder => Some(IconDropKind::Folder(item.path.clone())),
        IconKind::File => {
            let is_launcher = item
                .path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"));
            is_launcher.then(|| IconDropKind::App(item.path.clone()))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct IconAnim {

    pub appear_elapsed: f32,
    pub select: f32,
    pub hover: f32,
}

impl Default for IconAnim {
    fn default() -> Self {
        Self {
            appear_elapsed: 0.0,
            select: 0.0,
            hover: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct IconDropPreview {
    pub x: f32,
    pub y: f32,
    pub items: Vec<DesktopIconItem>,
    pub appear: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IconMove {
    pub dx: f32,
    pub dy: f32,
    pub delay: f32,
    pub elapsed: f32,
    pub progress: f32,
}

#[derive(Clone, Debug)]
pub struct IconLeaving {
    pub item: DesktopIconItem,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub target: Option<(f32, f32)>,

    pub gulp_key: Option<String>,
    pub elapsed: f32,

    pub progress: f32,
}

impl IconLeaving {

    pub fn duration_ms(&self) -> f32 {
        if self.target.is_some() {
            420.0
        } else {
            220.0
        }
    }
}

fn icon_positions_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("BWLISS_CONFIG_DIR") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Some(dir.join("desktop-icons.json"));
        }
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
                .join(".config")
        });
    Some(config.join("bwliss/desktop-icons.json"))
}
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub enum IconConfirmAction {
    DeleteForever(Vec<PathBuf>),
    EmptyTrash,
}

#[derive(Clone, Debug)]
pub struct IconConfirm {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: IconConfirmAction,
    pub progress: f32,
    pub closing: bool,
    pub state: glint::modal::ConfirmDialogState,
    pub layout: glint::modal::ConfirmDialogLayout,
}

fn icon_dirs() -> (PathBuf, PathBuf) {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    (home, data)
}

impl WidgetInput {

    pub fn refresh_icons(&mut self, screen_w: f32, screen_h: f32) -> bool {
        let mut changed = false;
        let (home, data) = icon_dirs();
        let stamp = scan_stamp(&home, &data);
        if stamp != self.icon_stamp {
            changed = true;
            self.icon_stamp = stamp;
            let scanned = scan_icons(&home, &data);
            let all_keys: Vec<String> = scanned.iter().map(|item| item.key.clone()).collect();
            self.ensure_icon_positions();

            self.icon_positions.retain(|key, _| all_keys.contains(key));
            self.icons = scanned
                .into_iter()
                .filter(|item| {
                    !(self.icon_hide_home && item.kind == IconKind::Home)
                        && !(self.icon_hide_trash && item.kind == IconKind::Trash)
                })
                .collect();
            let keys: Vec<String> = self.icons.iter().map(|item| item.key.clone()).collect();
            self.icon_selected.retain(|key| keys.contains(key));
            self.icon_anims.retain(|key, _| keys.contains(key));
            self.icon_moves.retain(|key, _| keys.contains(key));
            if let Some(hover) = &self.icon_hover {
                if !keys.iter().any(|k| k == hover) {
                    self.icon_hover = None;
                }
            }
        }

        if let Some(rx) = &self.icon_luma_rx {
            match rx.try_recv() {
                Ok((key, grid)) => {
                    self.icon_luma_key = key;
                    self.icon_luma = grid;
                    changed = true;
                    self.icon_luma_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.icon_luma_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        let want_key = match &self.icon_wallpaper {
            Some(path) if screen_w > 0.0 && screen_h > 0.0 => {
                Some(luma_cache_key(path, screen_w, screen_h))
            }
            _ => None,
        };
        match want_key {
            None => {
                if !self.icon_luma_key.is_empty() {
                    self.icon_luma_key.clear();
                    self.icon_luma = None;
                }
            }
            Some(key) => {
                if key != self.icon_luma_key && self.icon_luma_rx.is_none() {
                    if let Some(path) = self.icon_wallpaper.clone() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        self.icon_luma_rx = Some(rx);
                        std::thread::spawn(move || {
                            let grid = measure_luma_file(&path, screen_w, screen_h);
                            let _ = tx.send((key, grid));
                        });
                    }
                }
            }
        }
        changed
    }

    pub fn invalidate_icons(&mut self) {
        self.icon_stamp = 0;
    }

    pub fn reset_icon_positions(&mut self, board: &WidgetBoard, w: f32, h: f32, primary: &str) {
        self.ensure_icon_positions();
        let before = self.icon_placements(board, w, h, primary, true);
        self.icon_moves.clear();
        self.icon_positions.clear();
        self.icon_drag = None;
        if let Some(path) = icon_positions_path() {
            let _ = save_positions(&path, &self.icon_positions);
        }
        if !self.icon_animate() {
            return;
        }
        let after = self.icon_placements(board, w, h, primary, true);
        for (index, tile) in after.iter().enumerate() {
            let Some(old) = before.iter().find(|placed| placed.key == tile.key) else {
                continue;
            };
            let dx = old.x - tile.x;
            let dy = old.y - tile.y;
            if dx.abs() < 0.5 && dy.abs() < 0.5 {
                continue;
            }
            self.icon_moves.insert(
                tile.key.clone(),
                IconMove {
                    dx,
                    dy,
                    delay: (index.min(16) as f32) * 0.012,
                    ..IconMove::default()
                },
            );
        }
    }

    pub fn icon_animate(&self) -> bool {
        !self.icon_animate_off
    }

    pub fn set_icon_drop_preview(&mut self, point: Option<(f32, f32)>) {
        match point {
            Some((x, y)) => match self.icon_drop_preview.as_mut() {
                Some(preview) => {
                    preview.x = x;
                    preview.y = y;
                }
                None => {
                    self.icon_drop_preview = Some(IconDropPreview {
                        x,
                        y,
                        items: Vec::new(),
                        appear: 0.0,
                    });
                }
            },
            None => self.icon_drop_preview = None,
        }
    }

    pub fn set_icon_drop_preview_items(&mut self, items: Vec<DesktopIconItem>) {
        if let Some(preview) = self.icon_drop_preview.as_mut() {
            preview.items = items;
            preview.appear = 0.0;
        }
    }

    pub fn begin_icon_leaving(
        &mut self,
        item: DesktopIconItem,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        target: Option<(f32, f32)>,
        gulp_key: Option<String>,
    ) {
        if !self.icon_animate() {
            return;
        }
        self.icon_leaving.retain(|l| l.item.key != item.key);
        self.icon_leaving.push(IconLeaving {
            item,
            x,
            y,
            w,
            h,
            target,
            gulp_key,
            elapsed: 0.0,
            progress: 0.0,
        });
    }

    pub fn accept_dropped_paths(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        primary: &str,
        paths: &[PathBuf],
        drop: (f32, f32),
    ) {
        if paths.is_empty() {
            return;
        }
        self.ensure_icon_positions();
        let drop = (drop.0.clamp(0.0, w.max(1.0)), drop.1.clamp(0.0, h.max(1.0)));
        let mut keys = Vec::new();
        for path in paths {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            self.icon_positions
                .insert(name.clone(), (drop.0 / w.max(1.0), drop.1 / h.max(1.0)));
            keys.push(name);
        }
        if keys.is_empty() {
            return;
        }
        if let Some(path) = icon_positions_path() {
            let _ = save_positions(&path, &self.icon_positions);
        }
        self.icon_moves.retain(|key, _| !keys.contains(key));
        self.invalidate_icons();
        self.refresh_icons(w, h);
        let placed = self.icon_placements(board, w, h, primary, true);
        let m = bwliss_shell::desktop_icons::tile_metrics(self.scale());
        let start_x = (drop.0 - m.tile_w * 0.5).clamp(0.0, (w - m.tile_w).max(0.0));
        let start_y =
            (drop.1 - (m.well_top + m.well_size * 0.5)).clamp(0.0, (h - m.tile_h).max(0.0));
        for (index, key) in keys.iter().enumerate() {
            let Some(tile) = placed.iter().find(|tile| &tile.key == key) else {
                continue;
            };
            if let Some(anim) = self.icon_anims.get_mut(key) {
                anim.appear_elapsed = 0.0;
            }
            self.icon_moves.insert(
                key.clone(),
                IconMove {
                    dx: start_x - tile.x,
                    dy: start_y - tile.y,
                    delay: (index.min(8) as f32) * 0.018,
                    ..IconMove::default()
                },
            );
        }
        self.icon_selected.clear();
    }

    pub fn begin_icon_gulp(&mut self, key: &str) {
        if self.icon_animate() {
            self.icon_gulps.insert(key.to_owned(), 0.0);
        }
    }

    pub fn begin_trash_gulp(&mut self) {
        self.begin_icon_gulp("::trash");
    }

    pub fn advance_icon_anims(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let dt = dt.max(0.0);
        let animate = self.icon_animate() && !reduced;
        let secs_per_ms = spatial_duration_secs(look, 1000.0, reduced) / 1000.0;
        let mut moving = false;

        let mut i = 0;
        while i < self.icon_leaving.len() {
            let dur = (self.icon_leaving[i].duration_ms() * secs_per_ms).max(1e-4);
            self.icon_leaving[i].elapsed += dt;
            self.icon_leaving[i].progress = (self.icon_leaving[i].elapsed / dur).clamp(0.0, 1.0);
            if self.icon_leaving[i].elapsed >= dur {
                let gulp_key = self.icon_leaving[i].gulp_key.clone();
                self.icon_leaving.remove(i);
                if let Some(key) = gulp_key {
                    self.begin_icon_gulp(&key);
                }
            } else {
                i += 1;
            }
        }
        moving |= !self.icon_leaving.is_empty();

        if !self.icon_moves.is_empty() {
            if !animate {
                self.icon_moves.clear();
            } else {
                let dur = (360.0 * secs_per_ms).max(1e-4);
                let keys: Vec<String> = self.icon_moves.keys().cloned().collect();
                for key in keys {
                    let done = match self.icon_moves.get_mut(&key) {
                        Some(mv) if mv.delay > 0.0 => {
                            mv.delay = (mv.delay - dt).max(0.0);
                            false
                        }
                        Some(mv) => {
                            mv.elapsed += dt;
                            mv.progress = (mv.elapsed / dur).clamp(0.0, 1.0);
                            mv.progress >= 1.0
                        }
                        None => true,
                    };
                    if done {
                        self.icon_moves.remove(&key);
                    } else {
                        moving = true;
                    }
                }
            }
        }
        if let Some(preview) = self.icon_drop_preview.as_mut() {
            if !animate {
                preview.appear = 1.0;
            } else if preview.appear < 1.0 {
                preview.appear = (preview.appear + dt * 7.0).min(1.0);
                moving = true;
            }
        }

        let gulp_dur = (500.0 * secs_per_ms).max(1e-4);
        let gulp_keys: Vec<String> = self.icon_gulps.keys().cloned().collect();
        for key in gulp_keys {
            let done = match self.icon_gulps.get_mut(&key) {
                Some(t) if animate && *t + dt < gulp_dur => {
                    *t += dt;
                    false
                }
                _ => true,
            };
            if done {
                self.icon_gulps.remove(&key);
            } else {
                moving = true;
            }
        }

        let keys: Vec<String> = self.icon_anims.keys().cloned().collect();
        for key in keys {
            let selected = self.icon_selected.contains(&key);
            let hovered = self.icon_hover.as_deref() == Some(key.as_str());
            let Some(anim) = self.icon_anims.get_mut(&key) else {
                continue;
            };
            if !animate {
                anim.appear_elapsed = 10.0;
                anim.select = selected as u8 as f32;
                anim.hover = hovered as u8 as f32;
                continue;
            }
            anim.appear_elapsed += dt;
            if anim.appear_elapsed < 0.35 {
                moving = true;
            }
            let approach = |v: &mut f32, target: f32| -> bool {
                let gap = target - *v;
                if gap.abs() < 0.002 {
                    *v = target;
                    return false;
                }
                *v += gap * (1.0 - (-dt * 16.0).exp());
                true
            };
            moving |= approach(&mut anim.select, selected as u8 as f32);
            moving |= approach(&mut anim.hover, hovered as u8 as f32);
        }
        moving
    }

    pub fn capture_paths_leaving(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        primary: &str,
        paths: &[PathBuf],
        target_key: Option<&str>,
    ) {
        if !self.icon_animate() || paths.is_empty() {
            return;
        }
        let placements = self.icon_placements(board, w, h, primary, true);
        let m = bwliss_shell::desktop_icons::tile_metrics(self.scale());
        let target_centre = target_key.and_then(|key| {
            placements
                .iter()
                .find(|t| t.key == key)
                .map(|t| (t.x + t.w / 2.0, t.y + m.well_top + m.well_size / 2.0))
        });
        let gulp_key = target_centre
            .as_ref()
            .map(|_| target_key.unwrap().to_owned());
        let mut snaps: Vec<(DesktopIconItem, f32, f32, f32, f32)> = Vec::new();
        for path in paths {
            let Some(item) = self
                .icons
                .iter()
                .find(|i| i.path == *path && i.kind == IconKind::File)
                .cloned()
            else {
                continue;
            };
            let Some(tile) = placements.iter().find(|t| t.key == item.key) else {
                continue;
            };
            snaps.push((item, tile.x, tile.y, tile.w, tile.h));
        }
        for (item, x, y, tw, th) in snaps {
            self.begin_icon_leaving(item, x, y, tw, th, target_centre, gulp_key.clone());
        }
    }

    pub fn capture_special_leaving(
        &mut self,
        board: &WidgetBoard,
        w: f32,
        h: f32,
        primary: &str,
        key: &str,
    ) {
        if !self.icon_animate() {
            return;
        }
        let placements = self.icon_placements(board, w, h, primary, true);
        let Some(tile) = placements.iter().find(|t| t.key == key).cloned() else {
            return;
        };
        let Some(item) = self.icon_item(key).cloned() else {
            return;
        };
        self.begin_icon_leaving(item, tile.x, tile.y, tile.w, tile.h, None, None);
    }

    pub fn select_all_icons(&mut self) {
        self.icon_selected = self.icons.iter().map(|item| item.key.clone()).collect();
    }

    pub fn icon_item(&self, key: &str) -> Option<&DesktopIconItem> {
        self.icons.iter().find(|item| item.key == key)
    }

    pub fn icon_blocked_rects(
        &self,
        board: &WidgetBoard,
        screen_name: &str,
        primary_screen: bool,
    ) -> Vec<(f32, f32, f32, f32)> {
        let gap = self.dp(6.0);
        board
            .instances
            .iter()
            .filter(|inst| {
                if inst.screen_name.is_empty() {
                    primary_screen
                } else {
                    inst.screen_name == screen_name
                }
            })
            .map(|inst| {
                let w = (inst.bw * inst.zoom).max(0.0);
                let h = (inst.bh * inst.zoom).max(0.0);
                (inst.wx - gap, inst.wy - gap, w + 2.0 * gap, h + 2.0 * gap)
            })
            .collect()
    }

    fn ensure_icon_positions(&mut self) {
        if self.icon_positions_loaded {
            return;
        }
        self.icon_positions_loaded = true;
        if let Some(path) = icon_positions_path() {
            self.icon_positions = load_positions(&path);
        }
    }

    pub fn icon_placements(
        &mut self,
        board: &WidgetBoard,
        x_w: f32,
        x_h: f32,
        screen_name: &str,
        primary_screen: bool,
    ) -> Vec<PlacedIcon> {
        if self.icons_hidden || !primary_screen {
            return Vec::new();
        }
        self.ensure_icon_positions();
        let keys: Vec<String> = self.icons.iter().map(|item| item.key.clone()).collect();
        let blocked = self.icon_blocked_rects(board, screen_name, primary_screen);
        let mut placed = layout_icons_positioned(
            &keys,
            x_w,
            x_h,
            self.scale(),
            self.top_clear,
            self.bottom_clear,
            &blocked,
            &self.icon_positions,
        );

        for (index, tile) in placed.iter().enumerate() {
            if !self.icon_anims.contains_key(&tile.key) {
                let delay = if self.icon_animate() {
                    (index.min(30) as f32) * 0.018
                } else {
                    0.0
                };
                self.icon_anims.insert(
                    tile.key.clone(),
                    IconAnim {
                        appear_elapsed: -delay,
                        ..IconAnim::default()
                    },
                );
            }
        }

        for tile in &mut placed {
            let Some(mv) = self.icon_moves.get(&tile.key) else {
                continue;
            };
            let remaining = 1.0 - curve_standard(mv.progress);
            tile.x += mv.dx * remaining;
            tile.y += mv.dy * remaining;
        }

        placed
    }

    pub fn icon_at(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
    ) -> Option<String> {
        self.icon_placements(board, w, h, primary, true)
            .into_iter()
            .find(|placed| placed.contains(x, y))
            .map(|placed| placed.key)
    }

    pub(super) fn icon_select(&mut self, key: &str, additive: bool) {
        if additive {
            if !self.icon_selected.remove(key) {
                self.icon_selected.insert(key.to_owned());
            }
        } else {
            self.icon_selected.clear();
            self.icon_selected.insert(key.to_owned());
        }
    }

    pub fn icon_press(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
        additive: bool,
    ) -> bool {

        let placements = self.icon_placements(board, w, h, primary, true);
        let Some(tile) = placements.iter().find(|t| t.contains(x, y)).cloned() else {
            return false;
        };
        let key = tile.key.clone();
        self.edit.select(None);
        self.icon_drag = None;
        if additive {
            self.icon_select(&key, true);
            self.icon_click = None;
            self.icon_pressed = None;
            return true;
        }

        let was_selected = self.icon_selected.contains(&key);
        if !was_selected {
            self.icon_select(&key, false);
        }
        self.icon_pressed = Some(key.clone());
        let keys: Vec<String> = if was_selected {
            self.icon_selected.iter().cloned().collect()
        } else {
            vec![key]
        };
        let origins: Vec<(String, f32, f32)> = keys
            .iter()
            .filter_map(|k| {
                placements
                    .iter()
                    .find(|t| &t.key == k)
                    .map(|t| (k.clone(), t.x, t.y))
            })
            .collect();
        if !origins.is_empty() {
            self.icon_drag = Some(IconDrag {
                keys: origins.iter().map(|(k, _, _)| k.clone()).collect(),
                press: (x, y),
                origins,
                delta: (0.0, 0.0),
                started: false,
                started_at: None,
                pointer: (x, y),
                target: None,
            });
        }
        true
    }

    pub fn icon_drop_target_at(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
        dragged: &[String],
    ) -> Option<String> {

        let has_files = self
            .icons
            .iter()
            .any(|i| i.kind == IconKind::File && dragged.iter().any(|k| k == &i.key));
        if !has_files {
            return None;
        }
        let key = self.icon_at(board, x, y, w, h, primary)?;
        let item = self.icon_item(&key)?;
        drop_kind_for(item, dragged).map(|_| key)
    }

    pub fn icon_drag_motion(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
    ) -> bool {
        let scale = self.scale();
        let Some(drag) = self.icon_drag.as_mut() else {
            return false;
        };
        drag.pointer = (x, y);
        let mut dx = x - drag.press.0;
        let mut dy = y - drag.press.1;
        if !drag.started {
            if dx.abs() < 6.0 && dy.abs() < 6.0 {
                return true;
            }
            drag.started = true;
            drag.started_at = Some(Instant::now());
        }

        let m = bwliss_shell::desktop_icons::tile_metrics(scale);
        let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
        let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
        for (_, ox, oy) in &drag.origins {
            min_x = min_x.min(*ox);
            min_y = min_y.min(*oy);
            max_x = max_x.max(ox + m.tile_w);
            max_y = max_y.max(oy + m.tile_h);
        }
        dx = dx.clamp(-min_x, (w - max_x).max(-min_x));
        dy = dy.clamp(-min_y, (h - max_y).max(-min_y));
        drag.delta = (dx, dy);
        let keys = drag.keys.clone();

        let target = self.icon_drop_target_at(board, x, y, w, h, primary, &keys);
        if let Some(drag) = self.icon_drag.as_mut() {
            drag.target = target;
        }
        true
    }

    pub fn drop_hint(&self) -> Option<(&'static str, String)> {
        let drag = self.icon_drag.as_ref().filter(|d| d.started)?;
        let files = drag
            .keys
            .iter()
            .filter_map(|k| self.icon_item(k))
            .filter(|item| item.kind == IconKind::File)
            .count();
        let target = drag
            .target
            .as_deref()
            .and_then(|k| self.icon_item(k))
            .and_then(|item| drop_kind_for(item, &drag.keys).map(|kind| (item.clone(), kind)));
        match target {
            Some((_, IconDropKind::Trash)) => Some(("delete", "Move to Trash".to_owned())),
            Some((item, IconDropKind::App(_))) => {
                Some(("open_in_new", format!("Open with {}", item.label)))
            }
            Some((item, IconDropKind::Folder(_))) => {
                let text = if files > 1 {
                    format!("Move {files} items to {}", item.label)
                } else {
                    format!("Move to {}", item.label)
                };
                Some(("drive_file_move", text))
            }
            None if files > 1 => Some(("drive_file_move", format!("{files} items"))),
            None => None,
        }
    }

    fn icon_open_action(&self, item: &DesktopIconItem) -> UiAction {
        match item.kind {
            IconKind::Trash => UiAction::OpenDesktopTrash,
            _ => UiAction::OpenDesktopPath(item.path.clone()),
        }
    }

    pub fn icon_release(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
        result: &mut RouteResult,
    ) -> bool {
        if let Some(drag) = self.icon_drag.take() {
            if drag.started {
                self.icon_pressed = None;
                self.icon_click = None;

                let file_paths: Vec<PathBuf> = drag
                    .keys
                    .iter()
                    .filter_map(|k| self.icon_item(k))
                    .filter(|item| item.kind == IconKind::File)
                    .map(|item| item.path.clone())
                    .collect();
                let target_key = drag
                    .target
                    .clone()
                    .or_else(|| self.icon_drop_target_at(board, x, y, w, h, primary, &drag.keys));
                let target_kind = target_key
                    .as_deref()
                    .and_then(|k| self.icon_item(k))
                    .and_then(|item| drop_kind_for(item, &drag.keys));
                match (target_kind, target_key) {
                    (Some(IconDropKind::Trash), _) if !file_paths.is_empty() => {
                        for path in &file_paths {
                            result
                                .actions
                                .push(UiAction::TrashDesktopPath(path.clone()));
                        }
                        return true;
                    }
                    (Some(IconDropKind::Folder(dest)), Some(dest_key))
                        if !file_paths.is_empty() =>
                    {

                        let movable: Vec<PathBuf> = file_paths
                            .iter()
                            .filter(|p| !dest.starts_with(p))
                            .cloned()
                            .collect();
                        if !movable.is_empty() {
                            result
                                .actions
                                .push(UiAction::MoveDesktopPaths(movable, dest, dest_key));
                            return true;
                        }
                    }
                    (Some(IconDropKind::App(launcher)), Some(_)) if !file_paths.is_empty() => {
                        result
                            .actions
                            .push(UiAction::OpenDesktopWith(file_paths, launcher));
                        return true;
                    }
                    _ => {}
                }
                self.ensure_icon_positions();
                let (dx, dy) = drag.delta;
                for (key, ox, oy) in &drag.origins {
                    let nx = (ox + dx).clamp(0.0, (w - 1.0).max(0.0));
                    let ny = (oy + dy).clamp(0.0, (h - 1.0).max(0.0));
                    self.icon_moves.remove(key);
                    self.icon_positions
                        .insert(key.clone(), (nx / w.max(1.0), ny / h.max(1.0)));
                }
                if let Some(path) = icon_positions_path() {
                    let _ = save_positions(&path, &self.icon_positions);
                }
                return true;
            }
        }
        let Some(key) = self.icon_pressed.take() else {
            return false;
        };
        if self.icon_at(board, x, y, w, h, primary).as_deref() == Some(key.as_str()) {

            if self.icon_selected.len() > 1 {
                self.icon_selected.clear();
                self.icon_selected.insert(key.clone());
            }
            let double = self.icon_click.take().is_some_and(|(old, at)| {
                old == key && at.elapsed() < std::time::Duration::from_millis(450)
            });
            if double {
                if let Some(item) = self.icon_item(&key).cloned() {
                    result.actions.push(self.icon_open_action(&item));
                }
            } else {
                self.icon_click = Some((key, Instant::now()));
            }
        }
        true
    }

    pub fn icon_hover_at(
        &mut self,
        board: &WidgetBoard,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        primary: &str,
    ) {
        let hit = self.icon_at(board, x, y, w, h, primary);
        self.icon_hover = hit;
    }

    pub fn open_icon_confirm(&mut self, action: IconConfirmAction) {
        let (title, body, confirm_label) = match &action {
            IconConfirmAction::DeleteForever(paths) => {
                let body = if paths.len() == 1 {
                    let name = paths[0]
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    format!(
                        "\u{201c}{name}\u{201d} will be deleted for good. This cannot be undone."
                    )
                } else {
                    format!(
                        "{} items will be deleted for good. This cannot be undone.",
                        paths.len()
                    )
                };
                (
                    "Delete permanently?".to_owned(),
                    body,
                    "Delete Permanently".to_owned(),
                )
            }
            IconConfirmAction::EmptyTrash => (
                "Empty Trash?".to_owned(),
                "All items in the Trash will be deleted for good. This cannot be undone."
                    .to_owned(),
                "Empty Trash".to_owned(),
            ),
        };
        self.icon_confirm = Some(IconConfirm {
            title,
            body,
            confirm_label,
            action,
            progress: 0.0,
            closing: false,
            state: glint::modal::ConfirmDialogState::default(),
            layout: glint::modal::ConfirmDialogLayout::default(),
        });
    }

    pub fn icon_confirm_advance(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let Some(confirm) = self.icon_confirm.as_mut() else {
            return false;
        };
        let step = glint::modal::modal_dt(dt.max(0.0), look.motion_scale, reduced);
        confirm.progress = glint::modal::advance_modal(confirm.progress, !confirm.closing, step);
        let settled = if confirm.closing {
            confirm.progress <= 0.0
        } else {
            confirm.progress >= 1.0
        };
        if confirm.closing && confirm.progress <= 0.0 {
            self.icon_confirm = None;
        }
        !settled
    }

    fn confirm_contains(layout: &glint::modal::ConfirmDialogLayout, x: f32, y: f32) -> bool {
        layout.card.x <= x
            && x < layout.card.x + layout.card.w
            && layout.card.y <= y
            && y < layout.card.y + layout.card.h
    }

    pub fn icon_confirm_press(&mut self, x: f32, y: f32) -> bool {
        let Some(confirm) = self.icon_confirm.as_mut() else {
            return false;
        };
        if confirm.closing {
            return true;
        }
        let layout = confirm.layout;
        confirm.state.hover_confirm = layout.confirm.x <= x
            && x < layout.confirm.x + layout.confirm.w
            && layout.confirm.y <= y
            && y < layout.confirm.y + layout.confirm.h;
        confirm.state.hover_cancel = layout.cancel.x <= x
            && x < layout.cancel.x + layout.cancel.w
            && layout.cancel.y <= y
            && y < layout.cancel.y + layout.cancel.h;
        confirm.state.pressed_confirm = confirm.state.hover_confirm;
        confirm.state.pressed_cancel = confirm.state.hover_cancel;
        let _ = Self::confirm_contains(&layout, x, y);
        true
    }

    pub fn icon_confirm_release(&mut self, x: f32, y: f32, result: &mut RouteResult) -> bool {
        let Some(mut confirm) = self.icon_confirm.take() else {
            return false;
        };
        let layout = confirm.layout;
        let in_confirm = confirm.state.pressed_confirm
            && layout.confirm.x <= x
            && x < layout.confirm.x + layout.confirm.w
            && layout.confirm.y <= y
            && y < layout.confirm.y + layout.confirm.h;
        let _in_cancel = confirm.state.pressed_cancel
            && layout.cancel.x <= x
            && x < layout.cancel.x + layout.cancel.w
            && layout.cancel.y <= y
            && y < layout.cancel.y + layout.cancel.h;
        confirm.state.pressed_confirm = false;
        confirm.state.pressed_cancel = false;
        if confirm.closing {
            self.icon_confirm = Some(confirm);
            return true;
        }
        if in_confirm {
            match &confirm.action {
                IconConfirmAction::DeleteForever(paths) => {
                    result
                        .actions
                        .push(UiAction::DeleteDesktopForever(paths.clone()));
                }
                IconConfirmAction::EmptyTrash => {
                    result.actions.push(UiAction::EmptyDesktopTrash);
                }
            }
        }
        confirm.closing = true;
        self.icon_confirm = Some(confirm);
        true
    }

    pub fn route_icon_key(
        &mut self,
        key: DesktopKey,
        w: f32,
        h: f32,
        result: &mut RouteResult,
    ) -> bool {
        if let Some(confirm) = self.icon_confirm.as_mut() {
            if matches!(key, DesktopKey::Escape | DesktopKey::Enter) && !confirm.closing {
                confirm.closing = true;
                return true;
            }
            return self.icon_confirm.is_some();
        }
        if self.icons_hidden {
            return false;
        }
        if key == DesktopKey::Escape && !self.icon_selected.is_empty() {
            self.icon_selected.clear();
            self.icon_click = None;
            return true;
        }
        if key == DesktopKey::CtrlA {
            if self.icons.is_empty() {
                return false;
            }
            self.icon_selected = self.icons.iter().map(|item| item.key.clone()).collect();
            return true;
        }
        if self.icon_selected.is_empty() {
            return false;
        }
        self.refresh_icons(w, h);
        let selected: Vec<DesktopIconItem> = self
            .icon_selected
            .iter()
            .filter_map(|key| self.icon_item(key).cloned())
            .collect();
        match key {
            DesktopKey::Enter => {
                if selected.len() == 1 {
                    let action = self.icon_open_action(&selected[0]);
                    result.actions.push(action);
                    true
                } else {
                    false
                }
            }
            DesktopKey::Delete => {
                let mut acted = false;
                for item in &selected {
                    match item.kind {
                        IconKind::File => {
                            result
                                .actions
                                .push(UiAction::TrashDesktopPath(item.path.clone()));
                            acted = true;
                        }
                        IconKind::Trash => {
                            self.open_icon_confirm(IconConfirmAction::EmptyTrash);
                            acted = true;
                        }
                        IconKind::Home => {}
                    }
                }
                acted
            }
            DesktopKey::ShiftDelete => {
                let paths: Vec<PathBuf> = selected
                    .iter()
                    .filter(|item| item.kind == IconKind::File)
                    .map(|item| item.path.clone())
                    .collect();
                if !paths.is_empty() {
                    self.open_icon_confirm(IconConfirmAction::DeleteForever(paths));
                    return true;
                }
                if selected.iter().any(|item| item.kind == IconKind::Trash) {
                    self.open_icon_confirm(IconConfirmAction::EmptyTrash);
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str, kind: IconKind, path: &str, folder: bool) -> DesktopIconItem {
        DesktopIconItem {
            key: key.to_owned(),
            label: key.to_owned(),
            kind,
            path: PathBuf::from(path),
            folder,
            glyph: "description",
            trash_count: 0,
        }
    }

    #[test]
    fn multi_selection_preserves_group_drag_and_collapses_on_click() {
        let mut input = WidgetInput::default();
        input.icon_positions_loaded = true;
        input.icons = vec![
            item("a.txt", IconKind::File, "/home/u/Desktop/a.txt", false),
            item("b.txt", IconKind::File, "/home/u/Desktop/b.txt", false),
        ];
        let board = WidgetBoard::default();
        let (w, h) = (1280.0, 800.0);
        let placements = input.icon_placements(&board, w, h, "DP-1", true);
        assert_eq!(placements.len(), 2);
        let a = placements.iter().find(|t| t.key == "a.txt").unwrap();
        let b = placements.iter().find(|t| t.key == "b.txt").unwrap();
        let (ax, ay) = (a.x + a.w * 0.5, a.y + a.h * 0.5);
        let (bx, by) = (b.x + b.w * 0.5, b.y + b.h * 0.5);

        assert!(input.icon_press(&board, ax, ay, w, h, "DP-1", false));
        assert!(input.icon_press(&board, bx, by, w, h, "DP-1", true));
        assert_eq!(input.icon_selected.len(), 2);

        assert!(input.icon_press(&board, ax, ay, w, h, "DP-1", false));
        let drag = input.icon_drag.as_ref().expect("multi drag candidate");
        assert_eq!(drag.keys.len(), 2);
        assert!(drag.keys.contains(&"a.txt".to_owned()));
        assert!(drag.keys.contains(&"b.txt".to_owned()));
        assert_eq!(drag.origins.len(), 2);
        assert!(input.icon_drag_motion(&board, ax + 40.0, ay + 24.0, w, h, "DP-1"));
        let drag = input.icon_drag.as_ref().unwrap();
        assert!(drag.started);
        assert!((drag.delta.0 - 40.0).abs() < 1e-3);
        assert!((drag.delta.1 - 24.0).abs() < 1e-3);

        let mut input = WidgetInput::default();
        input.icon_positions_loaded = true;
        input.icons = vec![
            item("a.txt", IconKind::File, "/home/u/Desktop/a.txt", false),
            item("b.txt", IconKind::File, "/home/u/Desktop/b.txt", false),
        ];
        let board = WidgetBoard::default();
        let placements = input.icon_placements(&board, w, h, "DP-1", true);
        let a = placements.iter().find(|t| t.key == "a.txt").unwrap();
        let b = placements.iter().find(|t| t.key == "b.txt").unwrap();
        let (ax, ay) = (a.x + a.w * 0.5, a.y + a.h * 0.5);
        let (bx, by) = (b.x + b.w * 0.5, b.y + b.h * 0.5);
        assert!(input.icon_press(&board, ax, ay, w, h, "DP-1", false));
        assert!(input.icon_press(&board, bx, by, w, h, "DP-1", true));
        assert!(input.icon_press(&board, ax, ay, w, h, "DP-1", false));
        let mut result = RouteResult::default();
        assert!(input.icon_release(&board, ax, ay, w, h, "DP-1", &mut result));
        assert_eq!(input.icon_selected.len(), 1);
        assert!(input.icon_selected.contains("a.txt"));

        assert!(input.icon_press(&board, ax, ay, w, h, "DP-1", false));
        let mut open_result = RouteResult::default();
        assert!(input.icon_release(&board, ax, ay, w, h, "DP-1", &mut open_result));
        assert!(open_result.actions.iter().any(
            |action| matches!(action, UiAction::OpenDesktopPath(path) if path.ends_with("a.txt"))
        ));
    }

    #[test]
    fn drop_kinds_cover_trash_folder_home_and_apps() {
        let dragged = vec!["a.txt".to_owned()];
        let trash = item(
            "::trash",
            IconKind::Trash,
            "/home/u/.local/share/Trash/files",
            true,
        );
        assert_eq!(drop_kind_for(&trash, &dragged), Some(IconDropKind::Trash));
        let home = item("::home", IconKind::Home, "/home/u", true);
        assert_eq!(
            drop_kind_for(&home, &dragged),
            Some(IconDropKind::Folder(PathBuf::from("/home/u")))
        );
        let dir = item("docs", IconKind::File, "/home/u/Desktop/docs", true);
        assert_eq!(
            drop_kind_for(&dir, &dragged),
            Some(IconDropKind::Folder(PathBuf::from("/home/u/Desktop/docs")))
        );
        let app = item(
            "editor.desktop",
            IconKind::File,
            "/home/u/Desktop/editor.desktop",
            false,
        );
        assert_eq!(
            drop_kind_for(&app, &dragged),
            Some(IconDropKind::App(PathBuf::from(
                "/home/u/Desktop/editor.desktop"
            )))
        );

        let plain = item("b.txt", IconKind::File, "/home/u/Desktop/b.txt", false);
        assert_eq!(drop_kind_for(&plain, &dragged), None);
        let self_tile = item("a.txt", IconKind::File, "/home/u/Desktop/a.txt", true);
        assert_eq!(drop_kind_for(&self_tile, &dragged), None);
    }
}
