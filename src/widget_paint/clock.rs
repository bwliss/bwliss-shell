// SPDX-License-Identifier: LicenseRef-Unknown
//! Clock widget painting.
//!
//! Transcribed from Lucid `lucidwidgets/ClockWidget.qml`: every variant
//! paints its own geometry here (stack/digital were already native; the
//! rest previously fell back to a centred `H:MM`). The shape face's
//! per-second turn and the dial's hand/dot glides are derived from the
//! sub-second frame fraction, matching Lucid's rotation behaviours.
//! The poster face uses the sans family bold — Lucid's bundled
//! `LucidPoster.ttf` is not part of the Bwliss assets.

use super::*;

pub fn paint_clock(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let now = ctx.data.now;
    let use_24h = clock_use_24h(inst.opts.hour_mode, ctx.data.use_24h);
    canvas.widget_target(WidgetAction::Clock, 0.0, 0.0, canvas.w, canvas.h);
    match inst.variant.as_str() {
        "stack" => paint_clock_stack(canvas, inst, style, now, use_24h),
        "digital" => paint_clock_digital(canvas, inst, style, now, use_24h, ctx.data.use_24h),
        "analog" => paint_clock_analog(canvas, inst, style, ctx, now),
        "shape" => paint_clock_shape(canvas, inst, style, ctx, now, use_24h),
        "minimal" => paint_clock_minimal(canvas, inst, style, now, use_24h),
        "oval" => paint_clock_oval(canvas, inst, style, ctx, now, use_24h),
        "dial" => paint_clock_dial(canvas, inst, style, ctx, now),
        "poster" => paint_clock_poster(canvas, inst, style, now, use_24h),
        "world" => paint_clock_world(canvas, inst, style, now, use_24h),
        _ => paint_clock_fallback(canvas, inst, style, now, use_24h),
    }
}

/// Clockwise-from-twelve direction for a hand angle in degrees.
fn hand_dir(angle_deg: f32) -> (f32, f32) {
    let a = angle_deg.to_radians();
    (a.sin(), -a.cos())
}

/// Capsule hand polygon: rounded ends, a `width / 2` tail behind the
/// centre and the tip at `len` from the centre. `angle_deg` is
/// clockwise from twelve o'clock. (Lucid hands are radius-half-width
/// rects anchored so the tail sits width/2 below centre.)
fn hand_polygon(cx: f32, cy: f32, len: f32, width: f32, angle_deg: f32) -> Vec<(f32, f32)> {
    let (dx, dy) = hand_dir(angle_deg);
    // Perpendicular to (dx, dy) is (-dy, dx).
    let (qx, qy) = (-dy, dx);
    let hw = (width * 0.5).max(0.5);
    let at = |u: f32, v: f32| (cx + dx * u + qx * v, cy + dy * u + qy * v);
    let tip_u = (len - hw).max(0.0);
    let mut pts = Vec::new();
    // Left side from the tail centre to the tip centre, tip cap, right
    // side back, tail cap.
    pts.push(at(0.0, hw));
    pts.push(at(tip_u, hw));
    for i in 1..7 {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
        pts.push(at(tip_u + a.sin() * hw, a.cos() * hw));
    }
    pts.push(at(tip_u, -hw));
    pts.push(at(0.0, -hw));
    for i in 1..7 {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
        pts.push(at(-a.sin() * hw, -a.cos() * hw));
    }
    pts
}

fn centred_shape(
    canvas: &mut Canvas,
    shape: MaterialShape,
    cx: f32,
    cy: f32,
    size: f32,
    fill: Rgba,
) {
    centred_shape_rotated(canvas, shape, cx, cy, size, 0.0, fill);
}

