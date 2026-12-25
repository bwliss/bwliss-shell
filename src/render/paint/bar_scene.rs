// SPDX-License-Identifier: MPL-2.0
//! Bar scene painting.

use super::weather_icon::paint_weather_icon;
use super::*;
use crate::render::{icon_vcenter, line_height};

#[allow(dead_code)]
pub fn bar_scene(model: &BarModel) -> Scene {
    bar_scene_with_palette(model, &ThemePalette::default())
}

pub fn bar_scene_with_palette(model: &BarModel, palette: &ThemePalette) -> Scene {
    bar_scene_animated_with_look(
        model,
        palette,
        &BarAnim::snap(model),
        &LookConfig::default(),
    )
}

#[allow(dead_code)]
pub fn bar_scene_animated(model: &BarModel, palette: &ThemePalette, anim: &BarAnim) -> Scene {
    bar_scene_animated_with_look(model, palette, anim, &LookConfig::default())
}

pub fn bar_scene_animated_with_look(
    model: &BarModel,
    palette: &ThemePalette,
    anim: &BarAnim,
    look: &LookConfig,
) -> Scene {
    let palette = Palette::from_theme_with_glass(palette, look.glass_alpha);
    let mut scene = Scene::new(hex(0x000000, 0.0));
    if look.bar.enabled {
        paint_full_bar(&mut scene, &palette, model, anim, look);
    }
    if look.bar.position == "bottom" {
        let height = bar_surface_metrics(look).layer_height;
        scene = scene.mirrored_y(height);
    }
    scene
}

pub fn cached_material_outline(shape: MaterialShape) -> Arc<ShapeGeometry> {
    static CACHE: OnceLock<Mutex<HashMap<MaterialShape, Arc<ShapeGeometry>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(outline) = guard.get(&shape) {
            return Arc::clone(outline);
        }
    }
    let outline = Arc::new(shape.outline());
    if let Ok(mut guard) = cache.lock() {
        guard.insert(shape, Arc::clone(&outline));
    }
    outline
}

pub fn flare_outline(mirrored: bool) -> Arc<ShapeGeometry> {
    static LEFT: OnceLock<Arc<ShapeGeometry>> = OnceLock::new();
    static RIGHT: OnceLock<Arc<ShapeGeometry>> = OnceLock::new();
    let build = || {
        let k = 0.552_284_8_f32;
        let cubics = if mirrored {
            // Left bottom flare: top edge full, concave quarter arc into x=0.
            vec![
                Cubic::from_points([0.0, 1.0], [0.0, 1.0 - k], [1.0 - k, 0.0], [1.0, 0.0]),
                Cubic::straight_line(1.0, 0.0, 0.0, 0.0),
                Cubic::straight_line(0.0, 0.0, 0.0, 1.0),
            ]
        } else {
            // Right bottom flare: top edge full, concave quarter arc into x=1.
            vec![
                Cubic::from_points([1.0, 1.0], [1.0, 1.0 - k], [k, 0.0], [0.0, 0.0]),
                Cubic::straight_line(0.0, 0.0, 1.0, 0.0),
                Cubic::straight_line(1.0, 0.0, 1.0, 1.0),
            ]
        };
        Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5]))
    };
    if mirrored {
        Arc::clone(LEFT.get_or_init(build))
    } else {
        Arc::clone(RIGHT.get_or_init(build))
    }
}

/// Closed perimeter outline for one bar module including optional left/right
/// concave notch flares, normalized into `(x - lf_w, y, lf_w + w + rf_w, h)`.
#[allow(clippy::too_many_arguments)]
pub fn bar_module_notch_outline_geometry(
    w: f32,
    h: f32,
    radii: [f32; 4],
    lf_w: f32,
    lf_d: f32,
    rf_w: f32,
    rf_d: f32,
    lw: f32,
) -> ShapeGeometry {
    let bw = (lf_w + w + rf_w).max(1.0);
    let bh = h.max(1.0);
    let half = (lw * 0.5).clamp(0.0, bh * 0.25);
    let k = 0.552_284_8_f32;
    let max_r = (w.min(h) * 0.5 - half).max(0.0);
    let has_l = lf_w > 0.5 && lf_d > 0.5;
    let has_r = rf_w > 0.5 && rf_d > 0.5;
    let tl = if has_l {
        0.0
    } else {
        radii[0].clamp(0.0, max_r)
    };
    let tr = if has_r {
        0.0
    } else {
        radii[1].clamp(0.0, max_r)
    };
    let br = radii[2].clamp(0.0, max_r);
    let bl = radii[3].clamp(0.0, max_r);
    let norm = |p: [f32; 2]| [p[0] / bw, p[1] / bh];
    let line = |a: [f32; 2], b: [f32; 2]| {
        let a = norm(a);
        let b = norm(b);
        Cubic::straight_line(a[0], a[1], b[0], b[1])
    };
    let mut cubics = Vec::with_capacity(10);
    let left_edge = lf_w + half;
    let right_edge = lf_w + w - half;
    let top_y = half;
    let bot_y = bh - half;

    let top_l = if has_l {
        [half, top_y]
    } else {
        [lf_w + tl, top_y]
    };
    let top_r = if has_r {
        [bw - half, top_y]
    } else {
        [lf_w + w - tr, top_y]
    };
    cubics.push(line(top_l, top_r));

    if has_r {
        let rd = rf_d.min(bh - br - half).max(top_y);
        let end = [right_edge, rd];
        let sx = top_r[0] - end[0];
        let sy = end[1] - top_r[1];
        cubics.push(Cubic::from_points(
            norm(top_r),
            norm([top_r[0] - k * sx, top_r[1]]),
            norm([end[0], end[1] - k * sy]),
            norm(end),
        ));
        cubics.push(line(end, [right_edge, bh - br]));
    } else {
        if tr > 0.5 {
            let p1 = [right_edge, tr];
            let sx = p1[0] - top_r[0];
            let sy = p1[1] - top_r[1];
            cubics.push(Cubic::from_points(
                norm(top_r),
                norm([top_r[0] + k * sx, top_r[1]]),
                norm([p1[0], p1[1] - k * sy]),
                norm(p1),
            ));
        }
        cubics.push(line([right_edge, tr.max(top_y)], [right_edge, bh - br]));
    }

    if br > 0.5 {
        let p0 = [right_edge, bh - br];
        let p1 = [lf_w + w - br, bot_y];
        let sx = p0[0] - p1[0];
        let sy = p1[1] - p0[1];
        cubics.push(Cubic::from_points(
            norm(p0),
            norm([p0[0], p0[1] + k * sy]),
            norm([p1[0] + k * sx, p1[1]]),
            norm(p1),
        ));
    }
    cubics.push(line([lf_w + w - br, bot_y], [lf_w + bl, bot_y]));

    if bl > 0.5 {
        let p0 = [lf_w + bl, bot_y];
        let p1 = [left_edge, bh - bl];
        let sx = p0[0] - p1[0];
        let sy = p0[1] - p1[1];
        cubics.push(Cubic::from_points(
            norm(p0),
            norm([p0[0] - k * sx, p0[1]]),
            norm([p1[0], p1[1] + k * sy]),
            norm(p1),
        ));
    }

    if has_l {
        let ld = lf_d.min(bh - bl - half).max(top_y);
        let start = [left_edge, ld];
        cubics.push(line([left_edge, bh - bl], start));
        let sx = start[0] - top_l[0];
        let sy = start[1] - top_l[1];
        cubics.push(Cubic::from_points(
            norm(start),
            norm([start[0], start[1] - k * sy]),
            norm([top_l[0] + k * sx, top_l[1]]),
            norm(top_l),
        ));
    } else {
        cubics.push(line([left_edge, bh - bl], [left_edge, tl.max(top_y)]));
        if tl > 0.5 {
            let p0 = [left_edge, tl];
            let sx = top_l[0] - p0[0];
            let sy = p0[1] - top_l[1];
            cubics.push(Cubic::from_points(
                norm(p0),
                norm([p0[0], p0[1] - k * sy]),
                norm([top_l[0] - k * sx, top_l[1]]),
                norm(top_l),
            ));
        }
    }
    ShapeGeometry::new(cubics, [0.5, 0.5])
}

