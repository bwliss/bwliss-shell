// SPDX-License-Identifier: MPL-2.0

//! Scene painting helpers for the media dialog.

use super::*;
use crate::render::icon_vcenter;

fn lerp_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn volume_glyph_for(volume: f64) -> &'static str {
    let pct = (volume.clamp(0.0, 1.0) * 100.0).round();
    if pct <= 0.0 {
        "volume_off"
    } else if pct <= 49.0 {
        "volume_down"
    } else {
        "volume_up"
    }
}

/// Draws an icon button with continuous Material Symbols FILL, press corner
/// morph, icon press scale, content-tinted StateLayer and `Jelly` spring.
#[allow(clippy::too_many_arguments)]
pub fn draw_icon_button_animated(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    glyph_size: f32,
    color: Rgba,
    look: &LookConfig,
    hover_t: f32,
    press_t: f32,
    radius_t: f32,
    icon_scale: f32,
    jelly_stretch: f32,
    icon_fill: f32,
    active_container: Option<Rgba>,
) -> (Rect, f32) {
    let spread = if rect.w > 0.0 {
        (2.0 * rect.h / rect.w).clamp(0.2, 0.8)
    } else {
        0.7
    };
    let bw = rect.w * (1.0 - jelly_stretch * spread);
    let bh = rect.h * (1.0 + jelly_stretch);
    let box_rect = Rect {
        x: rect.cx() - bw * 0.5,
        y: rect.cy() - bh * 0.5,
        w: bw.max(1.0),
        h: bh.max(1.0),
    };
    let rest_r = (box_rect.h * 0.5).min(look.pill(box_rect.h));
    let radius = glint::widgets::press_corner_radius(rest_r, box_rect.w.min(box_rect.h), radius_t);
    if let Some(fill) = active_container {
        if fill[3] > 0.002 {
            scene.round_rect(box_rect.x, box_rect.y, box_rect.w, box_rect.h, radius, fill);
        }
    }
    let h = hover_t.clamp(0.0, 1.0);
    let p = press_t.clamp(0.0, 1.0);
    let layer_alpha = (STATE_HOVER * h)
        .max(STATE_PRESSED * p)
        .clamp(0.0, STATE_PRESSED);
    if layer_alpha > 0.002 {
        scene.round_rect(
            box_rect.x,
            box_rect.y,
            box_rect.w,
            box_rect.h,
            radius,
            color_alpha(color, layer_alpha),
        );
    }
    let scaled_glyph = (glyph_size * icon_scale.max(0.5)).max(1.0);
    scene.text_anchored(
        box_rect.cx(),
        icon_vcenter(box_rect.cy(), scaled_glyph),
        glyph,
        scaled_glyph,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    scene.icon_fill(icon_fill);
    (box_rect, radius)
}

/// Draws an icon button with a continuous Material Symbols FILL value
/// (`0.0` outlined, `1.0` filled, or a tweened in-between).
#[allow(clippy::too_many_arguments)]
pub fn draw_icon_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    glyph_size: f32,
    color: Rgba,
    theme: &ThemePalette,
    hovered: bool,
    pressed: bool,
    icon_fill: f32,
) {
    if hovered || pressed {
        let layer = rgba(
            theme.on_surface,
            if pressed { STATE_PRESSED } else { STATE_HOVER },
        );
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.w * 0.5, layer);
    }
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), glyph_size),
        glyph,
        glyph_size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    scene.icon_fill(icon_fill);
}

#[allow(clippy::too_many_arguments)]
fn draw_marquee_or_capped(
    scene: &mut Scene,
    x: f32,
    y: f32,
    max_w: f32,
    text: &str,
    size: f32,
    weight: u16,
    color: Rgba,
    font: FontFamily,
    segment: f32,
    offset: f32,
    look: &LookConfig,
) {
    if segment > 0.0 && max_w > 4.0 && !text.is_empty() {
        let wrapped = offset.rem_euclid(segment);
        // Lucid `Marquee`: 7 slices * 2dp = 14dp soft ramp at each edge.
        let edge = look.dp(14.0).min(max_w * 0.25).max(2.0);
        let loop_text = format!("{text}     \u{2022}     ");
        for k in 0..2 {
            let tx = x - wrapped + segment * k as f32;
            if tx >= x + max_w {
                continue;
            }
            scene.text(tx, y, &loop_text, size, weight, color, font);
            if let Some(item) = scene.texts.last_mut() {
                let left = wrapped - segment * k as f32;
                item.fade_left = Some((left, left + edge));
                item.fade_right = Some((x + max_w - tx - edge, x + max_w - tx));
            }
        }
    } else {
        scene.text(
            x,
            y,
            capped_text_weighted(text, max_w, size, weight),
            size,
            weight,
            color,
            font,
        );
    }
}

fn paint_volume_slider(
    scene: &mut Scene,
    rect: Rect,
    volume: f64,
    hot_t: f32,
    press_t: f32,
    able: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    if rect.w <= 4.0 || rect.h <= 0.0 {
        return;
    }
    let frac = volume.clamp(0.0, 1.0) as f32;
    let alpha = if able { 1.0 } else { 0.38 };
    let track_h = look.dp(8.0 + 2.0 * hot_t.clamp(0.0, 1.0)).max(4.0);
    let handle_h = look.dp(22.0 + 4.0 * hot_t.clamp(0.0, 1.0)).max(12.0);
    let handle_w = look
        .dp(4.0 + 2.0 * hot_t.clamp(0.0, 1.0) - 4.0 * press_t.clamp(0.0, 1.0))
        .max(look.dp(2.0));
    let gap = look.dp(5.0);
    let outer = track_h * 0.5;
    let inner = look.dp(2.0).min(outer);
    let track = Rect {
        x: rect.x,
        y: rect.cy() - track_h * 0.5,
        w: rect.w,
        h: track_h,
    };
    let cx = track.x + handle_w * 0.5 + (track.w - handle_w).max(0.0) * frac;
    let active_w = (cx - handle_w * 0.5 - gap - track.x).max(0.0);
    let inactive_x = cx + handle_w * 0.5 + gap;
    let inactive_w = (track.right() - inactive_x).max(0.0);
    let active_color = color_alpha(rgba(theme.primary, 1.0), alpha);
    let inactive_color = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92 * alpha);
    if active_w > 0.5 {
        scene.round_rect_radii(
            track.x,
            track.y,
            active_w,
            track.h,
            [outer, inner, inner, outer],
            active_color,
        );
    }
    if inactive_w > 0.5 {
        scene.round_rect_radii(
            inactive_x,
            track.y,
            inactive_w,
            track.h,
            [inner, outer, outer, inner],
            inactive_color,
        );
        if hot_t > 0.01 && able {
            scene.round_rect_radii(
                inactive_x,
                track.y,
                inactive_w,
                track.h,
                [inner, outer, outer, inner],
                rgba(theme.on_surface, STATE_HOVER * hot_t.clamp(0.0, 1.0)),
            );
        }
        if inactive_w > look.dp(14.0) {
            let dot = look.dp(4.0).max(2.0);
            let dot_margin = look.dp(3.0).max((track_h - dot) * 0.5);
            scene.circle(
                track.right() - dot_margin - dot * 0.5,
                track.cy(),
                dot * 0.5,
                active_color,
            );
        }
    }
    scene.round_rect(
        cx - handle_w * 0.5,
        track.cy() - handle_h * 0.5,
        handle_w,
        handle_h,
        handle_w * 0.5,
        active_color,
    );
}

/// Paints the in-flight press ripple for `hit` clipped to this button's
/// rect/radius (Lucid `StateLayer`): grows from the press point recorded
/// relative to the parent rect, so it tracks the button through play-pill
/// morphs and page slides instead of floating as an overlay.
fn paint_ripple(
    scene: &mut Scene,
    extras: &MediaDialogExtras,
    hit: MediaRippleHit,
    rect: Rect,
    rad: f32,
    tint: Rgba,
) {
    let Some((ripple_hit, local, tween)) = &extras.ripple else {
        return;
    };
    if *ripple_hit != hit {
        return;
    }
    let (grow, fade) = tween.progress();
    glint::widgets::press_ripple(scene, rect, [rad; 4], *local, grow, fade, 0.12, tint);
}

