//! Maps Lucidshot draw lists onto Bwliss scene primitives.
// SPDX-License-Identifier: LicenseRef-Unknown

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use bwliss_shell::screenshot::{
    FrozenImage, OverlayScene, OverlayState, Point, ShotDrawItem, ShotTextAnchor, ShotTextFamily,
};

use crate::render::{with_alpha, FontFamily, RectItem, Scene, TextAnchor};

fn cached_image_asset(source: &str) -> Option<Arc<bwliss_shell::icons::IconAsset>> {
    static CACHE: OnceLock<
        Mutex<HashMap<(String, u64, u64), Arc<bwliss_shell::icons::IconAsset>>>,
    > = OnceLock::new();
    let path = std::path::Path::new(source);
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let key = (source.to_owned(), modified, meta.len());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(asset) = map.get(&key) {
            return Some(Arc::clone(asset));
        }
    }
    let bytes = std::fs::read(path).ok()?;
    // Icon-sized decode (the raster decoder caps at 512). This path only
    // serves thumbnails and pins now: the frozen frame bypasses the icon
    // atlas entirely (see `overlay_scene`), so it is never shrunk to this.
    let asset = Arc::new(bwliss_shell::icons::decode_raster_asset(&bytes, 512).ok()?);
    if let Ok(mut map) = cache.lock() {
        if map.len() > 16 {
            map.clear();
        }
        map.insert(key, Arc::clone(&asset));
    }
    Some(asset)
}

pub fn frozen_pixels(image: &FrozenImage) -> Cow<'_, [u8]> {
    if image.pixels.chunks_exact(4).all(|px| px[3] == 255) {
        return Cow::Borrowed(&image.pixels);
    }
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for chunk in image.pixels.chunks_exact(4) {
        let alpha = f32::from(chunk[3]) / 255.0;
        for channel in &chunk[..3] {
            pixels.push((f32::from(*channel) * alpha).round() as u8);
        }
        pixels.push(chunk[3]);
    }
    Cow::Owned(pixels)
}

/// Where the target's frozen backdrop texture belongs, in logical pixels:
/// the rect plus corner radius from the frozen-frame draw item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropPlacement {
    pub rect: [f32; 4],
    pub radius: f32,
}