/// The full bar's outline as one closed perimeter stroke: top edge, both
/// screen edges (continued down the flare sides), the inset bottom edge
/// between the flares, and the two flare arcs joining them. The path is
/// inset half the line width from the surface boundary so the centred
/// stroke sits flush inside the painted shape, matching the straight
/// edges the outline used to draw as separate rects. Stroking the whole
/// perimeter (instead of flat rects plus fully bordered flare shapes,
/// whose top edge doubled the strip's bottom line across each flare)
/// keeps one uniform line with no doubled seams or corner overlaps.
///
/// Coordinates are normalized into `(0, 0, width, height + corner)`; the
/// arcs are sub-arcs of the flare circles (centres at the flares'
/// bottom-inner corners) grown by half the line width so they meet the
/// inset bottom and screen edges tangentially / at their intersections.
/// Callers guarantee `corner > 0`, `height > corner`, `width > 2*corner`
/// and `lw < 2*corner`.
pub fn full_bar_outline_geometry(width: f32, height: f32, corner: f32, lw: f32) -> ShapeGeometry {
    let total = height + corner;
    let half = lw * 0.5;
    let radius = corner + half;
    // Distance from an arc centre up to where the grown arc meets the
    // inset screen edge: sqrt(radius^2 - (corner - half)^2).
    let drop = (2.0 * corner * lw).sqrt();
    let norm = |x: f32, y: f32| [x / width, y / total];
    let line = |a: [f32; 2], b: [f32; 2]| {
        Cubic::straight_line(a[0] / width, a[1] / total, b[0] / width, b[1] / total)
    };
    // Travel direction along a flare arc whose angle decreases from the
    // top point (-90deg) toward the screen edge.
    let travel = |theta: f32| [theta.sin(), -theta.cos()];
    let arc = |p0: [f32; 2], theta0: f32, p1: [f32; 2], theta1: f32| {
        let span = (theta0 - theta1).abs();
        let k = 4.0 / 3.0 * (span * 0.25).tan() * radius;
        let v0 = travel(theta0);
        let v1 = travel(theta1);
        Cubic::from_points(
            norm(p0[0], p0[1]),
            norm(p0[0] + v0[0] * k, p0[1] + v0[1] * k),
            norm(p1[0] - v1[0] * k, p1[1] - v1[1] * k),
            norm(p1[0], p1[1]),
        )
    };
    let top_left = [half, half];
    let top_right = [width - half, half];
    let right_meet = [width - half, total - drop];
    let right_arc_top = [width - corner, height - half];
    let left_arc_top = [corner, height - half];
    let left_meet = [half, total - drop];
    let right_centre = [width - corner, total];
    let left_centre = [corner, total];
    let theta_right_meet = (right_meet[1] - right_centre[1]).atan2(right_meet[0] - right_centre[0]);
    let theta_left_meet = (left_meet[1] - left_centre[1]).atan2(left_meet[0] - left_centre[0]);
    let top = -core::f32::consts::FRAC_PI_2;
    ShapeGeometry::new(
        vec![
            line(top_left, top_right),
            line(top_right, right_meet),
            arc(right_meet, theta_right_meet, right_arc_top, top),
            line(right_arc_top, left_arc_top),
            arc(left_arc_top, top, left_meet, theta_left_meet),
            line(left_meet, top_left),
        ],
        [0.5, 0.5],
    )
}

pub fn hover_opacity(layer: f32) -> f32 {
    (layer / STATE_HOVER).clamp(0.0, 1.0)
}

/// Optical vertical position for the percent label beside the filled volume
/// icon: line-box centring leaves cap-height digits about 0.10em high.
pub fn volume_level_text_y(center_y: f32, size: f32) -> f32 {
    text_vcenter(center_y + size * 0.10, size)
}

/// Baseline-aligned top for the clock's small tokens (seconds, AM/PM)
/// beside the larger hour/minute digits. Line-box centring
/// (`text_vcenter`, 1.32em box) places each token's baseline at
/// `top + ~1.26em` (the bundled display faces all sit in the
/// 1.26–1.29 range), so a smaller token centred on the same line
/// floats `(1.26 − 0.66) × (main − small)` above the digits' baseline.
/// Shifting it down by that amount puts every token on one baseline.
pub fn clock_small_token_y(center_y: f32, small_size: f32, main_size: f32) -> f32 {
    text_vcenter(center_y, small_size) + (main_size - small_size) * 0.60
}

pub fn full_hover_grow(look: &LookConfig) -> f32 {
    if look.bar.hover_grow <= 0.0 {
        0.0
    } else {
        look.dp(look.bar.hover_grow)
            .min(look.bar_spacing_px() * 0.5)
            .max(0.0)
    }
}