fn centred_shape_rotated(
    canvas: &mut Canvas,
    shape: MaterialShape,
    cx: f32,
    cy: f32,
    size: f32,
    rotation_deg: f32,
    fill: Rgba,
) {
    let mut points =
        shape_outline_points(shape, shape, 0.0, cx - size * 0.5, cy - size * 0.5, size);
    if rotation_deg.abs() > 0.01 {
        let a = rotation_deg.to_radians();
        let (sin, cos) = a.sin_cos();
        for p in &mut points {
            let (dx, dy) = (p.0 - cx, p.1 - cy);
            *p = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        }
    }
    let fallback = DrawItem::Rect {
        x: cx - size * 0.5,
        y: cy - size * 0.5,
        w: size,
        h: size,
        radii: [size * 0.5; 4],
        fill,
        border: None,
    };
    canvas.polygon(points, fill, Some(fallback));
}

pub fn paint_clock_stack(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    now: DateTime,
    use_24h: bool,
) {
    let show_date = inst.opts.show_date;
    let date_size = canvas.u(11.0).max((canvas.h * 0.06).round());
    let date_box = if show_date {
        (date_size * 1.45).round()
    } else {
        0.0
    };
    let unit = canvas
        .u(24.0)
        .max(
            ((canvas.h - canvas.u(64.0) - date_box) / 1.64).min((canvas.w - canvas.u(64.0)) / 1.35),
        )
        .max(1.0);
    let hour_h = (unit * 0.82).round();
    let digits_h = (unit * 1.64).round();
    let date_lh = line_height(date_size);
    let group_h = digits_h
        + if show_date {
            canvas.u(2.0) + date_lh
        } else {
            0.0
        };
    let group_y = ((canvas.h - group_h) / 2.0).round() - (unit * 0.02).round();
    let center_x = canvas.w * 0.5;

    // Lucid stack: weight 620, tabular, letterSpacing -round(unit*0.03)
    // with matching right padding so the tightened run stays centred.
    let tracking_em = -(unit * 0.03).round() / unit;
    let hour_text = clock_hour_text(now, use_24h);
    let minute_text = clock_minute_text(now);
    let second_line_y = group_y + hour_h;
    canvas.tracked_tabular_text_at(
        center_x,
        group_y + hour_h * 0.5,
        hour_text,
        unit,
        620,
        style.ink,
        TextAnchor::Center,
        Some(canvas.w),
        tracking_em,
    );
    canvas.tracked_tabular_text_at(
        center_x,
        second_line_y + hour_h * 0.5,
        minute_text,
        unit,
        620,
        style.accent,
        TextAnchor::Center,
        Some(canvas.w),
        tracking_em,
    );
    if show_date {
        let mut date = format!(
            "{} {} {}",
            now.short_weekday_name(),
            now.day,
            now.short_month_name()
        );
        if inst.opts.seconds {
            date.push_str(&format!("  ·  {:02}", now.second));
        }
        let date_center = group_y + digits_h + canvas.u(2.0) + date_lh * 0.5;
        canvas.text_at(
            center_x,
            date_center,
            date,
            date_size,
            640,
            style.ink,
            TextAnchor::Center,
            Some(canvas.w),
        );
    }
}

