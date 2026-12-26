// SPDX-License-Identifier: MPL-2.0
//! Wayland integration for the cinematic onboarding overlay shown between the
//! startup loading screen and the 3D desktop reveal (and reopenable from
//! Settings → About).

use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::mpsc;

use crate::onboarding::{OnboardingAction, OnboardingExit, OnboardingState};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::theme::{Rgb, ThemePalette};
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

    pub(super) fn reopen_onboarding(&mut self) {
        self.close_control_centre();
        self.close_launcher();
        self.close_media_dialog();
        self.destroy_screenshot_surface();
        self.force_onboarding = true;

        if self.loading.is_none() {
            match self.create_full_overlay_surface("bwliss-loading") {
                Ok(surface) => {
                    surface
                        .layer
                        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                    surface.layer.wl_surface().set_input_region(None);
                    surface.layer.commit();
                    self.loading = Some(LoadingOverlay {
                        surface,
                        state: crate::loading::LoadingState::new(unix_millis_now()),
                        black_presented: true,
                        reveal_capture: None,
                        reveal_window_rects: Vec::new(),
                        reveal_blur: glint::render::RevealBlurConfig::default(),
                        bake_started_at: None,
                        reveal: None,
                        reveal_from_wall: None,
                        pending_lock_unlock: false,
                        onboarding: None,
                        onboarding_done: false,
                    });
                }
                Err(err) => {
                    atomical::log_error!("Bwliss: could not reopen onboarding overlay: {err}");
                    return;
                }
            }
        }
        self.begin_onboarding();
        self.dirty_loading = true;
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
        let first_wp = state.draft.wallpaper.clone();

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

        // Kick off live matugen dry-run extraction for the first wallpaper right away
        // (falls back cleanly to embedded iris-bloom purple palette until it arrives).
        if let Some(wp) = first_wp {
            self.spawn_onboarding_palette(wp, None);
        }

        // Decode wallpaper thumbnails off the main thread for the 3D carousel & live preview
        let (tx, rx) = mpsc::channel::<(usize, std::sync::Arc<IconAsset>)>();
        self.onboarding_thumbs_rx = Some(rx);
        let _ = atomical::spawn_named("bwliss-onboard-thumbs".to_owned(), move || {
            for (idx, path) in wallpapers.into_iter().enumerate() {
                if let Ok(asset) = decode_wallpaper_thumb(&path, 800, 450) {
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

    pub(super) fn poll_onboarding_palette(&mut self) {
        let mut latest: Option<(u64, ThemePalette)> = None;
        let mut closed = false;
        if let Some(rx) = self.onboarding_palette_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(item) => latest = Some(item),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
        }
        let mut changed = false;
        if let Some((gen, palette)) = latest {
            if gen == self.onboarding_gen {
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.set_preview_palette(palette);
                    ob.matugen_generating = false;
                    changed = true;
                }
            }
        }
        if closed {
            self.onboarding_palette_rx = None;
            if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                if ob.matugen_generating {
                    ob.matugen_generating = false;
                    changed = true;
                }
            }
        }
        if changed {
            self.sync_onboarding_cursor_shape();
            self.dirty_loading = true;
        }
    }

    pub(super) fn poll_onboarding_fix(&mut self) {
        let received = match self.onboarding_fix_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(item) => Some(Ok(item)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            },
            None => None,
        };
        let Some(outcome) = received else {
            return;
        };
        self.onboarding_fix_rx = None;
        match outcome {
            Ok((fix, result, checks, matugen_ready)) => {
                let msg = match result {
                    Ok(m) => m,
                    Err(e) => format!("Fix failed: {e}"),
                };
                if fix == bwliss_shell::health::HealthFix::RefreshFontCache {
                    let family = self.look.font_family.clone();
                    self.renderer.set_font_family(&family);
                }
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.fixing = None;
                    ob.checks = checks;
                    ob.matugen_ready = matugen_ready;
                    ob.set_toast(msg);
                }
            }
            Err(()) => {
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.fixing = None;
                }
            }
        }
        self.sync_onboarding_cursor_shape();
        self.dirty_loading = true;
    }

    pub(super) fn poll_onboarding_folder(&mut self) {
        let received = match self.onboarding_folder_rx.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(item) => Some(item),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
            },
            None => None,
        };
        let Some(picked_opt) = received else {
            return;
        };
        self.onboarding_folder_rx = None;

        // Restore onboarding above normal windows and reclaim keyboard/pointer input.
        if let Some(overlay) = self.loading.as_mut() {
            overlay.surface.layer.set_layer(Layer::Overlay);
            overlay
                .surface
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            overlay.surface.layer.wl_surface().set_input_region(None);
            overlay.surface.layer.commit();
        }

        if let Some(picked) = picked_opt.filter(|p| !p.is_empty() && Path::new(p).is_dir()) {
            let list = bwliss_shell::defaults::list_onboarding_wallpapers(&picked);
            if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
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
                ob.wallpaper_idx = 0;
                ob.carousel_pos.retarget(0.0);
                if let Some(first) = ob.wallpapers.first() {
                    ob.draft.wallpaper = Some(first.path.clone());
                }
                ob.set_toast("Updated wallpaper folder");
            }
            if let Some(first) = list.first().cloned() {
                self.spawn_onboarding_palette(first, None);
            }
            let (tx, rx) = mpsc::channel();
            self.onboarding_thumbs_rx = Some(rx);
            let _ = atomical::spawn_named("bwliss-onboard-thumbs".to_owned(), move || {
                for (idx, path) in list.into_iter().enumerate() {
                    if let Ok(asset) = decode_wallpaper_thumb(&path, 800, 450) {
                        if tx.send((idx, asset)).is_err() {
                            break;
                        }
                    }
                }
            });
        }
        self.sync_onboarding_cursor_shape();
        self.dirty_loading = true;
    }

    pub(super) fn finish_onboarding(&mut self, exit: OnboardingExit) {
        let draft = self
            .loading
            .as_mut()
            .and_then(|o| o.onboarding.take())
            .map(|s| s.draft);
        self.onboarding_thumbs_rx = None;
        self.onboarding_palette_rx = None;
        self.onboarding_fix_rx = None;
        self.onboarding_folder_rx = None;

        if let Some(overlay) = self.loading.as_mut() {
            overlay.onboarding_done = true;
        }

        match exit {
            OnboardingExit::SkipWithDefaults => {
                let _ = bwliss_shell::defaults::ensure_default_configs(false);
                let mut prefs = self.prefs.clone();
                if prefs
                    .extra
                    .get("envCursorTheme")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|s| s.trim().is_empty())
                {
                    prefs.extra.insert(
                        "envCursorTheme".to_owned(),
                        serde_json::Value::String("aosp-cursors".to_owned()),
                    );
                }
                prefs
                    .extra
                    .entry("cursorSize".to_owned())
                    .or_insert_with(|| serde_json::Value::from(24));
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
                    self.refresh_icon_theme();
                    let icon_theme = draft.icon_theme.clone();
                    let cursor_theme = draft.cursor_theme.clone();
                    let cursor_size = draft.cursor_size.round().clamp(8.0, 128.0) as u32;
                    let _ = atomical::spawn_named("bwliss-onboard-themes".to_owned(), move || {
                        if let Some(home) = env_fonts::home_dir() {
                            if !icon_theme.trim().is_empty() {
                                let _ = env_fonts::apply_explicit_icon_theme_real(&icon_theme, &home);
                            }
                            if !cursor_theme.trim().is_empty() {
                                let _ = env_fonts::apply_explicit_cursor_theme_real(
                                    &cursor_theme,
                                    Some(cursor_size),
                                    &home,
                                );
                            }
                        }
                    });
                    if let Some(wp) = draft.wallpaper.clone() {
                        // Actually set the live desktop wallpaper right away.
                        self.apply_wallpaper_path(&wp);
                        let mode = draft.color_mode.clone();
                        let scheme = draft.matugen_scheme.clone();
                        let contrast = draft.matugen_contrast;
                        let _ = atomical::spawn_named("bwliss-onboard-apply".to_owned(), move || {
                            let _ = bwliss_shell::matugen::generate_for_wallpaper(
                                &wp, &mode, &scheme, contrast, 0,
                            );
                        });
                        // Also schedule an immediate palette refresh check on the next loop tick.
                        self.refresh_palette_if_changed();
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
                    self.spawn_onboarding_palette(path, Some(mode));
                }
            }
            OnboardingAction::ApplyWallpaper(path) => {
                self.spawn_onboarding_palette(path, None);
            }
            OnboardingAction::RegenerateMatugen => {
                let wp = self
                    .loading
                    .as_ref()
                    .and_then(|o| o.onboarding.as_ref())
                    .and_then(|ob| ob.draft.wallpaper.clone());
                if let Some(path) = wp {
                    self.spawn_onboarding_palette(path, None);
                }
            }
            OnboardingAction::InstallMatugenTemplates => {
                let extra = self.prefs.extra.clone();
                let (tx, rx) = mpsc::channel();
                self.onboarding_fix_rx = Some(rx);
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.fixing = Some(bwliss_shell::health::HealthFix::InstallMatugenTemplates);
                }
                let _ = atomical::spawn_named("bwliss-onboard-tpl".to_owned(), move || {
                    let result = bwliss_shell::matugen::install_bwliss_templates()
                        .map(|_| "Installed Bwliss & KitWM templates".to_owned())
                        .map_err(|err| format!("Template install failed: {err}"));
                    let checks = bwliss_shell::health::run_all_checks(&extra);
                    let ready = bwliss_shell::matugen::probe_status(&extra).templates_ready();
                    let _ = tx.send((
                        bwliss_shell::health::HealthFix::InstallMatugenTemplates,
                        result,
                        checks,
                        ready,
                    ));
                });
                self.sync_onboarding_cursor_shape();
            }
            OnboardingAction::ChooseWallpaperFolder => {
                if self.onboarding_folder_rx.is_some() {
                    return;
                }
                // Demote onboarding below normal windows and release input so the
                // XDG / bwliss-files chooser window opens cleanly on top with focus.
                if let Some(overlay) = self.loading.as_mut() {
                    overlay.surface.layer.set_layer(Layer::Bottom);
                    overlay
                        .surface
                        .layer
                        .set_keyboard_interactivity(KeyboardInteractivity::None);
                    if let Ok(empty) = Region::new(&self.compositor_state) {
                        overlay
                            .surface
                            .layer
                            .wl_surface()
                            .set_input_region(Some(empty.wl_region()));
                    }
                    overlay.surface.layer.commit();
                }
                let (tx, rx) = mpsc::channel();
                self.onboarding_folder_rx = Some(rx);
                let _ = atomical::spawn_named("bwliss-onboard-folder".to_owned(), move || {
                    let picked = ProcessCommand::new("bwliss-files")
                        .args(["--chooser", "--directory"])
                        .stdin(Stdio::null())
                        .output()
                        .ok()
                        .filter(|out| out.status.success())
                        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                        .filter(|s| !s.is_empty());
                    let _ = tx.send(picked);
                });
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.set_toast("Choose a wallpaper folder…");
                }
            }
            OnboardingAction::RunHealthFix(fix) => {
                if self
                    .loading
                    .as_ref()
                    .and_then(|o| o.onboarding.as_ref())
                    .is_some_and(|ob| ob.fixing.is_some())
                {
                    return;
                }
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    ob.fixing = Some(fix);
                }
                let extra = self.prefs.extra.clone();
                let (tx, rx) = mpsc::channel();
                self.onboarding_fix_rx = Some(rx);
                let _ = atomical::spawn_named("bwliss-onboard-fix".to_owned(), move || {
                    let result = bwliss_shell::health::apply_fix(fix);
                    let checks = bwliss_shell::health::run_all_checks(&extra);
                    let ready = bwliss_shell::matugen::probe_status(&extra).templates_ready();
                    let _ = tx.send((fix, result, checks, ready));
                });
                self.sync_onboarding_cursor_shape();
            }
        }
        self.dirty_loading = true;
    }

    fn spawn_onboarding_palette(&mut self, wallpaper: PathBuf, mode_override: Option<String>) {
        let (mode, scheme, contrast) = {
            let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) else {
                return;
            };
            ob.matugen_generating = true;
            (
                mode_override.unwrap_or_else(|| ob.draft.color_mode.clone()),
                ob.draft.matugen_scheme.clone(),
                ob.draft.matugen_contrast,
            )
        };
        self.onboarding_gen = self.onboarding_gen.wrapping_add(1);
        let gen = self.onboarding_gen;
        let (tx, rx) = mpsc::channel();
        self.onboarding_palette_rx = Some(rx);
        let _ = atomical::spawn_named("bwliss-onboard-palette".to_owned(), move || {
            if let Some(palette) = run_matugen_preview_palette(&wallpaper, &mode, &scheme, contrast)
            {
                let _ = tx.send((gen, palette));
            }
        });
        self.sync_onboarding_cursor_shape();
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
            PointerEventKind::Axis { vertical, .. } => {
                if let Some(ob) = self.loading.as_mut().and_then(|o| o.onboarding.as_mut()) {
                    let delta = if vertical.discrete != 0 {
                        vertical.discrete as f32 * 42.0
                    } else if vertical.value120 != 0 {
                        (vertical.value120 as f32 / 120.0) * 42.0
                    } else {
                        vertical.absolute as f32
                    };
                    ob.on_scroll(delta);
                }
                OnboardingAction::None
            }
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
                    if ob.open_dropdown.is_some() {
                        ob.open_dropdown = None;
                        OnboardingAction::None
                    } else if ob.step > 0 {
                        ob.set_step(ob.step - 1);
                        OnboardingAction::None
                    } else {
                        ob.activate(crate::onboarding::OnboardingHit::SkipDefaults)
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    if ob.open_dropdown.is_some() {
                        ob.open_dropdown = None;
                        OnboardingAction::None
                    } else if ob.step == 0 {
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

fn parse_hex_rgb(s: &str) -> Option<Rgb> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Runs `matugen --dry-run --json hex` for live onboarding preview without
/// touching the host shell's `~/.cache/bwliss/matugen.json`.
fn run_matugen_preview_palette(
    wallpaper: &Path,
    mode: &str,
    scheme: &str,
    contrast: f64,
) -> Option<ThemePalette> {
    let bin = bwliss_shell::matugen::find_matugen_binary()?;
    if !wallpaper.is_file() {
        return None;
    }
    let effective_mode = if mode == "light" { "light" } else { "dark" };
    let contrast_s = format!("{:.2}", contrast.clamp(0.0, 1.0));
    let out = ProcessCommand::new(bin)
        .args([
            "image",
            &wallpaper.to_string_lossy(),
            "-m",
            effective_mode,
            "-t",
            scheme,
            "--contrast",
            &contrast_s,
            "--source-color-index",
            "0",
            "--dry-run",
            "--json",
            "hex",
            "-q",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let colors = json.get("colors")?;
    let role = |name: &str, fallback: Rgb| -> Rgb {
        colors
            .get(name)
            .and_then(|v| v.get("default").or_else(|| v.get(effective_mode)))
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("color").and_then(serde_json::Value::as_str))
            })
            .and_then(parse_hex_rgb)
            .unwrap_or(fallback)
    };
    let d = if effective_mode == "light" {
        crate::onboarding::iris_bloom_light()
    } else {
        crate::onboarding::iris_bloom_dark()
    };
    Some(ThemePalette {
        source_color: role("source_color", d.source_color),
        primary: role("primary", d.primary),
        on_primary: role("on_primary", d.on_primary),
        primary_container: role("primary_container", d.primary_container),
        on_primary_container: role("on_primary_container", d.on_primary_container),
        inverse_primary: role("inverse_primary", d.inverse_primary),
        secondary: role("secondary", d.secondary),
        on_secondary: role("on_secondary", d.on_secondary),
        secondary_container: role("secondary_container", d.secondary_container),
        on_secondary_container: role("on_secondary_container", d.on_secondary_container),
        tertiary: role("tertiary", d.tertiary),
        on_tertiary: role("on_tertiary", d.on_tertiary),
        tertiary_container: role("tertiary_container", d.tertiary_container),
        on_tertiary_container: role("on_tertiary_container", d.on_tertiary_container),
        error: role("error", d.error),
        on_error: role("on_error", d.on_error),
        error_container: role("error_container", d.error_container),
        on_error_container: role("on_error_container", d.on_error_container),
        surface: role("surface", d.surface),
        on_surface: role("on_surface", d.on_surface),
        surface_variant: role("surface_variant", d.surface_variant),
        on_surface_variant: role("on_surface_variant", d.on_surface_variant),
        surface_dim: role("surface_dim", d.surface_dim),
        surface_bright: role("surface_bright", d.surface_bright),
        surface_tint: role("surface_tint", d.surface_tint),
        surface_container_lowest: role("surface_container_lowest", d.surface_container_lowest),
        surface_container_low: role("surface_container_low", d.surface_container_low),
        surface_container: role("surface_container", d.surface_container),
        surface_container_high: role("surface_container_high", d.surface_container_high),
        surface_container_highest: role("surface_container_highest", d.surface_container_highest),
        outline: role("outline", d.outline),
        outline_variant: role("outline_variant", d.outline_variant),
        inverse_surface: role("inverse_surface", d.inverse_surface),
        inverse_on_surface: role("inverse_on_surface", d.inverse_on_surface),
        shadow: role("shadow", d.shadow),
        scrim: role("scrim", d.scrim),
    })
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
