// SPDX-License-Identifier: MPL-2.0
//! Wayland integration for the cinematic onboarding overlay shown between the
//! startup loading screen and the 3D desktop reveal.

use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::mpsc;

use crate::onboarding::{OnboardingAction, OnboardingExit, OnboardingState};
use bwliss_shell::icons::IconAsset;
use smithay_client_toolkit::compositor::Region;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::seat::pointer::PointerEventKind;
use smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity;
use smithay_client_toolkit::shell::WaylandSurface;

use super::*;

impl App {
    pub(super) fn should_run_onboarding(&self) -> bool {
        if self.force_onboarding {
            return true;
        }
        self.prefs
            .extra
            .get("onboardingCompleted")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
    }

    pub(super) fn begin_onboarding(&mut self) {
        let folder = self
            .prefs
            .extra
            .get("wallpaperFolder")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let wallpapers = bwliss_shell::defaults::list_onboarding_wallpapers(folder);
        let state = OnboardingState::new(&self.prefs.extra, wallpapers.clone());

        if let Some(overlay) = self.loading.as_mut() {
            overlay
                .surface
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            overlay.surface.layer.wl_surface().set_input_region(None);
            overlay.surface.layer.commit();
            overlay.onboarding = Some(state);
            overlay.onboarding_done = false;
        }

        // Decode wallpaper thumbnails off the main thread for the 3D carousel
        let (tx, rx) = mpsc::channel::<(usize, std::sync::Arc<IconAsset>)>();
        self.onboarding_thumbs_rx = Some(rx);
        let _ = atomical::spawn_named("bwliss-onboard-thumbs".to_owned(), move || {
            for (idx, path) in wallpapers.into_iter().enumerate() {
                if let Ok(asset) = decode_wallpaper_thumb(&path, 640, 360) {
                    if tx.send((idx, asset)).is_err() {
                        break;
                    }
                }
            }
        });
        self.dirty_loading = true;
    }

