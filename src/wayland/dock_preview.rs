// SPDX-License-Identifier: MPL-2.0
//! Dock window previews: live per-window capture, close buttons and lifecycle.

use super::*;
use crate::render::paint::{
    apply_dock_preview_pointer, dock_preview_delay_ms, dock_preview_enter_ms, dock_preview_exit_ms,
    dock_preview_hit, dock_preview_input_rects, dock_preview_layout, dock_preview_leave_grace_ms,
    dock_preview_scene, dock_preview_segment_transform, DockPreviewAction, DockPreviewCard,
    DockPreviewLayout, DockPreviewModel, DockPreviewPointerEvent, DockPreviewPointerState,
    DOCK_PREVIEW_CLOSED_SCALE,
};
use crate::wayland::export_protocol::export_gen::hyprland_toplevel_export_frame_v1;
use crate::wayland::export_protocol::export_gen::hyprland_toplevel_export_frame_v1::HyprlandToplevelExportFrameV1;
use crate::wayland::export_protocol::export_gen::hyprland_toplevel_export_manager_v1;
use crate::wayland::export_protocol::export_gen::hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1;
use crate::wayland::export_protocol::kit_export_gen::kit_window_export_frame_v1;
use crate::wayland::export_protocol::kit_export_gen::kit_window_export_frame_v1::KitWindowExportFrameV1;
use crate::wayland::export_protocol::kit_export_gen::kit_window_export_manager_v1;
use crate::wayland::export_protocol::kit_export_gen::kit_window_export_manager_v1::KitWindowExportManagerV1;
use bwliss_shell::kit::KitClient;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::shm::raw::RawPool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use wayland_client::backend::ObjectId;
use wayland_client::protocol::{wl_buffer, wl_shm};
use wayland_client::{Connection, Proxy, QueueHandle, WEnum};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1, zwlr_foreign_toplevel_manager_v1,
};

const PREVIEW_REFRESH: Duration = Duration::from_millis(700);
const PREVIEW_RETRY: Duration = Duration::from_millis(1400);
const PREVIEW_REFRESH_RETRY: Duration = Duration::from_millis(2000);
const PREVIEW_MAX_FRAMES: usize = 4;
const PREVIEW_CAPTURES_PER_TICK: usize = 2;
const PREVIEW_THUMB_MAX_W: u32 = 480;
const PREVIEW_THUMB_MAX_H: u32 = 270;
const PREVIEW_CAPTURE_MAX_BYTES: u64 = 256 * 1024 * 1024;
const PREVIEW_CLOSE_FORGET: Duration = Duration::from_millis(3000);

#[derive(Clone, Copy, Debug)]
pub struct ForeignToplevelManagerData;

#[derive(Clone, Copy, Debug)]
pub struct ForeignToplevelHandleData;

#[derive(Clone, Copy, Debug)]
pub struct ExportManagerData;

#[derive(Clone, Copy, Debug)]
pub struct ExportFrameData;

#[derive(Clone, Copy, Debug)]
pub struct ExportBufferData;

#[derive(Clone, Copy, Debug)]
pub struct KitExportManagerData;

#[derive(Clone, Copy, Debug)]
pub struct KitExportFrameData;

pub struct ExportToplevel {
    pub handle: zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
    pub key: ObjectId,
    pub title: String,
    pub app_id: String,
    pub minimized: bool,
    pub active: bool,
    pub closed: bool,
    pub thumbnail: Option<Arc<IconAsset>>,
    pub last_capture: Option<Instant>,
    pub last_failure: Option<Instant>,
    pub failures: u32,
    pub in_flight: bool,
}

pub struct ExportFrameState {
    pub frame: HyprlandToplevelExportFrameV1,
    pub toplevel_key: ObjectId,
    pub buffer: Option<wl_buffer::WlBuffer>,
    pub pool: Option<RawPool>,
    pub format: Option<wl_shm::Format>,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub copy_sent: bool,
    pub started_at: Instant,
    pub for_reveal: bool,
}

pub struct KitExportFrameState {
    pub frame: KitWindowExportFrameV1,
    pub toplevel_key: ObjectId,
    pub target: KitExportTarget,
    pub buffer: Option<wl_buffer::WlBuffer>,
    pub pool: Option<RawPool>,
    pub format: Option<wl_shm::Format>,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub outer: Option<[i32; 4]>,
    pub radii: [f32; 4],
    pub shadow_enabled: bool,
    pub shadow_blur: f32,
    pub shadow_offset: [f32; 2],
    pub shadow_color: [f32; 3],
    pub shadow_opacity: f32,
    pub opaque: bool,
    pub copy_sent: bool,
    pub started_at: Instant,
}

pub struct DockPreviewProtocol {
    pub export_manager: Option<HyprlandToplevelExportManagerV1>,
    pub kit_export_manager: Option<KitWindowExportManagerV1>,
    pub wlr_manager: Option<zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1>,
    pub wlr_finished: bool,
    pub toplevels: Vec<ExportToplevel>,
    pub frames: HashMap<ObjectId, ExportFrameState>,
    pub kit_frames: HashMap<ObjectId, KitExportFrameState>,
    pub logged_fallback: bool,
    pub logged_failure: bool,
}

impl DockPreviewProtocol {
    pub fn new(
        export_manager: Option<HyprlandToplevelExportManagerV1>,
        kit_export_manager: Option<KitWindowExportManagerV1>,
        wlr_manager: Option<zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1>,
    ) -> Self {
        Self {
            export_manager,
            kit_export_manager,
            wlr_manager,
            wlr_finished: false,
            toplevels: Vec::new(),
            frames: HashMap::new(),
            kit_frames: HashMap::new(),
            logged_fallback: false,
            logged_failure: false,
        }
    }

    pub fn captures_available(&self) -> bool {
        self.export_manager.is_some()
            && !self.wlr_finished
            && (self.wlr_manager.is_some() || !self.toplevels.is_empty())
    }

    pub fn reveal_captures_available(&self) -> bool {
        (self.kit_export_manager.is_some() || self.export_manager.is_some())
            && !self.wlr_finished
            && (self.wlr_manager.is_some() || !self.toplevels.is_empty())
    }

    pub fn has_kit_export(&self) -> bool {
        self.kit_export_manager.is_some()
    }
}

pub struct DockPreviewSurfaceState {
    pub surface: FullOverlaySurface,
    pub item_key: String,
    pub display_index: usize,
    pub anchor_x: f32,
    pub dock_top: f32,
    pub pointer: DockPreviewPointerState,
    pub pointer_inside: bool,
    pub anim_from_alpha: f32,
    pub anim_from_scale: f32,
    pub anim_started_at: Instant,
    pub anim_duration: Duration,
    pub closing: bool,
    pub input_rects: Option<Vec<[i32; 4]>>,
}

pub type PreviewCardSignature = (u64, String, Option<u32>, bool, bool, u64);

pub struct DockPreviewRuntime {
    pub protocol: DockPreviewProtocol,
    pub surface: Option<DockPreviewSurfaceState>,
    pub hover_candidate: Option<(usize, String, Instant)>,
    pub close_at: Option<Instant>,
    pub suppress_hover_item: Option<usize>,
    pub closing_requested: HashMap<u64, Instant>,
    pub last_cards_sig: Vec<PreviewCardSignature>,
    pub render_error: Option<String>,
}

impl DockPreviewRuntime {
    pub fn new(
        export_manager: Option<HyprlandToplevelExportManagerV1>,
        kit_export_manager: Option<KitWindowExportManagerV1>,
        wlr_manager: Option<zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1>,
    ) -> Self {
        Self {
            protocol: DockPreviewProtocol::new(export_manager, kit_export_manager, wlr_manager),
            surface: None,
            hover_candidate: None,
            close_at: None,
            suppress_hover_item: None,
            closing_requested: HashMap::new(),
            last_cards_sig: Vec::new(),
            render_error: None,
        }
    }
}

impl Dispatch2<zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1, App>
    for ForeignToplevelManagerData
{
    fn event(
        &self,
        state: &mut App,
        _proxy: &zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
        state.on_wlr_manager_event(event);
    }

    fn event_created_child(
        opcode: u16,
        qh: &QueueHandle<App>,
    ) -> Arc<dyn wayland_client::backend::ObjectData> {
        match opcode {
            zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => qh
                .make_data::<
                    zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
                    ForeignToplevelHandleData,
                >(ForeignToplevelHandleData),
            _ => panic!("unexpected wlr foreign toplevel child opcode {opcode}"),
        }
    }
}

impl Dispatch2<zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1, App>
    for ForeignToplevelHandleData
{
    fn event(
        &self,
        state: &mut App,
        handle: &zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
        state.on_wlr_handle_event(handle, event);
    }
}

