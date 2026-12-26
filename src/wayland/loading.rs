// SPDX-License-Identifier: MPL-2.0
//! Startup loading overlay rendering, black-start GPU capture and teardown.

use glint::render::{
    RectMask, RevealBlurConfig, RevealFrame, RevealLayerFrame, RevealLayerSpec, RevealWallFrame,
    RevealWindowFrame, RevealWindowSpec, Rgba,
};

use super::*;

const REVEAL_WINDOW_CAPTURE_TIMEOUT: Duration = Duration::from_millis(450);

fn color_eq(a: Rgba, b: Rgba) -> bool {
    (a[0] - b[0]).abs() < 0.004
        && (a[1] - b[1]).abs() < 0.004
        && (a[2] - b[2]).abs() < 0.004
        && (a[3] - b[3]).abs() < 0.004
}

/// Extracts every non-shadow, non-arc rect and shape filled with `glass_fill`
/// into an opaque white silhouette mask matching the exact glass regions.
fn glass_mask_from_scene(scene: &Scene, glass_fill: Rgba) -> Scene {
    let mut mask = Scene::new([0.0; 4]);
    let white = [1.0, 1.0, 1.0, 1.0];
    for rect in &scene.rects {
        if matches!(rect.mask, RectMask::None) && color_eq(rect.fill, glass_fill) {
            mask.round_rect_radii(rect.x, rect.y, rect.w, rect.h, rect.radii, white);
        }
    }
    for shape in &scene.shapes {
        if color_eq(shape.fill, glass_fill) {
            let mut item = shape.clone();
            item.fill = white;
            item.border = None;
            mask.shape(item);
        }
    }
    mask
}

/// Filters running windows to the active workspace and primary monitor,
/// intentionally keeping windows moved partially or fully out of bounds,
/// sorted bottom-to-top by compositor z-order (falling back to tiled < floating < focused).
pub(super) fn select_reveal_windows(
    clients: &[bwliss_shell::kit::KitClient],
    active_tags: &[u32],
    primary_monitor: &str,
) -> Vec<bwliss_shell::kit::KitClient> {
    let mut out: Vec<bwliss_shell::kit::KitClient> = clients
        .iter()
        .filter(|client| {
            if client.minimized || client.width == 0 || client.height == 0 {
                return false;
            }
            if !primary_monitor.is_empty() {
                if let Some(mon) = client.monitor.as_deref() {
                    if !mon.is_empty() && mon != primary_monitor {
                        return false;
                    }
                }
            }
            if active_tags.is_empty() {
                true
            } else {
                client.tags.iter().any(|tag| active_tags.contains(tag))
            }
        })
        .cloned()
        .collect();
    let all_have_z = out.iter().all(|c| c.z_order.is_some());
    out.sort_by_key(|client| {
        if all_have_z {
            (0u8, client.z_order.unwrap_or(0), 0u8, 0u8, client.id)
        } else {
            (
                1u8,
                client.z_order.unwrap_or(0),
                u8::from(client.floating),
                u8::from(client.focused),
                client.id,
            )
        }
    });
    out
}

impl App {
    pub(super) fn destroy_loading_surface(&mut self) {
        if let Some(overlay) = self.loading.take() {
            Self::destroy_full_overlay(overlay.surface);
        }
        self.dirty_loading = false;
    }

    pub(super) fn finish_reveal_window_capture(
        &mut self,
        key: wayland_client::backend::ObjectId,
        result: Result<IconAsset, String>,
    ) {
        let Some(overlay) = self.loading.as_mut() else {
            return;
        };
        let Some(capture) = overlay.reveal_capture.as_mut() else {
            return;
        };
        if let Some(win) = capture.windows.iter_mut().find(|w| w.toplevel_key == key) {
            win.done = true;
            match result {
                Ok(asset) => win.asset = Some(std::sync::Arc::new(asset)),
                Err(err) => atomical::log_prod!("Bwliss: reveal window capture skipped: {err}"),
            }
        }
        self.dirty_loading = true;
    }