    pub(super) fn poll_onboarding_thumbs(&mut self) {
        let mut received = Vec::new();
        let mut closed = false;
        if let Some(rx) = self.onboarding_thumbs_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(item) => received.push(item),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
        }
        if !received.is_empty() {
            if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                for (idx, asset) in received {
                    if let Some(slot) = ob.wallpapers.get_mut(idx) {
                        slot.asset = Some(asset);
                    }
                }
                self.dirty_loading = true;
            }
        }
        if closed {
            self.onboarding_thumbs_rx = None;
        }
    }

    pub(super) fn finish_onboarding(&mut self, exit: OnboardingExit) {
        let draft = self
            .loading
            .as_mut()
            .and_then(|o| o.onboarding.take())
            .map(|s| s.draft);
        self.onboarding_thumbs_rx = None;

        if let Some(overlay) = self.loading.as_mut() {
            overlay
                .surface
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::None);
            if let Ok(region) = Region::new(&self.compositor_state) {
                overlay
                    .surface
                    .layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
            overlay.surface.layer.commit();
            overlay.onboarding_done = true;
        }

        match exit {
            OnboardingExit::SkipWithDefaults => {
                let _ = bwliss_shell::defaults::ensure_default_configs(false);
                let mut prefs = self.prefs.clone();
                prefs
                    .extra
                    .insert("onboardingCompleted".to_owned(), serde_json::Value::Bool(true));
                self.save_preferences_direct(prefs);
            }
            OnboardingExit::Complete => {
                let _ = bwliss_shell::defaults::ensure_default_configs(false);
                if let Some(draft) = draft {
                    let mut prefs = self.prefs.clone();
                    draft.apply_to(&mut prefs.extra);
                    self.save_preferences_direct(prefs);
                    if let Some(wp) = draft.wallpaper.clone() {
                        let mode = draft.color_mode.clone();
                        let scheme = draft.matugen_scheme.clone();
                        let contrast = draft.matugen_contrast;
                        let _ = atomical::spawn_named("bwliss-onboard-apply".to_owned(), move || {
                            let _ = bwliss_shell::matugen::generate_for_wallpaper(
                                &wp, &mode, &scheme, contrast, 0,
                            );
                        });
                    }
                }
            }
        }
        self.force_onboarding = false;
        self.dirty_loading = true;
    }

    pub(super) fn onboarding_handle_action(&mut self, action: OnboardingAction) {
        match action {
            OnboardingAction::None => {}
            OnboardingAction::SkipWithDefaults | OnboardingAction::Complete => {}
            OnboardingAction::SetColorMode(mode) => {
                let wp = self
                    .loading
                    .as_ref()
                    .and_then(|o| o.onboarding.as_ref())
                    .and_then(|ob| ob.draft.wallpaper.clone());
                if let Some(path) = wp {
                    self.spawn_onboarding_matugen(path, Some(mode));
                }
            }
            OnboardingAction::ApplyWallpaper(path) => {
                self.spawn_onboarding_matugen(path, None);
            }
            OnboardingAction::RegenerateMatugen => {
                let wp = self
                    .loading
                    .as_ref()
                    .and_then(|o| o.onboarding.as_ref())
                    .and_then(|ob| ob.draft.wallpaper.clone());
                if let Some(path) = wp {
                    self.spawn_onboarding_matugen(path, None);
                }
            }
            OnboardingAction::InstallMatugenTemplates => {
                let msg = match bwliss_shell::matugen::install_bwliss_templates() {
                    Ok(_) => "Installed Bwliss & KitWM templates".to_owned(),
                    Err(err) => format!("Template install failed: {err}"),
                };
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.refresh_health(&self.prefs.extra);
                    ob.set_toast(msg);
                }
            }
            OnboardingAction::ChooseWallpaperFolder => {
                if let Ok(out) = ProcessCommand::new("bwliss-files")
                    .args(["--chooser", "--directory"])
                    .stdin(Stdio::null())
                    .output()
                {
                    if out.status.success() {
                        let picked = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                        if !picked.is_empty() && std::path::Path::new(&picked).is_dir() {
                            let list = bwliss_shell::defaults::list_onboarding_wallpapers(&picked);
                            if let Some(ob) =
                                self.loading.as_mut().and_then(|o| o.onboarding.as_mut())
                            {
                                ob.draft.wallpaper_folder = picked.clone();
                                ob.wallpapers = list
                                    .iter()
                                    .map(|p| crate::onboarding::OnboardingWallpaper {
                                        path: p.clone(),
                                        label: p
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("Wallpaper")
                                            .replace(['-', '_'], " "),
                                        asset: None,
                                    })
                                    .collect();
                                ob.set_toast("Updated wallpaper folder");
                            }
                            let (tx, rx) = mpsc::channel();
                            self.onboarding_thumbs_rx = Some(rx);
                            let _ = atomical::spawn_named("bwliss-onboard-thumbs".to_owned(), move || {
                                for (idx, path) in list.into_iter().enumerate() {
                                    if let Ok(asset) = decode_wallpaper_thumb(&path, 640, 360) {
                                        if tx.send((idx, asset)).is_err() {
                                            break;
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            }
            OnboardingAction::RunHealthFix(fix) => {
                let msg = match bwliss_shell::health::apply_fix(fix) {
                    Ok(m) => m,
                    Err(e) => format!("Fix failed: {e}"),
                };
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.refresh_health(&self.prefs.extra);
                    ob.set_toast(msg);
                }
            }
        }
        self.dirty_loading = true;
    }

    fn spawn_onboarding_matugen(&mut self, wallpaper: PathBuf, mode_override: Option<String>) {
        let Some(ob) = self.loading.as_ref().and_then(|o| o.onboarding.as_ref()) else {
            return;
        };
        let mode = mode_override.unwrap_or_else(|| ob.draft.color_mode.clone());
        let scheme = ob.draft.matugen_scheme.clone();
        let contrast = ob.draft.matugen_contrast;
        let _ = atomical::spawn_named("bwliss-onboard-matugen".to_owned(), move || {
            if let Err(err) = bwliss_shell::matugen::generate_for_wallpaper(
                &wallpaper, &mode, &scheme, contrast, 0,
            ) {
                atomical::log_error!("Bwliss onboarding matugen: {err}");
            }
        });
    }

    pub(super) fn onboarding_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let (x, y) = (position.0 as f32, position.1 as f32);
        let action = match kind {
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.on_pointer_move(x, y);
                }
                OnboardingAction::None
            }
            PointerEventKind::Press { .. } => {
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.on_pointer_press(x, y);
                }
                OnboardingAction::None
            }
            PointerEventKind::Release { .. } => self
                .loading
                .as_mut()
                .and_then(|o| o.onboarding.as_mut())
                .map_or(OnboardingAction::None, |ob| ob.on_pointer_release(x, y)),
            _ => OnboardingAction::None,
        };
        self.onboarding_handle_action(action);
        self.dirty_loading = true;
    }

    pub(super) fn onboarding_key(&mut self, event: &KeyEvent) {
        let action = {
            let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) else {
                return;
            };
            match event.keysym {
                Keysym::Escape => {
                    if ob.step > 0 {
                        ob.set_step(ob.step - 1);
                        OnboardingAction::None
                    } else {
                        ob.activate(crate::onboarding::OnboardingHit::SkipDefaults)
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    if ob.step == 0 {
                        ob.activate(crate::onboarding::OnboardingHit::StartSetup)
                    } else if ob.step + 1 >= crate::onboarding::STEP_COUNT {
                        ob.activate(crate::onboarding::OnboardingHit::Finish)
                    } else {
                        ob.activate(crate::onboarding::OnboardingHit::Next)
                    }
                }
                Keysym::Right => {
                    if ob.step == 2 && ob.wallpaper_idx + 1 < ob.wallpapers.len() {
                        ob.activate(crate::onboarding::OnboardingHit::SelectWallpaper(
                            ob.wallpaper_idx + 1,
                        ))
                    } else {
                        ob.activate(crate::onboarding::OnboardingHit::Next)
                    }
                }
                Keysym::Left => {
                    if ob.step == 2 && ob.wallpaper_idx > 0 {
                        ob.activate(crate::onboarding::OnboardingHit::SelectWallpaper(
                            ob.wallpaper_idx - 1,
                        ))
                    } else {
                        ob.activate(crate::onboarding::OnboardingHit::Back)
                    }
                }
                _ => OnboardingAction::None,
            }
        };
        self.onboarding_handle_action(action);
        self.dirty_loading = true;
    }
}

fn decode_wallpaper_thumb(
    path: &std::path::Path,
    max_w: u32,
    max_h: u32,
) -> Result<std::sync::Arc<IconAsset>, String> {
    let img = image::open(path).map_err(|e| e.to_string())?;
    let thumb = img.resize_to_fill(max_w, max_h, image::imageops::FilterType::Triangle);
    let rgba = thumb.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let mut pixels = rgba.into_raw();
    for px in pixels.chunks_exact_mut(4) {
        let a = u16::from(px[3]);
        px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
        px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
        px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
    }
    IconAsset::from_premultiplied_rgba(w, h, pixels).map(std::sync::Arc::new)
}