impl Dispatch2<HyprlandToplevelExportManagerV1, App> for ExportManagerData {
    fn event(
        &self,
        _state: &mut App,
        _proxy: &HyprlandToplevelExportManagerV1,
        _event: hyprland_toplevel_export_manager_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
    }
}

impl Dispatch2<HyprlandToplevelExportFrameV1, App> for ExportFrameData {
    fn event(
        &self,
        state: &mut App,
        frame: &HyprlandToplevelExportFrameV1,
        event: hyprland_toplevel_export_frame_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
        state.on_export_frame_event(frame, event);
    }
}

impl Dispatch2<KitWindowExportManagerV1, App> for KitExportManagerData {
    fn event(
        &self,
        _state: &mut App,
        _proxy: &KitWindowExportManagerV1,
        _event: kit_window_export_manager_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
    }
}

impl Dispatch2<KitWindowExportFrameV1, App> for KitExportFrameData {
    fn event(
        &self,
        state: &mut App,
        frame: &KitWindowExportFrameV1,
        event: kit_window_export_frame_v1::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
        state.on_kit_export_frame_event(frame, event);
    }
}

impl Dispatch2<wl_buffer::WlBuffer, App> for ExportBufferData {
    fn event(
        &self,
        _state: &mut App,
        _proxy: &wl_buffer::WlBuffer,
        _event: wl_buffer::Event,
        _conn: &Connection,
        _qh: &QueueHandle<App>,
    ) {
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewMatchInfo<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    pub closed: bool,
}

fn normalized_app_id(value: &str) -> String {
    value.trim().to_lowercase()
}

/// Matches each live window to at most one foreign-toplevel handle. Exact
/// app-id + title pairs win first; same-app handles fill the remainder in
/// server order so duplicate/blank titles still map to a distinct preview.
pub fn match_preview_toplevels(
    windows: &[KitClient],
    toplevels: &[PreviewMatchInfo<'_>],
) -> Vec<Option<usize>> {
    let mut used = vec![false; toplevels.len()];
    let mut out = vec![None; windows.len()];
    let window_app = |window: &KitClient| -> String {
        window
            .app_id
            .as_deref()
            .map(normalized_app_id)
            .unwrap_or_default()
    };
    let window_title =
        |window: &KitClient| -> String { window.title.as_deref().unwrap_or("").trim().to_owned() };
    for (wi, window) in windows.iter().enumerate() {
        let app = window_app(window);
        let title = window_title(window);
        if app.is_empty() || title.is_empty() {
            continue;
        }
        if let Some((ti, _)) = toplevels.iter().enumerate().find(|(ti, toplevel)| {
            !used[*ti]
                && !toplevel.closed
                && normalized_app_id(toplevel.app_id) == app
                && toplevel.title.trim() == title
        }) {
            used[ti] = true;
            out[wi] = Some(ti);
        }
    }
    for (wi, window) in windows.iter().enumerate() {
        if out[wi].is_some() {
            continue;
        }
        let app = window_app(window);
        if app.is_empty() {
            continue;
        }
        if let Some((ti, _)) = toplevels.iter().enumerate().find(|(ti, toplevel)| {
            !used[*ti] && !toplevel.closed && normalized_app_id(toplevel.app_id) == app
        }) {
            used[ti] = true;
            out[wi] = Some(ti);
        }
    }
    for (wi, window) in windows.iter().enumerate() {
        if out[wi].is_some() {
            continue;
        }
        let title = window_title(window);
        if title.is_empty() {
            continue;
        }
        if let Some((ti, _)) = toplevels
            .iter()
            .enumerate()
            .find(|(ti, toplevel)| !used[*ti] && !toplevel.closed && toplevel.title.trim() == title)
        {
            used[ti] = true;
            out[wi] = Some(ti);
        }
    }
    out
}

/// Converts a BGRA `wl_shm` window export (KitWM's `hyprland_toplevel_export_v1`
/// frames use the ARGB8888 memory order B, G, R, A) into a bounded downscaled
/// premultiplied RGBA thumbnail.
pub fn decode_preview_capture(
    width: u32,
    height: u32,
    stride: u32,
    bytes: &[u8],
) -> Result<IconAsset, String> {
    if width == 0 || height == 0 {
        return Err(format!("capture has empty size {width}x{height}"));
    }
    let min_stride = width
        .checked_mul(4)
        .ok_or_else(|| "capture width overflow".to_owned())?;
    if stride < min_stride {
        return Err(format!(
            "capture stride {stride} is smaller than {min_stride}"
        ));
    }
    let needed = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "capture byte size overflow".to_owned())?;
    if needed > PREVIEW_CAPTURE_MAX_BYTES as usize {
        return Err(format!("capture is too large ({needed} bytes)"));
    }
    if bytes.len() < needed {
        return Err(format!(
            "capture has {} bytes, expected at least {needed}",
            bytes.len()
        ));
    }
    let scale = (PREVIEW_THUMB_MAX_W as f32 / width as f32)
        .min(PREVIEW_THUMB_MAX_H as f32 / height as f32)
        .min(1.0);
    let out_w = ((width as f32 * scale).round() as u32).clamp(1, width);
    let out_h = ((height as f32 * scale).round() as u32).clamp(1, height);
    let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let stride = stride as usize;
    let mut any_alpha = false;
    let sample = |sx: u32, sy: u32| -> [u8; 4] {
        let off = sy as usize * stride + sx as usize * 4;
        [bytes[off + 2], bytes[off + 1], bytes[off], bytes[off + 3]]
    };
    for oy in 0..out_h {
        let sy0 =
            (((oy as f32 + 0.25) * height as f32 / out_h as f32).floor() as u32).min(height - 1);
        let sy1 =
            (((oy as f32 + 0.75) * height as f32 / out_h as f32).floor() as u32).min(height - 1);
        for ox in 0..out_w {
            let sx0 =
                (((ox as f32 + 0.25) * width as f32 / out_w as f32).floor() as u32).min(width - 1);
            let sx1 =
                (((ox as f32 + 0.75) * width as f32 / out_w as f32).floor() as u32).min(width - 1);
            let samples = [
                sample(sx0, sy0),
                sample(sx1, sy0),
                sample(sx0, sy1),
                sample(sx1, sy1),
            ];
            let mut sum = [0u32; 4];
            for pixel in samples {
                for channel in 0..4 {
                    sum[channel] += u32::from(pixel[channel]);
                }
            }
            let mut pixel = [
                (sum[0] / 4) as u8,
                (sum[1] / 4) as u8,
                (sum[2] / 4) as u8,
                (sum[3] / 4) as u8,
            ];
            if pixel[3] > 0 {
                any_alpha = true;
                for channel in 0..3 {
                    pixel[channel] = pixel[channel].min(pixel[3]);
                }
            }
            let off = ((oy * out_w + ox) * 4) as usize;
            rgba[off..off + 4].copy_from_slice(&pixel);
        }
    }
    if !any_alpha {
        for pixel in rgba.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    IconAsset::from_premultiplied_rgba(out_w, out_h, rgba)
}

/// Decodes a full-resolution `wl_shm` window export for the startup 3D reveal
/// (capped at `max_dim` per side). Preserves real alpha for transparent windows
/// unless `force_opaque` is set (XRGB8888) or the entire frame has zero alpha.
pub fn decode_reveal_window_capture(
    width: u32,
    height: u32,
    stride: u32,
    bytes: &[u8],
    max_dim: u32,
    force_opaque: bool,
) -> Result<IconAsset, String> {
    if width == 0 || height == 0 {
        return Err(format!("capture has empty size {width}x{height}"));
    }
    let min_stride = width
        .checked_mul(4)
        .ok_or_else(|| "capture width overflow".to_owned())?;
    if stride < min_stride {
        return Err(format!(
            "capture stride {stride} is smaller than {min_stride}"
        ));
    }
    let needed = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "capture byte size overflow".to_owned())?;
    if needed > PREVIEW_CAPTURE_MAX_BYTES as usize {
        return Err(format!("capture is too large ({needed} bytes)"));
    }
    if bytes.len() < needed {
        return Err(format!(
            "capture has {} bytes, expected at least {needed}",
            bytes.len()
        ));
    }
    let max_dim = max_dim.max(1);
    let scale = (max_dim as f32 / width.max(height) as f32).min(1.0);
    let out_w = ((width as f32 * scale).round() as u32).clamp(1, width);
    let out_h = ((height as f32 * scale).round() as u32).clamp(1, height);
    let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let stride = stride as usize;
    let mut any_alpha = force_opaque;
    if out_w == width && out_h == height {
        for y in 0..height as usize {
            let row_off = y * stride;
            let dst_row = y * width as usize * 4;
            for x in 0..width as usize {
                let s = row_off + x * 4;
                let a = if force_opaque { 255 } else { bytes[s + 3] };
                if a > 0 {
                    any_alpha = true;
                }
                let d = dst_row + x * 4;
                rgba[d] = bytes[s + 2].min(a);
                rgba[d + 1] = bytes[s + 1].min(a);
                rgba[d + 2] = bytes[s].min(a);
                rgba[d + 3] = a;
            }
        }
    } else {
        let sample = |sx: u32, sy: u32| -> [u8; 4] {
            let off = sy as usize * stride + sx as usize * 4;
            let a = if force_opaque { 255 } else { bytes[off + 3] };
            [bytes[off + 2], bytes[off + 1], bytes[off], a]
        };
        for oy in 0..out_h {
            let sy0 = (((oy as f32 + 0.25) * height as f32 / out_h as f32).floor() as u32)
                .min(height - 1);
            let sy1 = (((oy as f32 + 0.75) * height as f32 / out_h as f32).floor() as u32)
                .min(height - 1);
            for ox in 0..out_w {
                let sx0 = (((ox as f32 + 0.25) * width as f32 / out_w as f32).floor() as u32)
                    .min(width - 1);
                let sx1 = (((ox as f32 + 0.75) * width as f32 / out_w as f32).floor() as u32)
                    .min(width - 1);
                let samples = [
                    sample(sx0, sy0),
                    sample(sx1, sy0),
                    sample(sx0, sy1),
                    sample(sx1, sy1),
                ];
                let mut sum = [0u32; 4];
                for pixel in samples {
                    for channel in 0..4 {
                        sum[channel] += u32::from(pixel[channel]);
                    }
                }
                let a = (sum[3] / 4) as u8;
                if a > 0 {
                    any_alpha = true;
                }
                let off = ((oy * out_w + ox) * 4) as usize;
                rgba[off] = ((sum[0] / 4) as u8).min(a);
                rgba[off + 1] = ((sum[1] / 4) as u8).min(a);
                rgba[off + 2] = ((sum[2] / 4) as u8).min(a);
                rgba[off + 3] = a;
            }
        }
    }
    if !any_alpha {
        for pixel in rgba.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    IconAsset::from_premultiplied_rgba(out_w, out_h, rgba)
}

impl App {
    fn dispose_export_frame(entry: ExportFrameState) {
        if let Some(buffer) = entry.buffer {
            buffer.destroy();
        }
        drop(entry.pool);
        entry.frame.destroy();
    }

    fn dispose_kit_export_frame(entry: KitExportFrameState) {
        if let Some(buffer) = entry.buffer {
            buffer.destroy();
        }
        drop(entry.pool);
        entry.frame.destroy();
    }

    fn cancel_preview_frames(&mut self) {
        let frames = std::mem::take(&mut self.dock_preview.protocol.frames);
        let mut keys = HashSet::new();
        for (_, entry) in frames {
            keys.insert(entry.toplevel_key.clone());
            Self::dispose_export_frame(entry);
        }
        for toplevel in &mut self.dock_preview.protocol.toplevels {
            if keys.contains(&toplevel.key) {
                toplevel.in_flight = false;
            }
        }
    }

    fn log_preview_fallback_once(&mut self) {
        if !self.dock_preview.protocol.logged_fallback {
            self.dock_preview.protocol.logged_fallback = true;
            atomical::log_warn_ii!(
                "Bwliss: dock previews: per-window capture unavailable; showing icon fallback"
            );
        }
    }

    fn log_preview_failure_once(&mut self, message: String) {
        if !self.dock_preview.protocol.logged_failure {
            self.dock_preview.protocol.logged_failure = true;
            atomical::log_prod!("Bwliss: dock previews: {message}");
        }
    }

    pub(super) fn on_wlr_manager_event(&mut self, event: zwlr_foreign_toplevel_manager_v1::Event) {
        use zwlr_foreign_toplevel_manager_v1::Event;
        match event {
            Event::Toplevel { toplevel } => {
                let key = toplevel.id();
                if !self
                    .dock_preview
                    .protocol
                    .toplevels
                    .iter()
                    .any(|existing| existing.key == key)
                {
                    self.dock_preview.protocol.toplevels.push(ExportToplevel {
                        handle: toplevel,
                        key,
                        title: String::new(),
                        app_id: String::new(),
                        minimized: false,
                        active: false,
                        closed: false,
                        thumbnail: None,
                        last_capture: None,
                        last_failure: None,
                        failures: 0,
                        in_flight: false,
                    });
                }
            }
            Event::Finished => {
                let toplevels = std::mem::take(&mut self.dock_preview.protocol.toplevels);
                drop(toplevels);
                self.cancel_preview_frames();
                let kit_frames = std::mem::take(&mut self.dock_preview.protocol.kit_frames);
                for (_, entry) in kit_frames {
                    let key = entry.toplevel_key.clone();
                    Self::dispose_kit_export_frame(entry);
                    self.finish_reveal_framed_window_capture(
                        key,
                        Err("foreign toplevel manager finished".to_owned()),
                    );
                }
                self.dock_preview.protocol.wlr_manager = None;
                self.dock_preview.protocol.wlr_finished = true;
                self.log_preview_fallback_once();
                if self.dock_preview.surface.is_some() {
                    self.dirty_dock_preview = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn on_wlr_handle_event(
        &mut self,
        handle: &zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
    ) {
        use zwlr_foreign_toplevel_handle_v1::{Event, State};
        let key = handle.id();
        let mut changed = false;
        match event {
            Event::Title { title } => {
                if let Some(toplevel) = self
                    .dock_preview
                    .protocol
                    .toplevels
                    .iter_mut()
                    .find(|toplevel| toplevel.key == key)
                {
                    if toplevel.title != title {
                        toplevel.title = title;
                        changed = true;
                    }
                }
            }
            Event::AppId { app_id } => {
                if let Some(toplevel) = self
                    .dock_preview
                    .protocol
                    .toplevels
                    .iter_mut()
                    .find(|toplevel| toplevel.key == key)
                {
                    if toplevel.app_id != app_id {
                        toplevel.app_id = app_id;
                        changed = true;
                    }
                }
            }
            Event::State { state } => {
                let minimized = state.iter().any(|value| *value == State::Minimized as u8);
                let active = state.iter().any(|value| *value == State::Activated as u8);
                if let Some(toplevel) = self
                    .dock_preview
                    .protocol
                    .toplevels
                    .iter_mut()
                    .find(|toplevel| toplevel.key == key)
                {
                    if toplevel.minimized != minimized || toplevel.active != active {
                        toplevel.minimized = minimized;
                        toplevel.active = active;
                        changed = true;
                    }
                }
            }
            Event::Done => {
                changed = true;
            }
            Event::Closed => {
                if let Some(index) = self
                    .dock_preview
                    .protocol
                    .toplevels
                    .iter()
                    .position(|toplevel| toplevel.key == key)
                {
                    let toplevel = self.dock_preview.protocol.toplevels.remove(index);
                    toplevel.handle.destroy();
                    let frame_ids: Vec<ObjectId> = self
                        .dock_preview
                        .protocol
                        .frames
                        .iter()
                        .filter(|(_, frame)| frame.toplevel_key == key)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for frame_id in frame_ids {
                        if let Some(entry) = self.dock_preview.protocol.frames.remove(&frame_id) {
                            Self::dispose_export_frame(entry);
                        }
                    }
                    let kit_frame_ids: Vec<ObjectId> = self
                        .dock_preview
                        .protocol
                        .kit_frames
                        .iter()
                        .filter(|(_, frame)| frame.toplevel_key == key)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for frame_id in kit_frame_ids {
                        if let Some(entry) = self.dock_preview.protocol.kit_frames.remove(&frame_id)
                        {
                            Self::dispose_kit_export_frame(entry);
                        }
                    }
                    changed = true;
                }
            }
            _ => {}
        }
        if changed && self.dock_preview.surface.is_some() {
            self.dirty_dock_preview = true;
        }
    }

    fn finish_preview_capture(&mut self, key: ObjectId, result: Result<IconAsset, String>) {
        let now = Instant::now();
        let mut error = None;
        let updated = if let Some(toplevel) = self
            .dock_preview
            .protocol
            .toplevels
            .iter_mut()
            .find(|toplevel| toplevel.key == key)
        {
            toplevel.in_flight = false;
            match result {
                Ok(asset) => {
                    toplevel.thumbnail = Some(Arc::new(asset));
                    toplevel.last_capture = Some(now);
                    toplevel.last_failure = None;
                    toplevel.failures = 0;
                    true
                }
                Err(message) => {
                    toplevel.failures = toplevel.failures.saturating_add(1);
                    toplevel.last_failure = Some(now);
                    error = Some(message);
                    false
                }
            }
        } else {
            false
        };
        if updated && self.dock_preview.surface.is_some() {
            self.dirty_dock_preview = true;
        }
        if let Some(message) = error {
            self.log_preview_failure_once(format!("thumbnail capture failed: {message}"));
        }
    }

    fn fail_export_frame(&mut self, frame_id: &ObjectId, message: String) {
        if let Some(entry) = self.dock_preview.protocol.frames.remove(frame_id) {
            let key = entry.toplevel_key.clone();
            let for_reveal = entry.for_reveal;
            Self::dispose_export_frame(entry);
            if for_reveal {
                self.finish_reveal_window_capture(key, Err(message));
            } else {
                self.finish_preview_capture(key, Err(message));
            }
        }
    }

    fn fail_kit_export_frame(&mut self, frame_id: &ObjectId, message: String) {
        if let Some(entry) = self.dock_preview.protocol.kit_frames.remove(frame_id) {
            let key = entry.toplevel_key.clone();
            let target = entry.target;
            Self::dispose_kit_export_frame(entry);
            match target {
                KitExportTarget::Reveal => {
                    self.finish_reveal_framed_window_capture(key, Err(message));
                }
                KitExportTarget::Overview { client_id } => {
                    self.finish_overview_framed_window_capture(client_id, Err(message));
                }
            }
        }
    }

    pub(super) fn on_kit_export_frame_event(
        &mut self,
        frame: &KitWindowExportFrameV1,
        event: kit_window_export_frame_v1::Event,
    ) {
        use kit_window_export_frame_v1::Event;
        let frame_id = frame.id();
        match event {
            Event::Geometry {
                outer_x,
                outer_y,
                outer_w,
                outer_h,
                ..
            } => {
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.outer = Some([outer_x, outer_y, outer_w, outer_h]);
                }
            }
            Event::Radii { tl, tr, br, bl } => {
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.radii = [
                        (tl as f32).max(0.0),
                        (tr as f32).max(0.0),
                        (br as f32).max(0.0),
                        (bl as f32).max(0.0),
                    ];
                }
            }
            Event::Shadow {
                enabled,
                blur,
                offset_x,
                offset_y,
                r,
                g,
                b,
                opacity,
            } => {
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.shadow_enabled = enabled != 0;
                    entry.shadow_blur = (blur as f32).max(0.0);
                    entry.shadow_offset = [offset_x as f32, offset_y as f32];
                    entry.shadow_color = [
                        (r.min(255) as f32) / 255.0,
                        (g.min(255) as f32) / 255.0,
                        (b.min(255) as f32) / 255.0,
                    ];
                    entry.shadow_opacity = (opacity as f32).clamp(0.0, 1.0);
                }
            }
            Event::BlurFlags { opaque, .. } => {
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.opaque = opaque != 0;
                }
            }
            Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.format = if format == wl_shm::Format::Argb8888 as u32 {
                        Some(wl_shm::Format::Argb8888)
                    } else if format == wl_shm::Format::Xrgb8888 as u32 {
                        Some(wl_shm::Format::Xrgb8888)
                    } else {
                        None
                    };
                    entry.width = width;
                    entry.height = height;
                    entry.stride = stride;
                }
            }
            Event::BufferDone => {
                let Some(entry) = self.dock_preview.protocol.kit_frames.get(&frame_id) else {
                    return;
                };
                if entry.copy_sent {
                    return;
                }
                let Some(format) = entry.format else {
                    self.fail_kit_export_frame(
                        &frame_id,
                        "unsupported framed capture format".to_owned(),
                    );
                    return;
                };
                let (width, height, stride) = (entry.width, entry.height, entry.stride);
                let valid = width > 0
                    && height > 0
                    && width <= 16384
                    && height <= 16384
                    && stride >= width.saturating_mul(4);
                if !valid {
                    self.fail_kit_export_frame(
                        &frame_id,
                        format!("invalid framed capture buffer {width}x{height} stride {stride}"),
                    );
                    return;
                }
                let Some(size) = (stride as u64).checked_mul(height as u64) else {
                    self.fail_kit_export_frame(
                        &frame_id,
                        "framed capture size overflow".to_owned(),
                    );
                    return;
                };
                if size > PREVIEW_CAPTURE_MAX_BYTES {
                    self.fail_kit_export_frame(
                        &frame_id,
                        "framed capture buffer too large".to_owned(),
                    );
                    return;
                }
                let Ok(mut pool) = RawPool::new(size as usize, &self.shm) else {
                    self.fail_kit_export_frame(
                        &frame_id,
                        "could not allocate framed capture buffer".to_owned(),
                    );
                    return;
                };
                let buffer = pool.create_buffer(
                    0,
                    width as i32,
                    height as i32,
                    stride as i32,
                    format,
                    ExportBufferData,
                    &self.qh,
                );
                frame.copy(&buffer);
                if let Some(entry) = self.dock_preview.protocol.kit_frames.get_mut(&frame_id) {
                    entry.pool = Some(pool);
                    entry.buffer = Some(buffer);
                    entry.copy_sent = true;
                }
            }
            Event::Ready => {
                let Some(mut entry) = self.dock_preview.protocol.kit_frames.remove(&frame_id)
                else {
                    return;
                };
                let key = entry.toplevel_key.clone();
                let target = entry.target;
                let force_opaque = matches!(entry.format, Some(wl_shm::Format::Xrgb8888));
                let meta = entry.outer.map(|outer| RevealWindowMeta {
                    x: outer[0] as f32,
                    y: outer[1] as f32,
                    w: outer[2] as f32,
                    h: outer[3] as f32,
                    radii: entry.radii,
                    shadow_blur: if entry.shadow_enabled {
                        entry.shadow_blur
                    } else {
                        0.0
                    },
                    shadow_offset: if entry.shadow_enabled {
                        entry.shadow_offset
                    } else {
                        [0.0, 0.0]
                    },
                    shadow_color: entry.shadow_color,
                    shadow_opacity: if entry.shadow_enabled {
                        entry.shadow_opacity
                    } else {
                        0.0
                    },
                    opaque: entry.opaque,
                });
                let max_dim = match target {
                    KitExportTarget::Reveal => 2048,
                    KitExportTarget::Overview { .. } => 720,
                };
                let decoded = match (entry.pool.as_mut(), meta) {
                    (Some(pool), Some(meta)) => {
                        let len = (entry.stride as usize).saturating_mul(entry.height as usize);
                        let len = len.min(pool.len());
                        let map = pool.mmap();
                        decode_reveal_window_capture(
                            entry.width,
                            entry.height,
                            entry.stride,
                            &map[..len],
                            max_dim,
                            force_opaque,
                        )
                        .map(|asset| (asset, meta))
                    }
                    (_, None) => Err("framed capture finished without geometry".to_owned()),
                    (None, _) => Err("framed capture finished without a buffer".to_owned()),
                };
                Self::dispose_kit_export_frame(entry);
                match target {
                    KitExportTarget::Reveal => {
                        self.finish_reveal_framed_window_capture(key, decoded);
                    }
                    KitExportTarget::Overview { client_id } => {
                        self.finish_overview_framed_window_capture(client_id, decoded);
                    }
                }
            }
            Event::Failed => {
                self.fail_kit_export_frame(
                    &frame_id,
                    "compositor rejected framed capture".to_owned(),
                );
            }
        }
    }

