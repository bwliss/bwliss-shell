// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared full-screen and pointer overlay surface helpers.

use super::*;

impl App {
    pub(super) fn create_full_overlay_surface(
        &mut self,
        namespace: &'static str,
    ) -> Result<FullOverlaySurface, String> {
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some(namespace),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let wgpu_surface = self
            .renderer
            .create_surface(display_handle, window_handle)
            .map_err(|err| err.to_string())?;
        let switched = self
            .renderer
            .ensure_adapter_for_surface(&wgpu_surface)
            .map_err(|err| err.to_string())?;
        if switched {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        Ok(FullOverlaySurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
        })
    }

    pub(super) fn create_pointer_overlay_surface(
        &mut self,
        namespace: &'static str,
    ) -> Result<FullOverlaySurface, String> {
        let wl_surface = self.compositor_state.create_surface(&self.qh);
        let layer = self._layer_shell.create_layer_surface(
            &self.qh,
            wl_surface,
            Layer::Overlay,
            Some(namespace),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let (display_handle, window_handle) = raw_handles(&self.conn, layer.wl_surface());
        let wgpu_surface = self
            .renderer
            .create_surface(display_handle, window_handle)
            .map_err(|err| err.to_string())?;
        let switched = self
            .renderer
            .ensure_adapter_for_surface(&wgpu_surface)
            .map_err(|err| err.to_string())?;
        if switched {
            self.rebind_bar_device();
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
        let target = self
            .renderer
            .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            .map_err(|err| err.to_string())?;
        Ok(FullOverlaySurface {
            layer,
            target: Some(target),
            logical_w,
            logical_h,
            scale: 1.0,
            configured: false,
        })
    }

    pub(super) fn destroy_full_overlay(mut surface: FullOverlaySurface) {
        drop(surface.target.take());
        drop(surface.layer);
    }

    pub(super) fn set_full_overlay_scale(
        surface: &mut FullOverlaySurface,
        renderer: &Renderer,
        scale: f64,
    ) -> bool {
        if (surface.scale - scale).abs() < f64::EPSILON {
            return false;
        }
        surface.scale = scale;
        let buffer_scale = scale.round().max(1.0) as i32;
        surface.layer.wl_surface().set_buffer_scale(buffer_scale);
        let (w, h) = (surface.logical_w, surface.logical_h);
        let device = renderer.device();
        if let Some(target) = surface.target.as_mut() {
            target.resize(device, w, h, scale);
        }
        true
    }

    pub(super) fn resize_full_overlay(
        surface: &mut FullOverlaySurface,
        renderer: &Renderer,
        new_size: (u32, u32),
    ) {
        let (new_w, new_h) = new_size;
        let logical_w = if new_w > 0 {
            new_w
        } else {
            surface.logical_w.max(1)
        };
        let logical_h = if new_h > 0 {
            new_h
        } else {
            surface.logical_h.max(1)
        };
        surface.logical_w = logical_w;
        surface.logical_h = logical_h;
        surface.configured = true;
        let scale = surface.scale;
        let device = renderer.device();
        if let Some(target) = surface.target.as_mut() {
            target.resize(device, logical_w, logical_h, scale);
        }
    }
}
