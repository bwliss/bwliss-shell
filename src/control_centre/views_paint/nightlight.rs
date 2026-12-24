// SPDX-License-Identifier: LicenseRef-Unknown
//! Night-light subview and warmth slider painting.

use super::super::{capped_text, SliderLayout};
use super::*;

pub fn paint_night_light(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let sub = &layout.subview;
    let status_size = look.fs(11.0).max(9.0);
    let status = if !model.night_light_available {
        "hyprsunset is not installed, so the screen can't be warmed."
    } else if model.night_light_active {
        "On"
    } else {
        "Off"
    };
    let status_text = if model.night_light_active && model.night_light_available {
        format!("{}  ·  {} K", status, model.night_light_temperature)
    } else {
        status.to_owned()
    };
    scene.text(
        sub.header.x + look.dp(4.0),
        sub.label_y,
        capped_text(&status_text, sub.header.w - look.dp(8.0), status_size),
        status_size,
        600,
        if !model.night_light_available {
            rgba(theme.error, 1.0)
        } else if model.night_light_active {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        },
        FontFamily::Sans,
    );
    if let Some(slider) = sub.sliders.first() {
        paint_warmth_slider(scene, model, theme, look, slider);
        let labels_size = look.fs(9.5).max(8.0);
        scene.text(
            slider.row.x + look.dp(4.0),
            slider.row.bottom() - line_height(labels_size),
            "Cooler",
            labels_size,
            450,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
        scene.text_anchored(
            slider.row.right() - look.dp(28.0),
            slider.row.bottom() - line_height(labels_size),
            "Warmer",
            labels_size,
            450,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
            TextAnchor::End,
        );
    }
    for row in &sub.rows {
        let Some(schedule) = NightLightSchedule::ALL.get(row.index) else {
            continue;
        };
        let selected = *schedule == model.night_light_schedule;
        let target = ControlCentreTarget::NightLightSchedule(*schedule);
        let radius = look.rad(12.0).max(8.0);
        if selected {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.9),
            );
        }
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                rgba(theme.on_surface, alpha * 0.6),
            );
        }
        focus_outline(scene, row.rect, &target, model, theme, radius);
        let name_size = look.fs(12.0).max(9.5);
        scene.text(
            row.rect.x + look.dp(12.0),
            row.rect.cy() - line_height(name_size) * 0.8,
            schedule.name(),
            name_size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let desc_size = look.fs(9.5).max(8.0);
        let desc = match schedule {
            NightLightSchedule::Custom => format!(
                "{} to {}",
                clock_text(model.night_light_from_min),
                clock_text(model.night_light_to_min)
            ),
            other => other.description().to_owned(),
        };
        scene.text(
            row.rect.x + look.dp(12.0),
            row.rect.cy() + look.dp(2.0),
            capped_text(&desc, row.rect.w - look.dp(54.0), desc_size),
            desc_size,
            450,
            if selected {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
            FontFamily::Sans,
        );
        if let Some(radio) = row.trailing {
            scene.outlined_round_rect(
                radio.x,
                radio.y,
                radio.w,
                radio.h,
                radio.w * 0.5,
                2.0,
                [0.0; 4],
                if selected {
                    rgba(theme.primary, 1.0)
                } else {
                    rgba(theme.outline, 1.0)
                },
            );
            if selected {
                scene.circle(
                    radio.cx(),
                    radio.cy(),
                    radio.w * 0.22,
                    rgba(theme.primary, 1.0),
                );
            }
        }
    }
    if let Some(footer) = sub.footer {
        let target = ControlCentreTarget::OpenSettings;
        let size = look.fs(9.5).max(8.0);
        let color = if target_state(model, &target).is_some() || focused(model, &target) {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.9)
        };
        scene.text(
            footer.x + look.dp(4.0),
            text_vcenter(footer.cy(), size),
            "Hours and more in Settings",
            size,
            500,
            color,
            FontFamily::Sans,
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                footer.x,
                footer.y,
                footer.w,
                footer.h,
                look.rad(8.0),
                rgba(theme.on_surface, alpha * 0.4),
            );
        }
        focus_outline(scene, footer, &target, model, theme, look.rad(8.0));
    }
}

pub fn clock_text(minutes: u16) -> String {
    let h = (minutes / 60) % 24;
    let m = minutes % 60;
    format!("{h:02}:{m:02}")
}

pub fn kelvin_color(kelvin: u16) -> Rgba {
    let t = (kelvin.max(1000) as f32) / 100.0;
    let (r, g, b);
    if t <= 66.0 {
        r = 255.0;
        g = 99.470_8 * t.ln() - 161.119_57;
        b = if t <= 19.0 {
            0.0
        } else {
            138.517_73 * (t - 10.0).ln() - 305.044_8
        };
    } else {
        r = 329.698_73 * (t - 60.0).powf(-0.133_204_76);
        g = 288.122_17 * (t - 60.0).powf(-0.075_514_85);
        b = 255.0;
    }
    let c = |v: f32| v.clamp(0.0, 255.0) / 255.0;
    [c(r), c(g), c(b), 1.0]
}

pub fn paint_warmth_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    slider: &SliderLayout,
) {
    let target = ControlCentreTarget::Slider(ControlCentreSlider::NightLightTemperature);
    let percent = model.night_light_slider_percent();
    let track = slider.bar;
    let h = track.h.clamp(10.0, 18.0);
    let y = track.cy() - h * 0.5;
    let segments = 28usize;
    let alpha = if model.night_light_active { 1.0 } else { 0.55 };
    for i in 0..segments {
        let t = i as f32 / (segments - 1) as f32;
        let kelvin = (model.night_light_max_temp as f32
            - t * (model
                .night_light_max_temp
                .saturating_sub(model.night_light_min_temp) as f32))
            .round() as u16;
        let color = color_alpha(kelvin_color(kelvin), alpha);
        let seg_w = track.w / segments as f32 + 0.5;
        let x = track.x + i as f32 * track.w / segments as f32;
        scene.round_rect(
            x,
            y,
            seg_w,
            h,
            if i == 0 || i + 1 == segments {
                h * 0.5
            } else {
                0.0
            },
            color,
        );
    }
    let handle_x = track.x + (percent.min(100) as f32 / 100.0) * track.w;
    let handle_w = look.dp(6.0).max(4.0);
    let handle_h = look.dp(26.0).max(20.0).min(slider.row.h);
    scene.outlined_round_rect(
        (handle_x - handle_w * 0.5).clamp(track.x - handle_w * 0.5, track.right() - handle_w * 0.5),
        slider.row.cy() - handle_h * 0.5,
        handle_w,
        handle_h,
        handle_w * 0.5,
        2.0,
        rgba(theme.on_surface, 1.0),
        rgba(theme.surface, 1.0),
    );
    focus_outline(
        scene,
        slider.row,
        &target,
        model,
        theme,
        look.rad(10.0).max(6.0),
    );
}
