// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the desktop sheets: the widget options sheet, the widget
//! panel (gallery, placed list, layouts), the empty-desktop menu, the
//! immersive toolbar, plus the edit shade, panel dim, marquee box and
//! gallery drag ghost. Geometry comes from `desktop.rs` layouts so paint
//! and hit-testing always agree. Known simplifications vs Lucid: switch
//! thumbs snap instead of springing, menu/panel fades do not grow or
//! scale the sheet (no per-item clip in the scene), and marks are rounded
//! rects rather than cookie shapes.

#![allow(dead_code)]

use super::desktop::{
    builtin_preset, desktop_layout, menu_layout, panel_layout, toolbar_layout, MenuHit, PanelHit,
    PanelState, PanelTab, ToolbarTool,
};
use super::WidgetAdapter;
use crate::render::paint::Rect;
use bwliss_shell::look::LookConfig;
use bwliss_shell::render::{
    icon_vcenter, text_vcenter, FontFamily, Scene, TextAnchor as SceneTextAnchor,
};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widget_paint::{
    fit_text, paint_preview_with_layout, DrawItem, PaintContext, Rgba,
};
use bwliss_shell::widgets::{
    OptionValue, Tone, WidgetBoard, WidgetData, WidgetInstance, WidgetKind, WidgetLayout,
    DESIGN_RADIUS_XL,
};

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], color[3] * alpha]
}

fn dp(scale: f32, px: f32) -> f32 {
    (px * scale).round()
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

fn text(
    scene: &mut Scene,
    x: f32,
    y_center: f32,
    value: &str,
    size: f32,
    weight: u16,
    color: Rgba,
    anchor: SceneTextAnchor,
) {
    scene.text_anchored(
        x,
        text_vcenter(y_center, size),
        value,
        size,
        weight,
        color,
        FontFamily::Sans,
        anchor,
    );
}

fn icon(scene: &mut Scene, cx: f32, cy: f32, size: f32, name: &str, color: Rgba, filled: bool) {
    scene.text_anchored(
        cx,
        icon_vcenter(cy, size),
        name,
        size,
        400,
        color,
        FontFamily::Icons,
        SceneTextAnchor::Center,
    );
    if filled {
        if let Some(last) = scene.texts.last_mut() {
            last.symbol_filled = true;
        }
    }
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32, alpha: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) / 255.0,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) / 255.0,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) / 255.0,
        alpha,
    ]
}

fn paint_switch(scene: &mut Scene, rect: Rect, progress: f32, alpha: f32, theme: &ThemePalette) {
    glint::widgets::switch_styled(
        scene,
        rect,
        progress >= 0.5,
        progress,
        theme,
        glint::widgets::ControlState::default(),
        &glint::widgets::SwitchStyle {
            alpha,
            on_thumb_scale: 1.2,
            ..Default::default()
        },
    );
}

fn paint_button_group(
    scene: &mut Scene,
    rects: &[(Rect, String, bool)],
    selected_pos: f32,
    alpha: f32,
    theme: &ThemePalette,
    scale: f32,
) {
    let size = dp(scale, 12.0).max(9.0);
    glint::controls::paint_sliding_segment_group(
        scene,
        rects,
        selected_pos,
        alpha,
        theme,
        size,
        size,
    );
}

fn paint_tonal_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: Option<&str>,
    label: &str,
    danger: bool,
    disabled: bool,
    alpha: f32,
    theme: &ThemePalette,
    scale: f32,
) {
    let fade = if disabled { 0.38 } else { 1.0 };
    let (fill, ink) = if danger {
        (
            rgba(theme.error_container, alpha * fade),
            rgba(theme.on_error_container, alpha * fade),
        )
    } else {
        (
            rgba(theme.secondary_container, alpha * fade),
            rgba(theme.on_secondary_container, alpha * fade),
        )
    };
    glint::widgets::label_button(
        scene,
        rect,
        glyph,
        label,
        fill,
        ink,
        dp(scale, 13.0).max(9.0),
        600,
        dp(scale, 18.0).max(10.0),
        1.0,
    );
}

fn paint_icon_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    checked: bool,
    alpha: f32,
    theme: &ThemePalette,
    scale: f32,
) {
    glint::widgets::icon_tile_button(
        scene,
        rect,
        glyph,
        checked,
        alpha,
        rgba(theme.primary_container, 1.0),
        rgba(theme.surface_container_highest, 1.0),
        rgba(theme.on_primary_container, 1.0),
        rgba(theme.on_surface_variant, 1.0),
        dp(scale, 18.0).max(10.0),
    );
}

fn mark(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    pinned: bool,
    alpha: f32,
    theme: &ThemePalette,
    scale: f32,
) {
    let fill = if pinned {
        rgba(theme.surface_container_highest, alpha)
    } else {
        rgba(theme.primary_container, alpha)
    };
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.w * 0.32, fill);
    let ink = if pinned {
        rgba(theme.on_surface_variant, alpha)
    } else {
        rgba(theme.on_primary_container, alpha)
    };
    icon(scene, rect.cx(), rect.cy(), rect.w * 0.48, glyph, ink, true);
    let _ = scale;
}

fn scale_item_alpha(item: &DrawItem, factor: f32) -> DrawItem {
    let mul = |color: Rgba| -> Rgba { [color[0], color[1], color[2], color[3] * factor] };
    match item {
        DrawItem::Rect {
            x,
            y,
            w,
            h,
            radii,
            fill,
            border,
        } => DrawItem::Rect {
            x: *x,
            y: *y,
            w: *w,
            h: *h,
            radii: *radii,
            fill: mul(*fill),
            border: border.map(|(width, color)| (width, mul(color))),
        },
        DrawItem::TileFill {
            bounds,
            radius,
            fraction,
            fill,
        } => DrawItem::TileFill {
            bounds: *bounds,
            radius: *radius,
            fraction: *fraction,
            fill: mul(*fill),
        },
        DrawItem::LoadingIndicator {
            cx,
            cy,
            size,
            t,
            color,
            container,
        } => DrawItem::LoadingIndicator {
            cx: *cx,
            cy: *cy,
            size: *size,
            t: *t,
            color: mul(*color),
            container: container.map(mul),
        },
        DrawItem::Checkbox {
            cx,
            cy,
            size,
            state,
            accent,
            on_accent,
            outline,
        } => DrawItem::Checkbox {
            cx: *cx,
            cy: *cy,
            size: *size,
            state: *state,
            accent: mul(*accent),
            on_accent: mul(*on_accent),
            outline: mul(*outline),
        },
        DrawItem::Text {
            x,
            y,
            text,
            size,
            weight,
            color,
            anchor,
            max_width,
            shadow_text,
            tabular,
            tracking_em,
            glow,
        } => DrawItem::Text {
            x: *x,
            y: *y,
            text: text.clone(),
            size: *size,
            weight: *weight,
            color: mul(*color),
            anchor: *anchor,
            max_width: *max_width,
            shadow_text: *shadow_text,
            tabular: *tabular,
            tracking_em: *tracking_em,
            glow: glow.map(|glow| glint::render::TextGlow {
                color: mul(glow.color),
                radius: glow.radius,
                intensity: glow.intensity,
            }),
        },
        DrawItem::Icon {
            name,
            x,
            y,
            size,
            color,
            alpha,
        } => DrawItem::Icon {
            name,
            x: *x,
            y: *y,
            size: *size,
            color: *color,
            alpha: alpha * factor,
        },
        DrawItem::Image {
            x,
            y,
            w,
            h,
            source,
            shape,
            corner,
            alpha,
        } => DrawItem::Image {
            x: *x,
            y: *y,
            w: *w,
            h: *h,
            source: source.clone(),
            shape: shape.clone(),
            corner: *corner,
            alpha: alpha * factor,
        },
        DrawItem::MorphImage {
            x,
            y,
            w,
            h,
            source,
            shape_from,
            shape_to,
            morph,
            alpha,
        } => DrawItem::MorphImage {
            x: *x,
            y: *y,
            w: *w,
            h: *h,
            source: source.clone(),
            shape_from: shape_from.clone(),
            shape_to: shape_to.clone(),
            morph: *morph,
            alpha: alpha * factor,
        },
        DrawItem::Polygon {
            points,
            fill,
            fallback,
        } => DrawItem::Polygon {
            points: points.clone(),
            fill: mul(*fill),
            fallback: fallback
                .as_ref()
                .map(|item| Box::new(scale_item_alpha(item, factor))),
        },
        DrawItem::Polyline {
            points,
            width,
            color,
            closed,
            fill,
            fallback,
        } => DrawItem::Polyline {
            points: points.clone(),
            width: *width,
            color: mul(*color),
            closed: *closed,
            fill: fill.map(mul),
            fallback: fallback
                .as_ref()
                .map(|item| Box::new(scale_item_alpha(item, factor))),
        },
    }
}

fn item_outside(item: &DrawItem, thumb: Rect) -> bool {
    let inflated = Rect {
        x: thumb.x - 2.0,
        y: thumb.y - 2.0,
        w: thumb.w + 4.0,
        h: thumb.h + 4.0,
    };
    match item {
        DrawItem::Rect { x, y, w, h, .. } => !intersects(
            Rect {
                x: *x,
                y: *y,
                w: *w,
                h: *h,
            },
            inflated,
        ),
        DrawItem::TileFill { bounds, .. } => !intersects(
            Rect {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
            },
            inflated,
        ),
        DrawItem::Image { x, y, w, h, .. } | DrawItem::MorphImage { x, y, w, h, .. } => {
            !intersects(
                Rect {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                },
                inflated,
            )
        }
        DrawItem::Icon { x, y, size, .. } => !intersects(
            Rect {
                x: *x,
                y: *y,
                w: *size,
                h: *size,
            },
            inflated,
        ),
        DrawItem::Text { x, y, size, .. } => {
            *x < inflated.x - 4.0
                || *x > inflated.right() + 4.0
                || *y > inflated.bottom() + 4.0
                || *y + size < inflated.y - 4.0
        }
        DrawItem::LoadingIndicator { cx, cy, size, .. } => !intersects(
            Rect {
                x: cx - size * 0.5,
                y: cy - size * 0.5,
                w: *size,
                h: *size,
            },
            inflated,
        ),
        _ => false,
    }
}