    pub(super) fn finish_reveal_framed_window_capture(
        &mut self,
        key: wayland_client::backend::ObjectId,
        result: Result<(IconAsset, RevealWindowMeta), String>,
    ) {
        let Some(overlay) = self.loading.as_mut() else {
            return;
        };
        let Some(capture) = overlay.reveal_capture.as_mut() else {
            return;
        };
        if let Some(win) = capture.windows.iter_mut().find(|w| w.toplevel_key == key) {
            win.done = true;
            match result {
                Ok((asset, meta)) => {
                    win.asset = Some(std::sync::Arc::new(asset));
                    win.meta = Some(meta);
                }
                Err(err) => atomical::log_prod!("Bwliss: reveal framed window capture skipped: {err}"),
            }
        }
        self.dirty_loading = true;
    }

    fn begin_reveal_window_captures(&mut self) -> RevealWindowCapture {
        let now = Instant::now();
        let active_tags: Vec<u32> = self
            .workspace_bar
            .workspaces
            .iter()
            .filter(|ws| ws.focused)
            .map(|ws| ws.id)
            .collect();
        let primary_monitor = self.primary_screen_name();
        let selected = select_reveal_windows(&self.kit_windows, &active_tags, &primary_monitor);
        if selected.is_empty() || !self.dock_preview.protocol.reveal_captures_available() {
            return RevealWindowCapture {
                started_at: now,
                windows: Vec::new(),
            };
        }
        let use_kit_export = self.dock_preview.protocol.has_kit_export();
        let infos = self.reveal_preview_match_infos();
        let mapping = crate::wayland::dock_preview::match_preview_toplevels(&selected, &infos);
        let mut windows = Vec::new();
        for (client, toplevel_index) in selected.into_iter().zip(mapping) {
            let Some(index) = toplevel_index else {
                continue;
            };
            let started = if use_kit_export {
                self.start_reveal_framed_window_capture(index, now)
            } else {
                self.start_reveal_window_capture(index, now)
            };
            if let Some(toplevel_key) = started {
                windows.push(RevealCapturedWindow {
                    client,
                    toplevel_key,
                    asset: None,
                    meta: None,
                    done: false,
                });
            }
        }
        RevealWindowCapture {
            started_at: now,
            windows,
        }
    }

    fn widget_glass_mask(&mut self, width: f32, height: f32) -> Scene {
        let mut mask = Scene::new([0.0; 4]);
        let theme = *self.motion.theme();
        let screen_name = self.primary_screen_name();
        let look = &self.look;
        let Some(widgets) = self.widgets.as_mut() else {
            return mask;
        };
        let lists = widgets.adapter.paint_draw_lists_animated(
            &widgets.board,
            &widgets.data,
            &theme,
            look,
            width,
            height,
            &screen_name,
            true,
            None,
        );
        let white = [1.0, 1.0, 1.0, 1.0];
        for list in &lists {
            if list.visible && !list.bare && list.bounds.w > 0.0 && list.bounds.h > 0.0 {
                mask.round_rect(
                    list.bounds.x,
                    list.bounds.y,
                    list.bounds.w,
                    list.bounds.h,
                    list.radius,
                    white,
                );
            }
        }
        mask
    }

