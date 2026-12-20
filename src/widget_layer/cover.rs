//! Material-shaped artwork and layered polygon raster assets for desktop widgets.
// SPDX-License-Identifier: LicenseRef-Unknown

use std::sync::Arc;

use bwliss_shell::icons::{IconAsset, IconKey};
use bwliss_shell::shapes::{morph_radial_outline, MaterialShape};
use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

#[derive(Default)]
pub(super) struct CoverCache {
    last: Option<(IconKey, MaterialShape, MaterialShape, u32, Arc<IconAsset>)>,
}

impl CoverCache {
    pub(super) fn resolve(
        &mut self,
        art: &IconAsset,
        shape: MaterialShape,
    ) -> Option<Arc<IconAsset>> {
        self.resolve_morph(art, shape, shape, 0.0)
    }

    pub(super) fn resolve_morph(
        &mut self,
        art: &IconAsset,
        from: MaterialShape,
        to: MaterialShape,
        morph: f32,
    ) -> Option<Arc<IconAsset>> {
        let morph = if morph.is_finite() {
            morph.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let morph_bits = morph.to_bits();
        if let Some((key, cached_from, cached_to, cached_morph, asset)) = &self.last {
            if key == &art.key
                && *cached_from == from
                && *cached_to == to
                && *cached_morph == morph_bits
            {
                return Some(Arc::clone(asset));
            }
        }

        let size = art.width.min(art.height);
        let offset_x = (art.width - size) / 2;
        let offset_y = (art.height - size) / 2;
        let outline = if from == to || morph <= 0.0 {
            from.radial_outline(0.0)
        } else if morph >= 1.0 {
            to.radial_outline(0.0)
        } else {
            morph_radial_outline(from, to, morph, 0.0)
        };
        let first = outline.cubics.first()?.points;
        let mut path = PathBuilder::new();
        path.move_to(first[0], first[1]);
        for cubic in &outline.cubics {
            let [_, _, x1, y1, x2, y2, x3, y3] = cubic.points;
            path.cubic_to(x1, y1, x2, y2, x3, y3);
        }
        path.close();
        let mut mask = Pixmap::new(size, size)?;
        mask.fill_path(
            &path.finish()?,
            &Paint::default(),
            FillRule::Winding,
            Transform::from_scale(size as f32, size as f32),
            None,
        );
        let mut pixels = Vec::with_capacity(mask.data().len());
        for y in 0..size {
            for x in 0..size {
                let src = (((y + offset_y) * art.width + x + offset_x) * 4) as usize;
                let alpha = u16::from(mask.data()[((y * size + x) * 4 + 3) as usize]);
                for channel in &art.pixels[src..src + 4] {
                    pixels.push(((u16::from(*channel) * alpha + 127) / 255) as u8);
                }
            }
        }

        let asset = Arc::new(IconAsset::from_premultiplied_rgba(size, size, pixels).ok()?);
        self.last = Some((art.key.clone(), from, to, morph_bits, Arc::clone(&asset)));
        Some(asset)
    }
}

/// Rasterizes a filled polygon that must sit above an image in the scene.
/// The scene renderer paints every shape before every image, so media play
/// controls layered over cover art become small transparent images themselves.
#[derive(Default)]
pub(super) struct OverlayCache {
    last: Option<(u64, Arc<IconAsset>)>,
}

impl OverlayCache {
    pub(super) fn polygon(
        &mut self,
        points: &[(f32, f32)],
        fill: [f32; 4],
        scale: f32,
    ) -> Option<Arc<IconAsset>> {
        if points.len() < 3 || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
            return None;
        }
        let fill = fill.map(|value| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        if fill[3] <= 0.0 {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(x, y) in points {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let w = max_x - min_x;
        let h = max_y - min_y;
        if !(w.is_finite() && h.is_finite()) || w <= 1e-4 || h <= 1e-4 {
            return None;
        }
        let scale = if scale.is_finite() {
            scale.clamp(1.0, 4.0)
        } else {
            1.0
        };
        let px_w = ((w * scale).ceil() as u32).clamp(1, 512);
        let px_h = ((h * scale).ceil() as u32).clamp(1, 512);
        let key = overlay_key(points, fill, px_w, px_h, min_x, min_y, w, h);
        if let Some((cached_key, asset)) = &self.last {
            if *cached_key == key {
                return Some(Arc::clone(asset));
            }
        }

        let sx = px_w as f32 / w;
        let sy = px_h as f32 / h;
        let mut path = PathBuilder::new();
        let first = points[0];
        path.move_to((first.0 - min_x) * sx, (first.1 - min_y) * sy);
        for &(x, y) in &points[1..] {
            path.line_to((x - min_x) * sx, (y - min_y) * sy);
        }
        path.close();
        let path = path.finish()?;
        let mut pixmap = Pixmap::new(px_w, px_h)?;
        let mut paint = Paint::default();
        paint.set_color_rgba8(
            (fill[0] * 255.0).round().clamp(0.0, 255.0) as u8,
            (fill[1] * 255.0).round().clamp(0.0, 255.0) as u8,
            (fill[2] * 255.0).round().clamp(0.0, 255.0) as u8,
            (fill[3] * 255.0).round().clamp(0.0, 255.0) as u8,
        );
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let asset =
            Arc::new(IconAsset::from_premultiplied_rgba(px_w, px_h, pixmap.data().to_vec()).ok()?);
        self.last = Some((key, Arc::clone(&asset)));
        Some(asset)
    }
}

fn overlay_key(
    points: &[(f32, f32)],
    fill: [f32; 4],
    px_w: u32,
    px_h: u32,
    min_x: f32,
    min_y: f32,
    w: f32,
    h: f32,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |value: u64| {
        hash ^= value;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(u64::from(px_w));
    mix(u64::from(px_h));
    for value in [min_x, min_y, w, h] {
        mix(u64::from(value.to_bits()));
    }
    for value in fill {
        mix(u64::from(value.to_bits()));
    }
    for &(x, y) in points {
        // Quantize to sub-pixel steps so tiny animation jitter still keys a
        // fresh overlay while identical frames reuse the cached raster.
        mix(u64::from(((x - min_x) * 4096.0).round() as i64 as u64));
        mix(u64::from(((y - min_y) * 4096.0).round() as i64 as u64));
    }
    hash
}
