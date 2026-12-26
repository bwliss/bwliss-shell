// SPDX-License-Identifier: MPL-2.0
//! Control Centre scene painting and view transitions.

use super::*;
use crate::render::icon_vcenter;

/// Lucid `Theme.outlineStrong` stand-in for a muted slider fill:
/// the outline nudged toward the palette's accent hue (no theme mutation).
pub fn outline_strong(theme: &ThemePalette) -> Rgba {
    mix_rgba(rgba(theme.outline, 1.0), rgba(theme.primary, 1.0), 0.22)
}

/// Paints a Lucid `lucidui/Slider.qml` (size `m`, plain look) horizontally.
///
/// Geometry and motion are taken straight from the QML: 38dp track growing to
/// 40dp when hot, 50dp handle growing to 54dp, handle thickness 4dp → 6dp hot
/// → 2dp pressed, 5dp gap, 12dp outer / 2dp inner radii, a 4dp stop dot at the
/// end of the empty track, an inset icon that steps across the handle when
/// the active fill is too short, and a value bubble that fades/scales in while
/// dragging instead of a persistent inline percentage.
#[allow(clippy::too_many_arguments)]
pub fn paint_lucid_horizontal_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &CcSliderAnim,
    theme: &ThemePalette,
    look: &LookConfig,
    row: Rect,
    track: Rect,
    glyph: &str,
    muted: bool,
    icon_slider: Option<ControlCentreSlider>,
) {
    let grow = anim.grow.value();
    let state_alpha = anim.state.value().clamp(0.0, 1.0) * STATE_HOVER;
    let pct = anim.value.value().clamp(0.0, 100.0);
    let fraction = pct / 100.0;
    let active = if muted {
        outline_strong(theme)
    } else {
        rgba(theme.primary, 1.0)
    };
    let inactive = color_alpha(
        rgba(theme.surface_container_highest, 1.0),
        glass_alpha(look),
    );
    let bubble_alpha = anim.bubble_opacity.value().clamp(0.0, 1.0);
    let label = format!("{}%", pct.round().clamp(0.0, 100.0) as i32);
    // Main-page bubbles are composited once above all controls.
    let bubble = (model.view != ControlCentreView::Main && bubble_alpha > 0.001).then_some(
        glint::sliders::LucidBubble {
            label: &label,
            opacity: bubble_alpha,
            scale: anim.bubble_scale.value(),
            fill: rgba(theme.inverse_surface, 1.0),
            ink: rgba(theme.inverse_on_surface, 1.0),
            font_size: look.fs(13.0).max(10.0),
        },
    );
    let glyph_active_ink = if muted {
        rgba(theme.on_surface, 1.0)
    } else {
        rgba(theme.on_primary, 1.0)
    };
    let spec = glint::sliders::LucidSliderSpec {
        row,
        track,
        fraction,
        grow,
        handle_thickness: look.dp(anim.width.value().clamp(1.0, 12.0)).max(1.0),
        active,
        inactive,
        state_alpha,
        glyph: (!glyph.is_empty()).then_some(glyph),
        glyph_size: look.dp(20.0).max(12.0),
        glyph_active_ink,
        glyph_idle_ink: rgba(theme.on_secondary_container, 1.0),
        bubble,
        outer_radius: look.dp(12.0).max(4.0),
        inner_radius: look.dp(2.0).max(1.0),
        gap: look.dp(5.0).max(2.0),
        track_rest: look.dp(38.0).max(16.0).min(row.h * 0.8),
        handle_rest: look.dp(50.0).max(32.0).min(row.h),
        track_grow: look.dp(2.0).max(1.0),
        handle_grow: look.dp(4.0).max(2.0),
        stop_dot: true,
    };
    glint::sliders::paint_lucid_horizontal_slider(scene, &spec);
    // Clickable inset icon state layer (CcLyingSlider's 32dp circle)
    // rendered after the track; the shared icon text still composites last.
    if let Some(icon_slider) = icon_slider {
        let target = ControlCentreTarget::SliderIcon(icon_slider);
        if let Some(alpha) = super::views_paint::target_state(model, &target) {
            let track_h_base = look.dp(38.0).max(16.0);
            let track_h_now = (track_h_base + grow * look.dp(2.0).max(1.0)).max(2.0);
            let handle_w_now = look.dp(anim.width.value().clamp(1.0, 12.0)).max(1.0);
            let track_w = track.w.max(1.0);
            let cy = row.cy();
            let handle_rel =
                handle_w_now * 0.5 + fraction.clamp(0.0, 1.0) * (track_w - handle_w_now);
            let gap = look.dp(5.0).max(2.0);
            let active_w = (handle_rel - handle_w_now * 0.5 - gap).max(0.0);
            let inactive_x = track.x + handle_rel + handle_w_now * 0.5 + gap;
            let icon_size = look.dp(20.0).max(12.0);
            let fits_active = active_w >= track_h_base + look.dp(8.0);
            let base_x = if fits_active { track.x } else { inactive_x };
            let icon_x = base_x + ((track_h_base - icon_size) * 0.5).round();
            let _ = track_h_now;
            let layer = look.dp(32.0).max(icon_size);
            scene.circle(
                icon_x + icon_size * 0.5,
                cy,
                layer * 0.5,
                rgba(theme.on_surface, alpha),
            );
        }
    }
}

