// SPDX-License-Identifier: MPL-2.0
//! Optional visual-proof PNG writer (set BWLISS_PROOF_DIR to.

use super::paint_test_support::*;
use super::*;
use crate::render::Renderer;
use std::path::PathBuf;

fn thumbnail(top: [u8; 3], bottom: [u8; 3], accent: [u8; 3]) -> Arc<IconAsset> {
    let (w, h) = (480u32, 270u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let t = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let mut rgb = [
                (top[0] as f32 + (bottom[0] as f32 - top[0] as f32) * t) as u8,
                (top[1] as f32 + (bottom[1] as f32 - top[1] as f32) * t) as u8,
                (top[2] as f32 + (bottom[2] as f32 - top[2] as f32) * t) as u8,
            ];
            let bar = (x / 48) % 2 == 0 && (y > 64 && y < 190);
            if bar {
                rgb = accent;
            }
            let off = ((y * w + x) * 4) as usize;
            pixels[off] = rgb[0];
            pixels[off + 1] = rgb[1];
            pixels[off + 2] = rgb[2];
            pixels[off + 3] = 255;
        }
    }
    Arc::new(IconAsset::from_premultiplied_rgba(w, h, pixels).expect("thumbnail asset"))
}

fn save_crop(image: &crate::render::RenderedImage, rect: Rect, scale: u32, path: PathBuf) {
    let img = match image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) {
        Some(img) => img,
        None => return,
    };
    let x0 = rect.x.floor().max(0.0) as u32;
    let y0 = rect.y.floor().max(0.0) as u32;
    let x1 = (rect.right().ceil() as u32).min(image.width);
    let y1 = (rect.bottom().ceil() as u32).min(image.height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let crop = image::imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image();
    let scaled = image::imageops::resize(
        &crop,
        crop.width() * scale,
        crop.height() * scale,
        image::imageops::FilterType::Nearest,
    );
    let _ = scaled.save(path);
}

#[test]
fn write_visual_proofs_when_requested() {
    let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match Renderer::new_embedded() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip proof capture: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    let look = live_look_with_style("full");
    let theme = ThemePalette::default();

    let mut bar = sample_bar(1280.0, false);
    bar.hover = Some(BarHit::Workspaces);
    bar.status.audio = Some(BarAudio::Low);
    bar.status.audio_percent = Some(40);
    bar.status.network_connected = Some(true);
    bar.status.network_signal = Some(100);
    bar.keyboard_layout = Some("US".to_owned());
    bar.clock = Some(BarClock {
        hour: "5".to_owned(),
        minute: "23".to_owned(),
        ..BarClock::default()
    });
    let anim = BarAnim::snap_with_look(&bar, &look);
    let scene = bar_scene_animated_with_look(&bar, &theme, &anim, &look);
    let layout = full_bar_layout_animated(&bar, &look, &anim);
    let bar_image = renderer
        .render_to_image(&scene, 1280, 80)
        .expect("bar offscreen render");
    let _ = bar_image.save_png(dir.join("bar-workspace-volume-full.png"));
    if let Some(ws) = layout.workspaces {
        let crop = Rect {
            x: ws.x - 4.0,
            y: ws.y - 8.0,
            w: ws.w + 8.0,
            h: ws.h + 16.0,
        };
        save_crop(
            &bar_image,
            crop,
            5,
            dir.join("workspace-hover-numbers-5x.png"),
        );
    }
    let volume_group = layout
        .system_parts
        .iter()
        .find(|part| matches!(part.kind, SystemPartKind::Volume { .. }))
        .map(|part| part.group);
    if let Some(group) = volume_group {
        let crop = Rect {
            x: group.x - 4.0,
            y: group.y - 4.0,
            w: group.w + 8.0,
            h: group.h + 8.0,
        };
        save_crop(&bar_image, crop, 8, dir.join("volume-icon-40-8x.png"));
    }

    let mut preview = DockPreviewModel {
        width: 960.0,
        height: 540.0,
        app_name: "Files".to_owned(),
        app_icon: None,
        cards: vec![
            DockPreviewCard {
                window_id: 1,
                title: "Preview Alpha".to_owned(),
                workspace: Some(1),
                focused: true,
                minimized: false,
                thumbnail: Some(thumbnail([32, 74, 120], [18, 32, 58], [250, 190, 90])),
            },
            DockPreviewCard {
                window_id: 2,
                title: "Beta document preview".to_owned(),
                workspace: Some(2),
                focused: false,
                minimized: false,
                thumbnail: Some(thumbnail([88, 46, 110], [34, 20, 54], [240, 140, 170])),
            },
            DockPreviewCard {
                window_id: 3,
                title: "Gamma — no thumbnail fallback".to_owned(),
                workspace: Some(3),
                focused: false,
                minimized: true,
                thumbnail: None,
            },
        ],
        anchor_x: 480.0,
        dock_top: 510.0,
        hover: Some(0),
        close_hover: None,
        pressed: None,
    };
    let preview_scene = dock_preview_scene(&preview, &theme, &look, 1.0, 1.0);
    let mut composed = Scene::new([0.10, 0.09, 0.11, 1.0]);
    composed.append_transformed(&preview_scene, (0.0, 0.0), 1.0);
    let image = renderer
        .render_to_image(&composed, 960, 540)
        .expect("preview offscreen render");
    let _ = image.save_png(dir.join("dock-preview-hover.png"));

    preview.hover = Some(1);
    preview.close_hover = Some(1);
    preview.pressed = Some(DockPreviewHit::Close(1));
    let preview_scene = dock_preview_scene(&preview, &theme, &look, 1.0, 1.0);
    let mut composed = Scene::new([0.10, 0.09, 0.11, 1.0]);
    composed.append_transformed(&preview_scene, (0.0, 0.0), 1.0);
    let image = renderer
        .render_to_image(&composed, 960, 540)
        .expect("preview close-hover offscreen render");
    let _ = image.save_png(dir.join("dock-preview-close-hover.png"));
}

