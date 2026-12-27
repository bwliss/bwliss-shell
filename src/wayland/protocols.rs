// SPDX-License-Identifier: MPL-2.0
//! Wayland protocol handler trait implementations for `App`.

use super::*;
use wayland_client::Dispatch;
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

impl App {

    fn apply_surface_scale(&mut self, surface: &wl_surface::WlSurface, scale: f64) {
        match surface_kind(self, surface) {
            SurfaceKind::Bar => self.set_bar_scale(scale),
            SurfaceKind::Settings => self.set_settings_scale(scale),
            SurfaceKind::Launcher => self.set_launcher_scale(scale),
            SurfaceKind::Emoji => self.set_emoji_scale(scale),
            SurfaceKind::Dock => self.set_dock_scale(scale),
            SurfaceKind::DockVisualiser => self.set_dock_visualiser_scale(scale),
            SurfaceKind::DockMenu => {
                if let Some(menu) = self.dock_menu.as_mut() {
                    if Self::set_full_overlay_scale(&mut menu.surface, &self.renderer, scale, &self.surface_viewports, &mut self.viewport_applied) {
                        self.dirty_dock_menu = true;
                    }
                }
            }
            SurfaceKind::DockPreview => self.set_dock_preview_scale(scale),
            SurfaceKind::Notifications => self.set_notifications_scale(scale),
            SurfaceKind::Tray => self.set_tray_scale(scale),
            SurfaceKind::MediaDialog => self.set_media_dialog_scale(scale),
            SurfaceKind::ClockDialog => self.set_clock_dialog_scale(scale),
            SurfaceKind::ControlCentre => self.set_control_centre_scale(scale),
            SurfaceKind::Session => {
                if let Some(menu) = self.session_menu.as_mut() {
                    if Self::set_full_overlay_scale(&mut menu.surface, &self.renderer, scale, &self.surface_viewports, &mut self.viewport_applied) {
                        self.dirty_session = true;
                    }
                }
            }
            SurfaceKind::Overview => {
                if let Some(overlay) = self.overview_overlay.as_mut() {
                    if Self::set_full_overlay_scale(&mut overlay.surface, &self.renderer, scale, &self.surface_viewports, &mut self.viewport_applied) {
                        self.dirty_overview = true;
                    }
                }
            }
            SurfaceKind::Switcher => {
                if let Some(overlay) = self.switcher_overlay.as_mut() {
                    if Self::set_full_overlay_scale(&mut overlay.surface, &self.renderer, scale, &self.surface_viewports, &mut self.viewport_applied) {
                        self.dirty_switcher = true;
                    }
                }
            }
            SurfaceKind::Lockscreen => {
                let mut apply = None;
                let mut dest = None;
                if let Some(screen) = self.lockscreen.as_mut() {
                    if let Some(info) = screen.surface.set_scale(&self.renderer, scale) {
                        apply = Some(info);
                    } else if let Some(wl) = screen.surface.wl_surface_clone() {
                        dest = Some((wl, screen.surface.logical_size()));
                    }
                }
                match apply {
                    Some((wl, (w, h), sc)) => {
                        apply_buffer_scale_maps(
                            &self.surface_viewports,
                            &mut self.viewport_applied,
                            &wl,
                            w,
                            h,
                            sc,
                        );
                        self.dirty_lockscreen = true;
                    }
                    None => {
                        if let Some((wl, (w, h))) = dest {
                            apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied, &wl, w, h);
                        }
                    }
                }
            }
            SurfaceKind::Osd => self.set_osd_scale(scale),
            SurfaceKind::Polkit => self.set_polkit_scale(scale),
            SurfaceKind::Anr => {
                if let Some(anr) = self.anr_surface.as_mut() {
                    let (w, h) = (anr.logical_w, anr.logical_h);
                    if (anr.scale - scale).abs() >= f64::EPSILON {
                        anr.scale = scale;
                        apply_buffer_scale_maps(&self.surface_viewports, &mut self.viewport_applied, anr.layer.wl_surface(), w, h, scale);
                        if let Some(target) = anr.target.as_mut() {
                            target.resize(self.renderer.device(), w, h, scale);
                        }
                        self.dirty_anr = true;
                    }
                }
            }
            SurfaceKind::ShotCard => {
                if let Some(card) = self.shot_card.as_mut() {
                    let (w, h) = (card.logical_w, card.logical_h);
                    let surface_id = card.layer.wl_surface().id();
                    let viewport_current =
                        !self.surface_viewports.contains_key(&surface_id)
                            || self.viewport_applied.get(&surface_id) == Some(&(w, h));
                    if (card.scale - scale).abs() >= f64::EPSILON || !viewport_current {
                        card.scale = scale;
                        apply_buffer_scale_maps(
                            &self.surface_viewports,
                            &mut self.viewport_applied,
                            card.layer.wl_surface(),
                            w,
                            h,
                            scale,
                        );
                        let device = self.renderer.device();
                        if let Some(target) = card.target.as_mut() {
                            target.resize(device, w, h, scale);
                        }
                        self.dirty_shot_card = true;
                    }
                }
            }
            SurfaceKind::Screenshot => self.set_screenshot_scale(scale),
            SurfaceKind::Pins => self.set_pins_scale(scale),
            SurfaceKind::Widgets | SurfaceKind::WidgetsSheets => self.set_widgets_scale(scale),
            SurfaceKind::LaunchBounce => self.set_launch_bounce_scale(scale),
            SurfaceKind::Other => {}
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {

        let scale = self
            .surface_frac
            .get(&surface.id())
            .copied()
            .unwrap_or_else(|| new_factor.max(1) as f64);
        self.apply_surface_scale(surface, scale);
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl SessionLockHandler for App {
    fn locked(&mut self, _conn: &Connection, qh: &QueueHandle<Self>, session_lock: SessionLock) {
        if self.lockscreen.is_none() || self.protocol_lock.is_none() {
            return;
        }
        if let Some(screen) = self.lockscreen.as_ref() {
            if let LockscreenSurface::Protocol(protocol) = &screen.surface {
                if protocol.lock_surface.is_some() {
                    return;
                }
            }
        }
        let Some(output) = self.output_state.outputs().next() else {
            atomical::log_prod!("Bwliss: lockscreen has no output to cover");
            return;
        };
        let wl_surface = self.compositor_state.create_surface(qh);
        self.track_fractional_surface(&wl_surface);
        let lock_surface = session_lock.create_lock_surface(wl_surface, &output, qh);
        let (display_handle, window_handle) = raw_handles(&self.conn, lock_surface.wl_surface());
        let wgpu_surface = match self.renderer.create_surface(display_handle, window_handle) {
            Ok(surface) => surface,
            Err(err) => {
                atomical::log_error!("Bwliss: could not create lockscreen surface: {err}");
                return;
            }
        };
        match self.renderer.ensure_adapter_for_surface(&wgpu_surface) {
            Ok(true) => self.rebind_bar_device(),
            Ok(false) => {}
            Err(err) => {
                atomical::log_error!("Bwliss: lockscreen adapter failed: {err}");
                return;
            }
        }
        let (logical_w, logical_h) = self.screen_logical_size().unwrap_or((960, 600));
        let target =
            match self
                .renderer
                .create_target(wgpu_surface, true, logical_w, logical_h, 1.0)
            {
                Ok(target) => target,
                Err(err) => {
                    atomical::log_error!("Bwliss: could not create lockscreen target: {err}");
                    return;
                }
            };
        if let Some(screen) = self.lockscreen.as_mut() {
            if let LockscreenSurface::Protocol(protocol) = &mut screen.surface {
                protocol.lock_surface = Some(lock_surface);
                protocol.target = Some(target);
                protocol.logical_w = logical_w;
                protocol.logical_h = logical_h;
                protocol.scale = 1.0;
                protocol.configured = false;
            }
        }
        self.dirty_lockscreen = true;
        atomical::log_prod!("Bwliss: lockscreen locked (ext-session-lock-v1)");
    }

    fn finished(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _session_lock: SessionLock,
    ) {
        if self.protocol_lock.take().is_some() {
            self.destroy_lockscreen();
            atomical::log_prod!("Bwliss: lockscreen finished by compositor");
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        let matches = self.lockscreen.as_ref().is_some_and(|screen| {
            matches!(
                &screen.surface,
                LockscreenSurface::Protocol(protocol)
                    if protocol.lock_surface.as_ref().is_some_and(|lock| lock.wl_surface() == surface.wl_surface())
            )
        });
        if !matches {
            return;
        }
        let mut applied = None;
        if let Some(screen) = self.lockscreen.as_mut() {
            let dims = screen.surface.resize(&self.renderer, configure.new_size);
            applied = screen.surface.wl_surface_clone().map(|wl| (wl, dims));
        }
        if let Some((wl, (w, h))) = applied {
            apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied, &wl, w, h);
        }
        self.dirty_lockscreen = true;
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        self.untrack_fractional_surface(layer.wl_surface());
        if self
            .dock_menu
            .as_ref()
            .is_some_and(|menu| menu.surface.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_dock_menu();
            atomical::log_prod!("Bwliss: dock menu closed by compositor");
            return;
        }
        if self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.surface.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_dock_preview_now();
            atomical::log_prod!("Bwliss: dock preview closed by compositor");
            return;
        }
        if self
            .session_menu
            .as_ref()
            .is_some_and(|menu| menu.surface.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_session_menu();
            atomical::log_prod!("Bwliss: session menu closed by compositor");
            return;
        }
        if self
            .overview_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.surface.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_overview();
            atomical::log_prod!("Bwliss: overview closed by compositor");
            return;
        }
        if self
            .switcher_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.surface.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_switcher();
            atomical::log_prod!("Bwliss: switcher closed by compositor");
            return;
        }
        if self
            .lockscreen
            .as_ref()
            .is_some_and(|screen| screen.surface.matches_layer(layer))
        {
            self.destroy_lockscreen();
            atomical::log_prod!("Bwliss: lockscreen surface closed by compositor");
            return;
        }
        if self
            .screenshot
            .as_ref()
            .is_some_and(|shot| shot.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_screenshot_surface();
            atomical::log_prod!("Bwliss: screenshot overlay closed by compositor");
            return;
        }
        if self
            .widget_popup_surface
            .as_ref()
            .is_some_and(|popups| popups.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut popups) = self.widget_popup_surface.take() {
                drop(popups.target.take());
                drop(popups.layer);
            }
            self.dirty_widgets = true;
            atomical::log_prod!("Bwliss: widget popup surface closed by compositor; continuing");
            return;
        }
        if self
            .widget_sheets_surface
            .as_ref()
            .is_some_and(|sheets| sheets.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut sheets) = self.widget_sheets_surface.take() {
                drop(sheets.target.take());
                drop(sheets.layer);
            }
            self.dirty_widgets = true;
            atomical::log_prod!("Bwliss: widget sheets surface closed by compositor; continuing");
            return;
        }
        if self
            .widget_selection_surface
            .as_ref()
            .is_some_and(|selection| selection.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut selection) = self.widget_selection_surface.take() {
                drop(selection.target.take());
                drop(selection.layer);
            }
            self.dirty_widgets = true;
            atomical::log_prod!("Bwliss: widget selection surface closed by compositor; continuing");
            return;
        }
        if self
            .widget_surface
            .as_ref()
            .is_some_and(|widgets| widgets.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut popups) = self.widget_popup_surface.take() {
                drop(popups.target.take());
                drop(popups.layer);
            }
            if let Some(mut sheets) = self.widget_sheets_surface.take() {
                drop(sheets.target.take());
                drop(sheets.layer);
            }
            if let Some(mut selection) = self.widget_selection_surface.take() {
                drop(selection.target.take());
                drop(selection.layer);
            }
            if let Some(mut widgets) = self.widget_surface.take() {
                drop(widgets.target.take());
                drop(widgets.layer);
            }
            self.widgets = None;
            self.dirty_widgets = false;
            self.widget_render_error = None;
            atomical::log_prod!(
                "Bwliss: widget layer surface closed by compositor; continuing without widgets"
            );
            return;
        }
        if self
            .notify_surface
            .as_ref()
            .is_some_and(|notify| notify.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut notify) = self.notify_surface.take() {
                drop(notify.target.take());
                drop(notify.layer);
            }
            self.notifications_open = false;
            self.dirty_notifications = false;
            atomical::log_prod!("Bwliss: notification overlay closed by compositor");
            return;
        }
        if self
            .media_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut dialog) = self.media_dialog.take() {
                drop(dialog.target.take());
                drop(dialog.layer);
            }
            self.dirty_media_dialog = false;
            self.media_dialog_error = None;
            atomical::log_prod!("Bwliss: media dialog closed by compositor");
            return;
        }
        if self
            .clock_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_clock_dialog();
            return;
        }
        if self
            .control_centre
            .as_ref()
            .is_some_and(|centre| centre.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut centre) = self.control_centre.take() {
                drop(centre.target.take());
                drop(centre.layer);
            }
            self.dirty_control_centre = false;
            self.control_centre_error = None;
            atomical::log_prod!("Bwliss: control centre closed by compositor");
            return;
        }
        if self
            .osd
            .as_ref()
            .is_some_and(|osd| osd.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut osd) = self.osd.take() {
                drop(osd.target.take());
                drop(osd.layer);
            }
            self.dirty_osd = false;
            self.osd_error = None;
            atomical::log_prod!("Bwliss: OSD surface closed by compositor");
            return;
        }
        if self
            .polkit_surface
            .as_ref()
            .is_some_and(|polkit| polkit.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_polkit_surface();
            atomical::log_prod!("Bwliss: polkit surface closed by compositor");
            return;
        }
        if self
            .anr_surface
            .as_ref()
            .is_some_and(|anr| anr.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_anr_surface();
            atomical::log_prod!("Bwliss: ANR prompt surface closed by compositor");
            return;
        }
        if self
            .pin_surface
            .as_ref()
            .is_some_and(|pins| pins.layer.wl_surface() == layer.wl_surface())
        {
            self.destroy_pin_surface();
            self.dirty_pins = false;
            atomical::log_prod!("Bwliss: pin overlay closed by compositor");
            return;
        }
        if self
            .tray_surface
            .as_ref()
            .is_some_and(|tray| tray.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut tray) = self.tray_surface.take() {
                drop(tray.target.take());
                drop(tray.layer);
            }
            self.tray_panel_open = false;
            self.tray_menu_item = None;
            self.tray_anchor = None;
            self.tray_ui_state = TrayUiState::default();
            self.dirty_tray = false;
            atomical::log_prod!("Bwliss: tray overlay closed by compositor");
            return;
        }
        if self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut launcher) = self.launcher.take() {
                drop(launcher.target.take());
                drop(launcher.layer);
            }
            self.motion.reset_launcher();
            self.launcher_focus = false;
            self.launcher_apps = None;
            self.dirty_launcher = false;
            atomical::log_prod!("Bwliss: launcher surface closed by compositor");
            return;
        }
        if self
            .emoji_surface
            .as_ref()
            .is_some_and(|emoji| emoji.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut emoji) = self.emoji_surface.take() {
                drop(emoji.target.take());
                drop(emoji.layer);
            }
            self.dirty_emoji = false;
            atomical::log_prod!("Bwliss: emoji surface closed by compositor");
            return;
        }
        if self
            .dock_surface
            .as_ref()
            .is_some_and(|dock| dock.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut dock) = self.dock_surface.take() {
                drop(dock.target.take());
                drop(dock.layer);
            }
            self.dirty_dock = false;
            atomical::log_prod!("Bwliss: dock layer surface closed by compositor; continuing without dock");
            return;
        }
        if self
            .dock_visualiser_surface
            .as_ref()
            .is_some_and(|strip| strip.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(mut strip) = self.dock_visualiser_surface.take() {
                strip.sampler.stop();
                drop(strip.target.take());
                drop(strip.layer);
            }
            self.dirty_dock_visualiser = false;
            atomical::log_prod!(
                "Bwliss: dock visualiser surface closed by compositor; continuing without it"
            );
            return;
        }
        atomical::log_prod!("Bwliss: bar layer surface was closed by the compositor");
        self.running = false;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if self
            .dock_menu
            .as_ref()
            .is_some_and(|menu| menu.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(menu) = self.dock_menu.as_mut() {
                Self::resize_full_overlay(&mut menu.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.dock_menu.as_ref().map(|menu| &menu.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_dock_menu = true;
            return;
        }
        if self
            .dock_preview
            .surface
            .as_ref()
            .is_some_and(|state| state.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(state) = self.dock_preview.surface.as_mut() {
                Self::resize_full_overlay(&mut state.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.dock_preview.surface.as_ref().map(|state| &state.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_dock_preview = true;
            return;
        }
        if self
            .session_menu
            .as_ref()
            .is_some_and(|menu| menu.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(menu) = self.session_menu.as_mut() {
                Self::resize_full_overlay(&mut menu.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.session_menu.as_ref().map(|menu| &menu.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_session = true;
            return;
        }
        if self
            .overview_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(overlay) = self.overview_overlay.as_mut() {
                Self::resize_full_overlay(&mut overlay.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.overview_overlay.as_ref().map(|overlay| &overlay.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_overview = true;
            return;
        }
        if self
            .switcher_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(overlay) = self.switcher_overlay.as_mut() {
                Self::resize_full_overlay(&mut overlay.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.switcher_overlay.as_ref().map(|overlay| &overlay.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_switcher = true;
            return;
        }
        if self
            .loading
            .as_ref()
            .is_some_and(|overlay| overlay.surface.layer.wl_surface() == layer.wl_surface())
        {
            if let Some(overlay) = self.loading.as_mut() {
                Self::resize_full_overlay(&mut overlay.surface, &self.renderer, configure.new_size);
            }
            if let Some(surface) = self.loading.as_ref().map(|overlay| &overlay.surface) {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied,
                    surface.layer.wl_surface(),
                    surface.logical_w,
                    surface.logical_h,
                );
            }
            self.dirty_loading = true;
            return;
        }
        if self
            .lockscreen
            .as_ref()
            .is_some_and(|screen| screen.surface.matches_layer(layer))
        {
            let mut applied = None;
            if let Some(screen) = self.lockscreen.as_mut() {
                let dims = screen.surface.resize(&self.renderer, configure.new_size);
                applied = screen.surface.wl_surface_clone().map(|wl| (wl, dims));
            }
            if let Some((wl, (w, h))) = applied {
                apply_viewport_dest_maps(&self.surface_viewports, &mut self.viewport_applied, &wl, w, h);
            }
            self.dirty_lockscreen = true;
            return;
        }
        if self
            .anr_surface
            .as_ref()
            .is_some_and(|anr| anr.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(anr) = self.anr_surface.as_mut() {
                let logical_w = if new_w > 0 { new_w } else { anr.logical_w.max(1) };
                let logical_h = if new_h > 0 { new_h } else { anr.logical_h.max(1) };
                anr.logical_w = logical_w;
                anr.logical_h = logical_h;
                anr.configured = true;
                let scale = anr.scale;
                if let Some(target) = anr.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                }
            }
            self.dirty_anr = true;
            return;
        }
        if self
            .polkit_surface
            .as_ref()
            .is_some_and(|polkit| polkit.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(polkit) = self.polkit_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    polkit.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    polkit.logical_h.max(1)
                };
                polkit.logical_w = logical_w;
                polkit.logical_h = logical_h;
                polkit.configured = true;
                let scale = polkit.scale;
                if let Some(target) = polkit.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        polkit.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
                polkit.ui = None;
            }
            self.dirty_polkit = true;
            return;
        }
        let is_launcher = self
            .launcher
            .as_ref()
            .is_some_and(|launcher| launcher.layer.wl_surface() == layer.wl_surface());
        if is_launcher {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            let mut first = false;
            if let Some(launcher) = self.launcher.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    launcher.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    launcher.logical_h.max(1)
                };
                launcher.logical_w = logical_w;
                launcher.logical_h = logical_h;
                first = !launcher.configured;
                launcher.configured = true;
                let scale = launcher.scale;
                if let Some(target) = launcher.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        launcher.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            if first {

                self.motion.start_open_launcher(&self.look);
                self.dirty_dock = true;
                self.dirty_dock = true;
            }
            self.dirty_launcher = true;
            return;
        }
        if self
            .emoji_surface
            .as_ref()
            .is_some_and(|emoji| emoji.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(emoji) = self.emoji_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    emoji.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    emoji.logical_h.max(1)
                };
                emoji.logical_w = logical_w;
                emoji.logical_h = logical_h;
                emoji.configured = true;
                let scale = emoji.scale;
                if let Some(target) = emoji.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        emoji.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_emoji = true;
            return;
        }
        if self
            .dock_surface
            .as_ref()
            .is_some_and(|dock| dock.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(dock) = self.dock_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    dock.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    dock.logical_h.max(1)
                };
                dock.logical_w = logical_w;
                dock.logical_h = logical_h;
                dock.configured = true;
                let scale = dock.scale;
                if let Some(target) = dock.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        dock.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_dock = true;
            return;
        }
        if self
            .dock_visualiser_surface
            .as_ref()
            .is_some_and(|strip| strip.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(strip) = self.dock_visualiser_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    strip.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    strip.logical_h.max(1)
                };
                strip.logical_w = logical_w;
                strip.logical_h = logical_h;
                strip.configured = true;
                let scale = strip.scale;
                if let Some(target) = strip.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        strip.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_dock_visualiser = true;
            return;
        }
        if self
            .media_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(dialog) = self.media_dialog.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    dialog.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    dialog.logical_h.max(1)
                };
                dialog.logical_w = logical_w;
                dialog.logical_h = logical_h;
                dialog.configured = true;
                let scale = dialog.scale;
                if let Some(target) = dialog.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        dialog.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_media_dialog = true;
            return;
        }
        if self
            .clock_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(dialog) = self.clock_dialog.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    dialog.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    dialog.logical_h.max(1)
                };
                dialog.logical_w = logical_w;
                dialog.logical_h = logical_h;
                dialog.configured = true;
                let scale = dialog.scale;
                if let Some(target) = dialog.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        dialog.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_clock_dialog = true;
            return;
        }
        if self
            .control_centre
            .as_ref()
            .is_some_and(|centre| centre.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(centre) = self.control_centre.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    centre.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    centre.logical_h.max(1)
                };
                centre.logical_w = logical_w;
                centre.logical_h = logical_h;
                centre.configured = true;
                let scale = centre.scale;
                if let Some(target) = centre.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        centre.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_control_centre = true;
            return;
        }
        if self
            .osd
            .as_ref()
            .is_some_and(|osd| osd.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(osd) = self.osd.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    osd.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    osd.logical_h.max(1)
                };
                osd.logical_w = logical_w;
                osd.logical_h = logical_h;
                let first_configure = !osd.configured;
                osd.configured = true;
                if first_configure {

                    osd.started = Instant::now();
                }
                let scale = osd.scale;
                if let Some(target) = osd.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        osd.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_osd = true;
            return;
        }
        if self
            .screenshot
            .as_ref()
            .is_some_and(|shot| shot.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(shot) = self.screenshot.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    shot.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    shot.logical_h.max(1)
                };
                let prev_w = shot.logical_w;
                let prev_h = shot.logical_h;
                shot.logical_w = logical_w;
                shot.logical_h = logical_h;
                shot.state.viewport_width = logical_w as f32;
                shot.state.viewport_height = logical_h as f32;
                if shot.state.preview
                    && shot.state.annotations.is_empty()
                    && (prev_w != logical_w || prev_h != logical_h)
                {
                    let vw = logical_w as f32;
                    let vh = logical_h as f32;
                    let avail_w = vw * 0.86;
                    let avail_h = vh * 0.82;
                    let aspect = shot.image.width.max(1) as f32 / shot.image.height.max(1) as f32;
                    let (w, h) = if avail_w / avail_h > aspect {
                        (avail_h * aspect, avail_h)
                    } else {
                        (avail_w, avail_w / aspect)
                    };
                    shot.state.selection = screenshot::Selection {
                        x: ((vw - w) * 0.5).round(),
                        y: ((vh - h) * 0.5).round(),
                        w: w.round(),
                        h: h.round(),
                    };
                }
                shot.configured = true;
                let scale = shot.scale;
                if let Some(target) = shot.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        shot.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_screenshot = true;
            return;
        }
        if self
            .shot_card
            .as_ref()
            .is_some_and(|card| card.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(card) = self.shot_card.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    card.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    card.logical_h.max(1)
                };
                card.logical_w = logical_w;
                card.logical_h = logical_h;
                card.configured = true;
                let scale = card.scale;
                if let Some(target) = card.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        card.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_shot_card = true;
            return;
        }
        if self
            .launch_bounce
            .as_ref()
            .is_some_and(|bounce| bounce.surface.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(bounce) = self.launch_bounce.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    bounce.surface.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    bounce.surface.logical_h.max(1)
                };
                bounce.surface.logical_w = logical_w;
                bounce.surface.logical_h = logical_h;
                bounce.surface.configured = true;
                let scale = bounce.surface.scale;
                if let Some(target) = bounce.surface.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        bounce.surface.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_launch_bounce = true;
            return;
        }
        if self
            .notify_surface
            .as_ref()
            .is_some_and(|notify| notify.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(notify) = self.notify_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    notify.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    notify.logical_h.max(1)
                };
                notify.logical_w = logical_w;
                notify.logical_h = logical_h;
                notify.configured = true;
                let scale = notify.scale;
                if let Some(target) = notify.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        notify.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
                notify.ui = None;
            }
            self.dirty_notifications = true;
            return;
        }
        if self
            .tray_surface
            .as_ref()
            .is_some_and(|tray| tray.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(tray) = self.tray_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    tray.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    tray.logical_h.max(1)
                };
                tray.logical_w = logical_w;
                tray.logical_h = logical_h;
                tray.configured = true;
                let scale = tray.scale;
                if let Some(target) = tray.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        tray.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
                tray.ui = None;
            }
            self.dirty_tray = true;
            return;
        }
        if self
            .pin_surface
            .as_ref()
            .is_some_and(|pins| pins.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(pins) = self.pin_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    pins.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    pins.logical_h.max(1)
                };
                pins.logical_w = logical_w;
                pins.logical_h = logical_h;
                pins.configured = true;
                let scale = pins.scale;
                if let Some(target) = pins.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        pins.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.dirty_pins = true;
            return;
        }
        if self
            .widget_popup_surface
            .as_ref()
            .is_some_and(|popups| popups.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(popups) = self.widget_popup_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    popups.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    popups.logical_h.max(1)
                };
                popups.logical_w = logical_w;
                popups.logical_h = logical_h;
                popups.configured = true;
                let scale = popups.scale;
                if let Some(target) = popups.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        popups.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.mark_widgets_dirty();
            return;
        }
        if self
            .widget_selection_surface
            .as_ref()
            .is_some_and(|selection| selection.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(selection) = self.widget_selection_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    selection.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    selection.logical_h.max(1)
                };
                selection.logical_w = logical_w;
                selection.logical_h = logical_h;
                selection.configured = true;
                let scale = selection.scale;
                if let Some(target) = selection.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        selection.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.mark_widgets_dirty();
            return;
        }
        if self
            .widget_sheets_surface
            .as_ref()
            .is_some_and(|sheets| sheets.layer.wl_surface() == layer.wl_surface())
        {
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(sheets) = self.widget_sheets_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    sheets.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    sheets.logical_h.max(1)
                };
                sheets.logical_w = logical_w;
                sheets.logical_h = logical_h;
                sheets.configured = true;
                let scale = sheets.scale;
                if let Some(target) = sheets.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        sheets.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.mark_widgets_dirty();
            return;
        }
        if self
            .widget_surface
            .as_ref()
            .is_some_and(|widgets| widgets.layer.wl_surface() == layer.wl_surface())
        {
            if self
                .widget_surface
                .as_ref()
                .is_some_and(|widgets| widgets.focus_nudge)
            {
                if let Some(widgets) = self.widget_surface.as_mut() {
                    widgets.focus_nudge = false;
                    widgets.layer.set_margin(0, 0, 0, 0);
                    widgets.layer.commit();
                }
                self.mark_widgets_dirty();
                return;
            }
            let (new_w, new_h) = configure.new_size;
            let device = self.renderer.device();
            if let Some(widgets) = self.widget_surface.as_mut() {
                let logical_w = if new_w > 0 {
                    new_w
                } else {
                    widgets.logical_w.max(1)
                };
                let logical_h = if new_h > 0 {
                    new_h
                } else {
                    widgets.logical_h.max(1)
                };
                widgets.logical_w = logical_w;
                widgets.logical_h = logical_h;
                widgets.configured = true;
                let scale = widgets.scale;
                if let Some(target) = widgets.target.as_mut() {
                    target.resize(device, logical_w, logical_h, scale);
                    apply_buffer_scale_maps(
                        &self.surface_viewports,
                        &mut self.viewport_applied,
                        widgets.layer.wl_surface(),
                        logical_w,
                        logical_h,
                        scale,
                    );
                }
            }
            self.mark_widgets_dirty();
            return;
        }
        if layer.wl_surface() != self.bar.layer.wl_surface() {
            return;
        }
        let (new_w, new_h) = configure.new_size;
        let logical_w = if new_w > 0 {
            new_w
        } else {
            self.bar.logical_w.max(1)
        };
        let logical_h = if new_h > 0 {
            new_h
        } else {
            self.bar.logical_h.max(1)
        };
        self.bar.logical_w = logical_w;
        self.bar.logical_h = logical_h;
        self.bar.configured = true;
        let scale = self.bar.scale;
        let device = self.renderer.device();
        if let Some(target) = self.bar.target.as_mut() {
            target.resize(device, logical_w, logical_h, scale);
            apply_buffer_scale_maps(
                &self.surface_viewports,
                &mut self.viewport_applied,
                self.bar.layer.wl_surface(),
                logical_w,
                logical_h,
                scale,
            );
        }
        self.dirty_bar = true;
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, window: &Window) {
        let is_settings = self
            .settings
            .as_ref()
            .is_some_and(|settings| window.wl_surface() == settings.window.wl_surface());
        if is_settings {
            self.close_settings();
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        let (default_w, default_h) = self.initial_settings_size();
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        if window.wl_surface() != settings.window.wl_surface() {
            return;
        }
        let first = !settings.configured;
        let (w_opt, h_opt) = configure.new_size;
        let width = w_opt
            .map(|v| v.get())
            .unwrap_or(if first { default_w } else { settings.logical_w })
            .max(1);
        let height = h_opt
            .map(|v| v.get())
            .unwrap_or(if first { default_h } else { settings.logical_h })
            .max(1);
        settings.logical_w = width;
        settings.logical_h = height;
        settings.configured = true;
        let scale = settings.scale;
        let wl = settings.window.wl_surface().clone();
        let device = self.renderer.device();
        if let Some(target) = settings.target.as_mut() {
            target.resize(device, width, height, scale);
        }
        apply_buffer_scale_maps(
            &self.surface_viewports,
            &mut self.viewport_applied,
            &wl,
            width,
            height,
            scale,
        );
        self.dirty_settings = true;
        if first {
            self.motion.start_settings_enter(1.0);
            atomical::log_diag!("Bwliss: Configure System configured {width}x{height} (scale {scale})");
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _conn: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        if self.data_device.is_none() {
            self.data_device = Some(self.data_device_manager.get_data_device(qh, &seat));
        }
        self.seat = Some(seat);
        self.sync_idle_notifications();
    }

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if self.data_device.is_none() {
            self.data_device = Some(self.data_device_manager.get_data_device(qh, &seat));
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            if let Ok(keyboard) = self.seat_state.get_keyboard(qh, &seat, None) {
                self.keyboard = Some(keyboard);
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            if let Ok(pointer) = self.seat_state.get_pointer(qh, &seat) {
                self.pointer = Some(pointer);
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }

    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        if self.seat.as_ref() == Some(&seat) {
            self.seat = None;
            self.data_device = None;
        }
    }
}

impl ActivationHandler for App {
    type RequestUdata = ();

    fn new_token(&mut self, token: String, data: &RequestData<()>) {
        let Some(activation) = self.activation.as_ref() else {
            return;
        };
        let Some(requested) = data.surface.as_ref() else {
            return;
        };
        if let Some(settings) = self.settings.as_ref() {
            if settings.visible && settings.window.wl_surface() == requested {
                activation.activate::<App>(settings.window.wl_surface(), token);
                return;
            }
        }
        if let Some(launcher) = self.launcher.as_ref() {
            if launcher.configured && launcher.layer.wl_surface() == requested {
                activation.activate::<App>(launcher.layer.wl_surface(), token);
            }
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        if let Some(widgets) = self.widget_surface.as_mut() {
            widgets.keyboard_focused = surface == widgets.layer.wl_surface();
        }
        let focused = self
            .settings
            .as_ref()
            .is_some_and(|settings| settings.visible && surface == settings.window.wl_surface());
        if focused && !self.settings_focus {
            self.settings_focus = true;
            self.dirty_settings = true;
            atomical::log_diag!("Bwliss: Configure System has keyboard focus");
        }
        let launcher_focused = self.launcher_is_visible()
            && self
                .launcher
                .as_ref()
                .is_some_and(|launcher| surface == launcher.layer.wl_surface());
        if launcher_focused && !self.launcher_focus {
            self.launcher_focus = true;
            self.dirty_launcher = true;
            atomical::log_prod!("Bwliss: launcher has keyboard focus");
        }
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {

        if let Some(widgets) = self.widget_surface.as_mut() {
            if _surface == widgets.layer.wl_surface() {
                widgets.keyboard_focused = false;
            }
        }
        let leaving_settings = self
            .settings
            .as_ref()
            .is_some_and(|settings| _surface == settings.window.wl_surface());
        if self.settings_focus && leaving_settings {
            self.settings_focus = false;
            if self.settings_is_visible() {
                self.dirty_settings = true;
            }
        }
        let leaving_launcher = self
            .launcher
            .as_ref()
            .is_some_and(|launcher| _surface == launcher.layer.wl_surface());
        if self.launcher_focus && leaving_launcher {
            self.launcher_focus = false;
            if self.launcher.is_some() {
                self.dirty_launcher = true;
            }
        }

        let (leaving_notifications, closing, reply_open) = match self.notify_surface.as_ref() {
            Some(surface) => (
                _surface == surface.layer.wl_surface(),
                surface.closing_at.is_some(),
                surface.state.reply_open.is_some(),
            ),
            None => (false, false, false),
        };
        let screenshot_active = self.screenshot.is_some() || self.screenshot_freeze.is_some();
        if leaving_notifications
            && super::notifications::should_close_notifications_on_focus_loss(
                screenshot_active,
                closing,
            )
        {
            if self.notifications_open {
                self.close_notifications_center();
            } else if reply_open {
                if let Some(surface) = self.notify_surface.as_mut() {
                    surface.state.reply_open = None;
                    surface.state.reply_text.clear();
                }
                self.sync_notify_keyboard_interactivity();
                self.invalidate_notify_ui();
            }
        }
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.note_idle_activity();
        if self.lockscreen.is_some() {
            self.lockscreen_key(&event);
            return;
        }
        if let Some(overlay) = self.loading.as_ref() {
            if overlay.onboarding.is_some() {
                self.onboarding_key(&event);
            }
            return;
        }
        if self
            .session_menu
            .as_ref()
            .is_some_and(|menu| menu.state.open)
        {
            self.session_key(&event);
            return;
        }
        if self
            .overview_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.open)
        {
            self.overview_key(&event);
            return;
        }
        if self
            .switcher_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.state.open)
        {
            self.switcher_key(&event);
            return;
        }
        if self.anr_state.open {
            self.anr_key(&event);
            return;
        }
        if self.polkit_snapshot.open && !self.polkit_snapshot.granted {
            self.polkit_key(&event);
            return;
        }
        if self.screenshot.is_some() {
            self.screenshot_key(&event);
            return;
        }
        if self.notify_surface.as_ref().is_some_and(|surface| {
            surface.closing_at.is_none()
                && (self.notifications_open || surface.state.reply_open.is_some())
        }) {
            self.notifications_key(&event);
            return;
        }
        if self.media_dialog.is_some() {
            self.media_dialog_key(&event);
            return;
        }
        if self
            .clock_dialog
            .as_ref()
            .is_some_and(|d| d.closing_at.is_none())
        {
            self.clock_dialog_key(&event);
            return;
        }
        if self.control_centre.is_some() {
            self.control_centre_key(&event);
            return;
        }
        if self.launcher_is_visible() {
            self.launcher_key(&event);
            return;
        }
        if self.emoji_is_visible() {
            self.emoji_key(&event);
            return;
        }
        if (self.surface_sheet_open()
            || self.widgets.as_ref().is_some_and(|widgets| {
                let input = &widgets.adapter.input;
                input.text_editing()
                    || input.menu.is_some()
                    || input.desktop_menu.open
                    || input.panel_up()
                    || input.edit_active()
                    || !input.edit_state().selection.is_empty()
                    || self
                        .widget_surface
                        .as_ref()
                        .is_some_and(|s| s.keyboard_focused)
            }))
            && self.widget_key(&event)
        {
            return;
        }
        if event.keysym == Keysym::Escape
            && self
                .widgets
                .as_ref()
                .is_some_and(|widgets| widgets.adapter.edit_active())
        {
            self.finish_widget_edit();
            return;
        }
        if !self.settings_is_visible() {
            return;
        }
        if self.settings_modal_key(&event) {
            return;
        }
        if self.settings_colour_key(&event) {
            return;
        }
        if self.font_dropdown_open_key().is_some() {
            self.font_dropdown_key(&event);
            return;
        }
        if self.settings_keybinds_key(&event) {
            return;
        }
        let editing_search = self.page == SettingsPage::Search
            || self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.search_focus);
        if editing_search && self.settings_search_key(&event) {
            return;
        }
        if self.settings_control_key(&event) {
            return;
        }
        match event.keysym {
            Keysym::Escape
                if self
                    .settings
                    .as_ref()
                    .is_some_and(|settings| settings.font_focus_key.is_some()) =>
            {
                if let Some(settings) = self.settings.as_mut() {
                    settings.font_focus_key = None;
                }
                self.dirty_settings = true;
            }
            Keysym::Escape => self.close_settings(),
            Keysym::Left if self.page == SettingsPage::General => self.cycle_logo_color(-1),
            Keysym::Right if self.page == SettingsPage::General => self.cycle_logo_color(1),
            Keysym::Return | Keysym::KP_Enter | Keysym::space | Keysym::Down | Keysym::Up
                if self.page == SettingsPage::Environment
                    && self
                        .settings
                        .as_ref()
                        .is_some_and(|settings| settings.font_focus_key.is_some()) =>
            {
                let key = self
                    .settings
                    .as_ref()
                    .and_then(|settings| settings.font_focus_key)
                    .unwrap_or("fontFamily");
                self.open_font_dropdown(key);
            }
            Keysym::Up => self.step_page(-1),
            Keysym::Down => self.step_page(1),
            Keysym::Tab => {
                self.settings_tab(if self.shift_pressed { -1 } else { 1 });
            }
            Keysym::ISO_Left_Tab => self.settings_tab(-1),
            Keysym::Return | Keysym::space if self.page == SettingsPage::General => {
                self.cycle_wallpaper(1);
            }
            _ => {}
        }
    }

    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.note_idle_activity();
        if self.screenshot.is_some() {
            return;
        }
        if self.media_dialog.is_some() || self.control_centre.is_some() {
            return;
        }
        if self.launcher_is_visible() && !matches!(event.keysym, Keysym::Return | Keysym::Escape) {
            self.launcher_key(&event);
            return;
        }
        if self.emoji_is_visible() && !matches!(event.keysym, Keysym::Return | Keysym::Escape) {
            self.emoji_key(&event);
            return;
        }
        if self.widgets.as_ref().is_some_and(|widgets| {
            let input = &widgets.adapter.input;
            input.text_editing() || (input.panel_up() && input.panel.search_focus)
        }) {
            self.widget_key(&event);
            return;
        }
        if self.font_dropdown_open_key().is_some() {
            self.font_dropdown_key(&event);
            return;
        }
        if self.settings_colour_key(&event) {
            return;
        }
        if self.settings_is_visible()
            && (self.page == SettingsPage::Search
                || self
                    .settings
                    .as_ref()
                    .is_some_and(|settings| settings.search_focus))
        {
            self.settings_search_key(&event);
        }
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.note_idle_activity();
        if event.keysym == Keysym::space {
            self.space_pressed = false;
        }
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _raw_modifiers: RawModifiers,
        _layout: u32,
    ) {
        self.shift_pressed = modifiers.shift;
        self.ctrl_pressed = modifiers.ctrl;
        self.alt_pressed = modifiers.alt;
        self.super_pressed = modifiers.logo;
    }
}