/// Paints the trailing picker/foot button (Lucid `CcLyingSlider` foot).
pub fn paint_slider_foot(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    foot: Rect,
    glyph: &str,
) {
    let radius = look.rad(12.0).min(foot.h * 0.5);
    let fill = color_alpha(
        rgba(theme.surface_container_highest, 1.0),
        glass_alpha(look),
    );
    scene.round_rect(foot.x, foot.y, foot.w, foot.h, radius, fill);
    let target = ControlCentreTarget::OpenView(ControlCentreView::Audio);
    if let Some(alpha) = super::views_paint::target_state(model, &target) {
        scene.round_rect(
            foot.x,
            foot.y,
            foot.w,
            foot.h,
            radius,
            rgba(theme.on_surface, alpha),
        );
    }
    draw_icon(
        scene,
        foot,
        glyph,
        look.dp(20.0).max(14.0).min(foot.h * 0.62),
        rgba(theme.on_surface_variant, 1.0),
    );
}

pub fn draw_slider(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    slider: &SliderLayout,
    kind: SliderKind,
    percent: u8,
    muted: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let _ = percent;
    let glyph = match kind {
        SliderKind::Brightness => {
            let percent = anim.sliders[ControlCentreAnim::slider_index(kind)]
                .value
                .value()
                .round()
                .clamp(0.0, 100.0) as u8;
            if percent < 34 {
                "brightness_low"
            } else if percent < 67 {
                "brightness_medium"
            } else {
                "brightness_high"
            }
        }
        SliderKind::Volume => {
            let percent = anim.sliders[ControlCentreAnim::slider_index(kind)]
                .value
                .value()
                .round()
                .clamp(0.0, 100.0) as u8;
            if muted || percent == 0 {
                "volume_off"
            } else if percent < 34 {
                "volume_mute"
            } else if percent < 67 {
                "volume_down"
            } else {
                "volume_up"
            }
        }
    };
    let s = anim.sliders[ControlCentreAnim::slider_index(kind)];
    let icon_slider = None;
    paint_lucid_horizontal_slider(
        scene,
        model,
        &s,
        theme,
        look,
        slider.row,
        slider.track,
        glyph,
        muted,
        icon_slider,
    );
    if let Some(foot) = slider.foot {
        paint_slider_foot(scene, model, theme, look, foot, "speaker");
    }
}