/// Paints a live miniature of `inst` fitted into `thumb` (Lucid
/// WidgetPreview): the real painter at natural size, scaled to fit.
#[allow(clippy::too_many_arguments)]
fn paint_preview(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    theme: &ThemePalette,
    data: &WidgetData,
    look: &LookConfig,
    laid_scale: f32,
    surface_alpha: f32,
    inst: &WidgetInstance,
    thumb: Rect,
    alpha: f32,
) {
    if thumb.w <= 1.0 || thumb.h <= 1.0 || alpha <= 0.01 {
        return;
    }
    let ss = if inst.kind.is_resizable_variant(&inst.variant) {
        1.0
    } else {
        laid_scale
    };
    let body_w = (inst.bw * ss).round().max(1.0);
    let body_h = (inst.bh * ss).round().max(1.0);
    let fit = (thumb.w / body_w).min(thumb.h / body_h).min(1.0);
    let fit = if fit.is_finite() && fit > 0.0 {
        fit
    } else {
        0.01
    };
    let w = body_w * fit;
    let h = body_h * fit;
    let layout = WidgetLayout {
        uid: inst.uid.clone(),
        kind: inst.kind,
        variant: inst.variant.clone(),
        x: thumb.x + (thumb.w - w) * 0.5,
        y: thumb.y + (thumb.h - h) * 0.5,
        w,
        h,
        body_w,
        body_h,
        zoom: 1.0,
        screen_scale: fit,
        z_order: inst.z_order,
        screen_name: inst.screen_name.clone(),
        radius: (DESIGN_RADIUS_XL * fit).clamp(0.0, w.min(h) * 0.5),
        bare: inst.kind.bare_variant(&inst.variant),
    };
    // Live-enough data: a silent visualiser must still draw its bars.
    let mut preview_data = data.clone();
    preview_data.visualiser.active = true;
    preview_data.visualiser.fresh = true;
    if preview_data.visualiser.levels.is_empty() {
        preview_data.visualiser.levels = (0..48)
            .map(|index| {
                let t = index as f32 / 48.0;
                0.35 + 0.4 * (t * 12.0).sin().abs() * (0.5 + 0.5 * (t * 5.0).cos().abs())
            })
            .collect();
    }
    let mut ctx = PaintContext::new(theme, &preview_data, 1920.0, 1080.0);
    ctx.surface_alpha = surface_alpha;
    ctx.corner_scale = look.corner_scale.clamp(0.0, 1.5);
    ctx.surface_tint = look.surface_tint;
    ctx.pill_darkness = look.surface_darkness;
    ctx.accent_punch = look.accent_punch;
    let resolved = bwliss_shell::typography::resolve_sans_family(&look.font_family, true);
    ctx.shadow_text_flex = bwliss_shell::typography::is_flex_family(&resolved, true);
    ctx.loading_t = adapter.loading_t;
    let list = paint_preview_with_layout(inst, &layout, laid_scale, &ctx);
    if !list.visible {
        return;
    }
    let media_fallback = (inst.kind == WidgetKind::Media).then_some(adapter.fallback_ink);
    for item in &list.items {
        if item_outside(item, thumb) {
            continue;
        }
        let scaled = scale_item_alpha(item, alpha);
        adapter.push_item(
            scene,
            &scaled,
            f32::NAN,
            f32::NAN,
            0,
            inst.kind == WidgetKind::Fetch && inst.variant == "terminal",
            media_fallback,
        );
    }
}

fn preview_instance(
    base: &WidgetInstance,
    kind: WidgetKind,
    variant: &str,
    laid_scale: f32,
) -> WidgetInstance {
    let mut inst = base.clone();
    inst.kind = kind;
    inst.variant = variant.to_string();
    let (bw, bh) = kind.fresh_size(variant, laid_scale);
    inst.bw = bw;
    inst.bh = bh;
    inst.zoom = 1.0;
    inst.wx = 0.0;
    inst.wy = 0.0;
    inst
}

/// Full-screen edit shade (Lucid Desktop shade): scrim at 34% on light
/// schemes, 50% on dark, eased by the input shade reveal.
pub fn paint_shade(scene: &mut Scene, theme: &ThemePalette, shade_value: f32, w: f32, h: f32) {
    let alpha = shade_value.clamp(0.0, 1.0) * 0.5;
    glint::views::paint_scrim(scene, Rect::new(0.0, 0.0, w, h), theme, alpha, 0.80);
}

/// Dim behind the widget panel sheet while it is up.
pub fn paint_panel_dim(
    scene: &mut Scene,
    theme: &ThemePalette,
    reveal: f32,
    blurred: bool,
    w: f32,
    h: f32,
) {
    if reveal <= 0.01 {
        return;
    }
    let alpha = reveal.clamp(0.0, 1.0) * if blurred { 0.3 } else { 0.5 };
    glint::views::paint_scrim(scene, Rect::new(0.0, 0.0, w, h), theme, alpha, 0.80);
}

/// Live marquee box: translucent accent fill, solid square edge.
pub fn paint_marquee(scene: &mut Scene, theme: &ThemePalette, rect: (f32, f32, f32, f32)) {
    let (x, y, w, h) = rect;
    glint::views::paint_selection_band(scene, Rect::new(x, y, w, h), theme);
}

