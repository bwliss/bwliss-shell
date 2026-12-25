// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared wallpaper picker widget (3D CoverFlow perspective tilt, proper 16:9
//! framing, and horizontal/vertical strip & scrollbar helpers) used by both
//! Settings and Launcher.

use std::sync::Arc;

use bwliss_shell::icons::IconAsset;

use super::{Rect, Scene};

/// True 16:9 tile dimensions for the vertical wallpaper strip in Settings.
/// Three complete tiles fit comfortably inside `VERTICAL_STRIP_H_SETTINGS`.
pub const VERTICAL_TILE_W_SETTINGS: f32 = 248.0;
pub const VERTICAL_TILE_H_SETTINGS: f32 = 139.0;
pub const VERTICAL_TILE_GAP: f32 = 12.0;
pub const VERTICAL_STRIP_H_SETTINGS: f32 =
    VERTICAL_TILE_H_SETTINGS * 3.0 + VERTICAL_TILE_GAP * 2.0 + 18.0;
pub const VERTICAL_SCROLLBAR_MIN_THUMB: f32 = 36.0;

/// Total scrollable height for `count` vertically stacked tiles.
pub fn vertical_content_height(count: usize, tile_h: f32, gap: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    count as f32 * tile_h + count.saturating_sub(1) as f32 * gap
}

