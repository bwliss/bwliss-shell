// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared small controls (buttons, chips, icons) built from Glint widgets.

use super::super::capped_text;
use super::*;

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
    let fill = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.82);
    let ink = rgba(theme.on_surface, 1.0);
    let _ = radius;
    if let Some(glyph) = glyph {
        glint::widgets::label_button(
            scene,
            rect,
            Some(glyph),
            "",
            fill,
            ink,
            look.fs(10.0).max(8.0),
            600,
            look.dp(16.0).max(12.0).min(rect.w * 0.8),
            1.0,
        );
    } else {
        let size = look.fs(10.0).max(8.0);
        glint::widgets::label_button(
            scene,
            rect,
            None,
            &capped_text(label, rect.w - look.dp(6.0), size),
            fill,
            ink,
            size,
            600,
            0.0,
            1.0,
        );
    }
    if let Some(alpha) = target_state(model, target) {
        let r = look.rad(10.0).max(6.0);
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            r,
            rgba(theme.on_surface, alpha),
        );
    }
    focus_outline(scene, rect, target, model, theme, look.rad(10.0).max(6.0));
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
    let fill = if primary {
        rgba(theme.primary, 1.0)
    } else {
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.9)
    };
    let ink = if primary {
        rgba(theme.on_primary, 1.0)
    } else {
        rgba(theme.on_surface, 1.0)
    };
    let size = look.fs(11.0).max(9.0);
    glint::widgets::label_button(scene, rect, None, label, fill, ink, size, 600, 0.0, 1.0);
    if let Some(alpha) = target_state(model, target) {
        let radius = rect.h * 0.5;
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            color_alpha(ink, alpha),
        );
    }
    focus_outline(scene, rect, target, model, theme, look.dp(12.0).max(8.0));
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
    let fill = if active {
        color_alpha(rgba(theme.secondary_container, 1.0), 0.9)
    } else {
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.7)
    };
    let radius = look.rad(10.0).max(6.0);
    let size = look.fs(10.0).max(8.0);
    glint::widgets::label_button(
        scene,
        rect,
        None,
        &capped_text(label, rect.w - look.dp(8.0), size),
        fill,
        rgba(theme.on_surface, 1.0),
        size,
        550,
        0.0,
        1.0,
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
    let fill = color_alpha(rgba(theme.surface_container_high, 1.0), 0.88);
    let ink = rgba(theme.on_surface, 1.0);
    let _ = radius;
    let size = look.fs(12.0).max(10.0);
    glint::widgets::label_button(
        scene,
        r,
        trailing_glyph,
        &capped_text(label, r.w - look.dp(42.0), size),
        fill,
        ink,
        size,
        600,
        look.dp(17.0),
        1.0,
    );
    if let Some(alpha) = target_state(model, target) {
        scene.round_rect(r.x, r.y, r.w, r.h, radius, rgba(theme.on_surface, alpha));
    }
    focus_outline(scene, r, target, model, theme, radius);
}
