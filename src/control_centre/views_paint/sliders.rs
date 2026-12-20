// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared slider painting.

use super::*;
use super::super::SliderLayout;

pub fn paint_slider_bar(
    scene: &mut Scene,
    look: &LookConfig,
    slider: &SliderLayout,
    percent: u8,
    muted: bool,
    theme: &ThemePalette,
) {
    let inactive = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92);
    let active = if muted {
        rgba(theme.outline, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    let progress = (percent.min(100) as f32 / 100.0).clamp(0.0, 1.0);
    crate::render::slider::Slider {
        track: Rect {
            x: slider.track.x,
            w: slider.track.w,
            ..slider.bar
        },
        handle_w: look.dp(4.0),
        handle_h: look.dp(36.0).min(slider.row.h),
        gap: look.dp(5.0),
        active,
        inactive,
    }
    .paint(scene, progress, None);
}

pub fn paint_generic_horizontal_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    slider: &SliderLayout,
    target_slider: ControlCentreSlider,
    percent: u8,
    muted: bool,
    glyph: &str,
) {
    let icon_target = ControlCentreTarget::SliderIcon(target_slider);
    if let Some(alpha) = target_state(model, &icon_target) {
        scene.circle(
            slider.icon.cx(),
            slider.icon.cy(),
            slider.icon.w * 0.5,
            rgba(theme.on_surface, alpha),
        );
    }
    draw_icon(
        scene,
        slider.icon,
        glyph,
        look.dp(19.0).max(15.0).min(slider.icon.w),
        if muted {
            rgba(theme.on_surface_variant, 1.0)
        } else {
            rgba(theme.primary, 1.0)
        },
    );
    paint_slider_bar(scene, look, slider, percent, muted, theme);
    let value_size = look.fs(11.0).max(9.0);
    scene.text_anchored(
        slider.value.right() - look.dp(2.0).max(1.0),
        text_vcenter(slider.row.cy(), value_size),
        format!("{}%", percent.min(100)),
        value_size,
        600,
        if muted {
            rgba(theme.on_surface_variant, 1.0)
        } else {
            rgba(theme.on_surface, 1.0)
        },
        FontFamily::Mono,
        TextAnchor::End,
    );
    focus_outline(
        scene,
        slider.row,
        &ControlCentreTarget::Slider(target_slider),
        model,
        theme,
        look.rad(10.0).max(6.0),
    );
}

pub fn paint_vertical_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    entry: &CustomSliderLayout,
    percent: u8,
    muted: bool,
    glyph: &str,
) {
    let slider = &entry.layout;
    let track = slider.bar;
    let inactive = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92);
    let active = if muted {
        rgba(theme.outline, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    scene.round_rect(
        track.x,
        track.y,
        track.w,
        track.h,
        track.w * 0.5,
        inactive,
    );
    let fill_h = track.h * (percent.min(100) as f32 / 100.0);
    if fill_h > 1.0 {
        scene.round_rect(
            track.x,
            track.bottom() - fill_h,
            track.w,
            fill_h,
            track.w * 0.5,
            active,
        );
    }
    let handle_h = look.dp(6.0).max(4.0).min(track.h * 0.5);
    let handle_y = (track.bottom() - fill_h - handle_h * 0.5)
        .clamp(track.y - handle_h * 0.5, track.bottom() - handle_h * 0.5);
    scene.round_rect(
        track.x - 3.0,
        handle_y,
        track.w + 6.0,
        handle_h,
        handle_h * 0.5,
        rgba(theme.on_surface, 0.92),
    );
    let icon_target = ControlCentreTarget::SliderIcon(entry.slider);
    if let Some(alpha) = target_state(model, &icon_target) {
        scene.circle(
            slider.icon.cx(),
            slider.icon.cy(),
            slider.icon.w * 0.5,
            rgba(theme.on_surface, alpha),
        );
    }
    draw_icon(
        scene,
        slider.icon,
        glyph,
        look.dp(20.0).max(15.0).min(slider.icon.w),
        if muted {
            rgba(theme.on_surface_variant, 1.0)
        } else {
            rgba(theme.primary, 1.0)
        },
    );
    scene.text_anchored(
        slider.row.cx(),
        text_vcenter(slider.value.y + slider.value.h * 0.5, look.fs(10.0).max(8.0)),
        format!("{}%", percent.min(100)),
        look.fs(10.0).max(8.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Mono,
        TextAnchor::Center,
    );
    focus_outline(
        scene,
        slider.row,
        &ControlCentreTarget::Slider(entry.slider),
        model,
        theme,
        look.rad(12.0).max(8.0),
    );
}