// Cache the shaped artwork; the renderer rotates this texture on the GPU.
// The phase parameter is also exercised by the raster-mask tests.
thread_local! {
    static VINYL_FRAMES: std::cell::RefCell<Vec<(bwliss_shell::icons::IconKey, usize, Arc<IconAsset>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn vinyl_art(art: &IconAsset, phase: usize) -> Option<Arc<IconAsset>> {
    const SIZE: u32 = 512;
    const FRAMES: usize = 96;
    let phase = phase % FRAMES;
    VINYL_FRAMES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(index) = cache
            .iter()
            .position(|(key, frame, _)| key == &art.key && *frame == phase)
        {
            let entry = cache.remove(index);
            let image = Arc::clone(&entry.2);
            cache.push(entry);
            return Some(image);
        }
        let angle = phase as f32 * std::f32::consts::TAU / FRAMES as f32;
        let (sin, cos) = angle.sin_cos();
        let radii = bwliss_shell::shapes::MaterialShape::Cookie12Sided.radii();
        let source_size = art.width.min(art.height) as f32;
        let offset_x = (art.width as f32 - source_size) * 0.5;
        let offset_y = (art.height as f32 - source_size) * 0.5;
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = (x as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
                let dy = (y as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
                let rx = dx * cos + dy * sin;
                let ry = -dx * sin + dy * cos;
                let phase = ry.atan2(rx).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
                    * radii.len() as f32;
                let index = phase as usize % radii.len();
                let radius = radii[index]
                    + (radii[(index + 1) % radii.len()] - radii[index]) * phase.fract();
                let coverage = ((radius - rx.hypot(ry)) * SIZE as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                let sx = (offset_x + (rx + 1.0) * 0.5 * source_size - 0.5)
                    .clamp(0.0, (art.width - 1) as f32);
                let sy = (offset_y + (ry + 1.0) * 0.5 * source_size - 0.5)
                    .clamp(0.0, (art.height - 1) as f32);
                let x0 = sx as u32;
                let y0 = sy as u32;
                let x1 = (x0 + 1).min(art.width - 1);
                let y1 = (y0 + 1).min(art.height - 1);
                let sample =
                    |x, y, channel| art.pixels[((y * art.width + x) * 4) as usize + channel] as f32;
                let dst = ((y * SIZE + x) * 4) as usize;
                for channel in 0..4 {
                    let top = sample(x0, y0, channel) * (1.0 - sx.fract())
                        + sample(x1, y0, channel) * sx.fract();
                    let bottom = sample(x0, y1, channel) * (1.0 - sx.fract())
                        + sample(x1, y1, channel) * sx.fract();
                    pixels[dst + channel] =
                        ((top * (1.0 - sy.fract()) + bottom * sy.fract()) * coverage).round() as u8;
                }
            }
        }
        let image = Arc::new(IconAsset::from_premultiplied_rgba(SIZE, SIZE, pixels).ok()?);
        if cache.len() == 4 {
            cache.remove(0);
        }
        cache.push((art.key.clone(), phase, Arc::clone(&image)));
        Some(image)
    })
}

pub fn paint_cover(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
) {
    if layout.cover.w <= 0.0 || layout.cover.h <= 0.0 {
        return;
    }
    if model.panel_style == MediaPanelStyle::Vinyl {
        if let Some(area) = layout.hero_area {
            let progress = model
                .media
                .as_ref()
                .and_then(|m| Some(m.position_ms? as f32 / m.length_ms?.max(1) as f32))
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let progress = match &model.track_transition {
                Some(tr) => tr.from.fraction + (progress - tr.from.fraction) * tr.t,
                None => progress,
            }
            .clamp(0.0, 1.0);
            let dots = vinyl_ring_dots(area, look);
            for (i, &(x, y, dot)) in dots.iter().enumerate() {
                let color = if (i as f32 / dots.len() as f32) < progress {
                    rgba(theme.primary, 1.0)
                } else {
                    rgba(theme.on_surface, 0.14)
                };
                scene.circle(x, y, dot, color);
            }
        }
    }
    // Track-change crossfade: the outgoing cover shrinks/fades beneath the
    // incoming one settling in. `t` is already eased by the dialog tween.
    let transition = model.track_transition.as_ref();
    let inset_cover = |frac: f32| -> Rect {
        let dx = layout.cover.w * frac * 0.5;
        let dy = layout.cover.h * frac * 0.5;
        Rect {
            x: layout.cover.x + dx,
            y: layout.cover.y + dy,
            w: (layout.cover.w - dx * 2.0).max(1.0),
            h: (layout.cover.h - dy * 2.0).max(1.0),
        }
    };
    // Fit-width scaling for non-hero tiles: scale the art so its width
    // matches the tile (never stretch). Shorter art letterboxes centred;
    // taller art cover-crops vertically. Hero (Cover) and Vinyl keep
    // their fill/rotate behaviour.
    let fit_width_rect = |rect: Rect, aw: f32, ah: f32| -> (Rect, bool) {
        if aw <= 0.0 || ah <= 0.0 || rect.w <= 0.0 {
            return (rect, false);
        }
        let scaled_h = rect.w * ah / aw;
        if scaled_h <= rect.h {
            (
                Rect {
                    x: rect.x,
                    y: rect.cy() - scaled_h * 0.5,
                    w: rect.w,
                    h: scaled_h,
                },
                false,
            )
        } else {
            (rect, true)
        }
    };
    let fit_tile =
        model.panel_style != MediaPanelStyle::Vinyl && model.panel_style != MediaPanelStyle::Cover;
    if let Some(tr) = transition {
        let t = tr.t.clamp(0.0, 1.0);
        let old_rect = inset_cover(0.05 * t);
        match &tr.from.art {
            Some(old_art) => {
                let (draw_rect, needs_crop) = if fit_tile {
                    fit_width_rect(old_rect, old_art.width as f32, old_art.height as f32)
                } else {
                    (old_rect, false)
                };
                scene.image_rounded(
                    draw_rect.x,
                    draw_rect.y,
                    draw_rect.w,
                    draw_rect.h,
                    if model.panel_style == MediaPanelStyle::Vinyl {
                        0.0
                    } else {
                        layout.cover_radius
                    },
                    if model.panel_style == MediaPanelStyle::Vinyl {
                        vinyl_art(old_art, 0).unwrap_or_else(|| Arc::clone(old_art))
                    } else {
                        Arc::clone(old_art)
                    },
                    1.0 - t,
                );
                if model.panel_style == MediaPanelStyle::Cover || needs_crop {
                    scene.cover_crop_last_image();
                } else if model.panel_style == MediaPanelStyle::Vinyl {
                    scene.rotate_last_image(model.record_angle);
                }
            }
            None => {
                scene.round_rect(
                    old_rect.x,
                    old_rect.y,
                    old_rect.w,
                    old_rect.h,
                    layout.cover_radius,
                    color_alpha(rgba(theme.surface_container_highest, 1.0), 1.0 - t),
                );
                let glyph = (layout.cover.w * 0.32).round().max(18.0);
                scene.text_anchored(
                    layout.cover.cx(),
                    icon_vcenter(layout.cover.cy(), glyph),
                    "music_note",
                    glyph,
                    400,
                    color_alpha(rgba(theme.on_surface_variant, 1.0), 1.0 - t),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(1.0);
            }
        }
    }
    let new_alpha = transition.map_or(1.0, |tr| tr.t.clamp(0.0, 1.0));
    let new_rect = inset_cover(0.05 * (1.0 - new_alpha));
    if let Some(art) = model.art.as_ref() {
        let image = if model.panel_style == MediaPanelStyle::Vinyl {
            vinyl_art(art, 0).unwrap_or_else(|| Arc::clone(art))
        } else {
            Arc::clone(art)
        };
        let (draw_rect, needs_crop) = if fit_tile {
            fit_width_rect(new_rect, art.width as f32, art.height as f32)
        } else {
            (new_rect, false)
        };
        scene.image_rounded(
            draw_rect.x,
            draw_rect.y,
            draw_rect.w,
            draw_rect.h,
            if model.panel_style == MediaPanelStyle::Vinyl {
                0.0
            } else {
                layout.cover_radius
            },
            image,
            new_alpha,
        );
        if model.panel_style == MediaPanelStyle::Cover || needs_crop {
            scene.cover_crop_last_image();
        } else if model.panel_style == MediaPanelStyle::Vinyl {
            scene.rotate_last_image(model.record_angle);
        }
        scene.outlined_round_rect(
            new_rect.x,
            new_rect.y,
            new_rect.w,
            new_rect.h,
            layout.cover_radius,
            1.0,
            [0.0; 4],
            color_alpha(rgba(theme.outline_variant, 1.0), 0.45 * new_alpha),
        );
    } else {
        if model.panel_style == MediaPanelStyle::Vinyl {
            scene.material_shape(
                new_rect.x,
                new_rect.y,
                new_rect.w,
                new_rect.h,
                bwliss_shell::shapes::MaterialShape::Cookie12Sided,
                color_alpha(rgba(theme.surface_container_highest, 1.0), new_alpha),
            );
        } else {
            scene.round_rect(
                new_rect.x,
                new_rect.y,
                new_rect.w,
                new_rect.h,
                layout.cover_radius,
                color_alpha(rgba(theme.surface_container_highest, 1.0), new_alpha),
            );
        }
        let glyph = (layout.cover.w * 0.32).round().max(18.0);
        scene.text_anchored(
            layout.cover.cx(),
            icon_vcenter(layout.cover.cy(), glyph),
            "music_note",
            glyph,
            400,
            color_alpha(rgba(theme.on_surface_variant, 1.0), new_alpha),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(1.0);
    }
    let hover_t = extras
        .anim
        .as_ref()
        .map_or_else(
            || {
                if model.hover == Some(MediaDialogAction::Cover) {
                    1.0
                } else {
                    0.0
                }
            },
            |anim| anim.cover_hover_t,
        )
        .clamp(0.0, 1.0);
    let has_art = model.art.is_some();
    let playing_now = model
        .media
        .as_ref()
        .is_some_and(|media| media.status == PlaybackState::Playing);
    let hover_t = if model.panel_style == MediaPanelStyle::Vinyl && !playing_now {
        1.0
    } else {
        hover_t
    };
    // No hover scrim mid-crossfade: it would tint the incoming cover only.
    let hover_t = if transition.is_some() { 0.0 } else { hover_t };
    if hover_t > 0.01 && model.media.is_some() {
        if model.panel_style == MediaPanelStyle::Vinyl {
            // Images render after scene shapes; use an image for the button face
            // so it remains above the record artwork.
            let color = theme.primary;
            let size = 64u32;
            let mut pixels = vec![0u8; (size * size * 4) as usize];
            for y in 0..size {
                for x in 0..size {
                    let d = ((x as f32 + 0.5 - 32.0).hypot(y as f32 + 0.5 - 32.0) - 31.5)
                        .clamp(0.0, 1.0);
                    let alpha = ((1.0 - d) * 255.0).round() as u8;
                    let i = ((y * size + x) * 4) as usize;
                    for c in 0..3 {
                        pixels[i + c] = (u16::from(color[c]) * u16::from(alpha) / 255) as u8;
                    }
                    pixels[i + 3] = alpha;
                }
            }
            if let Ok(button) = IconAsset::from_premultiplied_rgba(size, size, pixels) {
                let d = look.dp(56.0);
                scene.image(
                    layout.cover.cx() - d * 0.5,
                    layout.cover.cy() - d * 0.5,
                    d,
                    d,
                    Arc::new(button),
                    hover_t,
                );
                let glyph = if playing_now { "pause" } else { "play_arrow" };
                let glyph_size = look.dp(30.0);
                scene.text_anchored(
                    layout.cover.cx(),
                    icon_vcenter(layout.cover.cy(), glyph_size),
                    glyph,
                    glyph_size,
                    400,
                    rgba(theme.on_primary, hover_t),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(1.0);
            }
            return;
        }
        if has_art {
            // `scene.rects` draw before `scene.images`, so darken the art in-shader
            // so the hover scrim stays visible behind the white action glyph.
            scene.tint_last_image([0.0, 0.0, 0.0, 1.0], 0.42 * hover_t, false);
        } else {
            scene.round_rect(
                layout.cover.x,
                layout.cover.y,
                layout.cover.w,
                layout.cover.h,
                layout.cover_radius,
                [0.0, 0.0, 0.0, 0.35 * hover_t],
            );
        }
        let playing = model
            .media
            .as_ref()
            .is_some_and(|media| media.status == PlaybackState::Playing);
        let glyph = if extras.controls.can_raise && model.panel_style != MediaPanelStyle::Vinyl {
            "open_in_new"
        } else if playing {
            "pause"
        } else {
            "play_arrow"
        };
        let glyph_size = look.dp(24.0).max(18.0);
        scene.text_anchored(
            layout.cover.cx(),
            icon_vcenter(layout.cover.cy(), glyph_size),
            glyph,
            glyph_size,
            400,
            [1.0, 1.0, 1.0, hover_t],
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(1.0);
    }
}

pub fn paint_progress(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
) {
    let Some(media) = model.media.as_ref() else {
        return;
    };
    let length = media.length_ms.unwrap_or(0);
    let raw_position = media.position_ms.unwrap_or(0);
    let position = if length > 0 {
        raw_position.min(length)
    } else {
        raw_position
    };
    let track = layout.progress;
    let inactive = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92);
    let accent = rgba(theme.primary, 1.0);
    let time_size = look.fs(11.5).max(9.5);
    let time_color = rgba(theme.on_surface_variant, 0.92);

    // Track-change travel: position, length and fraction blend from the
    // outgoing track's last painted values into the new track's, so the
    // bar glides instead of snapping to the new song's start.
    let (eff_position, eff_length, eff_fraction) = match &model.track_transition {
        Some(tr) => {
            let cur_fraction = if length > 0 {
                (position as f32 / length as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (
                (tr.from.position_ms as f32 + (position as f32 - tr.from.position_ms as f32) * tr.t)
                    .round()
                    .max(0.0) as u64,
                (tr.from.length_ms as f32 + (length as f32 - tr.from.length_ms as f32) * tr.t)
                    .round()
                    .max(0.0) as u64,
                Some((tr.from.fraction + (cur_fraction - tr.from.fraction) * tr.t).clamp(0.0, 1.0)),
            )
        }
        None => (position, length, None),
    };

    if length > 0 {
        let raw_progress = (position as f32 / length as f32).clamp(0.0, 1.0);
        let seek_anim = extras.anim.as_ref().filter(|anim| anim.seek_progress_ready);
        let progress = eff_fraction
            .unwrap_or_else(|| seek_anim.map_or(raw_progress, |anim| anim.seek_progress));
        // Glide the displayed timestamp in lockstep with the waveform handle
        // whenever a seek/restart tween is running.
        let disp_position = if model.track_transition.is_some() {
            eff_position
        } else if seek_anim.is_some_and(|anim| anim.is_seeking()) {
            (progress * length as f32).round().clamp(0.0, length as f32) as u64
        } else {
            eff_position
        };
        let wave_hover_t = extras.anim.as_ref().map_or_else(
            || {
                if model.hover == Some(MediaDialogAction::Seek) {
                    1.0
                } else {
                    0.0
                }
            },
            |anim| anim.wave_hover_t,
        );
        let wave_drag_t = extras.anim.as_ref().map_or(0.0, |anim| anim.wave_drag_t);
        let white: Rgba = [1.0, 1.0, 1.0, 1.0];
        let active_color = lerp_color(accent, white, wave_drag_t * 0.24);
        let handle_color = lerp_color(accent, white, wave_drag_t * 0.62);
        let handle_w = look.dp(4.0 + 1.5 * wave_hover_t + 0.5 * wave_drag_t);
        let handle_h = look.dp(model.handle_h + 5.0 * wave_hover_t + 2.5 * wave_drag_t);

        // Soft hover halo behind the entire waveform row so hovering feels
        // tactile and hints that the waveform is interactive (scrub / dbl-click EQ).
        if wave_hover_t > 0.01 {
            let pad_x = look.dp(6.0);
            let pad_y = look.dp(8.0);
            let halo_rect = Rect {
                x: track.x - pad_x,
                y: track.cy() - pad_y,
                w: track.w + pad_x * 2.0,
                h: pad_y * 2.0,
            };
            scene.round_rect(
                halo_rect.x,
                halo_rect.y,
                halo_rect.w,
                halo_rect.h,
                halo_rect.h * 0.5,
                rgba(theme.on_surface, 0.045 * wave_hover_t + 0.03 * wave_drag_t),
            );
        }

        let slider = Slider {
            track,
            handle_w,
            handle_h,
            gap: look.dp(6.0 + 1.0 * wave_hover_t),
            active: active_color,
            inactive: lerp_color(
                inactive,
                rgba(theme.on_surface_variant, 0.42),
                wave_hover_t * 0.35,
            ),
        };
        let handle_cx = slider.center(progress);
        let handle_x = handle_cx - handle_w * 0.5;
        let handle_y = track.cy() - handle_h * 0.5;

        // Analytic Gaussian bloom behind the active handle on hover/drag.
        if wave_hover_t > 0.01 || wave_drag_t > 0.01 {
            let glow_alpha = (0.28 * wave_hover_t + 0.42 * wave_drag_t).clamp(0.0, 0.85);
            let glow_sigma = look.dp(5.0 + 5.0 * wave_drag_t).max(2.0);
            let glow_tint = lerp_color(accent, white, wave_drag_t * 0.55);
            scene.soft_shadow_round_rect(
                handle_x - look.dp(1.0),
                handle_y - look.dp(1.0),
                handle_w + look.dp(2.0),
                handle_h + look.dp(2.0),
                (handle_w + look.dp(2.0)) * 0.5,
                glow_sigma,
                color_alpha(glow_tint, glow_alpha),
            );
        }

        slider.paint(
            scene,
            progress,
            Some(WaveSpec {
                phase: model.wave_phase,
                amplitude: look.dp(model.wave_amp * (1.0 + 0.16 * wave_hover_t)),
                wavelength: look.dp(26.0),
                stop: Some((look.dp(4.0), 0.55)),
            }),
        );
        // Repaint the handle pill with the hover/drag white blend for crisp bloom.
        if wave_drag_t > 0.01 {
            scene.round_rect(
                handle_x,
                handle_y,
                handle_w,
                handle_h,
                handle_w * 0.5,
                handle_color,
            );
        }

        // Hover preview timestamp pill above the cursor.
        if wave_hover_t > 0.04 {
            let hover_x = extras.wave_hover_x.unwrap_or(handle_cx);
            let hover_frac =
                crate::render::slider::fraction_at(track, handle_w, hover_x).clamp(0.0, 1.0);
            let hover_ms = (hover_frac as f64 * length as f64).round() as u64;
            let pill_size = look.fs(10.5).max(9.0);
            let label = if wave_drag_t > 0.3 {
                format_time_ms(disp_position)
            } else {
                format_time_ms(hover_ms)
            };
            let pill_pad_x = look.dp(8.0);
            let pill_h = look.dp(19.0).max(line_height(pill_size) + look.dp(4.0));
            let text_w = text_width_weighted(&label, pill_size, 600);
            let pill_w = pill_pad_x * 2.0 + text_w;
            let pill_cx = hover_x.clamp(track.x + pill_w * 0.5, track.right() - pill_w * 0.5);
            let pill_x = pill_cx - pill_w * 0.5;
            let pill_y = track.cy() - handle_h * 0.5 - pill_h - look.dp(5.0);
            let bg = color_alpha(rgba(theme.surface_container_highest, 0.96), wave_hover_t);
            let border = color_alpha(rgba(theme.primary, 0.45), wave_hover_t);
            scene.outlined_round_rect(
                pill_x,
                pill_y,
                pill_w,
                pill_h,
                pill_h * 0.5,
                look.dp(1.0).max(0.75),
                bg,
                border,
            );
            scene.text_anchored(
                pill_x + pill_w * 0.5,
                text_vcenter(pill_y + pill_h * 0.5, pill_size),
                label,
                pill_size,
                600,
                color_alpha(rgba(theme.on_surface, 0.96), wave_hover_t),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            if let Some(last) = scene.texts.last_mut() {
                last.tabular = true;
            }
        }

        scene.text(
            track.x,
            layout.time_y,
            format_time_ms(disp_position),
            time_size,
            500,
            time_color,
            FontFamily::Sans,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
        let len_hover_t = extras.anim.as_ref().map_or_else(
            || {
                if model.hover == Some(MediaDialogAction::ToggleRemaining) {
                    1.0
                } else {
                    0.0
                }
            },
            |anim| anim.len_hover_t,
        );
        let len_color = lerp_color(time_color, rgba(theme.on_surface, 1.0), len_hover_t);
        let len_label = if extras.show_remaining {
            format!(
                "-{}",
                format_time_ms(eff_length.saturating_sub(disp_position))
            )
        } else {
            format_time_ms(eff_length)
        };
        scene.text_anchored(
            track.right(),
            layout.time_y,
            len_label,
            time_size,
            500,
            len_color,
            FontFamily::Sans,
            TextAnchor::End,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
    } else {
        let label = format!("Live  ·  {}", format_time_ms(position));
        let dot = look.dp(6.0).max(4.0);
        let label_w = text_width(&label, time_size);
        let total = dot + look.dp(8.0) + label_w;
        let start_x = layout.panel.cx() - total * 0.5;
        let row_cy = layout.time_y + line_height(time_size) * 0.5;
        scene.circle(
            start_x + dot * 0.5,
            row_cy,
            dot * 0.5,
            color_alpha(accent, extras.live_dot_alpha.clamp(0.25, 1.0)),
        );
        scene.text(
            start_x + dot + look.dp(8.0),
            layout.time_y,
            label,
            time_size,
            500,
            time_color,
            FontFamily::Sans,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
    }
}

pub fn paint_dialog_panel(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    fill_alpha_scale: f32,
) {
    // Glass panel. The dialog lives on a transparent overlay, so the glass
    // alpha exposes the desktop behind it the same way notification cards do.
    // In backdrop style the dimmed cover IS the panel background: no
    // extra glass fill on top (double-darkening a surface another added).
    let panel_fill = rgba(
        theme.surface_container,
        glass_alpha(look) * fill_alpha_scale.clamp(0.0, 1.0),
    );
    let panel_border = rgba(theme.outline_variant, 0.45);
    let panel_radii = look.bar_panel_radii(
        layout.radius,
        (layout.panel.x, layout.panel.right()),
        None,
    );
    scene.outlined_round_rect_radii(
        layout.panel.x,
        layout.panel.y,
        layout.panel.w,
        layout.panel.h,
        panel_radii,
        1.0,
        panel_fill,
        panel_border,
    );
}

/// Backdrop-style underlay content (Lucid `backdropPanel`): the cover
/// alone across the whole panel. Returned *unblurred*; the caller wraps
/// it with [`Scene::blurred_clipped`] (masked to the panel shape so
/// the blur cannot halo outside) and rides the panel enter/exit
/// transform so it never pops out during animation.
///
/// The accent tint, vignette and content-aware dim live in
/// [`media_dialog_backdrop_overlay_scene`] as a SEPARATE layer above
/// this one: the renderer batches rects below images within a scene,
/// so rects in this scene would be buried under the cover image and
/// never seen.
pub fn media_dialog_backdrop_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Option<Scene> {
    let _ = theme;
    if !model.panel_style_backdrop {
        return None;
    }
    let art = model.art.as_ref()?;
    let layout = media_dialog_layout(model, look);
    let p = layout.panel;
    let mut bg = Scene::new([0.0; 4]);
    bg.image_rounded(p.x, p.y, p.w, p.h, layout.radius, Arc::clone(art), 1.0);
    bg.cover_crop_last_image();
    Some(bg)
}

/// Backdrop overlay: ~35% accent tint, wide anchor vignette, then the
/// content-aware dim scrim — painted as its own layer above the
/// blurred cover (see [`media_dialog_backdrop_scene`]).
pub fn media_dialog_backdrop_overlay_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Option<Scene> {
    let theme = model.art_palette.as_ref().unwrap_or(theme);
    if !model.panel_style_backdrop {
        return None;
    }
    let art = model.art.as_ref()?;
    let layout = media_dialog_layout(model, look);
    let p = layout.panel;
    let mut bg = Scene::new([0.0; 4]);
    // Light accent tint + vignette + dim stack (Lucid runs a single
    // ~0.6 scrim; the full-strength stack crushed covers to near-black
    // once the layering actually applied).
    bg.round_rect(p.x, p.y, p.w, p.h, layout.radius, rgba(theme.primary, 0.18));
    let anchor = theme.tooltip_anchor_color();
    let reach = look.dp(260.0).max(1.0);
    bg.round_rect(
        p.x,
        p.y,
        p.w,
        p.h,
        layout.radius,
        color_alpha(rgba(anchor, 1.0), 0.30),
    );
    if let Some(item) = bg.rects.last_mut() {
        item.mask = crate::render::RectMask::EdgeVignette(reach);
    }
    // Content-aware dim pass over tint + vignette keeps text legible
    // no matter how bright or vivid the blurred cover underneath is.
    // Scaled down from the shared curve: the media backdrop reads at
    // panel opacity, unlike the full-strength lockscreen scrim.
    let tone = glint::backdrop::ImageTone::from_asset(art);
    let dim = tone.dim_color(theme.surface);
    bg.round_rect(p.x, p.y, p.w, p.h, layout.radius, color_alpha(dim, 0.82));
    Some(bg)
}

/// The backdrop as a render layer: content blurred and clipped to
/// the panel's rounded shape (no halo outside the panel).
pub fn media_dialog_backdrop_layer(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Option<Scene> {
    let content = media_dialog_backdrop_scene(model, theme, look)?;
    Some(media_dialog_backdrop_wrap(content, model, look))
}

/// Wraps (possibly enter/exit-transformed) backdrop content as the
/// clipped-blur layer for `model`'s panel, optionally applying a matching
/// enter/exit transform `(origin, scale, dy)` to the clip rect.
pub fn media_dialog_backdrop_wrap_transformed(
    content: Scene,
    model: &MediaDialogModel,
    look: &LookConfig,
    transform: Option<((f32, f32), f32, f32)>,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let p = layout.panel;
    let (rect, radius) = match transform {
        Some(((ox, oy), scale, dy)) => (
            [
                ox + (p.x - ox) * scale,
                oy + (p.y - oy) * scale + dy,
                p.w * scale,
                p.h * scale,
            ],
            layout.radius * scale,
        ),
        None => ([p.x, p.y, p.w, p.h], layout.radius),
    };
    content.blurred_clipped(
        look.dp(28.0),
        crate::render::BlurClip {
            rect,
            radius,
            feather: 0.0,
        },
    )
}

/// Wraps (possibly enter/exit-transformed) backdrop content as the
/// clipped-blur layer for `model`'s panel.
pub fn media_dialog_backdrop_wrap(
    content: Scene,
    model: &MediaDialogModel,
    look: &LookConfig,
) -> Scene {
    media_dialog_backdrop_wrap_transformed(content, model, look, None)
}

pub fn paint_page_header(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    title: &str,
    extras: &MediaDialogExtras,
) {
    let back = back_button_rect(layout, look);
    // Animated back button (hover/press state layers like every other
    // dialog icon button; previously hardcoded unhovered).
    let (hover_t, press_t, radius_t, icon_scale, jelly) = match extras.anim.as_ref() {
        Some(anim) => (
            anim.back.hover_t,
            anim.back.press_t,
            anim.back.radius_t,
            anim.back.icon_scale,
            anim.back.jelly_stretch,
        ),
        None => (
            if extras.hover_extra == Some(MediaDialogExtraAction::Back) {
                1.0
            } else {
                0.0
            },
            if extras.pressed_extra == Some(MediaDialogExtraAction::Back) {
                1.0
            } else {
                0.0
            },
            0.0,
            1.0,
            0.0,
        ),
    };
    draw_icon_button_animated(
        scene,
        back,
        "arrow_back",
        look.dp(18.0).max(15.0),
        rgba(theme.on_surface, 0.95),
        look,
        hover_t,
        press_t,
        radius_t,
        icon_scale,
        jelly,
        0.0,
        None,
    );
    let title_size = look.fs(14.0).max(11.5);
    let x = back.right() + look.dp(8.0).max(6.0);
    let width = (layout.panel.right() - layout.pad - x).max(1.0);
    scene.text(
        x,
        text_vcenter(back.cy(), title_size),
        capped_text(title, width, title_size),
        title_size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
}

/// Paints the complete media dialog into a transparent full-output scene.
pub fn media_dialog_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Scene {
    media_dialog_scene_with_extras(model, theme, look, &MediaDialogExtras::default())
}

/// Scene builder hook for additive dialog pages (lyrics, queue/player switcher,
/// visualiser overlay and wheel feedback). Existing callers can keep using
/// [`media_dialog_scene`].
pub fn media_dialog_scene_with_extras(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
) -> Scene {
    media_dialog_page_scene(model, theme, look, extras, true)
}

pub fn media_dialog_page_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let theme = model.art_palette.as_ref().unwrap_or(theme);
    match extras.page {
        MediaDialogPage::Player => {
            media_dialog_player_scene(model, theme, look, extras, include_panel)
        }
        MediaDialogPage::Lyrics => {
            media_dialog_lyrics_scene(model, theme, look, extras, include_panel)
        }
        MediaDialogPage::Queue => {
            media_dialog_queue_scene(model, theme, look, extras, include_panel)
        }
        MediaDialogPage::Equalizer => {
            media_dialog_equalizer_scene(model, theme, look, extras, include_panel)
        }
    }
}

/// Paints a horizontal page slide under a fixed panel, matching Lucid's
/// side-by-side Mpris pages. Returns `(panel, Some(content))` while sliding;
/// the content scene carries the panel clip for layered rendering.
pub fn media_dialog_scene_with_slide(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    slides: &glint::SlideView,
) -> (Scene, Option<Scene>) {
    let theme = model.art_palette.as_ref().unwrap_or(theme);
    let target = extras.page.index() as f32;
    if !slides.is_animating() || (slides.position() - target).abs() < 0.001 {
        return (
            media_dialog_scene_with_extras(model, theme, look, extras),
            None,
        );
    }
    let layout = media_dialog_layout(model, look);
    let mut panel = Scene::new([0.0; 4]);
    paint_dialog_panel(
        &mut panel,
        &layout,
        theme,
        look,
        if model.panel_style_backdrop && model.art.is_some() {
            0.0
        } else {
            1.0
        },
    );
    let mut content = Scene::new([0.0; 4]);
    // The slide view supplies the panel-width page stride and visible page
    // offsets; the layered content scene is clipped 1px inside the panel
    // border so pages never paint over the panel stroke.
    slides.paint_into(
        &mut content,
        layout.panel,
        |page_index, page_rect, content| {
            let Some(page) = MediaDialogPage::ALL.get(page_index).copied() else {
                return;
            };
            let mut page_extras = extras.clone();
            page_extras.page = page;
            let page_scene = media_dialog_page_scene(model, theme, look, &page_extras, false);
            content.append_transformed(&page_scene, (page_rect.x - layout.panel.x, 0.0), 1.0);
        },
    );
    content.clip = Some([
        layout.panel.x + 1.0,
        layout.panel.y + 1.0,
        (layout.panel.w - 2.0).max(1.0),
        (layout.panel.h - 2.0).max(1.0),
    ]);
    (panel, Some(content))
}

/// Header text block (title, artist, player chip) at a horizontal offset
/// and overall alpha. Used for the incoming track live and, during a
/// track-change transition, for the outgoing snapshot sliding/fading out
/// (`interactive == false`: no marquee, hover or ripple chrome).
#[allow(clippy::too_many_arguments)]
fn draw_track_header(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    look: &LookConfig,
    theme: &ThemePalette,
    model: &MediaDialogModel,
    extras: &MediaDialogExtras,
    title: &str,
    artist: &str,
    player: &str,
    dx: f32,
    alpha: f32,
    interactive: bool,
) {
    let title_size = look.fs(16.0).max(13.0);
    let artist_size = look.fs(13.0).max(10.5);
    let source_size = look.fs(12.0).max(9.5);
    let line_gap = look.dp(1.0).max(1.0);
    let x = layout.info_x + dx;

    let stack_y = layout.header_y + look.dp(2.0);
    draw_marquee_or_capped(
        scene,
        x,
        stack_y,
        layout.header_w,
        title,
        title_size,
        600,
        color_alpha(rgba(theme.on_surface, 1.0), alpha),
        FontFamily::Display,
        if interactive {
            extras.title_marquee_segment
        } else {
            0.0
        },
        if interactive {
            extras.title_marquee_offset
        } else {
            0.0
        },
        look,
    );
    let mut cursor_y = stack_y + line_height(title_size);
    if !artist.is_empty() {
        cursor_y += line_gap;
        draw_marquee_or_capped(
            scene,
            x,
            cursor_y,
            layout.header_w,
            artist,
            artist_size,
            420,
            color_alpha(rgba(theme.on_surface_variant, 1.0), alpha),
            FontFamily::Sans,
            if interactive {
                extras.artist_marquee_segment
            } else {
                0.0
            },
            if interactive {
                extras.artist_marquee_offset
            } else {
                0.0
            },
            look,
        );
    }
    if !player.is_empty() {
        let chip = layout.source_chip;
        if chip.w > 0.0 {
            let many = interactive && extras.players.len() > 1;
            let pad_x = look.dp(SOURCE_PAD_X).max(4.0);
            let icon_size = look.dp(SOURCE_ICON_SIZE).max(10.0);
            let icon_gap = look.dp(SOURCE_ICON_GAP).max(3.0);
            let icon_reserve = if many { icon_gap + icon_size } else { 0.0 };
            let text_max_w = (layout.header_w - icon_reserve).max(10.0);
            let shown = capped_text_weighted(player, text_max_w, source_size, 560);
            let shown_w = text_width_weighted(&shown, source_size, 560);
            let pill_w = (pad_x * 2.0 + shown_w + icon_reserve).min(layout.header_w + pad_x * 2.0);
            let pill = Rect {
                x: chip.x + dx,
                y: chip.y,
                w: pill_w,
                h: chip.h,
            };
            if model.panel_style.hero() {
                // Scene shapes are drawn below images, so the chip needs an
                // image face to stay visible on top of the artwork.
                let a = 224u8;
                let c = theme.surface;
                let pixel = vec![
                    (u16::from(c[0]) * u16::from(a) / 255) as u8,
                    (u16::from(c[1]) * u16::from(a) / 255) as u8,
                    (u16::from(c[2]) * u16::from(a) / 255) as u8,
                    a,
                ];
                if let Ok(face) = IconAsset::from_premultiplied_rgba(1, 1, pixel) {
                    scene.image_rounded(
                        pill.x,
                        pill.y,
                        pill.w,
                        pill.h,
                        pill.h * 0.5,
                        Arc::new(face),
                        alpha,
                    );
                }
            }
            let source_hovered =
                many && extras.hover_extra == Some(MediaDialogExtraAction::CyclePlayer);
            let source_pressed =
                many && extras.pressed_extra == Some(MediaDialogExtraAction::CyclePlayer);
            if source_hovered || source_pressed {
                let layer = rgba(
                    theme.on_surface,
                    if source_pressed {
                        STATE_PRESSED
                    } else {
                        STATE_HOVER
                    },
                );
                scene.round_rect(pill.x, pill.y, pill.w, pill.h, pill.h * 0.5, layer);
            }
            if interactive {
                paint_ripple(
                    scene,
                    extras,
                    MediaRippleHit::Extra(MediaDialogExtraAction::CyclePlayer),
                    pill,
                    pill.h * 0.5,
                    rgba(theme.on_surface, 1.0),
                );
            }
            scene.text(
                pill.x + pad_x,
                text_vcenter(pill.cy(), source_size),
                shown,
                source_size,
                560,
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.78 * alpha),
                FontFamily::Sans,
            );
            if many {
                scene.text_anchored(
                    pill.x + pad_x + shown_w + icon_gap + icon_size * 0.5,
                    icon_vcenter(pill.cy(), icon_size),
                    "swap_horiz",
                    icon_size,
                    400,
                    color_alpha(rgba(theme.on_surface_variant, 1.0), 0.78 * alpha),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
    }
}

pub fn media_dialog_player_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(
            &mut scene,
            &layout,
            theme,
            look,
            if model.panel_style_backdrop && model.art.is_some() {
                0.0
            } else {
                1.0
            },
        );
    }

    paint_cover(&mut scene, &layout, model, theme, look, extras);

    let controls = &extras.controls;
    let (title, artist, player) =
        display_fields_for(model.media.as_ref(), controls.identity.as_deref());
    // Track-change: outgoing header slides left/fades while the incoming
    // one settles in from the right (14dp of travel over the tween).
    let slide = look.dp(14.0);
    match &model.track_transition {
        Some(tr) => {
            let t = tr.t.clamp(0.0, 1.0);
            draw_track_header(
                &mut scene,
                &layout,
                look,
                theme,
                model,
                extras,
                &tr.from.title,
                &tr.from.artist,
                &tr.from.player,
                -slide * t,
                1.0 - t,
                false,
            );
            draw_track_header(
                &mut scene,
                &layout,
                look,
                theme,
                model,
                extras,
                &title,
                &artist,
                &player,
                slide * (1.0 - t),
                t,
                true,
            );
        }
        None => draw_track_header(
            &mut scene, &layout, look, theme, model, extras, &title, &artist, &player, 0.0, 1.0,
            true,
        ),
    }

    let has_media = model.media.is_some();
    let anim = extras.anim.as_ref();
    let btn_state =
        |btn: Option<&IconButtonAnim>, hov: bool, prs: bool, active: bool, fill: f32| {
            if let Some(a) = btn {
                (
                    a.hover_t,
                    a.press_t,
                    a.radius_t,
                    a.icon_scale,
                    a.jelly_stretch,
                    a.tint_t,
                    a.fill,
                )
            } else {
                (
                    if hov { 1.0 } else { 0.0 },
                    if prs { 1.0 } else { 0.0 },
                    if prs { 1.0 } else { 0.0 },
                    if prs { 0.92 } else { 1.0 },
                    0.0,
                    if active { 1.0 } else { 0.0 },
                    fill,
                )
            }
        };

    if has_media && controls.volume_supported() {
        let vol = controls.volume.unwrap_or(0.0);
        let vol_able = controls.can_set_volume();
        let (vh, vp, vr, vs, vj, vt, _) = btn_state(
            anim.map(|a| &a.volume_mute),
            vol_able && model.hover == Some(MediaDialogAction::VolumeMute),
            vol_able && model.pressed == Some(MediaDialogAction::VolumeMute),
            vol_able
                && matches!(
                    model.hover,
                    Some(MediaDialogAction::VolumeMute | MediaDialogAction::VolumeSlider)
                ),
            0.0,
        );
        let mute_color = if vol_able {
            lerp_color(
                rgba(theme.on_surface_variant, 1.0),
                rgba(theme.primary, 1.0),
                vt,
            )
        } else {
            color_alpha(rgba(theme.on_surface_variant, 1.0), 0.38)
        };
        let (mute_box, mute_rad) = draw_icon_button_animated(
            &mut scene,
            layout.volume_mute,
            volume_glyph_for(vol),
            look.dp(18.0).max(14.0),
            mute_color,
            look,
            vh,
            vp,
            vr,
            vs,
            vj,
            0.0,
            None,
        );
        paint_ripple(
            &mut scene,
            extras,
            MediaRippleHit::Action(MediaDialogAction::VolumeMute),
            mute_box,
            mute_rad,
            mute_color,
        );
        let vol_hot_t = anim.map_or_else(
            || {
                if vol_able
                    && (model.hover == Some(MediaDialogAction::VolumeSlider)
                        || model.pressed == Some(MediaDialogAction::VolumeSlider))
                {
                    1.0
                } else {
                    0.0
                }
            },
            |a| a.volume_hot_t,
        );
        let vol_press_t = anim.map_or_else(
            || {
                if vol_able && model.pressed == Some(MediaDialogAction::VolumeSlider) {
                    1.0
                } else {
                    0.0
                }
            },
            |a| a.volume_press_t,
        );
        paint_volume_slider(
            &mut scene,
            layout.volume_slider,
            anim.filter(|a| a.volume_display_ready)
                .map_or(vol, |a| a.volume_display as f64),
            vol_hot_t,
            vol_press_t,
            vol_able,
            theme,
            look,
        );
    }

    let (ch, cp, cr, cs, cj, _, _) = btn_state(
        anim.map(|a| &a.close),
        model.hover == Some(MediaDialogAction::Close),
        model.pressed == Some(MediaDialogAction::Close),
        false,
        0.0,
    );
    let close_color = rgba(theme.on_surface_variant, 1.0);
    let (close_box, close_rad) = draw_icon_button_animated(
        &mut scene,
        layout.close,
        "close",
        look.dp(18.0).max(15.0),
        close_color,
        look,
        ch,
        cp,
        cr,
        cs,
        cj,
        0.0,
        None,
    );
    paint_ripple(
        &mut scene,
        extras,
        MediaRippleHit::Action(MediaDialogAction::Close),
        close_box,
        close_rad,
        close_color,
    );
    let (lyrics_button, queue_button) = player_page_buttons(&layout, look);
    let extra_icon = look.dp(17.0).max(14.0);
    let (lh, lp, lr, ls, lj, _, _) = btn_state(
        anim.map(|a| &a.lyrics),
        extras.hover_extra == Some(MediaDialogExtraAction::OpenLyrics),
        extras.pressed_extra == Some(MediaDialogExtraAction::OpenLyrics),
        false,
        0.0,
    );
    let (lyrics_box, lyrics_rad) = draw_icon_button_animated(
        &mut scene,
        lyrics_button,
        "lyrics",
        extra_icon,
        close_color,
        look,
        lh,
        lp,
        lr,
        ls,
        lj,
        0.0,
        None,
    );
    paint_ripple(
        &mut scene,
        extras,
        MediaRippleHit::Extra(MediaDialogExtraAction::OpenLyrics),
        lyrics_box,
        lyrics_rad,
        close_color,
    );
    let (qh, qp, qr, qs, qj, _, _) = btn_state(
        anim.map(|a| &a.queue),
        extras.hover_extra == Some(MediaDialogExtraAction::OpenQueue),
        extras.pressed_extra == Some(MediaDialogExtraAction::OpenQueue),
        false,
        0.0,
    );
    let (queue_box, queue_rad) = draw_icon_button_animated(
        &mut scene,
        queue_button,
        "list",
        extra_icon,
        close_color,
        look,
        qh,
        qp,
        qr,
        qs,
        qj,
        0.0,
        None,
    );
    paint_ripple(
        &mut scene,
        extras,
        MediaRippleHit::Extra(MediaDialogExtraAction::OpenQueue),
        queue_box,
        queue_rad,
        close_color,
    );

    paint_progress(&mut scene, &layout, model, theme, look, extras);

    // Transport: shuffle (outer left), previous / play-pause / next (center), repeat (outer right).
    let accent_ink = rgba(theme.primary, 1.0);
    let muted_ink = color_alpha(rgba(theme.on_surface_variant, 1.0), 0.62);
    let enabled_ink = rgba(theme.on_surface, 1.0);
    let disabled_ink = color_alpha(enabled_ink, 0.38);
    let outer_glyph = look.dp(18.0).max(15.0);
    let side_glyph = look.dp(20.0).max(17.0);

    if has_media && controls.shuffle_supported() {
        let shuffle_on = controls.shuffle == Some(true);
        let shuffle_able = controls.can_set_shuffle();
        let (sh, sp, sr, ss, sj, st, sf) = btn_state(
            anim.map(|a| &a.shuffle),
            shuffle_able && model.hover == Some(MediaDialogAction::Shuffle),
            shuffle_able && model.pressed == Some(MediaDialogAction::Shuffle),
            shuffle_on,
            if shuffle_on { 1.0 } else { 0.0 },
        );
        let ink = if shuffle_able {
            lerp_color(muted_ink, accent_ink, st)
        } else {
            color_alpha(lerp_color(muted_ink, accent_ink, st), 0.38)
        };
        let pill = (st > 0.005)
            .then(|| color_alpha(accent_ink, if shuffle_able { 0.16 * st } else { 0.08 * st }));
        let (box_rect, rad) = draw_icon_button_animated(
            &mut scene,
            layout.shuffle,
            "shuffle",
            outer_glyph,
            ink,
            look,
            sh,
            sp,
            sr,
            ss,
            sj,
            sf,
            pill,
        );
        if shuffle_able {
            paint_ripple(
                &mut scene,
                extras,
                MediaRippleHit::Action(MediaDialogAction::Shuffle),
                box_rect,
                rad,
                ink,
            );
        }
    }

    let prev_able = has_media && controls.can_go_previous_now();
    let (ph, pp, pr, ps, pj, _, _) = btn_state(
        anim.map(|a| &a.previous),
        prev_able && model.hover == Some(MediaDialogAction::Previous),
        prev_able && model.pressed == Some(MediaDialogAction::Previous),
        false,
        1.0,
    );
    let prev_ink = if prev_able { enabled_ink } else { disabled_ink };
    let (prev_box, prev_rad) = draw_icon_button_animated(
        &mut scene,
        layout.previous,
        "skip_previous",
        side_glyph,
        prev_ink,
        look,
        ph,
        pp,
        pr,
        ps,
        pj,
        1.0,
        None,
    );
    if prev_able {
        paint_ripple(
            &mut scene,
            extras,
            MediaRippleHit::Action(MediaDialogAction::Previous),
            prev_box,
            prev_rad,
            enabled_ink,
        );
    }

    let next_able = has_media && controls.can_go_next_now();
    let (nh, np, nr, ns, nj, _, _) = btn_state(
        anim.map(|a| &a.next),
        next_able && model.hover == Some(MediaDialogAction::Next),
        next_able && model.pressed == Some(MediaDialogAction::Next),
        false,
        1.0,
    );
    let next_ink = if next_able { enabled_ink } else { disabled_ink };
    let (next_box, next_rad) = draw_icon_button_animated(
        &mut scene,
        layout.next,
        "skip_next",
        side_glyph,
        next_ink,
        look,
        nh,
        np,
        nr,
        ns,
        nj,
        1.0,
        None,
    );
    if next_able {
        paint_ripple(
            &mut scene,
            extras,
            MediaRippleHit::Action(MediaDialogAction::Next),
            next_box,
            next_rad,
            enabled_ink,
        );
    }

    if has_media && controls.loop_supported() {
        let loop_mode = controls.loop_status.unwrap_or(LoopStatus::None);
        let repeat_on = loop_mode != LoopStatus::None;
        let repeat_able = controls.can_set_loop();
        let repeat_glyph = if loop_mode == LoopStatus::Track {
            "repeat_one"
        } else {
            "repeat"
        };
        let (rh, rp, rr, rs, rj, rt, rf) = btn_state(
            anim.map(|a| &a.repeat),
            repeat_able && model.hover == Some(MediaDialogAction::Repeat),
            repeat_able && model.pressed == Some(MediaDialogAction::Repeat),
            repeat_on,
            if repeat_on { 1.0 } else { 0.0 },
        );
        let ink = if repeat_able {
            lerp_color(muted_ink, accent_ink, rt)
        } else {
            color_alpha(lerp_color(muted_ink, accent_ink, rt), 0.38)
        };
        let pill = (rt > 0.005)
            .then(|| color_alpha(accent_ink, if repeat_able { 0.16 * rt } else { 0.08 * rt }));
        let (box_rect, rad) = draw_icon_button_animated(
            &mut scene,
            layout.repeat,
            repeat_glyph,
            outer_glyph,
            ink,
            look,
            rh,
            rp,
            rr,
            rs,
            rj,
            rf,
            pill,
        );
        if repeat_able {
            paint_ripple(
                &mut scene,
                extras,
                MediaRippleHit::Action(MediaDialogAction::Repeat),
                box_rect,
                rad,
                ink,
            );
        }
    }

    let play_able = has_media && controls.can_toggle_playing();
    let play_hover = play_able && model.hover == Some(MediaDialogAction::PlayPause);
    let play_pressed = play_able && model.pressed == Some(MediaDialogAction::PlayPause);
    let scale = if play_able { model.play_scale } else { 1.0 };
    let play_w = layout.play.w * scale;
    let play_h = layout.play.h * scale;
    let play_rect = Rect {
        x: layout.play.cx() - play_w * 0.5,
        y: layout.play.cy() - play_h * 0.5,
        w: play_w,
        h: play_h,
    };
    let base_radius = play_h * 0.5;
    let play_radius = if play_able {
        glint::widgets::press_corner_radius(
            base_radius,
            layout.play.h.min(layout.play.w),
            model.play_radius_t,
        )
    } else {
        base_radius
    };
    let play_fill = if play_able {
        rgba(theme.primary, 1.0)
    } else {
        color_alpha(rgba(theme.primary, 1.0), 0.4)
    };
    scene.round_rect(
        play_rect.x,
        play_rect.y,
        play_rect.w,
        play_rect.h,
        play_radius,
        play_fill,
    );
    if play_able && (play_hover || play_pressed) {
        let layer = rgba(
            theme.on_primary,
            if play_pressed {
                STATE_PRESSED
            } else {
                STATE_HOVER
            },
        );
        scene.round_rect(
            play_rect.x,
            play_rect.y,
            play_rect.w,
            play_rect.h,
            play_radius,
            layer,
        );
    }
    if play_able {
        paint_ripple(
            &mut scene,
            extras,
            MediaRippleHit::Action(MediaDialogAction::PlayPause),
            play_rect,
            play_radius,
            rgba(theme.on_primary, 1.0),
        );
    }
    let playing = model
        .media
        .as_ref()
        .is_some_and(|media| media.status == PlaybackState::Playing);
    let play_glyph = if playing { "pause" } else { "play_arrow" };
    let glyph_size = (layout.play.h * 0.5 * scale).max(16.0);
    // Track-change: when play state flipped with the track, crossfade the
    // glyphs instead of swapping mid-bounce.
    if let Some(tr) = &model.track_transition {
        if tr.from.playing != playing {
            let old_glyph = if tr.from.playing {
                "pause"
            } else {
                "play_arrow"
            };
            scene.text_anchored(
                layout.play.cx(),
                icon_vcenter(layout.play.cy(), glyph_size),
                old_glyph,
                glyph_size,
                400,
                color_alpha(rgba(theme.on_primary, 1.0), 1.0 - tr.t),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            if let Some(last) = scene.texts.last_mut() {
                last.symbol_filled = true;
            }
        }
    }
    scene.text_anchored(
        layout.play.cx(),
        icon_vcenter(layout.play.cy(), glyph_size),
        play_glyph,
        glyph_size,
        400,
        if play_able {
            let a = model
                .track_transition
                .as_ref()
                .filter(|tr| tr.from.playing != playing)
                .map_or(1.0, |tr| tr.t);
            rgba(theme.on_primary, a)
        } else {
            color_alpha(rgba(theme.on_primary, 1.0), 0.45)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }

    if look.bar.audio_meters && layout.viz_strip.is_none() {
        if let Some(frame) = extras.visualizer.as_ref() {
            if frame.levels.len() > 1 && (frame.active || frame.max_level() > 0.01) {
                let visualizer_area = Rect {
                    x: layout.cover.x + look.dp(6.0),
                    y: layout.cover.y + layout.cover.h * 0.58,
                    w: (layout.cover.w - look.dp(12.0)).max(1.0),
                    h: (layout.cover.h * 0.34).max(1.0),
                };
                let bars = visualizer_bar_rects(visualizer_area, &frame.levels, 16);
                for bar in bars {
                    scene.round_rect(
                        bar.x,
                        bar.y,
                        bar.w,
                        bar.h,
                        bar.w * 0.5,
                        rgba(theme.primary, if frame.active { 0.9 } else { 0.5 }),
                    );
                }
            }
        }
    }
    // Lucid viz strip: centered dotted line at rest, rounded bars with sound,
    // plus a smooth hover highlight hinting that double-click opens the EQ.
    if let Some(strip) = layout.viz_strip.filter(|_| look.bar.audio_meters) {
        let viz_h = extras.viz_hover_t.clamp(0.0, 1.0);
        if viz_h > 0.01 {
            let pad_x = look.dp(6.0);
            let pad_y = look.dp(3.0);
            let halo = Rect {
                x: strip.x - pad_x,
                y: strip.y - pad_y,
                w: strip.w + pad_x * 2.0,
                h: strip.h + pad_y * 2.0,
            };
            scene.outlined_round_rect(
                halo.x,
                halo.y,
                halo.w,
                halo.h,
                halo.h * 0.5,
                look.dp(0.9).max(0.75),
                rgba(theme.primary, 0.08 * viz_h),
                rgba(theme.primary, 0.24 * viz_h),
            );
        }
        let bar_w = look.dp(5.0).max(2.0);
        let max_count = ((strip.w / (bar_w * 2.0)).floor() as usize).clamp(8, 36);
        let levels = extras
            .visualizer
            .as_ref()
            .filter(|frame| frame.levels.len() > 1 && (frame.active || frame.max_level() > 0.01))
            .map(|frame| frame.levels.as_ref())
            .unwrap_or(&[]);
        let count = if levels.len() > 1 {
            levels.len().clamp(8, max_count)
        } else {
            24.min(max_count)
        };
        let bars = visualizer_centered_bar_rects(strip, levels, count, bar_w);
        for bar in bars {
            let level = if strip.h > 0.0 && bar.h > bar_w + 0.01 {
                bar.h / strip.h
            } else {
                0.0
            };
            let base_alpha = 0.30 + 0.70 * (level * 2.0).min(1.0);
            let boosted_alpha = (base_alpha + 0.22 * viz_h).clamp(0.0, 1.0);
            scene.round_rect(
                bar.x,
                bar.y,
                bar.w,
                bar.h,
                bar.w * 0.5,
                lerp_color(
                    rgba(theme.primary, boosted_alpha),
                    [1.0, 1.0, 1.0, boosted_alpha],
                    viz_h * 0.22,
                ),
            );
        }
        if viz_h > 0.04 {
            let badge_h = look.dp(17.0);
            let badge_size = look.fs(9.5).max(8.5);
            let label = "EQ";
            let badge_w =
                look.dp(18.0) + text_width_weighted(label, badge_size, 700) + look.dp(6.0);
            let bx = strip.cx() - badge_w * 0.5;
            let by = strip.cy() - badge_h * 0.5;
            scene.outlined_round_rect(
                bx,
                by,
                badge_w,
                badge_h,
                badge_h * 0.5,
                look.dp(0.9).max(0.75),
                color_alpha(rgba(theme.surface_container_highest, 0.94), viz_h),
                color_alpha(rgba(theme.primary, 0.50), viz_h),
            );
            scene.text_anchored(
                bx + look.dp(10.0),
                icon_vcenter(by + badge_h * 0.5, look.dp(11.0)),
                "equalizer",
                look.dp(11.0),
                500,
                color_alpha(rgba(theme.primary, 1.0), viz_h),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.text(
                bx + look.dp(17.0),
                text_vcenter(by + badge_h * 0.5, badge_size),
                label,
                badge_size,
                700,
                color_alpha(rgba(theme.on_surface, 0.96), viz_h),
                FontFamily::Sans,
            );
        }
    }
    if let Some(percent) = extras.volume_percent {
        let label = format!("Vol {percent}%");
        let size = look.fs(11.0).max(9.5);
        let glyph = if percent == 0 {
            "volume_off"
        } else if percent < 50 {
            "volume_down"
        } else {
            "volume_up"
        };
        let chip_w = text_width(&label, size) + look.dp(28.0);
        let chip_h = look.dp(18.0).max(16.0);
        let row_cy = layout.time_y + line_height(look.fs(11.5).max(9.5)) * 0.5;
        let chip = Rect {
            x: layout.panel.cx() - chip_w * 0.5,
            y: row_cy - chip_h * 0.5,
            w: chip_w.min(layout.content_w * 0.5).max(1.0),
            h: chip_h,
        };
        scene.round_rect(
            chip.x,
            chip.y,
            chip.w,
            chip.h,
            chip.h * 0.5,
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92),
        );
        scene.text(
            chip.x + look.dp(6.0),
            icon_vcenter(chip.cy(), size),
            glyph,
            size,
            400,
            rgba(theme.on_surface, 1.0),
            FontFamily::Icons,
        );
        scene.text(
            chip.x + look.dp(20.0),
            text_vcenter(chip.cy(), size),
            label,
            size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
    }
    if let Some(seek_ms) = extras.seek_preview_ms {
        let size = look.fs(11.0).max(9.5);
        let label = format!("→ {}", format_time_ms(seek_ms));
        let text_h = line_height(size);
        let y = layout.progress.y - text_h - look.dp(4.0);
        scene.text(
            layout.progress.x,
            y,
            label,
            size,
            600,
            rgba(theme.primary, 1.0),
            FontFamily::Sans,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
    }

    scene
}

fn paint_lyrics_empty_state(
    scene: &mut Scene,
    body: Rect,
    theme: &ThemePalette,
    look: &LookConfig,
    icon: &str,
    message: &str,
) {
    let icon_size = look.dp(34.0).max(22.0);
    let icon_cy = body.cy() - look.dp(18.0);
    scene.text_anchored(
        body.cx(),
        icon_vcenter(icon_cy, icon_size),
        icon,
        icon_size,
        400,
        rgba(theme.on_surface_variant, 0.45),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let size = look.fs(14.0).max(11.0);
    scene.text_anchored(
        body.cx(),
        text_vcenter(body.cy() + look.dp(22.0), size),
        message,
        size,
        520,
        rgba(theme.on_surface_variant, 0.82),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_lyrics_pause_dots(
    scene: &mut Scene,
    left: f32,
    cy: f32,
    font_size: f32,
    gap01: f32,
    elapsed_secs: f32,
    theme: &ThemePalette,
    current: bool,
    fade: f32,
) {
    let radius = (font_size * 0.11).max(1.5);
    let spacing = radius * 3.6;
    let progress = gap01.clamp(0.0, 1.0);
    for index in 0..3 {
        let fill = status::interlude_dot_fill(progress, index);
        let swell = if current {
            status::interlude_dot_swell(progress, index, elapsed_secs)
        } else {
            0.0
        };
        let r = (radius * (1.0 + swell)).max(0.4);
        let alpha = if current {
            (0.32 + 0.68 * fill) * fade
        } else {
            0.32 * fade
        };
        let cx = left + radius + index as f32 * spacing;
        scene.circle(cx, cy, r, rgba(theme.primary, alpha));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_media_word(
    scene: &mut Scene,
    wb: &LyricsWordBox,
    pos: u64,
    size: f32,
    width: f32,
    x: f32,
    top: f32,
    unsung: Rgba,
    bright: Rgba,
    glow_color: Rgba,
    glow_radius: f32,
    active: bool,
) {
    if !active {
        scene.text(
            x,
            top,
            &wb.text,
            size,
            LYRICS_WEIGHT,
            unsung,
            FontFamily::Sans,
        );
        return;
    }
    let word = LyricWord {
        text: wb.text.clone(),
        start_ms: wb.start_ms,
        end_ms: wb.end_ms,
        space_after: true,
    };
    const MIN_GLOW_MS: u64 = 600;
    const MAX_GLOW_MS: u64 = 1200;
    let duration_ms = wb.end_ms.saturating_sub(wb.start_ms);
    let long_w = if duration_ms < MIN_GLOW_MS {
        0.0
    } else {
        ((duration_ms - MIN_GLOW_MS) as f32 / (MAX_GLOW_MS - MIN_GLOW_MS) as f32).clamp(0.0, 1.0)
    };
    let frac = word_sung_fraction(&word, pos);
    let is_wave = long_w > 0.01 && frac > 0.0 && frac < 1.0;
    let wave_amp = (2.0 + 4.0 * long_w) * (size / 22.0).max(0.75);
    let pin = long_w > 0.01;
    if frac <= 0.0 {
        scene.text(
            x,
            top,
            &wb.text,
            size,
            LYRICS_WEIGHT,
            unsung,
            FontFamily::Sans,
        );
        if pin {
            scene.pin_last_text_subpixel();
        }
        return;
    }
    if frac >= 1.0 {
        scene.text(
            x,
            top,
            &wb.text,
            size,
            LYRICS_WEIGHT,
            bright,
            FontFamily::Sans,
        );
        if pin {
            scene.pin_last_text_subpixel();
        }
        return;
    }
    scene.text(
        x,
        top,
        &wb.text,
        size,
        LYRICS_WEIGHT,
        unsung,
        FontFamily::Sans,
    );
    if is_wave {
        scene.text_glyph_wave(frac, wave_amp, 0.0);
    } else if pin {
        scene.pin_last_text_subpixel();
    }
    let sung_w = (width * frac).max(0.25);
    let feather = (width * 0.16).clamp(0.75, 2.5);
    let start = (sung_w - feather).max(0.0);
    scene.text(
        x,
        top,
        &wb.text,
        size,
        LYRICS_WEIGHT,
        bright,
        FontFamily::Sans,
    );
    if let Some(item) = scene.texts.last_mut() {
        if sung_w < width - 0.25 {
            item.fade_right = Some((start, sung_w.max(start + 0.25)));
        }
    }
    if is_wave {
        scene.text_glow(glow_color, glow_radius, 1.4);
        scene.text_glyph_wave(frac, wave_amp, long_w);
    } else {
        let pulse = word_glow_pulse(&word, pos);
        if pulse > 0.01 {
            scene.text_glow(glow_color, glow_radius, (pulse * 2.0).clamp(0.0, 4.0));
        }
    }
}

/// Monotone cubic Hermite interpolation (Fritsch–Carlson): produces silky
/// C¹ curves through every band node with zero overshoot on flat plateaus.
fn monotone_cubic_samples(points: &[(f32, f32)], steps_per_seg: usize) -> Vec<(f32, f32)> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let mut dx = Vec::with_capacity(n - 1);
    let mut dy = Vec::with_capacity(n - 1);
    let mut m = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let dxi = (points[i + 1].0 - points[i].0).max(1e-4);
        let dyi = points[i + 1].1 - points[i].1;
        dx.push(dxi);
        dy.push(dyi);
        m.push(dyi / dxi);
    }
    let mut t = vec![0.0f32; n];
    t[0] = 0.0;
    t[n - 1] = 0.0;
    for i in 1..n - 1 {
        if m[i - 1] * m[i] <= 0.0 {
            t[i] = 0.0;
        } else {
            let w1 = 2.0 * dx[i] + dx[i - 1];
            let w2 = dx[i] + 2.0 * dx[i - 1];
            t[i] = (w1 + w2) / (w1 / m[i - 1] + w2 / m[i]);
        }
    }
    let mut out = Vec::with_capacity((n - 1) * steps_per_seg + 1);
    for i in 0..n - 1 {
        let x0 = points[i].0;
        let y0 = points[i].1;
        let y1 = points[i + 1].1;
        let h = dx[i];
        let m0 = t[i];
        let m1 = t[i + 1];
        for s in 0..steps_per_seg {
            let u = s as f32 / steps_per_seg as f32;
            let u2 = u * u;
            let u3 = u2 * u;
            let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
            let h10 = u3 - 2.0 * u2 + u;
            let h01 = -2.0 * u3 + 3.0 * u2;
            let h11 = u3 - u2;
            let x = x0 + u * h;
            let y = h00 * y0 + h10 * h * m0 + h01 * y1 + h11 * h * m1;
            out.push((x, y));
        }
    }
    out.push(points[n - 1]);
    out
}

fn normalized_shape_from_poly(
    points: &[(f32, f32)],
) -> Option<(f32, f32, f32, f32, glint::shapes::ShapeGeometry)> {
    if points.len() < 3 || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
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
    if !(w.is_finite() && h.is_finite()) || w <= 0.01 || h <= 0.01 {
        return None;
    }
    let mut cubics = Vec::with_capacity(points.len());
    let mut sum = [0.0f32; 2];
    for (idx, &(x, y)) in points.iter().enumerate() {
        let a = ((x - min_x) / w, (y - min_y) / h);
        let (bx, by) = points[(idx + 1) % points.len()];
        let b = ((bx - min_x) / w, (by - min_y) / h);
        sum[0] += a.0;
        sum[1] += a.1;
        if (a.0 - b.0).abs() > 1e-6 || (a.1 - b.1).abs() > 1e-6 {
            cubics.push(glint::shapes::Cubic::straight_line(a.0, a.1, b.0, b.1));
        }
    }
    if cubics.is_empty() {
        return None;
    }
    let inv = 1.0 / points.len() as f32;
    Some((
        min_x,
        min_y,
        w,
        h,
        glint::shapes::ShapeGeometry {
            cubics,
            center: [sum[0] * inv, sum[1] * inv],
        },
    ))
}

fn stroked_curve_ribbon(
    samples: &[(f32, f32)],
    half_thickness: f32,
) -> Option<(f32, f32, f32, f32, glint::shapes::ShapeGeometry)> {
    if samples.len() < 2 || half_thickness <= 0.05 {
        return None;
    }
    let mut upper = Vec::with_capacity(samples.len());
    let mut lower = Vec::with_capacity(samples.len());
    for i in 0..samples.len() {
        let prev = samples[i.saturating_sub(1)];
        let next = samples[(i + 1).min(samples.len() - 1)];
        let dx = next.0 - prev.0;
        let dy = next.1 - prev.1;
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let nx = -dy / len * half_thickness;
        let ny = dx / len * half_thickness;
        upper.push((samples[i].0 + nx, samples[i].1 + ny));
        lower.push((samples[i].0 - nx, samples[i].1 - ny));
    }
    let mut poly = upper;
    poly.extend(lower.into_iter().rev());
    normalized_shape_from_poly(&poly)
}

fn format_db(db: f32) -> String {
    let rounded = (db * 2.0).round() * 0.5;
    if rounded.abs() < 0.05 {
        "0.0".to_owned()
    } else if rounded > 0.0 {
        format!("+{rounded:.1}")
    } else {
        format!("{rounded:.1}")
    }
}

pub fn media_dialog_equalizer_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let eq_layout = eq_view_layout(&layout, look);
    let mut scene = Scene::new([0.0; 4]);
    let white: Rgba = [1.0, 1.0, 1.0, 1.0];
    let accent = rgba(theme.primary, 1.0);
    let enabled_t = extras.eq_enabled_t.clamp(0.0, 1.0);
    let active_dim = 0.44 + 0.56 * enabled_t;
    let intro = extras.eq_intro_t.clamp(0.0, 1.0);
    let eff_accent = lerp_color(rgba(theme.on_surface_variant, 0.72), accent, enabled_t);

    // Material 3 Expressive bottom sheet container (top corners 28dp).
    let sheet = eq_layout.sheet;
    let top_r = look.rad(28.0).min(layout.radius.max(20.0));
    let bot_r = layout.radius;
    if include_panel {
        scene.outlined_round_rect_radii(
            sheet.x,
            sheet.y,
            sheet.w,
            sheet.h,
            [top_r, top_r, bot_r, bot_r],
            look.dp(1.0).max(0.75),
            rgba(theme.surface_container_high, 0.985),
            rgba(theme.outline_variant, 0.42),
        );
    }

    // Centered M3 drag handle pill.
    let dh = eq_layout.drag_handle;
    scene.round_rect(
        dh.x,
        dh.y,
        dh.w,
        dh.h,
        dh.h * 0.5,
        rgba(theme.on_surface_variant, 0.42),
    );

    // Header: "← Go back" breadcrumb on left + status dot + tune + reset + M3 Expressive switch.
    let bb = eq_layout.back_btn;
    let bb_hover = extras.hover_extra == Some(MediaDialogExtraAction::Back);
    let bb_press = extras.pressed_extra == Some(MediaDialogExtraAction::Back);
    let bb_r = bb.h * 0.5;
    if bb_hover || bb_press {
        scene.round_rect(
            bb.x,
            bb.y,
            bb.w,
            bb.h,
            bb_r,
            rgba(theme.on_surface, if bb_press { 0.14 } else { 0.08 }),
        );
    } else {
        scene.round_rect(
            bb.x,
            bb.y,
            bb.w,
            bb.h,
            bb_r,
            rgba(theme.secondary_container, 0.48),
        );
    }
    scene.text_anchored(
        bb.x + look.dp(13.0),
        icon_vcenter(bb.cy(), look.dp(15.5)),
        "arrow_back",
        look.dp(15.5),
        500,
        rgba(theme.on_secondary_container, 0.96),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let bb_size = look.fs(12.5).max(10.5);
    scene.text(
        bb.x + look.dp(24.0),
        text_vcenter(bb.cy(), bb_size),
        "Go back",
        bb_size,
        620,
        rgba(theme.on_secondary_container, 0.96),
        FontFamily::Sans,
    );

    // Header utility icon buttons: open full EasyEffects UI & Reset to Flat.
    for (rect, icon, action) in [
        (
            eq_layout.open_ee_btn,
            "tune",
            MediaDialogExtraAction::EqOpenEasyEffects,
        ),
        (
            eq_layout.reset_btn,
            "restart_alt",
            MediaDialogExtraAction::EqReset,
        ),
    ] {
        let hovered = extras.hover_extra == Some(action);
        let pressed = extras.pressed_extra == Some(action);
        draw_icon_button_animated(
            &mut scene,
            rect,
            icon,
            look.dp(15.5).max(13.0),
            rgba(theme.on_surface_variant, if hovered { 1.0 } else { 0.85 }),
            look,
            if hovered { 1.0 } else { 0.0 },
            if pressed { 1.0 } else { 0.0 },
            if pressed { 0.5 } else { 0.0 },
            if pressed { 0.90 } else { 1.0 },
            0.0,
            0.0,
            None,
        );
    }

    // Compact M3 Expressive Switch — thumb stays strictly inside the track
    // with a soft state-layer halo on hover instead of bulging past the edge.
    let sw = eq_layout.power_switch;
    let sw_hover = extras.hover_extra == Some(MediaDialogExtraAction::EqToggleEnabled);
    let sw_press = extras.pressed_extra == Some(MediaDialogExtraAction::EqToggleEnabled);
    let sw_track = lerp_color(
        rgba(theme.surface_container_highest, 1.0),
        accent,
        enabled_t,
    );
    let sw_border = lerp_color(rgba(theme.outline, 0.85), accent, enabled_t);
    scene.outlined_round_rect(
        sw.x,
        sw.y,
        sw.w,
        sw.h,
        sw.h * 0.5,
        look.dp(1.5).max(1.2),
        sw_track,
        sw_border,
    );
    if sw_hover || sw_press {
        scene.round_rect(
            sw.x,
            sw.y,
            sw.w,
            sw.h,
            sw.h * 0.5,
            rgba(
                if enabled_t > 0.5 {
                    theme.on_primary
                } else {
                    theme.on_surface
                },
                if sw_press { 0.14 } else { 0.08 },
            ),
        );
    }
    let inset = look.dp(3.0).max(2.5);
    let thumb_r_off = (sw.h * 0.27).min(sw.h * 0.5 - inset);
    let thumb_r_on = (sw.h * 0.37).min(sw.h * 0.5 - inset);
    let thumb_r = thumb_r_off + (thumb_r_on - thumb_r_off) * enabled_t;
    let thumb_min_x = sw.x + sw.h * 0.5;
    let thumb_max_x = sw.right() - sw.h * 0.5;
    let thumb_cx = thumb_min_x + (thumb_max_x - thumb_min_x) * enabled_t;
    let thumb_color = lerp_color(
        rgba(theme.outline, 1.0),
        rgba(theme.on_primary, 1.0),
        enabled_t,
    );
    scene.circle(thumb_cx, sw.cy(), thumb_r, thumb_color);
    let sw_icon_sz = (thumb_r * 1.25).max(8.5);
    scene.text_anchored(
        thumb_cx,
        icon_vcenter(sw.cy(), sw_icon_sz),
        if enabled_t > 0.5 { "check" } else { "close" },
        sw_icon_sz,
        600,
        if enabled_t > 0.5 {
            accent
        } else {
            rgba(theme.surface_container_highest, 1.0)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );

    // Main EQ curve & faders M3 tonal card.
    let card = eq_layout.curve_card;
    let card_r = look.rad(22.0);
    scene.outlined_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        card_r,
        look.dp(1.0).max(0.75),
        rgba(theme.surface_container, 0.92),
        rgba(theme.outline_variant, 0.28),
    );

    // Horizontal dB gridlines (+12, +6, 0, -6, -12) with emphasized 0 dB center.
    let grid_left = eq_layout.fader_area.x - look.dp(2.0);
    let grid_right = eq_layout.fader_area.right() + look.dp(2.0);
    let zero_y = eq_y_for_db(eq_layout.fader_area, 0.0);
    for db in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
        let gy = eq_y_for_db(eq_layout.fader_area, db);
        let is_zero = db.abs() < 0.1;
        let line_h = if is_zero {
            look.dp(1.25).max(1.0)
        } else {
            look.dp(0.75).max(0.6)
        };
        let line_col = if is_zero {
            color_alpha(eff_accent, 0.34 * active_dim)
        } else {
            rgba(theme.outline_variant, 0.20)
        };
        scene.round_rect(
            grid_left,
            gy - line_h * 0.5,
            grid_right - grid_left,
            line_h,
            line_h * 0.5,
            line_col,
        );
    }

    // Smooth monotone cubic Hermite response curve (zero overshoot, high
    // tessellation + concentric Gaussian-feathered AA ribbon stack for crisp,
    // stair-step-free diagonals).
    let mut nodes: Vec<(f32, f32)> = Vec::with_capacity(status::equalizer::EQ_BANDS + 2);
    let first_y = eq_y_for_db(eq_layout.fader_area, extras.eq_display_bands[0] * intro);
    nodes.push((grid_left, first_y));
    for i in 0..status::equalizer::EQ_BANDS {
        let tr = eq_layout.band_tracks[i];
        let val = extras.eq_display_bands[i] * intro;
        nodes.push((tr.cx(), eq_y_for_db(tr, val)));
    }
    let last_y = eq_y_for_db(
        eq_layout.fader_area,
        extras.eq_display_bands[status::equalizer::EQ_BANDS - 1] * intro,
    );
    nodes.push((grid_right, last_y));
    let samples = monotone_cubic_samples(&nodes, 20);

    if samples.len() >= 2 {
        let mut area_poly = samples.clone();
        area_poly.push((grid_right, zero_y));
        area_poly.push((grid_left, zero_y));
        if let Some((bx, by, bw, bh, geo)) = normalized_shape_from_poly(&area_poly) {
            scene.shape_outline(
                bx,
                by,
                bw,
                bh,
                Arc::new(geo),
                color_alpha(eff_accent, 0.13 * active_dim),
            );
        }
        let any_drag = extras.eq_band_drag_t.iter().copied().fold(0.0f32, f32::max);
        let bloom_col = lerp_color(eff_accent, white, any_drag * 0.25);
        let core_col = lerp_color(eff_accent, white, 0.18 + 0.26 * any_drag);
        for (half_w, col, alpha) in [
            (
                look.dp(3.8 + 1.2 * any_drag),
                bloom_col,
                0.08 + 0.06 * any_drag,
            ),
            (
                look.dp(2.3 + 0.6 * any_drag),
                bloom_col,
                0.14 + 0.08 * any_drag,
            ),
            (look.dp(1.55), core_col, 0.34),
            (look.dp(0.95), core_col, 0.94),
        ] {
            if let Some((bx, by, bw, bh, geo)) = stroked_curve_ribbon(&samples, half_w) {
                scene.shape_outline(
                    bx,
                    by,
                    bw,
                    bh,
                    Arc::new(geo),
                    color_alpha(col, alpha * active_dim),
                );
            }
        }
    }

    // 10 Material 3 Expressive vertical sliders: thick capsule track, center-zero
    // active fill with clean handle gap, horizontal rounded-bar handle that grows,
    // blooms, and eases cleanly from accent to bright white when dragging.
    let lbl_size = look.fs(9.5).max(8.5);
    let mut readout: Option<(f32, f32, String, f32)> = None;
    for i in 0..status::equalizer::EQ_BANDS {
        let tr = eq_layout.band_tracks[i];
        let val = extras.eq_display_bands[i] * intro;
        let hover_t = extras.eq_band_hover_t[i].clamp(0.0, 1.0);
        let drag_t = extras.eq_band_drag_t[i].clamp(0.0, 1.0);
        let focus_t = hover_t.max(drag_t);
        let thumb_y = eq_y_for_db(tr, val);
        let tr_zero = eq_y_for_db(tr, 0.0);

        let handle_h = look.dp(5.0 + 1.0 * hover_t + 1.2 * drag_t);
        let handle_w = look.dp(15.5 + 3.0 * hover_t + 3.5 * drag_t);
        let gap = look.dp(3.5);
        let tw = tr.w + look.dp(1.5 * hover_t);
        let tx = tr.cx() - tw * 0.5;
        let track_r = tw * 0.5;

        // Inactive track split cleanly above and below the handle gap.
        let top_end = (thumb_y - handle_h * 0.5 - gap).min(tr.bottom());
        if top_end - tr.y > 2.0 {
            scene.round_rect(
                tx,
                tr.y,
                tw,
                top_end - tr.y,
                track_r,
                rgba(theme.surface_container_highest, 0.90),
            );
        }
        let bot_start = (thumb_y + handle_h * 0.5 + gap).max(tr.y);
        if tr.bottom() - bot_start > 2.0 {
            scene.round_rect(
                tx,
                bot_start,
                tw,
                tr.bottom() - bot_start,
                track_r,
                rgba(theme.surface_container_highest, 0.90),
            );
        }

        // Active capsule growing from 0 dB centerline (stops neatly at the handle gap).
        let fill_top = thumb_y.min(tr_zero);
        let fill_bot = thumb_y.max(tr_zero);
        let (active_top, active_bot) = if thumb_y < tr_zero {
            ((fill_top + handle_h * 0.5 + gap).min(tr_zero), tr_zero)
        } else {
            (tr_zero, (fill_bot - handle_h * 0.5 - gap).max(tr_zero))
        };
        if active_bot - active_top > 1.5 {
            let fill_color = color_alpha(
                lerp_color(eff_accent, white, 0.42 * drag_t + 0.08 * hover_t),
                active_dim,
            );
            if focus_t > 0.05 {
                scene.soft_shadow_round_rect(
                    tx,
                    active_top,
                    tw,
                    active_bot - active_top,
                    track_r,
                    look.dp(3.5 + 3.5 * drag_t),
                    color_alpha(
                        lerp_color(eff_accent, white, 0.4 * drag_t),
                        (0.20 * hover_t + 0.35 * drag_t) * active_dim,
                    ),
                );
            }
            scene.round_rect(
                tx,
                active_top,
                tw,
                active_bot - active_top,
                track_r,
                fill_color,
            );
        }

        // M3 Expressive horizontal pill handle with Gaussian glow & white-on-drag bloom.
        let hx = tr.cx() - handle_w * 0.5;
        let hy = thumb_y - handle_h * 0.5;
        let hr = handle_h * 0.5;
        let glow_alpha = ((0.18 + 0.26 * hover_t + 0.56 * drag_t) * active_dim).clamp(0.0, 0.92);
        let glow_sigma = look.dp(3.5 + 3.0 * hover_t + 6.0 * drag_t).max(2.0);
        let glow_col = lerp_color(eff_accent, white, 0.72 * drag_t);
        scene.soft_shadow_round_rect(
            hx,
            hy,
            handle_w,
            handle_h,
            hr,
            glow_sigma,
            color_alpha(glow_col, glow_alpha),
        );
        let handle_col = color_alpha(
            lerp_color(eff_accent, white, 0.16 * hover_t + 0.84 * drag_t),
            active_dim,
        );
        scene.round_rect(hx, hy, handle_w, handle_h, hr, handle_col);

        // Frequency label underneath.
        let lbl_col = lerp_color(
            rgba(theme.on_surface_variant, 0.82),
            lerp_color(accent, white, drag_t * 0.75),
            focus_t,
        );
        scene.text_anchored(
            tr.cx(),
            eq_layout.label_y + lbl_size * 0.5,
            status::equalizer::BAND_LABELS[i],
            lbl_size,
            if focus_t > 0.3 { 700 } else { 580 },
            lbl_col,
            FontFamily::Sans,
            TextAnchor::Center,
        );

        if focus_t > 0.08 {
            let candidate = (
                tr.cx(),
                hy - look.dp(6.0),
                format_db(extras.eq.bands[i]),
                focus_t,
            );
            if drag_t > 0.01 || readout.is_none() {
                readout = Some(candidate);
            }
        }
    }

    // Floating dB pill above the active/dragged band.
    if let Some((rx, ry_bot, text, alpha)) = readout {
        let p_size = look.fs(10.0).max(8.5);
        let p_h = look.dp(18.0).max(line_height(p_size) + look.dp(3.0));
        let p_w = text_width_weighted(&text, p_size, 700) + look.dp(12.0);
        let px = (rx - p_w * 0.5).clamp(card.x + look.dp(4.0), card.right() - p_w - look.dp(4.0));
        let py = (ry_bot - p_h).max(card.y + look.dp(3.0));
        scene.outlined_round_rect(
            px,
            py,
            p_w,
            p_h,
            p_h * 0.5,
            look.dp(1.0).max(0.75),
            color_alpha(rgba(theme.surface_container_highest, 0.98), alpha),
            color_alpha(accent, 0.55 * alpha),
        );
        scene.text_anchored(
            px + p_w * 0.5,
            text_vcenter(py + p_h * 0.5, p_size),
            text,
            p_size,
            700,
            color_alpha(rgba(theme.on_surface, 0.98), alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.tabular = true;
        }
    }

    // 2×4 M3 Expressive Preset Pills grid (matching Serpantinum).
    let chip_size = look.fs(11.0).max(9.5);
    let active_preset = extras.eq.matched_preset_name();
    for (i, preset) in status::equalizer::BUILTIN_PRESETS.iter().enumerate() {
        let r = eq_layout.preset_rects[i];
        let is_active = active_preset == preset.name;
        let is_hover = extras.hover_extra == Some(MediaDialogExtraAction::EqPreset(i));
        let is_press = extras.pressed_extra == Some(MediaDialogExtraAction::EqPreset(i));
        let rad = if is_press { look.rad(8.0) } else { r.h * 0.5 };
        if is_active {
            scene.soft_shadow_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                look.dp(4.0),
                color_alpha(eff_accent, 0.24 * active_dim),
            );
            scene.round_rect(r.x, r.y, r.w, r.h, rad, eff_accent);
        } else {
            let bg = if is_press {
                rgba(theme.secondary_container, 0.96)
            } else if is_hover {
                rgba(theme.secondary_container, 0.85)
            } else {
                rgba(theme.surface_container_highest, 0.72)
            };
            scene.round_rect(r.x, r.y, r.w, r.h, rad, bg);
        }
        let text_col = if is_active {
            rgba(theme.on_primary, 0.98)
        } else if is_hover || is_press {
            rgba(theme.on_secondary_container, 0.98)
        } else {
            rgba(theme.on_surface_variant, 0.92)
        };
        scene.text_anchored(
            r.cx(),
            text_vcenter(r.cy(), chip_size),
            preset.name,
            chip_size,
            if is_active { 700 } else { 580 },
            text_col,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // M3 Expressive Preamp horizontal slider with vertical pill handle & gap.
    let pr = eq_layout.preamp_row;
    let pt = eq_layout.preamp_track;
    let p_hover = extras.eq_preamp_hover_t.clamp(0.0, 1.0);
    let p_drag = extras.eq_preamp_drag_t.clamp(0.0, 1.0);
    let p_lbl_size = look.fs(11.0).max(9.5);
    scene.text(
        pr.x + look.dp(2.0),
        text_vcenter(pr.cy(), p_lbl_size),
        "Preamp",
        p_lbl_size,
        600,
        rgba(theme.on_surface_variant, 0.90),
        FontFamily::Sans,
    );
    let th = pt.h + look.dp(1.0 * p_hover);
    let ty = pt.cy() - th * 0.5;
    let p_frac = ((extras.eq_display_preamp - status::equalizer::EQ_MIN_DB)
        / (status::equalizer::EQ_MAX_DB - status::equalizer::EQ_MIN_DB))
        .clamp(0.0, 1.0);
    let p_mid_x = pt.cx();
    let p_thumb_x = pt.x + pt.w * p_frac;
    let p_hw = look.dp(4.5 + 1.0 * p_hover + 1.0 * p_drag);
    let p_hh = look.dp(16.0 + 3.0 * p_hover + 2.5 * p_drag);
    let p_gap = look.dp(3.5);
    let left_end = (p_thumb_x - p_hw * 0.5 - p_gap).max(pt.x);
    if left_end - pt.x > 2.0 {
        scene.round_rect(
            pt.x,
            ty,
            left_end - pt.x,
            th,
            th * 0.5,
            rgba(theme.surface_container_highest, 0.92),
        );
    }
    let right_start = (p_thumb_x + p_hw * 0.5 + p_gap).min(pt.right());
    if pt.right() - right_start > 2.0 {
        scene.round_rect(
            right_start,
            ty,
            pt.right() - right_start,
            th,
            th * 0.5,
            rgba(theme.surface_container_highest, 0.92),
        );
    }
    let (fl, fr) = if p_thumb_x < p_mid_x {
        ((p_thumb_x + p_hw * 0.5 + p_gap).min(p_mid_x), p_mid_x)
    } else {
        (p_mid_x, (p_thumb_x - p_hw * 0.5 - p_gap).max(p_mid_x))
    };
    if fr - fl > 1.5 {
        scene.round_rect(
            fl,
            ty,
            fr - fl,
            th,
            th * 0.5,
            color_alpha(lerp_color(eff_accent, white, 0.45 * p_drag), active_dim),
        );
    }
    scene.soft_shadow_round_rect(
        p_thumb_x - p_hw * 0.5,
        pt.cy() - p_hh * 0.5,
        p_hw,
        p_hh,
        p_hw * 0.5,
        look.dp(3.5 + 3.0 * p_hover + 5.5 * p_drag),
        color_alpha(
            lerp_color(eff_accent, white, 0.72 * p_drag),
            (0.20 + 0.24 * p_hover + 0.52 * p_drag) * active_dim,
        ),
    );
    scene.round_rect(
        p_thumb_x - p_hw * 0.5,
        pt.cy() - p_hh * 0.5,
        p_hw,
        p_hh,
        p_hw * 0.5,
        color_alpha(
            lerp_color(eff_accent, white, 0.16 * p_hover + 0.84 * p_drag),
            active_dim,
        ),
    );
    scene.text_anchored(
        pr.right() - look.dp(2.0),
        text_vcenter(pr.cy(), p_lbl_size),
        format!("{} dB", format_db(extras.eq.preamp_db)),
        p_lbl_size,
        640,
        lerp_color(rgba(theme.on_surface_variant, 0.92), white, p_drag * 0.8),
        FontFamily::Sans,
        TextAnchor::End,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.tabular = true;
    }

    scene
}

pub fn media_dialog_lyrics_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(
            &mut scene,
            &layout,
            theme,
            look,
            if model.panel_style_backdrop && model.art.is_some() {
                0.0
            } else {
                1.0
            },
        );
    }
    let (title, artist, _) = display_fields(model.media.as_ref());
    let header = if artist.is_empty() {
        title
    } else {
        format!("{title}  ·  {artist}")
    };
    paint_page_header(&mut scene, &layout, theme, look, &header, extras);
    let body = page_body_rect(&layout, look);
    let Some(state) = extras.lyrics.as_ref() else {
        if extras.lyrics_loading {
            let indicator_size = look.dp(40.0).max(28.0);
            let indicator_cy = body.cy() - look.dp(18.0);
            scene.loading_indicator(
                body.cx(),
                indicator_cy,
                indicator_size,
                extras.lyrics_loading_t,
                rgba(theme.primary, 1.0),
                Some(rgba(theme.primary_container, 0.92)),
            );
            let size = look.fs(14.0).max(11.0);
            scene.text_anchored(
                body.cx(),
                text_vcenter(body.cy() + look.dp(24.0), size),
                "Loading lyrics...",
                size,
                520,
                rgba(theme.on_surface_variant, 0.82),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            paint_lyrics_empty_state(&mut scene, body, theme, look, "lyrics", "No lyrics found");
        }
        return scene;
    };
    if state.lyrics.lines.is_empty() {
        let (icon, message) = if state.lyrics.instrumental {
            ("graphic_eq", "Instrumental")
        } else {
            ("lyrics", "No lyrics found")
        };
        paint_lyrics_empty_state(&mut scene, body, theme, look, icon, message);
        return scene;
    }
    let plain_scroll = if state.lyrics.synced {
        None
    } else {
        Some(extras.lyrics_scroll_lines)
    };
    let geometry =
        lyrics_view_geometry_with_scroll(body, state, plain_scroll, extras.lyrics_scroll_px, look);
    let font_size = geometry.font_size;
    let sub_font_size = geometry.sub_font_size;
    let elapsed_secs = model.wave_phase / std::f32::consts::PI;
    let hover_ms = match extras.hover_extra {
        Some(MediaDialogExtraAction::SeekLyricMs(ms)) => Some(ms),
        _ => None,
    };
    let press_ms = match extras.pressed_extra {
        Some(MediaDialogExtraAction::SeekLyricMs(ms)) => Some(ms),
        _ => None,
    };
    let pos = state.position_ms;
    let current_index = state.current_index;
    for interlude in &geometry.interludes {
        if interlude.fade <= 0.01 || interlude.rect.h <= 0.5 {
            continue;
        }
        let progress = if interlude.current {
            ((pos.saturating_sub(interlude.start_ms)) as f32
                / interlude.end_ms.saturating_sub(interlude.start_ms).max(1) as f32)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cy = interlude.rect.cy();
        let left = interlude.rect.x + look.dp(2.0);
        paint_lyrics_pause_dots(
            &mut scene,
            left,
            cy,
            font_size,
            progress,
            elapsed_secs,
            theme,
            interlude.current,
            interlude.fade,
        );
    }
    for line in &geometry.lines {
        let Some(entry) = state.lyrics.lines.get(line.index) else {
            continue;
        };
        let hovered = state.lyrics.synced && hover_ms == Some(entry.start_ms);
        let pressed = state.lyrics.synced && press_ms == Some(entry.start_ms);
        let rows_top = line.rows.first().map(|r| r.rect.y).unwrap_or(line.rect.y);
        let rows_bottom = line
            .rows
            .last()
            .map(|r| r.rect.bottom())
            .unwrap_or(line.rect.bottom());
        if (hovered || pressed) && rows_top >= body.y && rows_bottom <= body.bottom() {
            let pill_x = (line.rect.x - look.dp(8.0)).max(body.x - look.dp(8.0));
            let pill_w = (line.rect.w + look.dp(16.0)).min(body.right() + look.dp(8.0) - pill_x);
            let pill_y = rows_top - look.dp(3.0);
            let pill_h = (rows_bottom - rows_top) + look.dp(6.0);
            scene.round_rect(
                pill_x,
                pill_y,
                pill_w.max(1.0),
                pill_h.max(1.0),
                look.rad(12.0),
                rgba(theme.on_surface, if pressed { 0.10 } else { 0.055 }),
            );
        }
        if line.rows.iter().all(|r| r.words.is_empty()) {
            if state.lyrics.synced && !line.current {
                continue;
            }
        }
        let still_singing = state.lyrics.synced
            && pos >= entry.start_ms
            && entry
                .words
                .iter()
                .chain(entry.bg_words.iter())
                .map(|w| w.end_ms)
                .max()
                .is_some_and(|end| pos < end.saturating_add(650));
        let active = (line.current || still_singing) && state.current_interlude.is_none();
        // No enhanced word timestamps: no karaoke sweep — the whole
        // current line simply reads bright until the next one.
        let timed = status::line_has_word_timings(entry);
        let sub_timed = status::line_has_bg_word_timings(entry);
        let unsung_color = rgba(theme.on_surface, 0.34);
        let bright_color = rgba(theme.on_surface, 0.98);
        let glow_color = rgba(theme.primary, 0.75);
        for row in &line.rows {
            if row.rect.y < body.y - 0.5
                || row.rect.bottom() > body.bottom() + 0.5
                || row.fade <= 0.01
            {
                continue;
            }
            let fade = row.fade;
            for wb in &row.words {
                let x = wb.rect.x;
                let width = wb.rect.w;
                let size = font_size;
                let top = row.rect.y;
                if !state.lyrics.synced {
                    scene.text(
                        x,
                        top,
                        &wb.text,
                        size,
                        LYRICS_WEIGHT,
                        rgba(theme.on_surface, 0.86 * fade),
                        FontFamily::Sans,
                    );
                    continue;
                }
                if active && timed {
                    let unsung = color_alpha(unsung_color, fade);
                    let bright = color_alpha(bright_color, fade);
                    paint_media_word(
                        &mut scene,
                        wb,
                        pos,
                        size,
                        width,
                        x,
                        top,
                        unsung,
                        bright,
                        color_alpha(glow_color, fade),
                        (size * 0.38).max(4.0),
                        true,
                    );
                } else if active {
                    scene.text(
                        x,
                        top,
                        &wb.text,
                        size,
                        LYRICS_WEIGHT,
                        color_alpha(bright_color, fade),
                        FontFamily::Sans,
                    );
                } else {
                    let past = current_index.is_some_and(|cur| line.index < cur);
                    let rest_alpha = if state.current_interlude.is_some() {
                        0.30
                    } else if past {
                        0.28
                    } else {
                        0.38
                    };
                    let active_t = extras
                        .lyrics_line_active_t
                        .get(&line.index)
                        .copied()
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0);
                    let alpha = (rest_alpha + (0.98 - rest_alpha) * active_t) * fade;
                    scene.text(
                        x,
                        top,
                        &wb.text,
                        size,
                        LYRICS_WEIGHT,
                        rgba(theme.on_surface, alpha),
                        FontFamily::Sans,
                    );
                }
            }
        }
        if !line.sub_rows.is_empty() {
            let sub_glow = color_alpha(rgba(theme.primary, 0.78), 1.0);
            for row in &line.sub_rows {
                if row.rect.y < body.y - 0.5
                    || row.rect.bottom() > body.bottom() + 0.5
                    || row.fade <= 0.01
                {
                    continue;
                }
                let fade = row.fade;
                for wb in &row.words {
                    let x = wb.rect.x;
                    let width = wb.rect.w;
                    let size = sub_font_size;
                    let top = row.rect.y;
                    if active && sub_timed {
                        let unsung = rgba(theme.primary, 0.32 * fade);
                        let bright = rgba(theme.primary, 0.95 * fade);
                        paint_media_word(
                            &mut scene,
                            wb,
                            pos,
                            size,
                            width,
                            x,
                            top,
                            unsung,
                            bright,
                            color_alpha(sub_glow, fade),
                            (size * 0.38).max(3.0),
                            true,
                        );
                    } else if active {
                        scene.text(
                            x,
                            top,
                            &wb.text,
                            size,
                            LYRICS_SUB_WEIGHT,
                            rgba(theme.primary, 0.95 * fade),
                            FontFamily::Sans,
                        );
                    } else {
                        let past = current_index.is_some_and(|cur| line.index < cur);
                        let rest_alpha = if past { 0.20 } else { 0.28 };
                        let active_t = extras
                            .lyrics_line_active_t
                            .get(&line.index)
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0);
                        let alpha = (rest_alpha + (0.95 - rest_alpha) * active_t) * fade;
                        scene.text(
                            x,
                            top,
                            &wb.text,
                            size,
                            LYRICS_SUB_WEIGHT,
                            rgba(theme.primary, alpha),
                            FontFamily::Sans,
                        );
                    }
                }
            }
        }
    }
    let sb_alpha = extras.lyrics_scrollbar_alpha.clamp(0.0, 1.0);
    if sb_alpha > 0.01 && state.lyrics.lines.len() > 1 {
        let hover_t = extras.lyrics_scrollbar_hover_t.clamp(0.0, 1.0);
        let drag_t = extras.lyrics_scrollbar_drag_t.clamp(0.0, 1.0);
        let track_w = look.dp(4.0 + 4.0 * hover_t).max(3.0);
        let pad = look.dp(6.0);
        let track_h = (body.h - pad * 2.0).max(16.0);
        let max_idx = (state.lyrics.lines.len() - 1).max(1) as f32;
        let frac = if state.lyrics.synced {
            state.current_index.unwrap_or(0) as f32 / max_idx
        } else {
            extras.lyrics_scroll_lines as f32 / max_idx
        }
        .clamp(0.0, 1.0);
        let thumb_h = (track_h * 0.22).max(look.dp(24.0)).min(track_h);
        let thumb_y = body.y + pad + (track_h - thumb_h) * frac;
        let thumb_x = body.right() - track_w + look.dp(4.0);
        let base_c = rgba(theme.primary, 0.72 * sb_alpha);
        let white_c = [1.0, 1.0, 1.0, 0.95 * sb_alpha];
        let thumb_c = lerp_color(base_c, white_c, drag_t);
        scene.round_rect(thumb_x, thumb_y, track_w, thumb_h, track_w * 0.5, thumb_c);
    }
    scene
}

pub fn media_dialog_queue_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(
            &mut scene,
            &layout,
            theme,
            look,
            if model.panel_style_backdrop && model.art.is_some() {
                0.0
            } else {
                1.0
            },
        );
    }
    let active_index = extras.active_player_index();
    let header = match active_index.and_then(|index| extras.players.get(index)) {
        Some(player) if extras.players.len() > 1 => {
            format!(
                "{}  ·  {}/{}",
                player.name,
                active_index.unwrap_or(0) + 1,
                extras.players.len()
            )
        }
        _ => "Queue".to_owned(),
    };
    paint_page_header(&mut scene, &layout, theme, look, &header, extras);
    let body = page_body_rect(&layout, look);
    let entries = extras
        .queue
        .as_ref()
        .map(|queue| queue.entries.as_slice())
        .unwrap_or(&[]);
    let queue_layout = queue_view_layout(
        body,
        extras.players.len(),
        entries.len(),
        extras.queue.as_ref().and_then(|queue| queue.current),
        look,
    );
    let row_font = look.fs(12.5).max(10.5);
    let row_text_h = line_height(row_font);
    for (index, row) in queue_layout.player_rows.iter().enumerate() {
        let Some(player) = extras.players.get(index) else {
            continue;
        };
        let active = active_index == Some(index);
        if active {
            scene.round_rect(
                row.x,
                row.y + look.dp(2.0),
                row.w,
                (row.h - look.dp(4.0)).max(1.0),
                look.rad(8.0),
                color_alpha(rgba(theme.primary, 1.0), 0.16),
            );
        }
        let dot_r = look.dp(3.0).max(2.0);
        scene.circle(
            row.x + dot_r + look.dp(4.0),
            row.cy(),
            dot_r,
            if player.status == Some(PlaybackState::Playing) {
                rgba(theme.primary, 1.0)
            } else {
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.55)
            },
        );
        let label = if player.name.trim().is_empty() {
            player.instance.clone()
        } else {
            player.name.clone()
        };
        let text_x = row.x + look.dp(16.0);
        let max_w = (row.w - look.dp(28.0)).max(1.0);
        scene.text(
            text_x,
            row.y + (row.h - row_text_h).max(0.0) * 0.5,
            capped_text(&label, max_w, row_font),
            row_font,
            if active { 650 } else { 450 },
            if active {
                rgba(theme.on_surface, 1.0)
            } else {
                rgba(theme.on_surface_variant, 0.9)
            },
            FontFamily::Sans,
        );
        if extras.players.len() > 1 {
            scene.text_anchored(
                row.right() - look.dp(4.0),
                icon_vcenter(row.cy(), look.dp(14.0)),
                "swap_horiz",
                look.dp(14.0),
                400,
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.8),
                FontFamily::Icons,
                TextAnchor::End,
            );
        }
    }
    for (slot, row) in queue_layout.queue_rows.iter().enumerate() {
        let index = queue_layout.queue_start + slot;
        let Some(entry) = entries.get(index) else {
            continue;
        };
        let current = extras.queue.as_ref().and_then(|queue| queue.current) == Some(index);
        if current {
            scene.round_rect(
                row.x,
                row.y + look.dp(2.0),
                row.w,
                (row.h - look.dp(4.0)).max(1.0),
                look.rad(8.0),
                color_alpha(rgba(theme.primary, 1.0), 0.16),
            );
        }
        let text = if entry.artist.trim().is_empty() {
            entry.title.clone()
        } else {
            format!("{} — {}", entry.title, entry.artist)
        };
        scene.text(
            row.x + look.dp(6.0),
            row.y + (row.h - row_text_h).max(0.0) * 0.5,
            capped_text(&text, (row.w - look.dp(12.0)).max(1.0), row_font),
            row_font,
            if current { 650 } else { 450 },
            if current {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 0.92)
            },
            FontFamily::Sans,
        );
    }
    if extras.players.is_empty() && entries.is_empty() {
        let size = look.fs(13.0).max(10.5);
        scene.text(
            body.x,
            body.y,
            "No players or queue",
            size,
            500,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
    } else if entries.is_empty() && !extras.players.is_empty() {
        let y =
            body.y + queue_layout.player_rows.len() as f32 * queue_layout.row_height + look.dp(4.0);
        if y < body.bottom() {
            let size = look.fs(12.0).max(10.0);
            scene.text(
                body.x + look.dp(6.0),
                y,
                "Queue unavailable",
                size,
                500,
                rgba(theme.on_surface_variant, 0.8),
                FontFamily::Sans,
            );
        }
    }
    scene
}

#[cfg(test)]
mod backdrop_tests {
    use super::*;

    #[test]
    fn dim_alpha_grows_with_brightness_and_vividness() {
        let dark = glint::backdrop::content_dim_alpha(0.1, 0.05);
        let mid = glint::backdrop::content_dim_alpha(0.45, 0.3);
        let bright = glint::backdrop::content_dim_alpha(0.9, 0.1);
        let vivid = glint::backdrop::content_dim_alpha(0.5, 0.9);
        assert!(dark < mid && mid < bright, "{dark} {mid} {bright}");
        assert!(vivid > glint::backdrop::content_dim_alpha(0.5, 0.1));
        assert!(bright <= 0.90 && dark >= 0.60);
    }

    #[test]
    fn backdrop_vignette_uses_wide_smooth_mask() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let art =
            Arc::new(IconAsset::from_premultiplied_rgba(1, 1, vec![120, 80, 160, 255]).unwrap());
        let mut model = MediaDialogModel::new(
            1280.0,
            800.0,
            None,
            Some(MediaStatus {
                player: "Muse".into(),
                status: bwliss_shell::status::PlaybackState::Paused,
                title: "Song".into(),
                artist: "Artist".into(),
                art_url: None,
                position_ms: Some(0),
                length_ms: Some(1000),
            }),
            Some(art),
        );
        model.panel_style_backdrop = true;
        let scene = media_dialog_backdrop_overlay_scene(&model, &theme, &look).expect("backdrop");
        assert!(scene.rects.iter().any(|rect| {
            matches!(rect.mask, crate::render::RectMask::EdgeVignette(reach) if reach >= look.dp(220.0))
        }));
        assert!(!scene.rects.iter().any(|rect| rect.border.is_some()));
    }

    #[test]
    fn backdrop_dim_is_strong_over_white_dominant_cover() {
        // SOPHIE-like cover: mostly white, saturated pink subject. The
        // content dim must land near the cap or white text washes out
        // (media overlay scales the shared curve by 0.82).
        let mut pixels = Vec::new();
        for y in 0..32 {
            for x in 0..32 {
                if (8..24).contains(&x) && (8..24).contains(&y) {
                    pixels.extend_from_slice(&[240, 60, 140, 255]);
                } else {
                    pixels.extend_from_slice(&[250, 250, 250, 255]);
                }
            }
        }
        let art = Arc::new(IconAsset::from_premultiplied_rgba(32, 32, pixels).unwrap());
        let tone = glint::backdrop::ImageTone::from_asset(&art);
        assert!(tone.luminance > 0.9, "p85 lum {}", tone.luminance);
        assert!(tone.dim_alpha() >= 0.88, "dim {}", tone.dim_alpha());

        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = MediaDialogModel::new(
            1280.0,
            800.0,
            None,
            Some(MediaStatus {
                player: "Muse".into(),
                status: bwliss_shell::status::PlaybackState::Paused,
                title: "Song".into(),
                artist: "Artist".into(),
                art_url: None,
                position_ms: Some(0),
                length_ms: Some(1000),
            }),
            Some(Arc::clone(&art)),
        );
        model.panel_style_backdrop = true;
        let scene = media_dialog_backdrop_overlay_scene(&model, &theme, &look).expect("backdrop");
        let dim = scene.rects.last().expect("dim rect last");
        assert!(
            dim.fill[3] >= 0.68 && dim.fill[3] <= 0.78,
            "dim rect alpha {} (scaled shared curve)",
            dim.fill[3]
        );
    }

    #[test]
    fn cover_stats_reads_premultiplied_pixels() {
        let art =
            IconAsset::from_premultiplied_rgba(2, 1, vec![255, 255, 255, 255, 128, 0, 0, 128])
                .unwrap();
        let tone = glint::backdrop::ImageTone::from_asset(&art);
        // Bright-pass (p85) of [white=1.0, linear red=0.2126] is white.
        assert!(
            (tone.luminance - 1.0).abs() < 0.02,
            "lum {}",
            tone.luminance
        );
        assert!((tone.chroma - 0.5).abs() < 0.02, "chroma {}", tone.chroma);
    }
}

#[cfg(test)]
mod vinyl_tests {
    use super::*;

    #[test]
    fn record_frames_are_shaped_rotated_and_cached() {
        let mut pixels = vec![255; 32 * 32 * 4];
        for y in 0..32 {
            for x in 0..16 {
                pixels[(y * 32 + x) * 4 + 1] = 0;
            }
        }
        let art = IconAsset::from_premultiplied_rgba(32, 32, pixels).unwrap();
        let first = vinyl_art(&art, 0).unwrap();
        let again = vinyl_art(&art, 0).unwrap();
        let rotated = vinyl_art(&art, 24).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(first.pixels[3], 0);
        assert_ne!(first.pixels, rotated.pixels);
    }
}
