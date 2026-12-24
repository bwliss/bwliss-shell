// SPDX-License-Identifier: LicenseRef-Unknown
//! Cross-app drag and drop onto the desktop icons surface.

use super::*;
use smithay_client_toolkit::data_device_manager::{
    data_device::DataDeviceHandler,
    data_offer::{DataOfferHandler, DragOffer},
};
use std::io::Read;
use std::os::fd::OwnedFd;
use wayland_client::protocol::{
    wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_surface::WlSurface,
};

fn choose_mime(offer: &DragOffer) -> Option<String> {
    offer.with_mime_types(|mimes| {
        ["text/uri-list", "text/plain;charset=utf-8", "text/plain"]
            .iter()
            .find(|wanted| mimes.iter().any(|mime| mime == *wanted))
            .map(|wanted| (*wanted).to_owned())
    })
}

fn decode_uri_path(raw: &str) -> PathBuf {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = if let Some(rest) = line.strip_prefix("file://") {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            Some(decode_uri_path(rest))
        } else if line.starts_with('/') {
            Some(PathBuf::from(line))
        } else {
            None
        };
        if let Some(path) = path {
            if path.is_absolute() {
                paths.push(path);
            }
        }
        if paths.len() >= 256 {
            break;
        }
    }
    paths
}

fn unique_destination(dir: &Path, name: &str) -> PathBuf {
    let direct = dir.join(name);
    if fs::symlink_metadata(&direct).is_err() {
        return direct;
    }
    let (stem, suffix) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let mut counter = 2usize;
    loop {
        let candidate = dir.join(format!("{stem} ({counter}){suffix}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
        counter += 1;
        if counter > 10_000 {
            return candidate;
        }
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)?.flatten() {
        let path = entry.path();
        let target = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            let link = fs::read_link(&path)?;
            std::os::unix::fs::symlink(&link, &target)?;
        } else if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn copy_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        std::os::unix::fs::symlink(&target, dst)?;
    } else if meta.is_dir() {
        copy_dir_recursive(src, dst)?;
    } else {
        fs::copy(src, dst)?;
    }
    Ok(())
}

fn move_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_path(src, dst)?;
            remove_path(src)
        }
    }
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

impl App {
    fn desktop_drop_moves(&self) -> bool {
        matches!(
            self.prefs
                .extra
                .get("desktopDropAction")
                .and_then(|value| value.as_str()),
            Some("move")
        )
    }

    fn desktop_dnd_action(&self, offer: &DragOffer) -> DndAction {
        let source = offer.source_actions;
        let can_copy = source.contains(DndAction::Copy);
        let can_move = source.contains(DndAction::Move);
        if self.desktop_drop_moves() {
            if can_move {
                DndAction::Move
            } else {
                DndAction::Copy
            }
        } else if can_copy {
            DndAction::Copy
        } else {
            DndAction::Move
        }
    }

    fn set_desktop_drop_preview(&mut self, point: Option<(f32, f32)>) {
        self.dnd_preview = point;
        if let Some(widgets) = self.widgets.as_mut() {
            widgets.adapter.input.set_icon_drop_preview(point);
        }
        self.mark_widgets_dirty();
    }

    fn accept_desktop_offer(&mut self, offer: &DragOffer, point: (f32, f32)) -> bool {
        let Some(mime) = choose_mime(offer) else {
            self.set_desktop_drop_preview(None);
            return false;
        };
        let action = self.desktop_dnd_action(offer);
        let mut allowed = offer.source_actions & (DndAction::Copy | DndAction::Move);
        if allowed.is_empty() {
            allowed = DndAction::Copy | DndAction::Move;
        }
        offer.set_actions(allowed, action);
        offer.accept_mime_type(offer.serial, Some(mime.clone()));
        if !self.dnd_preview_loaded && self.dnd_preview_rx.is_none() {
            if let Ok(pipe) = offer.receive(mime) {
                let (tx, rx) = mpsc::channel();
                let _ = thread::Builder::new()
                    .name("bwliss-drop-preview".into())
                    .spawn(move || {
                        let fd: OwnedFd = pipe.into();
                        let mut file = fs::File::from(fd);
                        let mut text = String::new();
                        let _ = file.read_to_string(&mut text);
                        let _ = tx.send(parse_uri_list(&text));
                    });
                self.dnd_preview_rx = Some(rx);
            }
        }
        self.set_desktop_drop_preview(Some(point));
        true
    }