pub fn paint_clock_digital(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    now: DateTime,
    use_24h: bool,
    world_24h: bool,
) {
    // Lucid digital: 74dp weight 620 tabular at (22, 10)dp; the side
    // column (seconds titleMedium accent over AM/PM labelLarge dim,
    // spacing 0) is pinned to the time's bottom edge less 16dp.
    let time_size = canvas.u(74.0);
    let time_text = format!(
        "{}:{}",
        clock_hour_text(now, use_24h),
        clock_minute_text(now)
    );
    let x = canvas.u(22.0);
    let time_cy = canvas.u(10.0) + line_height(time_size) * 0.5;
    canvas.tabular_text_at(
        x,
        time_cy,
        time_text.clone(),
        time_size,
        620,
        style.ink,
        TextAnchor::Start,
        Some((canvas.w - x * 2.0).max(1.0)),
    );
    let sec_size = canvas.u(16.0);
    let ampm_size = canvas.u(13.0);
    let col_h = (if inst.opts.seconds {
        line_height(sec_size)
    } else {
        0.0
    }) + (if use_24h { 0.0 } else { line_height(ampm_size) });
    if col_h > 0.0 {
        // 7dp off the digits: the tabular estimate now matches the
        // rendered advance within ~3px at 74dp, so this reads as a
        // deliberate gap without the badge floating away from the time.
        let side_x = x + tabular_text_width(&time_text, time_size, 620, 0.0) + canvas.u(7.0);
        let col_bottom = time_cy + line_height(time_size) * 0.5 - canvas.u(16.0);
        let mut top = col_bottom - col_h;
        if inst.opts.seconds {
            let lh = line_height(sec_size);
            canvas.tabular_text_at(
                side_x,
                top + lh * 0.5,
                format!("{:02}", now.second),
                sec_size,
                600,
                style.accent,
                TextAnchor::Start,
                None,
            );
            top += lh;
        }
        if !use_24h {
            let lh = line_height(ampm_size);
            canvas.text_at(
                side_x,
                top + lh * 0.5,
                if now.hour < 12 { "AM" } else { "PM" },
                ampm_size,
                560,
                style.dim,
                TextAnchor::Start,
                None,
            );
        }
    }
    if inst.opts.show_date {
        let date = format!("{}, {} {}", now.weekday_name(), now.day, now.month_name());
        canvas.text_at(
            canvas.u(24.0),
            canvas.h - canvas.u(18.0) - line_height(canvas.u(14.0)) * 0.5,
            date,
            canvas.u(14.0),
            520,
            style.dim,
            TextAnchor::Start,
            Some((canvas.w - canvas.u(48.0)).max(1.0)),
        );
    }
    let _ = world_24h;
}

pub fn paint_clock_analog(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    now: DateTime,
) {
    // Lucid analog: cookie12 face inset 12dp, ticks at r-16dp (7dp every
    // third, 4dp else), chunky hands, accent seconds dot, and a date
    // window standing in for the 3 given the date is shown.
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let r = (canvas.w.min(canvas.h) * 0.5 - canvas.u(12.0)).max(1.0);
    centred_shape(
        canvas,
        MaterialShape::Cookie12Sided,
        cx,
        cy,
        r * 2.0,
        with_alpha(style.ink, 0.08),
    );
    for index in 0..12u32 {
        if inst.opts.show_date && index == 3 {
            continue;
        }
        let (dx, dy) = hand_dir(index as f32 / 12.0 * 360.0);
        let tick = if index % 3 == 0 {
            canvas.u(7.0)
        } else {
            canvas.u(4.0)
        };
        let d = (r - canvas.u(16.0)).max(0.0);
        let tx = cx + dx * d;
        let ty = cy + dy * d;
        let fill = if index % 3 == 0 {
            style.ink
        } else {
            with_alpha(style.ink, 0.4)
        };
        canvas.circle(tx, ty, tick * 0.5, fill);
    }
    if inst.opts.show_date {
        let date_text = now.day.to_string();
        let date_size = canvas.u(12.0);
        let win_w = text_width(&date_text, date_size, 660) + canvas.u(12.0);
        let win_h = canvas.u(22.0);
        let win_x = cx + r - canvas.u(22.0) - win_w;
        canvas.rect(
            win_x,
            cy - win_h * 0.5,
            win_w,
            win_h,
            canvas.u(8.0),
            with_alpha(style.accent, 0.18),
        );
        canvas.tabular_text_at(
            cx + r - canvas.u(22.0) - win_w * 0.5,
            cy,
            date_text,
            date_size,
            660,
            style.accent,
            TextAnchor::Center,
            None,
        );
    }
    // Smooth minute advance from the eased second hand (260ms OutBack,
    // reduced-motion snaps), not a per-second step; the hour hand
    // follows the eased minute angle so it glides across the hour too.
    let ms_into_second = (ctx.data.frame_ms % 1000) as u32;
    let second_angle = eased_second_angle_deg(now.second, ms_into_second, ctx.reduced_motion);
    let minute_angle = f32::from(now.minute) * 6.0 + second_angle / 60.0;
    let hour_angle = f32::from(now.hour % 12) * 30.0 + minute_angle / 12.0;
    // Lucid rect heights 0.52r/0.8r anchored width/2 above centre, so
    // the tips land at height - width/2 with a width/2 tail.
    canvas.polygon(
        hand_polygon(
            cx,
            cy,
            (r * 0.52 - canvas.u(11.0) * 0.5).max(1.0),
            canvas.u(11.0),
            hour_angle,
        ),
        style.accent,
        None,
    );
    canvas.polygon(
        hand_polygon(
            cx,
            cy,
            (r * 0.8 - canvas.u(6.0) * 0.5).max(1.0),
            canvas.u(6.0),
            minute_angle,
        ),
        style.ink,
        None,
    );
    canvas.circle(cx, cy, canvas.u(14.0) * 0.5, style.ink);
    if inst.opts.seconds {
        let (dx, dy) = hand_dir(second_angle);
        let d = (r - canvas.u(3.0)).max(0.0);
        canvas.circle(cx + dx * d, cy + dy * d, canvas.u(10.0) * 0.5, style.accent);
    }
}

