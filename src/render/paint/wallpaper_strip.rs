// SPDX-License-Identifier: MPL-2.0
//! Cinematic 3D wallpaper picker engine (true perspective ray-plane cards via
//! `glint::render::Card3dItem`, concave theater tilt facing the hero wallpaper,
//! isotropic depth-of-field blur, directional gradient dimming, and vertical/
//! horizontal strip geometry helpers) shared by Settings and Launcher.

use std::sync::Arc;

use bwliss_shell::icons::IconAsset;
use glint::render::Card3dItem;

use super::{Rect, Rgba, Scene};

/// True 16:9 tile dimensions for the vertical wallpaper strip in Settings.
pub const VERTICAL_TILE_W_SETTINGS: f32 = 304.0;
pub const VERTICAL_TILE_H_SETTINGS: f32 = 171.0;
pub const VERTICAL_TILE_GAP: f32 = 16.0;
pub const VERTICAL_STRIP_H_SETTINGS: f32 = 448.0;
pub const VERTICAL_SCROLLBAR_MIN_THUMB: f32 = 36.0;

/// Total scrollable height for `count` vertically stacked tiles.
pub fn vertical_content_height(count: usize, tile_h: f32, gap: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    count as f32 * tile_h + count.saturating_sub(1) as f32 * gap
}

/// Max vertical scroll offset so both the first and last tiles can sit dead
/// center inside the picker viewport.
pub fn wallpaper_vertical_scroll_limit(count: usize, step: f32) -> f32 {
    count.saturating_sub(1) as f32 * step.max(0.0)
}

/// Vertical tile rect for `index` with index `0` centered at `scroll_y = 0`
/// and index `count - 1` centered at `scroll_y = wallpaper_vertical_scroll_limit`.
pub fn wallpaper_vertical_tile_rect(
    strip: Rect,
    index: usize,
    tile_w: f32,
    tile_h: f32,
    step: f32,
    scroll_y: f32,
) -> Rect {
    let cy = strip.cy() + index as f32 * step - scroll_y;
    Rect::new(strip.cx() - tile_w * 0.5, cy - tile_h * 0.5, tile_w, tile_h)
}

/// Computes the vertical scrollbar track rect placed cleanly along the far
/// right edge of the wallpaper viewport strip.
pub fn vertical_scrollbar_rect(strip: Rect, _tile_w: f32, track_w: f32) -> Rect {
    let x = (strip.right() - track_w - 8.0).max(strip.x + 4.0);
    Rect::new(x, strip.y + 8.0, track_w, (strip.h - 16.0).max(24.0))
}

/// Smoothstep helper (`0..=1`).
#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Computes the hero-vs-wing scale multiplier for a card at signed normalized
/// distance `norm_abs` (`0.0` = center hero, `1.0+` = receding flanking wings).
#[inline]
pub fn cover_card_scale(norm_abs: f32, vertical: bool) -> f32 {
    let d = norm_abs.clamp(0.0, 1.5);
    if vertical {
        let hero_boost = (1.0 - smoothstep(0.0, 0.72, d)) * 0.12;
        let shrink = smoothstep(0.18, 1.35, d) * 0.34;
        (1.0 + hero_boost - shrink).clamp(0.60, 1.12)
    } else {
        let hero_boost = (1.0 - smoothstep(0.0, 0.62, d)) * 0.24;
        let shrink = smoothstep(0.12, 1.30, d) * 0.42;
        (1.0 + hero_boost - shrink).clamp(0.56, 1.24)
    }
}

/// Computes the centred cover-crop UV rect `[u0, v0, u1, v1]` for an asset
/// inside a box of size `(box_w, box_h)`.
fn cover_uv(asset: &IconAsset, box_w: f32, box_h: f32) -> [f32; 4] {
    let aw = asset.width as f32;
    let ah = asset.height as f32;
    if aw <= 0.0 || ah <= 0.0 || box_w <= 0.0 || box_h <= 0.0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let box_aspect = box_w / box_h;
    let asset_aspect = aw / ah;
    if asset_aspect > box_aspect {
        let u_w = box_aspect / asset_aspect;
        let u0 = (1.0 - u_w) * 0.5;
        [u0, 0.0, u0 + u_w, 1.0]
    } else {
        let v_h = asset_aspect / box_aspect;
        let v0 = (1.0 - v_h) * 0.5;
        [0.0, v0, 1.0, v0 + v_h]
    }
}

/// Optional visual extras passed to [`paint_3d_cover_card_ex`].
#[derive(Clone, Copy, Debug)]
pub struct CoverCardStyle {
    /// Shared stage vanishing point `[x, y]` (logical px).
    pub camera: Option<[f32; 2]>,
    /// Analytical border width following the 3D card silhouette.
    pub border_width: f32,
    /// Analytical border color.
    pub border_color: Rgba,
    /// Hover/press veil blended directly on the 3D card face.
    pub overlay: Rgba,
    /// Accent/light-spill color for the inner facing edge rim glow.
    pub rim_color: [f32; 3],
    /// Extra blur override in logical px (`None` = depth-derived automatic blur).
    pub blur_override: Option<f32>,
}