#[test]
fn write_easing_editor_proofs_when_requested() {
    let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match Renderer::new_embedded() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip easing proof capture: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    let theme = ThemePalette::default();
    let look = LookConfig::default();
    let c = |rgb, a| glint::widgets::rgba(rgb, a);

    for (name, t) in [
        ("000", 0.0f32),
        ("025", 0.25),
        ("050", 0.5),
        ("075", 0.75),
        ("100", 1.0),
    ] {
        let mut scene = Scene::new([0.08, 0.07, 0.09, 1.0]);
        glint::motion_editors::paint_curve_editor(
            &mut scene,
            &glint::motion_editors::CurveEditorSpec {
                rect: Rect::new(10.0, 10.0, 660.0, 200.0),
                value: glint::motion::CubicBezier::new(0.05, 0.9, 0.1, 1.12),
                panel: c(theme.surface_container_highest, 1.0),
                curve: c(theme.primary, 1.0),
                handle: c(theme.primary, 1.0),
                grid: c(theme.outline_variant, 0.6),
                track: c(theme.surface_container_highest, 1.0),
                preview: c(theme.primary, 1.0),
                on_preview: c(theme.on_primary, 1.0),
                chip_idle: c(theme.surface_container_high, 1.0),
                ink: c(theme.on_surface, 1.0),
                preview_t: t,
                active_handle: None,
                hover_handle: None,
                enabled: true,
                _marker: std::marker::PhantomData,
            },
        );
        glint::motion_editors::paint_spring_editor(
            &mut scene,
            &glint::motion_editors::SpringEditorSpec {
                rect: Rect::new(10.0, 220.0, 660.0, 200.0),
                params: glint::motion::SpringParams::new(190.0, 21.0, 1.0),
                panel: c(theme.surface_container_highest, 1.0),
                curve: c(theme.primary, 1.0),
                grid: c(theme.outline_variant, 0.6),
                track: c(theme.surface_container_highest, 1.0),
                preview: c(theme.primary, 1.0),
                on_preview: c(theme.on_primary, 1.0),
                chip_idle: c(theme.surface_container_high, 1.0),
                ink: c(theme.on_surface, 1.0),
                preview_t: t,
                enabled: true,
                _marker: std::marker::PhantomData,
            },
        );
        let image = renderer
            .render_to_image(&scene, 680, 430)
            .expect("easing editor offscreen render");
        let _ = image.save_png(dir.join(format!("easing-editors-{name}.png")));
    }

    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Windows;
    model.width = 1180.0;
    model.height = 800.0;
    model.pref_extra.insert(
        "animOpenEasing".into(),
        serde_json::Value::String("curve:0.05,0.9,0.1,1.12".into()),
    );
    model.pref_extra.insert(
        "animCloseEasing".into(),
        serde_json::Value::String("spring:190,21,1".into()),
    );
    model.pref_extra.insert(
        "windowDimInactive".into(),
        serde_json::Value::Bool(true),
    );
    model.pref_extra.insert(
        "windowDimAmount".into(),
        serde_json::json!(0.55),
    );
    for (name, anim_t, scroll) in [("rest", 1.0f32, 1150.0), ("mid", 0.45, 2350.0)] {
        let mut anim = SettingsAnim::snap(&model);
        anim.easing_preview_t = anim_t;
        let (base, content, chrome, _, _) =
            settings_scene_layers(&model, &theme, &anim, &look, true, scroll);
        let mut composed = Scene::new([0.08, 0.07, 0.09, 1.0]);
        composed.append_transformed(&base, (0.0, 0.0), 1.0);
        composed.append_transformed(&content, (0.0, 0.0), 1.0);
        composed.append_transformed(&chrome, (0.0, 0.0), 1.0);
        let image = renderer
            .render_to_image(&composed, 1180, 800)
            .expect("settings windows page offscreen render");
        let _ = image.save_png(dir.join(format!("settings-windows-easing-{name}.png")));
    }
}