    pub(super) fn tick_desktop_dnd(&mut self) {
        let preview = match &self.dnd_preview_rx {
            Some(rx) => match rx.try_recv() {
                Ok(paths) => Some(paths),
                Err(TryRecvError::Disconnected) => Some(Vec::new()),
                Err(TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(paths) = preview {
            self.dnd_preview_rx = None;
            self.dnd_preview_loaded = true;
            let items: Vec<_> = paths
                .iter()
                .filter_map(|path| bwliss_shell::desktop_icons::preview_item(path))
                .collect();
            if let Some(widgets) = self.widgets.as_mut() {
                widgets.adapter.input.set_icon_drop_preview_items(items);
            }
            self.mark_widgets_dirty();
        }
        let Some((rx, ..)) = self.dnd_drop_rx.as_ref() else {
            return;
        };
        let text = match rx.try_recv() {
            Ok(text) => Some(text),
            Err(TryRecvError::Disconnected) => Some(String::new()),
            Err(TryRecvError::Empty) => None,
        };
        let Some(text) = text else {
            return;
        };
        let Some((_, x, y, move_mode)) = self.dnd_drop_rx.take() else {
            return;
        };
        self.finish_desktop_drop(&text, x, y, move_mode);
        if let Some(offer) = self.dnd_pending_offer.take() {
            offer.finish();
        }
    }

    fn finish_desktop_drop(&mut self, text: &str, x: f32, y: f32, move_mode: bool) {
        let paths = parse_uri_list(text);
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return;
        };
        let dest_dir = bwliss_shell::desktop_icons::desktop_dir(&home);
        if fs::create_dir_all(&dest_dir).is_err() {
            return;
        }
        let mut landed = Vec::new();
        for src in paths {
            if fs::symlink_metadata(&src).is_err() {
                continue;
            }
            let Some(name) = src
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            let dst = unique_destination(&dest_dir, &name);
            let copied = if move_mode {
                move_path(&src, &dst).is_ok()
            } else {
                copy_path(&src, &dst).is_ok()
            };
            if copied {
                landed.push(dst);
            }
        }
        if landed.is_empty() {
            return;
        }
        let dims = self
            .widget_surface
            .as_ref()
            .map(|surface| (surface.logical_w as f32, surface.logical_h as f32));
        let primary = self.primary_screen_name();
        if let (Some((w, h)), Some(widgets)) = (dims, self.widgets.as_mut()) {
            widgets.adapter.input.accept_dropped_paths(
                &widgets.board,
                w,
                h,
                &primary,
                &landed,
                (x, y),
            );
            widgets.adapter.input.set_icon_drop_preview(None);
        }
        self.dnd_preview = None;
        self.dnd_preview_rx = None;
        self.dnd_preview_loaded = false;
        self.mark_widgets_dirty();
    }
}

impl DataDeviceHandler for App {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _data_device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        let over_widgets = self
            .widget_surface
            .as_ref()
            .is_some_and(|widgets| widgets.layer.wl_surface() == surface);
        if !over_widgets {
            self.set_desktop_drop_preview(None);
            return;
        }
        let offer = self
            .data_device
            .as_ref()
            .and_then(|device| device.data().drag_offer());
        let Some(offer) = offer else {
            self.set_desktop_drop_preview(None);
            return;
        };
        self.accept_desktop_offer(&offer, (x as f32, y as f32));
    }

    fn leave(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _data_device: &WlDataDevice) {
        self.set_desktop_drop_preview(None);
    }

    fn motion(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _data_device: &WlDataDevice,
        x: f64,
        y: f64,
    ) {
        if self.dnd_preview.is_none() {
            return;
        }
        let offer = self
            .data_device
            .as_ref()
            .and_then(|device| device.data().drag_offer());
        if let Some(offer) = offer {
            self.accept_desktop_offer(&offer, (x as f32, y as f32));
        } else {
            self.set_desktop_drop_preview(Some((x as f32, y as f32)));
        }
    }

    fn selection(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _data_device: &WlDataDevice,
    ) {
    }

    fn drop_performed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _data_device: &WlDataDevice,
    ) {
        let Some(offer) = self
            .data_device
            .as_ref()
            .and_then(|device| device.data().drag_offer())
        else {
            self.set_desktop_drop_preview(None);
            return;
        };
        let Some(mime) = choose_mime(&offer) else {
            self.set_desktop_drop_preview(None);
            return;
        };
        let point = self.dnd_preview.unwrap_or((offer.x as f32, offer.y as f32));
        let preferred = self.desktop_dnd_action(&offer);
        let selected = if offer.selected_action == DndAction::Copy
            || offer.selected_action == DndAction::Move
        {
            offer.selected_action
        } else {
            preferred
        };
        let move_mode = selected == DndAction::Move;
        match offer.receive(mime) {
            Ok(pipe) => {
                let (tx, rx) = mpsc::channel();
                let _ = thread::Builder::new()
                    .name("bwliss-desktop-drop".into())
                    .spawn(move || {
                        let fd: OwnedFd = pipe.into();
                        let mut file = fs::File::from(fd);
                        let mut text = String::new();
                        let _ = file.read_to_string(&mut text);
                        let _ = tx.send(text);
                    });
                self.dnd_pending_offer = Some(offer);
                self.dnd_drop_rx = Some((rx, point.0, point.1, move_mode));
            }
            Err(err) => {
                eprintln!("Bwliss: desktop drop receive failed: {err}");
                self.set_desktop_drop_preview(None);
            }
        }
    }
}

impl DataOfferHandler for App {
    fn source_actions(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _offer: &mut DragOffer,
        _actions: DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _offer: &mut DragOffer,
        _actions: DndAction,
    ) {
    }
}
