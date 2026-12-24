// SPDX-License-Identifier: LicenseRef-Unknown
//! Power and profile subview painting.

use super::super::capped_text;
use super::sliders::paint_generic_horizontal_slider;
use super::*;

pub fn paint_audio(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let sub = &layout.subview;
    let label_size = look.fs(10.5).max(8.5);
    scene.text(
        sub.header.x + look.dp(4.0),
        sub.label_y,
        "Output",
        label_size,
        620,
        rgba(theme.primary, 1.0),
        FontFamily::Sans,
    );
    if model.audio_outputs.is_empty() {
        scene.text_anchored(
            sub.header.x + sub.header.w * 0.5,
            sub.label_y + look.dp(28.0),
            if model.audio_loading {
                "Loading outputs…"
            } else {
                "No output devices"
            },
            look.fs(11.0).max(9.0),
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    for row in &sub.rows {
        let Some(sink) = model.audio_outputs.get(row.index) else {
            continue;
        };
        let target = ControlCentreTarget::AudioSink(row.index);
        let radius = look.rad(14.0).max(10.0);
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            if sink.is_default {
                color_alpha(rgba(theme.secondary_container, 1.0), 0.72)
            } else {
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.72)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                rgba(theme.on_surface, alpha * 0.65),
            );
        }
        focus_outline(scene, row.rect, &target, model, theme, radius);
        let icon_size = look.dp(28.0).max(22.0);
        draw_icon(
            scene,
            rect(
                row.rect.x + look.dp(10.0),
                row.rect.cy() - icon_size * 0.5,
                icon_size,
                icon_size,
            ),
            sink.glyph(),
            look.dp(17.0).max(13.0),
            if sink.is_default {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
        );
        let name_size = look.fs(12.0).max(9.5);
        let name_x = row.rect.x + look.dp(44.0);
        let meter = if sink.is_default {
            model.output_meter
        } else {
            None
        };
        let name_w = (row.rect.w - look.dp(if meter.is_some() { 132.0 } else { 64.0 })).max(40.0);
        scene.text(
            name_x,
            row.rect.cy() - line_height(name_size) * 0.75,
            capped_text(sink.display_label(), name_w, name_size),
            name_size,
            580,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let status = sink.status_text();
        if !status.is_empty() {
            let sub_size = look.fs(9.5).max(8.0);
            scene.text(
                name_x,
                row.rect.cy() + look.dp(2.0),
                capped_text(status, name_w, sub_size),
                sub_size,
                450,
                if sink.is_default {
                    rgba(theme.primary, 1.0)
                } else {
                    rgba(theme.on_surface_variant, 1.0)
                },
                FontFamily::Sans,
            );
        }
        if let Some(level) = meter {
            let w = look.dp(55.0);
            let gap = look.dp(2.0);
            let bar_w = (w - gap * 7.0) / 8.0;
            for i in 0..8 {
                let active = (f32::from(level) / 100.0 * 8.0 - i as f32).clamp(0.0, 1.0);
                let h = look.dp(6.0 + i as f32 * 1.4);
                scene.round_rect(
                    row.rect.right() - look.dp(42.0) - w + i as f32 * (bar_w + gap),
                    row.rect.cy() - h * 0.5,
                    bar_w,
                    h,
                    bar_w * 0.5,
                    rgba(theme.primary, 0.18 + 0.82 * active),
                );
            }
        }
        if sink.is_default {
            draw_icon(
                scene,
                rect(
                    row.rect.right() - look.dp(32.0),
                    row.rect.cy() - look.dp(10.0),
                    look.dp(20.0),
                    look.dp(20.0),
                ),
                "check",
                look.dp(17.0),
                rgba(theme.primary, 1.0),
            );
        }
    }
    if !model.audio_streams.is_empty() {
        let first_slider_y = sub
            .sliders
            .first()
            .map(|s| s.row.y)
            .unwrap_or(sub.body.y + 30.0);
        let section_y =
            (first_slider_y - line_height(look.fs(11.0).max(9.0)) - look.dp(10.0)).max(sub.label_y);
        scene.text(
            sub.header.x + look.dp(4.0),
            section_y,
            "App volume",
            label_size,
            620,
            rgba(theme.primary, 1.0),
            FontFamily::Sans,
        );
        let label_fs = look.fs(11.0).max(9.0);
        for (index, stream) in model.audio_streams.iter().enumerate() {
            let Some(slider) = sub.sliders.get(index) else {
                continue;
            };
            scene.text(
                slider.row.x + look.dp(4.0),
                (slider.row.y - line_height(label_fs) - look.dp(2.0)).max(section_y),
                capped_text(&stream.label(), slider.row.w - look.dp(8.0), label_fs),
                label_fs,
                550,
                rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
            );
            paint_generic_horizontal_slider(
                scene,
                model,
                anim,
                theme,
                look,
                slider,
                ControlCentreSlider::Stream(index),
                stream.volume,
                stream.muted,
                stream.glyph(),
            );
        }
    }
    if let Some(err) = model.audio_error.as_ref() {
        scene.text(
            sub.header.x + look.dp(4.0),
            sub.body.bottom() - line_height(look.fs(9.5).max(8.0)),
            capped_text(err, sub.header.w, look.fs(9.5).max(8.0)),
            look.fs(9.5).max(8.0),
            500,
            rgba(theme.error, 1.0),
            FontFamily::Sans,
        );
    }
}

// ---------------------------------------------------------------------------
// Power and profiles
// ---------------------------------------------------------------------------

pub fn paint_power(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let sub = &layout.subview;
    for row in &sub.rows {
        let Some(action) = PowerActionKind::ALL.get(row.index) else {
            continue;
        };
        let armed = model.power_armed == Some(*action);
        let target = ControlCentreTarget::PowerAction(*action);
        let radius = look.rad(14.0).max(10.0);
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            if armed {
                rgba(theme.error_container, 1.0)
            } else {
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.82)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                radius,
                if armed {
                    rgba(theme.on_error_container, alpha * 0.5)
                } else {
                    rgba(theme.on_surface, alpha)
                },
            );
        }
        focus_outline(scene, row.rect, &target, model, theme, radius);
        let fg = if armed {
            rgba(theme.on_error_container, 1.0)
        } else {
            rgba(theme.on_surface, 1.0)
        };
        draw_icon(
            scene,
            rect(
                row.rect.x + look.dp(12.0),
                row.rect.cy() - look.dp(10.0),
                look.dp(20.0),
                look.dp(20.0),
            ),
            action.icon(),
            look.dp(18.0),
            if armed {
                rgba(theme.on_error_container, 1.0)
            } else {
                rgba(theme.on_surface_variant, 1.0)
            },
        );
        let size = look.fs(12.0).max(10.0);
        scene.text(
            row.rect.x + look.dp(42.0),
            text_vcenter(row.rect.cy(), size),
            if armed {
                action.armed_label()
            } else {
                action.label()
            },
            size,
            600,
            fg,
            FontFamily::Sans,
        );
    }
}

