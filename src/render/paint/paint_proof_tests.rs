// SPDX-License-Identifier: LicenseRef-Unknown
//! Optional visual-proof PNG writer (set BWLISS_PROOF_DIR to enable).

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
