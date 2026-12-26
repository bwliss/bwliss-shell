// SPDX-License-Identifier: MPL-2.0
//! Shared Control Centre slider painting (Lucid `Slider.qml` geometry).

use super::super::SliderLayout;
use super::*;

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
    let icon_slider = (!matches!(
        target_slider,
        ControlCentreSlider::Brightness | ControlCentreSlider::Volume | ControlCentreSlider::Mic
    ))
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
    let active = if muted {
        super::super::paint::outline_strong(theme)
    } else {
        rgba(theme.primary, 1.0)
    };
    let inactive = color_alpha(
        rgba(theme.surface_container_highest, 1.0),
        glass_alpha(look),
    );
    let bubble_alpha = state.bubble_opacity.value().clamp(0.0, 1.0);
    let label = format!("{}%", state.value.value().round().clamp(0.0, 100.0) as i32);
    let bubble = (bubble_alpha > 0.001).then_some(glint::sliders::LucidBubble {
        label: &label,
        opacity: bubble_alpha,
        scale: state.bubble_scale.value(),
        fill: rgba(theme.inverse_surface, 1.0),
        ink: rgba(theme.inverse_on_surface, 1.0),
        font_size: look.fs(13.0).max(10.0),
    });
    let spec = glint::sliders::LucidSliderSpec {
        row: layout.row,
        track: layout.bar,
        fraction: frac,
        grow: state.grow.value(),
        handle_thickness: look.dp(state.width.value().clamp(1.0, 12.0)).max(1.0),
        active,
        inactive,
        state_alpha: state.state.value().clamp(0.0, 1.0) * STATE_HOVER,
        glyph: (!glyph.is_empty()).then_some(glyph),
        glyph_size: look.dp(20.0).max(12.0),
        glyph_active_ink: if muted {
            rgba(theme.on_surface, 1.0)
        } else {
            rgba(theme.on_primary, 1.0)
        },
        glyph_idle_ink: rgba(theme.on_secondary_container, 1.0),
        bubble,
        outer_radius: look.dp(12.0).max(4.0),
        inner_radius: look.dp(2.0).max(1.0),
        gap: look.dp(5.0).max(2.0),
        track_rest: look.dp(38.0).max(16.0),
        handle_rest: look.dp(50.0).max(32.0),
        track_grow: look.dp(2.0).max(1.0),
        handle_grow: look.dp(4.0).max(2.0),
        stop_dot: false,
    };
    glint::sliders::paint_lucid_vertical_slider(scene, &spec);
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