/// Maps the overlay draw list to a scene, keeping the frozen frame out of
/// the icon atlas. The target owns the backdrop at capture resolution
/// (see `Renderer::set_backdrop`), so the frozen `Image` item is reported
/// as a [`BackdropPlacement`] instead of being decoded through the icon
/// decoder, which caps raster assets at 512px and left the whole screen
/// upscaled and pixelated. In the markup preview the placement is the
/// centred selection, and the full-screen dim/shadow rects that precede
/// the image in the draw list — drawn under the backdrop by the renderer,
/// so they could no longer sit over it — are clipped to the area outside
/// the selection first.
pub fn overlay_scene(overlay: &OverlayScene, state: &OverlayState) -> (Scene, BackdropPlacement) {
    let frozen_source = state.frozen_path.to_string_lossy();
    let frozen_index = overlay.items.iter().position(|item| {
        matches!(item, ShotDrawItem::Image { source, .. } if source == frozen_source.as_ref())
    });
    let placement = match frozen_index.and_then(|index| overlay.items.get(index)) {
        Some(ShotDrawItem::Image {
            x, y, w, h, radius, ..
        }) => BackdropPlacement {
            rect: [*x, *y, *w, *h],
            radius: *radius,
        },
        _ if state.preview && state.selection.w > 0.0 && state.selection.h > 0.0 => {
            BackdropPlacement {
                rect: [
                    state.selection.x,
                    state.selection.y,
                    state.selection.w,
                    state.selection.h,
                ],
                radius: 0.0,
            }
        }
        _ => BackdropPlacement {
            rect: [0.0, 0.0, state.viewport_width, state.viewport_height],
            radius: 0.0,
        },
    };

    let vw = state.viewport_width;
    let vh = state.viewport_height;
    let sel = state.selection;
    let mut items = Vec::with_capacity(overlay.items.len());
    for (index, item) in overlay.items.iter().enumerate() {
        if Some(index) == frozen_index {
            continue;
        }
        if state.preview && sel.w > 0.0 && sel.h > 0.0 && frozen_index.is_some_and(|f| index < f) {
            if let ShotDrawItem::Rect {
                x, y, w, h, fill, ..
            } = item
            {
                let covers_viewport = *x <= 0.0 && *y <= 0.0 && *x + *w >= vw && *y + *h >= vh;
                let is_shadow =
                    *x == sel.x && *w == sel.w && *h == sel.h && *y > sel.y && *y < sel.y + sel.h;
                if covers_viewport {
                    let bottom = sel.y + sel.h;
                    let strips = [
                        (0.0, 0.0, vw, sel.y),
                        (0.0, bottom, vw, vh - bottom),
                        (0.0, sel.y, sel.x, sel.h),
                        (sel.x + sel.w, sel.y, vw - (sel.x + sel.w), sel.h),
                    ];
                    for (sx, sy, sw, sh) in strips {
                        if sw > 0.0 && sh > 0.0 {
                            items.push(ShotDrawItem::Rect {
                                x: sx,
                                y: sy,
                                w: sw,
                                h: sh,
                                radii: [0.0; 4],
                                fill: *fill,
                                border: None,
                            });
                        }
                    }
                    continue;
                }
                if is_shadow {
                    // Only the sliver below the picture stays outside it.
                    let top = sel.y + sel.h;
                    let bottom = *y + *h;
                    if bottom > top && *w > 0.0 {
                        items.push(ShotDrawItem::Rect {
                            x: *x,
                            y: top,
                            w: *w,
                            h: bottom - top,
                            radii: [0.0; 4],
                            fill: *fill,
                            border: None,
                        });
                    }
                    continue;
                }
            }
        }
        items.push(item.clone());
    }
    (shot_items_scene(&items), placement)
}

/// Maps a bare shot draw list (recording HUD, pin board, indicator) into a
/// transparent Bwliss scene without touching the frozen backdrop.
pub fn shot_items_scene(items: &[ShotDrawItem]) -> Scene {
    shot_items_scene_inner(items, false)
}

/// Paint a shot card, whose polyline is the lifetime indicator.
pub fn shot_card_items_scene(items: &[ShotDrawItem]) -> Scene {
    shot_items_scene_inner(items, true)
}

