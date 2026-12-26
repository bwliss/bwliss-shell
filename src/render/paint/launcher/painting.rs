// SPDX-License-Identifier: MPL-2.0
//! Low-level launcher painting: mode bar, empty state, calc rows and content.

use super::*;
use crate::render::icon_vcenter;

pub(super) const BODY_LARGE: f32 = 15.0;
pub(super) const BODY_MEDIUM: f32 = 13.0;
pub(super) const LABEL_LARGE: f32 = 13.0;
pub(super) const LABEL_SMALL: f32 = 11.0;
pub(super) const TITLE_MEDIUM: f32 = 16.0;
pub(super) const HEADLINE_MEDIUM: f32 = 26.0;
pub(super) const LABEL_MEDIUM: f32 = 12.0;

pub(super) fn paint_launcher_mode_bar(
    scene: &mut Scene,
    palette: &Palette,
    model: &LauncherModel,
    layout: &LauncherLayout,
    anim: &LauncherAnim,
    look: &LookConfig,
) {
    let bar = layout.mode_bar;
    if !look.launcher.mode_bar || bar.h <= 0.0 {
        return;
    }
    let metrics = LauncherRowMetrics::from_look(look);
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);
    let pill_h = layout.home.h;
    // On narrow windows the whole row fit-scales; glyph, label and paddings
    // follow so the text still fits the shrunk pills.
    let tab_scale = layout.mode_tab_scale.clamp(0.05, 1.0);
    let glyph = px(20.0) * tab_scale;
    let label_size = scaled(LABEL_LARGE) * tab_scale;
    let leading_pad = px(12.0) * tab_scale;
    let label_gap = px(7.0) * tab_scale;
    let mark_size = pill_h * 0.8;

    let home_hover = model.hover == Some(LauncherHit::Home);
    let home_pressed = model.pressed == Some(LauncherHit::Home);
    if home_hover || home_pressed {
        scene.round_rect(
            layout.home.x,
            layout.home.y,
            layout.home.w,
            layout.home.h,
            layout.home.h * 0.5,
            with_alpha(
                palette.on_surface,
                if home_pressed {
                    STATE_PRESSED
                } else {
                    STATE_HOVER
                },
            ),
        );
    }
    let mark_color = if model.mode == LauncherMode::Apps {
        palette.on_surface_rgb
    } else {
        palette.primary_rgb
    };
    let mark_scale = if home_pressed { 0.9 } else { 1.0 };
    let mark_draw = mark_size * mark_scale;
    scene.mark(
        layout.home.cx() - mark_draw * 0.5,
        layout.home.cy() - mark_draw * 0.5,
        mark_draw,
        Some(mark_color),
        1.0,
    );

    // Animated rects: each tab's width follows its expansion spring, so the
    // row slides as the active pill grows/shrinks (Lucid `Behavior on
    // width`). Settled snapshots land exactly on the layout rects.
    let expansions: Vec<(LauncherMode, f32)> = LauncherMode::TABS
        .iter()
        .map(|mode| {
            (
                *mode,
                anim.tab_expansion(*mode)
                    .unwrap_or(if *mode == model.mode { 1.0 } else { 0.0 }),
            )
        })
        .collect();
    let animated_tabs =
        launcher_animated_mode_tabs(layout, look, &metrics, model.mode, &expansions);
    for (mode, rect) in &animated_tabs {
        let on = *mode == model.mode;
        let alpha = anim
            .tab_alpha(*mode)
            .unwrap_or(if on { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let expansion = expansions
            .iter()
            .find(|(candidate, _)| candidate == mode)
            .map_or(if on { 1.0 } else { 0.0 }, |(_, value)| *value)
            .clamp(0.0, 1.0);
        // Staggered entrance (Lucid `arrive`): the whole pill scales from
        // 0.6 about its centre and fades in, per tab in row order.
        let (entrance_scale, entrance_alpha) = anim.tab_entrance(*mode).unwrap_or((1.0, 1.0));
        let entrance_alpha = entrance_alpha.clamp(0.0, 1.0);
        if entrance_alpha <= 0.005 {
            continue;
        }
        let draw_scale = entrance_scale.clamp(0.05, 1.2);
        let rect = Rect {
            x: rect.cx() - rect.w * draw_scale * 0.5,
            y: rect.cy() - rect.h * draw_scale * 0.5,
            w: rect.w * draw_scale,
            h: rect.h * draw_scale,
        };
        let glyph = glyph * draw_scale;
        let label_size = label_size * draw_scale;
        let leading_pad = leading_pad * draw_scale;
        let label_gap = label_gap * draw_scale;
        let hot = model.hover == Some(LauncherHit::Mode(*mode));
        let pressed = model.pressed == Some(LauncherHit::Mode(*mode));
        if hot || pressed {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_alpha(
                    palette.on_surface,
                    (if pressed { STATE_PRESSED } else { STATE_HOVER }) * entrance_alpha,
                ),
            );
        }
        if alpha > 0.0005 {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_alpha(palette.primary, alpha * entrance_alpha),
            );
        }
        let content = mix_rgb(palette.on_surface_variant, palette.fg_on_fill, alpha);
        // Press ripple (Lucid `StateLayer`): a growing circle clipped to the
        // pill, tinted with the tab's content colour, under the icon/label.
        if let Some(ripple) = anim
            .tab_ripple
            .filter(|ripple| ripple.mode == *mode && !ripple.is_finished())
        {
            let fade_alpha = 0.12 * (1.0 - ripple.fade()) * entrance_alpha;
            if fade_alpha > 0.0005 && rect.w > 0.0 && rect.h > 0.0 {
                let first = scene.rects.len();
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    rect.h * 0.5,
                    with_alpha(content, fade_alpha),
                );
                if let Some(item) = scene.rects.get_mut(first) {
                    item.mask = RectMask::Circle {
                        center: (ripple.dx * draw_scale, ripple.dy * draw_scale),
                        radius: rect.w.hypot(rect.h) * ripple.grow(),
                    };
                }
            }
        }
        let leading_cx = rect.x + leading_pad + glyph * 0.5;
        let icon_cx = rect.cx() + (leading_cx - rect.cx()) * expansion;
        let icon_weight = (400.0 + 100.0 * alpha).round() as u16;
        let label_weight = (500.0 + 60.0 * alpha).round() as u16;
        glint::navigation::paint_tab_glyph_label(
            scene,
            Some(icon_cx),
            icon_cx + glyph * 0.5 + label_gap,
            rect.cy(),
            Some(mode.icon()),
            mode.label(),
            glyph,
            icon_weight,
            label_size,
            label_weight,
            with_alpha(content, entrance_alpha),
            with_alpha(content, alpha * entrance_alpha),
        );
    }

    if let Some(cb_clear) = layout.clipboard_clear {
        let mut btn_theme = ThemePalette::default();
        btn_theme.error = palette.error_rgb;
        btn_theme.on_error = palette.on_error_rgb;
        let hovered = model.hover == Some(LauncherHit::ClipboardClear);
        let pressed = model.pressed == Some(LauncherHit::ClipboardClear);
        glint::widgets::destructive_button(
            scene,
            cb_clear,
            Some("delete_sweep"),
            "Clear",
            &btn_theme,
            glint::widgets::ControlState {
                hovered,
                pressed,
                focused: false,
                disabled: false,
            },
            scale * look.type_scale,
        );
    }

    if model.total_matches > 0 && model.wallpaper_picker.is_none() {
        let count = if model.mode == LauncherMode::Apps && model.query.is_empty() {
            format!("{} apps", model.total_matches)
        } else {
            format!(
                "{} result{}",
                model.total_matches,
                if model.total_matches == 1 { "" } else { "s" }
            )
        };
        let count_size = scaled(LABEL_SMALL);
        let count_right = layout
            .clipboard_clear
            .map_or(bar.right() - px(6.0), |btn| btn.x - px(10.0));
        scene.text_anchored(
            count_right,
            text_vcenter(bar.cy(), count_size),
            count,
            count_size,
            560,
            with_alpha(palette.on_surface_variant, 0.72),
            FontFamily::Sans,
            TextAnchor::End,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn launcher_line_height(size: f32) -> f32 {
    crate::render::line_height(size)
}

pub(super) fn paint_launcher_empty_state(
    scene: &mut Scene,
    palette: &Palette,
    model: &LauncherModel,
    layout: &LauncherLayout,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
    loading_t: f32,
) {
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);
    let list_top = if look.launcher.search_position == "top" {
        layout.search.bottom() + metrics.content_gap
    } else {
        layout.mode_bar.bottom() + metrics.mode_gap
    };
    let viewport = Rect {
        x: layout.search.x,
        y: list_top,
        w: layout.search.w,
        h: layout.viewport_height.max(1.0),
    };
    let loading = model.mode == LauncherMode::Apps && model.loading && model.rows.is_empty();
    if loading {
        let size = scaled(LABEL_LARGE);
        scene.loading_indicator(
            viewport.cx(),
            viewport.cy() - scaled(22.0),
            scaled(44.0),
            loading_t,
            palette.primary,
            None,
        );
        scene.text_anchored(
            viewport.cx(),
            text_vcenter(viewport.cy() + scaled(22.0), size),
            "Loading applications…",
            size,
            560,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return;
    }
    let (title, is_error) = if let Some(error) = &model.error {
        let text = if model.mode == LauncherMode::Apps {
            format!(
                "Could not load applications: {}",
                capped_text(error, px(44.0), scaled(BODY_LARGE))
            )
        } else {
            capped_text(error, px(60.0), scaled(BODY_LARGE))
        };
        (text, true)
    } else if let Some(label) = &model.empty_label {
        (label.clone(), false)
    } else if model.query.is_empty() {
        ("No applications found".to_owned(), false)
    } else if model.mode == LauncherMode::Apps {
        (
            format!(
                "No applications match “{}”",
                capped_text(&model.query, px(30.0), scaled(BODY_LARGE))
            ),
            false,
        )
    } else {
        ("Nothing matches that".to_owned(), false)
    };
    let hint = if model.error.is_some() {
        None
    } else {
        model
            .empty_hint
            .as_ref()
            .cloned()
            .filter(|hint| !hint.is_empty())
    };
    let icon_size = look.dp(58.0 * scale).max(24.0);
    let gap = px(10.0);
    let title_size = scaled(TITLE_MEDIUM);
    let hint_size = scaled(BODY_MEDIUM);
    let chip_h = px(32.0);
    let show_prefixes = model.mode == LauncherMode::Apps && model.error.is_none();
    let mut total = icon_size + gap + launcher_line_height(title_size);
    if hint.is_some() {
        total += px(4.0) + launcher_line_height(hint_size);
    }
    if show_prefixes {
        total += px(8.0) + chip_h;
    }
    let mut y = (viewport.cy() - total * 0.5).max(viewport.y);
    let icon_box = Rect {
        x: viewport.cx() - icon_size * 0.5,
        y,
        w: icon_size,
        h: icon_size,
    };
    scene.outlined_round_rect(
        icon_box.x,
        icon_box.y,
        icon_box.w,
        icon_box.h,
        look.rad(20.0).clamp(0.0, icon_size * 0.5),
        1.0,
        palette.with_blur(palette.container_high),
        with_alpha(palette.on_surface, 0.06),
    );
    let icon_glyph_size = look.dp(28.0 * scale).max(12.0);
    scene.text_anchored(
        icon_box.cx(),
        icon_vcenter(icon_box.cy(), icon_glyph_size),
        if is_error { "error" } else { "search" },
        icon_glyph_size,
        400,
        if is_error {
            palette.error
        } else {
            palette.primary
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    y += icon_size + gap;
    let title_max = (viewport.w - px(48.0)).max(40.0);
    let capped_title = capped_text(&title, title_max, title_size);
    scene.text_anchored(
        viewport.cx(),
        y,
        capped_title,
        title_size,
        560,
        if is_error {
            palette.error
        } else {
            palette.on_surface
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );
    y += launcher_line_height(title_size);
    if let Some(hint) = hint {
        y += px(4.0);
        let capped_hint = capped_text(&hint, title_max, hint_size);
        scene.text_anchored(
            viewport.cx(),
            y,
            capped_hint,
            hint_size,
            420,
            with_alpha(palette.on_surface_variant, 0.72),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        y += launcher_line_height(hint_size);
    }
    if show_prefixes {
        y += px(8.0);
        let chips = [
            (">", "Commands"),
            ("?", "Web"),
            ("$", "Run"),
            (":", "Emoji"),
        ];
        let chip_gap = px(8.0);
        let label_size = scaled(LABEL_SMALL);
        let key_size = scaled(LABEL_MEDIUM);
        let mut widths = Vec::with_capacity(chips.len());
        for (key, label) in chips {
            let key_w = key.chars().count() as f32 * key_size * TEXT_CHAR_WIDTH;
            let label_w = label.chars().count() as f32 * label_size * TEXT_CHAR_WIDTH;
            widths.push((key_w + label_w + px(28.0)).max(px(44.0)));
        }
        let total_w: f32 = widths.iter().sum::<f32>() + chip_gap * (chips.len() - 1) as f32;
        let available_w = (viewport.w - px(24.0)).max(1.0);
        let fit_scale = (available_w / total_w).min(1.0);
        let widths: Vec<f32> = widths.iter().map(|w| w * fit_scale).collect();
        let row_w: f32 = widths.iter().sum::<f32>() + chip_gap * (chips.len() - 1) as f32;
        let mut x = viewport.cx() - row_w * 0.5;
        for ((key, label), width) in chips.into_iter().zip(widths) {
            let chip = Rect {
                x,
                y,
                w: width,
                h: chip_h,
            };
            scene.round_rect(
                chip.x,
                chip.y,
                chip.w,
                chip.h,
                chip.h * 0.5,
                palette.with_blur(palette.container_high),
            );
            let key_box = (chip.h - px(6.0)).min(chip_h * 0.68);
            scene.round_rect(
                chip.x + px(4.0),
                chip.cy() - key_box * 0.5,
                key_box,
                key_box,
                SHAPE_S.min(key_box * 0.5),
                with_alpha(palette.primary, 0.18),
            );
            scene.text_anchored(
                chip.x + px(4.0) + key_box * 0.5,
                text_vcenter(chip.cy(), key_size),
                key,
                key_size,
                560,
                palette.primary,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            scene.text(
                chip.x + px(4.0) + key_box + px(6.0),
                text_vcenter(chip.cy(), label_size),
                label,
                label_size,
                560,
                palette.on_surface_variant,
                FontFamily::Sans,
            );
            x += width + chip_gap;
        }
    }
}

pub(super) fn paint_launcher_calc_row(
    scene: &mut Scene,
    palette: &Palette,
    row: &LauncherRow,
    rect: Rect,
    selected: bool,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) {
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);
    if !selected {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            look.rad(28.0).clamp(0.0, rect.h * 0.5),
            palette.with_blur(palette.container_high),
        );
    }
    let result_size = scaled(HEADLINE_MEDIUM);
    let expr_size = scaled(LABEL_MEDIUM);
    let right_room = px(72.0);
    let text_x = rect.x + metrics.edge_space + px(4.0);
    let text_w = (rect.right() - right_room - text_x).max(px(24.0));
    let expr_h = if row.comment.is_empty() {
        0.0
    } else {
        launcher_line_height(expr_size) + px(2.0)
    };
    let total = expr_h + launcher_line_height(result_size);
    let mut y = rect.cy() - total * 0.5;
    if !row.comment.is_empty() {
        scene.text(
            text_x,
            y,
            capped_text(&row.comment, text_w, expr_size),
            expr_size,
            500,
            if selected {
                with_alpha(palette.on_surface_variant, 0.78)
            } else {
                with_alpha(palette.on_surface_variant, 0.72)
            },
            FontFamily::Sans,
        );
        y += expr_h;
    }
    scene.text(
        text_x,
        y,
        capped_text(&row.name, text_w, result_size),
        result_size,
        500,
        palette.primary,
        FontFamily::Sans,
    );
    let icon_size = px(20.0);
    let label_size = scaled(LABEL_SMALL);
    let right_x = rect.right() - metrics.edge_space - px(4.0);
    let copy_y = rect.cy() - (icon_size + px(2.0) + launcher_line_height(label_size)) * 0.5;
    scene.text_anchored(
        right_x - icon_size * 0.5,
        icon_vcenter(copy_y + icon_size * 0.5, icon_size),
        "content_paste",
        icon_size,
        400,
        with_alpha(palette.on_surface_variant, 0.72),
        FontFamily::Icons,
        TextAnchor::Center,
    );
    scene.text_anchored(
        right_x - icon_size * 0.5,
        copy_y + icon_size + px(2.0),
        "Return",
        label_size,
        560,
        with_alpha(palette.on_surface_variant, 0.72),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

/// Solid accent disc asset for the applied badge: rects draw below
/// images and the icon font's `circle` is a ring, so the filled disc
/// Lucid draws is an image (rounded-clipped) under the check glyph.
fn accent_disc_asset(rgb: [u8; 3]) -> Arc<IconAsset> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<[u8; 3], Arc<IconAsset>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(asset) = map.get(&rgb) {
            return Arc::clone(asset);
        }
    }
    const DISC: u32 = 48;
    let mut pixels = vec![0u8; (DISC * DISC * 4) as usize];
    for y in 0..DISC {
        for x in 0..DISC {
            let dx = x as f32 + 0.5 - DISC as f32 * 0.5;
            let dy = y as f32 + 0.5 - DISC as f32 * 0.5;
            let dist = dx.hypot(dy);
            let coverage = ((DISC as f32 * 0.5 - dist).clamp(0.0, 1.0) * 255.0).round() as u32;
            let i = ((y * DISC + x) * 4) as usize;
            for (channel, value) in pixels[i..i + 3].iter_mut().zip(rgb.iter()) {
                *channel = ((u32::from(*value) * coverage) / 255) as u8;
            }
            pixels[i + 3] = coverage as u8;
        }
    }
    let asset = Arc::new(
        IconAsset::from_premultiplied_rgba(DISC, DISC, pixels).unwrap_or_else(|_| {
            IconAsset::from_premultiplied_rgba(1, 1, vec![0, 0, 0, 0]).unwrap()
        }),
    );
    if let Ok(mut map) = cache.lock() {
        map.insert(rgb, Arc::clone(&asset));
    }
    asset
}

/// The immersive wallpaper picker: every card glides between slots (the
/// layout's settled slots lerped from the motion's captured pre-step rects),
/// with the applied wallpaper's badge and a name/counter caption — Lucid
/// `WallpaperSlots`/`WallpaperTiles`/`WallpaperStrip` painting.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_wallpaper_picker(
    scene: &mut Scene,
    palette: &Palette,
    model: &LauncherModel,
    layout: &LauncherLayout,
    anim: &LauncherAnim,
    look: &LookConfig,
    metrics: &LauncherRowMetrics,
) {
    let Some(picker) = model.wallpaper_picker.as_ref() else {
        return;
    };
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);
    let is_tiles = picker.config.is_tiles();
    let is_3d_style = picker.config.style == "3d";
    let t = anim.picker_t.clamp(0.0, 1.0);
    // Draw back-to-front so outer flanking wings never paint over closer cards
    // or the centered hero (fixes right-side reverse overlap).
    let mut order: Vec<usize> = (0..layout.picker_slots.len()).collect();
    if is_3d_style {
        order.sort_by(|&a, &b| {
            let da = (layout.picker_slots[a].item_index as i32 - picker.current as i32).abs();
            let db = (layout.picker_slots[b].item_index as i32 - picker.current as i32).abs();
            db.cmp(&da).then_with(|| a.cmp(&b))
        });
    }
    for slot_idx in order {
        let slot = &layout.picker_slots[slot_idx];
        let Some(item) = picker.items.get(slot.item_index) else {
            continue;
        };
        let (mut rect, mut radius, mut opacity) = (slot.rect, slot.radius, slot.opacity);
        if t < 1.0 {
            if let Some((_, from_rect, from_radius, from_opacity)) = anim
                .picker_from
                .iter()
                .find(|(entry, _, _, _)| *entry == slot.result_index)
            {
                let lerp = |a: f32, b: f32| a + (b - a) * t;
                rect = Rect {
                    x: lerp(from_rect.x, rect.x),
                    y: lerp(from_rect.y, rect.y),
                    w: lerp(from_rect.w, rect.w),
                    h: lerp(from_rect.h, rect.h),
                };
                radius = lerp(*from_radius, radius);
                opacity = lerp(*from_opacity, opacity);
            }
        }
        if opacity <= 0.01 || rect.w <= 1.0 || rect.h <= 1.0 {
            continue;
        }
        let hot = model.hover == Some(LauncherHit::Entry(slot.result_index));
        let pressed = model.pressed == Some(LauncherHit::Entry(slot.result_index));
        let is_current = slot.item_index == picker.current;
        if is_tiles {
            let open = hot || is_current;
            let frac = if open { 0.34 } else { 0.26 };
            radius = (if open {
                look.rad(28.0 * scale)
            } else {
                look.rad(16.0 * scale)
            })
            .min(rect.w.min(rect.h) * frac);
            let grow = if pressed {
                1.0 - 4.0 / rect.w.max(1.0)
            } else if open {
                1.0 + 6.0 / rect.w.max(1.0)
            } else {
                1.0
            };
            if (grow - 1.0).abs() > f32::EPSILON {
                let w = rect.w * grow;
                let h = rect.h * grow;
                rect = Rect {
                    x: rect.cx() - w * 0.5,
                    y: rect.cy() - h * 0.5,
                    w,
                    h,
                };
            }
            opacity *= if is_current || hot { 1.0 } else { 0.78 };
        } else if pressed {
            let w = rect.w * 0.97;
            let h = rect.h * 0.97;
            rect = Rect {
                x: rect.cx() - w * 0.5,
                y: rect.cy() - h * 0.5,
                w,
                h,
            };
        }
        // Cinematic 3D perspective tilt ONLY when the explicit "3d" style is selected.
        let is_3d = picker.config.style == "3d";
        let is_vertical = picker.config.scroll_axis == "vertical";
        let area = layout.picker_area;
        let (norm_signed, depth_dim) = if is_3d {
            let norm = if is_vertical {
                ((rect.cy() - area.cy()) / (area.h * 0.44).max(1.0))
                    .clamp(-1.5, 1.5)
            } else {
                ((rect.cx() - area.cx()) / (area.w * 0.42).max(1.0))
                    .clamp(-1.5, 1.5)
            };
            let dim = if is_current {
                0.0
            } else {
                (norm.abs() * 0.30).clamp(0.0, 0.54)
            };
            (norm, dim)
        } else {
            (0.0, 0.0)
        };
        if opacity <= 0.01 {
            continue;
        }
        let r = radius.min(rect.w.min(rect.h) * 0.5);
        let clip_rect = if is_vertical { Some(area) } else { None };
        let use_3d_border = is_3d && item.thumb.is_some();
        // Selection ring: flat 2D outset frame for non-3D styles / placeholders;
        // 3D cards render their border analytically in perspective on the card
        // plane so it never drifts out of sync with tilt or Z recession.
        if is_current && !use_3d_border {
            let bw = look.dp(3.0).max(2.5);
            let outer_r = r + bw;
            let rx0 = rect.x - bw;
            let ry0 = rect.y - bw;
            let rw = rect.w + bw * 2.0;
            let rh = rect.h + bw * 2.0;
            let (cx0, cy0, cx1, cy1) = if let Some(c) = clip_rect {
                (rx0.max(c.x), ry0.max(c.y), (rx0 + rw).min(c.right()), (ry0 + rh).min(c.bottom()))
            } else {
                (rx0, ry0, rx0 + rw, ry0 + rh)
            };
            if cx1 > cx0 && cy1 > cy0 {
                let cw = cx1 - cx0;
                let ch = cy1 - cy0;
                scene.round_rect(
                    cx0,
                    cy0,
                    cw,
                    ch,
                    outer_r.min(cw.min(ch) * 0.5),
                    with_alpha(palette.primary, opacity),
                );
            }
        }
        if let Some(asset) = &item.thumb {
            if is_3d {
                let (border_width, border_color) = if is_current {
                    (look.dp(3.0).max(2.5), with_alpha(palette.primary, opacity))
                } else if hot {
                    (look.dp(1.6), with_alpha(palette.on_surface, 0.62 * opacity))
                } else {
                    (0.0, [0.0; 4])
                };
                paint_3d_cover_card_ex(
                    scene,
                    rect,
                    r,
                    Arc::clone(asset),
                    norm_signed,
                    is_vertical,
                    opacity,
                    depth_dim,
                    clip_rect,
                    CoverCardStyle {
                        camera: Some([area.cx(), area.cy()]),
                        border_width,
                        border_color,
                        overlay: [0.0; 4],
                        rim_color: [
                            palette.primary[0] * 0.35 + 0.65,
                            palette.primary[1] * 0.35 + 0.65,
                            palette.primary[2] * 0.35 + 0.65,
                        ],
                        blur_override: None,
                    },
                );
            } else if let Some(c) = clip_rect {
                let vx0 = rect.x.max(c.x);
                let vy0 = rect.y.max(c.y);
                let vx1 = rect.right().min(c.right());
                let vy1 = rect.bottom().min(c.bottom());
                if vx1 > vx0 && vy1 > vy0 {
                    let vw = vx1 - vx0;
                    let vh = vy1 - vy0;
                    let vr = r.min(vw.min(vh) * 0.5);
                    scene.round_rect(
                        vx0,
                        vy0,
                        vw,
                        vh,
                        vr,
                        with_alpha(palette.container_highest, opacity),
                    );
                    scene.image_rounded(vx0, vy0, vw, vh, vr, Arc::clone(asset), opacity);
                    scene.cover_crop_last_image();
                }
            } else {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    r,
                    with_alpha(palette.container_highest, opacity),
                );
                scene.image_rounded(rect.x, rect.y, rect.w, rect.h, r, Arc::clone(asset), opacity);
                scene.cover_crop_last_image();
            }
        } else {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                r,
                with_alpha(palette.container_highest, opacity),
            );
            let icon_size = px(28.0).min(rect.w.min(rect.h) * 0.5);
            if icon_size > 4.0 {
                scene.text_anchored(
                    rect.cx(),
                    icon_vcenter(rect.cy(), icon_size),
                    "wallpaper",
                    icon_size,
                    400,
                    with_alpha(palette.on_surface_variant, 0.72 * opacity),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
        // Hover/press veil: a rect, so it only shows over the placeholder
        // background — over a loaded photo the renderer would cover it
        // with the image anyway (scale feedback above still applies).
        if (hot || pressed) && item.thumb.is_none() {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius.min(rect.w.min(rect.h) * 0.5),
                with_alpha(
                    palette.on_surface,
                    (if pressed { STATE_PRESSED } else { STATE_HOVER }) * opacity,
                ),
            );
        }
        // Applied badge: a filled accent disc (image, so it draws above
        // the photo like Lucid's) with the check glyph over it. Respects
        // both vertical and horizontal edge gradient fades + viewport clip
        // so the checkmark never pops outside faded cards.
        if item.applied {
            let wide = rect.w >= px(70.0);
            let disc_rgb = [
                (palette.primary[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (palette.primary[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (palette.primary[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            ];
            let area = layout.picker_area;
            let badge_edge_fade = |b: Rect| -> f32 {
                let fade_span = if is_vertical {
                    (area.h * 0.16).max(px(28.0))
                } else {
                    (area.w * 0.16).max(px(28.0))
                };
                if is_vertical {
                    if b.bottom() <= area.y || b.y >= area.bottom() {
                        return 0.0;
                    }
                    let top_f = ((b.cy() - area.y) / fade_span).clamp(0.0, 1.0);
                    let bot_f = ((area.bottom() - b.cy()) / fade_span).clamp(0.0, 1.0);
                    top_f.min(bot_f)
                } else {
                    if b.right() <= area.x || b.x >= area.right() {
                        return 0.0;
                    }
                    let left_f = ((b.cx() - area.x) / fade_span).clamp(0.0, 1.0);
                    let right_f = ((area.right() - b.cx()) / fade_span).clamp(0.0, 1.0);
                    left_f.min(right_f)
                }
            };
            if wide {
                let size = if is_tiles {
                    look.dp(22.0)
                } else {
                    look.dp(24.0)
                };
                let inset = if is_tiles { 0.0 } else { look.dp(10.0) };
                let badge = Rect {
                    x: rect.right() - size - inset,
                    y: rect.y + inset,
                    w: size,
                    h: size,
                };
                let badge_alpha = opacity * badge_edge_fade(badge) * (1.0 - depth_dim * 0.55);
                if badge_alpha > 0.01 {
                    scene.image_rounded(
                        badge.x,
                        badge.y,
                        badge.w,
                        badge.h,
                        size * 0.5,
                        accent_disc_asset(disc_rgb),
                        badge_alpha,
                    );
                    let check_size = look.dp(15.0);
                    scene.text_anchored(
                        badge.cx(),
                        icon_vcenter(badge.cy(), check_size),
                        "check",
                        check_size,
                        400,
                        with_alpha(palette.fg_on_fill, badge_alpha),
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
            } else {
                let size = look.dp(8.0);
                let badge = Rect {
                    x: rect.cx() - size * 0.5,
                    y: rect.bottom() - look.dp(8.0) - size,
                    w: size,
                    h: size,
                };
                let badge_alpha = opacity * badge_edge_fade(badge) * (1.0 - depth_dim * 0.55);
                if badge_alpha > 0.01 {
                    scene.image_rounded(
                        badge.x,
                        badge.y,
                        badge.w,
                        badge.h,
                        size * 0.5,
                        accent_disc_asset(disc_rgb),
                        badge_alpha,
                    );
                }
            }
        }
    }

    // Caption for the hovered or selected wallpaper.
    let hovered = match model.hover {
        Some(LauncherHit::Entry(entry)) => picker
            .items
            .iter()
            .position(|item| item.result_index == entry),
        _ => None,
    };
    let index = hovered.unwrap_or(picker.current);
    if let Some(item) = picker.items.get(index) {
        // Lucid caption sizes (fontBody / fontLabel) at ui scale, not the
        // launcher content scale, so they stay legible at 0.8 content scale.
        let size = look.dp(15.0);
        let counter_size = look.dp(12.0);
        let counter = format!("{} / {}", index + 1, picker.items.len());
        let show_pill = picker.config.style == "strip" && item.applied;
        let pill_size = scaled(LABEL_SMALL);
        let pill_w =
            "On the desktop".chars().count() as f32 * pill_size * TEXT_CHAR_WIDTH + px(16.0);
        let gap = px(10.0);
        let area = layout.picker_area;
        let cy = area.bottom() + px(12.0) + launcher_line_height(size) * 0.5;
        let name_w = item.name.chars().count() as f32 * size * TEXT_CHAR_WIDTH;
        // Slack so a name measured at exactly its own width is not
        // float-elided to `chars-2 + …`.
        let name = capped_text(
            &item.name,
            name_w.min((area.w - px(200.0)).max(px(60.0))) * 1.05 + 4.0,
            size,
        );
        let shown_w = name.chars().count() as f32 * size * TEXT_CHAR_WIDTH;
        let counter_w = counter.chars().count() as f32 * counter_size * TEXT_CHAR_WIDTH;
        let mut x = area.cx()
            - (shown_w + gap + if show_pill { pill_w + gap } else { 0.0 } + counter_w) * 0.5;
        scene.text(
            x,
            text_vcenter(cy, size),
            &name,
            size,
            500,
            palette.on_surface,
            FontFamily::Sans,
        );
        x += shown_w + gap;
        if show_pill {
            let h = px(22.0);
            scene.round_rect(x, cy - h * 0.5, pill_w, h, h * 0.5, palette.primary);
            scene.text_anchored(
                x + pill_w * 0.5,
                text_vcenter(cy, pill_size),
                "On the desktop",
                pill_size,
                560,
                palette.fg_on_fill,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            x += pill_w + gap;
        }
        scene.text(
            x,
            text_vcenter(cy, counter_size),
            &counter,
            counter_size,
            420,
            with_alpha(palette.on_surface_variant, 0.88),
            FontFamily::Sans,
        );

        // Scrollbar matches the active scroll axis: vertical on the far right
        // edge of the launcher panel when `scroll_axis == "vertical"`, else
        // horizontal underneath the caption. Geometry is shared with the
        // shell's drag hit-testing via `wallpaper_scrollbar_band*`.
        let count = picker.items.len();
        if count > 1 {
            let frac = anim
                .picker_sb_pos
                .unwrap_or(index as f32 / (count - 1) as f32)
                .clamp(0.0, 1.0);
            if picker.config.scroll_axis == "vertical" {
                let band = wallpaper_scrollbar_band_vertical(area, layout.panel, look);
                let thumb_h = (band.h / count as f32)
                    .clamp(px(WALLPAPER_SCROLLBAR_MIN_THUMB_W), band.h * 0.5);
                let thumb_y = band.y + (band.h - thumb_h) * frac;
                let line_w = px(3.0);
                scene.round_rect(
                    band.cx() - line_w * 0.5,
                    band.y,
                    line_w,
                    band.h,
                    line_w * 0.5,
                    with_alpha(palette.on_surface, 0.20),
                );
                let metrics = glint::widgets::ScrollbarMetrics {
                    track: band,
                    thumb: Rect {
                        x: band.x,
                        y: thumb_y,
                        w: band.w,
                        h: thumb_h,
                    },
                };
                glint::widgets::scrollbar_animated(
                    scene,
                    metrics,
                    &palette.to_tooltip_theme(),
                    anim.picker_sb_hover,
                    anim.picker_sb_press,
                    px(5.0),
                    px(13.0),
                );
            } else {
                let band = wallpaper_scrollbar_band(area.w, area.bottom(), area.x, look);
                let thumb_w = (band.w / count as f32)
                    .clamp(px(WALLPAPER_SCROLLBAR_MIN_THUMB_W), band.w * 0.5);
                let thumb_x = band.x + (band.w - thumb_w) * frac;
                let line_h = px(3.0);
                scene.round_rect(
                    band.x,
                    band.cy() - line_h * 0.5,
                    band.w,
                    line_h,
                    line_h * 0.5,
                    with_alpha(palette.on_surface, 0.20),
                );
                let metrics = glint::widgets::ScrollbarMetrics {
                    track: band,
                    thumb: Rect {
                        x: thumb_x,
                        y: band.y,
                        w: thumb_w,
                        h: band.h,
                    },
                };
                glint::widgets::scrollbar_animated_h(
                    scene,
                    metrics,
                    &palette.to_tooltip_theme(),
                    anim.picker_sb_hover,
                    anim.picker_sb_press,
                    px(5.0),
                    px(13.0),
                );
            }
        }
    }
}

/// Everything below the mode head: search field, results and footer. The
/// scene builders compose this separately from the head so a mode switch
/// can slide/fade the body while the tab row stays put.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_launcher_body(
    scene: &mut Scene,
    palette: &Palette,
    model: &LauncherModel,
    layout: &LauncherLayout,
    anim: &LauncherAnim,
    look: &LookConfig,
) {
    let metrics = LauncherRowMetrics::from_look(look);
    let scale = metrics.scale;
    let px = |value: f32| look.dp(value * scale);
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);

    if let Some(header) = layout.header {
        if layout.scroll_offset > 0.5 {
            scene.round_rect(
                header.x,
                header.y,
                header.w,
                header.h.max(1.0),
                0.5,
                with_alpha(palette.outline_variant, 0.55),
            );
        }
    }

    scene.outlined_round_rect(
        layout.search.x,
        layout.search.y,
        layout.search.w,
        layout.search.h,
        layout.search.h * 0.5,
        1.0,
        palette.with_blur(palette.container_high),
        if model.focused {
            with_alpha(palette.outline_variant, 0.55)
        } else {
            with_alpha(palette.on_surface, 0.07)
        },
    );

    let leading_icon_size = px(24.0);
    if let Some(back) = layout.back {
        let hot = model.hover == Some(LauncherHit::Back);
        let pressed = model.pressed == Some(LauncherHit::Back);
        if hot || pressed {
            scene.round_rect(
                back.x,
                back.y,
                back.w,
                back.h,
                back.h * 0.5,
                with_alpha(
                    palette.on_surface,
                    if pressed { STATE_PRESSED } else { STATE_HOVER },
                ),
            );
        }
        scene.text_anchored(
            back.cx(),
            icon_vcenter(back.cy(), leading_icon_size),
            "arrow_back",
            leading_icon_size,
            400,
            palette.primary,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    } else {
        let leading_icon = if model.mode == LauncherMode::Apps {
            "search"
        } else {
            model.mode.icon()
        };
        scene.text_anchored(
            layout.search.x + px(28.0),
            icon_vcenter(layout.search.cy(), leading_icon_size),
            leading_icon,
            leading_icon_size,
            400,
            palette.primary,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    for (action, rect) in &layout.power_chips {
        let hot = model.hover == Some(LauncherHit::PowerChip(*action));
        let pressed = model.pressed == Some(LauncherHit::PowerChip(*action));
        let armed = model.armed_power == Some(*action) && action.risky();
        if hot || pressed || armed {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                if armed {
                    px(10.0).min(rect.h * 0.5)
                } else {
                    rect.w.min(rect.h) * 0.5
                },
                if armed {
                    palette.error
                } else {
                    with_alpha(
                        palette.on_surface,
                        if pressed { STATE_PRESSED } else { STATE_HOVER },
                    )
                },
            );
        }
        let icon = LAUNCHER_POWER_CHIPS
            .iter()
            .find(|(candidate, _)| candidate == action)
            .map_or(action.icon(), |(_, icon)| *icon);
        let icon_size = px(20.0);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), icon_size),
            icon,
            icon_size,
            400,
            if armed {
                palette.fg_on_fill
            } else if hot || pressed {
                palette.on_surface
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    if let Some(clear) = layout.clear {
        let hot = model.hover == Some(LauncherHit::Clear);
        let pressed = model.pressed == Some(LauncherHit::Clear);
        if hot || pressed {
            scene.round_rect(
                clear.x,
                clear.y,
                clear.w,
                clear.h,
                clear.h * 0.5,
                with_alpha(
                    palette.on_surface,
                    if pressed { STATE_PRESSED } else { STATE_HOVER },
                ),
            );
        }
        let icon_size = px(22.0);
        scene.text_anchored(
            clear.cx(),
            icon_vcenter(clear.cy(), icon_size),
            "close",
            icon_size,
            400,
            if hot || pressed {
                palette.on_surface
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    let (text_x, text_w, query_size) = launcher_search_text_metrics(layout, look);
    let placeholder = model.mode.placeholder();
    let max_w = (text_w - px(12.0)).max(1.0);
    let spec = glint::field::TextFieldSpec {
        text: &model.query,
        cursor: model.query_cursor,
        anchor: model.query_anchor,
        placeholder,
        caret_visible: model.focused && model.caret_visible,
    };
    let colors = glint::field::TextFieldColors {
        text: palette.on_surface,
        placeholder: with_alpha(palette.on_surface_variant, 0.68),
        selection: with_alpha(palette.primary, 0.35),
        caret: palette.primary,
        leading: palette.primary,
        trailing: palette.on_surface_variant,
    };
    glint::field::paint_inline_edit_with_caret(
        scene,
        text_x,
        layout.search.cy(),
        query_size,
        420,
        max_w,
        &spec,
        &colors,
        scaled(18.0),
        scaled(1.5),
        scaled(20.0),
    );

    if model.rows.is_empty() {
        paint_launcher_empty_state(
            scene,
            palette,
            model,
            layout,
            look,
            &metrics,
            anim.loading_t,
        );
    }

    let picker_active = model
        .wallpaper_picker
        .as_ref()
        .is_some_and(|picker| !picker.items.is_empty());
    if picker_active {
        paint_wallpaper_picker(scene, palette, model, layout, anim, look, &metrics);
    }

    // Selection highlight slides between rows as one interruptible spatial
    // spring; render it before all row text and badges.
    let selection_alpha = anim.selection_alpha.clamp(0.0, 1.0);
    if !picker_active && selection_alpha > 0.0005 {
        let h = model
            .selected_entry
            .and_then(|i| {
                layout
                    .row_rects
                    .iter()
                    .find(|(entry, _)| *entry == i)
                    .map(|(_, rect)| rect.h)
            })
            .map_or(layout.row_h, |h| h);
        scene.round_rect(
            layout.search.x,
            anim.selection_y,
            layout.search.w,
            h,
            h * 0.5,
            with_alpha(palette.secondary_container, 0.65 * selection_alpha),
        );
    }

    for row in &model.rows {
        if picker_active || row.header || !row.selectable {
            continue;
        }
        let Some((entry, rect)) = layout
            .row_rects
            .iter()
            .find(|(entry, _)| *entry == row.result_index)
        else {
            continue;
        };
        let hot = model.hover == Some(LauncherHit::Entry(*entry));
        let pressed = model.pressed == Some(LauncherHit::Entry(*entry));
        let layer = anim.layer(*entry).unwrap_or_else(|| {
            if pressed {
                STATE_PRESSED
            } else if hot {
                STATE_HOVER
            } else {
                0.0
            }
        });
        if layer > 0.0005 {
            let radius = if pressed {
                SHAPE_XL
            } else if hot {
                SHAPE_L
            } else {
                SHAPE_S
            };
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius.min(rect.h * 0.5),
                with_alpha(palette.on_surface, layer),
            );
        }
    }

    for row in &model.rows {
        if picker_active {
            continue;
        }
        let Some((_, rect)) = layout
            .row_rects
            .iter()
            .find(|(entry, _)| *entry == row.result_index)
        else {
            continue;
        };
        let enter = anim.clip_enter(row.result_index);
        let mut row_scene = Scene::new([0.0; 4]);
        let outer_scene: &mut Scene = scene;
        let scene: &mut Scene = if enter < 0.999 {
            &mut row_scene
        } else {
            &mut *outer_scene
        };
        if row.header {
            if row.name.is_empty() {
                continue;
            }
            let header_size = scaled(LABEL_LARGE);
            let label_w = row.name.chars().count() as f32 * header_size * TEXT_CHAR_WIDTH;
            let edge = metrics.edge_space;
            scene.text(
                rect.x + edge,
                text_vcenter(rect.cy() - px(1.0), header_size),
                &row.name,
                header_size,
                560,
                palette.primary,
                FontFamily::Sans,
            );
            let line_x = rect.x + edge + label_w + px(12.0);
            scene.round_rect(
                line_x,
                rect.cy() - 0.5,
                (rect.right() - edge - line_x).max(0.0),
                1.0,
                0.5,
                with_alpha(palette.outline_variant, 0.55),
            );
            continue;
        }
        let selected = model.selected_entry == Some(row.result_index);
        if launcher_row_is_calc(row) {
            paint_launcher_calc_row(scene, palette, row, *rect, selected, look, &metrics);
            continue;
        }
        let edge = metrics.edge_space;
        let between = metrics.between_space;
        let lead_slot = metrics.lead_slot;
        let badge_size = lead_slot;
        let badge = Rect {
            x: rect.x + edge,
            y: rect.y + (rect.h - badge_size) * 0.5,
            w: badge_size,
            h: badge_size,
        };
        if let Some(thumb) = &row.thumb {
            // Clipboard image preview: the picture itself fills the badge,
            // rounded and cover-cropped. The selection ring is drawn
            // outset (rects sit below images in the renderer).
            if selected {
                let bw = px(2.0).max(1.5);
                scene.round_rect(
                    badge.x - bw,
                    badge.y - bw,
                    badge.w + bw * 2.0,
                    badge.h + bw * 2.0,
                    badge.h * 0.28 + bw,
                    palette.primary,
                );
            }
            scene.image_rounded(
                badge.x,
                badge.y,
                badge.w,
                badge.h,
                badge.h * 0.28,
                Arc::clone(thumb),
                1.0,
            );
            scene.cover_crop_last_image();
        } else if let Some(icon) = &row.icon {
            let size = (badge_size * 0.88).round().max(1.0);
            scene.image(
                badge.cx() - size * 0.5,
                badge.cy() - size * 0.5,
                size,
                size,
                Arc::clone(icon),
                1.0,
            );
            if look.dock.icon_tint_master && look.dock.launcher_icon_tint {
                let tint = crate::render::paint::dock_icon_tint_color(
                    palette,
                    look.dock.icon_tint_amount,
                );
                scene.tint_last_image(
                    tint,
                    look.dock.icon_tint_amount,
                    look.dock.icon_tint_mono,
                );
            }
        } else if let Some(emoji) = &row.emoji {
            scene.round_rect(
                badge.x,
                badge.y,
                badge.w,
                badge.h,
                badge.h * 0.5,
                palette.container_highest,
            );
            let emoji_size = (lead_slot * 0.6).round().max(1.0);
            scene.text_anchored(
                badge.cx(),
                text_vcenter(badge.cy(), emoji_size),
                emoji,
                emoji_size,
                400,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else if let Some(glyph) = &row.glyph {
            scene.round_rect(
                badge.x,
                badge.y,
                badge.w,
                badge.h,
                badge.h * 0.5,
                palette.container_highest,
            );
            let glyph_size = (lead_slot * 0.58).round().max(1.0);
            scene.text_anchored(
                badge.cx(),
                icon_vcenter(badge.cy(), glyph_size),
                glyph,
                glyph_size,
                400,
                if selected {
                    palette.primary
                } else {
                    palette.on_surface_variant
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
        } else {
            let letter = row
                .name
                .chars()
                .find(|ch| ch.is_alphanumeric())
                .map(|ch| ch.to_uppercase().to_string())
                .unwrap_or_else(|| "•".to_owned());
            scene.round_rect(
                badge.x,
                badge.y,
                badge.w,
                badge.h,
                badge.h * 0.5,
                palette.container_highest,
            );
            let letter_size = (lead_slot * 0.44).round().max(1.0);
            scene.text_anchored(
                badge.cx(),
                text_vcenter(badge.cy(), letter_size),
                letter,
                letter_size,
                560,
                palette.on_surface_variant,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        let has_check = row.trailing.as_deref() == Some("check");
        let hint_text = trailing_action_hint(row.trailing.as_deref()).unwrap_or("Open");
        let show_rm = model.mode == LauncherMode::Clipboard && !row.header && row.selectable;
        let show_action = selected
            && look.launcher.action_hints
            && !has_check
            && !hint_text.is_empty()
            && !row.header
            && row.selectable;
        let check_room = if has_check { px(30.0) } else { 0.0 };
        let rm_room = if show_rm { px(38.0) } else { 0.0 };
        let hint_size = scaled(LABEL_SMALL);
        let hint_icon_size = px(15.0);
        let hint_label_w = hint_text.chars().count() as f32 * hint_size * TEXT_CHAR_WIDTH;
        let action_room = if show_action {
            hint_icon_size + px(5.0) + hint_label_w + px(8.0)
        } else {
            0.0
        };
        let text_x = badge.right() + between;
        let text_w =
            (rect.right() - edge - text_x - check_room - action_room - rm_room).max(px(30.0));
        let name_color = palette.on_surface;
        if show_rm {
            let rm_size = px(30.0);
            let rm = Rect {
                x: rect.right() - px(10.0) - rm_size,
                y: rect.cy() - rm_size * 0.5,
                w: rm_size,
                h: rm_size,
            };
            let rm_hot = model.hover == Some(LauncherHit::EntryRemove(row.result_index));
            let rm_pressed = model.pressed == Some(LauncherHit::EntryRemove(row.result_index));
            if rm_hot || rm_pressed {
                scene.circle(
                    rm.cx(),
                    rm.cy(),
                    rm_size * 0.5,
                    with_alpha(palette.error, if rm_pressed { 0.28 } else { 0.16 }),
                );
            }
            let icon_size = px(18.0);
            scene.text_anchored(
                rm.cx(),
                icon_vcenter(rm.cy(), icon_size),
                "delete",
                icon_size,
                400,
                if rm_hot || rm_pressed {
                    palette.error
                } else {
                    with_alpha(
                        palette.on_surface_variant,
                        if selected { 0.85 } else { 0.52 },
                    )
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        if show_action {
            let right_x = rect.right() - edge - rm_room;
            scene.text_anchored(
                right_x,
                text_vcenter(rect.cy(), hint_size),
                hint_text,
                hint_size,
                560,
                with_alpha(palette.on_surface_variant, 0.88),
                FontFamily::Sans,
                TextAnchor::End,
            );
            scene.text_anchored(
                right_x - hint_label_w - px(5.0) - hint_icon_size * 0.5,
                icon_vcenter(rect.cy(), hint_icon_size),
                "keyboard_return",
                hint_icon_size,
                600,
                with_alpha(palette.on_surface_variant, 0.85),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            // Material Symbols Rounded at a bolder weight: the thin
            // 400-weight glyph read as a stray unicode arrow.
            if let Some(last) = scene.texts.last_mut() {
                last.icon_variant = glint::icons::IconVariant::Rounded;
            }
        }
        let has_comment = !row.comment.is_empty();
        let name_size = scaled(BODY_LARGE);
        let comment_size = scaled(BODY_MEDIUM);
        if has_comment {
            let gap = px(2.0);
            let total = launcher_line_height(name_size) + gap + launcher_line_height(comment_size);
            let top = rect.cy() - total * 0.5;
            scene.text(
                text_x,
                top,
                capped_text(&row.name, text_w, name_size),
                name_size,
                420,
                name_color,
                FontFamily::Sans,
            );
            scene.text(
                text_x,
                top + launcher_line_height(name_size) + gap,
                capped_text(&row.comment, text_w, comment_size),
                comment_size,
                420,
                if selected {
                    with_alpha(palette.on_surface_variant, 0.85)
                } else {
                    palette.on_surface_variant
                },
                FontFamily::Sans,
            );
        } else {
            scene.text(
                text_x,
                text_vcenter(rect.cy(), name_size),
                capped_text(&row.name, text_w, name_size),
                name_size,
                420,
                name_color,
                FontFamily::Sans,
            );
        }
        if has_check {
            let check_size = px(20.0);
            scene.text_anchored(
                rect.right() - edge,
                icon_vcenter(rect.cy(), check_size),
                "check",
                check_size,
                400,
                palette.primary,
                FontFamily::Icons,
                TextAnchor::End,
            );
        }
        if enter < 0.999 {
            outer_scene.append_transformed(&row_scene, (0.0, -(1.0 - enter) * px(12.0)), enter);
        }
    }

    if let Some(bars) = layout.scrollbar {
        scene.round_rect(
            bars.thumb.x,
            bars.thumb.y,
            bars.thumb.w,
            bars.thumb.h,
            bars.thumb.w * 0.5,
            with_alpha(palette.on_surface, 0.22),
        );
    }

    // Errors still surface in the footer; the keyboard-note hints
    // that used to sit at the bottom-left on every mode are gone.
    if let Some(error) = &model.error {
        let footer_size = scaled(LABEL_SMALL);
        scene.text(
            layout.footer.x + px(2.0),
            text_vcenter(layout.footer.cy(), footer_size),
            capped_text(error, layout.footer.w, footer_size),
            footer_size,
            560,
            palette.error,
            FontFamily::Sans,
        );
    }
}