impl Dispatch<
    wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    (),
> for App {
    fn event(
        _state: &mut Self,
        _proxy: &wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        _event: wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<
    wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    (),
> for App {
    fn event(
        _state: &mut Self,
        _proxy: &wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        _event: wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
        for event in events {
            self.note_idle_activity();
            if let PointerEventKind::Enter { serial } = event.kind {
                self.last_pointer_serial = serial;
                self.current_cursor_shape = None;
            } else if let PointerEventKind::Press { serial, .. }
            | PointerEventKind::Release { serial, .. } = event.kind
            {
                self.last_pointer_serial = serial;
            }
            if self
                .settings_popup
                .as_ref()
                .is_some_and(|popup| popup.popup.wl_surface() == &event.surface)
            {
                self.settings_popup_pointer(&event.kind, event.position);
                let shape = match self.settings.as_ref().and_then(|s| s.hover.as_ref()) {
                    Some(SettingsHit::PrefFontSearch(_)) => Shape::Text,
                    Some(_) => Shape::Pointer,
                    None => Shape::Default,
                };
                self.set_cursor_shape(pointer, qh, shape);
                continue;
            }
            let surface_kind = surface_kind(self, &event.surface);
            self.note_pointer_position(surface_kind, &event.kind, event.position);
            match surface_kind {
                SurfaceKind::Bar => self.bar_pointer(&event.kind, event.position),
                SurfaceKind::Settings => self.settings_pointer(&event.kind, event.position),
                SurfaceKind::Launcher => self.launcher_pointer(&event.kind, event.position),
                SurfaceKind::Emoji => self.emoji_pointer(&event.kind, event.position),
                SurfaceKind::Dock => self.dock_pointer(&event.kind, event.position),

                SurfaceKind::DockVisualiser => {}
                SurfaceKind::DockMenu => self.dock_menu_pointer(&event.kind, event.position),
                SurfaceKind::DockPreview => self.dock_preview_pointer(&event.kind, event.position),
                SurfaceKind::Notifications => {
                    self.notifications_pointer(&event.kind, event.position)
                }
                SurfaceKind::Tray => self.tray_pointer(&event.kind, event.position),
                SurfaceKind::MediaDialog => self.media_dialog_pointer(&event.kind, event.position),
                SurfaceKind::ClockDialog => self.clock_dialog_pointer(&event.kind, event.position),
                SurfaceKind::ControlCentre => {
                    self.control_centre_pointer(&event.kind, event.position)
                }
                SurfaceKind::Session => self.session_pointer(&event.kind, event.position),
                SurfaceKind::Overview => self.overview_pointer(&event.kind, event.position),
                SurfaceKind::Switcher => self.switcher_pointer(&event.kind, event.position),
                SurfaceKind::Lockscreen => self.lockscreen_pointer(&event.kind, event.position),
                SurfaceKind::Osd => self.osd_pointer(&event.kind, event.position),
                SurfaceKind::Polkit => self.polkit_pointer(&event.kind, event.position),
                SurfaceKind::Anr => self.anr_pointer(&event.kind, event.position),
                SurfaceKind::Screenshot => self.screenshot_pointer(&event.kind, event.position),
                SurfaceKind::ShotCard => self.shot_card_pointer(&event.kind, event.position),
                SurfaceKind::Pins => self.pin_pointer(&event.kind, event.position),
                SurfaceKind::Widgets | SurfaceKind::WidgetsSheets => {
                    self.widget_pointer(&event.kind, event.position)
                }

                SurfaceKind::LaunchBounce => {}
                SurfaceKind::Other => {
                    if self
                        .loading
                        .as_ref()
                        .is_some_and(|o| o.onboarding.is_some() && o.surface.layer.wl_surface() == &event.surface)
                    {
                        self.onboarding_pointer(&event.kind, event.position);
                    }
                }
            }
            if matches!(event.kind, PointerEventKind::Leave { .. }) {
                if matches!(surface_kind, SurfaceKind::Other)
                    && self
                        .loading
                        .as_ref()
                        .is_some_and(|o| o.onboarding.is_some() && o.surface.layer.wl_surface() == &event.surface)
                {
                    if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                        ob.on_pointer_leave();
                    }
                }
                self.current_cursor_shape = None;
                continue;
            }
            let shape = if matches!(surface_kind, SurfaceKind::Other)
                && self
                    .loading
                    .as_ref()
                    .is_some_and(|o| o.onboarding.is_some() && o.surface.layer.wl_surface() == &event.surface)
            {
                self.desired_onboarding_cursor_shape()
            } else {
                self.desired_cursor_shape(surface_kind)
            };
            self.set_cursor_shape(pointer, qh, shape);
        }
    }
}

impl App {
    pub(super) fn desired_onboarding_cursor_shape(
        &self,
    ) -> wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape {
        use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
        let Some(ob) = self.loading.as_ref().and_then(|o| o.onboarding.as_ref()) else {
            return Shape::Default;
        };
        if ob.fixing.is_some() || ob.matugen_generating {
            Shape::Progress
        } else if ob.active_slider.is_some()
            || matches!(ob.hover, Some(crate::onboarding::OnboardingHit::Slider(..)))
        {
            Shape::EwResize
        } else if ob.hover.is_some() {
            Shape::Pointer
        } else {
            Shape::Default
        }
    }

    pub(super) fn sync_onboarding_cursor_shape(&mut self) {
        if !self.loading.as_ref().is_some_and(|o| o.onboarding.is_some()) {
            return;
        }
        let Some(pointer) = self.pointer.clone() else {
            return;
        };
        let qh = self.qh.clone();
        let shape = self.desired_onboarding_cursor_shape();
        self.set_cursor_shape(&pointer, &qh, shape);
    }

    pub(super) fn sync_settings_cursor_shape(&mut self) {
        if !self.settings_is_visible() {
            return;
        }
        let Some(pointer) = self.pointer.clone() else {
            return;
        };
        let qh = self.qh.clone();
        let shape = self.desired_cursor_shape(SurfaceKind::Settings);
        self.set_cursor_shape(&pointer, &qh, shape);
    }

    fn set_cursor_shape(
        &mut self,
        pointer: &wl_pointer::WlPointer,
        qh: &QueueHandle<Self>,
        shape: wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape,
    ) {
        if self.current_cursor_shape == Some(shape) || self.last_pointer_serial == 0 {
            return;
        }
        if self.cursor_shape_device.is_none() {
            if let Some(mgr) = self.cursor_shape_manager.as_ref() {
                self.cursor_shape_device = Some(mgr.get_pointer(pointer, qh, ()));
            }
        }
        if let Some(dev) = self.cursor_shape_device.as_ref() {
            dev.set_shape(self.last_pointer_serial, shape);
            self.current_cursor_shape = Some(shape);
        }
    }

    fn desired_cursor_shape(
        &self,
        surface_kind: SurfaceKind,
    ) -> wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape {
        use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
        match surface_kind {
            SurfaceKind::Bar => {
                if self.bar.hover.is_some_and(|hit| hit != BarHit::Window) {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Dock => {
                if let Some(dock) = self.dock_surface.as_ref() {
                    if dock.drag_pin.as_ref().is_some_and(|d| d.active) {
                        Shape::Grabbing
                    } else if dock.pointer.hover.is_some() {
                        Shape::Pointer
                    } else {
                        Shape::Default
                    }
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::DockMenu => {
                if self.dock_menu.as_ref().is_some_and(|m| m.hover.is_some()) {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::DockPreview => {
                if self.dock_preview.surface.as_ref().is_some_and(|state| {
                    state.pointer.hover.is_some() || state.pointer.close_hover.is_some()
                }) {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Settings => {
                if self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.health_loading || s.health_fixing.is_some())
                {
                    return Shape::Progress;
                }
                match self.settings.as_ref().and_then(|s| s.hover.as_ref()) {
                Some(SettingsHit::SearchFocus | SettingsHit::PrefFontSearch(_)) => Shape::Text,
                Some(SettingsHit::KeybindsFilterInput) => {
                    if self
                        .settings
                        .as_ref()
                        .is_some_and(|s| s.keybinds.open && s.keybinds.fold_t > 0.35)
                    {
                        Shape::Text
                    } else {
                        Shape::Default
                    }
                }
                Some(
                    SettingsHit::KeybindsDraftCommandInput
                    | SettingsHit::KeybindsDraftLabelInput,
                ) => {
                    if self.settings.as_ref().is_some_and(|s| {
                        s.keybinds.open
                            && s.keybinds.composer_t > 0.35
                            && s.keybinds.draft.as_ref().is_some_and(|d| {
                                d.category == bwliss_shell::keybinds::KeybindCategory::Command
                            })
                    }) {
                        Shape::Text
                    } else {
                        Shape::Default
                    }
                }
                Some(_) => Shape::Pointer,
                None => Shape::Default,
                }
            }
            SurfaceKind::ControlCentre => {
                let Some(cc) = self.control_centre.as_ref() else {
                    return Shape::Default;
                };
                if let Some(drag) = cc.state.studio_drag.as_ref() {
                    return if drag.resizing {
                        Shape::SeResize
                    } else {
                        Shape::Grabbing
                    };
                }
                match cc.state.hover_target.as_ref() {
                    Some(ControlCentreTarget::WifiPasswordField) => Shape::Text,
                    Some(ControlCentreTarget::Studio(
                        crate::control_centre::StudioAction::SelectBlock(_),
                    )) => Shape::Grab,
                    Some(target) if target.is_control() => Shape::Pointer,
                    _ => Shape::Default,
                }
            }
            SurfaceKind::Launcher => {
                if self.launcher.as_ref().is_some_and(|l| l.hover.is_some()) {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Anr => {
                if let Some((px, py)) = self.last_pointer {
                    match self.anr_state.hit_test(px as f32, py as f32) {
                        crate::anr_ui::AnrHit::Wait | crate::anr_ui::AnrHit::ForceQuit => {
                            Shape::Pointer
                        }
                        _ => Shape::Default,
                    }
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Polkit => {
                match self
                    .polkit_surface
                    .as_ref()
                    .and_then(|p| p.ui.as_ref())
                    .and_then(|ui| {
                        self.last_pointer
                            .and_then(|(px, py)| ui.hit(px, py))
                    }) {
                    Some(PolkitUiHit::Submit | PolkitUiHit::Cancel | PolkitUiHit::ToggleSecret | PolkitUiHit::PickIdentity(_) | PolkitUiHit::ToggleDetails) => Shape::Pointer,
                    Some(PolkitUiHit::Noop) => Shape::Text,
                    _ => Shape::Default,
                }
            }
            SurfaceKind::Lockscreen => {
                match self.lockscreen.as_ref().and_then(|ls| ls.state.hover) {
                    Some(LockscreenTarget::Field) => Shape::Text,
                    Some(LockscreenTarget::Backdrop | LockscreenTarget::Card) | None => {
                        Shape::Default
                    }
                    Some(_) => Shape::Pointer,
                }
            }
            SurfaceKind::Session => {
                if self
                    .session_menu
                    .as_ref()
                    .is_some_and(|m| m.state.hover.is_some())
                {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::MediaDialog => {
                if let Some(d) = self.media_dialog.as_ref() {
                    let ow_hover = d.cover_open_with.as_ref().is_some_and(|ow| {
                        ow.ui.hover.is_some()
                            || ow.ui.hover_confirm
                            || ow.ui.hover_cancel
                            || ow.ui.hover_always
                    });
                    if ow_hover
                        || d.hover.is_some()
                        || d.hover_extra.is_some()
                        || d.lyrics_sb_hover
                    {
                        Shape::Pointer
                    } else {
                        Shape::Default
                    }
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::ClockDialog => match self.clock_state.hover.as_ref() {
                None | Some(ClockHit::Outside | ClockHit::Panel) => Shape::Default,
                Some(_) => Shape::Pointer,
            },
            SurfaceKind::Notifications => {
                if let Some(surface) = self.notify_surface.as_ref() {
                    match surface.state.hover.as_ref() {
                        Some(NotifyHit::ReplyInput(_)) => Shape::Text,
                        Some(NotifyHit::Noop) | None => {
                            if surface.sb_hover {
                                Shape::Pointer
                            } else {
                                Shape::Default
                            }
                        }
                        Some(_) => Shape::Pointer,
                    }
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Tray => match self.tray_ui_state.hover.as_ref() {
                None | Some(TrayHit::Close | TrayHit::Panel) => Shape::Default,
                Some(_) => Shape::Pointer,
            },
            SurfaceKind::Emoji => {
                use crate::render::paint::EmojiHit;
                let hit = self.emoji_surface.as_ref().and_then(|s| s.hover_hit);
                match hit {
                    None | Some(EmojiHit::Outside | EmojiHit::Panel) => {
                        if self.emoji_state.hover.is_some() {
                            Shape::Pointer
                        } else {
                            Shape::Default
                        }
                    }
                    Some(_) => Shape::Pointer,
                }
            }
            SurfaceKind::Overview => {
                if let Some(overlay) = self.overview_overlay.as_ref() {
                    if overlay.state.is_dragging() {
                        Shape::Grabbing
                    } else if overlay.state.hovered_tile.is_some()
                        || overlay.state.hovered_window.is_some()
                    {
                        Shape::Pointer
                    } else {
                        Shape::Default
                    }
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Switcher => Shape::Default,
            SurfaceKind::ShotCard => {
                if self.shot_card.as_ref().is_some_and(|c| c.hover.is_some()) {
                    Shape::Pointer
                } else {
                    Shape::Default
                }
            }
            SurfaceKind::Osd => {
                if let Some(osd) = self.osd.as_ref() {
                    if osd.drag.is_some() {
                        Shape::Grabbing
                    } else if osd.hover && osd.model.kind.is_settable() {
                        Shape::Pointer
                    } else {
                        Shape::Default
                    }
                } else {
                    Shape::Default
                }
            }
            _ => Shape::Default,
        }
    }
}

impl PopupHandler for App {
    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        if let Some(surface) = self.settings_popup.as_mut() {
            if &surface.popup != popup {
                return;
            }

            if config.width > 0 && config.height > 0 {
                surface.logical_w = config.width as u32;
                surface.logical_h = config.height as u32;
            }
            surface.configured = true;
            surface.dirty = true;
            self.dirty_settings = true;
        }
    }

    fn done(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, popup: &Popup) {
        if let Some(surface) = self.settings_popup.as_mut() {
            if &surface.popup == popup {
                surface.done = true;
                self.dirty_settings = true;
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl App {

    pub(super) fn track_fractional_surface(&mut self, surface: &wl_surface::WlSurface) {
        if let Some(manager) = &self.fractional_mgr {
            let _ = manager.get_fractional_scale(surface, &self.qh, surface.clone());
        }
        if let Some(viewporter) = &self.viewporter {
            let viewport = viewporter.get_viewport(surface, &self.qh, ());
            self.surface_viewports.insert(surface.id(), viewport);
        }
    }

    pub(super) fn untrack_fractional_surface(&mut self, surface: &wl_surface::WlSurface) {
        self.surface_viewports.remove(&surface.id());
        self.surface_frac.remove(&surface.id());
        self.viewport_applied.remove(&surface.id());
    }

}

pub(super) fn apply_viewport_dest_maps(
    viewports: &std::collections::HashMap<wayland_client::backend::ObjectId, WpViewport>,
    applied: &mut std::collections::HashMap<wayland_client::backend::ObjectId, (u32, u32)>,
    surface: &wl_surface::WlSurface,
    w: u32,
    h: u32,
) {
    if w == 0 || h == 0 || applied.get(&surface.id()) == Some(&(w, h)) {
        return;
    }
    if let Some(viewport) = viewports.get(&surface.id()) {
        viewport.set_destination(w as i32, h as i32);
        applied.insert(surface.id(), (w, h));
    }
}

pub(super) fn viewport_current_maps(
    viewports: &std::collections::HashMap<wayland_client::backend::ObjectId, WpViewport>,
    applied: &std::collections::HashMap<wayland_client::backend::ObjectId, (u32, u32)>,
    surface: &wl_surface::WlSurface,
    w: u32,
    h: u32,
) -> bool {
    if !viewports.contains_key(&surface.id()) {
        return true;
    }
    applied.get(&surface.id()) == Some(&(w, h))
}

pub(super) fn apply_buffer_scale_maps(
    viewports: &std::collections::HashMap<wayland_client::backend::ObjectId, WpViewport>,
    applied: &mut std::collections::HashMap<wayland_client::backend::ObjectId, (u32, u32)>,
    surface: &wl_surface::WlSurface,
    w: u32,
    h: u32,
    scale: f64,
) {
    if w > 0 && h > 0 {
        if let Some(viewport) = viewports.get(&surface.id()) {
            surface.set_buffer_scale(1);
            viewport.set_destination(w as i32, h as i32);
            applied.insert(surface.id(), (w, h));
            return;
        }
    }
    surface.set_buffer_scale(scale.round().max(1.0) as i32);
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, wl_surface::WlSurface> for App {
    fn event(
        app: &mut Self,
        _object: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &wl_surface::WlSurface,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let fractional = f64::from(scale) / 120.0;
            if fractional.is_finite() && fractional > 0.0 {
                app.surface_frac.insert(surface.id(), fractional);
                app.apply_surface_scale(surface, fractional);
            }
        }
    }
}

wayland_client::delegate_noop!(
    App: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1
);
wayland_client::delegate_noop!(App: ignore wp_viewporter::WpViewporter);
wayland_client::delegate_noop!(App: ignore wp_viewport::WpViewport);
wayland_client::delegate_noop!(App: ignore ExtIdleNotifierV1);

impl wayland_client::Dispatch<ExtIdleNotificationV1, ()> for App {
    fn event(
        app: &mut Self,
        _proxy: &ExtIdleNotificationV1,
        event: wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::Event;
        match event {
            Event::Idled => app.tick_idle_now(),
            Event::Resumed => app.on_global_idle_resumed(),
            _ => {}
        }
    }
}

delegate_registry!(App);

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(App);
