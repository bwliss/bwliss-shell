// SPDX-License-Identifier: LicenseRef-Unknown
//! Media widget painting.

use super::*;

use std::f32::consts::{FRAC_PI_2, PI};

/// Arc segments closing each end of the wavy ribbon. Mirrors libglint's
/// `render::slider::CAP_STEPS` so both renderers round the same way.
const WAVE_CAP_STEPS: usize = 8;

// ---------------------------------------------------------------------------
// Media
// ---------------------------------------------------------------------------

pub struct MediaView {
    pub has: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub can_prev: bool,
    pub can_next: bool,
    pub progress: f32,
    pub shape_from: MaterialShape,
    pub shape_to: MaterialShape,
    pub shape_morph: f32,
    pub play_morph: f32,
    pub wave_time: f32,
}

impl MediaView {
    pub fn resolve(ctx: &PaintContext<'_>) -> Self {
        let media = ctx.data.media.as_ref();
        let has = media.is_some();
        let playing = media.is_some_and(|media| media.playing);
        let title = match media {
            Some(media) => {
                let title = media.title.trim();
                if title.is_empty() {
                    "Unknown track".to_string()
                } else {
                    title.to_string()
                }
            }
            None => "Nothing playing".to_string(),
        };
        let artist = match media {
            Some(media) => media.artist.trim().to_string(),
            None => "Start something and it lands here".to_string(),
        };
        let animation = ctx
            .media_animation
            .unwrap_or_else(|| MediaAnimation::at_rest(media));
        let position = if animation.live_position_secs.is_finite() {
            animation.live_position_secs.max(0.0)
        } else {
            0.0
        };
        let duration = media.map_or(0.0, |media| media.duration_secs);
        let progress = if duration.is_finite() && duration > 0.0 {
            (position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let (can_prev, can_next) = media
            .map(|media| (media.can_previous, media.can_next))
            .unwrap_or((false, false));
        Self {
            has,
            playing,
            title,
            artist,
            can_prev,
            can_next,
            progress,
            shape_from: animation.shape_from,
            shape_to: animation.shape_to,
            shape_morph: clamp01(animation.shape_morph),
            play_morph: clamp01(animation.play_morph),
            wave_time: if animation.wave_time_secs.is_finite() {
                animation.wave_time_secs.max(0.0)
            } else {
                0.0
            },
        }
    }
}

pub fn shape_outline_points(
    from: MaterialShape,
    to: MaterialShape,
    morph: f32,
    x: f32,
    y: f32,
    size: f32,
) -> Vec<(f32, f32)> {
    let morph = clamp01(morph);
    let outline = if from == to || morph <= 0.0 {
        from.radial_outline(0.0)
    } else {
        morph_radial_outline(from, to, morph, 0.0)
    };
    outline
        .flatten(0.05 / size.max(1.0))
        .into_iter()
        .map(|[px, py]| (x + px * size, y + py * size))
        .collect()
}

pub fn paint_media(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    if inst.variant != "shape" {
        paint_media_compact(canvas, inst, style, ctx);
        return;
    }
    let opts = &inst.opts;
    let view = MediaView::resolve(ctx);
    let media = ctx.data.media.as_ref();
    let has = view.has;

    // artTint colours arrive already overridden on `style` (see
    // paint_with_layout); the blob is the tone fill at full alpha.
    let play_fill = style.accent;
    let play_ink = style.fg_accent;
    let tinted = opts.art_tint && media.is_some_and(|m| m.accent_rgb.is_some());
    let blob_fill = with_alpha(style.card_fill, 1.0);
    let _ = play_fill;

    let blob_x = canvas.u(8.0);
    let blob_y = canvas.u(4.0);
    let blob_size = (canvas.w - canvas.u(16.0)).max(1.0);
    let points = shape_outline_points(
        view.shape_from,
        view.shape_to,
        view.shape_morph,
        blob_x,
        blob_y,
        blob_size,
    );
    let fallback_circle = DrawItem::Rect {
        x: blob_x,
        y: blob_y,
        w: blob_size,
        h: blob_size,
        radii: [blob_size * 0.5; 4],
        fill: blob_fill,
        border: None,
    };
    canvas.polygon(points, blob_fill, Some(fallback_circle));

    let art_source = media
        .and_then(|media| media.art_source.as_deref())
        .map(str::trim)
        .filter(|source| !source.is_empty());
    if art_source.is_none() {
        canvas.icon_centered(
            "music_note",
            blob_x + blob_size * 0.5,
            blob_y + blob_size * 0.5,
            (blob_size * 0.32).round(),
            if tinted {
                mul_alpha(play_ink, 0.75)
            } else {
                style.faint
            },
            1.0,
        );
    }
    if let Some(source) = art_source {
        let morphing = view.shape_from != view.shape_to && view.shape_morph < 0.999;
        if morphing {
            canvas.items.push(DrawItem::MorphImage {
                x: blob_x,
                y: blob_y,
                w: blob_size,
                h: blob_size,
                source: source.to_string(),
                shape_from: view.shape_from.id().to_owned(),
                shape_to: view.shape_to.id().to_owned(),
                morph: view.shape_morph,
                alpha: 1.0,
            });
        } else {
            let shape = if view.shape_from == view.shape_to || view.shape_morph >= 0.999 {
                view.shape_to
            } else {
                view.shape_from
            };
            canvas.items.push(DrawItem::Image {
                x: blob_x,
                y: blob_y,
                w: blob_size,
                h: blob_size,
                source: source.to_string(),
                shape: Some(shape.id().to_owned()),
                corner: blob_size * 0.5,
                alpha: 1.0,
            });
        }
    }

    // Play / pause shape at 80% across the blob, layered above the cover.
    let play_size = canvas.u(64.0);
    let play_cx = blob_x + blob_size * 0.8;
    let play_cy = blob_y + blob_size * 0.8;
    let motion = |control| {
        ctx.buttons
            .iter()
            .find(|(uid, action, _)| uid == &inst.uid && *action == control)
            .map(|(_, _, motion)| *motion)
            .unwrap_or_default()
    };
    if has {
        canvas.target(MediaControl::Raise, blob_x, blob_y, blob_size, blob_size);
        canvas.target(
            MediaControl::Toggle,
            play_cx - play_size / 2.0,
            play_cy - play_size / 2.0,
            play_size,
            play_size,
        );
    }
    let play_opacity = if has { 1.0 } else { 0.4 };
    let face = play_size * (1.0 + motion(MediaControl::Toggle).scale_delta);
    let play_outline = shape_outline_points(
        MaterialShape::Circle,
        MaterialShape::Square,
        view.play_morph,
        play_cx - face * 0.5,
        play_cy - face * 0.5,
        face,
    );
    canvas.polygon(play_outline, mul_alpha(play_fill, play_opacity), None);
    canvas.icon_centered(
        if view.playing { "pause" } else { "play_arrow" },
        play_cx,
        play_cy,
        (play_size * 0.46).round(),
        mul_alpha(play_ink, play_opacity),
        play_opacity,
    );

    // Text column and skip buttons under the blob.
    let col_x = canvas.u(12.0);
    let col_y = blob_y + blob_size + canvas.u(10.0);
    let skip_size = canvas.u(38.0);
    let skip_gap = canvas.u(6.0);
    let skip_right = canvas.w - canvas.u(10.0);
    let skip2_x = skip_right - skip_size;
    let skip1_x = skip2_x - skip_gap - skip_size;
    let col_right = skip1_x - canvas.u(8.0);
    let col_w = (col_right - col_x).max(1.0);
    let title_size = canvas.u(17.0);
    let artist_size = canvas.u(13.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let title_cy = col_y + title_lh * 0.5;
    let artist_cy = col_y + title_lh + canvas.u(2.0) + artist_lh * 0.5;
    canvas.shadow_text(
        col_x,
        title_cy,
        view.title.clone(),
        title_size,
        600,
        WHITE,
        TextAnchor::Start,
        Some(col_w),
        true,
    );
    if !view.artist.is_empty() {
        canvas.shadow_text(
            col_x,
            artist_cy,
            view.artist.clone(),
            artist_size,
            480,
            with_alpha(WHITE, 0.82),
            TextAnchor::Start,
            Some(col_w),
            true,
        );
    }
    if opts.show_progress && has {
        let thickness = canvas.u(3.0).max(2.0);
        let amplitude = canvas.u(2.0);
        let wavelength = canvas.u(18.0).max(1.0);
        let item_h = thickness + amplitude * 2.0 + canvas.u(2.0);
        let col_bottom = col_y + title_lh + canvas.u(2.0) + artist_lh;
        let center_y = col_bottom + canvas.u(2.0) + item_h * 0.5;
        canvas.seek_target(media, col_x, center_y, col_w);
        // Lucid LinearProgress: flowing wavy active stroke, a gap, then the
        // flat rail with its end stop indicator.
        let phase = view.wave_time * std::f32::consts::TAU / 1.4;
        draw_linear_progress(
            canvas,
            col_x,
            center_y,
            col_w,
            view.progress,
            thickness,
            amplitude,
            wavelength,
            phase,
            with_alpha(WHITE, 0.28),
            WHITE,
        );
    }

    let skip_fill = if tinted { blob_fill } else { style.card_fill };
    let skip_cy = col_y + skip_size * 0.5;
    let prev_opacity = if has && view.can_prev { 1.0 } else { 0.4 };
    let next_opacity = if has && view.can_next { 1.0 } else { 0.4 };
    if view.can_prev {
        canvas.target(MediaControl::Previous, skip1_x, col_y, skip_size, skip_size);
    }
    if view.can_next {
        canvas.target(MediaControl::Next, skip2_x, col_y, skip_size, skip_size);
    }
    draw_skip_button(
        canvas,
        "skip_previous",
        skip1_x + skip_size * 0.5,
        skip_cy,
        skip_size,
        skip_fill,
        style.ink,
        prev_opacity,
        motion(MediaControl::Previous),
    );
    draw_skip_button(
        canvas,
        "skip_next",
        skip2_x + skip_size * 0.5,
        skip_cy,
        skip_size,
        skip_fill,
        style.ink,
        next_opacity,
        motion(MediaControl::Next),
    );
}

/// Lucid `LinearProgress`, rendered as draw-list primitives. The active stroke
/// is a sine wave whose phase advances while the track plays.
#[allow(clippy::too_many_arguments)]
pub fn draw_linear_progress(
    canvas: &mut Canvas,
    x: f32,
    center_y: f32,
    width: f32,
    progress: f32,
    thickness: f32,
    amplitude: f32,
    wavelength: f32,
    phase: f32,
    track_color: Rgba,
    color: Rgba,
) {
    draw_linear_progress_ex(
        canvas,
        x,
        center_y,
        width,
        progress,
        thickness,
        amplitude,
        wavelength,
        phase,
        track_color,
        color,
        false,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_linear_progress_ex(
    canvas: &mut Canvas,
    x: f32,
    center_y: f32,
    width: f32,
    progress: f32,
    thickness: f32,
    amplitude: f32,
    wavelength: f32,
    phase: f32,
    track_color: Rgba,
    color: Rgba,
    envelope: bool,
    end_dot: bool,
) {
    let v = clamp01(progress);
    let split = v * width;
    let gap = thickness + canvas.u(2.0);
    let mid = center_y;
    let track_x = (split + if v > 0.001 { gap } else { 0.0 }).min(width);
    let show_dot = end_dot && width - track_x > thickness * 4.0;
    let track_end = if show_dot {
        width - gap - thickness
    } else {
        width
    };
    let track_w = track_end - track_x;
    if track_w > 0.5 {
        canvas.rect(
            x + track_x,
            mid - thickness * 0.5,
            track_w,
            thickness,
            thickness * 0.5,
            track_color,
        );
    }
    if show_dot {
        canvas.rect(
            x + width - thickness,
            mid - thickness * 0.5,
            thickness,
            thickness,
            thickness * 0.5,
            color,
        );
    }
    if amplitude <= 0.05 {
        if split > 0.0 {
            canvas.rect(
                x,
                mid - thickness * 0.5,
                split,
                thickness,
                thickness * 0.5,
                color,
            );
        }
        return;
    }
    if split <= thickness || width <= thickness {
        return;
    }
    let x0 = thickness * 0.5;
    // WaveSeek's active wave stops 6dp before the handle.
    let end = if envelope {
        (split - canvas.u(6.0) - thickness * 0.5).max(x0)
    } else {
        (split - thickness * 0.5).max(x0)
    };
    let ramp = (wavelength * 1.4).max(1.0);
    let smooth = |v: f32| -> f32 {
        let v = v.clamp(0.0, 1.0);
        v * v * (3.0 - 2.0 * v)
    };
    let step = (wavelength / 12.0).max(1.0);
    let mut xs = Vec::new();
    let mut cursor = x0;
    while cursor < end - 1e-4 {
        xs.push(cursor);
        cursor += step;
    }
    xs.push(end);
    let w = std::f32::consts::TAU / wavelength.max(0.0001);
    let half = thickness * 0.5;
    let centers: Vec<(f32, f32)> = xs
        .into_iter()
        .map(|local_x| {
            let amp = if envelope {
                amplitude * smooth((local_x - x0) / ramp) * smooth((end - local_x) / ramp)
            } else {
                amplitude
            };
            let wave_y = mid + amp * ((local_x * w) - phase).sin();
            (x + local_x, wave_y)
        })
        .collect();
    if centers.len() < 2 {
        return;
    }

    canvas.polygon(
        stroke_ribbon(&centers, half, true, Some((x, x + split))),
        color,
        None,
    );
}

/// A continuous stroke with semicircular ends, filled in one pass.
pub(super) fn stroke_ribbon(
    centers: &[(f32, f32)],
    half: f32,
    round_caps: bool,
    x_bounds: Option<(f32, f32)>,
) -> Vec<(f32, f32)> {
    let n = centers.len();
    let mut tangents = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let (dx, dy) = if x_bounds.is_some() && (i == 0 || i + 1 == n) {
            (1.0, 0.0)
        } else {
            let a = centers[i.saturating_sub(1)];
            let b = centers[(i + 1).min(n - 1)];
            (b.0 - a.0, b.1 - a.1)
        };
        let len = (dx * dx + dy * dy).sqrt().max(1e-5);
        let (tx, ty) = (dx / len, dy / len);
        tangents.push((tx, ty));
        normals.push((-ty, tx));
    }

    let clamp_x = |px: f32| x_bounds.map_or(px, |(min, max)| px.clamp(min, max));
    let mut outline = Vec::with_capacity(n * 2 + WAVE_CAP_STEPS * 2);
    for i in 0..n {
        outline.push((
            clamp_x(centers[i].0 - normals[i].0 * half),
            centers[i].1 - normals[i].1 * half,
        ));
    }
    let last = centers[n - 1];
    let last_angle = tangents[n - 1].1.atan2(tangents[n - 1].0);
    for k in 1..if round_caps { WAVE_CAP_STEPS } else { 1 } {
        let theta = last_angle - FRAC_PI_2 + PI * (k as f32 / WAVE_CAP_STEPS as f32);
        outline.push((
            clamp_x(last.0 + theta.cos() * half),
            last.1 + theta.sin() * half,
        ));
    }
    for i in (0..n).rev() {
        outline.push((
            clamp_x(centers[i].0 + normals[i].0 * half),
            centers[i].1 + normals[i].1 * half,
        ));
    }
    let first = centers[0];
    let first_angle = tangents[0].1.atan2(tangents[0].0);
    for k in 1..if round_caps { WAVE_CAP_STEPS } else { 1 } {
        let theta = first_angle + FRAC_PI_2 + PI * (k as f32 / WAVE_CAP_STEPS as f32);
        outline.push((
            clamp_x(first.0 + theta.cos() * half),
            first.1 + theta.sin() * half,
        ));
    }
    outline
}

#[allow(clippy::too_many_arguments)]
pub fn draw_skip_button(
    canvas: &mut Canvas,
    icon: &'static str,
    cx: f32,
    cy: f32,
    size: f32,
    fill: Rgba,
    ink: Rgba,
    opacity: f32,
    motion: ButtonMotion,
) {
    let face = size * (1.0 + motion.scale_delta);
    if motion.morph <= 0.0 {
        canvas.circle(cx, cy, face * 0.5, mul_alpha(fill, opacity));
    } else {
        let mut points = shape_outline_points(
            MaterialShape::Circle,
            MaterialShape::Cookie9Sided,
            motion.morph,
            -face * 0.5,
            -face * 0.5,
            face,
        );
        let (sin, cos) = motion.rotation.to_radians().sin_cos();
        for (x, y) in &mut points {
            (*x, *y) = (cx + *x * cos - *y * sin, cy + *x * sin + *y * cos);
        }
        canvas.polygon(points, mul_alpha(fill, opacity), None);
    }
    canvas.icon_centered(
        icon,
        cx,
        cy,
        (size * 0.5 * (1.0 + motion.scale_delta)).max(1.0),
        mul_alpha(ink, opacity),
        opacity,
    );
}

fn media_art_source<'a>(ctx: &'a PaintContext<'_>) -> Option<&'a str> {
    ctx.data
        .media
        .as_ref()
        .and_then(|media| media.art_source.as_deref())
        .map(str::trim)
        .filter(|source| !source.is_empty())
}

/// Lucid `Cover`: a rounded rect over the artwork (or the fallback
/// note), raising the player on tap when there is one.
fn paint_cover(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) {
    let view = MediaView::resolve(ctx);
    if view.has {
        canvas.target(MediaControl::Raise, x, y, w, h);
    }
    canvas.rect(x, y, w, h, radius, with_alpha(style.ink, 0.08));
    if let Some(source) = media_art_source(ctx) {
        canvas.items.push(DrawItem::Image {
            x,
            y,
            w,
            h,
            source: source.to_string(),
            shape: None,
            corner: radius,
            alpha: 1.0,
        });
    } else {
        canvas.icon_centered(
            "music_note",
            x + w * 0.5,
            y + h * 0.5,
            (w.min(h) * 0.36).round(),
            style.faint,
            1.0,
        );
    }
    let _ = inst;
}

/// Lucid `PlayShape`: circle while paused morphing to square while
/// playing, icon at 46% of the face.
fn paint_play_shape(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    ctx: &PaintContext<'_>,
    cx: f32,
    cy: f32,
    size: f32,
    fill: Rgba,
    ink: Rgba,
) {
    let view = MediaView::resolve(ctx);
    let opacity = if view.has { 1.0 } else { 0.4 };
    let motion = ctx
        .buttons
        .iter()
        .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Toggle)
        .map(|(_, _, motion)| *motion)
        .unwrap_or_default();
    let face = size * (1.0 + motion.scale_delta);
    let points = shape_outline_points(
        MaterialShape::Circle,
        MaterialShape::Square,
        view.play_morph,
        cx - face * 0.5,
        cy - face * 0.5,
        face,
    );
    canvas.polygon(points, mul_alpha(fill, opacity), None);
    canvas.icon_centered(
        if view.playing { "pause" } else { "play_arrow" },
        cx,
        cy,
        (size * 0.46).round(),
        mul_alpha(ink, opacity),
        opacity,
    );
    if view.has {
        canvas.target(
            MediaControl::Toggle,
            cx - size * 0.5,
            cy - size * 0.5,
            size,
            size,
        );
    }
}

/// One line of media text with Lucid's elision semantics: a scrolling
/// Marquee title clips (no ellipsis) at rest; otherwise text elides
/// with an ellipsis. Artists always elide.
#[allow(clippy::too_many_arguments)]
fn media_line(
    canvas: &mut Canvas,
    x: f32,
    cy: f32,
    text: &str,
    size: f32,
    weight: u16,
    color: Rgba,
    max_w: f32,
    scrolling_title: bool,
) {
    if scrolling_title && text_width(text, size, weight) > max_w {
        canvas.marquee_text_at(x, cy, text, size, weight, color, TextAnchor::Start, max_w);
    } else {
        canvas.text_at(
            x,
            cy,
            text,
            size,
            weight,
            color,
            TextAnchor::Start,
            Some(max_w),
        );
    }
}

fn fmt_media_time(secs: f64) -> String {
    let s = if secs.is_finite() && secs > 0.0 {
        secs.floor() as i64
    } else {
        0
    };
    format!("{}:{:02}", s / 60, s % 60)
}

/// Lucid `Transport` row: skip icon buttons (36dp, 20dp glyphs) around
/// a play pill `1.3 * big` wide. Returns no geometry; callers place the
/// centre. Hover/press swell on the pill is not modelled here.
fn paint_transport(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    cx: f32,
    cy: f32,
    big: f32,
) {
    let view = MediaView::resolve(ctx);
    let btn = canvas.u(36.0);
    let gap = canvas.u(8.0);
    let pill_w = (big * 1.3).round();
    let total_w = btn + gap + pill_w + gap + btn;
    let left = cx - total_w * 0.5;
    let icon_size = canvas.u(20.0);
    for (dir, can, name, action) in [
        (
            -1i32,
            view.can_prev,
            "skip_previous",
            MediaControl::Previous,
        ),
        (1i32, view.can_next, "skip_next", MediaControl::Next),
    ] {
        let bx = if dir < 0 { left } else { left + total_w - btn };
        let opacity = if view.has && can { 1.0 } else { 0.4 };
        let skip_motion = ctx
            .buttons
            .iter()
            .find(|(uid, act, _)| uid == &inst.uid && *act == action)
            .map(|(_, _, motion)| *motion)
            .unwrap_or_default();
        canvas.icon_centered(
            name,
            bx + btn * 0.5,
            cy,
            (icon_size * (1.0 + skip_motion.scale_delta).min(1.0)).max(1.0),
            mul_alpha(style.ink, opacity),
            opacity,
        );
        if view.has && can {
            canvas.target(action, bx, cy - btn * 0.5, btn, btn);
        }
    }
    let pill_x = left + btn + gap;
    let pill_opacity = if view.has { 1.0 } else { 0.4 };
    // Lucid pill: swells on hover, squares off under the finger.
    let toggle_motion = ctx
        .buttons
        .iter()
        .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Toggle)
        .map(|(_, _, motion)| *motion)
        .unwrap_or_default();
    let face = 1.0 + toggle_motion.scale_delta;
    let press = (-toggle_motion.scale_delta / 0.04).clamp(0.0, 1.0);
    let pw = pill_w * face;
    let ph = big * face;
    canvas.rect(
        pill_x + (pill_w - pw) * 0.5,
        cy - ph * 0.5,
        pw,
        ph,
        big * (0.5 - 0.22 * press),
        mul_alpha(style.accent, pill_opacity),
    );
    canvas.icon_centered(
        if view.playing { "pause" } else { "play_arrow" },
        pill_x + pill_w * 0.5,
        cy,
        (big * 0.5 * face).round(),
        mul_alpha(style.fg_accent, pill_opacity),
        pill_opacity,
    );
    if view.has {
        canvas.target(MediaControl::Toggle, pill_x, cy - big * 0.5, pill_w, big);
    }
}

fn transport_width(canvas: &Canvas, big: f32) -> f32 {
    canvas.u(36.0) + canvas.u(8.0) + (big * 1.3).round() + canvas.u(8.0) + canvas.u(36.0)
}

/// Lucid `WaveSeek` (card variant): wavy played part with an enveloped
/// flow, flat rail, handle and end stop, plus position/length times.
fn paint_wave_seek(
    canvas: &mut Canvas,
    media: Option<&MediaInfo>,
    x: f32,
    top: f32,
    w: f32,
    view: &MediaView,
    style: &Style,
    alpha: f32,
) {
    let inset = canvas.u(8.0);
    let wave_h = canvas.u(22.0);
    let mid = top + wave_h * 0.5;
    let amplitude = if view.playing { canvas.u(3.5) } else { 0.0 };
    let phase = view.wave_time * std::f32::consts::PI;
    canvas.seek_target(media, x, mid, w);
    draw_linear_progress_ex(
        canvas,
        x + inset,
        mid,
        (w - inset * 2.0).max(1.0),
        view.progress,
        canvas.u(4.0),
        amplitude,
        canvas.u(26.0).max(1.0),
        phase,
        mul_alpha(with_alpha(style.ink, 0.16), alpha),
        mul_alpha(style.accent, alpha),
        true,
        false,
    );
    let usable = (w - inset * 2.0).max(1.0);
    let handle_x = x + inset + usable * view.progress;
    let handle_w = canvas.u(4.0);
    let handle_h = canvas.u(14.0);
    canvas.rect(
        handle_x - handle_w * 0.5,
        mid - handle_h * 0.5,
        handle_w,
        handle_h,
        handle_w * 0.5,
        mul_alpha(style.accent, alpha),
    );
    if view.progress <= 0.97 {
        canvas.circle(
            x + w - inset - canvas.u(4.0) * 0.5,
            mid,
            canvas.u(4.0) * 0.5,
            mul_alpha(style.accent, 0.55 * alpha),
        );
    }
    if alpha > 0.0 {
        let label_size = canvas.u(11.0);
        let label_lh = line_height(label_size);
        let label_cy = top + wave_h + canvas.u(4.0) + label_lh * 0.5;
        let position = media.map_or(0.0, |m| m.position_secs);
        let duration = media.map_or(0.0, |m| m.duration_secs);
        canvas.text_at(
            x + inset,
            label_cy,
            fmt_media_time(position),
            label_size,
            420,
            mul_alpha(style.dim, alpha),
            TextAnchor::Start,
            None,
        );
        canvas.text_at(
            x + w - inset,
            label_cy,
            fmt_media_time(duration),
            label_size,
            420,
            mul_alpha(style.dim, alpha),
            TextAnchor::End,
            None,
        );
    }
}

pub fn paint_media_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "card" => paint_media_card(canvas, inst, style, ctx),
        "row" => paint_media_row(canvas, inst, style, ctx),
        "art" => paint_media_art(canvas, inst, style, ctx),
        "disc" => paint_media_disc(canvas, inst, style, ctx),
        "pill" => paint_media_pill(canvas, inst, style, ctx),
        "orbit" => paint_media_orbit(canvas, inst, style, ctx),
        "capsule" => paint_media_capsule(canvas, inst, style, ctx),
        _ => paint_media_row(canvas, inst, style, ctx),
    }
}