fn shot_items_scene_inner(items: &[ShotDrawItem], shot_card: bool) -> Scene {
    let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
    for item in items {
        match item {
            ShotDrawItem::Image {
                x,
                y,
                w,
                h,
                source,
                alpha,
                radius,
            } => {
                if *w > 0.0 && *h > 0.0 && *alpha > 0.0 {
                    if let Some(asset) = cached_image_asset(source) {
                        scene.image_rounded(*x, *y, *w, *h, *radius, asset, *alpha);
                        // Lucid's ShotCard still uses PreserveAspectCrop:
                        // its thumb box height is clamped, so sampling
                        // the whole asset would stretch the capture.
                        scene.cover_crop_last_image();
                    }
                }
            }
            ShotDrawItem::Rect {
                x,
                y,
                w,
                h,
                radii,
                fill,
                border,
            } => {
                if *w <= 0.0 || *h <= 0.0 {
                    continue;
                }
                let border = border.map(|(width, color)| (width, color));
                if fill[3] > 0.0 || border.is_some_and(|(_, color)| color[3] > 0.0) {
                    scene.rects.push(RectItem {
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                        radii: *radii,
                        fill: *fill,
                        border,
                        mask: Default::default(),
                    });
                }
            }
            ShotDrawItem::Text {
                x,
                y,
                text,
                size,
                weight,
                color,
                family,
                anchor,
            } => {
                let family = match family {
                    ShotTextFamily::Sans => FontFamily::Sans,
                    ShotTextFamily::Mono => FontFamily::Mono,
                    ShotTextFamily::Icons => FontFamily::Icons,
                };
                let anchor = match anchor {
                    ShotTextAnchor::Start => TextAnchor::Start,
                    ShotTextAnchor::Center => TextAnchor::Center,
                    ShotTextAnchor::End => TextAnchor::End,
                };
                match anchor {
                    TextAnchor::Start => {
                        scene.text(*x, *y, text.clone(), *size, *weight, *color, family);
                    }
                    anchor => {
                        scene.text_anchored(
                            *x,
                            *y,
                            text.clone(),
                            *size,
                            *weight,
                            *color,
                            family,
                            anchor,
                        );
                    }
                }
            }
            ShotDrawItem::Icon {
                name,
                x,
                y,
                size,
                color,
                alpha,
                fill,
            } => {
                // Producers pass the em-box top (centre − size/2); that is
                // libglint's Icons-family convention too (glyphs are
                // centred in the em — see render::TextItem), so pass it
                // through unchanged. Vertical centring of Material
                // Symbols is owned by libglint's symbol path, shared by
                // every consumer.
                scene.text_anchored(
                    *x + *size * 0.5,
                    *y,
                    name.clone(),
                    *size,
                    400,
                    with_alpha(*color, color[3] * alpha),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(*fill);
            }
            ShotDrawItem::Polyline {
                paths,
                width,
                color,
            } => {
                if !shot_card
                    || paths.len() != 1
                    || paths[0].len() != 49
                    || !push_smooth_ring(&mut scene, &paths[0], *width, *color)
                {
                    push_polyline(&mut scene, paths, *width, *color);
                }
            }
        }
    }
    scene
}

// Shot-card lifetime rings use 48 segments. Draw one continuous outline so
// translucent, antialiased edges are composited once instead of overlapping
// dozens of circular stamps.
fn push_smooth_ring(scene: &mut Scene, path: &[Point], width: f32, color: [f32; 4]) -> bool {
    use bwliss_shell::shapes::{Cubic, ShapeGeometry};
    if !width.is_finite()
        || width <= 0.0
        || !color.iter().all(|v| v.is_finite())
        || path.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return false;
    }
    let mut left = Vec::with_capacity(path.len());
    let mut right = Vec::with_capacity(path.len());
    for (i, p) in path.iter().enumerate() {
        let a = path[i.saturating_sub(1)];
        let b = path[(i + 1).min(path.len() - 1)];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy);
        if len < 0.00001 {
            return false;
        }
        let (nx, ny) = (-dy / len * width * 0.5, dx / len * width * 0.5);
        left.push([p.x + nx, p.y + ny]);
        right.push([p.x - nx, p.y - ny]);
    }
    right.reverse();
    left.extend(right);
    let min_x = left.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
    let min_y = left.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let w = left.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max) - min_x;
    let h = left.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max) - min_y;
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let points: Vec<_> = left
        .iter()
        .map(|p| [(p[0] - min_x) / w, (p[1] - min_y) / h])
        .collect();
    let cubics = (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            Cubic::straight_line(a[0], a[1], b[0], b[1])
        })
        .collect();
    scene.shape_outline(
        min_x,
        min_y,
        w,
        h,
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5])),
        color,
    );
    true
}