pub fn paint_clock_shape(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    now: DateTime,
    use_24h: bool,
) {
    // Lucid shape: one big MaterialShape (the `shape` option, cookie9
    // default) at min(w,h)-18dp, time 56dp/640 tabular in fgInkAccent
    // over the date (labelLarge, 80% fg), column spacing -4dp. With
    // seconds on, the shape turns one step per second (500ms spatial
    // glide in QML); the text stays upright.
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let size = (canvas.w.min(canvas.h) - canvas.u(18.0)).max(1.0);
    let shape = MaterialShape::from_id(&inst.opts.shape).unwrap_or(MaterialShape::Cookie9Sided);
    let rotation = if inst.opts.seconds {
        // Lucid: 500ms spatial glide to the next second step; snaps
        // straight there under reduced motion (glint::motion::ease_step).
        let frac = (ctx.data.frame_ms % 1000) as f32 / 1000.0;
        let target = f32::from(now.second) * 6.0;
        glint::motion::ease_step(target - 6.0, target, frac, 0.5, ctx.reduced_motion)
    } else {
        0.0
    };
    centred_shape_rotated(canvas, shape, cx, cy, size, rotation, style.accent);
    let time_size = canvas.u(56.0);
    let time_text = format!(
        "{}:{}",
        clock_hour_text(now, use_24h),
        clock_minute_text(now)
    );
    let time_lh = line_height(time_size);
    let date_size = canvas.u(13.0);
    let date_lh = if inst.opts.show_date {
        line_height(date_size)
    } else {
        0.0
    };
    let group_h = time_lh - canvas.u(4.0) + date_lh;
    let top = cy - group_h * 0.5;
    canvas.tabular_text_at(
        cx,
        top + time_lh * 0.5,
        time_text,
        time_size,
        640,
        style.fg_accent,
        TextAnchor::Center,
        None,
    );
    if inst.opts.show_date {
        let date = format!(
            "{} {} {}",
            now.short_weekday_name(),
            now.day,
            now.short_month_name()
        );
        canvas.text_at(
            cx,
            top + time_lh - canvas.u(4.0) + date_lh * 0.5,
            date,
            date_size,
            560,
            with_alpha(style.fg_accent, 0.8),
            TextAnchor::Center,
            None,
        );
    }
}

