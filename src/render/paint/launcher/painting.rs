// SPDX-License-Identifier: LicenseRef-Unknown
//! Low-level launcher painting: mode bar, empty state, calc rows and content.

use super::*;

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
    let glyph = px(20.0);
    let label_size = scaled(LABEL_LARGE);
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
                if home_pressed { STATE_PRESSED } else { STATE_HOVER },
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

    let leading_pad = px(12.0);
    let label_gap = px(7.0);
    for (mode, rect) in &layout.mode_tabs {
        let on = *mode == model.mode;
        let hot = model.hover == Some(LauncherHit::Mode(*mode));
        let pressed = model.pressed == Some(LauncherHit::Mode(*mode));
        if on {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, palette.primary);
        } else if hot || pressed {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_alpha(
                    palette.on_surface,
                    if pressed { STATE_PRESSED } else { STATE_HOVER },
                ),
            );
        }
        let content = if on {
            palette.fg_on_fill
        } else {
            palette.on_surface_variant
        };
        let icon_cx = if on {
            rect.x + leading_pad + glyph * 0.5
        } else {
            rect.cx()
        };
        scene.text_anchored(
            icon_cx,
            text_vcenter(rect.cy(), glyph),
            mode.icon(),
            glyph,
            if on { 500 } else { 400 },
            content,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if on {
            scene.text(
                rect.x + leading_pad + glyph + label_gap,
                text_vcenter(rect.cy(), label_size),
                mode.label(),
                label_size,
                560,
                content,
                FontFamily::Sans,
            );
        }
    }

    if model.total_matches > 0 {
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
        scene.text_anchored(
            bar.right() - px(6.0),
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
        (capped_text(label, px(80.0), scaled(TITLE_MEDIUM)), false)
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
            .map(|hint| capped_text(hint, px(84.0), scaled(BODY_MEDIUM)))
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
        text_vcenter(icon_box.cy(), icon_glyph_size),
        if is_error { "error" } else { "search" },
        icon_glyph_size,
        400,
        if is_error { palette.error } else { palette.primary },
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
        text_vcenter(copy_y + icon_size * 0.5, icon_size),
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

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_launcher_content(
    scene: &mut Scene,
    palette: &Palette,
    model: &LauncherModel,
    layout: &LauncherLayout,
    anim: &LauncherAnim,
    look: &LookConfig,
) {
    paint_launcher_mode_bar(scene, palette, model, layout, look);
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
            text_vcenter(back.cy(), leading_icon_size),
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
            text_vcenter(layout.search.cy(), leading_icon_size),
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
            text_vcenter(rect.cy(), icon_size),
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
            text_vcenter(clear.cy(), icon_size),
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

    let text_x = layout.search.x + px(50.0);
    let trailing_w = if let Some((_, first_chip)) = layout.power_chips.first() {
        (layout.search.right() - first_chip.x + px(4.0)).max(0.0)
    } else if layout.clear.is_some() {
        px(48.0)
    } else {
        0.0
    };
    let text_w = (layout.search.right() - text_x - px(18.0) - trailing_w).max(20.0);
    // Keep 16px base size here: the caret geometry contract is tested against it.
    let query_size = scaled(16.0);
    let placeholder = model.mode.placeholder();
    let (shown, is_placeholder) = if model.query.is_empty() {
        (placeholder.to_owned(), true)
    } else {
        (capped_text(&model.query, text_w - px(12.0), query_size), false)
    };
    scene.text(
        text_x,
        text_vcenter(layout.search.cy(), query_size),
        &shown,
        query_size,
        420,
        if is_placeholder {
            with_alpha(palette.on_surface_variant, 0.68)
        } else {
            palette.on_surface
        },
        FontFamily::Sans,
    );
    if model.focused {
        let caret_x = if is_placeholder {
            text_x
        } else {
            (text_x + shown.chars().count() as f32 * query_size * TEXT_CHAR_WIDTH)
                .min(text_x + text_w - px(12.0))
        };
        scene.round_rect(
            caret_x + scaled(1.0),
            layout.search.cy() - scaled(9.0),
            scaled(1.5),
            scaled(18.0),
            scaled(0.75),
            palette.primary,
        );
    }

    if model.rows.is_empty() {
        paint_launcher_empty_state(scene, palette, model, layout, look, &metrics, anim.loading_t);
    }

    // Selection highlight slides between rows as one interruptible spatial
    // spring; render it before all row text and badges.
    let selection_alpha = anim.selection_alpha.clamp(0.0, 1.0);
    if selection_alpha > 0.0005 {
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
        if row.header || !row.selectable {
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
        let Some((_, rect)) = layout
            .row_rects
            .iter()
            .find(|(entry, _)| *entry == row.result_index)
        else {
            continue;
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
        if let Some(icon) = &row.icon {
            let size = (badge_size * 0.88).round().max(1.0);
            scene.image(
                badge.cx() - size * 0.5,
                badge.cy() - size * 0.5,
                size,
                size,
                Arc::clone(icon),
                1.0,
            );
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
                text_vcenter(badge.cy(), glyph_size),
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
        let show_action = selected
            && look.launcher.action_hints
            && !has_check
            && !hint_text.is_empty()
            && !row.header
            && row.selectable;
        let check_room = if has_check { px(30.0) } else { 0.0 };
        let hint_size = scaled(LABEL_SMALL);
        let hint_icon_size = px(15.0);
        let hint_label_w = hint_text.chars().count() as f32 * hint_size * TEXT_CHAR_WIDTH;
        let action_room = if show_action {
            hint_icon_size + px(5.0) + hint_label_w + px(8.0)
        } else {
            0.0
        };
        let text_x = badge.right() + between;
        let text_w = (rect.right() - edge - text_x - check_room - action_room).max(px(30.0));
        let name_color = palette.on_surface;
        if show_action {
            let right_x = rect.right() - edge;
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
                text_vcenter(rect.cy(), hint_icon_size),
                "keyboard_return",
                hint_icon_size,
                400,
                with_alpha(palette.on_surface_variant, 0.85),
                FontFamily::Icons,
                TextAnchor::Center,
            );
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
                text_vcenter(rect.cy(), check_size),
                "check",
                check_size,
                400,
                palette.primary,
                FontFamily::Icons,
                TextAnchor::End,
            );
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

    let footer_text = if let Some(error) = &model.error {
        error.clone()
    } else if model.mode == LauncherMode::Apps && model.loading && !model.rows.is_empty() {
        "Up/Down navigate · Enter open · Esc close · Refreshing apps…".to_owned()
    } else if model.total_matches > 0 {
        format!(
            "{} result{} · Up/Down navigate · Enter open · Esc close",
            model.total_matches,
            if model.total_matches == 1 { "" } else { "s" }
        )
    } else {
        "Up/Down navigate · Enter open · Esc close".to_owned()
    };
    let footer_size = scaled(LABEL_SMALL);
    scene.text(
        layout.footer.x + px(2.0),
        text_vcenter(layout.footer.cy(), footer_size),
        capped_text(&footer_text, layout.footer.w, footer_size),
        footer_size,
        560,
        if model.error.is_some() {
            palette.error
        } else {
            with_alpha(palette.on_surface_variant, 0.72)
        },
        FontFamily::Sans,
    );
}