#[test]
fn write_settings_overhaul_proofs_when_requested() {
    let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match Renderer::new_embedded() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip settings proof capture: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    let theme = ThemePalette::default();
    let look = LookConfig::default();

    for (slug, page, scroll) in [
        ("appearance", SettingsPage::Appearance, 0.0f32),
        ("bar", SettingsPage::Bar, 0.0),
        ("bar-scrolled", SettingsPage::Bar, 520.0),
        ("bar-shape", SettingsPage::Bar, 2200.0),
        ("windows", SettingsPage::Windows, 0.0),
        ("power", SettingsPage::Power, 0.0),
        ("displays", SettingsPage::Monitors, 0.0),
        ("displays-scrolled", SettingsPage::Monitors, 620.0),
        ("keybinds", SettingsPage::Keybinds, 0.0),
    ] {
        let mut model = SettingsModel::new("adapter".to_owned());
        model.page = page;
        model.width = 1180.0;
        model.height = 800.0;
        model.user_display = "Miles".to_owned();
        model.user_subtitle = "Local account".to_owned();
        model.user_initials = "M".to_owned();
        if page_shows_status_strip(page) {
            model.status_cards = bwliss_shell::prefs_schema::system::info_cards(page.slug());
        }
        if page == SettingsPage::Monitors {
            use bwliss_shell::display::ScreenMode;
            use bwliss_shell::shell_prefs::{set_refresh_rows, RefreshRow};
            let mode = |refresh| ScreenMode { width: 2560, height: 1440, refresh };
            let modes = [59_951, 99_946, 119_998, 143_856, 164_954, 210_000, 239_970, 269_902].map(mode);
            set_refresh_rows(vec![RefreshRow::new("DP-3", modes[3], &modes, true)]);
            model.pref_extra.insert("refreshRate:DP-3".to_owned(), "143856".into());
        }
        if page == SettingsPage::Keybinds {
            let mut keybinds = KeybindsUiModel {
                binds: bwliss_shell::keybind_store::load(None),
                open: true,
                fold_t: 1.0,
                ..Default::default()
            };
            keybinds.animated_body_h = keybinds_ui::compute_natural_body_h(&keybinds, 832.0);
            model.keybinds = Some(keybinds);
        }
        let anim = SettingsAnim::snap(&model);
        let (base, content, chrome, _, _) =
            settings_scene_layers(&model, &theme, &anim, &look, true, scroll);
        let mut composed = Scene::new([0.08, 0.07, 0.09, 1.0]);
        composed.append_transformed(&base, (0.0, 0.0), 1.0);
        composed.append_transformed(&content, (0.0, 0.0), 1.0);
        composed.append_transformed(&chrome, (0.0, 0.0), 1.0);
        let image = renderer
            .render_to_image(&composed, 1180, 800)
            .expect("settings overhaul offscreen render");
        let _ = image.save_png(dir.join(format!("settings-{slug}.png")));
    }
}

#[test]
fn write_bar_customization_proofs_when_requested() {
    let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match Renderer::new_embedded() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip bar proof capture: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    for (name, style, position, radius) in [
        ("full-bottom", "full", "bottom", 18.0),
        ("island-square", "island", "top", 4.0),
        ("island-default", "island", "top", 18.0),
        ("notch-top", "notch", "top", 10.0),
        ("island-drag", "island", "top", 18.0),
    ] {
        let json = format!(
            "{{\"barStyle\":\"{style}\",\"barPosition\":\"{position}\",\"showApps\":true,\"showStart\":true,\"showPower\":true}}"
        );
        let look = LookConfig::from_json(json.as_bytes(), None);
        let mut model = live_full_model();
        model.corner_radius = radius;
        model.apps = ["Files", "Web", "Terminal", "Music", "Settings"]
            .iter()
            .enumerate()
            .map(|(index, app)| BarApp {
                name: (*app).to_owned(),
                icon: None,
                running: index < 3,
                focused: index == 1,
            })
            .collect();
        model.hover = Some(BarHit::App(2));
        if name == "island-drag" {
            let slots = full_bar_layout(&model, &look, 0.0, None).apps_slots;
            model.app_drag = Some(BarAppDrag {
                index: 2,
                x: slots[2].cx() + 11.0,
            });
        }
        let bar = bar_scene_animated_with_look(
            &model,
            &ThemePalette::default(),
            &BarAnim::snap_with_look(&model, &look),
            &look,
        );
        let mut scene = Scene::new([0.35, 0.4, 0.45, 1.0]);
        scene.append_transformed(&bar, (0.0, 0.0), 1.0);
        let height = bar_surface_metrics(&look).layer_height.ceil() as u32;
        let image = renderer
            .render_to_image(&scene, model.width as u32, height)
            .expect("bar customization offscreen render");
        let _ = image.save_png(dir.join(format!("bar-{name}.png")));
    }
}