pub fn paint_power_profile(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let sub = &layout.subview;
    let profiles = model.active_power_profiles();
    for row in &sub.rows {
        let Some(profile) = profiles.get(row.index) else {
            continue;
        };
        let selected = *profile == model.power_profile;
        let sel_t = anim.power_sel_for(*profile, selected);
        let target = ControlCentreTarget::PowerProfile(*profile);
        let radius = look.rad(14.0).max(10.0);
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            mix_rgba(
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.6),
                color_alpha(rgba(theme.secondary_container, 1.0), 0.85),
                sel_t,
            ),
        );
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
        let bubble = look.dp(30.0).max(24.0);
        scene.round_rect(
            row.rect.x + look.dp(9.0),
            row.rect.cy() - bubble * 0.5,
            bubble,
            bubble,
            look.rad(9.0).max(6.0),
            color_alpha(rgba(theme.primary, 1.0), 0.12 + 0.10 * sel_t),
        );
        draw_icon(
            scene,
            rect(
                row.rect.x + look.dp(9.0),
                row.rect.cy() - bubble * 0.5,
                bubble,
                bubble,
            ),
            profile.symbol(),
            look.dp(17.0),
            rgba(theme.primary, 1.0),
        );
        let name_x = row.rect.x + look.dp(9.0) + bubble + look.dp(10.0);
        let name_w = (row.rect.w - look.dp(9.0) - bubble - look.dp(10.0) - look.dp(42.0)).max(40.0);
        let name_size = look.fs(12.0).max(10.0);
        scene.text(
            name_x,
            row.rect.cy() - line_height(name_size) * 0.8,
            capped_text(profile.name(), name_w, name_size),
            name_size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let desc_size = look.fs(9.5).max(8.0);
        scene.text(
            name_x,
            row.rect.cy() + look.dp(2.0),
            capped_text(profile.description(), name_w, desc_size),
            desc_size,
            450,
            mix_rgba(
                rgba(theme.on_surface_variant, 1.0),
                rgba(theme.primary, 1.0),
                sel_t,
            ),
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
    let mut note_y = sub
        .rows
        .last()
        .map(|row| row.rect.bottom() + look.dp(4.0))
        .unwrap_or(sub.body.y);
    let note_size = look.fs(10.0).max(8.0);
    if let Some(reason) = model.power_degradation.as_ref() {
        let text = match reason.as_str() {
            "lap-detected" => "Performance is held back while the laptop sits on a lap.".to_owned(),
            "high-operating-temperature" => {
                "Performance is held back until the machine cools down.".to_owned()
            }
            other => format!("Performance is held back ({other})."),
        };
        scene.paragraph(
            sub.header.x + look.dp(4.0),
            note_y,
            text,
            note_size,
            450,
            rgba(theme.error, 1.0),
            sub.header.w - look.dp(8.0),
        );
        note_y += line_height(note_size) * 2.0;
    }
    if let Some(error) = model.power_error.as_ref() {
        scene.text(
            sub.header.x + look.dp(4.0),
            note_y,
            capped_text(error, sub.header.w, note_size),
            note_size,
            500,
            rgba(theme.error, 1.0),
            FontFamily::Sans,
        );
        note_y += line_height(note_size);
    }
    if model.power_game_mode {
        scene.text(
            sub.header.x + look.dp(4.0),
            note_y,
            "Game mode is on, and may set a profile of its own when it turns off.",
            note_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
    }
}