/// Computes the vertical scrollbar track rect placed cleanly right beside the
/// centered wallpaper column rather than stranded at the far edge of the pane.
pub fn vertical_scrollbar_rect(strip: Rect, tile_w: f32, track_w: f32) -> Rect {
    let col_right = (strip.cx() + tile_w * 0.5).min(strip.right());
    let x = (col_right + 16.0).min(strip.right() + 6.0);
    Rect::new(x, strip.y + 4.0, track_w, (strip.h - 8.0).max(24.0))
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

/// Rounded-corner vertical inset at distance `dx` from the nearest left/right
/// edge for corner radius `r`.
#[inline]
fn corner_inset(dx: f32, r: f32) -> f32 {
    if dx >= r || r <= 0.0 {
        0.0
    } else {
        let t = (r - dx).clamp(0.0, r);
        r - (r * r - t * t).max(0.0).sqrt()
    }
}

/// Paints a single wallpaper card with true perspective 3D CoverFlow tilt
/// facing the centre of the picker.
///
/// - `norm_signed`: signed normalized distance from centre (`-1.5..=1.5`).
///   Negative = left (horizontal) or above (vertical); positive = right or below.
///   The edge CLOSER to centre stays full size; the far edge tapers smaller in
///   perspective and darkens smoothly toward black (never translucent).
/// - `vertical`: `true` tilts around the X axis (top/bottom edges face centre);
///   `false` tilts around the Y axis (left/right edges face centre).
/// - `base_darken`: overall darkening applied to off-centre cards (`0.0..=0.7`).
/// - `clip`: optional viewport clip rect.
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
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.01 || rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let abs_d = norm_signed.abs().clamp(0.0, 1.5);
    let r = radius.min(rect.w.min(rect.h) * 0.5).max(0.0);

    // Centre card: crisp single rounded image with zero slicing overhead.
    if abs_d < 0.025 {
        let vis = match clip {
            Some(c) => intersect(rect, c),
            None => Some(rect),
        };
        let Some(vis) = vis else {
            return;
        };
        if base_darken > 0.005 {
            scene.round_rect(
                vis.x,
                vis.y,
                vis.w,
                vis.h,
                r,
                [0.0, 0.0, 0.0, opacity],
            );
        }
        scene.image_rounded(
            vis.x,
            vis.y,
            vis.w,
            vis.h,
            r,
            asset,
            opacity * (1.0 - base_darken.clamp(0.0, 0.85)),
        );
        scene.cover_crop_last_image_in(rect);
        return;
    }

    let [u0, v0, u1, v1] = cover_uv(&asset, rect.w, rect.h);
    let theta = (abs_d * 0.62).min(0.95);
    let taper = (1.0 - theta.sin() * 0.30).clamp(0.64, 1.0);
    let near_is_max = norm_signed < 0.0;
    let slices: usize = if vertical { 18 } else { 22 };
    let overlap = 0.75;

    for i in 0..slices {
        let t0 = i as f32 / slices as f32;
        let t1 = (i + 1) as f32 / slices as f32;
        let tm = (t0 + t1) * 0.5;

        // `k` runs 0 at the near edge (facing centre) to 1 at the far edge.
        let k = if near_is_max { 1.0 - tm } else { tm };
        let scale_cross = 1.0 + (taper - 1.0) * k;

        // Darken smoothly from near edge (brighter) toward far edge (deeper shadow),
        // keeping the card completely opaque against a solid black backing.
        let slice_dim = (base_darken + k * (0.26 * abs_d.min(1.0))).clamp(0.0, 0.78);
        let img_alpha = opacity * (1.0 - slice_dim);

        if !vertical {
            let sx = rect.x + t0 * rect.w;
            let sw = (t1 - t0) * rect.w + if i + 1 < slices { overlap } else { 0.0 };
            let sh_full = rect.h * scale_cross;
            let dist_edge = (tm * rect.w).min((1.0 - tm) * rect.w);
            let ci = corner_inset(dist_edge, r * scale_cross);
            let sy = rect.cy() - sh_full * 0.5 + ci;
            let sh = (sh_full - ci * 2.0).max(1.0);
            let mut slice_rect = Rect::new(sx, sy, sw, sh);
            let mut cu0 = u0 + (u1 - u0) * t0;
            let mut cu1 = u0 + (u1 - u0) * t1;
            let mut cv0 = v0 + (v1 - v0) * (ci / sh_full.max(1.0));
            let mut cv1 = v1 - (v1 - v0) * (ci / sh_full.max(1.0));
            if let Some(c) = clip {
                let Some(clipped) = intersect(slice_rect, c) else {
                    continue;
                };
                if clipped.w < slice_rect.w {
                    let fx0 = (clipped.x - slice_rect.x) / slice_rect.w.max(1.0);
                    let fx1 = (clipped.right() - slice_rect.x) / slice_rect.w.max(1.0);
                    let nu0 = cu0 + (cu1 - cu0) * fx0;
                    let nu1 = cu0 + (cu1 - cu0) * fx1;
                    cu0 = nu0;
                    cu1 = nu1;
                }
                if clipped.h < slice_rect.h {
                    let fy0 = (clipped.y - slice_rect.y) / slice_rect.h.max(1.0);
                    let fy1 = (clipped.bottom() - slice_rect.y) / slice_rect.h.max(1.0);
                    let nv0 = cv0 + (cv1 - cv0) * fy0;
                    let nv1 = cv0 + (cv1 - cv0) * fy1;
                    cv0 = nv0;
                    cv1 = nv1;
                }
                slice_rect = clipped;
            }
            scene.rect(
                slice_rect.x,
                slice_rect.y,
                slice_rect.w,
                slice_rect.h,
                [0.0, 0.0, 0.0, opacity],
            );
            scene.image(
                slice_rect.x,
                slice_rect.y,
                slice_rect.w,
                slice_rect.h,
                Arc::clone(&asset),
                img_alpha,
            );
            scene.crop_last_image([cu0, cv0, cu1, cv1]);
        } else {
            let sy = rect.y + t0 * rect.h;
            let sh = (t1 - t0) * rect.h + if i + 1 < slices { overlap } else { 0.0 };
            let sw_full = rect.w * scale_cross;
            let dist_edge = (tm * rect.h).min((1.0 - tm) * rect.h);
            let ci = corner_inset(dist_edge, r * scale_cross);
            let sx = rect.cx() - sw_full * 0.5 + ci;
            let sw = (sw_full - ci * 2.0).max(1.0);
            let mut slice_rect = Rect::new(sx, sy, sw, sh);
            let mut cv0 = v0 + (v1 - v0) * t0;
            let mut cv1 = v0 + (v1 - v0) * t1;
            let mut cu0 = u0 + (u1 - u0) * (ci / sw_full.max(1.0));
            let mut cu1 = u1 - (u1 - u0) * (ci / sw_full.max(1.0));
            if let Some(c) = clip {
                let Some(clipped) = intersect(slice_rect, c) else {
                    continue;
                };
                if clipped.w < slice_rect.w {
                    let fx0 = (clipped.x - slice_rect.x) / slice_rect.w.max(1.0);
                    let fx1 = (clipped.right() - slice_rect.x) / slice_rect.w.max(1.0);
                    let nu0 = cu0 + (cu1 - cu0) * fx0;
                    let nu1 = cu0 + (cu1 - cu0) * fx1;
                    cu0 = nu0;
                    cu1 = nu1;
                }
                if clipped.h < slice_rect.h {
                    let fy0 = (clipped.y - slice_rect.y) / slice_rect.h.max(1.0);
                    let fy1 = (clipped.bottom() - slice_rect.y) / slice_rect.h.max(1.0);
                    let nv0 = cv0 + (cv1 - cv0) * fy0;
                    let nv1 = cv0 + (cv1 - cv0) * fy1;
                    cv0 = nv0;
                    cv1 = nv1;
                }
                slice_rect = clipped;
            }
            scene.rect(
                slice_rect.x,
                slice_rect.y,
                slice_rect.w,
                slice_rect.h,
                [0.0, 0.0, 0.0, opacity],
            );
            scene.image(
                slice_rect.x,
                slice_rect.y,
                slice_rect.w,
                slice_rect.h,
                Arc::clone(&asset),
                img_alpha,
            );
            scene.crop_last_image([cu0, cv0, cu1, cv1]);
        }
    }
}

#[inline]
fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}