pub fn paint_full_clock(
    scene: &mut Scene,
    palette: &Palette,
    look: &LookConfig,
    rect: Rect,
    clock: &BarClock,
    weather: Option<&WeatherInfo>,
) {
    let cy = rect.cy();
    let row_gap = look.bar_dp(8.0);
    let main_size = {
        let stacked = look.bar.clock_style == "stacked";
        look.bar_fs(if stacked { 12.0 } else { 13.5 })
    };
    let small_size = look.bar_fs(12.0);
    let time_w = clock_time_row_width(look, clock);
    let date_w = clock_date_width(look, clock);
    let weather_w = clock_weather_width(look, weather);

    let draw_time_tokens =
        |scene: &mut Scene, start_x: f32, center_y: f32, ink: Rgba, muted_ink: Rgba| {
            let mut x = start_x;
            for (token, _size, pad, tracking) in clock_tokens(look) {
                let (size, weight, color) = match token {
                    ClockToken::Hour | ClockToken::Minute => {
                        (main_size, BAR_ROUNDED_TEXT_WEIGHT, ink)
                    }
                    ClockToken::Colon => {
                        let alpha = if !look.bar.clock_show_seconds && clock.second_odd {
                            0.35
                        } else {
                            1.0
                        };
                        (
                            main_size,
                            BAR_ROUNDED_TEXT_WEIGHT,
                            with_alpha(ink, ink[3] * alpha),
                        )
                    }
                    ClockToken::SecondsColon | ClockToken::Seconds | ClockToken::Ampm => {
                        (small_size, 700, muted_ink)
                    }
                };
                let text = clock_token_text(clock, token);
                // Rounded display face (configured family or bundled Fredoka)
                // with tabular figures so the clock columns stay aligned.
                let tabular = matches!(
                    token,
                    ClockToken::Hour | ClockToken::Minute | ClockToken::Seconds
                );
                // Small tokens share the digits' baseline instead of the
                // line-box centre, so AM/PM never floats above the time.
                let token_y = if matches!(
                    token,
                    ClockToken::SecondsColon | ClockToken::Seconds | ClockToken::Ampm
                ) {
                    clock_small_token_y(center_y, size, main_size)
                } else {
                    text_vcenter(center_y, size)
                };
                scene.text_anchored_styled(
                    x + pad,
                    token_y,
                    text,
                    size,
                    weight,
                    color,
                    FontFamily::Display,
                    TextAnchor::Start,
                    tabular,
                    None,
                );
                x += pad + full_text_width(text, size, tracking);
            }
        };

    let draw_date = |scene: &mut Scene,
                     start_x: f32,
                     center_y: f32,
                     size: f32,
                     day_color: Rgba,
                     date_color: Rgba| {
        let mut x = start_x;
        if !clock.day.trim().is_empty() {
            scene.text(
                x,
                text_vcenter(center_y, size),
                &clock.day,
                size,
                700,
                day_color,
                FontFamily::Display,
            );
            x += clock_day_advance(look, clock, size);
        }
        if !clock.date.trim().is_empty() {
            scene.text(
                x,
                text_vcenter(center_y, size),
                &clock.date,
                size,
                700,
                date_color,
                FontFamily::Display,
            );
        }
    };

    let draw_weather = |scene: &mut Scene, start_x: f32| {
        if let (Some(wx), Some(info)) = (weather_w, weather) {
            // Slightly oversized vs the reserved slot so the symbol
            // parts stay crisp at bar size (Lucid draws vector-sharp).
            let icon = look.bar_dp(20.0) * 1.18;
            let gap = look.bar_dp(3.0);
            let size = look.bar_fs(13.5);
            // Lucid WeatherIcon: filled symbol parts, cloud/mist in the
            // subtext ink, the rest (sun, moon, drops...) in the accent.
            // Both tones come from palette roles, never fixed colours.
            let painted = paint_weather_icon(
                scene,
                info,
                start_x + icon * 0.5,
                cy,
                icon,
                palette.primary,
                palette.on_surface_variant,
            );
            if !painted {
                let glyph = js_round(icon * 1.1);
                scene.text_anchored(
                    start_x + icon * 0.5,
                    icon_vcenter(cy, glyph),
                    info.icon_name(info.night()),
                    glyph,
                    400,
                    palette.primary,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                if let Some(last) = scene.texts.last_mut() {
                    last.symbol_filled = true;
                }
            }
            let temp = info.temp_text(look.bar.units != "imperial");
            let temp_x = start_x + icon + gap;
            scene.text(
                temp_x,
                text_vcenter(cy, size),
                temp,
                size,
                700,
                palette.on_surface,
                FontFamily::Sans,
            );
            let _ = wx;
        }
    };

    match look.bar.clock_style.as_str() {
        "stacked" => {
            let show_date =
                look.bar.clock_show_date && (!clock.date.is_empty() || !clock.day.is_empty());
            let time_stack_w = time_w.max(if show_date { date_w } else { 0.0 });
            let row_w = time_stack_w + weather_w.map_or(0.0, |w| row_gap + w);
            let row_x = rect.cx() - row_w * 0.5;
            let time_x = row_x + (time_stack_w - time_w) * 0.5;
            // Lucid stacks the rows in a Column with spacing
            // `-barDp(2)`: the time line box sits `(date_line - gap) / 2`
            // above centre and the date box `(time_line - gap) / 2`
            // below it, so both centres follow the scaled font sizes
            // instead of fixed pixel offsets. Without a date the time
            // row is simply centred.
            let date_size = look.bar_fs(10.0);
            let (time_y, date_y) = if show_date {
                let gap = look.bar_dp(2.0);
                (
                    cy - line_height(date_size) * 0.5 + gap * 0.5,
                    cy + line_height(main_size) * 0.5 - gap * 0.5,
                )
            } else {
                (cy, cy)
            };
            draw_time_tokens(
                scene,
                time_x,
                time_y,
                palette.on_surface,
                with_alpha(palette.on_surface, 0.7),
            );
            if show_date {
                let date_x = row_x + (time_stack_w - date_w) * 0.5;
                draw_date(
                    scene,
                    date_x,
                    date_y,
                    date_size,
                    palette.on_surface_variant,
                    palette.primary,
                );
            }
            if weather.is_some() && weather_w.is_some() {
                draw_weather(scene, row_x + time_stack_w + row_gap);
            }
        }
        "inline" => {
            let mut x = rect.cx() - clock_row_width(look, clock, weather) * 0.5;
            draw_time_tokens(
                scene,
                x,
                cy,
                palette.on_surface,
                with_alpha(palette.on_surface, 0.7),
            );
            x += time_w;
            if look.bar.clock_show_date {
                x += row_gap;
                let dot = look.bar_dp(3.0);
                let dot = dot.max(2.0);
                scene.circle(
                    x + dot * 0.5,
                    cy,
                    dot * 0.5,
                    with_alpha(palette.on_surface_variant, 0.7),
                );
                x += dot + row_gap;
                let date_size = look.bar_fs(12.5);
                draw_date(
                    scene,
                    x,
                    cy,
                    date_size,
                    palette.on_surface_variant,
                    palette.primary,
                );
                x += date_w;
            }
            if weather.is_some() && weather_w.is_some() {
                x += row_gap;
                draw_weather(scene, x);
            }
        }
        _ => {
            // Accent face (shipped default): date, accent time chip, weather.
            let row_w = clock_row_width(look, clock, weather);
            let mut x = rect.cx() - row_w * 0.5;
            if look.bar.clock_show_date {
                let date_size = look.bar_fs(12.5);
                draw_date(
                    scene,
                    x,
                    cy,
                    date_size,
                    palette.on_surface_variant,
                    palette.primary,
                );
                x += date_w + row_gap;
            }
            let chip_w = time_w + look.bar_dp(17.0);
            let chip_h = js_round(look.bar_dp(look.bar.height) * 0.66).max(1.0);
            let chip = Rect {
                x,
                y: cy - chip_h * 0.5,
                w: chip_w,
                h: chip_h,
            };
            scene.round_rect(
                chip.x,
                chip.y,
                chip.w,
                chip.h,
                chip.h * 0.5,
                palette.primary,
            );
            draw_time_tokens(
                scene,
                x + look.bar_dp(17.0) * 0.5,
                cy,
                palette.fg_on_fill,
                with_alpha(palette.fg_on_fill, 0.7),
            );
            x += chip_w;
            if weather.is_some() && weather_w.is_some() {
                x += row_gap;
                draw_weather(scene, x);
            }
        }
    }
}

pub fn paint_full_battery(
    scene: &mut Scene,
    palette: &Palette,
    look: &LookConfig,
    rect: Rect,
    percent: u8,
    charging: bool,
    low: bool,
) {
    let body_w = rect.w - look.bar_dp(3.0).max(0.0);
    let body_h = rect.h;
    if body_w <= 0.0 || body_h <= 0.0 {
        return;
    }
    let radius = 4.5 * look.bar_content_scale;
    let empty = with_alpha(palette.on_surface, 0.28);
    let _ = charging;
    // Accent fill at every level (Lucid reserves the accent for charging
    // and uses text tone otherwise; the accent fill is the house style
    // here). Low battery stays error-red so the state still reads.
    let fill_color = if low { palette.error } else { palette.primary };
    let level = f32::from(percent.min(100)) / 100.0;
    scene.round_rect(rect.x, rect.y, body_w, body_h, radius, empty);
    let fill_w = js_round(body_w * level).max(if level > 0.0 { 1.0 } else { 0.0 });
    if fill_w > 0.0 {
        scene.round_rect(
            rect.x,
            rect.y,
            fill_w.min(body_w),
            body_h,
            radius.min(fill_w * 0.5),
            fill_color,
        );
    }
    let nub_x = rect.x + body_w + 1.0;
    let nub_w = look.bar_dp(2.0);
    let nub_h = look.bar_dp(6.0);
    let nub_color = if level >= 0.99 { fill_color } else { empty };
    scene.round_rect(nub_x, rect.cy() - nub_h * 0.5, nub_w, nub_h, 1.0, nub_color);
    let size = look.bar_fs(10.5);
    let text = percent.to_string();
    let text_color = if level >= 0.5 {
        palette.fg_on_fill
    } else {
        palette.on_surface
    };
    if look.power_show_percentage {
        scene.text_anchored(
            rect.x + body_w * 0.5,
            text_vcenter(rect.cy(), size),
            text,
            size,
            BAR_ROUNDED_TEXT_WEIGHT,
            text_color,
            FontFamily::Display,
            TextAnchor::Center,
        );
    }
}

fn paint_media_play(
    scene: &mut Scene,
    palette: &Palette,
    look: &LookConfig,
    anim: &BarAnim,
    button: Rect,
    status: PlaybackState,
) {
    let base_r = look.bar_dp(12.0).min(button.h * 0.5);
    let press_r = look.bar_dp(8.0).min(button.h * 0.5);
    // Allow curveDefaultSpatial overshoot while clamping inside valid pill bounds.
    let radius = (base_r + (press_r - base_r) * anim.media_play_press)
        .clamp(look.bar_dp(4.0).min(button.h * 0.5), button.h * 0.5);
    scene.round_rect(
        button.x,
        button.y,
        button.w,
        button.h,
        radius,
        palette.primary,
    );
    let icon_layer = anim.media_play_layer.clamp(0.0, STATE_PRESSED * 1.5);
    if icon_layer > 0.0005 {
        scene.round_rect(
            button.x,
            button.y,
            button.w,
            button.h,
            radius,
            with_alpha(palette.fg_on_fill, icon_layer),
        );
    }
    let icon = match status {
        PlaybackState::Playing => "pause",
        PlaybackState::Paused => "play_arrow",
    };
    let icon_size = look.bar_dp(16.0);
    scene.text_anchored(
        button.cx(),
        icon_vcenter(button.cy(), icon_size),
        icon,
        icon_size,
        400,
        palette.fg_on_fill,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }
}

/// Whether the pointer is over a module, for hover growth and washes.
pub fn module_hovered(key: FullModuleKey, model: &BarModel) -> bool {
    super::bar_layout::hovered_module(model.hover) == Some(key)
}

/// State-layer wash alpha for a module from its spring (or, for the modules
/// without springs, the same hover/press values the full bar uses).
pub fn module_wash_alpha(key: FullModuleKey, model: &BarModel, anim: &BarAnim) -> f32 {
    let alpha = match key {
        FullModuleKey::Start => anim.launcher.layer,
        FullModuleKey::Workspaces => STATE_HOVER * anim.row_hover.clamp(0.0, 1.0),
        FullModuleKey::Media => anim.media.layer,
        FullModuleKey::Tray => anim.tray.layer,
        FullModuleKey::Clock => anim.configure.layer,
        FullModuleKey::Notifications => anim.notifications.layer,
        FullModuleKey::System => anim.system.layer,
        FullModuleKey::Window => 0.0,
        FullModuleKey::Apps => {
            if model.pressed == Some(BarHit::Apps) {
                0.1
            } else if model.hover == Some(BarHit::Apps) {
                0.08
            } else {
                0.0
            }
        }
        FullModuleKey::Privacy => {
            if model.pressed == Some(BarHit::Privacy) {
                0.1
            } else if model.hover == Some(BarHit::Privacy) {
                0.08
            } else {
                0.0
            }
        }
        FullModuleKey::Power => {
            if model.pressed == Some(BarHit::Power) {
                0.1
            } else if model.hover == Some(BarHit::Power) {
                0.08
            } else {
                0.0
            }
        }
    };
    alpha.clamp(0.0, STATE_PRESSED * 1.5)
}

/// Per-corner radii `[top-left, top-right, bottom-right, bottom-left]` for a
/// pill: `barPillRadius` squared off at the top on a notch, at any joined
/// side, and at the bottom corner where a notch module meets the screen.
pub fn module_radii(placement: &ModulePlacement, look: &LookConfig) -> [f32; 4] {
    let base = look.bar_pill_radius().max(0.0);
    let notch = look.bar.style == "notch";
    [
        if notch || placement.join_left {
            0.0
        } else {
            base
        },
        if notch || placement.join_right {
            0.0
        } else {
            base
        },
        if placement.join_right || placement.meet_right {
            0.0
        } else {
            base
        },
        if placement.join_left || placement.meet_left {
            0.0
        } else {
            base
        },
    ]
}

pub fn bar_outline_color(palette: &Palette, look: &LookConfig) -> Rgba {
    let base = super::dock_outline_color(palette, look);
    [base[0], base[1], base[2], look.bar.outline_opacity]
}

/// Island/notch backdrops, painted under the module contents: notch side
/// flares and edge bridges/fillets first, then each module's pill — grown
/// sideways on an unjoined island hover, washed in place when joined or on
/// a notch, outlined per the bar outline prefs — and the seam divider a
/// joined module's right-hand partner draws at its left edge.
pub fn paint_pill_backdrops(
    scene: &mut Scene,
    palette: &Palette,
    model: &BarModel,
    anim: &BarAnim,
    look: &LookConfig,
    layout: &FullBarLayout,
) {
    let notch = look.bar.style == "notch";
    let flare_tinted = |scene: &mut Scene, spec: &BarFlareSpec| {
        if spec.size <= 0.0 || spec.depth <= 0.0 {
            return;
        }
        let outline = flare_outline(spec.mirrored);
        scene.shape_outline(
            spec.x,
            spec.y,
            spec.size,
            spec.depth,
            Arc::clone(&outline),
            palette.container,
        );
        if spec.owner != FullModuleKey::Workspaces && module_hovered(spec.owner, model) {
            scene.shape_outline(
                spec.x,
                spec.y,
                spec.size,
                spec.depth,
                outline,
                with_alpha(palette.on_surface, STATE_HOVER),
            );
        }
    };
    for bridge in &layout.edge_bridges {
        scene.rect(
            bridge.rect.x,
            bridge.rect.y,
            bridge.rect.w,
            bridge.rect.h,
            palette.container,
        );
        if bridge.owner != FullModuleKey::Workspaces && module_hovered(bridge.owner, model) {
            scene.rect(
                bridge.rect.x,
                bridge.rect.y,
                bridge.rect.w,
                bridge.rect.h,
                with_alpha(palette.on_surface, STATE_HOVER),
            );
        }
    }
    for spec in layout.edge_fillets.iter().chain(layout.notch_flares.iter()) {
        flare_tinted(scene, spec);
    }

    let max_growth = bar_hover_grow_px(look);
    let outline_color = bar_outline_color(palette, look);
    for placement in &layout.placements {
        let hovered = module_hovered(placement.key, model);
        let joined = placement.join_left || placement.join_right;
        let grow_px = max_growth * anim.module_growth[placement.key as usize];
        let surface = if !joined && grow_px > 0.0 {
            Rect {
                x: (placement.rect.x - grow_px).max(0.0),
                y: placement.rect.y,
                w: placement.rect.w + grow_px * 2.0,
                h: placement.rect.h,
            }
        } else {
            placement.rect
        };
        let radii = module_radii(placement, look);
        let (mut lf_w, mut lf_d, mut rf_w, mut rf_d) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
        if notch {
            for spec in &layout.notch_flares {
                if spec.owner == placement.key {
                    if spec.x < placement.rect.x {
                        lf_w = spec.size;
                        lf_d = spec.depth;
                    } else {
                        rf_w = spec.size;
                        rf_d = spec.depth;
                    }
                }
            }
        }
        let has_flare = lf_w > 0.5 || rf_w > 0.5;
        if has_flare {
            scene.round_rect_radii(
                surface.x,
                surface.y,
                surface.w,
                surface.h,
                radii,
                palette.container,
            );
            if look.bar.outline_width > 0.0 && look.bar.outline_opacity > 0.0 {
                let geom = bar_module_notch_outline_geometry(
                    surface.w,
                    surface.h,
                    radii,
                    lf_w,
                    lf_d,
                    rf_w,
                    rf_d,
                    look.bar.outline_width,
                );
                scene.shape_outline_bordered(
                    surface.x - lf_w,
                    surface.y,
                    surface.w + lf_w + rf_w,
                    surface.h,
                    Arc::new(geom),
                    [0.0; 4],
                    look.bar.outline_width,
                    outline_color,
                );
            }
        } else if look.bar.outline_width > 0.0 && look.bar.outline_opacity > 0.0 {
            scene.outlined_round_rect_radii(
                surface.x,
                surface.y,
                surface.w,
                surface.h,
                radii,
                look.bar.outline_width,
                palette.container,
                outline_color,
            );
        } else {
            scene.round_rect_radii(
                surface.x,
                surface.y,
                surface.w,
                surface.h,
                radii,
                palette.container,
            );
        }
        if (joined || notch)
            && hovered
            && !(placement.key == FullModuleKey::Tray && look.bar.tray_style == "icons")
        {
            let alpha = module_wash_alpha(placement.key, model, anim);
            if alpha > 0.0005 {
                scene.round_rect_radii(
                    surface.x,
                    surface.y,
                    surface.w,
                    surface.h,
                    radii,
                    with_alpha(palette.on_surface, alpha),
                );
            }
        }
        if placement.join_left && look.bar.join_dividers {
            let w = look.dp(1.0).max(1.0);
            let h = js_round(placement.rect.h * 0.42);
            scene.round_rect(
                placement.rect.x,
                placement.rect.cy() - h * 0.5,
                w,
                h,
                w * 0.5,
                with_alpha(palette.on_surface, 0.14),
            );
        }
    }
}

pub fn paint_full_bar(
    scene: &mut Scene,
    palette: &Palette,
    model: &BarModel,
    anim: &BarAnim,
    look: &LookConfig,
) {
    let full = look.bar_full();
    let grow = anim.row_hover.clamp(0.0, 1.0);
    let layout = full_bar_layout_animated(model, look, anim);
    let height = layout.height;
    let width = layout.width;
    let inset = look.dp(4.0);
    let hover_grow = full_hover_grow(look);

    if full {
        // Full-width strip and the two hanging bottom corner flares.
        scene.rect(0.0, 0.0, width, height, palette.container);
        let corner = look.full_corner_px();
        if corner > 0.0 {
            scene.shape_outline(
                0.0,
                height,
                corner,
                corner,
                flare_outline(true),
                palette.container,
            );
            scene.shape_outline(
                width - corner,
                height,
                corner,
                corner,
                flare_outline(false),
                palette.container,
            );
        }
    } else {
        paint_pill_backdrops(scene, palette, model, anim, look, &layout);
    }

    let hover_island = |scene: &mut Scene, key: FullModuleKey, rect: Rect, opacity: f32| {
        if !full || opacity <= 0.001 {
            return;
        }
        let h = (height - inset * 2.0).max(0.0);
        if h <= 0.0 {
            return;
        }
        let color = palette.with_blur(palette.container_high);
        let hover_grow = hover_grow * anim.module_growth[key as usize];
        scene.round_rect(
            rect.x - hover_grow,
            rect.y + inset,
            rect.w + hover_grow * 2.0,
            h,
            h * 0.5,
            with_alpha(color, color[3] * opacity),
        );
    };

    // Launcher / start button.
    if let Some(rect) = layout.start {
        hover_island(
            scene,
            FullModuleKey::Start,
            rect,
            hover_opacity(anim.launcher.layer),
        );
        let glyph = (height - look.dp(8.0))
            .min(
                look.bar_dp(16.0)
                    .max(look.bar_dp(22.0).min(height - look.dp(14.0))),
            )
            .max(1.0);
        let press = anim.launcher.press.clamp(0.0, 1.2);
        let glyph = glyph * (1.0 - 0.1 * press).clamp(0.88, 1.02);
        let glyph_w = glyph * Scene::compact_mark_aspect();
        // Lucid's start mark draws in the accent on the full bar; an explicit
        // Bwliss logo colour choice still wins when set.
        scene.compact_mark(
            rect.x + (rect.w - glyph_w) * 0.5,
            rect.cy(),
            glyph,
            model.mark_tint.unwrap_or(palette.primary_rgb),
            1.0,
        );
    }

    // Workspaces.
    if let Some(ws_rect) = layout.workspaces {
        if full && grow > 0.001 {
            let h = (height - inset * 2.0).max(0.0);
            let color = palette.with_blur(palette.container_high);
            scene.round_rect(
                ws_rect.x,
                ws_rect.y + inset,
                ws_rect.w,
                h,
                h * 0.5,
                with_alpha(color, color[3] * grow),
            );
        }
        let anim_for = |id: u32| -> Option<&WorkspaceAnim> {
            anim.workspaces.iter().find(|workspace| workspace.id == id)
        };
        // Runs of consecutive occupied workspaces share one capsule surface.
        // Occupancy fades via each slot's OutCubic `run` tween, so a slot
        // leaving still fades out before disappearing from its run.
        let mut index = 0;
        while index < layout.slots.len() {
            let slot = &layout.slots[index];
            let run_opacity = anim_for(slot.id)
                .map(|a| a.run)
                .unwrap_or(if slot.occupied { 1.0 } else { 0.0 });
            if run_opacity <= 0.001 {
                index += 1;
                continue;
            }
            let mut end = index;
            let mut min_opacity = run_opacity;
            while end + 1 < layout.slots.len() {
                let next = &layout.slots[end + 1];
                let next_opacity = anim_for(next.id)
                    .map(|a| a.run)
                    .unwrap_or(if next.occupied { 1.0 } else { 0.0 });
                if next_opacity <= 0.001 {
                    break;
                }
                min_opacity = min_opacity.min(next_opacity);
                end += 1;
            }
            let first = &layout.slots[index];
            let last = &layout.slots[end];
            let run_rect = Rect {
                x: first.slot.x,
                y: first.slot.y,
                w: (last.slot.right() - first.slot.x).max(first.slot.w),
                h: first.slot.h,
            };
            let radius = look.pill(first.slot.h).max(0.0);
            let color = palette.with_blur(palette.container_highest);
            scene.round_rect(
                run_rect.x,
                run_rect.y,
                run_rect.w,
                run_rect.h,
                radius,
                with_alpha(color, color[3] * min_opacity),
            );
            index = end + 1;
        }

        // Accent active pill (focused workspace or hovered lit slot).
        let pill_rel = anim.pill.or_else(|| {
            let lit = anim.lit_slot?;
            let slot = layout.slots.get(lit)?;
            Some(Rect {
                x: slot.slot.x - layout.dot_origin.0,
                y: slot.slot.y - layout.dot_origin.1,
                w: slot.slot.w,
                h: slot.slot.h,
            })
        });
        if let Some(pill_rel) = pill_rel {
            let pill = Rect {
                x: layout.dot_origin.0 + pill_rel.x,
                y: layout.dot_origin.1 + pill_rel.y,
                w: pill_rel.w.max(0.0),
                h: pill_rel.h.max(0.0),
            };
            if pill.w > 0.0 && pill.h > 0.0 {
                let radius = look.pill(pill.h).max(0.0).min(pill.w * 0.5);
                scene.round_rect(pill.x, pill.y, pill.w, pill.h, radius, palette.primary);
            }
        }

        let numbered = look.bar.workspaces_style == "numbers";
        let reveal = if numbered { 1.0 } else { grow };
        for slot in &layout.slots {
            let workspace_anim = anim_for(slot.id);
            let focused = slot.focused;
            let occupied = slot.occupied;
            let lit_here =
                anim.lit_slot == Some(slot.index) || (anim.lit_slot.is_none() && focused);
            let mark_opacity = (1.0 - reveal).clamp(0.0, 1.0);
            if mark_opacity > 0.001 && slot.mark_size > 0.0 {
                let (from, to, progress, morphing, radial_from) = if let Some(wa) = workspace_anim {
                    (
                        wa.shape_from,
                        wa.shape_to,
                        wa.shape_progress,
                        wa.shape_morphing,
                        wa.shape_radial_from,
                    )
                } else {
                    let target = if focused {
                        full_focus_shape_pool()[0]
                    } else if occupied {
                        MaterialShape::Square
                    } else {
                        MaterialShape::Circle
                    };
                    (target, target, 1.0, false, None)
                };
                let scale = (1.0 - 0.5 * reveal).clamp(0.0, 1.0);
                let mark_size = workspace_anim
                    .map(|wa| wa.mark_scale * layout.metrics.cell_size)
                    .unwrap_or(slot.mark_size);
                let size = (mark_size * scale).max(0.0);
                if size > 0.0 {
                    let x = slot.form.cx() - size * 0.5;
                    let y = slot.form.cy() - size * 0.5;
                    let ink_t = workspace_anim
                        .map(|wa| wa.ink)
                        .unwrap_or(if focused || occupied { 1.0 } else { 0.0 })
                        .clamp(0.0, 1.0);
                    let quiet = with_alpha(palette.on_surface_variant, 0.5);
                    let base = if ink_t >= 0.999 {
                        palette.on_surface
                    } else if ink_t <= 0.001 {
                        quiet
                    } else {
                        mix_rgb(quiet, palette.on_surface, ink_t)
                    };
                    let ink = if focused && lit_here {
                        palette.fg_on_fill
                    } else {
                        base
                    };
                    let ink = with_alpha(ink, ink[3] * mark_opacity);
                    if morphing {
                        if let Some(radial_from) = radial_from {
                            let mixed = mix_radial(&radial_from, &to.radii(), progress);
                            let outline = shapes::radial_outline(&mixed, 0.0);
                            scene.shape_outline(x, y, size, size, Arc::new(outline), ink);
                        } else {
                            scene.shape_morph(x, y, size, size, from, to, progress, ink);
                        }
                    } else {
                        scene.shape_outline(x, y, size, size, cached_material_outline(to), ink);
                    }
                }
            }
            if reveal > 0.001 {
                let base_size = if numbered && grow <= 0.001 {
                    look.bar_fs(12.0)
                } else {
                    look.bar_fs(13.0)
                };
                // QML scales numbers 0.6 -> 1 alongside the 0 -> 1 opacity;
                // push variable wght/ROND to max so small digits read bold and round.
                let size = base_size * (0.6 + 0.4 * reveal);
                let color = if focused && anim.lit_slot != Some(slot.index) {
                    palette.primary
                } else if focused || occupied {
                    palette.on_surface
                } else {
                    with_alpha(palette.on_surface_variant, 0.55)
                };
                let color = with_alpha(color, color[3] * reveal);
                scene.text_anchored(
                    slot.slot.cx(),
                    text_vcenter(slot.slot.cy(), size),
                    slot.id.to_string(),
                    size,
                    900,
                    color,
                    FontFamily::Display,
                    TextAnchor::Center,
                );
                scene.text_rond(100.0);
            }
        }
    }

    // Media.
    if let (Some(rect), Some(media)) = (layout.media, model.media.as_ref()) {
        hover_island(
            scene,
            FullModuleKey::Media,
            rect,
            hover_opacity(anim.media.layer),
        );
        let mut spec = full_media_spec(look, media);
        if anim.media_width_delta != 0.0 {
            let title_w = (spec.title_w + anim.media_width_delta).max(0.0);
            spec.row_w += title_w - spec.title_w;
            spec.title_w = title_w;
        }
        if spec.progress_pill && model.media_progress > 0.0 {
            let inset = look.bar_dp(4.0);
            let height = (rect.h - inset * 2.0).max(0.0);
            let available = (rect.w - inset * 2.0).max(0.0);
            let width = (available * model.media_progress.clamp(0.0, 1.0))
                .max(height)
                .min(available);
            scene.round_rect(
                rect.x + inset,
                rect.y + inset,
                width,
                height,
                height * 0.5,
                with_alpha(palette.primary, 0.28),
            );
        }
        let row_x = rect.cx() - spec.row_w * 0.5;
        let cy = rect.cy();
        let mut x = row_x;
        let icon_rect = Rect {
            x,
            y: cy - spec.icon_size * 0.5,
            w: spec.icon_size,
            h: spec.icon_size,
        };
        if spec.cover {
            if let Some(art) = model.media_art.as_ref() {
                scene.image_rounded(
                    icon_rect.x,
                    icon_rect.y,
                    icon_rect.w,
                    icon_rect.h,
                    spec.icon_radius,
                    Arc::clone(art),
                    1.0,
                );
                // Square thumb: crop to fill instead of stretching
                // non-square artwork.
                scene.cover_crop_last_image();
            } else {
                // Album art fallback: tinted tile with a music note.
                let tint = with_alpha(mix_rgb(palette.primary, palette.secondary, 0.35), 0.26);
                scene.round_rect(
                    icon_rect.x,
                    icon_rect.y,
                    icon_rect.w,
                    icon_rect.h,
                    spec.icon_radius,
                    tint,
                );
                let note = look.bar_dp(16.0);
                scene.text_anchored(
                    icon_rect.cx(),
                    icon_vcenter(cy, note),
                    "music_note",
                    note,
                    400,
                    palette.primary,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        } else {
            let thickness = look.bar_dp(2.5);
            let progress = model.media_progress.clamp(0.0, 1.0);
            let start = -std::f32::consts::FRAC_PI_2;
            let sweep = progress * std::f32::consts::TAU;
            if !spec.progress_pill {
                let gap = if progress > 0.0 { 0.36 } else { 0.0 };
                scene.ring_arc(
                    icon_rect.x,
                    icon_rect.y,
                    icon_rect.w,
                    icon_rect.h,
                    thickness,
                    start + sweep + gap,
                    (std::f32::consts::TAU - sweep - gap * 2.0).max(0.0),
                    with_alpha(palette.on_surface_variant, 0.22),
                );
                scene.ring_arc(
                    icon_rect.x,
                    icon_rect.y,
                    icon_rect.w,
                    icon_rect.h,
                    thickness,
                    start,
                    sweep,
                    palette.primary,
                );
            }
            if let Some(art) = model
                .media_art
                .as_ref()
                .filter(|_| spec.disc || spec.progress_pill)
            {
                let size = look.bar_dp(18.0).min(icon_rect.w);
                scene.image_rounded(
                    icon_rect.cx() - size * 0.5,
                    cy - size * 0.5,
                    size,
                    size,
                    size * 0.5,
                    Arc::clone(art),
                    1.0,
                );
                scene.cover_crop_last_image();
                scene.rotate_last_image(model.media_rotation);
            } else {
                let size = look.bar_dp(16.0);
                scene.text_anchored(
                    icon_rect.cx(),
                    icon_vcenter(cy, size),
                    "music_note",
                    size,
                    400,
                    palette.primary,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
        x += spec.icon_size;
        if spec.show_title {
            x += spec.spacing;
            let segment = anim.media_marquee_segment;
            if segment > 0.0 {
                // Lucid marquee: the (overflowing) title scrolls in a
                // loop of `title + separator`, clipped to the title
                // slot with soft edges. BarMotion only activates this
                // while playing.
                let offset = anim.media_marquee_offset.rem_euclid(segment);
                let loop_text = format!("{}     \u{2022}     ", spec.title);
                glint::marquee::paint_marquee_at_offset(
                    scene,
                    Rect {
                        x,
                        y: cy - spec.title_size * 0.75,
                        w: spec.title_w,
                        h: spec.title_size * 1.5,
                    },
                    &loop_text,
                    offset,
                    segment,
                    &glint::marquee::MarqueeStyle {
                        font_size: spec.title_size,
                        weight: BAR_MEDIA_TITLE_WEIGHT,
                        color: palette.on_surface,
                        family: FontFamily::Display,
                        anchor: TextAnchor::Start,
                        gap: look.bar_dp(2.0),
                        hold: 0.0,
                        speed: 0.0,
                        fade_edge: look.bar_dp(2.0),
                        reduced_motion: false,
                    },
                );
            } else {
                scene.text(
                    x,
                    text_vcenter(cy, spec.title_size),
                    &spec.title,
                    spec.title_size,
                    BAR_MEDIA_TITLE_WEIGHT,
                    palette.on_surface,
                    FontFamily::Display,
                );
                if let Some(text) = scene.texts.last_mut() {
                    let fade_width = look.bar_dp(16.0).min(spec.title_w);
                    if fade_width > 0.0 {
                        text.fade_right = Some((spec.title_w - fade_width, spec.title_w));
                    }
                }
            }
            x += spec.title_w;
        }
        if spec.controls {
            x += spec.spacing;
            let prev_rect = Rect {
                x,
                y: cy - spec.button_h * 0.5,
                w: spec.skip_w,
                h: spec.button_h,
            };
            let play = Rect {
                x: prev_rect.right() + spec.skip_gap,
                y: cy - spec.button_h * 0.5,
                w: spec.button_w,
                h: spec.button_h,
            };
            let next_rect = Rect {
                x: play.right() + spec.skip_gap,
                y: cy - spec.button_h * 0.5,
                w: spec.skip_w,
                h: spec.button_h,
            };
            paint_media_play(scene, palette, look, anim, play, media.status);
            for (btn, glyph, enabled, press, layer) in [
                (
                    prev_rect,
                    "skip_previous",
                    model.media_can_previous,
                    anim.media_prev_press,
                    anim.media_prev_layer,
                ),
                (
                    next_rect,
                    "skip_next",
                    model.media_can_next,
                    anim.media_next_press,
                    anim.media_next_layer,
                ),
            ] {
                let base_r = btn.h * 0.5;
                let press_r = look.bar_dp(6.0).min(base_r);
                let radius = (base_r + (press_r - base_r) * press)
                    .clamp(look.bar_dp(4.0).min(base_r), base_r);
                let scale = 1.0 - 0.1 * press.clamp(0.0, 1.2);
                let draw_w = btn.w * scale;
                let draw_h = btn.h * scale;
                let layer_a = if enabled {
                    layer.clamp(0.0, STATE_PRESSED * 1.6)
                } else {
                    0.0
                };
                if layer_a > 0.001 {
                    scene.round_rect(
                        btn.cx() - draw_w * 0.5,
                        btn.cy() - draw_h * 0.5,
                        draw_w,
                        draw_h,
                        radius,
                        with_alpha(palette.on_surface, layer_a),
                    );
                }
                let size = look.bar_dp(16.0) * scale;
                scene.text_anchored(
                    btn.cx(),
                    icon_vcenter(cy, size),
                    glyph,
                    size,
                    400,
                    with_alpha(palette.on_surface, if enabled { 1.0 } else { 0.38 }),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(1.0);
            }
        } else if spec.show_play {
            x += spec.spacing;
            let button = Rect {
                x,
                y: cy - spec.button_h * 0.5,
                w: spec.button_w,
                h: spec.button_h,
            };
            paint_media_play(scene, palette, look, anim, button, media.status);
        }
    }

    // System tray (collapsed pile with rounded-rect alpha cutouts, or individual icon slots).
    if let (Some(rect), Some(metrics)) = (
        layout.tray,
        layout
            .tray
            .as_ref()
            .map(|_| full_tray_metrics(look, model.tray.len())),
    ) {
        if !model.tray.is_empty() {
            let pile_x = rect.x + metrics.horizontal_padding;
            let cy = rect.cy();
            let icon_y = cy - metrics.glyph * 0.5;
            if metrics.icons_mode {
                let slot_hl_w = (metrics.slot - look.dp(4.0)).max(1.0);
                let slot_hl_h = (rect.h - look.dp(8.0)).max(1.0);
                let slot_hl_r = look.rad(16.0).min(slot_hl_h * 0.5);
                for (index, item) in model.tray.iter().enumerate() {
                    let slot_x = pile_x + index as f32 * metrics.slot;
                    let slot_cx = slot_x + metrics.slot * 0.5;
                    let slot_hit = BarHit::Tray(index);
                    let hot = model.hover == Some(slot_hit);
                    let down = model.pressed == Some(slot_hit);
                    let hl_alpha =
                        glint::widgets::slot_state_layer_opacity(hot, down, item.menu_open);
                    if hl_alpha > 0.0 {
                        glint::widgets::state_layer(
                            scene,
                            Rect::new(
                                slot_cx - slot_hl_w * 0.5,
                                cy - slot_hl_h * 0.5,
                                slot_hl_w,
                                slot_hl_h,
                            ),
                            [slot_hl_r; 4],
                            palette.on_surface,
                            hl_alpha,
                        );
                    }
                    let scale = if down { 0.9 } else { 1.0 };
                    let draw_g = metrics.glyph * scale;
                    let x = slot_cx - draw_g * 0.5;
                    let y = cy - draw_g * 0.5;
                    if let Some(asset) = item.asset.as_ref() {
                        scene.image(x, y, draw_g, draw_g, Arc::clone(asset), 1.0);
                    } else {
                        let disc = draw_g * 0.56;
                        scene.circle(slot_cx, cy, disc, with_alpha(palette.on_surface, 0.12));
                        let letter = item
                            .title
                            .trim()
                            .chars()
                            .next()
                            .map(|ch| ch.to_uppercase().collect::<String>())
                            .filter(|text| !text.is_empty())
                            .unwrap_or_else(|| "?".to_owned());
                        let letter_size = look.bar_fs(10.0).max(8.0);
                        scene.text_anchored(
                            slot_cx,
                            text_vcenter(cy, letter_size),
                            letter,
                            letter_size,
                            600,
                            palette.on_surface_variant,
                            FontFamily::Sans,
                            TextAnchor::Center,
                        );
                    }
                    if item.attention {
                        let mark_w = look.bar_dp(4.0);
                        let mark_h = look.bar_dp(3.0);
                        scene.round_rect(
                            slot_cx - mark_w * 0.5,
                            rect.bottom() - look.dp(3.0) - mark_h,
                            mark_w,
                            mark_h,
                            mark_h * 0.5,
                            palette.error,
                        );
                    }
                }
            } else {
                let cut_gap = look.bar_dp(2.0);
                let cut_size = metrics.glyph + 2.0 * cut_gap;
                let cut_radius = cut_size * 0.32;
                // Per-icon hover highlight on the hovered pile icon (Lucid
                // TraySlot state layer); the whole-pile island wash only
                // shows when the pointer is on the overflow/padding area.
                let hot_index = match model.hover {
                    Some(BarHit::Tray(index)) if index < metrics.shown => Some(index),
                    _ => None,
                };
                if hot_index.is_none() {
                    hover_island(
                        scene,
                        FullModuleKey::Tray,
                        rect,
                        hover_opacity(anim.tray.layer),
                    );
                } else if let Some(index) = hot_index {
                    let down = model.pressed == Some(BarHit::Tray(index));
                    let hl_alpha = glint::widgets::slot_state_layer_opacity(true, down, false);
                    if hl_alpha > 0.0 {
                        let hx = pile_x + index as f32 * metrics.step - cut_gap;
                        glint::widgets::state_layer(
                            scene,
                            Rect::new(hx, cy - cut_size * 0.5, cut_size, cut_size),
                            [cut_radius; 4],
                            palette.on_surface,
                            hl_alpha,
                        );
                    }
                }
                // Draw back-to-front so the front icon overlaps the next, cutting
                // an inverted rounded-rect hole out of behind icons (TrayPileIcon.qml).
                for index in (0..metrics.shown.min(model.tray.len())).rev() {
                    let item = &model.tray[index];
                    let x = pile_x + index as f32 * metrics.step;
                    if let Some(asset) = item.asset.as_ref() {
                        scene.image(
                            x,
                            icon_y,
                            metrics.glyph,
                            metrics.glyph,
                            Arc::clone(asset),
                            1.0,
                        );
                        if index > 0 {
                            scene.cutout_last_image(
                                -metrics.step,
                                0.0,
                                cut_size,
                                cut_size,
                                cut_radius,
                            );
                        }
                    } else {
                        let disc = metrics.glyph * 0.56;
                        scene.circle(
                            x + metrics.glyph * 0.5,
                            cy,
                            disc,
                            with_alpha(palette.on_surface, 0.12),
                        );
                        let letter = item
                            .title
                            .trim()
                            .chars()
                            .next()
                            .map(|ch| ch.to_uppercase().collect::<String>())
                            .filter(|text| !text.is_empty())
                            .unwrap_or_else(|| "?".to_owned());
                        let letter_size = look.bar_fs(10.0).max(8.0);
                        scene.text_anchored(
                            x + metrics.glyph * 0.5,
                            text_vcenter(cy, letter_size),
                            letter,
                            letter_size,
                            600,
                            palette.on_surface_variant,
                            FontFamily::Sans,
                            TextAnchor::Center,
                        );
                    }
                }
                if metrics.overflow > 0 {
                    let more = format!("+{}", metrics.overflow);
                    let more_size = look.bar_fs(12.0);
                    scene.text(
                        pile_x + metrics.pile_w + look.bar_dp(5.0),
                        text_vcenter(cy, more_size),
                        more,
                        more_size,
                        600,
                        palette.on_surface_variant,
                        FontFamily::Sans,
                    );
                }
                if model.tray.iter().any(|item| item.attention) {
                    let mark_w = look.bar_dp(4.0);
                    let mark_h = look.bar_dp(3.0);
                    scene.round_rect(
                        pile_x + (metrics.glyph - mark_w) * 0.5,
                        rect.bottom() - look.dp(3.0) - mark_h,
                        mark_w,
                        mark_h,
                        mark_h * 0.5,
                        palette.error,
                    );
                }
            }
        }
    }

    // Clock.
    if let Some(rect) = layout.clock {
        hover_island(
            scene,
            FullModuleKey::Clock,
            rect,
            hover_opacity(anim.configure.layer),
        );
        if let Some(clock) = model.clock.as_ref() {
            paint_full_clock(scene, palette, look, rect, clock, model.weather.as_ref());
        } else {
            let time_size = look.bar_fs(13.0);
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), time_size),
                &model.time,
                time_size,
                BAR_ROUNDED_TEXT_WEIGHT,
                palette.on_surface,
                FontFamily::Display,
                TextAnchor::Center,
            );
        }
    }

    // Notifications bell (+ unread badge / silenced face).
    if let Some(rect) = layout.notifications {
        hover_island(
            scene,
            FullModuleKey::Notifications,
            rect,
            hover_opacity(anim.notifications.layer),
        );
        let icon = look.bar_dp(17.0) * (1.0 - 0.08 * anim.notifications.press);
        let (glyph, ink) = if model.notif_dnd {
            ("notifications_off", palette.primary)
        } else {
            ("notifications", palette.on_surface)
        };
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), icon),
            glyph,
            icon,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let paint_badge =
            |scene: &mut Scene, count: u32, critical: bool, alpha: f32, scale: f32| {
                if count == 0 || alpha <= 0.0 {
                    return;
                }
                let mut badge = Scene::new([0.0; 4]);
                let fill = if critical {
                    palette.error
                } else {
                    palette.primary
                };
                if look.bar.notifications_style == "dot" {
                    let dot = look.bar_dp(8.0).max(6.0);
                    let badge_rect = Rect::new(
                        rect.cx() + look.bar_dp(5.0) - dot * 0.5,
                        rect.cy() - look.bar_dp(5.0) - dot * 0.5,
                        dot,
                        dot,
                    );
                    glint::feedback::paint_badge(
                        &mut badge,
                        badge_rect,
                        &glint::feedback::BadgeSpec {
                            kind: glint::feedback::BadgeKind::Dot,
                            label: "",
                            fill,
                            ink: fill,
                            font_size: dot * 0.7,
                            size: dot,
                            pad_x: 0.0,
                        },
                    );
                } else {
                    let label = if count > 9 {
                        "9+".to_owned()
                    } else {
                        count.to_string()
                    };
                    let text_size = look.bar_fs(9.0).max(8.0);
                    let badge_h = look.bar_dp(13.0).max(11.0);
                    let fg = if critical {
                        palette.fg_on_fill
                    } else {
                        palette.on_primary
                    };
                    let anchor = (rect.cx() + look.bar_dp(4.0), rect.y + look.bar_dp(3.0));
                    let badge_rect = glint::feedback::badge_rect(
                        anchor,
                        &label,
                        badge_h,
                        text_size,
                        look.bar_dp(3.0),
                        glint::feedback::BadgeKind::Count,
                    );
                    glint::feedback::paint_badge(
                        &mut badge,
                        badge_rect,
                        &glint::feedback::BadgeSpec {
                            kind: glint::feedback::BadgeKind::Count,
                            label: &label,
                            fill,
                            ink: fg,
                            font_size: text_size,
                            size: badge_h,
                            pad_x: look.bar_dp(3.0),
                        },
                    );
                }
                scene.append_scaled_transformed(
                    &badge,
                    (rect.cx() + look.bar_dp(5.0), rect.y + look.bar_dp(6.0)),
                    scale,
                    (0.0, 0.0),
                    alpha,
                );
            };
        let count = if model.notif_dnd {
            0
        } else {
            model.notif_unread
        };
        if let Some((previous, critical, phase)) = anim.notification_badge {
            paint_badge(scene, previous, critical, 1.0 - phase, 1.0 - 0.18 * phase);
            paint_badge(
                scene,
                count,
                model.notif_critical,
                phase,
                0.82 + 0.18 * phase,
            );
        } else {
            paint_badge(scene, count, model.notif_critical, 1.0, 1.0);
        }
    }

    // System items.
    if let Some(rect) = layout.system {
        hover_island(
            scene,
            FullModuleKey::System,
            rect,
            hover_opacity(anim.system.layer),
        );
        let kb_hovered = model.hover == Some(BarHit::KeyboardLayout)
            || model.pressed == Some(BarHit::KeyboardLayout);
        for part in &layout.system_parts {
            let cy = part.rect.cy();
            match &part.kind {
                SystemPartKind::KeyboardLayout => {
                    let label = model.keyboard_layout.as_deref().unwrap_or("");
                    let size = look.bar_fs(12.0);
                    if kb_hovered {
                        scene.round_rect(
                            part.group.x,
                            part.group.y,
                            part.group.w,
                            part.group.h,
                            part.group.h * 0.5,
                            with_alpha(palette.on_surface, 0.1),
                        );
                    }
                    scene.text_anchored(
                        part.group.cx(),
                        text_vcenter(cy, size),
                        label,
                        size,
                        620,
                        palette.on_surface,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
                SystemPartKind::Wifi { connected, signal } => {
                    let (name, color) = match connected {
                        Some(true) => {
                            let name = match signal.unwrap_or(100) {
                                75..=100 => "signal_wifi_4_bar",
                                50..=74 => "network_wifi_3_bar",
                                25..=49 => "network_wifi_2_bar",
                                _ => "network_wifi_1_bar",
                            };
                            (name, palette.primary)
                        }
                        Some(false) => ("wifi_off", palette.on_surface_variant),
                        None => ("signal_wifi_0_bar", palette.on_surface_variant),
                    };
                    let size = part.rect.w;
                    scene.text_anchored(
                        part.rect.cx(),
                        icon_vcenter(cy, size),
                        name,
                        size,
                        400,
                        color,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
                SystemPartKind::Bluetooth { state } => {
                    let (name, color) = match state {
                        BarBluetooth::Connected => ("bluetooth_connected", palette.primary),
                        _ => ("bluetooth", palette.on_surface_variant),
                    };
                    let size = part.rect.w;
                    scene.text_anchored(
                        part.rect.cx(),
                        icon_vcenter(cy, size),
                        name,
                        size,
                        400,
                        color,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
                SystemPartKind::Volume { state } => {
                    let (name, color) = match state {
                        Some(BarAudio::Muted) => ("volume_off", palette.error),
                        Some(BarAudio::Low) => ("volume_down", palette.on_surface),
                        Some(BarAudio::Normal) => ("volume_up", palette.on_surface),
                        None => ("volume_off", with_alpha(palette.on_surface_variant, 0.55)),
                    };
                    // Filled glyph, a few px smaller than the slot (Lucid).
                    let size = (part.rect.w - look.bar_dp(3.0)).max(6.0);
                    scene.text_anchored(
                        part.rect.cx(),
                        icon_vcenter(cy, size),
                        name,
                        size,
                        400,
                        color,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                    if let Some(last) = scene.texts.last_mut() {
                        last.symbol_filled = true;
                    }
                }
                SystemPartKind::VolumeLevel { percent } => {
                    let size = look.bar_fs(12.0);
                    scene.text(
                        part.rect.x,
                        volume_level_text_y(cy, size),
                        percent.to_string(),
                        size,
                        620,
                        palette.on_surface,
                        FontFamily::Sans,
                    );
                }
                SystemPartKind::Mic => {
                    // Muted (incl. 0% volume) shows the red mic_off.
                    let muted = model.status.mic_muted || model.status.mic_percent == Some(0);
                    let (name, color) = if muted {
                        ("mic_off", palette.error)
                    } else {
                        ("mic", palette.on_surface_variant)
                    };
                    let size = (part.rect.w - look.bar_dp(3.0)).max(6.0);
                    scene.text_anchored(
                        part.rect.cx(),
                        icon_vcenter(cy, size),
                        name,
                        size,
                        400,
                        color,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                    if let Some(last) = scene.texts.last_mut() {
                        last.symbol_filled = true;
                    }
                }
                SystemPartKind::Battery {
                    percent,
                    charging,
                    low,
                } => {
                    paint_full_battery(scene, palette, look, part.rect, *percent, *charging, *low);
                }
            }
        }
    }

    // Optional extra bar modules: active window, app grid, privacy and power.
    let module_hover = |hit: BarHit| -> f32 {
        if model.pressed == Some(hit) {
            0.1
        } else if model.hover == Some(hit) {
            0.08
        } else {
            0.0
        }
    };
    if let Some(rect) = layout.apps {
        let alpha = module_hover(BarHit::Apps);
        if full && alpha > 0.0 {
            scene.round_rect(
                rect.x,
                rect.y + 2.0,
                rect.w,
                (rect.h - 4.0).max(1.0),
                look.rad(12.0).min(rect.h * 0.5),
                with_alpha(palette.on_surface, alpha),
            );
        }
        let icon = look.bar_dp(17.0);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), icon),
            "grid_view",
            icon,
            400,
            palette.on_surface,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
    if let Some(rect) = layout.window {
        let title = model.active_window.as_deref().unwrap_or("").trim();
        let empty = title.is_empty();
        if !empty || look.bar.window_fixed_width {
            let icon = look.bar_dp(16.0);
            let pad = look.bar_dp(12.0);
            let icon_gap = look.bar_dp(8.0);
            let icon_slide = anim.window_icon_slide.clamp(0.0, 1.0);
            let icon_slide_y = icon_slide * look.bar_dp(7.0);
            let icon_alpha = (1.0 - icon_slide * 0.75).clamp(0.0, 1.0);
            let title_slide = anim.window_title_slide.clamp(0.0, 1.0);
            let title_slide_y = title_slide * look.bar_dp(7.0);
            let title_alpha = (1.0 - title_slide * 0.75).clamp(0.0, 1.0);
            let icon_cy = rect.cy() + icon_slide_y;
            if empty {
                // Rounded square backing + Material Symbols X (`close`) icon.
                let box_s = look.bar_dp(18.0);
                scene.round_rect(
                    rect.x + pad - look.bar_dp(1.0),
                    icon_cy - box_s * 0.5,
                    box_s,
                    box_s,
                    look.rad(5.0).min(box_s * 0.5),
                    with_alpha(palette.on_surface, 0.12 * icon_alpha),
                );
                let x_size = look.bar_dp(13.0);
                scene.text_anchored(
                    rect.x + pad - look.bar_dp(1.0) + box_s * 0.5,
                    icon_vcenter(icon_cy, x_size),
                    "close",
                    x_size,
                    500,
                    with_alpha(palette.on_surface_variant, icon_alpha),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            } else if let Some(asset) = model.active_window_icon.as_ref() {
                scene.image_rounded(
                    rect.x + pad,
                    icon_cy - icon * 0.5,
                    icon,
                    icon,
                    look.rad(4.0).min(icon * 0.5),
                    Arc::clone(asset),
                    icon_alpha,
                );
                if look.dock.icon_tint_master && look.dock.bar_icon_tint {
                    let tint = super::dock_icon_tint_color(palette, look.dock.icon_tint_amount);
                    scene.tint_last_image(
                        tint,
                        look.dock.icon_tint_amount,
                        look.dock.icon_tint_mono,
                    );
                }
            } else {
                scene.text_anchored(
                    rect.x + pad + icon * 0.5,
                    icon_vcenter(icon_cy, icon),
                    "window",
                    icon,
                    400,
                    with_alpha(palette.on_surface_variant, icon_alpha),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
            let text_x = rect.x + pad + icon + icon_gap;
            let text_w = (rect.right() - pad - text_x).max(1.0);
            let text_size = look.bar_fs(12.0);
            let display_title = if empty { "No window" } else { title };
            let text_color = with_alpha(
                if empty {
                    palette.on_surface_variant
                } else {
                    palette.on_surface
                },
                title_alpha,
            );
            let measured = full_text_width(display_title, text_size, 0.2);
            if !empty && measured > text_w + 1.0 && anim.window_marquee_segment > 0.0 {
                // Match the media player widget's smooth looping marquee 1:1.
                let loop_text = format!("{display_title}     \u{2022}     ");
                let segment = anim.window_marquee_segment;
                let offset = anim.window_marquee_offset.rem_euclid(segment);
                glint::marquee::paint_marquee_at_offset(
                    scene,
                    Rect {
                        x: text_x,
                        y: rect.cy() + title_slide_y - text_size * 0.75,
                        w: text_w,
                        h: text_size * 1.5,
                    },
                    &loop_text,
                    offset,
                    segment,
                    &glint::marquee::MarqueeStyle {
                        font_size: text_size,
                        weight: BAR_MEDIA_TITLE_WEIGHT,
                        color: text_color,
                        family: FontFamily::Display,
                        anchor: TextAnchor::Start,
                        gap: look.bar_dp(2.0),
                        hold: 0.0,
                        speed: 0.0,
                        fade_edge: look.bar_dp(10.0).min(text_w * 0.2),
                        reduced_motion: false,
                    },
                );
            } else {
                scene.text(
                    text_x,
                    text_vcenter(rect.cy() + title_slide_y, text_size),
                    display_title,
                    text_size,
                    BAR_MEDIA_TITLE_WEIGHT,
                    text_color,
                    FontFamily::Display,
                );
            }
        }
    }
    if let Some(rect) = layout.privacy {
        let alpha = module_hover(BarHit::Privacy);
        if full && alpha > 0.0 {
            scene.round_rect(
                rect.x,
                rect.y + 2.0,
                rect.w,
                (rect.h - 4.0).max(1.0),
                look.rad(12.0).min(rect.h * 0.5),
                with_alpha(palette.on_surface, alpha),
            );
        }
        let icon = look.bar_dp(17.0);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), icon),
            "shield",
            icon,
            400,
            palette.primary,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.symbol_filled = true;
        }
    }
    if let Some(rect) = layout.power {
        let alpha = module_hover(BarHit::Power);
        if full && alpha > 0.0 {
            scene.round_rect(
                rect.x,
                rect.y + 2.0,
                rect.w,
                (rect.h - 4.0).max(1.0),
                look.rad(12.0).min(rect.h * 0.5),
                with_alpha(palette.on_surface, alpha),
            );
        }
        let (icon, ink) = match (model.status.battery, model.status.battery_percent) {
            (Some(BarBattery::Charging), _) => ("battery_charging_full", palette.primary),
            (Some(BarBattery::Low), _) => ("battery_alert", palette.error),
            (Some(_), Some(percent)) => {
                let name = if percent >= 95 {
                    "battery_full"
                } else if percent >= 60 {
                    "battery_5_bar"
                } else if percent >= 35 {
                    "battery_3_bar"
                } else {
                    "battery_2_bar"
                };
                (name, palette.on_surface)
            }
            _ => ("power_settings_new", palette.on_surface),
        };
        let size = look.bar_dp(17.0);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), size),
            icon,
            size,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.icon_fill(anim.battery_icon_fill);
    }

    // Tray hover tooltip, tucked just below the strip inside the flare band
    // when there is room; drawn as a compact label pill over the tray slot.
    // (Island and notch surfaces end at the strip, so the tray panel itself
    // carries this there.) Motion comes from the libglint TooltipTracker
    // via the model, including the exit tail after hover ends.
    if full {
        if let Some(tip) = &model.tip {
            if !tip.title.trim().is_empty() {
                let anchor_cx = tip
                    .slot
                    .and_then(|slot| layout.tray_slots.get(slot).map(|rect| rect.cx()))
                    .or_else(|| layout.tray.map(|rect| rect.cx()));
                if let Some(center_x) = anchor_cx {
                    let mut tip_style =
                        glint::widgets::TooltipStyle::lucid(look.bar_dp(1.0), look.bar_fs(1.0));
                    tip_style.label_size = look.bar_fs(11.0).max(8.0);
                    tip_style.pad_x = look.bar_dp(8.0);
                    tip_style.pad_y = look.bar_dp(4.0);
                    tip_style.max_width = look.bar_dp(240.0);
                    tip_style.alpha = tip.alpha;
                    tip_style.scale = tip.scale;
                    tip_style.y_offset = tip.y_offset;
                    let tip_theme = palette.to_tooltip_theme();
                    glint::widgets::tooltip(
                        scene,
                        Rect::new(0.0, 0.0, width, layout.surface_height),
                        glint::widgets::TooltipAnchor::Below {
                            center_x,
                            top_y: height + look.dp(2.0),
                        },
                        tip.title.trim(),
                        tip.detail.as_deref().filter(|text| !text.trim().is_empty()),
                        &tip_theme,
                        tip_style,
                    );
                }
            }
        }
    }

    // Full-bar outline above the strip (width/opacity from prefs). Island
    // and notch pills carry their own outlines in the backdrop pass.
    // With corner flares this is a single perimeter stroke (see
    // `full_bar_outline_geometry`): top edge, screen edges continued down
    // the flare sides, inset bottom edge between the flares, and the
    // flare arcs — no flat rects or fully bordered flares doubling the
    // seams where they met.
    if full && look.bar.outline_width > 0.0 && look.bar.outline_opacity > 0.0 {
        let color = bar_outline_color(palette, look);
        let lw = look.bar.outline_width;
        let corner = look.full_corner_px();
        if corner > 0.0 && height > corner && width > corner * 2.0 && lw < corner * 2.0 {
            let outline = full_bar_outline_geometry(width, height, corner, lw);
            scene.shape_outline_bordered(
                0.0,
                0.0,
                width,
                height + corner,
                Arc::new(outline),
                [0.0; 4],
                lw,
                color,
            );
        } else {
            scene.outlined_round_rect(0.0, 0.0, width, height, 0.0, lw, [0.0; 4], color);
        }
    }
}