fn push_polyline(scene: &mut Scene, paths: &[Vec<Point>], width: f32, color: [f32; 4]) {
    if !color.iter().all(|value| value.is_finite()) || color[3] <= 0.0 {
        return;
    }
    let width = if width.is_finite() {
        width.max(0.5)
    } else {
        1.0
    };
    let radius = width * 0.5;
    let step = (width * 0.45).max(1.25);
    let mut push_dot = |x: f32, y: f32| {
        if x.is_finite() && y.is_finite() {
            scene.rects.push(RectItem {
                x: x - radius,
                y: y - radius,
                w: width,
                h: width,
                radii: [radius; 4],
                fill: color,
                border: None,
                mask: Default::default(),
            });
        }
    };
    for path in paths {
        if path.is_empty() {
            continue;
        }
        if path.len() == 1 {
            push_dot(path[0].x, path[0].y);
            continue;
        }
        for pair in path.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let length = dx.hypot(dy);
            if !length.is_finite() {
                continue;
            }
            let steps = ((length / step).ceil() as usize).clamp(1, 4096);
            for index in 0..=steps {
                let t = index as f32 / steps as f32;
                push_dot(a.x + dx * t, a.y + dy * t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::look::LookConfig;
    use bwliss_shell::screenshot::{
        build_overlay_scene, compute_layout, OverlayScene, OverlayState, Point,
    };
    use bwliss_shell::theme::ThemePalette;
    use std::path::Path;

    #[test]
    fn shot_card_ring_is_a_single_antialiased_outline() {
        let path: Vec<_> = (0..=48)
            .map(|i| {
                let angle = std::f32::consts::TAU * 0.8 * i as f32 / 48.0;
                Point {
                    x: 20.0 + 12.0 * angle.cos(),
                    y: 20.0 + 12.0 * angle.sin(),
                }
            })
            .collect();
        let scene = shot_card_items_scene(&[ShotDrawItem::Polyline {
            paths: vec![path],
            width: 3.0,
            color: [1.0, 1.0, 1.0, 0.85],
        }]);
        assert_eq!(scene.shapes.len(), 1);
        assert!(scene.rects.is_empty());
    }

    #[test]
    fn shot_icon_fill_maps_to_material_fill_axis() {
        let scene = shot_items_scene(&[ShotDrawItem::Icon {
            name: "draw".to_owned(),
            x: 0.0,
            y: 0.0,
            size: 24.0,
            color: [1.0; 4],
            alpha: 1.0,
            fill: 0.37,
        }]);
        let icon = scene.texts.last().unwrap();
        assert_eq!(icon.text, "draw");
        assert!((icon.icon_fill.unwrap() - 0.37).abs() < 1e-5);
        assert!(!icon.symbol_filled);
    }

    #[test]
    fn frozen_pixels_premultiply_and_overlay_maps_all_items() {
        let image = FrozenImage::from_rgba(2, 1, vec![200, 100, 50, 128, 0, 0, 0, 0]).unwrap();
        assert_eq!(&*frozen_pixels(&image), &[100, 50, 25, 128, 0, 0, 0, 0]);
        let state = OverlayState::new(Path::new("/tmp/frame.png"), 2, 1, 960.0, 600.0);
        let lookup = LookConfig::default();
        let palette = ThemePalette::default();
        let overlay = build_overlay_scene(&state, &palette, &lookup);
        let (scene, placement) = overlay_scene(&overlay, &state);
        // The frozen frame is the target backdrop, never an atlas image:
        // full-viewport placement at the capture's logical size.
        assert_eq!(
            placement,
            BackdropPlacement {
                rect: [0.0, 0.0, 960.0, 600.0],
                radius: 0.0,
            }
        );
        assert_eq!(scene.clear, [0.0; 4]);
        assert!(!scene.rects.is_empty());
        assert!(scene.images.is_empty());
        assert!(scene
            .rects
            .iter()
            .any(|rect| rect.x <= 0.0 && rect.y <= 0.0 && rect.w >= 959.5 && rect.h >= 599.5));
        assert!(!scene.texts.is_empty());
        assert!(!scene
            .texts
            .iter()
            .all(|text| text.family == FontFamily::Sans));
        let opaque = FrozenImage::from_rgba(1, 1, vec![10, 20, 30, 255]).unwrap();
        assert!(matches!(frozen_pixels(&opaque), Cow::Borrowed(_)));
    }

    #[test]
    fn polyline_items_become_stamped_rects() {
        let state = OverlayState::new(Path::new("/tmp/frame.png"), 2, 1, 2.0, 1.0);
        let look = LookConfig::default();
        let layout = compute_layout(&state, &look);
        let overlay = OverlayScene {
            clear: [0.0; 4],
            items: vec![ShotDrawItem::Polyline {
                paths: vec![vec![Point { x: 2.0, y: 3.0 }, Point { x: 40.0, y: 3.0 }]],
                width: 4.0,
                color: [1.0, 0.0, 0.0, 1.0],
            }],
            layout,
        };
        let (scene, placement) = overlay_scene(&overlay, &state);
        // No frozen item: placement falls back to the full viewport.
        assert_eq!(placement.rect, [0.0, 0.0, 2.0, 1.0]);
        assert!(scene.rects.len() >= 10);
        assert!(scene.shapes.is_empty());
        assert!(scene.images.is_empty());
        let last = scene.rects.last().unwrap();
        assert!((last.fill[0] - 1.0).abs() < 1e-6);
        assert!((last.fill[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn frozen_frame_with_real_file_never_becomes_an_atlas_image() {
        // A real, decodable freeze file at the state's frozen path must
        // still not reach the icon atlas: the target backdrop owns it at
        // capture resolution. (Through the atlas it was capped at 512px
        // and upscaled over the whole screen.)
        let path =
            std::env::temp_dir().join(format!("bwliss-shot-view-test-{}.png", std::process::id()));
        let pixels = vec![200u8, 120, 40, 255].repeat(64 * 36);
        FrozenImage::from_rgba(64, 36, pixels)
            .unwrap()
            .write_png(&path)
            .unwrap();
        let state = OverlayState::new(&path, 64, 36, 1280.0, 720.0);
        let lookup = LookConfig::default();
        let palette = ThemePalette::default();
        let overlay = build_overlay_scene(&state, &palette, &lookup);
        let (scene, placement) = overlay_scene(&overlay, &state);
        let _ = std::fs::remove_file(&path);
        assert!(scene.images.is_empty());
        assert_eq!(placement.rect, [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(placement.radius, 0.0);
    }

    #[test]
    fn preview_placement_is_the_selection_and_dim_is_clipped_outside_it() {
        let lookup = LookConfig::default();
        let palette = ThemePalette::default();
        let mut state = OverlayState::new("/tmp/shot.png", 800, 400, 1280.0, 800.0);
        state.preview = true;
        state.markup = true;
        state.phase = bwliss_shell::screenshot::OverlayPhase::Selected;
        state.selection = bwliss_shell::screenshot::Selection {
            x: 240.0,
            y: 120.0,
            w: 800.0,
            h: 400.0,
        };
        let overlay = build_overlay_scene(&state, &palette, &lookup);
        let (scene, placement) = overlay_scene(&overlay, &state);

        // The backdrop texture is placed exactly on the centred picture,
        // with the draw list's corner radius.
        assert_eq!(placement.rect, [240.0, 120.0, 800.0, 400.0]);
        assert_eq!(placement.radius, lookup.rad(16.0).max(8.0));
        assert!(scene.images.is_empty());

        // The dim rect now surrounds the picture instead of covering it,
        // and the offset shadow survives only as the strip below it.
        let has_rect = |x: f32, y: f32, w: f32, h: f32| {
            scene
                .rects
                .iter()
                .any(|rect| rect.x == x && rect.y == y && rect.w == w && rect.h == h)
        };
        assert!(has_rect(0.0, 0.0, 1280.0, 120.0));
        assert!(has_rect(0.0, 520.0, 1280.0, 280.0));
        assert!(has_rect(0.0, 120.0, 240.0, 400.0));
        assert!(has_rect(1040.0, 120.0, 240.0, 400.0));
        let shadow_drop = lookup.dp(6.0);
        assert!(scene.rects.iter().any(|rect| rect.x == 240.0
            && rect.y == 520.0
            && rect.w == 800.0
            && (rect.h - shadow_drop).abs() < 0.01));
        assert!(!scene.rects.iter().any(|rect| rect.x == 240.0
            && (rect.y - (120.0 + shadow_drop)).abs() < 0.01
            && rect.w == 800.0
            && rect.h == 400.0));
    }
}