/// Paints active slider percentage bubbles into a separate top overlay layer
/// so the bubble circle always renders above every track and icon glyph.
pub fn paint_slider_bubbles_overlay(
    overlay: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    if model.view != ControlCentreView::Main {
        return;
    }
    if anim.view_progress() < 0.999
        || (anim
            .sliders
            .iter()
            .all(|s| s.bubble_opacity.value() <= 0.001)
            && anim
                .extras
                .iter()
                .all(|(_, s)| s.bubble_opacity.value() <= 0.001))
    {
        return;
    }
    let layout = control_centre_layout(model, look);
    let sliders: Vec<_> = if let Some(custom) = layout.custom.as_ref() {
        custom
            .blocks
            .iter()
            .flat_map(|b| &b.sliders)
            .filter(|entry| !entry.vertical)
            .map(|entry| (entry.slider, &entry.layout))
            .collect()
    } else {
        vec![
            (ControlCentreSlider::Brightness, &layout.brightness),
            (ControlCentreSlider::Volume, &layout.volume),
        ]
    };
    for (id, slider) in sliders {
        let s = anim.slider(model, id);
        let opacity = s.bubble_opacity.value().clamp(0.0, 1.0);
        if opacity <= 0.001 {
            continue;
        }
        let pct = s.value.value().clamp(0.0, 100.0);
        let f = (pct / 100.0).clamp(0.0, 1.0);
        let handle_thick = look.dp(s.width.value().clamp(1.0, 12.0)).max(1.0);
        let handle_x =
            slider.track.x + handle_thick * 0.5 + f * (slider.track.w.max(1.0) - handle_thick);
        let label = format!("{}%", pct.round() as i32);
        let font_size = look.fs(13.0).max(10.0);
        let text_w = glint::field::advance_width(&label, font_size);
        let full_w = 36.0_f32.max(text_w + 20.0);
        let full_h = 30.0_f32.max(font_size * 2.1);
        let scale = s.bubble_scale.value().clamp(0.3, 1.4);
        let bw = full_w * scale;
        let bh = full_h * scale;
        let bottom = (slider.row.y - 8.0).max(layout.panel.y + bh + 4.0);
        let handle_x = handle_x.clamp(layout.panel.x + 0.5 * bw, layout.panel.right() - 0.5 * bw);
        let bx = handle_x - bw * 0.5;
        let by = bottom - bh;
        let fill = rgba(theme.inverse_surface, opacity);
        let ink = rgba(theme.inverse_on_surface, opacity);
        overlay.round_rect(bx, by, bw, bh, bh * 0.5, fill);
        overlay.text_anchored(
            handle_x,
            text_vcenter(by + bh * 0.5, font_size * scale.max(0.5)),
            &label,
            font_size * scale.max(0.5),
            500,
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

pub fn draw_big_tile(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    layout: &BigTileLayout,
    tile: ControlTile,
    key: &str,
    name: &str,
    subtitle: &str,
    glyph: &str,
    checked: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let hit = ControlCentreHit::Tile(tile);
    let on_primary = rgba(theme.on_primary, 1.0);
    let ct = anim.tile_blend(key, checked);
    let rt = anim.tile_radius_t(key, checked);
    let pop = 1.0 + 0.14 * anim.tile_pop(key);
    let pill_r = layout.rect.h * 0.5;
    let active_r = look.rad(20.0).max(12.0);
    let radius = (pill_r + (active_r - pill_r) * rt).clamp(look.dp(10.0), pill_r);
    let fill = mix_rgba(
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
        rgba(theme.primary, 1.0),
        ct,
    );
    scene.round_rect(
        layout.rect.x,
        layout.rect.y,
        layout.rect.w,
        layout.rect.h,
        radius,
        fill,
    );
    if let Some(alpha) = state_layer(model, hit) {
        let layer = mix_rgba(
            rgba(theme.on_surface, alpha),
            rgba(theme.on_primary, alpha),
            ct,
        );
        scene.round_rect(
            layout.rect.x,
            layout.rect.y,
            layout.rect.w,
            layout.rect.h,
            radius,
            layer,
        );
    }
    let bubble_fill = mix_rgba(
        color_alpha(rgba(theme.on_surface, 1.0), 0.12),
        color_alpha(rgba(theme.on_primary, 1.0), 0.22),
        ct,
    );
    draw_shape_morph_tile(
        scene,
        layout.bubble,
        key,
        checked,
        bubble_fill,
        tile_shapes_enabled(model, "bigtiles"),
        layout.bubble.w * 0.5,
    );
    let fg = mix_rgba(rgba(theme.on_surface, 1.0), on_primary, ct);
    let sub_fg = mix_rgba(
        rgba(theme.on_surface_variant, 1.0),
        color_alpha(on_primary, 0.78),
        ct,
    );
    let icon_size = (look.dp(22.0).max(15.0).min(layout.icon.w) * pop).min(layout.bubble.w * 0.78);
    draw_icon(scene, layout.icon, glyph, icon_size, fg);

    let name_size = look.fs(13.0).max(10.0);
    let sub_size = look.fs(10.5).max(8.5);
    let line_gap = look.dp(1.0).max(0.5);
    let stack_h = line_height(name_size) + line_gap + line_height(sub_size);
    let top = layout.rect.cy() - stack_h * 0.5;
    scene.text(
        layout.text_x,
        top,
        capped_text(name, layout.text_w, name_size),
        name_size,
        620,
        fg,
        FontFamily::Sans,
    );
    scene.text(
        layout.text_x,
        top + line_height(name_size) + line_gap,
        capped_text(subtitle, layout.text_w, sub_size),
        sub_size,
        450,
        sub_fg,
        FontFamily::Sans,
    );
    let chev_size = look.dp(18.0).max(14.0);
    let chev_rect = Rect {
        x: layout.rect.right() - look.dp(10.0) - chev_size,
        y: layout.rect.cy() - chev_size * 0.5,
        w: chev_size,
        h: chev_size,
    };
    draw_icon(
        scene,
        chev_rect,
        "chevron_right",
        chev_size,
        mix_rgba(
            rgba(theme.on_surface_variant, 0.72),
            color_alpha(on_primary, 0.85),
            ct,
        ),
    );
}

pub fn draw_small_tile(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    layout: &SmallTileLayout,
    tile: ControlTile,
    key: &str,
    label: &str,
    glyph: &str,
    checked: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let hit = ControlCentreHit::Tile(tile);
    let ct = anim.tile_blend(key, checked);
    let rt = anim.tile_radius_t(key, checked);
    let pop = 1.0 + 0.14 * anim.tile_pop(key);
    let fill = mix_rgba(
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
        rgba(theme.primary, 1.0),
        ct,
    );
    let shapes = tile_shapes_enabled(model, "tiles");
    let pill_r = layout.shape_rect.w * 0.5;
    let checked_radius = look.rad(16.0).min(pill_r);
    let morph_r = (pill_r + (checked_radius - pill_r) * rt).clamp(look.dp(8.0), pill_r);
    if shapes {
        draw_shape_morph_tile(
            scene,
            layout.shape_rect,
            key,
            checked,
            fill,
            shapes,
            morph_r,
        );
    } else {
        scene.round_rect(
            layout.shape_rect.x,
            layout.shape_rect.y,
            layout.shape_rect.w,
            layout.shape_rect.h,
            morph_r,
            fill,
        );
    }
    if let Some(alpha) = state_layer(model, hit) {
        let layer = mix_rgba(
            rgba(theme.on_surface, alpha),
            rgba(theme.on_primary, alpha),
            ct,
        );
        if shapes {
            draw_shape_morph_tile(
                scene,
                layout.shape_rect,
                key,
                checked,
                layer,
                shapes,
                morph_r,
            );
        } else {
            scene.round_rect(
                layout.shape_rect.x,
                layout.shape_rect.y,
                layout.shape_rect.w,
                layout.shape_rect.h,
                morph_r,
                layer,
            );
        }
    }
    let icon_size =
        (look.dp(22.0).max(15.0).min(layout.icon.w) * pop).min(layout.shape_rect.w * 0.72);
    draw_icon(
        scene,
        layout.icon,
        glyph,
        icon_size,
        mix_rgba(rgba(theme.on_surface, 1.0), rgba(theme.on_primary, 1.0), ct),
    );
    let label_size = look.fs(11.0).max(8.5);
    let label_y = layout.shape_rect.bottom() + look.dp(4.0).max(2.0);
    scene.text_anchored(
        layout.cell.cx(),
        label_y,
        capped_text(label, layout.cell.w, label_size),
        label_size,
        560,
        mix_rgba(
            rgba(theme.on_surface_variant, 1.0),
            rgba(theme.on_surface, 1.0),
            ct,
        ),
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

pub fn draw_media(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    layout: &MediaLayout,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let theme = model.media_palette.as_ref().unwrap_or(theme);
    scene.round_rect(
        layout.bg.x,
        layout.bg.y,
        layout.bg.w,
        layout.bg.h,
        look.rad(20.0).max(12.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.88),
    );

    if layout.enabled {
        if let Some(art) = model.media_art.as_ref() {
            scene.image_rounded(
                layout.art.x,
                layout.art.y,
                layout.art.w,
                layout.art.h,
                layout.art_radius,
                Arc::clone(art),
                1.0,
            );
        } else {
            scene.round_rect(
                layout.art.x,
                layout.art.y,
                layout.art.w,
                layout.art.h,
                layout.art_radius,
                rgba(theme.secondary_container, 1.0),
            );
            let glyph = layout.art.w * 0.42;
            scene.text_anchored(
                layout.art.cx(),
                icon_vcenter(layout.art.cy(), glyph),
                "music_note",
                glyph,
                400,
                rgba(theme.on_secondary_container, 1.0),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
    } else {
        scene.round_rect(
            layout.art.x,
            layout.art.y,
            layout.art.w,
            layout.art.h,
            layout.art_radius,
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.72),
        );
        let glyph = layout.art.w * 0.42;
        scene.text_anchored(
            layout.art.cx(),
            icon_vcenter(layout.art.cy(), glyph),
            "music_note",
            glyph,
            400,
            color_alpha(rgba(theme.on_surface_variant, 1.0), 0.55),
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }

    let has_media = layout.enabled;
    let (title, subtitle, playing) = match model.media.as_ref() {
        Some(media) => {
            let title = media.title.trim();
            let title = if title.is_empty() {
                "Unknown track"
            } else {
                title
            };
            let artist = media.artist.trim();
            let player = media.player.trim();
            let subtitle = if !artist.is_empty() {
                artist.to_owned()
            } else if !player.is_empty() {
                player.to_owned()
            } else {
                String::new()
            };
            (
                title.to_owned(),
                subtitle,
                media.status == PlaybackState::Playing,
            )
        }
        None => (
            "Nothing playing".to_owned(),
            "No active player".to_owned(),
            false,
        ),
    };
    let title_size = look.fs(12.5).max(10.0);
    let sub_size = look.fs(10.0).max(8.5);
    // CcMedia's card look shows title and artist only.
    let lines: Vec<(String, f32, u16, Rgba)> = vec![
        (
            capped_text(&title, layout.text_w, title_size),
            title_size,
            620,
            if has_media {
                rgba(theme.on_surface, 1.0)
            } else {
                color_alpha(rgba(theme.on_surface, 1.0), 0.72)
            },
        ),
        (
            capped_text(&subtitle, layout.text_w, sub_size),
            sub_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
        ),
    ];
    let line_gap = look.dp(1.0).max(0.5);
    let stack_h: f32 = lines
        .iter()
        .map(|(_, size, _, _)| line_height(*size))
        .sum::<f32>()
        + line_gap * (lines.len().saturating_sub(1)) as f32;
    let max_stack_h = (layout.progress.y - layout.card.y - look.dp(8.0)).max(12.0);
    let mut cursor_y =
        layout.card.y + ((layout.progress.y - layout.card.y) - stack_h.min(max_stack_h)) * 0.5;
    for (text, size, weight, color) in lines {
        if text.is_empty() {
            continue;
        }
        scene.text(
            layout.text_x,
            cursor_y,
            text,
            size,
            weight,
            color,
            FontFamily::Sans,
        );
        cursor_y += line_height(size) + line_gap;
    }

    if let Some(media) = model.media.as_ref() {
        let position = media.position_ms.unwrap_or(0);
        let length = media.length_ms.unwrap_or(0);
        if length > 0 {
            let progress = anim
                .media_scrub
                .unwrap_or_else(|| position as f32 / length as f32)
                .clamp(0.0, 1.0);
            let hot = anim.media_seek_hot.clamp(0.0, 1.0);
            let wave_h = look.dp(4.0 + 2.0 * hot).max(2.0);
            let track = Rect {
                y: layout.progress.cy() - wave_h * 0.5,
                h: wave_h,
                ..layout.progress
            };
            let handle_w = look
                .dp(4.0 + 2.0 * hot - if anim.media_scrub.is_some() { 2.0 } else { 0.0 })
                .max(2.0);
            let handle_h = look.dp(14.0 + 4.0 * hot).max(8.0);
            crate::render::slider::Slider {
                track,
                handle_w,
                handle_h,
                gap: look.dp(5.0).max(2.0),
                active: rgba(theme.primary, 1.0),
                inactive: color_alpha(rgba(theme.surface_container_highest, 1.0), 0.95),
            }
            .paint(
                scene,
                progress,
                Some(crate::render::slider::WaveSpec {
                    phase: anim.wave_phase,
                    amplitude: look.dp(anim.wave_amp + hot * 0.8),
                    wavelength: look.dp(26.0).max(12.0),
                    stop: Some((look.dp(4.0 + 1.0 * hot).max(2.0), 0.55)),
                }),
            );
        }
    }

    let enabled_ink = rgba(theme.on_surface, 1.0);
    let disabled_ink = color_alpha(enabled_ink, 0.38);
    let previous_hover = state_layer(model, ControlCentreHit::MediaPrevious);
    let next_hover = state_layer(model, ControlCentreHit::MediaNext);
    for (idx, rect, glyph, layer) in [
        (0usize, layout.previous, "skip_previous", previous_hover),
        (2usize, layout.next, "skip_next", next_hover),
    ] {
        let press_t = anim.media_btn_press[idx].clamp(0.0, 1.0);
        let scale = anim.media_btn_scale[idx].clamp(0.7, 1.25);
        let sz = rect.w * scale;
        let btn_rect = Rect {
            x: rect.cx() - sz * 0.5,
            y: rect.cy() - sz * 0.5,
            w: sz,
            h: sz,
        };
        let radius = sz * (0.5 - 0.22 * press_t);
        if let Some(alpha) = layer {
            scene.round_rect(
                btn_rect.x,
                btn_rect.y,
                btn_rect.w,
                btn_rect.h,
                radius,
                rgba(theme.on_surface, alpha),
            );
        }
        let glyph_size = look.dp(18.0).max(14.0).min(rect.w * 0.8);
        let oversample = 1.15f32;
        draw_icon(
            scene,
            rect,
            glyph,
            glyph_size * oversample,
            if has_media { enabled_ink } else { disabled_ink },
        );
        scene.scale_last_text(scale / oversample);
    }
    let play_layer = state_layer(model, ControlCentreHit::MediaPlayPause);
    let play_press_t = anim.media_btn_press[1].clamp(0.0, 1.0);
    let play_scale = anim.media_btn_scale[1].clamp(0.7, 1.25);
    let play_sz = layout.play.w * play_scale;
    let play_rect = Rect {
        x: layout.play.cx() - play_sz * 0.5,
        y: layout.play.cy() - play_sz * 0.5,
        w: play_sz,
        h: play_sz,
    };
    let play_radius = play_sz * (0.5 - 0.22 * play_press_t);
    let play_fill = if has_media {
        rgba(theme.primary, 1.0)
    } else {
        color_alpha(rgba(theme.primary, 1.0), 0.38)
    };
    scene.round_rect(
        play_rect.x,
        play_rect.y,
        play_rect.w,
        play_rect.h,
        play_radius,
        play_fill,
    );
    if let Some(alpha) = play_layer {
        scene.round_rect(
            play_rect.x,
            play_rect.y,
            play_rect.w,
            play_rect.h,
            play_radius,
            rgba(theme.on_primary, alpha),
        );
    }
    let play_glyph = if playing { "pause" } else { "play_arrow" };
    let play_size = (layout.play.w * 0.5).max(15.0);
    let play_oversample = 1.15f32;
    draw_icon(
        scene,
        layout.play,
        play_glyph,
        play_size * play_oversample,
        if has_media {
            rgba(theme.on_primary, 1.0)
        } else {
            color_alpha(rgba(theme.on_primary, 1.0), 0.45)
        },
    );
    scene.scale_last_text(play_scale / play_oversample);
}

pub struct GaugeReading {
    pub value: f32,
    pub center: String,
    pub label: &'static str,
    pub detail: String,
    pub error: bool,
}

pub fn gauge_readings(model: &ControlCentreModel) -> [GaugeReading; 4] {
    let percent = |value: f32| -> String { format!("{:.0}", value.clamp(0.0, 1.0) * 100.0) };
    let cpu = model.system.cpu.clamp(0.0, 1.0);
    let ram = model.system.ram.clamp(0.0, 1.0);
    let disk = model.system.disk.clamp(0.0, 1.0);
    let battery_present = model.battery.as_ref().filter(|battery| battery.present);
    let battery_value = battery_present
        .map(|battery| f32::from(battery.percent.min(100)) / 100.0)
        .unwrap_or(0.0);
    let battery_center = battery_present
        .map(|battery| format!("{}", battery.percent.min(100)))
        .unwrap_or_else(|| "—".to_owned());
    let battery_detail = match battery_present {
        Some(battery) if battery.charging => "Charging".to_owned(),
        Some(_) => "On battery".to_owned(),
        None => "No battery".to_owned(),
    };
    let cpu_detail = match model.system.temp_c {
        Some(temp) if temp.is_finite() && temp >= 0.0 => format!("{:.0}°C", temp.round()),
        _ if model
            .system
            .cpu_mhz
            .is_some_and(|mhz| mhz.is_finite() && mhz > 0.0) =>
        {
            format!("{:.1} GHz", model.system.cpu_mhz.unwrap_or(0.0) / 1000.0)
        }
        _ => String::new(),
    };
    let ram_detail = if model.system.ram_total_gb > 0.0 {
        format!("{:.1} GB", model.system.ram_used_gb)
    } else {
        String::new()
    };
    let disk_detail = if model.system.disk_total_gb > 0.0 {
        format!("{:.0} GB free", model.system.disk_free_gb)
    } else {
        String::new()
    };
    let battery_low =
        battery_present.is_some_and(|battery| battery.percent <= 20 && !battery.charging);
    [
        GaugeReading {
            value: cpu,
            center: percent(cpu),
            label: "CPU",
            detail: cpu_detail,
            error: model.system.temp_c.is_some_and(|temp| temp >= 85.0) || cpu > 0.9,
        },
        GaugeReading {
            value: ram,
            center: percent(ram),
            label: "Memory",
            detail: ram_detail,
            error: false,
        },
        GaugeReading {
            value: disk,
            center: percent(disk),
            label: "Disk",
            detail: disk_detail,
            error: disk > 0.9,
        },
        GaugeReading {
            value: battery_value,
            center: battery_center,
            label: "Battery",
            detail: battery_detail,
            error: battery_low,
        },
    ]
}

pub fn paint_gauge(
    scene: &mut Scene,
    layout: &GaugeLayout,
    reading: &GaugeReading,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let _ = model;
    let cell = layout.cell;
    let ring = layout.ring;
    glint::feedback::paint_gauge(
        scene,
        &glint::feedback::GaugeSpec {
            cell,
            ring,
            value: reading.value,
            center: reading.center.as_str(),
            label: reading.label,
            detail: reading.detail.as_str(),
            thickness: look.dp(4.5).max(3.0).min(ring.w * 0.25),
            center_size: look.fs(13.0).max(10.0).min(ring.w * 0.38),
            label_size: look.fs(11.5).max(9.0),
            detail_size: look.fs(9.5).max(8.0),
            error: reading.error,
        },
        theme,
    );
}

/// Paints the complete control centre into a transparent full-output scene.
#[allow(dead_code)]
pub fn control_centre_scene(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Scene {
    control_centre_scene_animated(model, theme, look, &ControlCentreAnim::snap(model))
}

/// Each page keeps its own width. Their shared edge moves across the
/// interpolated viewport, including when the anchor changes sides.
pub(super) fn slide_geometry(from: Rect, to: Rect, t: f32, back: bool) -> (Rect, f32, f32) {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let panel = Rect {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        w: mix(from.w, to.w),
        h: mix(from.h, to.h),
    };
    let (outgoing_x, incoming_x) = if back {
        let edge = panel.x + to.w * t;
        (edge, edge - to.w)
    } else {
        let edge = panel.x + from.w * (1.0 - t);
        (edge - from.w, edge)
    };
    (panel, outgoing_x, incoming_x)
}

fn page_content(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) -> Scene {
    let mut page = paint_view_scene(model, theme, look, anim, layout);
    if layout.max_scroll > 0.0 {
        let r = layout.panel;
        let rail = (r.h - 2.0 * layout.radius).max(1.0);
        let thumb = (rail * r.h / (r.h + layout.max_scroll)).max(16.0).min(rail);
        let y = r.y
            + layout.radius
            + (rail - thumb) * (model.scroll / layout.max_scroll).clamp(0.0, 1.0);
        page.round_rect(
            r.right() - 7.0,
            y,
            3.0,
            thumb,
            1.5,
            rgba(theme.on_surface_variant, 0.55),
        );
    }
    page
}

fn sliding_content(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) -> (Scene, Rect) {
    let mut old = model.clone();
    old.view = anim.view_from();
    old.scroll = model.previous_scroll;
    let from = control_centre_layout(&old, look);
    let (panel, old_x, new_x) = slide_geometry(
        from.panel,
        layout.panel,
        anim.view_eased(),
        model.view == ControlCentreView::Main,
    );
    let mut scene = Scene::new([0.0; 4]);
    for (m, page, x) in [(&old, &from, old_x), (model, layout, new_x)] {
        let contents = page_content(m, theme, look, anim, page);
        scene.append_transformed(&contents, (x - page.panel.x, panel.y - page.panel.y), 1.0);
    }
    (scene, panel)
}

/// Paints the in-flight press ripple into its parent element (Lucid
/// `StateLayer`): the rect/radius are re-resolved from the current layout
/// by (target, candidate index) every frame and the wave grows from the
/// press point recorded local to that rect, so it tracks the parent
/// through reflow and the panel morph instead of floating as an overlay.
/// Suppressed mid-subview-slide, when the owning page is not at rest.
fn paint_target_ripple(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) {
    if layout.view != model.view || anim.view_progress() < 0.999 {
        return;
    }
    let Some((target, index, local, tween)) = &anim.ripple else {
        return;
    };
    let candidates = views::ripple_rect_candidates(model, layout, target, look);
    let Some((rect, radius)) = candidates.get(*index) else {
        return;
    };
    let (grow, fade) = tween.progress();
    glint::widgets::press_ripple(
        scene,
        *rect,
        [*radius; 4],
        *local,
        grow,
        fade,
        0.12,
        rgba(theme.on_surface, 1.0),
    );
}

pub fn paint_view_scene(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) -> Scene {
    let mut scene = Scene::new([0.0; 4]);
    if layout.view != ControlCentreView::Main {
        views::paint_subview_scene(&mut scene, model, theme, look, layout, anim);
        paint_target_ripple(&mut scene, model, theme, look, anim, layout);
        return scene;
    }

    paint_main_page(&mut scene, model, theme, look, anim, layout, None);
    paint_target_ripple(&mut scene, model, theme, look, anim, layout);
    scene
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_main_page(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
    omit: Option<ControlCentreBlockKind>,
) {
    paint_main_header(scene, model, theme, look, layout);
    paint_main_blocks(scene, model, theme, look, anim, layout, |kind| {
        omit != Some(kind)
    });
}

pub(super) fn paint_main_header_title(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    actions_x: f32,
) {
    // Header: title and uptime.
    let title_size = look.fs(16.0).max(12.5);
    let title = if model.date.is_empty() {
        "Control Centre"
    } else {
        &model.date
    };
    let title_width = (actions_x - layout.title_x - look.dp(4.0)).max(1.0);
    scene.text(
        layout.title_x,
        layout.title_y,
        capped_text(title, title_width, title_size),
        title_size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    if !model.uptime.is_empty() {
        let size = look.fs(12.);
        scene.text(
            layout.title_x,
            text_vcenter(layout.header.cy() + look.dp(10.), size),
            capped_text(&model.uptime, title_width, size),
            size,
            450,
            rgba(theme.on_surface_variant, 1.),
            FontFamily::Sans,
        );
    }
}

pub(super) fn paint_main_header(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    paint_main_header_title(scene, model, theme, look, layout, layout.actions.x);
    // Lucid-style header action buttons (settings, lock, suspend, tonal power).
    let quick_icon_size = look.dp(19.0).max(15.0);
    for quick in &layout.quick {
        let is_power = quick.action == QuickAction::PowerOff;
        let armed = is_power && model.armed_power_off;
        let hit = ControlCentreHit::Quick(quick.action);
        let fill = if armed {
            rgba(theme.error_container, 1.0)
        } else if is_power {
            rgba(theme.secondary_container, 1.0)
        } else {
            [0.0; 4]
        };
        let r = if model.pressed == Some(hit) {
            look.rad(10.0).min(quick.rect.h * 0.5)
        } else {
            quick.rect.h * 0.5
        };
        if fill[3] > 0.0 {
            scene.round_rect(
                quick.rect.x,
                quick.rect.y,
                quick.rect.w,
                quick.rect.h,
                r,
                fill,
            );
        }
        if let Some(alpha) = state_layer(model, hit) {
            let layer_ink = if armed {
                theme.on_error_container
            } else if is_power {
                theme.on_secondary_container
            } else {
                theme.on_surface
            };
            scene.round_rect(
                quick.rect.x,
                quick.rect.y,
                quick.rect.w,
                quick.rect.h,
                r,
                rgba(layer_ink, alpha),
            );
        }
        let fg = if armed {
            rgba(theme.on_error_container, 1.0)
        } else if is_power {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        };
        draw_icon(scene, quick.rect, quick.action.icon(), quick_icon_size, fg);
        if armed {
            let warn = look.fs(10.0);
            scene.text_anchored(
                layout.actions.x - look.dp(6.0),
                text_vcenter(layout.header.cy(), warn),
                "Again?",
                warn,
                600,
                rgba(theme.error, 1.0),
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
    }
}

/// Paints selected blocks with their normal geometry, including when the
/// editor lifts a single block into a separate layer.
pub(super) fn paint_main_blocks(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
    includes: impl Fn(ControlCentreBlockKind) -> bool,
) {
    if layout.custom.is_some() {
        super::views_paint::paint_custom_main(scene, model, theme, look, layout, anim, includes);
        return;
    }

    if includes(ControlCentreBlockKind::Sliders) {
        // Sliders sit directly on the panel glass, matching Lucid's CcLyingSlider:
        // brightness first, then volume with its output-picker foot button.
        draw_slider(
            scene,
            model,
            anim,
            &layout.brightness,
            SliderKind::Brightness,
            model.brightness_percent,
            false,
            theme,
            look,
        );
        draw_slider(
            scene,
            model,
            anim,
            &layout.volume,
            SliderKind::Volume,
            model.volume_percent,
            model.volume_muted,
            theme,
            look,
        );
    }

    if includes(ControlCentreBlockKind::BigTiles) {
        // Big tiles: Wi-Fi and Bluetooth.
        let wifi_checked = model.wifi_checked();
        let wifi_glyph = if model.wifi_wired {
            "lan"
        } else if wifi_checked {
            if model.wifi_enabled == Some(true) && model.wifi_label.trim().is_empty() {
                "signal_wifi_0_bar"
            } else {
                "wifi"
            }
        } else {
            "wifi_off"
        };
        let wifi_name = if model.wifi_wired {
            "Ethernet"
        } else {
            "Wi-Fi"
        };
        let wifi_subtitle = model.wifi_subtitle();
        draw_big_tile(
            scene,
            model,
            anim,
            &layout.wifi,
            ControlTile::Wifi,
            "wifi",
            wifi_name,
            &wifi_subtitle,
            wifi_glyph,
            wifi_checked,
            theme,
            look,
        );
        let bluetooth_checked = model.bluetooth_checked();
        let bluetooth_glyph = if !bluetooth_checked {
            "bluetooth_disabled"
        } else if model.bluetooth_connected > 0 {
            "bluetooth_connected"
        } else {
            "bluetooth"
        };
        let bluetooth_subtitle = model.bluetooth_subtitle();
        draw_big_tile(
            scene,
            model,
            anim,
            &layout.bluetooth,
            ControlTile::Bluetooth,
            "bluetooth",
            "Bluetooth",
            &bluetooth_subtitle,
            bluetooth_glyph,
            bluetooth_checked,
            theme,
            look,
        );
    }

    if includes(ControlCentreBlockKind::Tiles) {
        // Small tiles: DND, Mic, Sound.
        draw_small_tile(
            scene,
            model,
            anim,
            &layout.dnd,
            ControlTile::Dnd,
            "dnd",
            "DND",
            if model.dnd {
                "notifications_off"
            } else {
                "notifications"
            },
            model.dnd,
            theme,
            look,
        );
        draw_small_tile(
            scene,
            model,
            anim,
            &layout.mic_tile,
            ControlTile::Mic,
            "mic",
            "Mic",
            if model.mic_muted { "mic_off" } else { "mic" },
            !model.mic_muted,
            theme,
            look,
        );
        draw_small_tile(
            scene,
            model,
            anim,
            &layout.sound_tile,
            ControlTile::Sound,
            "sound",
            "Sound",
            if model.volume_muted {
                "volume_off"
            } else {
                "volume_up"
            },
            !model.volume_muted,
            theme,
            look,
        );
    }

    if includes(ControlCentreBlockKind::Media) {
        // Media block.
        draw_media(scene, model, anim, &layout.media, theme, look);
    }

    if includes(ControlCentreBlockKind::Gauges) {
        // Gauges block.
        scene.round_rect(
            layout.gauges.x,
            layout.gauges.y,
            layout.gauges.w,
            layout.gauges.h,
            look.rad(16.0).max(12.0),
            color_alpha(rgba(theme.surface_container_high, 1.0), 0.72),
        );
        let readings = gauge_readings(model);
        for (gauge_layout, reading) in layout.gauges_layout.iter().zip(readings.iter()) {
            paint_gauge(scene, gauge_layout, reading, model, theme, look);
        }
    }

    if includes(ControlCentreBlockKind::Power) {
        paint_power_block(scene, model, layout, theme, look, anim);
    }
}

pub fn paint_power_block(
    scene: &mut Scene,
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) {
    let Some(head) = layout.power_head else {
        return;
    };
    if layout.power_profile_buttons.is_empty() {
        return;
    }
    let current = model.power_profile;
    let name = current.name();
    let name_size = look.fs(13.0).max(10.5);
    let desc_size = look.fs(11.0).max(9.0);
    let name_w = name.chars().count() as f32 * name_size * 0.58;
    scene.text(
        head.x,
        text_vcenter(head.cy(), name_size),
        name,
        name_size,
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    let desc_x = head.x + name_w + look.dp(8.0).max(5.0);
    let desc_w = (head.right() - desc_x).max(20.0);
    scene.text(
        desc_x,
        text_vcenter(head.cy(), desc_size),
        capped_text(current.description(), desc_w, desc_size),
        desc_size,
        450,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );

    let count = layout.power_profile_buttons.len();
    for (index, (profile, rect)) in layout.power_profile_buttons.iter().enumerate() {
        let on = *profile == current;
        // Corner radii morph with the selection blend: inner corners
        // grow from tight to pill as a segment becomes current (and
        // shrink back as it loses selection), fills/inks crossfade.
        let sel_t = anim.power_sel_for(*profile, on);
        let pill = rect.h * 0.5;
        let tight = look.dp(8.0);
        let grown = tight + (pill - tight) * sel_t;
        let lead = if index == 0 { pill } else { grown };
        let tail = if index + 1 == count { pill } else { grown };
        let radii = [lead, tail, tail, lead];
        let fill = mix_rgba(
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
            rgba(theme.primary, 1.0),
            sel_t,
        );
        scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, radii, fill);
        let ink = mix_rgba(
            rgba(theme.on_surface, 1.0),
            rgba(theme.on_primary, 1.0),
            sel_t,
        );
        let label = match profile {
            PowerProfile::PowerSaver => "Saver",
            PowerProfile::Balanced => "Balanced",
            PowerProfile::Performance => "Performance",
        };
        let icon_size = look.dp(20.0).max(15.0).min(rect.h * 0.55);
        let text_size = look.fs(13.0).max(10.5);
        let text_w = label.chars().count() as f32 * text_size * 0.58;
        let gap = look.dp(6.0).max(4.0);
        let total = icon_size + gap + text_w;
        let start_x = rect.cx() - total * 0.5;
        draw_icon(
            scene,
            Rect {
                x: start_x,
                y: rect.cy() - icon_size * 0.5,
                w: icon_size,
                h: icon_size,
            },
            profile.symbol(),
            icon_size,
            ink,
        );
        scene.text(
            start_x + icon_size + gap,
            text_vcenter(rect.cy(), text_size),
            label,
            text_size,
            (550.0 + 100.0 * sel_t).round() as u16,
            ink,
            FontFamily::Sans,
        );
    }
}

pub fn paint_panel_shell(
    scene: &mut Scene,
    panel: Rect,
    radius: f32,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    glint::views::paint_dialog_surface(
        scene,
        panel,
        theme,
        &glint::views::DialogStyle {
            radius,
            glass_alpha: glass_alpha(look),
            elevation: glint::widgets::Elevation::Flat,
            outline_width: 1.0,
            outline_alpha: 0.45,
        },
    );
}

/// Paints the control centre with smooth slider and toggle tile animations.
pub fn control_centre_scene_animated(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) -> Scene {
    let mut scene = control_centre_scene_morph(model, theme, look, anim, 60.0, false, false);
    paint_slider_bubbles_overlay(&mut scene, model, anim, theme, look);
    scene
}

/// Paints the control centre at a morph point, matching Lucid's System pill
/// entrance/exit for both the full bar (unfolds from the strip) and floating
/// island/notch bars (grows out of the pill). `elapsed` is seconds since the
/// open or close began.
pub fn control_centre_scene_morph(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    elapsed: f32,
    closing: bool,
    reduced: bool,
) -> Scene {
    let layout = control_centre_layout(model, look);
    let mut morph = views::control_centre_morph(model, &layout, look, elapsed, closing, reduced);
    let sliding =
        !closing && !reduced && anim.view_progress() < 0.999 && anim.view_from() != model.view;
    let content = if sliding {
        let (content, panel) = sliding_content(model, theme, look, anim, &layout);
        morph.panel = panel;
        content
    } else {
        page_content(model, theme, look, anim, &layout)
    };
    let mut frame = views::apply_morph_scene(content, &layout, theme, look, &morph);
    // Lucid's panel shell has `clip: true`: content is always clipped to the
    // panel, and during a slide that also keeps the pages inside its bounds.
    let rect = [morph.panel.x, morph.panel.y, morph.panel.w, morph.panel.h];
    frame.clip = Some(rect);
    if sliding && morph.blur <= 0.25 {
        frame.clipped_rounded(
            0.0,
            crate::render::BlurClip {
                rect,
                radius: morph.radius,
                feather: 0.0,
            },
        )
    } else {
        frame
    }
}

/// Target-based pointer routing (main view + subviews + PanelStudio).
pub fn hit_control_centre_target(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    x: f32,
    y: f32,
) -> ControlCentreTarget {
    views::hit_target(model, layout, x, y)
}

/// Maps a pointer to 0..=100 for any slider, including vertical standing
/// sliders and subview sliders (streams and night-light warmth).
pub fn control_centre_slider_value_at(
    layout: &ControlCentreLayout,
    slider: ControlCentreSlider,
    x: f32,
    y: f32,
) -> Option<u8> {
    views::slider_value_at_point(layout, slider, x, y)
}
