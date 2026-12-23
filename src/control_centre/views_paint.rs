// SPDX-License-Identifier: LicenseRef-Unknown
//! Scene painting for Control Centre subviews, shared main-view blocks,
//! PanelStudio and custom main layouts.

use bwliss_shell::design::{STATE_FOCUS, STATE_HOVER, STATE_PRESSED};
use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{
    line_height, text_vcenter, FontFamily, Rgba, Scene, TextAnchor,
};

use super::views::{
    rect, CustomBlockLayout, CustomSliderLayout, CustomTileLayout, PasswordLayout,
    StudioBlockRowLayout, StudioTileRowLayout,
};
use super::{
    color_alpha, draw_icon, draw_media, draw_shape_morph_tile, draw_slider, gauge_readings,
    glass_alpha, mix_rgba, paint_gauge, paint_lucid_horizontal_slider, paint_slider_foot,
    rgba, text_width, ControlCentreAnim, ControlCentreBlockKind, ControlCentreHit,
    ControlCentreLayout, ControlCentreModel, ControlCentreSlider, ControlCentreTarget,
    ControlCentreView, GaugeRole, NightLightSchedule, PowerActionKind, PowerProfile, WeatherReport,
};

pub fn target_state(model: &ControlCentreModel, target: &ControlCentreTarget) -> Option<f32> {
    if model.pressed_target.as_ref() == Some(target) {
        Some(STATE_PRESSED)
    } else if model.hover_target.as_ref() == Some(target) {
        Some(STATE_HOVER)
    } else if let ControlCentreTarget::Main(hit) = target {
        if model.pressed == Some(*hit) {
            Some(STATE_PRESSED)
        } else if model.hover == Some(*hit) {
            Some(STATE_HOVER)
        } else {
            None
        }
    } else {
        None
    }
}

fn focused(model: &ControlCentreModel, target: &ControlCentreTarget) -> bool {
    model.focus.as_ref() == Some(target)
}

fn focus_outline(
    scene: &mut Scene,
    rect: Rect,
    target: &ControlCentreTarget,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    radius: f32,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    if focused(model, target) {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            1.5,
            [0.0; 4],
            color_alpha(rgba(theme.primary, 1.0), STATE_FOCUS.max(0.55)),
        );
    }
}

// ---------------------------------------------------------------------------
// Subview painting
// ---------------------------------------------------------------------------

pub fn paint_subview(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let mut body = Scene::new([0.0; 4]);
    match model.view {
        ControlCentreView::Wifi => paint_wifi(&mut body, model, theme, look, layout, anim),
        ControlCentreView::Bluetooth => paint_bluetooth(&mut body, model, theme, look, layout, anim),
        ControlCentreView::Audio => paint_audio(&mut body, model, theme, look, layout, anim),
        ControlCentreView::Power => paint_power(&mut body, model, theme, look, layout),
        ControlCentreView::PowerProfile => {
            paint_power_profile(&mut body, model, theme, look, layout, anim)
        }
        ControlCentreView::NightLight => paint_night_light(&mut body, model, theme, look, layout),
        ControlCentreView::Weather => paint_weather_view(&mut body, model, theme, look, layout),
        ControlCentreView::Network => paint_network_view(&mut body, model, theme, look, layout),
        ControlCentreView::Agenda => paint_agenda_view(&mut body, model, theme, look, layout),
        ControlCentreView::Studio => paint_studio(&mut body, model, theme, look, layout),
        ControlCentreView::Main => {}
    }
    paint_subview_header(scene, model, theme, look, layout, anim);
    scene.append_transformed(&body, (0.0, 0.0), 1.0);
}

fn paint_subview_header(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let sub = &layout.subview;
    let target = ControlCentreTarget::Back;
    if let Some(alpha) = target_state(model, &target) {
        scene.circle(
            sub.back.cx(),
            sub.back.cy(),
            sub.back.w * 0.5,
            rgba(theme.on_surface, alpha),
        );
    }
    focus_outline(
        scene,
        sub.back,
        &target,
        model,
        theme,
        sub.back.w * 0.5,
    );
    draw_icon(
        scene,
        sub.back,
        "arrow_back",
        look.dp(19.0).max(15.0).min(sub.back.w * 0.7),
        rgba(theme.on_surface, 1.0),
    );
    scene.text(
        sub.title_x,
        sub.title_y,
        model.view.title(),
        look.fs(15.0).max(12.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    if let Some(toggle) = sub.toggle {
        let target = ControlCentreTarget::SubviewToggle;
        let checked = match model.view {
            ControlCentreView::Wifi => model.wifi_subview_on(),
            ControlCentreView::Bluetooth => model.bluetooth_subview_on(),
            ControlCentreView::NightLight => model.night_light_active,
            _ => false,
        };
        let _ = checked;
        let blend = anim.subview_switch().clamp(0.0, 1.0);
        let track_fill = mix_rgba(
            rgba(theme.surface_container_highest, 1.0),
            rgba(theme.primary, 1.0),
            blend,
        );
        let radius = toggle.h * 0.5;
        scene.outlined_round_rect(
            toggle.x,
            toggle.y,
            toggle.w,
            toggle.h,
            radius,
            1.25,
            track_fill,
            rgba(theme.outline, 0.8),
        );
        let knob = toggle.h - 6.0;
        let knob_x = toggle.x + 3.0 + (toggle.w - knob - 6.0) * blend;
        let knob_fill = mix_rgba(
            rgba(theme.outline, 1.0),
            rgba(theme.on_primary, 1.0),
            blend,
        );
        scene.circle(knob_x + knob * 0.5, toggle.cy(), knob * 0.5, knob_fill);
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                toggle.x,
                toggle.y,
                toggle.w,
                toggle.h,
                radius,
                rgba(theme.on_surface, alpha),
            );
        }
        focus_outline(scene, toggle, &target, model, theme, radius);
    }
}


mod network;
mod power;
mod nightlight;
mod weather;
mod sliders;
mod controls;
mod studio;
mod custom;

pub use network::*;
pub use power::*;
pub use nightlight::*;
pub use weather::*;
#[allow(unused_imports)]
pub use sliders::*;
#[allow(unused_imports)]
pub use controls::*;
pub use studio::*;
pub use custom::*;
