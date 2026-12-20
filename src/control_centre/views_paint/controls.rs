// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared small controls (buttons, chips, icons).

use super::*;
use super::super::capped_text;

pub fn paint_icon_button(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    glyph: Option<&str>,
    model: &ControlCentreModel,
    target: &ControlCentreTarget,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let radius = look.rad(10.0).max(6.0);
    scene.round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.82),
    );
    if let Some(alpha) = target_state(model, target) {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(theme.on_surface, alpha),
        );
    }
    focus_outline(scene, rect, target, model, theme, radius);
    if let Some(glyph) = glyph {
        draw_icon(
            scene,
            rect,
            glyph,
            look.dp(16.0).max(12.0).min(rect.w * 0.8),
            rgba(theme.on_surface, 1.0),
        );
    } else {
        let size = look.fs(10.0).max(8.0);
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), size),
            capped_text(label, rect.w - look.dp(6.0), size),
            size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

pub fn paint_text_button(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    model: &ControlCentreModel,
    target: &ControlCentreTarget,
    theme: &ThemePalette,
    look: &LookConfig,
    primary: bool,
) {
    let radius = rect.h * 0.5;
    let fill = if primary {
        rgba(theme.primary, 1.0)
    } else {
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.9)
    };
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, fill);
    if let Some(alpha) = target_state(model, target) {
        let ink = if primary {
            theme.on_primary
        } else {
            theme.on_surface
        };
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, rgba(ink, alpha));
    }
    focus_outline(scene, rect, target, model, theme, radius);
    let size = look.fs(11.0).max(9.0);
    scene.text_anchored(
        rect.cx(),
        text_vcenter(rect.cy(), size),
        label,
        size,
        600,
        if primary {
            rgba(theme.on_primary, 1.0)
        } else {
            rgba(theme.on_surface, 1.0)
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

pub fn paint_small_chip(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    model: &ControlCentreModel,
    target: &ControlCentreTarget,
    theme: &ThemePalette,
    look: &LookConfig,
    active: bool,
) {
    let radius = look.rad(10.0).max(6.0);
    scene.round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        if active {
            color_alpha(rgba(theme.secondary_container, 1.0), 0.9)
        } else {
            color_alpha(rgba(theme.surface_container_high, 1.0), 0.7)
        },
    );
    if let Some(alpha) = target_state(model, target) {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(theme.on_surface, alpha),
        );
    }
    focus_outline(scene, rect, target, model, theme, radius);
    let size = look.fs(10.0).max(8.0);
    scene.text_anchored(
        rect.cx(),
        text_vcenter(rect.cy(), size),
        capped_text(label, rect.w - look.dp(8.0), size),
        size,
        550,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

pub fn paint_button(
    scene: &mut Scene,
    r: Rect,
    label: &str,
    trailing_glyph: Option<&str>,
    model: &ControlCentreModel,
    target: &ControlCentreTarget,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let radius = look.rad(14.0).max(10.0);
    scene.round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        radius,
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.88),
    );
    if let Some(alpha) = target_state(model, target) {
        scene.round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            radius,
            rgba(theme.on_surface, alpha),
        );
    }
    focus_outline(scene, r, target, model, theme, radius);
    let size = look.fs(12.0).max(10.0);
    scene.text(
        r.x + look.dp(12.0),
        text_vcenter(r.cy(), size),
        capped_text(label, r.w - look.dp(42.0), size),
        size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    if let Some(glyph) = trailing_glyph {
        draw_icon(
            scene,
            rect(
                r.right() - look.dp(30.0),
                r.cy() - look.dp(10.0),
                look.dp(20.0),
                look.dp(20.0),
            ),
            glyph,
            look.dp(17.0),
            rgba(theme.on_surface_variant, 1.0),
        );
    }
}