fn paint_media_card(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid card: cover square at 18dp margins, title/artist column
    // under it, WaveSeek over the transport at the foot.
    let view = MediaView::resolve(ctx);
    let media = ctx.data.media.as_ref();
    let margin = canvas.u(18.0);
    let art_w = (canvas.w - margin * 2.0).max(1.0);
    let corner = (((if canvas.radius > 0.0 {
        canvas.radius
    } else {
        canvas.u(28.0)
    }) * 0.85)
        .round())
    .max(1.0);
    paint_cover(
        canvas, inst, style, ctx, margin, margin, art_w, art_w, corner,
    );

    let col_x = margin;
    let col_w = art_w;
    let title_size = canvas.u(16.0);
    let artist_size = canvas.u(13.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let col_top = margin + art_w + canvas.u(12.0);
    media_line(
        canvas,
        col_x,
        col_top + title_lh * 0.5,
        &view.title,
        title_size,
        600,
        style.ink,
        col_w,
        inst.opts.scroll,
    );
    if !view.artist.is_empty() {
        canvas.text_at(
            col_x,
            col_top + title_lh + artist_lh * 0.5,
            view.artist.clone(),
            artist_size,
            420,
            style.dim,
            TextAnchor::Start,
            Some(col_w),
        );
    }

    let big = canvas.u(52.0);
    let transport_cy = canvas.h - margin - big * 0.5;
    if inst.opts.show_progress {
        let seek_h = canvas.u(22.0) + canvas.u(4.0) + line_height(canvas.u(11.0));
        let seek_top = transport_cy - big * 0.5 - canvas.u(4.0) - seek_h;
        paint_wave_seek(
            canvas,
            media,
            margin,
            seek_top,
            art_w,
            &view,
            style,
            if view.has { 1.0 } else { 0.35 },
        );
    }
    paint_transport(canvas, inst, style, ctx, canvas.w * 0.5, transport_cy, big);
}

fn paint_media_row(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid row: cover square the height of the padded card at left,
    // title/artist column beside it, a flat progress centred on the
    // transport row at the right (transport big 38dp, prev shown).
    let view = MediaView::resolve(ctx);
    let media = ctx.data.media.as_ref();
    let margin = canvas.u(12.0);
    let inner_h = (canvas.h - margin * 2.0).max(1.0);
    paint_cover(
        canvas,
        inst,
        style,
        ctx,
        margin,
        margin,
        inner_h,
        inner_h,
        canvas.u(18.0),
    );

    let col_x = margin + inner_h + canvas.u(14.0);
    let col_w = (canvas.w - col_x - margin).max(1.0);
    let title_size = canvas.u(14.0);
    let artist_size = canvas.u(12.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let col_top = margin + canvas.u(2.0);
    media_line(
        canvas,
        col_x,
        col_top + title_lh * 0.5,
        &view.title,
        title_size,
        560,
        style.ink,
        col_w,
        inst.opts.scroll,
    );
    if !view.artist.is_empty() {
        canvas.text_at(
            col_x,
            col_top + title_lh + artist_lh * 0.5,
            view.artist.clone(),
            artist_size,
            420,
            style.dim,
            TextAnchor::Start,
            Some(col_w),
        );
    }

    let big = canvas.u(38.0);
    let transport_h = big.max(canvas.u(36.0));
    let transport_cy = canvas.h - margin - transport_h * 0.5;
    let transport_w = transport_width(canvas, big);
    let right_edge = canvas.w - margin + canvas.u(6.0);
    let transport_cx = right_edge - transport_w * 0.5;
    if inst.opts.show_progress && view.has {
        let prog_right = right_edge - transport_w - canvas.u(10.0);
        let prog_w = (prog_right - col_x).max(1.0);
        canvas.seek_target(media, col_x, transport_cy, prog_w);
        draw_linear_progress(
            canvas,
            col_x,
            transport_cy,
            prog_w,
            view.progress,
            canvas.u(4.0),
            0.0,
            canvas.u(18.0).max(1.0),
            0.0,
            with_alpha(style.ink, 0.14),
            style.accent,
        );
    }
    paint_transport(canvas, inst, style, ctx, transport_cx, transport_cy, big);
}

fn paint_media_art(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid art: cover edge to edge, bottom-half scrim into the fill,
    // title/artist over it at lower left, round play button lower right.
    // DrawItem has no gradient, so the scrim is stepped alpha bands
    // (the visual approximation of the QML Gradient).
    let view = MediaView::resolve(ctx);
    let corner = if canvas.radius > 0.0 {
        canvas.radius
    } else {
        canvas.u(28.0)
    };
    paint_cover(
        canvas, inst, style, ctx, 0.0, 0.0, canvas.w, canvas.h, corner,
    );

    let bands = 32usize;
    let scrim_h = canvas.h * 0.58;
    let scrim_top = canvas.h - scrim_h;
    for i in 0..bands {
        let frac = (i + 1) as f32 / bands as f32;
        let eased = frac * frac;
        let band_y = scrim_top + scrim_h * (i as f32 / bands as f32);
        let band_h = scrim_h / bands as f32 + 1.0;
        let last = i + 1 == bands;
        let radii = if last {
            [0.0, 0.0, corner, corner]
        } else {
            [0.0; 4]
        };
        // Always darken behind cover-overlay text so bright album art stays legible.
        canvas.rect_radii(
            0.0,
            band_y,
            canvas.w,
            band_h,
            radii,
            [0.0, 0.0, 0.0, 0.86 * eased],
        );
    }

    let play_size = canvas.u(48.0);
    let play_cx = canvas.w - canvas.u(14.0) - play_size * 0.5;
    let play_cy = canvas.h - canvas.u(14.0) - play_size * 0.5;
    let col_x = canvas.u(16.0);
    let col_w = (play_cx - play_size * 0.5 - canvas.u(12.0) - col_x).max(1.0);
    let title_size = canvas.u(14.0);
    let artist_size = canvas.u(12.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let col_bottom = canvas.h - canvas.u(18.0);
    let artist_cy = col_bottom - artist_lh * 0.5;
    let title_cy = artist_cy - artist_lh * 0.5 - title_lh * 0.5;
    media_line(
        canvas,
        col_x,
        title_cy,
        &view.title,
        title_size,
        600,
        [1.0, 1.0, 1.0, 0.98],
        col_w,
        inst.opts.scroll,
    );
    if inst.opts.scroll && text_width(&view.title, title_size, 600) > col_w {
        // Subtle edge fade so scrolling marquee text dissolves cleanly at both ends.
        let fade_w = canvas.u(14.0).min(col_w * 0.2);
        let fade_steps = 6usize;
        let fy = title_cy - title_lh * 0.55;
        let fh = title_lh * 1.1;
        for s in 0..fade_steps {
            let t = 1.0 - (s as f32 / fade_steps as f32);
            let sw = fade_w / fade_steps as f32 + 0.5;
            let sx_l = col_x + fade_w * (s as f32 / fade_steps as f32);
            let sx_r = col_x + col_w - sx_l + col_x - sw;
            let alpha = 0.72 * t * t;
            canvas.rect(sx_l, fy, sw, fh, 0.0, [0.0, 0.0, 0.0, alpha]);
            canvas.rect(sx_r, fy, sw, fh, 0.0, [0.0, 0.0, 0.0, alpha]);
        }
    }
    if !view.artist.is_empty() {
        canvas.text_at(
            col_x,
            artist_cy,
            view.artist.clone(),
            artist_size,
            460,
            [1.0, 1.0, 1.0, 0.80],
            TextAnchor::Start,
            Some(col_w),
        );
    }
    let play_opacity = if view.has { 1.0 } else { 0.4 };
    let art_motion = ctx
        .buttons
        .iter()
        .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Toggle)
        .map(|(_, _, motion)| *motion)
        .unwrap_or_default();
    let art_press = (-art_motion.scale_delta / 0.04).clamp(0.0, 1.0);
    let art_face = play_size * (1.0 + art_motion.scale_delta);
    let art_radius = play_size * 0.5 + (canvas.u(14.0) - play_size * 0.5) * art_press;
    canvas.rect(
        play_cx - art_face * 0.5,
        play_cy - art_face * 0.5,
        art_face,
        art_face,
        art_radius,
        mul_alpha(style.accent, play_opacity),
    );
    canvas.icon_centered(
        if view.playing { "pause" } else { "play_arrow" },
        play_cx,
        play_cy,
        canvas.u(26.0),
        mul_alpha(style.fg_accent, play_opacity),
        play_opacity,
    );
    if view.has {
        canvas.target(
            MediaControl::Toggle,
            play_cx - play_size * 0.5,
            play_cy - play_size * 0.5,
            play_size,
            play_size,
        );
    }
    if inst.opts.show_progress && view.has {
        let prog_w = ((canvas.w - corner * 2.0) * view.progress).max(0.0);
        if prog_w > 0.0 {
            canvas.rect(
                corner,
                canvas.h - canvas.u(3.0),
                prog_w,
                canvas.u(3.0),
                canvas.u(3.0) * 0.5,
                style.accent,
            );
        }
    }
}

fn paint_media_disc(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid disc: progress ring (always drawn) around a cookie12 record.
    // The record's rotation animation has no DrawItem rotation, so the
    // cover stays static; the fallback note does not turn in Lucid either.
    let view = MediaView::resolve(ctx);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let d = canvas.w.min(canvas.h).max(1.0);
    canvas.circular_progress(
        cx,
        cy,
        (d - canvas.u(16.0)).max(1.0),
        canvas.u(6.0),
        view.progress,
        style.accent,
        with_alpha(style.ink, 0.14),
        true,
    );
    let rec = (d - canvas.u(40.0)).max(1.0);
    let points = shape_outline_points(
        MaterialShape::Cookie12Sided,
        MaterialShape::Cookie12Sided,
        0.0,
        cx - rec * 0.5,
        cy - rec * 0.5,
        rec,
    );
    let fallback = DrawItem::Rect {
        x: cx - rec * 0.5,
        y: cy - rec * 0.5,
        w: rec,
        h: rec,
        radii: [rec * 0.5; 4],
        fill: with_alpha(style.ink, 0.1),
        border: None,
    };
    canvas.polygon(points, with_alpha(style.ink, 0.1), Some(fallback));
    if let Some(source) = media_art_source(ctx) {
        canvas.items.push(DrawItem::Image {
            x: cx - rec * 0.5,
            y: cy - rec * 0.5,
            w: rec,
            h: rec,
            source: source.to_string(),
            shape: Some(MaterialShape::Cookie12Sided.id().to_owned()),
            corner: rec * 0.5,
            alpha: 1.0,
        });
    } else {
        canvas.icon_centered("music_note", cx, cy, (rec * 0.34).round(), style.faint, 1.0);
    }
    // Centre play button: faded/scaled in only when paused or hovered
    // (Lucid opacity + scale behaviours, driven by hover_progress).
    let hovered_here = ctx.hovered_uid == Some(inst.uid.as_str());
    let shown = if view.playing {
        if hovered_here {
            clamp01(ctx.hover_progress)
        } else {
            0.0
        }
    } else {
        1.0
    };
    if view.has && shown > 0.01 {
        canvas.target(
            MediaControl::Toggle,
            cx - canvas.u(28.0),
            cy - canvas.u(28.0),
            canvas.u(56.0),
            canvas.u(56.0),
        );
    }
    if shown > 0.01 {
        let disc_motion = ctx
            .buttons
            .iter()
            .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Toggle)
            .map(|(_, _, motion)| *motion)
            .unwrap_or_default();
        let press = (-disc_motion.scale_delta / 0.04).clamp(0.0, 1.0);
        let size = canvas.u(56.0) * (0.7 + 0.3 * shown);
        let opacity = (if view.has { 1.0 } else { 0.4 }) * shown;
        let radius = glint::widgets::press_corner_radius(canvas.u(28.0), canvas.u(56.0), press);
        canvas.rect(
            cx - size * 0.5,
            cy - size * 0.5,
            size,
            size,
            radius.min(size * 0.5),
            mul_alpha(style.accent, opacity),
        );
        canvas.icon_centered(
            if view.playing { "pause" } else { "play_arrow" },
            cx,
            cy,
            canvas.u(30.0),
            mul_alpha(style.fg_accent, opacity),
            opacity,
        );
    }
}

fn paint_media_pill(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid pill: progress ring (flat) around a round cover at the left
    // end, title/artist column, PlayShape then a single next SkipShape.
    let view = MediaView::resolve(ctx);
    let cy = canvas.h * 0.5;
    let ring_d = (canvas.h - canvas.u(16.0)).max(1.0);
    let ring_cx = canvas.u(8.0) + ring_d * 0.5;
    if inst.opts.show_progress && view.has {
        canvas.circular_progress(
            ring_cx,
            cy,
            ring_d,
            canvas.u(3.0),
            view.progress,
            style.accent,
            with_alpha(style.ink, 0.14),
            false,
        );
    }
    let art = (ring_d - canvas.u(12.0)).max(1.0);
    paint_cover(
        canvas,
        inst,
        style,
        ctx,
        ring_cx - art * 0.5,
        cy - art * 0.5,
        art,
        art,
        art * 0.5,
    );

    let next_size = canvas.u(40.0);
    let next_cx = canvas.w - canvas.u(16.0) - next_size * 0.5;
    let play_size = canvas.u(56.0);
    let play_cx = next_cx - next_size * 0.5 - canvas.u(6.0) - play_size * 0.5;

    let col_x = canvas.u(8.0) + ring_d + canvas.u(12.0);
    let col_w = (play_cx - play_size * 0.5 - canvas.u(10.0) - col_x).max(1.0);
    let title_size = canvas.u(14.0);
    let artist_size = canvas.u(12.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let col_top = cy - (title_lh + artist_lh) * 0.5;
    media_line(
        canvas,
        col_x,
        col_top + title_lh * 0.5,
        &view.title,
        title_size,
        560,
        style.ink,
        col_w,
        inst.opts.scroll,
    );
    if !view.artist.is_empty() {
        canvas.text_at(
            col_x,
            col_top + title_lh + artist_lh * 0.5,
            view.artist.clone(),
            artist_size,
            420,
            style.dim,
            TextAnchor::Start,
            Some(col_w),
        );
    }

    paint_play_shape(
        canvas,
        inst,
        ctx,
        play_cx,
        cy,
        play_size,
        style.accent,
        style.fg_accent,
    );
    let motion = ctx
        .buttons
        .iter()
        .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Next)
        .map(|(_, _, motion)| *motion)
        .unwrap_or_default();
    draw_skip_button(
        canvas,
        "skip_next",
        next_cx,
        cy,
        next_size,
        with_alpha(style.accent, 0.16),
        style.accent,
        if view.has && view.can_next { 1.0 } else { 0.4 },
        motion,
    );
    if view.has && view.can_next {
        canvas.target(
            MediaControl::Next,
            next_cx - next_size * 0.5,
            cy - next_size * 0.5,
            next_size,
            next_size,
        );
    }
}

fn paint_media_orbit(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid orbit: round face, wavy progress ring just inside it, a
    // title pill over a round cover at the heart, PlayShape on the
    // cover's foot and the skips along the lower face.
    let view = MediaView::resolve(ctx);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let d = canvas.w.min(canvas.h).max(1.0);
    centred_disc(canvas, cx, cy, d, with_alpha(style.card_fill, 1.0));
    if inst.opts.show_progress && view.has {
        canvas.circular_progress(
            cx,
            cy,
            (d - (d * 0.05).round()).max(1.0),
            (d * 0.034).round().max(1.0),
            view.progress,
            style.accent,
            with_alpha(style.ink, 0.14),
            true,
        );
    }
    // Title pill.
    let title_size = canvas.u(12.0);
    let pill_h = canvas.u(24.0);
    let pill_max_w = (d * 0.46).round();
    let title_w = text_width(&view.title, title_size, 600);
    let pill_w = (title_w + canvas.u(20.0)).min(pill_max_w).max(1.0);
    let pill_y = cy - d * 0.32 - pill_h * 0.5;
    canvas.rect(
        cx - pill_w * 0.5,
        pill_y,
        pill_w,
        pill_h,
        pill_h * 0.5,
        with_alpha(style.accent, 0.16),
    );
    canvas.text_at(
        cx,
        pill_y + pill_h * 0.5,
        view.title.clone(),
        title_size,
        600,
        style.ink,
        TextAnchor::Center,
        Some((pill_w - canvas.u(20.0)).max(1.0)),
    );
    // Cover at the heart.
    let art = (d * 0.5).round().max(1.0);
    let art_x = cx - art * 0.5;
    let art_y = cy - d * 0.233;
    paint_cover(canvas, inst, style, ctx, art_x, art_y, art, art, art * 0.5);
    // Play on the cover's foot.
    let play_size = (d * 0.22).round().max(1.0);
    paint_play_shape(
        canvas,
        inst,
        ctx,
        cx,
        art_y + art,
        play_size,
        style.accent,
        style.fg_accent,
    );
    // Skips low on the face.
    let skip_size = (d * 0.158).round().max(1.0);
    let skip_cy = cy + d * 0.25;
    for (dir, can, name, action) in [
        (
            -1i32,
            view.can_prev,
            "skip_previous",
            MediaControl::Previous,
        ),
        (1i32, view.can_next, "skip_next", MediaControl::Next),
    ] {
        let sx = cx + dir as f32 * d * 0.242;
        let motion = ctx
            .buttons
            .iter()
            .find(|(uid, act, _)| uid == &inst.uid && *act == action)
            .map(|(_, _, motion)| *motion)
            .unwrap_or_default();
        draw_skip_button(
            canvas,
            name,
            sx,
            skip_cy,
            skip_size,
            with_alpha(style.accent, 0.16),
            style.accent,
            if view.has && can { 1.0 } else { 0.4 },
            motion,
        );
        if view.has && can {
            canvas.target(
                action,
                sx - skip_size * 0.5,
                skip_cy - skip_size * 0.5,
                skip_size,
                skip_size,
            );
        }
    }
}

fn centred_disc(canvas: &mut Canvas, cx: f32, cy: f32, d: f32, fill: Rgba) {
    let points = shape_outline_points(
        MaterialShape::Circle,
        MaterialShape::Circle,
        0.0,
        cx - d * 0.5,
        cy - d * 0.5,
        d,
    );
    let fallback = DrawItem::Rect {
        x: cx - d * 0.5,
        y: cy - d * 0.5,
        w: d,
        h: d,
        radii: [d * 0.5; 4],
        fill,
        border: None,
    };
    canvas.polygon(points, fill, Some(fallback));
}

fn paint_media_capsule(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid capsule: round cover on top, the track column turned
    // sideways in the middle, next then a big play at the foot.
    // DrawItem text has no rotation, so the middle column is drawn
    // horizontal (centred) instead of rotated -90 degrees; geometry
    // and controls otherwise follow the QML.
    let view = MediaView::resolve(ctx);
    let media = ctx.data.media.as_ref();
    let cx = canvas.w * 0.5;
    let art_w = (canvas.w - canvas.u(24.0)).max(1.0);
    let art_y = canvas.u(12.0);
    paint_cover(
        canvas,
        inst,
        style,
        ctx,
        cx - art_w * 0.5,
        art_y,
        art_w,
        art_w,
        art_w * 0.5,
    );

    let play_size = (canvas.w - canvas.u(28.0)).max(1.0);
    let play_cy = canvas.h - canvas.u(14.0) - play_size * 0.5;
    let next_size = canvas.u(44.0);
    let next_cy = play_cy - play_size * 0.5 - canvas.u(8.0) - next_size * 0.5;

    let span_from = art_y + art_w + canvas.u(14.0);
    let span_to = next_cy - next_size * 0.5 - canvas.u(14.0);
    let span = (span_to - span_from).max(1.0);
    let col_w = span.min((canvas.w - canvas.u(16.0)).max(1.0));
    let title_size = canvas.u(14.0);
    let artist_size = canvas.u(12.0);
    let title_lh = line_height(title_size);
    let artist_lh = line_height(artist_size);
    let prog_h = if inst.opts.show_progress && view.has {
        canvas.u(3.0) + canvas.u(4.0) + canvas.u(2.0)
    } else {
        0.0
    };
    let col_h = title_lh + canvas.u(2.0) + artist_lh + prog_h;
    let col_top = span_from + (span - col_h) * 0.5;
    media_line(
        canvas,
        cx - col_w * 0.5,
        col_top + title_lh * 0.5,
        &view.title,
        title_size,
        600,
        style.ink,
        col_w,
        inst.opts.scroll,
    );
    if !view.artist.is_empty() {
        canvas.text_at(
            cx - col_w * 0.5,
            col_top + title_lh + canvas.u(2.0) + artist_lh * 0.5,
            view.artist.clone(),
            artist_size,
            420,
            style.dim,
            TextAnchor::Start,
            Some(col_w),
        );
    }
    if inst.opts.show_progress && view.has {
        let prog_y = col_top + title_lh + canvas.u(2.0) + artist_lh + prog_h * 0.5;
        canvas.seek_target(media, cx - col_w * 0.5, prog_y, col_w);
        draw_linear_progress(
            canvas,
            cx - col_w * 0.5,
            prog_y,
            col_w,
            view.progress,
            canvas.u(3.0),
            canvas.u(2.0),
            canvas.u(18.0).max(1.0),
            view.wave_time * std::f32::consts::TAU / 1.4,
            with_alpha(style.ink, 0.14),
            style.accent,
        );
    }

    let motion_next = ctx
        .buttons
        .iter()
        .find(|(uid, action, _)| uid == &inst.uid && *action == MediaControl::Next)
        .map(|(_, _, motion)| *motion)
        .unwrap_or_default();
    draw_skip_button(
        canvas,
        "skip_next",
        cx,
        next_cy,
        next_size,
        with_alpha(style.accent, 0.16),
        style.accent,
        if view.has && view.can_next { 1.0 } else { 0.4 },
        motion_next,
    );
    if view.has && view.can_next {
        canvas.target(
            MediaControl::Next,
            cx - next_size * 0.5,
            next_cy - next_size * 0.5,
            next_size,
            next_size,
        );
    }
    paint_play_shape(
        canvas,
        inst,
        ctx,
        cx,
        play_cy,
        play_size,
        style.accent,
        style.fg_accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Canvas {
        Canvas {
            w: 240.0,
            h: 60.0,
            radius: 0.0,
            scale: 1.0,
            shadow_flex: false,
            frame_seconds: 0.0,
            reduced_motion: false,
            targets: Vec::new(),
            calendar_targets: Vec::new(),
            widget_targets: Vec::new(),
            items: Vec::new(),
        }
    }

    fn wave<'a>(items: &'a [DrawItem]) -> &'a Vec<(f32, f32)> {
        items
            .iter()
            .find_map(|item| match item {
                DrawItem::Polygon { points, .. } => Some(points),
                _ => None,
            })
            .expect("wavy active stroke polygon")
    }

    /// Every cap point sits on a radius-`half` circle around the endpoint,
    /// and the arc bulges past the flat cut on both ends.
    fn assert_round_caps(points: &[(f32, f32)], half: f32, left: f32, right: f32) {
        let arcs = WAVE_CAP_STEPS - 1;
        let n = (points.len() - 2 * arcs) / 2;
        // (top endpoint, bottom endpoint, first arc point) for each cap.
        let caps = [
            (0, 2 * n + arcs - 1, 2 * n + arcs), // start cap
            (n - 1, n + arcs, n),                // end cap
        ];
        for (top, bottom, arc) in caps {
            let (ex, ey) = points[top];
            let (bx, by) = points[bottom];
            let cx = (ex + bx) * 0.5;
            let cy = (ey + by) * 0.5;
            for &(px, py) in &points[arc..arc + arcs] {
                let radius = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                assert!(
                    (radius - half).abs() < 1e-3,
                    "cap point {px},{py} radius {radius} != {half}"
                );
            }
        }
        assert!(points.iter().any(|&(px, _)| px <= left + 1e-3));
        assert!(points.iter().any(|&(px, _)| px >= right - 1e-3));
    }

    #[test]
    fn wavy_progress_has_round_butt_caps_and_stays_in_bounds() {
        let x = 10.0;
        let mid = 30.0;
        let width = 200.0;
        let thickness = 4.0;
        let amplitude = 2.0;
        let mut c = canvas();
        draw_linear_progress(
            &mut c, x, mid, width, 0.5, thickness, amplitude, 24.0, 0.3, [0.5; 4], [1.0; 4],
        );
        let points = wave(&c.items);
        // 49 centres -> 98 straight-edge points + 7 arc points per end.
        assert_eq!(points.len(), 49 * 2 + 2 * (WAVE_CAP_STEPS - 1));
        assert_round_caps(points, thickness * 0.5, x, x + width * 0.5);
        for &(px, py) in points {
            assert!(
                (x..=x + width * 0.5).contains(&px),
                "x {px} out of active stroke"
            );
            assert!(
                (mid - amplitude - thickness * 0.5 - 1e-3
                    ..=mid + amplitude + thickness * 0.5 + 1e-3)
                    .contains(&py),
                "y {py} out of ribbon bounds"
            );
        }
    }

    #[test]
    fn envelope_and_full_progress_paths_keep_the_same_caps() {
        for &progress in &[0.5, 1.0] {
            let mut c = canvas();
            draw_linear_progress_ex(
                &mut c, 10.0, 30.0, 200.0, progress, 4.0, 2.0, 24.0, 0.3, [0.5; 4], [1.0; 4],
                true,  // envelope taper, used by orbit/WaveSeek callers
                false, // no rail stop dot
            );
            let points = wave(&c.items);
            // Envelope callers stop the wave 6dp before the active end.
            let end = 10.0 + 200.0 * progress - c.u(6.0);
            assert!(points.len() > 2 * (WAVE_CAP_STEPS - 1));
            assert_round_caps(points, 2.0, 10.0, end);
            assert!(points
                .iter()
                .all(|&(px, _)| (10.0..=end + 1e-3).contains(&px)));
        }
    }

    #[test]
    fn flat_progress_has_no_wave_polygon() {
        let mut c = canvas();
        draw_linear_progress(
            &mut c, 10.0, 30.0, 200.0, 0.7, 4.0, 0.0, 24.0, 0.0, [0.5; 4], [1.0; 4],
        );
        assert!(c
            .items
            .iter()
            .all(|item| !matches!(item, DrawItem::Polygon { .. })));
    }
}