    pub(super) fn on_export_frame_event(
        &mut self,
        frame: &HyprlandToplevelExportFrameV1,
        event: hyprland_toplevel_export_frame_v1::Event,
    ) {
        use hyprland_toplevel_export_frame_v1::Event;
        let frame_id = frame.id();
        match event {
            Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                if let Some(entry) = self.dock_preview.protocol.frames.get_mut(&frame_id) {
                    entry.format = match format {
                        WEnum::Value(format @ wl_shm::Format::Argb8888)
                        | WEnum::Value(format @ wl_shm::Format::Xrgb8888) => Some(format),
                        _ => None,
                    };
                    entry.width = width;
                    entry.height = height;
                    entry.stride = stride;
                }
            }
            Event::BufferDone => {
                let Some(entry) = self.dock_preview.protocol.frames.get(&frame_id) else {
                    return;
                };
                if entry.copy_sent {
                    return;
                }
                let Some(format) = entry.format else {
                    self.fail_export_frame(&frame_id, "unsupported capture format".to_owned());
                    return;
                };
                let (width, height, stride) = (entry.width, entry.height, entry.stride);
                let valid = width > 0
                    && height > 0
                    && width <= 16384
                    && height <= 16384
                    && stride >= width.saturating_mul(4);
                if !valid {
                    self.fail_export_frame(
                        &frame_id,
                        format!("invalid capture buffer {width}x{height} stride {stride}"),
                    );
                    return;
                }
                let Some(size) = (stride as u64).checked_mul(height as u64) else {
                    self.fail_export_frame(&frame_id, "capture size overflow".to_owned());
                    return;
                };
                if size > PREVIEW_CAPTURE_MAX_BYTES {
                    self.fail_export_frame(&frame_id, "capture buffer too large".to_owned());
                    return;
                }
                let Ok(mut pool) = RawPool::new(size as usize, &self.shm) else {
                    self.fail_export_frame(
                        &frame_id,
                        "could not allocate capture buffer".to_owned(),
                    );
                    return;
                };
                let buffer = pool.create_buffer(
                    0,
                    width as i32,
                    height as i32,
                    stride as i32,
                    format,
                    ExportBufferData,
                    &self.qh,
                );
                frame.copy(&buffer, 1);
                if let Some(entry) = self.dock_preview.protocol.frames.get_mut(&frame_id) {
                    entry.pool = Some(pool);
                    entry.buffer = Some(buffer);
                    entry.copy_sent = true;
                }
            }
            Event::Ready { .. } => {
                let Some(mut entry) = self.dock_preview.protocol.frames.remove(&frame_id) else {
                    return;
                };
                let key = entry.toplevel_key.clone();
                let for_reveal = entry.for_reveal;
                let force_opaque = matches!(entry.format, Some(wl_shm::Format::Xrgb8888));
                let decoded = match entry.pool.as_mut() {
                    Some(pool) => {
                        let len = (entry.stride as usize).saturating_mul(entry.height as usize);
                        let len = len.min(pool.len());
                        let map = pool.mmap();
                        if for_reveal {
                            decode_reveal_window_capture(
                                entry.width,
                                entry.height,
                                entry.stride,
                                &map[..len],
                                2048,
                                force_opaque,
                            )
                        } else {
                            decode_preview_capture(
                                entry.width,
                                entry.height,
                                entry.stride,
                                &map[..len],
                            )
                        }
                    }
                    None => Err("capture finished without a buffer".to_owned()),
                };
                Self::dispose_export_frame(entry);
                if for_reveal {
                    self.finish_reveal_window_capture(key, decoded);
                } else {
                    self.finish_preview_capture(key, decoded);
                }
            }
            Event::Failed => {
                self.fail_export_frame(&frame_id, "compositor rejected capture".to_owned());
            }
            _ => {}
        }
    }

    fn start_preview_capture(&mut self, index: usize, now: Instant) -> bool {
        let Some(manager) = self.dock_preview.protocol.export_manager.clone() else {
            return false;
        };
        let Some((handle, key)) = self
            .dock_preview
            .protocol
            .toplevels
            .get(index)
            .map(|toplevel| (toplevel.handle.clone(), toplevel.key.clone()))
        else {
            return false;
        };
        let frame = manager.capture_toplevel_with_wlr_toplevel_handle(
            0,
            &handle,
            &self.qh,
            ExportFrameData,
        );
        let frame_id = frame.id();
        if let Some(toplevel) = self.dock_preview.protocol.toplevels.get_mut(index) {
            toplevel.in_flight = true;
        }
        self.dock_preview.protocol.frames.insert(
            frame_id,
            ExportFrameState {
                frame,
                toplevel_key: key,
                buffer: None,
                pool: None,
                format: None,
                width: 0,
                height: 0,
                stride: 0,
                copy_sent: false,
                started_at: now,
                for_reveal: false,
            },
        );
        true
    }

    pub(super) fn start_reveal_framed_window_capture(
        &mut self,
        index: usize,
        now: Instant,
    ) -> Option<ObjectId> {
        self.start_kit_framed_capture(index, KitExportTarget::Reveal, now)
    }

    pub(super) fn start_overview_framed_window_capture(
        &mut self,
        index: usize,
        client_id: u64,
        now: Instant,
    ) -> Option<ObjectId> {
        self.start_kit_framed_capture(index, KitExportTarget::Overview { client_id }, now)
    }

    fn start_kit_framed_capture(
        &mut self,
        index: usize,
        target: KitExportTarget,
        now: Instant,
    ) -> Option<ObjectId> {
        let manager = self.dock_preview.protocol.kit_export_manager.clone()?;
        let (handle, key) = self
            .dock_preview
            .protocol
            .toplevels
            .get(index)
            .map(|toplevel| (toplevel.handle.clone(), toplevel.key.clone()))?;
        let frame = manager.capture_framed(&handle, &self.qh, KitExportFrameData);
        let frame_id = frame.id();
        self.dock_preview.protocol.kit_frames.insert(
            frame_id,
            KitExportFrameState {
                frame,
                toplevel_key: key.clone(),
                target,
                buffer: None,
                pool: None,
                format: None,
                width: 0,
                height: 0,
                stride: 0,
                outer: None,
                radii: [0.0; 4],
                shadow_enabled: false,
                shadow_blur: 0.0,
                shadow_offset: [0.0, 0.0],
                shadow_color: [0.0; 3],
                shadow_opacity: 0.0,
                opaque: false,
                copy_sent: false,
                started_at: now,
            },
        );
        Some(key)
    }

    pub(super) fn start_reveal_window_capture(
        &mut self,
        index: usize,
        now: Instant,
    ) -> Option<ObjectId> {
        let manager = self.dock_preview.protocol.export_manager.clone()?;
        let (handle, key) = self
            .dock_preview
            .protocol
            .toplevels
            .get(index)
            .map(|toplevel| (toplevel.handle.clone(), toplevel.key.clone()))?;
        let frame = manager.capture_toplevel_with_wlr_toplevel_handle(
            0,
            &handle,
            &self.qh,
            ExportFrameData,
        );
        let frame_id = frame.id();
        self.dock_preview.protocol.frames.insert(
            frame_id,
            ExportFrameState {
                frame,
                toplevel_key: key.clone(),
                buffer: None,
                pool: None,
                format: None,
                width: 0,
                height: 0,
                stride: 0,
                copy_sent: false,
                started_at: now,
                for_reveal: true,
            },
        );
        Some(key)
    }

    pub(super) fn reveal_preview_match_infos(&self) -> Vec<PreviewMatchInfo<'_>> {
        self.preview_match_infos()
    }

    fn preview_match_infos(&self) -> Vec<PreviewMatchInfo<'_>> {
        self.dock_preview
            .protocol
            .toplevels
            .iter()
            .map(|toplevel| PreviewMatchInfo {
                app_id: &toplevel.app_id,
                title: &toplevel.title,
                closed: toplevel.closed,
            })
            .collect()
    }

    fn preview_card_targets_for_item(&self, item: &DockItem) -> Vec<PreviewCardTarget> {
        let windows: Vec<KitClient> = item
            .windows
            .iter()
            .filter(|window| !self.dock_preview.closing_requested.contains_key(&window.id))
            .cloned()
            .collect();
        if windows.is_empty() {
            return Vec::new();
        }
        let infos = self.preview_match_infos();
        let mapping = match_preview_toplevels(&windows, &infos);
        windows
            .into_iter()
            .zip(mapping)
            .map(|(window, toplevel_index)| {
                let title = window
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .map_or_else(|| item.name.clone(), str::to_owned);
                let workspace = window.tags.first().copied();
                let thumbnail = toplevel_index.and_then(|index| {
                    self.dock_preview
                        .protocol
                        .toplevels
                        .get(index)
                        .and_then(|toplevel| toplevel.thumbnail.clone())
                });
                let client_id = window.id;
                PreviewCardTarget {
                    card: DockPreviewCard {
                        window_id: client_id,
                        title,
                        workspace,
                        focused: window.focused,
                        minimized: window.minimized,
                        thumbnail,
                    },
                    client_id,
                    toplevel_index,
                }
            })
            .collect()
    }

    fn dock_preview_targets_for_key(&self, item_key: &str) -> Vec<PreviewCardTarget> {
        self.dock_items
            .iter()
            .find(|item| item.key == item_key)
            .map(|item| self.preview_card_targets_for_item(item))
            .unwrap_or_default()
    }

    fn dock_preview_state_now(
        &self,
    ) -> Option<(DockPreviewModel, DockPreviewLayout, Vec<PreviewCardTarget>)> {
        let state = self.dock_preview.surface.as_ref()?;
        let item = self
            .dock_items
            .iter()
            .find(|item| item.key == state.item_key)?;
        let targets = self.preview_card_targets_for_item(item);
        if targets.is_empty() {
            return None;
        }
        let (width, height) = self.screen_logical_size().unwrap_or((1280, 800));
        let app_icon = self
            .dock_icons
            .get(&item.key)
            .and_then(|cached| cached.asset.clone());
        let model = DockPreviewModel {
            width: width as f32,
            height: height as f32,
            app_name: item.name.clone(),
            app_icon,
            cards: targets.iter().map(|target| target.card.clone()).collect(),
            anchor_x: state.anchor_x,
            dock_top: state.dock_top,
            hover: state.pointer.hover,
            close_hover: state.pointer.close_hover,
            pressed: state.pointer.pressed,
        };
        let layout = dock_preview_layout(&model, &self.look);
        Some((model, layout, targets))
    }

    fn dock_preview_anchor_for(&self, display_index: usize) -> Option<(f32, f32)> {
        let dock = self.dock_surface.as_ref()?;
        let model = self.dock_model()?;
        let rows = self.motion.dock_row_energies();
        let layout = dock_layout_animated_rows(
            model.width,
            model.height,
            &model.entries,
            &self.look,
            model.pointer_x,
            rows,
        );
        let slot = layout
            .slots
            .iter()
            .find(|slot| slot.index == display_index)?;
        let (_, screen_h) = self.screen_logical_size().unwrap_or((dock.logical_w, 800));
        let dock_top = (screen_h as f32 - dock.logical_h as f32) + layout.panel.y;
        Some((slot.icon.cx(), dock_top))
    }

    fn dock_preview_display_item_info(&self, index: usize) -> Option<(String, usize)> {
        let offset = usize::from(!self.look.dock.hide_launcher);
        if index < offset {
            return None;
        }
        let item = self
            .dock_items
            .iter()
            .filter(|item| item.pinned || self.look.dock.show_running)
            .nth(index - offset)?;
        let count = item
            .windows
            .iter()
            .filter(|window| !self.dock_preview.closing_requested.contains_key(&window.id))
            .count();
        Some((item.key.clone(), count))
    }

    fn dock_preview_remaining_for_open_item(&self) -> usize {
        let Some(state) = self.dock_preview.surface.as_ref() else {
            return 0;
        };
        self.dock_items
            .iter()
            .find(|item| item.key == state.item_key)
            .map_or(0, |item| {
                item.windows
                    .iter()
                    .filter(|window| !self.dock_preview.closing_requested.contains_key(&window.id))
                    .count()
            })
    }

    fn dock_preview_open_app_id(&self) -> Option<String> {
        let key = self
            .dock_preview
            .surface
            .as_ref()
            .map(|state| state.item_key.clone())?;
        let item = self.dock_items.iter().find(|item| item.key == key)?;
        self.dock_genie_app_id(item)
    }

    fn dock_preview_transform(
        state: &DockPreviewSurfaceState,
        now: Instant,
        reduced: bool,
    ) -> ((f32, f32), bool, bool) {
        if reduced || state.anim_duration.is_zero() {
            return if state.closing {
                ((0.0, DOCK_PREVIEW_CLOSED_SCALE), false, true)
            } else {
                ((1.0, 1.0), false, false)
            };
        }
        let t = now
            .saturating_duration_since(state.anim_started_at)
            .as_secs_f32()
            / state.anim_duration.as_secs_f32().max(0.001);
        if t >= 1.0 {
            return if state.closing {
                ((0.0, DOCK_PREVIEW_CLOSED_SCALE), false, true)
            } else {
                ((1.0, 1.0), false, false)
            };
        }
        (
            dock_preview_segment_transform(
                state.anim_from_alpha,
                state.anim_from_scale,
                !state.closing,
                t,
            ),
            true,
            false,
        )
    }

    pub(super) fn dock_preview_animating(&self) -> bool {
        self.dock_preview.surface.as_ref().is_some_and(|state| {
            Self::dock_preview_transform(state, Instant::now(), self.motion.reduced).1
        })
    }

    pub(super) fn destroy_dock_preview_now(&mut self) {
        self.cancel_preview_frames();
        if let Some(state) = self.dock_preview.surface.take() {
            Self::destroy_full_overlay(state.surface);
            atomical::log_prod!("Bwliss: dock preview closed");
        }
        self.dock_preview.close_at = None;
        self.dock_preview.last_cards_sig.clear();
        self.dirty_dock_preview = false;
        self.dock_preview.render_error = None;
    }

    pub(super) fn close_dock_preview(&mut self) {
        let exit_ms = dock_preview_exit_ms(&self.look);
        if self.motion.reduced || exit_ms <= 0.0 {
            self.destroy_dock_preview_now();
            return;
        }
        let now = Instant::now();
        let Some(state) = self.dock_preview.surface.as_mut() else {
            self.dirty_dock_preview = false;
            return;
        };
        if state.closing {
            self.dirty_dock_preview = true;
            return;
        }
        let ((alpha, scale), _, _) = Self::dock_preview_transform(state, now, false);
        state.closing = true;
        state.anim_from_alpha = alpha;
        state.anim_from_scale = scale;
        state.anim_started_at = now;
        state.anim_duration = Duration::from_millis(exit_ms.max(0.0) as u64);
        state.pointer = DockPreviewPointerState::default();
        state.pointer_inside = false;
        if let Ok(region) = Region::new(&self.compositor_state) {
            state
                .surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            state.surface.layer.wl_surface().commit();
            state.input_rects = Some(Vec::new());
        }
        self.cancel_preview_frames();
        self.dock_preview.close_at = None;
        self.dirty_dock_preview = true;
    }

    pub(super) fn open_dock_preview(&mut self, display_index: usize, item_key: String) {
        let Some((anchor_x, dock_top)) = self.dock_preview_anchor_for(display_index) else {
            return;
        };
        if !self.dock_preview.protocol.captures_available() {
            self.log_preview_fallback_once();
        }
        let now = Instant::now();
        let enter_ms = dock_preview_enter_ms(&self.look);
        let enter_duration = if self.motion.reduced || enter_ms <= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_millis(enter_ms.max(0.0) as u64)
        };
        let reuse = self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| !state.closing);
        if reuse {
            let ((from_alpha, from_scale), _, _) = {
                let state = self.dock_preview.surface.as_ref().expect("checked above");
                Self::dock_preview_transform(state, now, self.motion.reduced)
            };
            self.cancel_preview_frames();
            if let Some(state) = self.dock_preview.surface.as_mut() {
                state.item_key = item_key.clone();
                state.display_index = display_index;
                state.anchor_x = anchor_x;
                state.dock_top = dock_top;
                state.pointer = DockPreviewPointerState::default();
                state.pointer_inside = false;
                state.anim_from_alpha = from_alpha;
                state.anim_from_scale = from_scale;
                state.anim_started_at = now;
                state.anim_duration = enter_duration;
                state.closing = false;
                state.input_rects = None;
            }
            self.dock_preview.close_at = None;
            self.dock_preview.last_cards_sig.clear();
            atomical::log_prod!("Bwliss: dock preview open {} (switched)", item_key);
            self.dock_preview.hover_candidate = Some((display_index, item_key, now));
            self.dirty_dock_preview = true;
            return;
        }
        if self.dock_preview.surface.is_some() {
            self.destroy_dock_preview_now();
        }
        let surface = match self.create_pointer_overlay_surface("bwliss-dock-preview") {
            Ok(surface) => surface,
            Err(err) => {
                self.log_preview_failure_once(format!("could not create preview surface: {err}"));
                return;
            }
        };
        if let Ok(region) = Region::new(&self.compositor_state) {
            surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            surface.layer.wl_surface().commit();
        }
        self.dock_preview.surface = Some(DockPreviewSurfaceState {
            surface,
            item_key: item_key.clone(),
            display_index,
            anchor_x,
            dock_top,
            pointer: DockPreviewPointerState::default(),
            pointer_inside: false,
            anim_from_alpha: 0.0,
            anim_from_scale: DOCK_PREVIEW_CLOSED_SCALE,
            anim_started_at: now,
            anim_duration: enter_duration,
            closing: false,
            input_rects: Some(Vec::new()),
        });
        self.dock_preview.close_at = None;
        self.dock_preview.last_cards_sig.clear();
        atomical::log_prod!("Bwliss: dock preview open {item_key}");
        self.dock_preview.hover_candidate = Some((display_index, item_key, now));
        self.dirty_dock_preview = true;
    }

    pub(super) fn dismiss_dock_preview_for_dock_click(&mut self, hit: Option<usize>) {
        if self.dock_preview.surface.is_none() {
            return;
        }
        self.dock_preview.suppress_hover_item = hit;
        self.dock_preview.hover_candidate = None;
        self.destroy_dock_preview_now();
    }

    pub(super) fn dismiss_dock_preview_for_menu(&mut self, hit: Option<usize>) {
        if self.dock_preview.surface.is_none() {
            return;
        }
        self.dock_preview.suppress_hover_item = hit;
        self.dock_preview.hover_candidate = None;
        self.destroy_dock_preview_now();
    }

    fn request_preview_captures_due(&mut self, now: Instant) {
        if self.dock_preview.protocol.export_manager.is_none() {
            return;
        }
        let Some(open_key) = self
            .dock_preview
            .surface
            .as_ref()
            .map(|state| state.item_key.clone())
        else {
            return;
        };
        if self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.closing)
        {
            return;
        }
        let targets = self.dock_preview_targets_for_key(&open_key);
        let mut seen = HashSet::new();
        let mut due = Vec::new();
        for target in &targets {
            let Some(index) = target.toplevel_index else {
                continue;
            };
            if !seen.insert(index) {
                continue;
            }
            let Some(toplevel) = self.dock_preview.protocol.toplevels.get(index) else {
                continue;
            };
            if toplevel.closed || toplevel.in_flight {
                continue;
            }
            if let Some(failed_at) = toplevel.last_failure {
                let retry = if toplevel.thumbnail.is_none() {
                    PREVIEW_RETRY
                } else {
                    PREVIEW_REFRESH_RETRY
                };
                if now.saturating_duration_since(failed_at) < retry {
                    continue;
                }
            }
            let needs = toplevel.thumbnail.is_none()
                || toplevel
                    .last_capture
                    .is_none_or(|at| now.saturating_duration_since(at) >= PREVIEW_REFRESH);
            if needs {
                due.push((toplevel.thumbnail.is_some(), index));
            }
        }
        due.sort_by_key(|(has_thumbnail, _)| *has_thumbnail);
        let mut active = self.dock_preview.protocol.frames.len();
        let mut started = 0;
        for (_, index) in due {
            if started >= PREVIEW_CAPTURES_PER_TICK || active >= PREVIEW_MAX_FRAMES {
                break;
            }
            if self.start_preview_capture(index, now) {
                started += 1;
                active += 1;
            }
        }
    }

    fn update_dock_preview_input_region(&mut self, layout: &DockPreviewLayout, closing: bool) {
        let quantized: Vec<[i32; 4]> = if closing {
            Vec::new()
        } else {
            dock_preview_input_rects(layout)
                .into_iter()
                .filter_map(|rect| {
                    let x = rect.x.floor() as i32;
                    let y = rect.y.floor() as i32;
                    let right = rect.right().ceil() as i32;
                    let bottom = rect.bottom().ceil() as i32;
                    let w = right.saturating_sub(x);
                    let h = bottom.saturating_sub(y);
                    (w > 0 && h > 0).then_some([x, y, w, h])
                })
                .collect()
        };
        let unchanged = self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.input_rects.as_deref() == Some(quantized.as_slice()));
        if unchanged {
            return;
        }
        let Ok(region) = Region::new(&self.compositor_state) else {
            return;
        };
        for [x, y, w, h] in &quantized {
            region.add(*x, *y, *w, *h);
        }
        if let Some(state) = self.dock_preview.surface.as_mut() {
            state
                .surface
                .layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            state.surface.layer.wl_surface().commit();
            state.input_rects = Some(quantized);
        }
    }

    pub(super) fn render_dock_preview(&mut self) {
        let Some(state) = self.dock_preview.surface.as_ref() else {
            self.dirty_dock_preview = false;
            return;
        };
        if !state.surface.configured {
            return;
        }
        let now = Instant::now();
        let ((alpha, scale), animating, done) =
            Self::dock_preview_transform(state, now, self.motion.reduced);
        if done {
            self.destroy_dock_preview_now();
            return;
        }
        let Some((model, layout, _)) = self.dock_preview_state_now() else {
            self.close_dock_preview();
            return;
        };
        let closing = self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.closing);
        self.update_dock_preview_input_region(&layout, closing);
        let scene = dock_preview_scene(&model, self.motion.theme(), &self.look, alpha, scale);
        let outcome = {
            let Some(state) = self.dock_preview.surface.as_mut() else {
                self.dirty_dock_preview = false;
                return;
            };
            let Some(target) = state.surface.target.as_mut() else {
                self.dirty_dock_preview = false;
                return;
            };
            self.renderer.render(target, &scene)
        };
        match outcome {
            Ok(RenderOutcome::Presented) => {
                self.dirty_dock_preview = animating;
                self.dock_preview.render_error = None;
            }
            Ok(RenderOutcome::Deferred) => {}
            Err(err) => {
                let message = err.to_string();
                if self.dock_preview.render_error.as_deref() != Some(message.as_str()) {
                    atomical::log_error!("Bwliss: dock preview render failed: {message}");
                    self.dock_preview.render_error = Some(message);
                }
                self.dirty_dock_preview = animating;
            }
        }
    }

    pub(super) fn set_dock_preview_scale(&mut self, scale: f64) {
        if let Some(state) = self.dock_preview.surface.as_mut() {
            if Self::set_full_overlay_scale(&mut state.surface, &self.renderer, scale, &self.surface_viewports, &mut self.viewport_applied) {
                self.dirty_dock_preview = true;
            }
        }
    }

    pub(super) fn dock_preview_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let Some((_, layout, targets)) = self.dock_preview_state_now() else {
            return;
        };
        let (x, y) = (position.0 as f32, position.1 as f32);
        let leaves = matches!(kind, PointerEventKind::Leave { .. });
        let hit = if leaves {
            None
        } else {
            dock_preview_hit(&layout, x, y)
        };
        let event = match kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                DockPreviewPointerEvent::Pointer(hit)
            }
            PointerEventKind::Leave { .. } => DockPreviewPointerEvent::Leave,
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                DockPreviewPointerEvent::PressLeft(hit)
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                DockPreviewPointerEvent::ReleaseLeft(hit)
            }
            _ => return,
        };
        let action = {
            let Some(state) = self.dock_preview.surface.as_mut() else {
                return;
            };
            if state.closing {
                return;
            }
            let outcome = apply_dock_preview_pointer(&mut state.pointer, event);
            let inside_changed = state.pointer_inside != !leaves;
            state.pointer_inside = !leaves;
            if outcome.changed || inside_changed {
                self.dirty_dock_preview = true;
            }
            outcome.action
        };
        if leaves {
            if self.dock_preview.close_at.is_none() {
                let grace = dock_preview_leave_grace_ms(&self.look).max(0.0) as u64;
                self.dock_preview.close_at = Some(Instant::now() + Duration::from_millis(grace));
            }
        } else {
            self.dock_preview.close_at = None;
        }
        match action {
            Some(DockPreviewAction::Activate(index)) => {
                if let Some(target) = targets.get(index) {
                    let client_id = target.client_id;
                    let minimized = target.card.minimized
                        || target
                            .toplevel_index
                            .and_then(|toplevel_index| {
                                self.dock_preview
                                    .protocol
                                    .toplevels
                                    .get(toplevel_index)
                                    .map(|toplevel| toplevel.minimized)
                            })
                            .unwrap_or(false);
                    if minimized {
                        let app_id = self.dock_preview_open_app_id();
                        self.request_genie_restore(client_id, app_id.as_deref());
                    } else {
                        let activated = target
                            .toplevel_index
                            .and_then(|toplevel_index| {
                                self.dock_preview
                                    .protocol
                                    .toplevels
                                    .get(toplevel_index)
                                    .map(|toplevel| toplevel.handle.clone())
                            })
                            .is_some_and(|handle| {
                                if let Some(seat) = self.seat.as_ref() {
                                    handle.activate(seat);
                                    true
                                } else {
                                    false
                                }
                            });
                        if !activated {
                            self.dispatch_kit_focus_window(client_id);
                        }
                    }
                }
                self.close_dock_preview();
            }
            Some(DockPreviewAction::Close(index)) => {
                if let Some(target) = targets.get(index) {
                    let client_id = target.client_id;
                    let closed = target
                        .toplevel_index
                        .and_then(|toplevel_index| {
                            self.dock_preview
                                .protocol
                                .toplevels
                                .get(toplevel_index)
                                .map(|toplevel| toplevel.handle.clone())
                        })
                        .is_some_and(|handle| {
                            handle.close();
                            true
                        });
                    if !closed {
                        self.dispatch_kit_close_window(client_id);
                    }
                    self.dock_preview
                        .closing_requested
                        .insert(client_id, Instant::now());
                    if let Some(state) = self.dock_preview.surface.as_mut() {
                        state.pointer = DockPreviewPointerState::default();
                        state.pointer_inside = true;
                    }
                    self.dock_preview.last_cards_sig.clear();
                    if self.dock_preview_remaining_for_open_item() == 0 {
                        self.close_dock_preview();
                    } else {
                        self.dirty_dock_preview = true;
                    }
                }
            }
            None => {}
        }
    }

    pub(super) fn tick_dock_preview(&mut self, now: Instant) {
        let stale_frames: Vec<ObjectId> = self
            .dock_preview
            .protocol
            .frames
            .iter()
            .filter(|(_, frame)| {
                now.saturating_duration_since(frame.started_at) >= Duration::from_secs(2)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for frame_id in stale_frames {
            self.fail_export_frame(&frame_id, "capture timed out".to_owned());
        }
        let stale_kit_frames: Vec<ObjectId> = self
            .dock_preview
            .protocol
            .kit_frames
            .iter()
            .filter(|(_, frame)| {
                now.saturating_duration_since(frame.started_at) >= Duration::from_secs(2)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for frame_id in stale_kit_frames {
            self.fail_kit_export_frame(&frame_id, "framed capture timed out".to_owned());
        }
        let present: HashSet<u64> = self
            .dock_items
            .iter()
            .flat_map(|item| item.windows.iter().map(|window| window.id))
            .collect();
        self.dock_preview.closing_requested.retain(|id, at| {
            present.contains(id) && now.saturating_duration_since(*at) < PREVIEW_CLOSE_FORGET
        });
        if !self.look.dock.enabled
            || self.lockscreen.is_some()
            || self.screenshot.is_some()
            || self.launcher_is_visible()
        {
            if self.dock_preview.surface.is_some() {
                self.destroy_dock_preview_now();
            }
            self.dock_preview.hover_candidate = None;
            self.dock_preview.close_at = None;
            return;
        }
        if let Some(state) = self.dock_preview.surface.as_ref() {
            let (_, animating, done) =
                Self::dock_preview_transform(state, now, self.motion.reduced);
            if done {
                self.destroy_dock_preview_now();
                return;
            }
            if animating {
                self.dirty_dock_preview = true;
            }
        }
        let dock_hover = self
            .dock_surface
            .as_ref()
            .and_then(|dock| dock.pointer.hover);
        let dock_pressed = self
            .dock_surface
            .as_ref()
            .and_then(|dock| dock.pointer.pressed);
        let dock_dragging = self
            .dock_surface
            .as_ref()
            .and_then(|dock| dock.drag_pin.as_ref())
            .is_some_and(|drag| drag.active);
        let menu_open = self.dock_menu.as_ref().is_some_and(|menu| !menu.closing);
        if self
            .dock_preview
            .suppress_hover_item
            .is_some_and(|index| dock_hover != Some(index))
        {
            self.dock_preview.suppress_hover_item = None;
        }
        let preview_closing = self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.closing);
        if menu_open && self.dock_preview.surface.is_some() && !preview_closing {
            self.close_dock_preview();
        }
        if preview_closing {
            return;
        }
        if self.dock_preview.surface.is_some() {
            let open_key = self
                .dock_preview
                .surface
                .as_ref()
                .map(|state| state.item_key.clone())
                .unwrap_or_default();
            let open_index = self
                .dock_preview
                .surface
                .as_ref()
                .map(|state| state.display_index)
                .unwrap_or(usize::MAX);
            let targets = self.dock_preview_targets_for_key(&open_key);
            if targets.is_empty() {
                self.close_dock_preview();
                return;
            }
            let sig: Vec<PreviewCardSignature> = targets
                .iter()
                .map(|target| {
                    (
                        target.card.window_id,
                        target.card.title.clone(),
                        target.card.workspace,
                        target.card.focused,
                        target.card.minimized,
                        target
                            .card
                            .thumbnail
                            .as_ref()
                            .map_or(0, |asset| asset.key.hash),
                    )
                })
                .collect();
            if sig != self.dock_preview.last_cards_sig {
                self.dock_preview.last_cards_sig = sig;
                self.dirty_dock_preview = true;
            }
            let pointer_inside = self
                .dock_preview
                .surface
                .as_ref()
                .is_some_and(|state| state.pointer_inside);
            let same_dock_hover = dock_hover == Some(open_index) && dock_pressed.is_none();
            let held = pointer_inside || same_dock_hover;
            if held {
                self.dock_preview.close_at = None;
            } else if self.dock_preview.close_at.is_none() {
                let grace = dock_preview_leave_grace_ms(&self.look).max(0.0) as u64;
                self.dock_preview.close_at = Some(now + Duration::from_millis(grace));
            } else if self
                .dock_preview
                .close_at
                .is_some_and(|close_at| now >= close_at)
            {
                self.close_dock_preview();
                return;
            }
            self.request_preview_captures_due(now);
        }
        let suppressed = self
            .dock_preview
            .suppress_hover_item
            .is_some_and(|index| Some(index) == dock_hover);
        if let Some(index) = dock_hover
            .filter(|_| !suppressed && !menu_open && !dock_dragging && dock_pressed.is_none())
        {
            if let Some((key, count)) = self.dock_preview_display_item_info(index) {
                if count >= 2 {
                    let same = self.dock_preview.hover_candidate.as_ref().is_some_and(
                        |(candidate_index, candidate_key, _)| {
                            *candidate_index == index && *candidate_key == key
                        },
                    );
                    if !same {
                        self.dock_preview.hover_candidate = Some((index, key.clone(), now));
                    }
                    let since = self
                        .dock_preview
                        .hover_candidate
                        .as_ref()
                        .map_or(now, |(_, _, at)| *at);
                    let delay = dock_preview_delay_ms(&self.look, self.motion.reduced).max(0.0);
                    let elapsed_ms = now.saturating_duration_since(since).as_secs_f32() * 1000.0;
                    if elapsed_ms >= delay {
                        let open_same = self
                            .dock_preview
                            .surface
                            .as_ref()
                            .is_some_and(|state| !state.closing && state.item_key == key);
                        if !open_same {
                            self.open_dock_preview(index, key);
                        }
                    }
                } else {
                    self.dock_preview.hover_candidate = None;
                }
            } else {
                self.dock_preview.hover_candidate = None;
            }
        } else if !suppressed {
            self.dock_preview.hover_candidate = None;
        }
    }
}

struct PreviewCardTarget {
    card: DockPreviewCard,
    client_id: u64,
    toplevel_index: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(id: u64, app_id: &str, title: &str) -> KitClient {
        KitClient {
            id,
            app_id: Some(app_id.to_owned()),
            title: Some(title.to_owned()),
            pid: None,
            minimized: false,
            focused: false,
            floating: false,
            fullscreen: false,
            monitor: None,
            tags: vec![1],
            x: 0,
            y: 0,
            width: 800,
            height: 600,
            z_order: None,
        }
    }

    fn info<'a>(app_id: &'a str, title: &'a str) -> PreviewMatchInfo<'a> {
        PreviewMatchInfo {
            app_id,
            title,
            closed: false,
        }
    }

    #[test]
    fn matches_windows_to_distinct_toplevels_by_title_then_order() {
        let windows = vec![
            client(1, "zen", "Docs"),
            client(2, "zen", "Docs"),
            client(3, "zen", "News"),
            client(4, "other", "Other"),
        ];
        let toplevels = vec![
            info("zen", "News"),
            info("zen", "Docs"),
            info("zen", "Docs"),
            info("other", "Other"),
        ];
        let matched = match_preview_toplevels(&windows, &toplevels);
        assert_eq!(matched[0], Some(1));
        assert_eq!(matched[1], Some(2));
        assert_eq!(matched[2], Some(0));
        assert_eq!(matched[3], Some(3));

        let mut closed = toplevels.clone();
        closed[3].closed = true;
        let matched = match_preview_toplevels(&windows, &closed);
        assert_eq!(matched[3], None);
    }

    #[test]
    fn decode_capture_swaps_bgra_downscales_and_handles_stride_and_zero_alpha() {
        // 4x2 BGRA with padding in stride: left pixels red (B=0,G=0,R=200,A=255).
        let width = 4;
        let height = 2;
        let stride = 20;
        let mut bytes = vec![0u8; (stride * height) as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                let off = y * stride as usize + x * 4;
                bytes[off] = 0;
                bytes[off + 1] = 0;
                bytes[off + 2] = 200;
                bytes[off + 3] = 255;
            }
        }
        let asset = decode_preview_capture(width, height, stride, &bytes).expect("decode");
        assert_eq!((asset.width, asset.height), (4, 2));
        assert_eq!(&asset.pixels[..4], &[200, 0, 0, 255]);

        // Larger than the thumbnail bound gets downscaled while preserving aspect.
        let big_w = 1920;
        let big_h = 1080;
        let big_stride = big_w * 4;
        let big = vec![255u8; (big_stride * big_h) as usize];
        let asset = decode_preview_capture(big_w, big_h, big_stride, &big).expect("decode big");
        assert_eq!((asset.width, asset.height), (480, 270));
        assert!(asset.pixels.chunks_exact(4).all(|p| p[3] == 255));

        // All-zero alpha readbacks become opaque instead of invisible previews.
        let mut zero = vec![10u8; (width * height * 4) as usize];
        for pixel in zero.chunks_exact_mut(4) {
            pixel[3] = 0;
        }
        let asset = decode_preview_capture(width, height, width * 4, &zero).expect("decode alpha");
        assert!(asset.pixels.chunks_exact(4).all(|p| p[3] == 255));

        assert!(decode_preview_capture(0, 1, 4, &[]).is_err());
        let full = vec![255u8; (width * height * 4) as usize];
        assert!(decode_preview_capture(4, 2, 8, &full).is_err());
        assert!(decode_preview_capture(4, 2, 16, &full[..16]).is_err());
    }
}