/// The options sheet for the card whose menu is open (Lucid WidgetMenu).
#[allow(clippy::too_many_arguments)]
pub fn paint_menu(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    data: &WidgetData,
    theme: &ThemePalette,
    look: &LookConfig,
    w: f32,
    h: f32,
    screens: &[String],
    primary: &str,
    surface_alpha: f32,
) {
    let scale = adapter.input.scale();
    let Some(menu) = adapter.input.menu.clone() else {
        return;
    };
    let reveal = menu.reveal.value.clamp(0.0, 1.0);
    if reveal <= 0.01 && !menu.open {
        return;
    }
    let Some(inst) = board.instance(&menu.uid).cloned() else {
        return;
    };
    let layout = menu_layout(
        &inst,
        menu.anchor,
        w,
        h,
        scale,
        screens,
        primary,
        reveal,
        menu.scroll,
    );
    let card = layout.card;
    let opacity = (reveal * 1.6).min(1.0);
    let a = |base: f32| base * opacity;
    let sheet_alpha = surface_alpha.clamp(0.76, 0.92);
    scene.outlined_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        layout.radius,
        1.0,
        rgba(theme.surface_container, a(sheet_alpha)),
        rgba(theme.outline_variant, a(0.45)),
    );
    let body_x = card.x + layout.pad;
    let visible = |rect: Rect| intersects(rect, card);

    // Header: mark, name + face, lock and close.
    let mark_rect = Rect {
        x: body_x,
        y: layout.header_y,
        w: dp(scale, 42.0),
        h: dp(scale, 42.0),
    };
    if visible(mark_rect) {
        mark(
            scene,
            mark_rect,
            inst.kind.glyph(),
            false,
            a(1.0),
            theme,
            scale,
        );
        let text_x = mark_rect.right() + dp(scale, 12.0);
        let text_w = layout.lock_btn.x - text_x - dp(scale, 6.0);
        let type_name = fit_text(
            inst.kind.display_name(),
            dp(scale, 16.0).max(10.0),
            620,
            text_w.max(dp(scale, 40.0)),
        );
        text(
            scene,
            text_x,
            layout.header_y + dp(scale, 44.0) * 0.36,
            &type_name,
            dp(scale, 16.0).max(10.0),
            620,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        let variant_name = inst.kind.variant_info(&inst.variant).name.to_string();
        let sub = if inst.pinned {
            format!("{variant_name}  ·  locked")
        } else {
            variant_name
        };
        let sub = fit_text(
            &sub,
            dp(scale, 12.0).max(9.0),
            400,
            text_w.max(dp(scale, 40.0)),
        );
        text(
            scene,
            text_x,
            layout.header_y + dp(scale, 44.0) * 0.72,
            &sub,
            dp(scale, 12.0).max(9.0),
            400,
            rgba(theme.on_surface_variant, a(1.0)),
            SceneTextAnchor::Start,
        );
        paint_icon_button(
            scene,
            layout.lock_btn,
            "keep",
            inst.pinned,
            a(1.0),
            theme,
            scale,
        );
        paint_icon_button(
            scene,
            layout.close_btn,
            "close",
            false,
            a(1.0),
            theme,
            scale,
        );
    }

    // Style faces.
    for (id, rect, on) in &layout.style_tiles {
        if !visible(*rect) {
            continue;
        }
        let hovered = menu.hover == Some(MenuHit::Variant(id.clone()));
        let thumb_h = rect.h - dp(scale, 24.0);
        let thumb = Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: thumb_h,
        };
        let radius = if *on {
            dp(scale, 14.0)
        } else {
            dp(scale, 18.0)
        };
        if *on {
            scene.outlined_round_rect(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                radius,
                2.0,
                rgba(theme.primary, a(0.14)),
                rgba(theme.primary, a(1.0)),
            );
        } else {
            scene.round_rect(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                radius,
                rgba(theme.surface_container_high, a(surface_alpha)),
            );
        }
        if hovered {
            scene.round_rect(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                radius,
                rgba(theme.on_surface, a(0.08)),
            );
        }
        let face = preview_instance(&inst, inst.kind, id, board.laid_scale);
        let inset = dp(scale, 6.0);
        paint_preview(
            adapter,
            scene,
            theme,
            data,
            look,
            board.laid_scale,
            surface_alpha,
            &face,
            Rect {
                x: thumb.x + inset,
                y: thumb.y + inset,
                w: thumb.w - inset * 2.0,
                h: thumb.h - inset * 2.0,
            },
            a(1.0),
        );
        if *on {
            let badge_r = dp(scale, 9.0);
            let bx = thumb.right() - dp(scale, 4.0) - badge_r;
            let by = thumb.y + dp(scale, 4.0) + badge_r;
            scene.circle(bx, by, badge_r, rgba(theme.primary, a(1.0)));
            icon(
                scene,
                bx,
                by,
                dp(scale, 13.0).max(8.0),
                "check",
                rgba(theme.on_primary, a(1.0)),
                true,
            );
        }
        text(
            scene,
            rect.cx(),
            thumb.bottom() + dp(scale, 12.0),
            inst.kind.variant_info(id).name,
            dp(scale, 12.0).max(9.0),
            500,
            rgba(
                if *on {
                    theme.primary
                } else {
                    theme.on_surface_variant
                },
                a(1.0),
            ),
            SceneTextAnchor::Center,
        );
    }

    // Colour swatches.
    if !layout.tones.is_empty() {
        let tone_now = inst.opts.tone;
        for (tone, rect) in &layout.tones {
            if !visible(*rect) {
                continue;
            }
            let on = *tone == tone_now;
            let (fill, dot) = match tone {
                Tone::Auto => (theme.surface_container_highest, theme.primary),
                Tone::Surface => (theme.surface_container, theme.on_surface),
                Tone::Primary => (theme.primary_container, theme.primary),
                Tone::Secondary => (theme.secondary_container, theme.secondary),
                Tone::Tertiary => (theme.tertiary_container, theme.tertiary),
            };
            let d = dp(scale, 38.0);
            let cx = rect.cx();
            let cy = rect.y + dp(scale, 22.0);
            if on {
                scene.circle(cx, cy, dp(scale, 22.0), [0.0, 0.0, 0.0, 0.0]);
                scene.outlined_round_rect(
                    cx - dp(scale, 22.0),
                    cy - dp(scale, 22.0),
                    dp(scale, 44.0),
                    dp(scale, 44.0),
                    dp(scale, 22.0),
                    2.0,
                    [0.0, 0.0, 0.0, 0.0],
                    rgba(theme.primary, a(1.0)),
                );
            }
            let sw = if on { dp(scale, 34.0) } else { d };
            let sw_radius = if on { dp(scale, 12.0) } else { sw * 0.5 };
            if *tone == Tone::Surface {
                scene.outlined_round_rect(
                    cx - sw * 0.5,
                    cy - sw * 0.5,
                    sw,
                    sw,
                    sw_radius,
                    1.0,
                    rgba(fill, a(surface_alpha)),
                    rgba(theme.on_surface, a(0.22)),
                );
            } else {
                scene.round_rect(
                    cx - sw * 0.5,
                    cy - sw * 0.5,
                    sw,
                    sw,
                    sw_radius,
                    rgba(fill, a(surface_alpha)),
                );
            }
            if *tone == Tone::Auto {
                icon(
                    scene,
                    cx,
                    cy,
                    dp(scale, 18.0).max(10.0),
                    "auto_awesome",
                    rgba(dot, a(1.0)),
                    true,
                );
            } else {
                scene.circle(cx, cy, dp(scale, 6.0), rgba(dot, a(1.0)));
            }
            let label = tone.as_str();
            let label = match label {
                "auto" => "Auto",
                "surface" => "Surface",
                "primary" => "Primary",
                "secondary" => "Secondary",
                _ => "Tertiary",
            };
            text(
                scene,
                cx,
                rect.y + dp(scale, 44.0) + dp(scale, 4.0) + dp(scale, 7.0),
                label,
                dp(scale, 11.0).max(8.0),
                500,
                rgba(
                    if on {
                        theme.primary
                    } else {
                        theme.on_surface_variant
                    },
                    a(1.0),
                ),
                SceneTextAnchor::Center,
            );
        }
    }

    // Size.
    if layout.resizable {
        if let Some(note) = layout.size_note {
            if visible(note) {
                let laid = board.laid_scale;
                let body_w = layout_screen_body(&inst, laid);
                let label = format!(
                    "{} × {}  ·  drag any edge",
                    body_w.0.round() as i32,
                    body_w.1.round() as i32
                );
                text(
                    scene,
                    note.x + dp(scale, 4.0),
                    note.cy(),
                    &label,
                    dp(scale, 12.0).max(9.0),
                    400,
                    rgba(theme.on_surface_variant, a(1.0)),
                    SceneTextAnchor::Start,
                );
            }
        }
        if let Some(rect) = layout.full_width {
            if visible(rect) {
                paint_tonal_button(
                    scene,
                    rect,
                    Some("width_full"),
                    "Full width",
                    false,
                    false,
                    a(1.0),
                    theme,
                    scale,
                );
            }
        }
        if let Some(rect) = layout.reset_size {
            if visible(rect) {
                paint_tonal_button(
                    scene,
                    rect,
                    Some("restart_alt"),
                    "Reset",
                    false,
                    false,
                    a(1.0),
                    theme,
                    scale,
                );
            }
        }
    } else if !layout.zoom_buttons.is_empty() {
        let segments: Vec<(Rect, String, bool)> = layout
            .zoom_buttons
            .iter()
            .map(|(zoom, rect)| {
                let label = match zoom {
                    z if (*z - 0.75).abs() < 0.01 => "S",
                    z if (*z - 1.0).abs() < 0.01 => "M",
                    z if (*z - 1.25).abs() < 0.01 => "L",
                    _ => "XL",
                };
                (*rect, label.to_string(), (inst.zoom - *zoom).abs() < 0.01)
            })
            .collect();
        let sel = segments.iter().position(|(_, _, on)| *on).unwrap_or(0) as f32;
        let pos = adapter
            .input
            .control_spring(format!("menu:{}:zoom", inst.uid), sel);
        paint_button_group(scene, &segments, pos, a(1.0), theme, scale);
    }

    // Bool options as one grouped switch list.
    for (index, (key, row, switch)) in layout.bools.iter().enumerate() {
        if !visible(*row) {
            continue;
        }
        let first = index == 0;
        let last = index + 1 == layout.bools.len() && layout.choices.is_empty();
        let radii = [
            if first {
                dp(scale, 18.0)
            } else {
                dp(scale, 4.0)
            },
            if first {
                dp(scale, 18.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 18.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 18.0)
            } else {
                dp(scale, 4.0)
            },
        ];
        scene.round_rect_radii(
            row.x,
            row.y,
            row.w,
            row.h,
            radii,
            rgba(theme.surface_container_high, a(surface_alpha)),
        );
        let hovered = menu.hover == Some(MenuHit::Bool(key.clone()));
        if hovered {
            scene.round_rect_radii(
                row.x,
                row.y,
                row.w,
                row.h,
                radii,
                rgba(theme.on_surface, a(0.14)),
            );
        }
        let label = inst
            .kind
            .options_for(&inst.variant)
            .iter()
            .find(|option| option.key == key.as_str())
            .map(|option| option.label)
            .unwrap_or("");
        text(
            scene,
            row.x + dp(scale, 16.0),
            row.cy(),
            &fit_text(
                label,
                dp(scale, 14.0).max(10.0),
                500,
                (switch.x - row.x - dp(scale, 26.0)).max(dp(scale, 40.0)),
            ),
            dp(scale, 14.0).max(10.0),
            500,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        let on = matches!(inst.option_value(key), Some(OptionValue::Bool(true)));
        let t = adapter.input.control_spring(
            format!("menu:{}:bool:{key}", inst.uid),
            if on { 1.0 } else { 0.0 },
        );
        paint_switch(scene, *switch, t, a(1.0), theme);
    }

    // Choice options under their labels.
    for (key, picks, label_rect) in &layout.choices {
        if !visible(*label_rect) && picks.iter().all(|(_, rect)| !visible(*rect)) {
            continue;
        }
        let label = inst
            .kind
            .options_for(&inst.variant)
            .iter()
            .find(|option| option.key == key.as_str())
            .map(|option| option.label)
            .unwrap_or("");
        text(
            scene,
            label_rect.x + dp(scale, 4.0),
            label_rect.cy(),
            label,
            dp(scale, 14.0).max(10.0),
            500,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        let current = match inst.option_value(key) {
            Some(OptionValue::Choice(text)) => text,
            _ => String::new(),
        };
        let info = inst.kind.options_for(&inst.variant);
        let segments: Vec<(Rect, String, bool)> = picks
            .iter()
            .map(|(value, rect)| {
                let label = info
                    .iter()
                    .find(|option| option.key == key.as_str())
                    .and_then(|option| option.choices)
                    .and_then(|choices| choices.iter().find(|choice| choice.key == value.as_str()))
                    .map(|choice| choice.label.to_string())
                    .unwrap_or_else(|| value.clone());
                (*rect, label, *value == current)
            })
            .collect();
        let sel = segments.iter().position(|(_, _, on)| *on).unwrap_or(0) as f32;
        let pos = adapter
            .input
            .control_spring(format!("menu:{}:choice:{key}", inst.uid), sel);
        paint_button_group(scene, &segments, pos, a(1.0), theme, scale);
    }

    // Screen choices (multi-display only).
    if !layout.screens.is_empty() {
        let current = if inst.screen_name.is_empty() {
            primary.to_string()
        } else {
            inst.screen_name.clone()
        };
        let segments: Vec<(Rect, String, bool)> = layout
            .screens
            .iter()
            .map(|(name, rect)| {
                let label = if name.is_empty() {
                    primary.to_string()
                } else {
                    name.clone()
                };
                (*rect, label, *name == current)
            })
            .collect();
        let sel = segments.iter().position(|(_, _, on)| *on).unwrap_or(0) as f32;
        let pos = adapter
            .input
            .control_spring(format!("menu:{}:screen", inst.uid), sel);
        paint_button_group(scene, &segments, pos, a(1.0), theme, scale);
    }

    // Duplicate / Remove.
    let full = board.instances.len() >= bwliss_shell::widgets::MAX_WIDGETS;
    paint_tonal_button(
        scene,
        layout.duplicate,
        Some("content_copy"),
        "Duplicate",
        false,
        full,
        a(1.0),
        theme,
        scale,
    );
    paint_tonal_button(
        scene,
        layout.remove,
        Some("delete"),
        "Remove",
        true,
        false,
        a(1.0),
        theme,
        scale,
    );
}

fn layout_screen_body(inst: &WidgetInstance, laid: f32) -> (f32, f32) {
    let ss = if inst.kind.is_resizable_variant(&inst.variant) {
        1.0
    } else {
        laid
    };
    ((inst.bw * ss).round(), (inst.bh * ss).round())
}

/// The widget panel sheet (Lucid WidgetPanel): Add gallery, placed list
/// with behaviour switches, and layouts.
///
/// Paints in three layers so hardware scissors can do what scene batching
/// never can: `scene` gets the sheet chrome (background, header, search,
/// tabs), `pages` gets the scrollable pane content of the visible slide
/// pages (clipped to the panes), and `top` gets everything that must
/// cover sliding content (scrollbar, the opaque footer band). Because
/// `Scene` renders all rects before all text, merging these into one
/// scene would let pane text punch through the footer (as it once did).
/// `build_layers` submits them through `Renderer::render_layers` in order.
#[allow(clippy::too_many_arguments)]
pub fn paint_panel(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    pages: &mut Scene,
    top: &mut Scene,
    board: &WidgetBoard,
    data: &WidgetData,
    theme: &ThemePalette,
    look: &LookConfig,
    w: f32,
    h: f32,
    primary: &str,
    surface_alpha: f32,
) {
    let scale = adapter.input.scale();
    let panel = adapter.input.panel.clone();
    let reveal = panel.reveal.value.clamp(0.0, 1.0);
    if reveal <= 0.01 {
        return;
    }
    let layout = panel_layout(&panel, board, w, h, scale, primary);
    let sheet = layout.sheet;
    let opacity = (reveal * 1.4).min(1.0);
    let a = |base: f32| base * opacity;
    let sheet_alpha = surface_alpha.clamp(0.76, 0.92);
    scene.outlined_round_rect(
        sheet.x,
        sheet.y,
        sheet.w,
        sheet.h,
        layout.radius,
        1.0,
        rgba(theme.surface_container, a(sheet_alpha)),
        rgba(theme.outline_variant, a(0.4)),
    );
    // Header.
    let mark_rect = Rect {
        x: sheet.x + layout.pad,
        y: sheet.y + layout.pad,
        w: dp(scale, 46.0),
        h: dp(scale, 46.0),
    };
    mark(scene, mark_rect, "widgets", false, a(1.0), theme, scale);
    let text_x = mark_rect.right() + dp(scale, 14.0);
    text(
        scene,
        text_x,
        sheet.y + layout.pad + dp(scale, 18.0),
        "Widgets",
        dp(scale, 20.0).max(12.0),
        600,
        rgba(theme.on_surface, a(1.0)),
        SceneTextAnchor::Start,
    );
    let full = board.instances.len() >= bwliss_shell::widgets::MAX_WIDGETS;
    let placed_sub = format!(
        "{} of {} on the desktop",
        board.instances.len(),
        bwliss_shell::widgets::MAX_WIDGETS
    );
    let subtitle: &str = if full {
        "The desktop is full. Take one off to make room."
    } else {
        match panel.tab {
            PanelTab::Placed => placed_sub.as_str(),
            PanelTab::Layouts => "Rearrange everything in one go",
            PanelTab::Add => "Drag one onto the desktop, or click to add it",
        }
    };
    let sub_color = if full {
        theme.error
    } else {
        theme.on_surface_variant
    };
    let sub_w = layout.close_btn.x - text_x - dp(scale, 8.0);
    text(
        scene,
        text_x,
        sheet.y + layout.pad + dp(scale, 38.0),
        &fit_text(
            subtitle,
            dp(scale, 12.0).max(9.0),
            400,
            sub_w.max(dp(scale, 60.0)),
        ),
        dp(scale, 12.0).max(9.0),
        400,
        rgba(sub_color, a(1.0)),
        SceneTextAnchor::Start,
    );
    paint_search_bar(adapter, scene, theme, &layout, &panel, a);
    paint_panel_tabs(scene, theme, &layout, &panel, a, scale);
    // Paged pane content: SlideView position offsets each intersecting
    // page; the merged layer is scissored to the panes rect at submit time.
    let sliding = panel.slides.is_animating();
    let position = panel.slides.position().clamp(0.0, 2.0);
    let extent = layout.panes.w.max(1.0);
    let visible = panel.slides.visible_range();
    for index in visible {
        let Some(&(tab, _)) = layout.tabs.get(index) else {
            continue;
        };
        let mut page_panel = panel.clone();
        page_panel.tab = tab;
        page_panel.scroll = page_panel.scrolls[index];
        page_panel.scroll_target = page_panel.scroll_targets[index];
        // One frame's worth of a settled page: skip the off-tab layout
        // work entirely unless the pager is actually sliding.
        if !sliding && tab != panel.tab {
            continue;
        }
        let offset = (index as f32 - position) * extent;
        let page_layout = if tab == panel.tab {
            layout.clone()
        } else {
            panel_layout(&page_panel, board, w, h, scale, primary)
        };
        let mut page = Scene::new([0.0, 0.0, 0.0, 0.0]);
        match tab {
            PanelTab::Add => {
                paint_panel_add(
                    adapter,
                    &mut page,
                    board,
                    data,
                    theme,
                    look,
                    surface_alpha,
                    &page_layout,
                    &page_panel,
                    a,
                );
            }
            PanelTab::Placed => {
                paint_panel_placed(
                    adapter,
                    &mut page,
                    board,
                    data,
                    theme,
                    look,
                    surface_alpha,
                    &page_layout,
                    opacity,
                );
            }
            PanelTab::Layouts => {
                paint_panel_layouts(
                    adapter,
                    &mut page,
                    board,
                    data,
                    theme,
                    look,
                    surface_alpha,
                    &page_layout,
                    &page_panel,
                    a,
                );
            }
        }
        pages.append_transformed(&page, (offset, 0.0), 1.0);
    }
    pages.clip = Some([
        layout.panes.x,
        layout.panes.y,
        layout.panes.w,
        layout.panes.h,
    ]);
    paint_panel_scrollbar(adapter, top, theme, &layout, a, scale);
    paint_panel_foot(top, theme, &layout, a, scale);
}

fn paint_search_bar(
    adapter: &WidgetAdapter,
    scene: &mut Scene,
    theme: &ThemePalette,
    layout: &super::desktop::PanelLayout,
    panel: &super::desktop::PanelState,
    a: impl Fn(f32) -> f32,
) {
    let rect = layout.search;
    let scale = adapter.input.scale();
    let radius = rect.h * 0.5;
    if panel.search_focus {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            1.5,
            rgba(theme.surface_container_high, a(0.9)),
            rgba(theme.primary, a(1.0)),
        );
    } else {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(theme.surface_container_high, a(0.9)),
        );
    }
    // Search glyph.
    icon(
        scene,
        rect.x + dp(scale, 26.0),
        rect.cy(),
        dp(scale, 20.0).max(12.0),
        "search",
        rgba(theme.on_surface_variant, a(1.0)),
        false,
    );
    let placeholder = match panel.tab {
        PanelTab::Placed => "Search your desktop",
        PanelTab::Layouts => "Search layouts",
        PanelTab::Add => "Search widgets",
    };
    let text_x = rect.x + dp(scale, 46.0);
    let text_size = dp(scale, 14.0).max(10.0);
    let max_w = (rect.w - dp(scale, 64.0)).max(1.0);
    let spec = glint::field::TextFieldSpec {
        text: &panel.query,
        cursor: panel.query_cursor,
        anchor: panel.query_anchor,
        placeholder,
        caret_visible: panel.search_focus,
    };
    let fade = a(1.0);
    let colors = glint::field::TextFieldColors {
        text: rgba(theme.on_surface, fade),
        placeholder: rgba(theme.on_surface_variant, fade * 0.75),
        selection: rgba(theme.primary, fade * 0.25),
        caret: rgba(theme.primary, fade),
        leading: rgba(theme.on_surface_variant, fade),
        trailing: rgba(theme.on_surface_variant, fade),
    };
    glint::field::paint_inline_edit(
        scene,
        text_x,
        rect.cy(),
        text_size,
        400,
        max_w,
        &spec,
        &colors,
    );
}