    fn capture_desktop_reveal(
        &mut self,
        captured_windows: Vec<RevealCapturedWindow>,
    ) -> Option<(
        glint::render::DesktopReveal,
        Vec<RevealWindowRect>,
        RevealBlurConfig,
    )> {
        let (w, h, phys_w, phys_h) = {
            let overlay = self.loading.as_ref()?;
            let target = overlay.surface.target.as_ref()?;
            let (phys_w, phys_h) = target.physical_size();
            (
                overlay.surface.logical_w,
                overlay.surface.logical_h,
                phys_w,
                phys_h,
            )
        };
        if w == 0 || h == 0 {
            return None;
        }
        let path = self.current_wallpaper_path()?;
        let bytes = std::fs::read(&path).ok()?;
        let wall_asset = bwliss_shell::icons::decode_backdrop_asset(
            &bytes,
            phys_w
                .max(phys_h)
                .min(bwliss_shell::icons::MAX_BACKDROP_OUTPUT_DIM),
        )
        .ok()?;

        self.render_widgets();
        self.render_bar();
        self.render_dock();
        self.render_dock_visualiser();

        let (wf, hf) = (w as f32, h as f32);
        let glass_alpha = if self.look.glass_alpha.is_finite() {
            self.look.glass_alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let theme = *self.motion.theme();
        let glass_fill = [
            f32::from(theme.surface_container[0]) / 255.0,
            f32::from(theme.surface_container[1]) / 255.0,
            f32::from(theme.surface_container[2]) / 255.0,
            glass_alpha,
        ];

        let widgets_scene = self
            .widgets
            .as_ref()
            .filter(|widgets| widgets.scene_valid && !widgets.hidden)
            .map(|widgets| widgets.scene.clone());
        let widgets_mask = widgets_scene
            .as_ref()
            .map(|_| self.widget_glass_mask(wf, hf));

        let rounding = self
            .prefs
            .extra
            .get("windowRounding")
            .and_then(|v| v.as_f64())
            .unwrap_or(7.0) as f32;
        let ready_windows: Vec<(std::sync::Arc<IconAsset>, RevealWindowMeta)> = captured_windows
            .into_iter()
            .filter_map(|win| {
                let asset = win.asset?;
                let meta = win.meta.unwrap_or_else(|| {
                    let corner = if win.client.fullscreen {
                        0.0
                    } else {
                        rounding.max(0.0)
                    };
                    RevealWindowMeta {
                        x: win.client.x as f32,
                        y: win.client.y as f32,
                        w: win.client.width as f32,
                        h: win.client.height as f32,
                        radii: [corner; 4],
                        shadow_blur: 0.0,
                        shadow_offset: [0.0, 0.0],
                        shadow_color: [0.0; 3],
                        shadow_opacity: 0.0,
                        opaque: false,
                    }
                });
                Some((asset, meta))
            })
            .collect();
        let window_specs: Vec<RevealWindowSpec<'_>> = ready_windows
            .iter()
            .map(|(asset, meta)| RevealWindowSpec {
                width: asset.width,
                height: asset.height,
                rgba: &asset.pixels,
                x: meta.x,
                y: meta.y,
                w: meta.w,
                h: meta.h,
                corner_radii: meta.radii,
                shadow_blur_px: meta.shadow_blur,
                shadow_offset: meta.shadow_offset,
                shadow_color: meta.shadow_color,
                shadow_opacity: meta.shadow_opacity,
                opaque: meta.opaque,
            })
            .collect();
        let window_rects: Vec<RevealWindowRect> = ready_windows
            .iter()
            .map(|(_, meta)| RevealWindowRect {
                x: meta.x,
                y: meta.y,
                w: meta.w,
                h: meta.h,
            })
            .collect();

        let kit_blur = self
            .atomical_reader
            .as_ref()
            .map(|r| r.read())
            .filter(|s| s.is_compositor_alive())
            .map(|s| bwliss_shell::kit::KitBlurSettings {
                enabled: s.blur.enabled != 0,
                passes: s.blur.passes,
                radius: s.blur.radius,
                xray: s.blur.xray != 0,
                downsample: s.blur.downsample != 0,
                layers: s.blur.layers != 0,
                layer_xray: s.blur.layer_xray != 0,
                noise: s.blur.noise,
                noise_mono: s.blur.noise_mono != 0,
            })
            .unwrap_or_else(|| {
                bwliss_shell::kit::Kit::from_env()
                    .and_then(|kit| kit.blur())
                    .unwrap_or_else(|err| {
                        atomical::log_warn_ii!("Bwliss: reveal blur IPC fallback to defaults: {err}");
                        bwliss_shell::kit::KitBlurSettings::default()
                    })
            });
        let blur_cfg = RevealBlurConfig {
            enabled: kit_blur.enabled,
            passes: kit_blur.passes,
            radius: kit_blur.radius,
            downsample: kit_blur.downsample,
            noise: kit_blur.noise,
            noise_mono: kit_blur.noise_mono,
            layers: kit_blur.layers,
        };

        let vis_data = self.dock_visualiser_surface.as_ref().and_then(|strip| {
            if !strip.configured || strip.fade <= 0.001 {
                return None;
            }
            let vh = strip.logical_h as f32;
            let scene = bwliss_shell::render::paint::dock_visualiser_scene(
                strip.logical_w as f32,
                vh,
                &strip.levels,
                strip.fade,
                &self.look,
                &theme,
            );
            Some((scene, hf - vh, vh))
        });

        let bar_data = self.bar_scene_cache.clone().and_then(|scene| {
            if !self.look.bar.enabled || !self.bar.configured {
                return None;
            }
            let metrics = bar_surface_metrics(&self.look);
            let bh = self.bar.logical_h as f32;
            let by = if self.look.bar.position == "bottom" {
                hf - metrics.top_margin - bh
            } else {
                metrics.top_margin
            };
            let mask = glass_mask_from_scene(&scene, glass_fill);
            Some((scene, mask, by, bh))
        });

        let dock_data = self.dock_scene_cache.clone().and_then(|scene| {
            let dock = self.dock_surface.as_ref()?;
            if !dock.configured {
                return None;
            }
            let dh = dock.logical_h as f32;
            let mask = glass_mask_from_scene(&scene, glass_fill);
            Some((scene, mask, hf - dh, dh))
        });

        let target = self.loading.as_ref()?.surface.target.as_ref()?;
        let widgets_spec =
            widgets_scene
                .as_ref()
                .zip(widgets_mask.as_ref())
                .map(|(scene, mask)| RevealLayerSpec {
                    scene,
                    mask,
                    y_offset: 0.0,
                    height: hf,
                });
        let vis_spec = vis_data
            .as_ref()
            .map(|(scene, y, height)| (scene, *y, *height));
        let bar_spec = bar_data
            .as_ref()
            .map(|(scene, mask, y, height)| RevealLayerSpec {
                scene,
                mask,
                y_offset: *y,
                height: *height,
            });
        let dock_spec = dock_data
            .as_ref()
            .map(|(scene, mask, y, height)| RevealLayerSpec {
                scene,
                mask,
                y_offset: *y,
                height: *height,
            });

        match self.renderer.create_desktop_reveal(
            target,
            wall_asset.width,
            wall_asset.height,
            &wall_asset.pixels,
            widgets_spec,
            &window_specs,
            vis_spec,
            bar_spec,
            dock_spec,
            blur_cfg,
        ) {
            Ok(reveal) => Some((reveal, window_rects, blur_cfg)),
            Err(err) => {
                atomical::log_error!("Bwliss: loading reveal capture failed: {err}");
                None
            }
        }
    }

    pub(super) fn render_loading(&mut self) {
        let now_ms = unix_millis_now();
        let Some(overlay) = self.loading.as_ref() else {
            self.dirty_loading = false;
            return;
        };
        if !overlay.surface.configured {
            return;
        }
        let width = overlay.surface.logical_w as f32;
        let height = overlay.surface.logical_h as f32;
        let state = overlay.state;
        let black_presented = overlay.black_presented;
        let has_reveal = overlay.reveal.is_some();
        let mut frame = state.frame_at(now_ms, &self.look);

        // If this overlay was opened by a lockscreen unlock, first present its
        // opaque sharp wallpaper frame and only THEN release the session lock
        // so the compositor never flashes the naked desktop underneath.
        let pending_unlock = self
            .loading
            .as_ref()
            .is_some_and(|overlay| overlay.pending_lock_unlock);
        if pending_unlock {
            let outcome = {
                let Some(overlay) = self.loading.as_mut() else {
                    self.dirty_loading = false;
                    return;
                };
                let Some(target) = overlay.surface.target.as_mut() else {
                    self.dirty_loading = false;
                    return;
                };
                let scene = if let Some(wall) = overlay.reveal_from_wall.clone() {
                    let mut wall_scene = Scene::new([0.0; 4]);
                    wall_scene.image_rounded(0.0, 0.0, width, height, 0.0, wall, 1.0);
                    wall_scene.cover_crop_last_image();
                    wall_scene
                } else {
                    crate::loading::build_black_scene()
                };
                self.renderer.render(target, &scene)
            };
            match outcome {
                Ok(RenderOutcome::Presented) => {
                    if let Some(overlay) = self.loading.as_mut() {
                        overlay.pending_lock_unlock = false;
                    }
                    if let Some(mut screen) = self.lockscreen.take() {
                        screen.pam.abort();
                        if let LockscreenSurface::Layer(surface) = screen.surface {
                            Self::destroy_full_overlay(surface);
                        }
                    }
                    if let Some(lock) = self.protocol_lock.take() {
                        lock.unlock();
                        let _ = self.conn.roundtrip();
                    }
                    self.dirty_lockscreen = false;
                    self.lockscreen_error = None;
                    self.idle.set_locked(false);
                    self.dirty_loading = true;
                }
                Ok(RenderOutcome::Deferred) => {
                    self.dirty_loading = true;
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: unlock reveal handoff failed: {err}");
                    if let Some(overlay) = self.loading.as_mut() {
                        overlay.pending_lock_unlock = false;
                    }
                    self.destroy_loading_surface();
                    self.destroy_lockscreen();
                }
            }
            return;
        }

        // Onboarding runs explicitly AFTER the loading exit fade and strictly
        // BEFORE the 3D multi-plane desktop reveal (or immediately when reopened
        // from Settings → About).
        let ob_active_now = self
            .loading
            .as_ref()
            .is_some_and(|o| o.onboarding.is_some());
        if (ob_active_now || (frame.done && black_presented)) && !has_reveal {
            let from_unlock = self
                .loading
                .as_ref()
                .is_some_and(|o| o.reveal_from_wall.is_some());
            let ob_active = self
                .loading
                .as_ref()
                .is_some_and(|o| o.onboarding.is_some());
            let ob_done = self
                .loading
                .as_ref()
                .is_some_and(|o| o.onboarding_done);
            if !from_unlock && !ob_done && !ob_active && self.should_run_onboarding() {
                self.begin_onboarding();
            }
            if self.loading.as_ref().is_some_and(|o| o.onboarding.is_some()) {
                self.poll_onboarding_thumbs();
                self.poll_onboarding_palette();
                self.poll_onboarding_fix();
                self.poll_onboarding_folder();
                let finished = self
                    .loading
                    .as_mut()
                    .and_then(|o| o.onboarding.as_mut())
                    .and_then(|ob| ob.tick(None));
                if let Some(exit) = finished {
                    self.finish_onboarding(exit);
                    return;
                }
                let outcome = {
                    let Some(overlay) = self.loading.as_mut() else {
                        return;
                    };
                    let Some(target) = overlay.surface.target.as_mut() else {
                        return;
                    };
                    let Some(ob) = overlay.onboarding.as_mut() else {
                        return;
                    };
                    let layers = ob.build_layers(width, height);
                    let refs: Vec<&Scene> = layers.iter().collect();
                    self.renderer.render_layers(target, &refs)
                };
                if let Err(err) = outcome {
                    atomical::log_error!("Bwliss: onboarding render failed: {err}");
                    if let Some(o) = self.loading.as_mut() {
                        o.onboarding = None;
                        o.onboarding_done = true;
                    }
                }
                self.dirty_loading = true;
                return;
            }
        }

        // Once the exit fade settles on black, start window exports, wait
        // briefly on black until they finish, bake the GPU reveal, and stamp
        // bake start afterward so decode/export time never eats into playback.
        if frame.done && black_presented && !has_reveal {
            if self.motion.reduced {
                self.destroy_loading_surface();
                return;
            }
            if self
                .loading
                .as_ref()
                .is_some_and(|overlay| overlay.reveal_capture.is_none())
            {
                let capture = self.begin_reveal_window_captures();
                if let Some(overlay) = self.loading.as_mut() {
                    overlay.reveal_capture = Some(capture);
                }
            }
            let ready_to_bake = self
                .loading
                .as_ref()
                .and_then(|overlay| overlay.reveal_capture.as_ref())
                .is_some_and(|capture| {
                    capture.windows.is_empty()
                        || capture.windows.iter().all(|w| w.done)
                        || capture.started_at.elapsed() >= REVEAL_WINDOW_CAPTURE_TIMEOUT
                });
            if ready_to_bake {
                let captured_windows = self
                    .loading
                    .as_mut()
                    .and_then(|overlay| overlay.reveal_capture.take())
                    .map(|capture| capture.windows)
                    .unwrap_or_default();
                let window_count = captured_windows
                    .iter()
                    .filter(|w| w.asset.is_some())
                    .count();
                if let Some((reveal, window_rects, blur_cfg)) =
                    self.capture_desktop_reveal(captured_windows)
                {
                    let bake_now = unix_millis_now();
                    let bake_instant = Instant::now();
                    if let Some(overlay) = self.loading.as_mut() {
                        overlay.reveal = Some(reveal);
                        overlay.reveal_window_rects = window_rects;
                        overlay.reveal_blur = blur_cfg;
                        overlay.bake_started_at = Some(bake_instant);
                        overlay.state.mark_bake_started(bake_now);
                        frame = overlay.state.frame_at(bake_now, &self.look);
                    }
                    atomical::log_prod!("Bwliss: loading desktop baked ({window_count} windows), revealing from black");
                } else {
                    self.destroy_loading_surface();
                    return;
                }
            }
        }

        let from_unlock_wall = self
            .loading
            .as_ref()
            .is_some_and(|overlay| overlay.reveal_from_wall.is_some());
        let (bake_t, _bake_done) = self
            .loading
            .as_ref()
            .and_then(|overlay| overlay.bake_started_at)
            .map_or((frame.bake_t, frame.bake_done), |start| {
                let extra = if from_unlock_wall {
                    self.look.ms(crate::loading::LOADING_BLACK_HOLD_MS).max(0.0) / 1000.0
                } else {
                    0.0
                };
                crate::loading::reveal_progress_at(start.elapsed().as_secs_f32() + extra, &self.look)
            });
        let (fade, fade_done) = self
            .loading
            .as_ref()
            .and_then(|overlay| overlay.bake_started_at)
            .map_or((1.0, false), |start| {
                let extra = if from_unlock_wall {
                    self.look.ms(crate::loading::LOADING_BLACK_HOLD_MS).max(0.0) / 1000.0
                } else {
                    0.0
                };
                crate::loading::reveal_fade_at(start.elapsed().as_secs_f32() + extra, &self.look)
            });
        // Unmap immediately once the reveal fade completes so no extra
        // fullscreen transparent frame is presented into the compositor.
        if fade_done {
            self.destroy_loading_surface();
            return;
        }

        let bar_bottom = self.look.bar.position == "bottom";
        let outcome = {
            let Some(overlay) = self.loading.as_mut() else {
                self.dirty_loading = false;
                return;
            };
            let Some(target) = overlay.surface.target.as_mut() else {
                self.dirty_loading = false;
                return;
            };
            if let Some(reveal) = overlay.reveal.as_ref() {
                if bake_t <= 0.0 {
                    if let Some(wall) = overlay.reveal_from_wall.clone() {
                        let mut wall_scene = Scene::new([0.0; 4]);
                        wall_scene.image_rounded(0.0, 0.0, width, height, 0.0, wall, 1.0);
                        wall_scene.cover_crop_last_image();
                        self.renderer.render(target, &wall_scene)
                    } else {
                        let black = crate::loading::build_black_scene();
                        self.renderer.render(target, &black)
                    }
                } else {
                    let pose = crate::loading::reveal_motion_at(bake_t, bar_bottom);
                    let focal_px = self.look.dp(pose.focal_dp);
                    let metrics = bar_surface_metrics(&self.look);
                    let bar_anchor_y = if bar_bottom {
                        height - metrics.top_margin
                    } else {
                        metrics.top_margin
                    };
                    let layer_frame =
                        |l: crate::loading::RevealMotionLayer, anchor: [f32; 2]| RevealLayerFrame {
                            focal_px,
                            z_offset_px: self.look.dp(l.z_dp),
                            rot_x: l.rot_x,
                            rot_y: l.rot_y,
                            anchor,
                            offset: [0.0, self.look.dp(l.y_offset_dp)],
                            alpha: l.alpha,
                            focus_blur_px: self.look.dp(l.focus_blur_dp),
                            sheen: l.sheen,
                        };
                    let windows = overlay
                        .reveal_window_rects
                        .iter()
                        .enumerate()
                        .map(|(index, rect)| {
                            let wm = crate::loading::reveal_window_motion(
                                bake_t,
                                index,
                                pose.wall.rot_x,
                                pose.wall.rot_y,
                            );
                            RevealWindowFrame {
                                layer: layer_frame(
                                    wm.layer,
                                    [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5],
                                ),
                                shadow_alpha: wm.shadow_alpha,
                                shadow_spread_px: self.look.dp(wm.shadow_spread_dp),
                            }
                        })
                        .collect();
                    let gpu_frame = RevealFrame {
                        fade,
                        wall: RevealWallFrame {
                            focal_px,
                            z_offset_px: self.look.dp(pose.wall.z_dp),
                            rot_x: pose.wall.rot_x,
                            rot_y: pose.wall.rot_y,
                            offset: [0.0, 0.0],
                            alpha: if from_unlock_wall {
                                1.0
                            } else {
                                pose.wall.alpha
                            },
                            focus_blur: (pose.wall.focus_blur_dp / 16.0).clamp(0.0, 1.0),
                            edge_blur_ramp_px: self.look.dp(pose.edge_blur_ramp_dp),
                            edge_dim: pose.edge_dim,
                        },
                        widgets: layer_frame(pose.widgets, [width * 0.5, height * 0.5]),
                        windows,
                        visualiser: layer_frame(pose.visualiser, [width * 0.5, height]),
                        bar: layer_frame(pose.bar, [width * 0.5, bar_anchor_y]),
                        dock: layer_frame(pose.dock, [width * 0.5, height]),
                        blur: overlay.reveal_blur,
                    };
                    self.renderer
                        .render_desktop_reveal(target, reveal, &gpu_frame)
                }
            } else {
                let scene = if frame.done {
                    if let Some(wall) = overlay.reveal_from_wall.clone() {
                        let mut wall_scene = Scene::new([0.0; 4]);
                        wall_scene.image_rounded(0.0, 0.0, width, height, 0.0, wall, 1.0);
                        wall_scene.cover_crop_last_image();
                        wall_scene
                    } else {
                        crate::loading::build_black_scene()
                    }
                } else {
                    crate::loading::build_loading_scene(
                        &state,
                        self.motion.theme(),
                        &self.look,
                        width,
                        height,
                        now_ms,
                    )
                };
                self.renderer.render(target, &scene)
            }
        };

        let presented_black_now = frame.done && !black_presented;
        let finished = fade_done;
        match outcome {
            Ok(RenderOutcome::Presented) => {
                if presented_black_now {
                    if let Some(overlay) = self.loading.as_mut() {
                        overlay.black_presented = true;
                    }
                }
                if finished {
                    self.destroy_loading_surface();
                } else {
                    self.dirty_loading = true;
                }
            }
            Ok(RenderOutcome::Deferred) => {
                self.dirty_loading = true;
                if finished {
                    self.destroy_loading_surface();
                }
            }
            Err(err) => {
                atomical::log_error!("Bwliss: loading render failed: {err}");
                self.destroy_loading_surface();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::kit::KitClient;

    fn win(
        id: u64,
        tags: Vec<u32>,
        minimized: bool,
        floating: bool,
        focused: bool,
        x: i32,
        y: i32,
        z_order: Option<u32>,
    ) -> KitClient {
        KitClient {
            id,
            app_id: Some("app".to_owned()),
            title: Some(format!("w{id}")),
            pid: None,
            minimized,
            focused,
            floating,
            fullscreen: false,
            monitor: Some("DP-1".to_owned()),
            tags,
            x,
            y,
            width: 800,
            height: 600,
            z_order,
        }
    }

    #[test]
    fn select_reveal_windows_filters_workspace_keeps_offscreen_and_orders_z() {
        let clients = vec![
            win(1, vec![1], false, false, false, -300, 120, Some(2)),
            win(2, vec![2], false, false, false, 0, 0, Some(3)),
            win(3, vec![1], true, false, false, 0, 0, Some(4)),
            win(4, vec![1], false, true, true, 1600, -50, Some(5)),
            win(5, vec![1], false, false, false, 100, 100, Some(0)),
        ];
        let ordered = select_reveal_windows(&clients, &[1], "DP-1");
        let ids: Vec<u64> = ordered.into_iter().map(|c| c.id).collect();
        // Workspace 2 (id 2) and minimized (id 3) excluded; offscreen (1, 4) kept in z-order.
        assert_eq!(ids, vec![5, 1, 4]);

        // Fallback when KitWM does not report z_order: tiled < floating < focused.
        let fallback_clients = vec![
            win(10, vec![1], false, true, true, 0, 0, None),
            win(11, vec![1], false, false, false, -400, 0, None),
            win(12, vec![1], false, true, false, 200, 0, None),
        ];
        let fb_ids: Vec<u64> = select_reveal_windows(&fallback_clients, &[1], "DP-1")
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(fb_ids, vec![11, 12, 10]);
    }
}