pub fn paint_clock_minimal(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    _style: &Style,
    now: DateTime,
    use_24h: bool,
) {
    // Lucid minimal: white ShadowText on the wallpaper — time 58dp/600
    // with AM/PM 18dp pinned low beside it, date 15dp/520 at 85% under,
    // column spacing -6dp, left margin 6dp. ShadowText carries no
    // tabular feature, so these stay plain shadow text.
    let time_size = canvas.u(58.0);
    let time_text = format!(
        "{}:{}",
        clock_hour_text(now, use_24h),
        clock_minute_text(now)
    );
    let time_w = text_width(&time_text, time_size, 600);
    let time_lh = line_height(time_size);
    let date_size = canvas.u(15.0);
    let date_lh = if inst.opts.show_date {
        line_height(date_size)
    } else {
        0.0
    };
    let group_h = time_lh - canvas.u(6.0) + date_lh;
    let top = (canvas.h - group_h) * 0.5;
    let x = canvas.u(6.0);
    canvas.shadow_text(
        x,
        top + time_lh * 0.5,
        time_text,
        time_size,
        600,
        WHITE,
        TextAnchor::Start,
        None,
        true,
    );
    if !use_24h {
        let ampm_size = canvas.u(18.0);
        // Anchored to the time row's bottom with a 12dp lift, 8dp clear of
        // the digits' measured run (the proportional estimate now tracks
        // the real advance within a pixel at 58dp).
        canvas.shadow_text(
            x + time_w + canvas.u(8.0),
            top + time_lh - canvas.u(12.0) - line_height(ampm_size) * 0.5,
            if now.hour < 12 { "AM" } else { "PM" },
            ampm_size,
            560,
            WHITE,
            TextAnchor::Start,
            None,
            true,
        );
    }
    if inst.opts.show_date {
        let date = format!("{}, {} {}", now.weekday_name(), now.day, now.month_name());
        canvas.shadow_text(
            x,
            top + time_lh - canvas.u(6.0) + date_lh * 0.5,
            date,
            date_size,
            520,
            with_alpha(WHITE, 0.85),
            TextAnchor::Start,
            None,
            true,
        );
    }
}

pub fn paint_clock_oval(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    now: DateTime,
    use_24h: bool,
) {
    // Lucid oval: round face of the tone fill, an accent band 84% x 38%
    // across it with the time (0.2d, 640, tabular) in fgInkAccent, the
    // weekday (titleSmall) over the band and the date under it.
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let d = canvas.w.min(canvas.h).max(1.0);
    let face_fill = with_alpha(style.card_fill, 1.0);
    // The face is a rounded rect, not the circle polygon: the scene
    // composites shapes after rects, so a polygon face painted over
    // the rect band below and swallowed the pill entirely. A pill
    // rect at radius d/2 is the same circle, in painter order.
    canvas.rect(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5, face_fill);
    // Keep the band visibly off the face: a light scheme's primary sits
    // at tone ~40 over the tone-30 face, and a punched/dark primary can
    // land on the face tone entirely, swallowing the pill. Push the
    // band tone at least 17 L* away from the face (Lucid direction:
    // upward, toward its lighter accent) at the accent's own hue.
    let face_tone = lucid_tone_of(rgb8(face_fill));
    let accent_tone = lucid_tone_of(rgb8(style.accent));
    let band_tone = if (accent_tone - face_tone).abs() >= 17.0 {
        accent_tone
    } else {
        let dir = if accent_tone >= face_tone { 1.0 } else { -1.0 };
        (face_tone + dir * 17.0).clamp(8.0, 92.0)
    };
    let band_fill = rgba(lucid_at_tone(rgb8(style.accent), band_tone), 1.0);
    let band_w = (d * 0.84).round();
    let band_h = (d * 0.38).round();
    canvas.rect(
        cx - band_w * 0.5,
        cy - band_h * 0.5,
        band_w,
        band_h,
        band_h * 0.5,
        band_fill,
    );
    // On-fill ink follows the band actually painted: pale over a deep
    // band, deep over a pale one (Lucid fgInkAccent = fgOnFill).
    let band_ink = rgba(
        lucid_at_tone(
            rgb8(style.fg_accent),
            if band_tone > 55.0 { 20.0 } else { 98.0 },
        ),
        1.0,
    );
    let time_size = (d * 0.2).round().max(1.0);
    let time_text = format!(
        "{}:{}",
        clock_hour_text(now, use_24h),
        clock_minute_text(now)
    );
    canvas.tabular_text_at(
        cx,
        cy,
        time_text,
        time_size,
        640,
        band_ink,
        TextAnchor::Center,
        None,
    );
    let label_size = canvas.u(14.0);
    let label_lh = line_height(label_size);
    let gap = (d * 0.05).round();
    let day_cy = cy - band_h * 0.5 - gap - label_lh * 0.5;
    canvas.text_at(
        cx,
        day_cy,
        now.weekday_name(),
        label_size,
        600,
        style.ink,
        TextAnchor::Center,
        None,
    );
    if inst.opts.show_date {
        let date = format!("{} {}", now.day, now.month_name());
        let date_cy = cy + band_h * 0.5 + gap + label_lh * 0.5;
        canvas.text_at(
            cx,
            date_cy,
            date,
            label_size,
            600,
            style.ink,
            TextAnchor::Center,
            None,
        );
    }
    if inst.opts.seconds {
        let ms_into_second = (ctx.data.frame_ms % 1000) as u32;
        let (dx, dy) = hand_dir(eased_second_angle_deg(
            now.second,
            ms_into_second,
            ctx.reduced_motion,
        ));
        let rr = (d * 0.5 - canvas.u(10.0)).max(0.0);
        canvas.circle(cx + dx * rr, cy + dy * rr, canvas.u(8.0) * 0.5, band_fill);
    }
}