fn paint_panel_tabs(
    scene: &mut Scene,
    theme: &ThemePalette,
    layout: &super::desktop::PanelLayout,
    panel: &super::desktop::PanelState,
    a: impl Fn(f32) -> f32,
    scale: f32,
) {
    // Sliding pill + ink crossfade driven by the same SlideView position
    // as the pane pager (Lucid TabBar's moving indicator, Configure System
    // nav-rail rhythm).
    let count = layout.tabs.len();
    let position = panel
        .slides
        .position()
        .clamp(0.0, (count.saturating_sub(1)) as f32);
    let selected = PanelState::tab_index(panel.tab);
    if count > 1 {
        let lo = position.floor() as usize;
        let hi = (lo + 1).min(count - 1);
        let frac = position - lo as f32;
        let x = layout.tabs[lo].1.x;
        let w = layout.tabs[lo].1.w;
        let bx = layout.tabs[hi].1.x;
        let bw = layout.tabs[hi].1.w;
        let px = x + (bx - x) * frac;
        let pw = w + (bw - w) * frac;
        let first = layout.tabs[lo].1;
        scene.round_rect(
            px + 2.0,
            first.y + 2.0,
            (pw - 4.0).max(1.0),
            (first.h - 4.0).max(1.0),
            (first.h - 4.0) * 0.5,
            rgba(theme.primary_container, a(1.0)),
        );
    } else if let Some((_, rect)) = layout.tabs.first() {
        scene.round_rect(
            rect.x + 2.0,
            rect.y + 2.0,
            (rect.w - 4.0).max(1.0),
            (rect.h - 4.0).max(1.0),
            (rect.h - 4.0) * 0.5,
            rgba(theme.primary_container, a(1.0)),
        );
    }
    let tab_style = glint::navigation::TabStyle {
        font_size: dp(scale, 13.0).max(9.0),
        weight: 500.0,
        selected_weight: 600.0,
        icon_size: dp(scale, 18.0).max(10.0),
        icon_gap: dp(scale, 6.0),
        leading_pad: dp(scale, 12.0),
        trailing_pad: dp(scale, 12.0),
        idle_ink: rgba(theme.on_surface_variant, a(1.0)),
        selected_ink: rgba(theme.on_primary_container, a(1.0)),
        active_fill: [0.0; 4],
        state_tint: rgba(theme.on_surface, a(1.0)),
    };
    for (index, (tab, rect)) in layout.tabs.iter().enumerate() {
        let (glyph, label) = match tab {
            PanelTab::Add => ("add", "Add"),
            PanelTab::Placed => ("desktop_windows", "On desktop"),
            PanelTab::Layouts => ("dashboard", "Layouts"),
        };
        let t = (1.0 - (position - index as f32).abs()).clamp(0.0, 1.0);
        let selected_now = index == selected;
        let item = glint::navigation::TabItem {
            label,
            icon: Some(glyph),
        };
        glint::navigation::paint_tab_item(
            scene,
            *rect,
            &item,
            t,
            selected_now,
            false,
            false,
            a(1.0),
            &tab_style,
        );
    }
    // Close button lives in the header computed by panel_layout.
    paint_icon_button(
        scene,
        layout.close_btn,
        "close",
        false,
        a(1.0),
        theme,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_panel_add(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    data: &WidgetData,
    theme: &ThemePalette,
    look: &LookConfig,
    surface_alpha: f32,
    layout: &super::desktop::PanelLayout,
    panel: &super::desktop::PanelState,
    a: impl Fn(f32) -> f32,
) {
    let scale = adapter.input.scale();
    let sheet = layout.sheet;
    // (Pane content lands in the panel's clipped pages layer; no scene
    // clip needed here.)

    // Gallery content enter for category changes: tiles slide in from
    // the travel direction while fading up (settings page-enter rhythm).
    let cat_t = panel.cat_enter.value.clamp(0.0, 1.0);
    let cat_offset = panel.cat_dir * (1.0 - cat_t) * dp(scale, 24.0);
    let cat_alpha = cat_t;

    let full = board.instances.len() >= bwliss_shell::widgets::MAX_WIDGETS;
    let carrying = panel.ghost.as_ref().is_some_and(|ghost| ghost.carried);
    // Group headers + tiles. Headers are recomputed from the same walk
    // the layout used (22dp + gap), tracking tile tops per kind.
    let mut header_y: Option<(WidgetKind, f32, usize)> = None;
    let mut placed_counts: Vec<(WidgetKind, usize)> = Vec::new();
    for (kind, _, _) in &layout.tiles {
        if !placed_counts.iter().any(|(existing, _)| existing == kind) {
            placed_counts.push((*kind, 0));
        }
    }
    for inst in &board.instances {
        if let Some((_, count)) = placed_counts
            .iter_mut()
            .find(|(kind, _)| *kind == inst.kind)
        {
            *count += 1;
        }
    }
    let mut last_kind: Option<WidgetKind> = None;
    for (kind, variant, rect) in &layout.tiles {
        let shifted = Rect {
            x: rect.x + cat_offset,
            ..*rect
        };
        let rect = &shifted;
        if last_kind != Some(*kind) {
            last_kind = Some(*kind);
            let top = rect.y - dp(scale, 32.0);
            header_y = Some((*kind, top, 0));
            let count = placed_counts
                .iter()
                .find(|(existing, _)| existing == kind)
                .map(|(_, count)| *count)
                .unwrap_or(0);
            if intersects(
                Rect {
                    x: rect.x,
                    y: top,
                    w: rect.w,
                    h: dp(scale, 22.0),
                },
                sheet,
            ) {
                text(
                    scene,
                    rect.x,
                    top + dp(scale, 11.0),
                    kind.display_name(),
                    dp(scale, 14.0).max(10.0),
                    600,
                    rgba(theme.primary, a(cat_alpha)),
                    SceneTextAnchor::Start,
                );
                if count > 0 {
                    let label = format!("{count} on the desktop");
                    text(
                        scene,
                        sheet.right() - layout.pad,
                        top + dp(scale, 11.0),
                        &label,
                        dp(scale, 12.0).max(9.0),
                        400,
                        rgba(theme.on_surface_variant, a(cat_alpha)),
                        SceneTextAnchor::End,
                    );
                }
            }
        }
        let _ = header_y;
        if !intersects(*rect, sheet) {
            continue;
        }
        let is_carried = carrying
            && panel
                .ghost
                .as_ref()
                .is_some_and(|ghost| ghost.kind == *kind && ghost.variant == *variant);
        let tile_alpha = a(if full {
            0.4
        } else if is_carried {
            0.5
        } else {
            1.0
        }) * cat_alpha;
        let hovered = panel.hover == Some(PanelHit::Tile(*kind, variant.clone()));
        let fill = if hovered && !full {
            rgba(theme.surface_container_highest, tile_alpha * surface_alpha)
        } else {
            rgba(theme.surface_container_high, tile_alpha * surface_alpha)
        };
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, dp(scale, 20.0), fill);
        // Live preview stage.
        let stage = Rect {
            x: rect.x + dp(scale, 10.0),
            y: rect.y + dp(scale, 10.0),
            w: rect.w - dp(scale, 20.0),
            h: dp(scale, 106.0),
        };
        let base = WidgetInstance {
            uid: String::new(),
            kind: *kind,
            variant: variant.clone(),
            wx: 0.0,
            wy: 0.0,
            bw: 0.0,
            bh: 0.0,
            zoom: 1.0,
            z_order: 0,
            pinned: false,
            screen_name: String::new(),
            opts: Default::default(),
        };
        let (bw, bh) = kind.fresh_size(variant, board.laid_scale);
        let base = WidgetInstance { bw, bh, ..base };
        paint_preview(
            adapter,
            scene,
            theme,
            data,
            look,
            board.laid_scale,
            surface_alpha,
            &base,
            stage,
            tile_alpha,
        );
        // Placed count badge.
        let placed = board
            .instances
            .iter()
            .filter(|inst| inst.kind == *kind && inst.variant == *variant)
            .count();
        if placed > 0 {
            let label = placed.to_string();
            let size = dp(scale, 11.0).max(8.0);
            let tw = bwliss_shell::widget_paint::text_width(&label, size, 500);
            let bw2 = (tw + dp(scale, 10.0)).max(dp(scale, 20.0));
            let badge = Rect {
                x: rect.right() - dp(scale, 8.0) - bw2,
                y: rect.y + dp(scale, 8.0),
                w: bw2,
                h: dp(scale, 20.0),
            };
            scene.round_rect(
                badge.x,
                badge.y,
                badge.w,
                badge.h,
                badge.h * 0.5,
                rgba(theme.primary, tile_alpha),
            );
            text(
                scene,
                badge.cx(),
                badge.cy(),
                &label,
                size,
                500,
                rgba(theme.on_primary, tile_alpha),
                SceneTextAnchor::Center,
            );
        }
        let info = kind.variant_info(variant);
        let name_y = stage.bottom() + dp(scale, 16.0);
        text(
            scene,
            rect.x + dp(scale, 14.0),
            name_y,
            &fit_text(
                info.name,
                dp(scale, 14.0).max(10.0),
                600,
                rect.w - dp(scale, 28.0),
            ),
            dp(scale, 14.0).max(10.0),
            600,
            rgba(theme.on_surface, tile_alpha),
            SceneTextAnchor::Start,
        );
        let blurb_size = dp(scale, 12.0).max(9.0);
        let blurb_w = rect.w - dp(scale, 28.0);
        let line1 = fit_text(info.blurb, blurb_size, 400, blurb_w);
        text(
            scene,
            rect.x + dp(scale, 14.0),
            name_y + dp(scale, 24.0),
            &line1,
            blurb_size,
            400,
            rgba(theme.on_surface_variant, tile_alpha),
            SceneTextAnchor::Start,
        );
        if line1.chars().count() < info.blurb.chars().count() {
            let rest = &info.blurb[line1.chars().count().min(info.blurb.len())..];
            let line2 = fit_text(rest.trim_start(), blurb_size, 400, blurb_w);
            text(
                scene,
                rect.x + dp(scale, 14.0),
                name_y + dp(scale, 42.0),
                &line2,
                blurb_size,
                400,
                rgba(theme.on_surface_variant, tile_alpha),
                SceneTextAnchor::Start,
            );
        }
    }

    if layout.tiles.is_empty() && !panel.query.is_empty() {
        let cx = sheet.cx();
        let cy = layout.panes.cy();
        icon(
            scene,
            cx,
            cy - dp(scale, 56.0),
            dp(scale, 40.0).max(20.0),
            "search_off",
            rgba(theme.on_surface_variant, a(1.0)),
            false,
        );
        text(
            scene,
            cx,
            cy - dp(scale, 16.0),
            "No widgets match",
            dp(scale, 16.0).max(11.0),
            600,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Center,
        );
        let hint = if panel.category.is_some() {
            "Nothing in this category fits the search. Try All."
        } else {
            "Try another word, such as clock, music or notes."
        };
        text(
            scene,
            cx,
            cy + dp(scale, 10.0),
            hint,
            dp(scale, 13.0).max(9.0),
            400,
            rgba(theme.on_surface_variant, a(1.0)),
            SceneTextAnchor::Center,
        );
    }

    // Category chips paint last (above the gallery tiles) behind a
    // gradient scrim, so scrolled previews dissolve under the row
    // instead of overlapping the chips (contrast fix).
    // Category chips: one sliding pill (Configure System nav-rail rhythm)
    // driven by the continuous chip_pos spring, ink crossfading by each
    // chip's distance from the pill position.
    // Gradient scrim behind the chip row: solid sheet colour behind the
    // chips, dissolving ~30dp below them, so gallery previews scrolling
    // under the row fade out instead of fighting the chips' contrast.
    if let Some((_, first_chip)) = layout.chips.first() {
        let scrim_y = (first_chip.y - dp(scale, 10.0)).max(sheet.y);
        scene.vertical_fade_rect(
            sheet.x + layout.pad,
            scrim_y,
            (sheet.w - layout.pad * 2.0).max(1.0),
            first_chip.h + dp(scale, 42.0),
            [0.0; 4],
            rgba(theme.surface_container, a(surface_alpha)),
            1.0,
            1.0,
            0.0,
        );
    }
    let chip_clip = Rect {
        x: layout.sheet.x + layout.pad,
        y: layout.sheet.y,
        w: (layout.sheet.w - layout.pad * 2.0).max(1.0),
        h: layout.sheet.h,
    };
    for (_, rect) in &layout.chips {
        if !intersects(*rect, chip_clip) {
            continue;
        }
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.h * 0.5,
            rgba(theme.surface_container_high, a(surface_alpha)),
        );
    }
    let chip_pos = panel.chip_pos.value;
    let selected_idx = PanelState::chip_category_index(panel.category);
    if let Some(first) = layout.chips.first() {
        let first_idx = PanelState::chip_id_index(&first.0) as f32;
        let last_idx = PanelState::chip_id_index(
            &layout
                .chips
                .last()
                .map(|(id, _)| id.as_str())
                .unwrap_or("all"),
        ) as f32;
        if last_idx > first_idx {
            let pos = chip_pos.clamp(first_idx, last_idx);
            let lo = layout
                .chips
                .iter()
                .filter(|(id, _)| (PanelState::chip_id_index(id) as f32) <= pos)
                .last();
            let hi = layout
                .chips
                .iter()
                .find(|(id, _)| (PanelState::chip_id_index(id) as f32) >= pos);
            if let (Some((lo_id, lo_rect)), Some((hi_id, hi_rect))) = (lo, hi) {
                let lo_idx = PanelState::chip_id_index(lo_id) as f32;
                let hi_idx = PanelState::chip_id_index(hi_id) as f32;
                let frac = if hi_idx > lo_idx {
                    ((pos - lo_idx) / (hi_idx - lo_idx)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let px = lo_rect.x + (hi_rect.x - lo_rect.x) * frac;
                let pw = lo_rect.w + (hi_rect.w - lo_rect.w) * frac;
                scene.round_rect(
                    px,
                    lo_rect.y,
                    pw.max(1.0),
                    lo_rect.h,
                    lo_rect.h * 0.5,
                    rgba(theme.primary_container, a(1.0)),
                );
            }
        } else if chip_pos >= first_idx - 0.5 && chip_pos <= first_idx + 0.5 {
            scene.round_rect(
                first.1.x,
                first.1.y,
                first.1.w,
                first.1.h,
                first.1.h * 0.5,
                rgba(theme.primary_container, a(1.0)),
            );
        }
    }
    for (id, rect) in &layout.chips {
        if !intersects(*rect, chip_clip) {
            continue;
        }
        let idx = PanelState::chip_id_index(id) as f32;
        let t = (1.0 - (chip_pos - idx).abs()).clamp(0.0, 1.0);
        let ink = mix_rgb(theme.on_surface, theme.on_primary_container, t, a(1.0));
        let label = if id == "all" {
            "All".to_string()
        } else {
            WidgetKind::parse(id)
                .map(|kind| kind.display_name().to_string())
                .unwrap_or_default()
        };
        let weight = if idx as usize == selected_idx {
            600
        } else {
            500
        };
        text(
            scene,
            rect.cx(),
            rect.cy(),
            &label,
            dp(scale, 13.0).max(9.0),
            weight,
            ink,
            SceneTextAnchor::Center,
        );
    }
}

fn paint_panel_placed(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    _data: &WidgetData,
    theme: &ThemePalette,
    _look: &LookConfig,
    surface_alpha: f32,
    layout: &super::desktop::PanelLayout,
    opacity: f32,
) {
    let scale = adapter.input.scale();
    let panel = adapter.input.panel.clone();
    let sheet = layout.sheet;
    let a = |base: f32| base * opacity;

    let visible = |rect: Rect| intersects(rect, sheet);
    // Section header + remove all.
    let head_y = layout.panes.y + dp(scale, 14.0) + dp(scale, 18.0);
    if !layout.rows.is_empty() || !board.instances.is_empty() {
        text(
            scene,
            sheet.x + layout.pad,
            head_y,
            "Hover one to find it, click it for its options",
            dp(scale, 14.0).max(10.0),
            600,
            rgba(theme.primary, a(1.0)),
            SceneTextAnchor::Start,
        );
        if let Some(rect) = layout.remove_all {
            if panel.clear_armed {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    rect.h * 0.5,
                    rgba(theme.error, a(1.0)),
                );
                text(
                    scene,
                    rect.cx(),
                    rect.cy(),
                    "Remove all?",
                    dp(scale, 13.0).max(9.0),
                    600,
                    rgba(theme.on_error, a(1.0)),
                    SceneTextAnchor::Center,
                );
            } else {
                text(
                    scene,
                    rect.cx(),
                    rect.cy(),
                    "Remove all",
                    dp(scale, 13.0).max(9.0),
                    600,
                    rgba(theme.error, a(1.0)),
                    SceneTextAnchor::Center,
                );
            }
        }
    }

    let total = layout.rows.len();
    for (index, (uid, row, lock, remove)) in layout.rows.iter().enumerate() {
        if !visible(*row) {
            continue;
        }
        let first = index == 0;
        let last = index + 1 == total;
        let radii = [
            if first {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if first {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
        ];
        scene.round_rect_radii(
            row.x,
            row.y,
            row.w,
            row.h,
            radii,
            rgba(theme.surface_container_high, a(surface_alpha)),
        );
        let hovered = panel.hover == Some(PanelHit::Row(uid.clone()));
        if hovered {
            scene.round_rect_radii(row.x, row.y, row.w, row.h, radii, [1.0, 1.0, 1.0, a(0.06)]);
        }
        let Some(inst) = board.instance(uid) else {
            continue;
        };
        let mark_rect = Rect {
            x: row.x + dp(scale, 12.0),
            y: row.y + (row.h - dp(scale, 40.0)) * 0.5,
            w: dp(scale, 40.0),
            h: dp(scale, 40.0),
        };
        mark(
            scene,
            mark_rect,
            inst.kind.glyph(),
            inst.pinned,
            a(1.0),
            theme,
            scale,
        );
        let tx = mark_rect.right() + dp(scale, 14.0);
        text(
            scene,
            tx,
            row.y + row.h * 0.36,
            &fit_text(
                inst.kind.display_name(),
                dp(scale, 14.0).max(10.0),
                600,
                (lock.x - tx - dp(scale, 8.0)).max(dp(scale, 40.0)),
            ),
            dp(scale, 14.0).max(10.0),
            600,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        let mut parts: Vec<String> = vec![inst.kind.variant_info(&inst.variant).name.to_string()];
        if inst.pinned {
            parts.push("Locked".to_string());
        }
        let sub = parts.join("  ·  ");
        text(
            scene,
            tx,
            row.y + row.h * 0.68,
            &fit_text(
                &sub,
                dp(scale, 12.0).max(9.0),
                400,
                (lock.x - tx - dp(scale, 8.0)).max(dp(scale, 40.0)),
            ),
            dp(scale, 12.0).max(9.0),
            400,
            rgba(theme.on_surface_variant, a(1.0)),
            SceneTextAnchor::Start,
        );
        paint_icon_button(scene, *lock, "keep", inst.pinned, a(1.0), theme, scale);
        paint_icon_button(scene, *remove, "delete", false, a(1.0), theme, scale);
    }

    if board.instances.is_empty() {
        let cx = sheet.cx();
        let cy = layout.panes.y + dp(scale, 120.0);
        let mark_rect = Rect {
            x: cx - dp(scale, 32.0),
            y: cy - dp(scale, 32.0),
            w: dp(scale, 64.0),
            h: dp(scale, 64.0),
        };
        mark(scene, mark_rect, "widgets", false, a(1.0), theme, scale);
        text(
            scene,
            cx,
            cy + dp(scale, 56.0),
            "Nothing on the desktop yet",
            dp(scale, 16.0).max(11.0),
            600,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Center,
        );
        let hint = if super::desktop::can_restore(board) {
            "Drag one out of Add, or bring back the last layout from Layouts."
        } else {
            "Drag one out of Add, or start from a ready-made layout."
        };
        text(
            scene,
            cx,
            cy + dp(scale, 82.0),
            hint,
            dp(scale, 13.0).max(9.0),
            400,
            rgba(theme.on_surface_variant, a(1.0)),
            SceneTextAnchor::Center,
        );
    }

    // Behaviour switches. The heading anchors to the first behaviour
    // row's top (already scroll-adjusted in the layout) so it travels
    // with the content instead of staying fixed and sinking onto the
    // first row once the pane is scrolled.
    let heading_cy = match layout.behaviors.first() {
        Some((_, first_row, _)) => first_row.y - dp(scale, 25.0),
        None => {
            let mut by = layout.panes.y + dp(scale, 14.0);
            if !board.instances.is_empty() {
                by += dp(scale, 36.0) + dp(scale, 18.0);
                by +=
                    layout.rows.len() as f32 * (dp(scale, 64.0) + dp(scale, 2.0)) + dp(scale, 18.0);
            }
            by +=
                dp(scale, 22.0) + dp(scale, 8.0) - panel.scroll - dp(scale, 8.0) + dp(scale, 11.0);
            by
        }
    };
    text(
        scene,
        sheet.x + layout.pad,
        heading_cy,
        "Behaviour",
        dp(scale, 14.0).max(10.0),
        600,
        rgba(theme.primary, a(1.0)),
        SceneTextAnchor::Start,
    );
    for (index, (key, row, switch)) in layout.behaviors.iter().enumerate() {
        if !visible(*row) {
            continue;
        }
        let info = super::desktop::PANEL_BEHAVIORS
            .iter()
            .find(|(candidate, _, _)| *candidate == key.as_str());
        let (label, blurb) = info
            .map(|(_, label, blurb)| (*label, *blurb))
            .unwrap_or(("", ""));
        let first = index == 0;
        let last = index + 1 == layout.behaviors.len();
        let radii = [
            if first {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if first {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
            if last {
                dp(scale, 20.0)
            } else {
                dp(scale, 4.0)
            },
        ];
        scene.round_rect_radii(
            row.x,
            row.y,
            row.w,
            row.h,
            radii,
            rgba(theme.surface_container_high, a(surface_alpha)),
        );
        text(
            scene,
            row.x + dp(scale, 16.0),
            row.y + row.h * 0.36,
            &fit_text(
                label,
                dp(scale, 14.0).max(10.0),
                500,
                (switch.x - row.x - dp(scale, 26.0)).max(dp(scale, 40.0)),
            ),
            dp(scale, 14.0).max(10.0),
            500,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        text(
            scene,
            row.x + dp(scale, 16.0),
            row.y + row.h * 0.68,
            &fit_text(
                blurb,
                dp(scale, 12.0).max(9.0),
                400,
                (switch.x - row.x - dp(scale, 26.0)).max(dp(scale, 40.0)),
            ),
            dp(scale, 12.0).max(9.0),
            400,
            rgba(theme.on_surface_variant, a(1.0)),
            SceneTextAnchor::Start,
        );
        let behavior_index = [
            "widgetsSnap",
            "widgetsPinAll",
            "widgetsAbove",
            "widgetsHideFullscreen",
        ]
        .iter()
        .position(|candidate| *candidate == key.as_str())
        .unwrap_or(0);
        let on = adapter.input.behaviors[behavior_index];
        let t = adapter.input.control_spring(
            format!("panel:behavior:{behavior_index}"),
            if on { 1.0 } else { 0.0 },
        );
        paint_switch(scene, *switch, t, a(1.0), theme);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_panel_layouts(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    _data: &WidgetData,
    theme: &ThemePalette,
    _look: &LookConfig,
    surface_alpha: f32,
    layout: &super::desktop::PanelLayout,
    panel: &super::desktop::PanelState,
    a: impl Fn(f32) -> f32,
) {
    let scale = adapter.input.scale();
    let sheet = layout.sheet;
    text(
        scene,
        sheet.x + layout.pad,
        layout.panes.y + dp(scale, 14.0) + dp(scale, 11.0),
        "Yours",
        dp(scale, 14.0).max(10.0),
        600,
        rgba(theme.primary, a(1.0)),
        SceneTextAnchor::Start,
    );
    let tile = |scene: &mut Scene,
                rect: Rect,
                title: &str,
                blurb: &str,
                selected: bool,
                glyph: Option<&str>,
                cards: &[(f32, f32, f32, f32)]| {
        let radius = dp(scale, 20.0);
        if selected {
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                2.0,
                rgba(theme.surface_container_high, a(surface_alpha)),
                rgba(theme.primary, a(1.0)),
            );
        } else {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                rgba(theme.surface_container_high, a(surface_alpha)),
            );
        }
        let stage_h = rect.h - dp(scale, 52.0);
        let stage = Rect {
            x: rect.x + dp(scale, 10.0),
            y: rect.y + dp(scale, 10.0),
            w: rect.w - dp(scale, 20.0),
            h: stage_h,
        };
        if let Some(glyph) = glyph {
            icon(
                scene,
                stage.cx(),
                stage.cy(),
                dp(scale, 36.0).max(18.0),
                glyph,
                rgba(theme.on_surface_variant, a(1.0)),
                false,
            );
        } else {
            // Miniature desktop: preset cards scaled into the stage.
            for (cx0, cy0, cw0, ch0) in cards {
                let x = stage.x + (*cx0 / 1920.0) * stage.w;
                let y = stage.y + (*cy0 / 1080.0) * stage.h;
                let cw = ((*cw0 / 1920.0) * stage.w).max(2.0);
                let ch = ((*ch0 / 1080.0) * stage.h).max(2.0);
                if x + cw <= stage.right() + 1.0 && y + ch <= stage.bottom() + 1.0 {
                    scene.round_rect(x, y, cw, ch, 3.0, rgba(theme.primary, a(0.4)));
                }
            }
        }
        text(
            scene,
            rect.x + dp(scale, 14.0),
            rect.y + stage_h + dp(scale, 26.0),
            &fit_text(
                title,
                dp(scale, 14.0).max(10.0),
                600,
                rect.w - dp(scale, 28.0),
            ),
            dp(scale, 14.0).max(10.0),
            600,
            rgba(theme.on_surface, a(1.0)),
            SceneTextAnchor::Start,
        );
        if !blurb.is_empty() {
            text(
                scene,
                rect.x + dp(scale, 14.0),
                rect.y + stage_h + dp(scale, 44.0),
                &fit_text(
                    blurb,
                    dp(scale, 12.0).max(9.0),
                    400,
                    rect.w - dp(scale, 28.0),
                ),
                dp(scale, 12.0).max(9.0),
                400,
                rgba(theme.on_surface_variant, a(1.0)),
                SceneTextAnchor::Start,
            );
        }
    };

    if let Some(rect) = layout.layout_save {
        if intersects(rect, sheet) {
            tile(
                scene,
                rect,
                "Save current layout",
                "Keep this arrangement",
                false,
                Some("add"),
                &[],
            );
        }
    }
    if let Some(rect) = layout.layout_last {
        if intersects(rect, sheet) {
            let cards: Vec<(f32, f32, f32, f32)> = super::desktop::preset_cards(&board.last)
                .iter()
                .map(|card| (card.wx, card.wy, card.bw * card.zoom, card.bh * card.zoom))
                .collect();
            tile(
                scene,
                rect,
                "Last layout",
                "Not saved",
                false,
                Some("refresh"),
                &cards,
            );
        }
    }
    let users = super::desktop::user_presets(board);
    for (id, rect) in &layout.layouts {
        if !intersects(*rect, sheet) {
            continue;
        }
        if let Some(preset) = builtin_preset(id) {
            let cards: Vec<(f32, f32, f32, f32)> = preset
                .cards
                .iter()
                .map(|card| {
                    let (fw, fh) = card.kind.fresh_size(card.variant, board.laid_scale);
                    let w = if card.w > 0.0 { card.w } else { fw };
                    let h = if card.h > 0.0 { card.h } else { fh };
                    (card.x, card.y, w * card.zoom, h * card.zoom)
                })
                .collect();
            tile(
                scene,
                *rect,
                preset.name,
                preset.blurb,
                board.preset == *id,
                None,
                &cards,
            );
        } else if let Some(user) = users.iter().find(|user| user.id == *id) {
            let entry = board.saved.iter().find(|entry| {
                entry.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
            });
            let cards: Vec<(f32, f32, f32, f32)> = entry
                .and_then(|entry| entry.get("cards"))
                .and_then(serde_json::Value::as_array)
                .map(|entries| {
                    super::desktop::preset_cards(entries)
                        .iter()
                        .map(|card| (card.wx, card.wy, card.bw * card.zoom, card.bh * card.zoom))
                        .collect()
                })
                .unwrap_or_default();
            let blurb = saved_blurb(user.saved_ms);
            tile(
                scene,
                *rect,
                &user.name,
                &blurb,
                board.preset == *id,
                None,
                &cards,
            );
            // Remove affordance (top-right corner, matches hit area).
            let del = Rect {
                x: rect.right() - dp(scale, 32.0),
                y: rect.y,
                w: dp(scale, 32.0),
                h: dp(scale, 32.0),
            };
            paint_icon_button(scene, del, "close", false, a(1.0), theme, scale);
        }
    }

    if let (Some(confirm), Some((_, name))) = (layout.layout_confirm, panel.doomed.clone()) {
        scene.round_rect(
            confirm.x,
            confirm.y,
            confirm.w,
            confirm.h,
            dp(scale, 20.0),
            rgba(theme.error_container, a(1.0)),
        );
        let label = format!("Delete \"{name}\"?");
        text(
            scene,
            confirm.x + dp(scale, 16.0),
            confirm.cy(),
            &fit_text(&label, dp(scale, 14.0).max(10.0), 500, confirm.w * 0.5),
            dp(scale, 14.0).max(10.0),
            500,
            rgba(theme.on_error_container, a(1.0)),
            SceneTextAnchor::Start,
        );
        let keep = Rect {
            x: confirm.right() - dp(scale, 180.0),
            y: confirm.y + dp(scale, 8.0),
            w: dp(scale, 84.0),
            h: confirm.h - dp(scale, 16.0),
        };
        let drop = Rect {
            x: confirm.right() - dp(scale, 88.0),
            y: keep.y,
            w: dp(scale, 80.0),
            h: keep.h,
        };
        text(
            scene,
            keep.cx(),
            keep.cy(),
            "Keep",
            dp(scale, 13.0).max(9.0),
            600,
            rgba(theme.on_error_container, a(1.0)),
            SceneTextAnchor::Center,
        );
        scene.round_rect(
            drop.x,
            drop.y,
            drop.w,
            drop.h,
            drop.h * 0.5,
            rgba(theme.error, a(1.0)),
        );
        text(
            scene,
            drop.cx(),
            drop.cy(),
            "Delete",
            dp(scale, 13.0).max(9.0),
            600,
            rgba(theme.on_error, a(1.0)),
            SceneTextAnchor::Center,
        );
    }
}

fn saved_blurb(saved_ms: i64) -> String {
    if saved_ms <= 0 {
        return "Saved layout".to_string();
    }
    let moment = bwliss_shell::widgets::DateTime::from_unix(saved_ms.div_euclid(1000), 0);
    format!("Saved {} {}", moment.day, moment.month_name())
}

/// Pane scrollbar: thin track line with a Settings-style thumb that
/// thickens on hover and turns accent while held/dragged.
fn paint_panel_scrollbar(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    theme: &ThemePalette,
    layout: &super::desktop::PanelLayout,
    a: impl Fn(f32) -> f32,
    scale: f32,
) {
    let Some(metrics) = glint::widgets::scrollbar_metrics(
        layout.scrollbar,
        layout.panes.h,
        layout.content_h,
        adapter.input.panel.scroll,
        dp(scale, 36.0),
    ) else {
        return;
    };
    let hovered = adapter.input.panel.hover == Some(PanelHit::Scrollbar);
    let pressed = adapter.input.panel.pressed == Some(PanelHit::Scrollbar);
    let hover_t = adapter.input.control_spring(
        "panel:sb:hover".to_string(),
        if hovered || pressed { 1.0 } else { 0.0 },
    );
    let press_t = adapter.input.control_spring(
        "panel:sb:press".to_string(),
        if pressed { 1.0 } else { 0.0 },
    );
    let track = layout.scrollbar;
    scene.round_rect(
        track.cx() - dp(scale, 1.5),
        track.y,
        dp(scale, 3.0),
        track.h,
        dp(scale, 1.5),
        rgba(theme.on_surface, a(0.10)),
    );
    glint::widgets::scrollbar_animated(
        scene,
        metrics,
        theme,
        hover_t,
        press_t,
        dp(scale, 5.0),
        dp(scale, 11.0),
    );
}

fn paint_panel_foot(
    scene: &mut Scene,
    theme: &ThemePalette,
    layout: &super::desktop::PanelLayout,
    a: impl Fn(f32) -> f32,
    scale: f32,
) {
    let divider_y = layout.sheet.bottom() - layout.foot_h;
    // Real footer background: the band gets its own opaque fill so
    // pane content (and the desktop behind the glass sheet) never
    // shows through the Settings/Done row.
    let foot = Rect {
        x: layout.sheet.x,
        y: divider_y,
        w: layout.sheet.w,
        h: layout.foot_h,
    };
    scene.round_rect(
        foot.x,
        foot.y,
        foot.w,
        foot.h,
        layout.radius,
        rgba(theme.surface_container, a(1.0)),
    );
    if let Some(rect) = scene.rects.last_mut() {
        rect.radii = [0.0, 0.0, layout.radius, layout.radius];
    }
    scene.round_rect(
        layout.sheet.x + dp(scale, 20.0),
        divider_y,
        layout.sheet.w - dp(scale, 40.0),
        1.0,
        0.0,
        rgba(theme.outline_variant, a(0.6)),
    );
    let settings = layout.settings_btn;
    let size = dp(scale, 14.0).max(10.0);
    let text_w = "Settings".chars().count() as f32 * size * 0.58;
    let total = dp(scale, 20.0) + dp(scale, 8.0) + text_w;
    let start_x = settings.x + (settings.w - total) * 0.5;
    icon(
        scene,
        start_x + dp(scale, 10.0),
        settings.cy(),
        dp(scale, 20.0).max(11.0),
        "settings",
        rgba(theme.primary, a(1.0)),
        false,
    );
    text(
        scene,
        start_x + dp(scale, 20.0) + dp(scale, 8.0),
        settings.cy(),
        "Settings",
        size,
        600,
        rgba(theme.primary, a(1.0)),
        SceneTextAnchor::Start,
    );
    let done = layout.done_btn;
    scene.round_rect(
        done.x,
        done.y,
        done.w,
        done.h,
        done.h * 0.5,
        rgba(theme.primary, a(1.0)),
    );
    let text_w = "Done".chars().count() as f32 * size * 0.58;
    let total = dp(scale, 20.0) + dp(scale, 6.0) + text_w;
    let start_x = done.x + (done.w - total) * 0.5;
    icon(
        scene,
        start_x + dp(scale, 10.0),
        done.cy(),
        dp(scale, 20.0).max(11.0),
        "check",
        rgba(theme.on_primary, a(1.0)),
        true,
    );
    text(
        scene,
        start_x + dp(scale, 20.0) + dp(scale, 6.0),
        done.cy(),
        "Done",
        size,
        600,
        rgba(theme.on_primary, a(1.0)),
        SceneTextAnchor::Start,
    );
}

/// The carried gallery ghost with its snap guides.
#[allow(clippy::too_many_arguments)]
pub fn paint_ghost(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    data: &WidgetData,
    theme: &ThemePalette,
    look: &LookConfig,
    surface_alpha: f32,
) {
    let Some(ghost) = adapter.input.panel.ghost.clone() else {
        return;
    };
    if let Some(gx) = ghost.guide_x {
        scene.round_rect(
            gx,
            0.0,
            1.0,
            adapter.input.edit_state().screen_h.max(1.0),
            0.0,
            rgba(theme.primary, 0.65),
        );
    }
    if let Some(gy) = ghost.guide_y {
        scene.round_rect(
            0.0,
            gy,
            adapter.input.edit_state().screen_w.max(1.0),
            1.0,
            0.0,
            rgba(theme.primary, 0.65),
        );
    }
    let s = ghost.scale();
    let x = ghost.x + ghost.grab_x - ghost.grab_x * s;
    let y = ghost.y + ghost.grab_y - ghost.grab_y * s;
    let thumb = Rect {
        x,
        y,
        w: ghost.nat_w * s,
        h: ghost.nat_h * s,
    };
    let mut inst = WidgetInstance {
        uid: String::new(),
        kind: ghost.kind,
        variant: ghost.variant.clone(),
        wx: 0.0,
        wy: 0.0,
        bw: 0.0,
        bh: 0.0,
        zoom: 1.0,
        z_order: 0,
        pinned: false,
        screen_name: String::new(),
        opts: Default::default(),
    };
    let (bw, bh) = ghost.kind.fresh_size(&ghost.variant, board.laid_scale);
    inst.bw = bw;
    inst.bh = bh;
    paint_preview(
        adapter,
        scene,
        theme,
        data,
        look,
        board.laid_scale,
        surface_alpha,
        &inst,
        thumb,
        ghost.fade * 0.95,
    );
}

/// The empty-desktop menu card (single level).
pub fn paint_desktop_menu(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    theme: &ThemePalette,
    w: f32,
    h: f32,
    surface_alpha: f32,
) {
    let scale = adapter.input.scale();
    let state = adapter.input.desktop_menu.clone();
    let reveal = state.reveal.value.clamp(0.0, 1.0);
    if reveal <= 0.01 && !state.open {
        return;
    }
    let layout = desktop_layout(&state, w, h, scale, adapter.input.reserved);
    let card = layout.card;
    let opacity = reveal;
    let mut menu = Scene::new([0.0; 4]);
    let sheet_alpha = surface_alpha.clamp(0.55, 0.86);
    // Painted by the shared libglint menu core (DesktopContextMenu):
    // same glass popup card, rows, checks and state layers as every
    // other menu; geometry stays desktop_layout's so routing and
    // painting keep agreeing row-for-row.
    let metrics = glint::menu::MenuMetrics {
        pad: 6.0,
        row_h: 38.0,
        sep_h: 9.0,
        heading_h: 26.0,
        radius: 16.0,
        icon_size: 18.0,
        font_size: 12.5,
        hint_size: 12.0,
        min_w: 200.0,
        max_w: 300.0,
    };
    let mut core = state.menu.core().clone();
    match state.lit {
        Some(lit) => core.set_focus(state.entry_for_row(lit)),
        None => core.clear_focus(),
    }
    core.paint_at(
        &mut menu,
        card,
        state.anchor,
        1.0,
        opacity,
        scale,
        &metrics,
        theme,
        sheet_alpha,
    );
    let anchor = (
        state.anchor.0.clamp(card.x, card.right()),
        state.anchor.1.clamp(card.y, card.bottom()),
    );
    scene.append_scaled_transformed(&menu, anchor, 0.94 + 0.06 * reveal, (0.0, 0.0), 1.0);
}

/// The immersive edit toolbar.
pub fn paint_toolbar(
    adapter: &mut WidgetAdapter,
    scene: &mut Scene,
    board: &WidgetBoard,
    theme: &ThemePalette,
    w: f32,
    h: f32,
    surface_alpha: f32,
) {
    let input = &adapter.input;
    if !input.edit_state().is_active() {
        return;
    }
    let scale = input.scale();
    let reveal = input.shade.value.clamp(0.0, 1.0);
    if reveal <= 0.01 {
        return;
    }
    let changed = input.changed_now(board);
    let layout = toolbar_layout(
        w,
        h,
        scale,
        input.bar_bottom,
        input.top_clear,
        input.bottom_clear,
        input.toolbar_can_undo(),
        changed,
    );
    let dy = (1.0 - reveal) * dp(scale, 28.0) * if input.bar_bottom { -1.0 } else { 1.0 };
    let pill = Rect {
        y: layout.pill.y + dy,
        ..layout.pill
    };
    let sheet_alpha = surface_alpha.max(0.90);
    scene.round_rect(
        pill.x,
        pill.y,
        pill.w,
        pill.h,
        pill.h * 0.5,
        rgba(theme.surface_container, reveal * sheet_alpha),
    );
    // Lead block.
    let lead = Rect {
        y: layout.lead.y + dy,
        ..layout.lead
    };
    let d = dp(scale, 38.0);
    let circle_x = lead.x + dp(scale, 4.0);
    let circle_cy = lead.cy();
    scene.circle(
        circle_x + d * 0.5,
        circle_cy,
        d * 0.5,
        rgba(theme.primary, reveal * 0.16),
    );
    icon(
        scene,
        circle_x + d * 0.5,
        circle_cy,
        dp(scale, 20.0).max(11.0),
        "edit",
        rgba(theme.primary, reveal),
        true,
    );
    let tx = circle_x + d + dp(scale, 12.0);
    text(
        scene,
        tx,
        lead.cy() - dp(scale, 9.0),
        "Edit mode",
        dp(scale, 14.0).max(10.0),
        600,
        rgba(theme.on_surface, reveal),
        SceneTextAnchor::Start,
    );
    text(
        scene,
        tx,
        lead.cy() + dp(scale, 10.0),
        &fit_text(
            "Drag to move · right-click for options",
            dp(scale, 11.0).max(8.0),
            400,
            (lead.right() - tx - dp(scale, 4.0)).max(dp(scale, 40.0)),
        ),
        dp(scale, 11.0).max(8.0),
        400,
        rgba(theme.on_surface_variant, reveal),
        SceneTextAnchor::Start,
    );
    // Separator after lead.
    let sep_x = lead.right() + dp(scale, 6.0);
    scene.round_rect(
        sep_x,
        pill.cy() - dp(scale, 14.0),
        1.0,
        dp(scale, 28.0),
        0.0,
        rgba(theme.outline, reveal * 0.45),
    );

    for (index, (tool, rect)) in layout.tools.iter().enumerate() {
        let rect = Rect {
            y: rect.y + dy,
            ..*rect
        };
        let disabled = layout.disabled.get(index).copied().unwrap_or(false);
        let filled = *tool == ToolbarTool::Done;
        if filled {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                rgba(theme.primary, reveal),
            );
        }
        let hovered = input.toolbar_hover == Some(*tool);
        let pressed = input.toolbar_pressed == Some(*tool);
        if !filled && (hovered || pressed) {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                rgba(theme.on_surface, reveal * if pressed { 0.12 } else { 0.08 }),
            );
        }
        let ink = if disabled {
            rgba(theme.on_surface, reveal * 0.38)
        } else if filled {
            rgba(theme.on_primary, reveal)
        } else {
            rgba(theme.on_surface, reveal)
        };
        let size = dp(scale, 14.0).max(10.0);
        let text_w = tool.label().chars().count() as f32 * size * 0.58;
        let total = dp(scale, 20.0) + dp(scale, 8.0) + text_w;
        let start_x = rect.cx() - total * 0.5;
        icon(
            scene,
            start_x + dp(scale, 10.0),
            rect.cy(),
            dp(scale, 20.0).max(11.0),
            tool.glyph(),
            ink,
            filled,
        );
        text(
            scene,
            start_x + dp(scale, 20.0) + dp(scale, 8.0),
            rect.cy(),
            tool.label(),
            size,
            500,
            ink,
            SceneTextAnchor::Start,
        );
    }
}
