// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared Control Centre slider painting (Lucid `Slider.qml` geometry).

use super::*;
use super::super::SliderLayout;

/// Horizontal Lucid slider used in subviews and custom layouts
/// (`CcLyingSlider` plain look).
#[allow(clippy::too_many_arguments)]
pub fn paint_generic_horizontal_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    theme: &ThemePalette,
    look: &LookConfig,
    slider: &SliderLayout,
    target_slider: ControlCentreSlider,
    percent: u8,
    muted: bool,
    glyph: &str,
) {
    let _ = percent;
    let state = anim.slider(model, target_slider);
    let icon_slider = (!matches!(target_slider, ControlCentreSlider::Brightness))
        .then_some(target_slider);
    paint_lucid_horizontal_slider(
        scene,
        model,
        &state,
        theme,
        look,
        slider.row,
        slider.track,
        glyph,
        muted,
        icon_slider,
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

/// Standing (vertical) Lucid slider: `CcStandingSlider` rotates the same
/// `Slider.qml` -90°, so the track is 38dp wide (growing to 40dp hot), the
/// handle is a 50dp horizontal pill (4dp thick → 6dp hot → 2dp pressed), and
/// the fill rises from the bottom.
#[allow(clippy::too_many_arguments)]
pub fn paint_vertical_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    theme: &ThemePalette,
    look: &LookConfig,
    entry: &CustomSliderLayout,
    percent: u8,
    muted: bool,
    glyph: &str,
) {
    let _ = percent;
    let layout = &entry.layout;
    let state = anim.slider(model, entry.slider);
    let frac = (state.value.value() / 100.0).clamp(0.0, 1.0);
    let cx = layout.bar.cx();
    let top = layout.bar.y;
    let bottom = layout.bar.bottom();
    let span = layout.bar.h.max(2.0);

    let track_h_base = look.dp(38.0).max(16.0);
    let handle_h_base = look.dp(50.0).max(32.0);
    let outer_r = look.dp(12.0).max(4.0);
    let inner_r = look.dp(2.0).max(1.0);
    let gap = look.dp(5.0).max(2.0);
    let hover_grow = look.dp(2.0).max(1.0);

    let grow = state.grow.value();
    let track_thick = (track_h_base + grow * hover_grow).max(2.0);
    let handle_len = (handle_h_base + grow * hover_grow * 2.0).max(4.0);
    let outer_r_now = if outer_r >= track_h_base * 0.5 {
        track_thick * 0.5
    } else {
        outer_r
    };
    let handle_thick = look.dp(state.width.value().clamp(1.0, 12.0)).max(1.0);
    let state_alpha = state.state.value().clamp(0.0, 1.0) * STATE_HOVER;

    let active = if muted {
        super::super::paint::outline_strong(theme)
    } else {
        rgba(theme.primary, 1.0)
    };
    let inactive = color_alpha(
        rgba(theme.surface_container_highest, 1.0),
        glass_alpha(look),
    );

    // Original Slider handle centre maps to screen y = bottom - handleX.
    let handle_y = bottom - (handle_thick * 0.5 + frac * (span - handle_thick));
    let left = (bottom - handle_y) - handle_thick * 0.5 - gap;
    let active_h = left.max(0.0);
    let active_y = (bottom - active_h).max(top);
    let inactive_h = ((handle_y - handle_thick * 0.5 - gap) - top).max(0.0);
    let track_x = cx - track_thick * 0.5;

    // Active fill rises from the bottom; outer corners at the bottom end,
    // 2dp inner corners where it meets the handle gap.
    if active_h > 0.5 {
        scene.round_rect_radii(
            track_x,
            active_y,
            track_thick,
            active_h.min(span),
            [inner_r, inner_r, outer_r_now, outer_r_now],
            active,
        );
    }
    // Inactive segment hangs from the top down to the handle gap.
    if inactive_h > 0.5 {
        scene.round_rect_radii(
            track_x,
            top,
            track_thick,
            inactive_h.min(span),
            [outer_r_now, outer_r_now, inner_r, inner_r],
            inactive,
        );
        if state_alpha > 0.001 {
            scene.round_rect_radii(
                track_x,
                top,
                track_thick,
                inactive_h.min(span),
                [outer_r_now, outer_r_now, inner_r, inner_r],
                color_alpha(rgba(theme.on_surface, 1.0), state_alpha),
            );
        }
        if inactive_h > look.dp(14.0) {
            let dot = look.dp(4.0).max(2.0);
            let margin = look.dp(3.0).max((track_thick - dot) * 0.5);
            let dot_y = top + margin;
            scene.round_rect(
                cx - dot * 0.5,
                dot_y,
                dot,
                dot,
                dot * 0.5,
                active,
            );
        }
    }

    // Handle: horizontal pill across the vertical track.
    scene.round_rect(
        cx - handle_len * 0.5,
        handle_y - handle_thick * 0.5,
        handle_len,
        handle_thick,
        handle_thick * 0.5,
        active,
    );

    // Icon upright, riding the bottom of the active fill when it fits, else
    // stepping just above the handle into the empty segment.
    if !glyph.is_empty() && track_h_base >= look.dp(28.0) {
        let icon_size = look.dp(20.0).max(12.0);
        let fits_active = active_h >= track_h_base + look.dp(8.0);
        let nudge = if outer_r >= track_h_base * 0.5 {
            0.0
        } else {
            look.dp(2.0)
        };
        let start_from_bottom = if fits_active {
            0.0
        } else {
            (bottom - handle_y) + handle_thick * 0.5 + gap
        };
        let center_from_bottom =
            start_from_bottom + ((track_h_base - icon_size) * 0.5).round() + nudge + icon_size * 0.5;
        let icon_cy = bottom - center_from_bottom;
        let icon = Rect {
            x: cx - icon_size * 0.5,
            y: icon_cy - icon_size * 0.5,
            w: icon_size,
            h: icon_size,
        };
        if !matches!(entry.slider, ControlCentreSlider::Brightness) {
            let target = ControlCentreTarget::SliderIcon(entry.slider);
            if let Some(alpha) = target_state(model, &target) {
                let layer = look.dp(32.0).max(icon_size);
                scene.circle(cx, icon_cy, layer * 0.5, rgba(theme.on_surface, alpha));
            }
        }
        let ink = if fits_active {
            if muted {
                rgba(theme.on_surface, 1.0)
            } else {
                rgba(theme.on_primary, 1.0)
            }
        } else {
            rgba(theme.on_secondary_container, 1.0)
        };
        draw_icon(scene, icon, glyph, icon_size, ink);
    }

    // Drag bubble above the handle (CcStandingSlider).
    let bubble_alpha = state.bubble_opacity.value().clamp(0.0, 1.0);
    if bubble_alpha > 0.001 {
        let text = format!(
            "{}%",
            state.value.value().round().clamp(0.0, 100.0) as i32
        );
        let label_size = look.fs(13.0).max(10.0);
        let text_w = text_width(&text, label_size);
        let bw = look.dp(36.0).max(text_w + look.dp(20.0));
        let bh = look.dp(30.0).max(22.0);
        let by = handle_y - handle_len * 0.5 - bh - look.dp(8.0);
        scene.round_rect(
            cx - bw * 0.5,
            by,
            bw,
            bh,
            bh * 0.5,
            color_alpha(rgba(theme.inverse_surface, 1.0), bubble_alpha),
        );
        scene.text_anchored(
            cx,
            text_vcenter(by + bh * 0.5, label_size),
            text,
            label_size,
            500,
            color_alpha(rgba(theme.inverse_on_surface, 1.0), bubble_alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    if let Some(foot) = layout.foot {
        paint_slider_foot(scene, model, theme, look, foot, "speaker");
    }

    focus_outline(
        scene,
        layout.row,
        &ControlCentreTarget::Slider(entry.slider),
        model,
        theme,
        look.rad(12.0).max(8.0),
    );
}