fn rgb8(color: Rgba) -> [u8; 3] {
    [color[0], color[1], color[2]].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn paint_clock_dial(
    canvas: &mut Canvas,
    _inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    now: DateTime,
) {
    // Lucid dial: cookie12 face of the tone fill, two bold hands
    // (minute a tone-step off the accent, hour in ink), and — unless the
    // `dot` option is off — a seconds dot riding at 0.72r.
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    let d = canvas.w.min(canvas.h).max(1.0);
    let r = d * 0.5;
    centred_shape(
        canvas,
        MaterialShape::Cookie12Sided,
        cx,
        cy,
        d,
        with_alpha(style.card_fill, 1.0),
    );
    let light = lucid_tone_of(ctx.theme.surface) > 50.0;
    let minute_ink = rgba(
        lucid_at_tone(rgb8(style.accent), if light { 48.0 } else { 72.0 }),
        1.0,
    );
    let hand_w = (r * 0.16).round().max(1.0);
    // Lucid glides each minute step over 350ms (fast spatial) and the
    // seconds dot over 180ms; derive the glide from the sub-second
    // fraction of frame_ms so static paints land near the end angles.
    let frac = (ctx.data.frame_ms % 1000) as f32 / 1000.0;
    let elapsed_in_minute = f32::from(now.second) + frac;
    let minute_target = f32::from(now.minute) * 6.0;
    let minute_angle = glint::motion::ease_step(
        minute_target - 6.0,
        minute_target,
        elapsed_in_minute,
        0.35,
        ctx.reduced_motion,
    );
    let hour_target = (f32::from(now.hour % 12) + f32::from(now.minute) / 60.0) * 30.0;
    let hour_angle = glint::motion::ease_step(
        hour_target - 0.5,
        hour_target,
        elapsed_in_minute,
        0.35,
        ctx.reduced_motion,
    );
    // Rect heights 0.68r/0.42r + width/2 anchored width/2 above centre,
    // so the tips land at 0.68r/0.42r with a width/2 tail.
    canvas.polygon(
        hand_polygon(cx, cy, (r * 0.68).round().max(1.0), hand_w, minute_angle),
        minute_ink,
        None,
    );
    canvas.polygon(
        hand_polygon(cx, cy, (r * 0.42).round().max(1.0), hand_w, hour_angle),
        style.ink,
        None,
    );
    if _inst.opts.dot {
        let tertiary_src = if _inst.opts.tone == Tone::Tertiary {
            style.accent
        } else {
            style.tertiary
        };
        let dot_ink = rgba(
            lucid_at_tone(rgb8(tertiary_src), if light { 58.0 } else { 78.0 }),
            1.0,
        );
        let dot_target = f32::from(now.second) * 6.0;
        let dot_angle =
            glint::motion::ease_step(dot_target - 6.0, dot_target, frac, 0.18, ctx.reduced_motion);
        let (dx, dy) = hand_dir(dot_angle);
        let rr = r * 0.72;
        let dot = (r * 0.17).round().max(1.0);
        canvas.circle(cx + dx * rr, cy + dy * rr, dot * 0.5, dot_ink);
    }
}

pub fn paint_clock_poster(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    now: DateTime,
    use_24h: bool,
) {
    // Lucid poster: hour over minute in huge figures on the wallpaper,
    // sized so the 0.7em cap height pair plus the 0.056em gap fits the
    // card. White unless an explicit tone says accent (see module note
    // on the missing LucidPoster face).
    let px = (((canvas.h - canvas.u(16.0)) / (0.7 * 2.0 + 0.056))
        .min((canvas.w - canvas.u(16.0)) / 1.18))
    .round()
    .max(1.0);
    let cap_h = px * 0.7;
    let gap = px * 0.056;
    let headroom = ((canvas.h - cap_h * 2.0 - gap) / 2.0).max(0.0);
    // Centre by line box: Bwliss text centres on its line-height box,
    // Lucid on tight ink; the 1.32 line factor overshoots, so shrink
    // the effective centre span to the cap pair the QML lays out.
    // Lucid: an explicit tone paints in that tone's accent ink
    // (the minimal/poster style early-return would otherwise always
    // hand back the primary accent).
    let figure = match inst.opts.tone {
        Tone::Secondary => style.secondary,
        Tone::Tertiary => style.tertiary,
        Tone::Primary => style.accent,
        _ => WHITE,
    };
    let cx = canvas.w * 0.5;
    // Baseline-ish placement: text_at centres on the line box, whose
    // ink sits roughly centred for these lining figures.
    canvas.text_at(
        cx,
        headroom + cap_h * 0.5 + (line_height(px) - px) * 0.5,
        clock_hour_text(now, use_24h),
        px,
        700,
        figure,
        TextAnchor::Center,
        None,
    );
    canvas.text_at(
        cx,
        headroom + cap_h + gap + cap_h * 0.5 + (line_height(px) - px) * 0.5,
        clock_minute_text(now),
        px,
        700,
        figure,
        TextAnchor::Center,
        None,
    );
}

/// Zone presets for the world variant. Offsets are computed
/// DST-aware per instant via `zone_offset_minutes` (Lucid asks `date`).
const WORLD_ZONE_SETS: &[&[&str]; 3] = &[
    &["Europe/London", "Europe/Paris", "Europe/Moscow"],
    &["America/New_York", "America/Chicago", "America/Los_Angeles"],
    &["Asia/Dubai", "Asia/Tokyo", "Australia/Sydney"],
];

fn world_offset_text(diff_min: i32) -> String {
    if diff_min == 0 {
        return "Same time".to_string();
    }
    let sign = if diff_min > 0 { "+" } else { "−" };
    let abs = diff_min.abs();
    let whole = abs / 60;
    let frac = abs % 60;
    if frac == 0 {
        format!("{sign}{whole} h")
    } else {
        format!("{sign}{whole}:{frac:02} h")
    }
}

pub fn paint_clock_world(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    now: DateTime,
    use_24h: bool,
) {
    // Lucid world: three city rows (12dp margins, 3dp spacing), each a
    // faint ink wash with city + day/offset at left and the time at
    // right (first row in accent). `mine` needs the user's configured
    // cities, which WidgetData does not carry; it falls back to eu.
    let zones: &[&str] = match inst.opts.zones.as_str() {
        "us" => WORLD_ZONE_SETS[1],
        "asia" => WORLD_ZONE_SETS[2],
        _ => WORLD_ZONE_SETS[0],
    };
    // Recover the true unix instant from the local civil `now` with one
    // refinement pass over the local offset.
    let naive = now.naive_unix_seconds();
    let local_off_1 = local_utc_offset_minutes(naive);
    let unix_now = naive - i64::from(local_off_1) * 60;
    let local_off = local_utc_offset_minutes(unix_now);
    let margin = canvas.u(12.0);
    let spacing = canvas.u(3.0);
    let content_w = (canvas.w - margin * 2.0).max(1.0);
    let content_h = (canvas.h - margin * 2.0).max(1.0);
    let row_h = ((content_h - spacing * 2.0) / 3.0).max(1.0);
    let city_size = canvas.u(14.0);
    let detail_size = canvas.u(12.0);
    let time_size = canvas.u(22.0);
    let detail_lh = line_height(detail_size);
    let city_lh = line_height(city_size);
    for (index, tzid) in zones.iter().enumerate() {
        let offset = crate::widgets::zone_offset_minutes(tzid, unix_now);
        let y = margin + index as f32 * (row_h + spacing);
        let top_r = if index == 0 {
            canvas.u(18.0)
        } else {
            canvas.u(6.0)
        };
        let bot_r = if index + 1 == zones.len() {
            canvas.u(18.0)
        } else {
            canvas.u(6.0)
        };
        canvas.rect_radii(
            margin,
            y,
            content_w,
            row_h,
            [top_r, top_r, bot_r, bot_r],
            with_alpha(style.ink, 0.07),
        );
        let there = DateTime::from_unix(unix_now, offset);
        let city = tzid.rsplit('/').next().unwrap_or(tzid).replace('_', " ");
        let day_diff = days_from_civil(there.year, there.month, there.day)
            - days_from_civil(now.year, now.month, now.day);
        let day_text = match day_diff {
            0 => "Today",
            d if d > 0 => "Tomorrow",
            _ => "Yesterday",
        };
        let detail = format!("{day_text} · {}", world_offset_text(offset - local_off));
        let col_cy = y + row_h * 0.5;
        let col_top = col_cy - (city_lh + detail_lh) * 0.5;
        canvas.text_at(
            margin + canvas.u(14.0),
            col_top + city_lh * 0.5,
            city,
            city_size,
            560,
            style.ink,
            TextAnchor::Start,
            Some((content_w * 0.55).max(1.0)),
        );
        canvas.text_at(
            margin + canvas.u(14.0),
            col_top + city_lh + detail_lh * 0.5,
            detail,
            detail_size,
            420,
            style.dim,
            TextAnchor::Start,
            Some((content_w * 0.55).max(1.0)),
        );
        let time_text = format!(
            "{}:{}",
            clock_hour_text(there, use_24h),
            clock_minute_text(there)
        );
        canvas.tabular_text_at(
            margin + content_w - canvas.u(14.0),
            col_cy,
            time_text,
            time_size,
            600,
            if index == 0 { style.accent } else { style.ink },
            TextAnchor::End,
            None,
        );
    }
}

pub fn paint_clock_fallback(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    now: DateTime,
    use_24h: bool,
) {
    let big = (canvas.w.min(canvas.h) * 0.28).max(canvas.u(28.0));
    let time = format!(
        "{}:{}",
        clock_hour_text(now, use_24h),
        clock_minute_text(now)
    );
    canvas.tabular_text_at(
        canvas.w * 0.5,
        canvas.h * 0.5 - canvas.u(6.0),
        time,
        big,
        620,
        style.accent,
        TextAnchor::Center,
        Some(canvas.w),
    );
    if inst.opts.show_date {
        canvas.text_at(
            canvas.w * 0.5,
            canvas.h * 0.5 + big * 0.75,
            format!(
                "{} {} {}",
                now.short_weekday_name(),
                now.day,
                now.short_month_name()
            ),
            canvas.u(14.0),
            560,
            style.ink,
            TextAnchor::Center,
            Some(canvas.w - canvas.u(16.0)),
        );
    }
}
