// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar scene painting.

use super::*;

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
        let height = bar_surface_metrics(look, model.compact).layer_height;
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

pub fn hover_opacity(layer: f32) -> f32 {
    (layer / STATE_HOVER).clamp(0.0, 1.0)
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

    let draw_time_tokens = |scene: &mut Scene,
                            start_x: f32,
                            center_y: f32,
                            ink: Rgba,
                            muted_ink: Rgba| {
        let mut x = start_x;
        for (token, _size, pad, tracking) in clock_tokens(look) {
            let (size, weight, color) = match token {
                ClockToken::Hour | ClockToken::Minute => (main_size, 700, ink),
                ClockToken::Colon => {
                    let alpha = if !look.bar.clock_show_seconds && clock.second_odd {
                        0.35
                    } else {
                        1.0
                    };
                    (main_size, 700, with_alpha(ink, ink[3] * alpha))
                }
                ClockToken::Seconds | ClockToken::Ampm => (small_size, 600, muted_ink),
            };
            let text = clock_token_text(clock, token);
            scene.text(
                x + pad,
                text_vcenter(center_y, size),
                text,
                size,
                weight,
                color,
                FontFamily::Mono,
            );
            x += pad + full_text_width(text, size, tracking);
        }
    };

    let draw_date = |scene: &mut Scene, start_x: f32, center_y: f32, size: f32, day_color: Rgba, date_color: Rgba| {
        let mut x = start_x;
        if !clock.day.trim().is_empty() {
            scene.text(
                x,
                text_vcenter(center_y, size),
                &clock.day,
                size,
                700,
                day_color,
                FontFamily::Sans,
            );
            x += full_text_width(&clock.day, size, 0.2) + look.bar_dp(3.0);
        }
        if !clock.date.trim().is_empty() {
            scene.text(
                x,
                text_vcenter(center_y, size),
                &clock.date,
                size,
                700,
                date_color,
                FontFamily::Sans,
            );
        }
    };

    let draw_weather = |scene: &mut Scene, start_x: f32| {
        if let (Some(wx), Some(info)) = (weather_w, weather) {
            let icon = look.bar_dp(20.0);
            let gap = look.bar_dp(3.0);
            let size = look.bar_fs(13.5);
            let icon_color = palette.primary;
            let glyph = js_round(icon * 1.05);
            scene.text_anchored(
                start_x + icon * 0.5,
                text_vcenter(cy, glyph),
                info.icon_name(info.night()),
                glyph,
                400,
                icon_color,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            let temp = info.temp_text(look.bar.units != "imperial");
            let temp_x = start_x + icon + gap;
            scene.text(
                temp_x,
                text_vcenter(cy, size),
                temp,
                size,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            let _ = wx;
        }
    };

    match look.bar.clock_style.as_str() {
        "stacked" => {
            let show_date = look.bar.clock_show_date && (!clock.date.is_empty() || !clock.day.is_empty());
            let time_stack_w = time_w.max(if show_date { date_w } else { 0.0 });
            let row_w = time_stack_w + weather_w.map_or(0.0, |w| row_gap + w);
            let row_x = rect.cx() - row_w * 0.5;
            let time_x = row_x + (time_stack_w - time_w) * 0.5;
            let time_y = cy - 4.2;
            draw_time_tokens(
                scene,
                time_x,
                time_y,
                palette.on_surface,
                with_alpha(palette.on_surface, 0.7),
            );
            if show_date {
                let date_size = look.bar_fs(10.0);
                let date_x = row_x + (time_stack_w - date_w) * 0.5;
                draw_date(
                    scene,
                    date_x,
                    cy + 4.2,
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
    let fill_color = if charging {
        palette.primary
    } else if low {
        palette.error
    } else {
        palette.on_surface
    };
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
    scene.round_rect(
        nub_x,
        rect.cy() - nub_h * 0.5,
        nub_w,
        nub_h,
        1.0,
        nub_color,
    );
    let size = look.bar_fs(10.5);
    let text = percent.to_string();
    let text_color = if level >= 0.5 {
        palette.container_opaque
    } else {
        palette.on_surface
    };
    scene.text_anchored(
        rect.x + body_w * 0.5,
        text_vcenter(rect.cy(), size),
        text,
        size,
        600,
        text_color,
        FontFamily::Mono,
        TextAnchor::Center,
    );
}

/// Whether the pointer is over a module, for hover growth and washes.
pub fn module_hovered(key: FullModuleKey, model: &BarModel) -> bool {
    match key {
        FullModuleKey::Start => model.hover == Some(BarHit::Launcher),
        FullModuleKey::Workspaces => {
            matches!(model.hover, Some(BarHit::Workspaces | BarHit::Workspace(_)))
        }
        FullModuleKey::Media => model.hover == Some(BarHit::Media),
        FullModuleKey::Tray => matches!(model.hover, Some(BarHit::Tray(_))),
        FullModuleKey::Clock => {
            matches!(model.hover, Some(BarHit::Clock | BarHit::Configure))
        }
        FullModuleKey::Notifications => model.hover == Some(BarHit::Notifications),
        FullModuleKey::System => {
            matches!(model.hover, Some(BarHit::System | BarHit::KeyboardLayout))
        }
        FullModuleKey::Window => model.hover == Some(BarHit::Window),
        FullModuleKey::Apps => model.hover == Some(BarHit::Apps),
        FullModuleKey::Privacy => model.hover == Some(BarHit::Privacy),
        FullModuleKey::Power => model.hover == Some(BarHit::Power),
    }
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
        FullModuleKey::Window => {
            if model.pressed == Some(BarHit::Window) {
                0.1
            } else if model.hover == Some(BarHit::Window) {
                0.08
            } else {
                0.0
            }
        }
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
        if notch || placement.join_left { 0.0 } else { base },
        if notch || placement.join_right { 0.0 } else { base },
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
    if look.bar.outline_mode == "custom" {
        parse_hex_rgb(&look.bar.outline_color)
            .map(|rgb| rgba(rgb, look.bar.outline_opacity))
            .unwrap_or_else(|| with_alpha(palette.on_surface, look.bar.outline_opacity))
    } else {
        with_alpha(palette.primary, look.bar.outline_opacity)
    }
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
        scene.shape_outline(spec.x, spec.y, spec.size, spec.depth, Arc::clone(&outline), palette.container);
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
        scene.rect(bridge.rect.x, bridge.rect.y, bridge.rect.w, bridge.rect.h, palette.container);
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

    let grow_px = bar_hover_grow_px(look);
    let outline_color = bar_outline_color(palette, look);
    for placement in &layout.placements {
        let hovered = module_hovered(placement.key, model);
        let joined = placement.join_left || placement.join_right;
        let surface = if hovered && !joined && grow_px > 0.0 {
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
        if look.bar.outline_width > 0.0 && look.bar.outline_opacity > 0.0 {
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
            scene.round_rect_radii(surface.x, surface.y, surface.w, surface.h, radii, palette.container);
        }
        if (joined || notch) && hovered {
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

    let hover_island = |scene: &mut Scene, rect: Rect, opacity: f32| {
        if !full || opacity <= 0.001 {
            return;
        }
        let h = (height - inset * 2.0).max(0.0);
        if h <= 0.0 {
            return;
        }
        let color = palette.with_blur(palette.container_high);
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
        hover_island(scene, rect, hover_opacity(anim.launcher.layer));
        let glyph = (height - look.dp(8.0))
            .min(
                look.bar_dp(16.0).max(
                    look.bar_dp(22.0)
                        .min(height - look.dp(14.0)),
                ),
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
            let lit_here = anim.lit_slot == Some(slot.index) || (anim.lit_slot.is_none() && focused);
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
                            scene.shape_outline(
                                x,
                                y,
                                size,
                                size,
                                Arc::new(outline),
                                ink,
                            );
                        } else {
                            scene.shape_morph(
                                x, y, size, size, from, to, progress, ink,
                            );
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
                // QML scales numbers 0.6 -> 1 alongside the 0 -> 1 opacity.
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
                    700,
                    color,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }

    // Media.
    if let (Some(rect), Some(media)) = (layout.media, model.media.as_ref()) {
        hover_island(scene, rect, hover_opacity(anim.media.layer));
        let spec = full_media_spec(look, media);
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
                    text_vcenter(cy, note),
                    "music_note",
                    note,
                    400,
                    palette.primary,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        } else {
            // Disc / progress ring look with a neutral album fallback.
            let ring = spec.ring_size;
            scene.circle(
                icon_rect.cx(),
                cy,
                ring * 0.5,
                with_alpha(palette.on_surface_variant, 0.22),
            );
            scene.circle(
                icon_rect.cx(),
                cy,
                ring * 0.5 * 0.72,
                palette.container_highest,
            );
            let note = look.bar_dp(16.0);
            scene.text_anchored(
                icon_rect.cx(),
                text_vcenter(cy, note),
                "music_note",
                note,
                400,
                palette.primary,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        x += spec.icon_size;
        if spec.show_title {
            x += spec.spacing;
            let shown = full_capped_text(&spec.title, spec.title_w, spec.title_size);
            scene.text(
                x,
                text_vcenter(cy, spec.title_size),
                shown,
                spec.title_size,
                650,
                palette.on_surface,
                FontFamily::Sans,
            );
            x += spec.title_w;
        }
        if spec.show_play {
            x += spec.spacing;
            let button = Rect {
                x,
                y: cy - spec.button_h * 0.5,
                w: spec.button_w,
                h: spec.button_h,
            };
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
            let icon = match media.status {
                PlaybackState::Playing => "pause",
                PlaybackState::Paused => "play_arrow",
            };
            let icon_size = look.bar_dp(16.0);
            scene.text_anchored(
                button.cx(),
                text_vcenter(cy, icon_size),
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
    }

    // System tray (collapsed pile with rounded-rect alpha cutouts, or individual icon slots).
    if let (Some(rect), Some(metrics)) = (layout.tray, layout.tray.as_ref().map(|_| full_tray_metrics(look, model.tray.len()))) {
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
                    let hl_alpha = if down {
                        STATE_PRESSED + 0.04
                    } else if hot {
                        STATE_HOVER + 0.02
                    } else {
                        0.0
                    };
                    if hl_alpha > 0.0 {
                        scene.round_rect(
                            slot_cx - slot_hl_w * 0.5,
                            cy - slot_hl_h * 0.5,
                            slot_hl_w,
                            slot_hl_h,
                            slot_hl_r,
                            with_alpha(palette.on_surface, hl_alpha),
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
                hover_island(scene, rect, hover_opacity(anim.tray.layer));
                let cut_gap = look.bar_dp(2.0);
                let cut_size = metrics.glyph + 2.0 * cut_gap;
                let cut_radius = cut_size * 0.32;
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
        hover_island(scene, rect, hover_opacity(anim.configure.layer));
        if let Some(clock) = model.clock.as_ref() {
            paint_full_clock(
                scene,
                palette,
                look,
                rect,
                clock,
                model.weather.as_ref(),
            );
        } else {
            let time_size = look.bar_fs(13.0);
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), time_size),
                &model.time,
                time_size,
                600,
                palette.on_surface,
                FontFamily::Mono,
                TextAnchor::Center,
            );
        }
    }

    // Notifications bell (+ unread badge / silenced face).
    if let Some(rect) = layout.notifications {
        hover_island(scene, rect, hover_opacity(anim.notifications.layer));
        let icon = look.bar_dp(17.0);
        let (glyph, ink) = if model.notif_dnd {
            ("notifications_off", palette.primary)
        } else {
            ("notifications", palette.on_surface)
        };
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), icon),
            glyph,
            icon,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if !model.notif_dnd && model.notif_unread > 0 {
            let fill = if model.notif_critical {
                palette.error
            } else {
                palette.primary
            };
            if look.bar.notifications_style == "dot" {
                let dot = look.bar_dp(8.0).max(6.0);
                scene.circle(
                    rect.cx() + look.bar_dp(5.0),
                    rect.cy() - look.bar_dp(5.0),
                    dot * 0.5,
                    fill,
                );
            } else {
                let label = if model.notif_unread > 9 {
                    "9+".to_owned()
                } else {
                    model.notif_unread.to_string()
                };
                let text_size = look.bar_fs(9.0).max(8.0);
                let badge_h = look.bar_dp(13.0).max(11.0);
                let text_w = full_text_width(&label, text_size, 0.0);
                let badge_w = (text_w + look.bar_dp(6.0)).max(badge_h);
                let badge_x = rect.cx() + look.bar_dp(4.0);
                let badge_y = rect.y + look.bar_dp(3.0);
                let fg = if model.notif_critical {
                    palette.fg_on_fill
                } else {
                    palette.on_primary
                };
                scene.round_rect(
                    badge_x,
                    badge_y,
                    badge_w,
                    badge_h,
                    badge_h * 0.5,
                    fill,
                );
                scene.text_anchored(
                    badge_x + badge_w * 0.5,
                    badge_y + (badge_h - text_size * 1.22) * 0.5,
                    label,
                    text_size,
                    650,
                    fg,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }

    // System items.
    if let Some(rect) = layout.system {
        hover_island(scene, rect, hover_opacity(anim.system.layer));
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
                        text_vcenter(cy, size),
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
                        text_vcenter(cy, size),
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
                        None => (
                            "volume_off",
                            with_alpha(palette.on_surface_variant, 0.55),
                        ),
                    };
                    let size = part.rect.w;
                    scene.text_anchored(
                        part.rect.cx(),
                        text_vcenter(cy, size),
                        name,
                        size,
                        400,
                        color,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
                SystemPartKind::VolumeLevel { percent } => {
                    let size = look.bar_fs(12.0);
                    scene.text(
                        part.rect.x,
                        text_vcenter(cy, size),
                        percent.to_string(),
                        size,
                        620,
                        palette.on_surface,
                        FontFamily::Sans,
                    );
                }
                SystemPartKind::Mic => {
                    let size = part.rect.w;
                    scene.text_anchored(
                        part.rect.cx(),
                        text_vcenter(cy, size),
                        "mic",
                        size,
                        400,
                        palette.on_surface_variant,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
                SystemPartKind::Battery {
                    percent,
                    charging,
                    low,
                } => {
                    paint_full_battery(
                        scene,
                        palette,
                        look,
                        part.rect,
                        *percent,
                        *charging,
                        *low,
                    );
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
            text_vcenter(rect.cy(), icon),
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
        if !title.is_empty() {
            let alpha = module_hover(BarHit::Window);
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
            let icon = look.bar_dp(16.0);
            let pad = look.bar_dp(7.0);
            scene.text_anchored(
                rect.x + pad + icon * 0.5,
                text_vcenter(rect.cy(), icon),
                "window",
                icon,
                400,
                palette.on_surface_variant,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            let text_x = rect.x + pad + icon + look.bar_dp(6.0);
            let text_w = (rect.right() - pad - text_x).max(1.0);
            let text_size = look.bar_fs(12.0);
            let shown = full_capped_text(title, text_w, text_size);
            scene.text(
                text_x,
                text_vcenter(rect.cy(), text_size),
                shown,
                text_size,
                560,
                palette.on_surface,
                FontFamily::Sans,
            );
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
            text_vcenter(rect.cy(), icon),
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
            text_vcenter(rect.cy(), size),
            icon,
            size,
            400,
            ink,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if let Some(last) = scene.texts.last_mut() {
            last.symbol_filled = matches!(model.status.battery, Some(BarBattery::Charging))
                || model.status.battery_percent.is_some_and(|p| p >= 95);
        }
    }

    // Tray hover tooltip, tucked just below the strip inside the flare band
    // when there is room; drawn as a compact label pill over the tray slot.
    // (Island and notch surfaces end at the strip, so the tray panel itself
    // carries this there.)
    if let Some(hover) = model.hover.filter(|_| full) {
        let tooltip = match hover {
            BarHit::Tray(index) => {
                let item = if index == usize::MAX {
                    model.tray.last()
                } else {
                    model.tray.get(index)
                };
                item.map(|item| item.title.clone())
            }
            _ => None,
        };
        if let Some(title) = tooltip.filter(|title| !title.trim().is_empty()) {
            if let Some(tray_rect) = layout.tray {
                let size = look.bar_fs(11.0);
                let max_w = look.bar_dp(220.0);
                let text = full_capped_text(title.trim(), max_w, size);
                let text_w = full_text_width(&text, size, 0.0);
                let pad = look.bar_dp(8.0);
                let h = look.bar_dp(20.0);
                let w = (text_w + pad * 2.0).min(max_w + pad * 2.0);
                let x = (tray_rect.cx() - w * 0.5)
                    .clamp(look.bar_dp(4.0), (width - w - look.bar_dp(4.0)).max(0.0));
                let y = (height + look.dp(2.0)).min(layout.surface_height - h - 1.0).max(0.0);
                scene.outlined_round_rect(
                    x,
                    y,
                    w,
                    h,
                    h * 0.5,
                    1.0,
                    palette.container_highest,
                    with_alpha(palette.outline_variant, 0.5),
                );
                scene.text_anchored(
                    x + w * 0.5,
                    text_vcenter(y + h * 0.5, size),
                    text,
                    size,
                    560,
                    palette.on_surface,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }

    // Full-bar outline above the strip (width/opacity from prefs). Island
    // and notch pills carry their own outlines in the backdrop pass.
    if full && look.bar.outline_width > 0.0 && look.bar.outline_opacity > 0.0 {
        let color = if look.bar.outline_mode == "custom" {
            parse_hex_rgb(&look.bar.outline_color)
                .map(|rgb| rgba(rgb, look.bar.outline_opacity))
                .unwrap_or_else(|| with_alpha(palette.on_surface, look.bar.outline_opacity))
        } else {
            with_alpha(palette.primary, look.bar.outline_opacity)
        };
        scene.outlined_round_rect(
            0.0,
            0.0,
            width,
            height,
            0.0,
            look.bar.outline_width,
            [0.0; 4],
            color,
        );
    }
}

/// Settings-preview miniature only: the real bar paints through
/// `bar_scene_animated_with_look` in every style. The preview keeps its
/// Bwliss compact toggle as a synthetic island look (the toggle has no
/// Lucid equivalent; Configure System owns retiring it) and draws the
/// supplied sample model through the same settings-driven painter.
#[allow(clippy::too_many_arguments)]
pub fn paint_bar_pills(
    scene: &mut Scene,
    palette: &Palette,
    origin_x: f32,
    origin_y: f32,
    width: f32,
    compact: bool,
    time: &str,
    date: &str,
    workspaces: &WorkspaceBar,
    mark_tint: Option<Rgb>,
    status: &BarStatus,
    media: Option<&BarMedia>,
    anim: &BarAnim,
) {
    let mut look = LookConfig::default();
    look.bar.style = "island".to_owned();
    look.bar.height = if compact { 28.0 } else { 35.0 };
    look.bar.side_margin = 10.0;
    look.bar.spacing = if compact { 6.0 } else { 8.0 };
    look.bar.show_start = true;
    let mut model = BarModel::new(width, compact);
    model.time = time.to_owned();
    model.date = date.to_owned();
    model.workspaces = workspaces.clone();
    model.mark_tint = mark_tint;
    model.status = status.clone();
    model.media = media.cloned();
    let mut mini = Scene::new([0.0; 4]);
    paint_full_bar(&mut mini, palette, &model, anim, &look);
    scene.append_transformed(&mini, (origin_x, origin_y), 1.0);
}