impl Default for CoverCardStyle {
    fn default() -> Self {
        Self {
            camera: None,
            border_width: 0.0,
            border_color: [0.0; 4],
            overlay: [0.0; 4],
            rim_color: [0.95, 0.96, 1.0],
            blur_override: None,
        }
    }
}

/// Paints a single wallpaper card through the true-perspective 3D pipeline
/// (`Card3dItem`). Off-center wings curve inward to face the hero wallpaper
/// (concave amphitheater), shrink, blur smoothly, desaturate slightly, and dim
/// with a directional gradient from the near edge toward the far outer edge.
#[allow(clippy::too_many_arguments)]
pub fn paint_3d_cover_card_ex(
    scene: &mut Scene,
    rect: Rect,
    radius: f32,
    asset: Arc<IconAsset>,
    norm_signed: f32,
    vertical: bool,
    opacity: f32,
    base_darken: f32,
    clip: Option<Rect>,
    style: CoverCardStyle,
) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.01 || rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let abs_d = norm_signed.abs().clamp(0.0, 1.5);
    let sign = if norm_signed < 0.0 { -1.0 } else { 1.0 };
    let tilt_ramp = smoothstep(0.02, 0.34, abs_d);
    let tilt_curve = (abs_d.min(1.15) / 1.15).powf(0.82);

    // Concave theater tilt: left/top wings rotate positively so their normal
    // faces inward toward the centered wallpaper (+X / +Y) and viewer (-Z).
    let (rot_x, rot_y, grad_dir) = if abs_d < 0.02 {
        (0.0, 0.0, 0.0)
    } else if vertical {
        let pitch = -sign * (0.16 + 0.44 * tilt_curve) * tilt_ramp;
        (pitch.clamp(-0.62, 0.62), 0.0, if sign < 0.0 { -2.0 } else { 2.0 })
    } else {
        let yaw = -sign * (0.18 + 0.48 * tilt_curve) * tilt_ramp;
        (0.0, yaw.clamp(-0.68, 0.68), if sign < 0.0 { -1.0 } else { 1.0 })
    };

    // Recede off-center cards in depth so the hero floats cleanly forward.
    let z = smoothstep(0.0, 1.25, abs_d) * 110.0;
    let focal = (if vertical { rect.h } else { rect.w } * 3.4).max(680.0);
    let camera = style.camera.unwrap_or([rect.cx(), rect.cy()]);
    let crop = cover_uv(&asset, rect.w, rect.h);

    let auto_blur = if abs_d <= 0.14 {
        0.0
    } else {
        ((abs_d - 0.14) / 1.1).clamp(0.0, 1.25).powf(0.88) * 6.2
    };
    let blur = style.blur_override.unwrap_or(auto_blur).max(0.0);

    let base_darken = base_darken.clamp(0.0, 0.72);
    let dim_near = (base_darken * 0.6 + smoothstep(0.10, 1.2, abs_d) * 0.18).clamp(0.0, 0.65);
    let dim_far = (base_darken + smoothstep(0.05, 1.15, abs_d) * 0.56).clamp(dim_near, 0.84);
    let desat = smoothstep(0.15, 1.25, abs_d) * 0.56;
    let sheen = if abs_d < 0.05 {
        0.32
    } else {
        0.30 + 0.52 * smoothstep(0.05, 0.85, abs_d)
    };
    let shadow_alpha = if abs_d < 0.12 { 0.58 } else { 0.44 };
    let shadow_blur = if abs_d < 0.12 { 20.0 } else { 14.0 };
    let shadow_offset_y = if abs_d < 0.12 { 10.0 } else { 6.0 };

    scene.card3d(Card3dItem {
        center: [rect.cx(), rect.cy(), z],
        size: [rect.w, rect.h],
        camera,
        focal,
        rot_x,
        rot_y,
        radius: radius.min(rect.w.min(rect.h) * 0.5).max(0.0),
        asset,
        crop: Some(crop),
        alpha: opacity,
        blur,
        dim_near,
        dim_far,
        grad_dir,
        desat,
        sheen,
        shadow_alpha,
        shadow_blur,
        shadow_offset_y,
        border_width: style.border_width,
        border_color: style.border_color,
        rim_color: style.rim_color,
        overlay: style.overlay,
        clip: clip.map(|c| [c.x, c.y, c.w, c.h]),
    });
}

/// Convenience wrapper for callers that don't specify borders/overlays/camera.
#[allow(clippy::too_many_arguments)]
pub fn paint_3d_cover_card(
    scene: &mut Scene,
    rect: Rect,
    radius: f32,
    asset: Arc<IconAsset>,
    norm_signed: f32,
    vertical: bool,
    opacity: f32,
    base_darken: f32,
    clip: Option<Rect>,
) {
    paint_3d_cover_card_ex(
        scene,
        rect,
        radius,
        asset,
        norm_signed,
        vertical,
        opacity,
        base_darken,
        clip,
        CoverCardStyle::default(),
    );
}
