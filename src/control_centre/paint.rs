// SPDX-License-Identifier: LicenseRef-Unknown
//! Control Centre scene painting and view transitions.

use super::*;

pub fn draw_slider(
    scene: &mut Scene,
    _model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    slider: &SliderLayout,
    kind: SliderKind,
    percent: u8,
    muted: bool,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let glyph = match kind {
        SliderKind::Brightness => {
            if percent < 34 {
                "brightness_low"
            } else if percent < 67 {
                "brightness_medium"
            } else {
                "brightness_high"
            }
        }
        SliderKind::Volume => {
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

    let inactive = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92);
    let active = if muted {
        rgba(theme.outline, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    let s = anim.sliders[ControlCentreAnim::slider_index(kind)];
    let progress = (s.value / 100.0).clamp(0.0, 1.0);
    // Smoothly interpolate handle width (4 -> 6 on hover, 6 -> 2 on drag) and
    // height (50 -> 54 on hover) instead of snapping.
    let base_w = 4.0 + (6.0 - 4.0) * s.hot;
    let handle_w_dp = base_w + (2.0 - base_w) * s.drag;
    let handle_h_dp = 50.0 + (54.0 - 50.0) * s.hot;
    let painter = crate::render::slider::Slider {
        track: Rect { x: slider.track.x, w: slider.track.w, ..slider.bar },
        handle_w: look.dp(handle_w_dp),
        handle_h: look.dp(handle_h_dp),
        gap: look.dp(5.),
        active,
        inactive,
    };
    painter.paint(scene, progress, None);

    let center = painter.center(progress);
    let inactive_x = center + painter.handle_w * 0.5 + painter.gap;
    let inactive_w = painter.track.right() - inactive_x;
    if inactive_w > look.dp(14.0) {
        let dot_r = look.dp(2.0).max(1.0);
        let margin = look.dp(3.0).max((slider.bar.h - look.dp(4.0)) * 0.5);
        scene.circle(
            painter.track.right() - margin - dot_r,
            painter.track.cy(),
            dot_r,
            active,
        );
    }

    // Persistent value readout inside the track, on whichever side of the
    // handle has room for it.
    {
        let value_text = format!("{}%", s.value.round().clamp(0.0, 100.0) as i32);
        let value_size = look.fs(12.5).max(10.0);
        let text_w = value_text.chars().count() as f32 * value_size * 0.58;
        let pad = look.dp(10.0).max(6.0);
        let active_w_pre = (center - painter.handle_w * 0.5 - painter.gap) - slider.track.x;
        let fits_pre = active_w_pre >= slider.bar.h + look.dp(8.0);
        // When the icon sits on the empty segment it occupies the first
        // track-height of it, so the readout starts after it.
        let icon_room = if fits_pre { 0.0 } else { slider.bar.h };
        let (x, ink, anchor) = if inactive_w >= text_w + pad * 2.0 + icon_room {
            (
                inactive_x + icon_room + pad,
                rgba(theme.on_secondary_container, 1.0),
                TextAnchor::Start,
            )
        } else {
            let active_end = center - painter.handle_w * 0.5 - painter.gap;
            let on_color = if muted {
                rgba(theme.on_surface, 1.0)
            } else {
                rgba(theme.on_primary, 1.0)
            };
            (active_end - pad, on_color, TextAnchor::End)
        };
        scene.text_anchored(
            x,
            text_vcenter(painter.track.cy(), value_size),
            value_text,
            value_size,
            640,
            ink,
            FontFamily::Sans,
            anchor,
        );
    }

    // The icon is inset in the track: on the active fill when it fits,
    // otherwise at the start of the empty segment (Lucid Slider inset).
    let track_h = slider.bar.h;
    let icon_size = look.dp(20.0).max(14.0);
    let active_w = (center - painter.handle_w * 0.5 - painter.gap) - slider.track.x;
    let fits_active = active_w >= track_h + look.dp(8.0);
    let base_x = if fits_active { slider.track.x } else { inactive_x };
    let icon_cx = base_x + ((track_h - icon_size) * 0.5).round() + look.dp(2.0);
    let ink = if fits_active {
        if muted {
            rgba(theme.on_surface, 1.0)
        } else {
            rgba(theme.on_primary, 1.0)
        }
    } else {
        rgba(theme.on_secondary_container, 1.0)
    };
    let icon_rect = Rect {
        x: icon_cx - icon_size * 0.5,
        y: slider.row.cy() - icon_size * 0.5,
        w: icon_size,
        h: icon_size,
    };
    draw_icon(scene, icon_rect, glyph, icon_size, ink);

    if let Some(foot) = slider.foot {
        scene.round_rect(
            foot.x,
            foot.y,
            foot.w,
            foot.h,
            look.rad(12.0).min(foot.h * 0.5),
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
        );
        draw_icon(
            scene,
            foot,
            "speaker",
            look.dp(20.0).max(15.0).min(foot.h * 0.6),
            rgba(theme.on_surface_variant, 1.0),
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
    let ct = anim.tiles[ControlCentreAnim::tile_index(tile)].clamp(0.0, 1.0);
    let pill_r = layout.rect.h * 0.5;
    let active_r = look.rad(20.0).max(12.0);
    let radius = pill_r + (active_r - pill_r) * ct;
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
    let icon_size = look.dp(22.0).max(15.0).min(layout.icon.w);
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
        mix_rgba(rgba(theme.on_surface_variant, 0.72), color_alpha(on_primary, 0.85), ct),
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
    let ct = anim.tiles[ControlCentreAnim::tile_index(tile)].clamp(0.0, 1.0);
    let fill = mix_rgba(
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
        rgba(theme.primary, 1.0),
        ct,
    );
    let shapes = tile_shapes_enabled(model, "tiles");
    let checked_radius = look.rad(16.0).min(layout.shape_rect.w * 0.5);
    draw_shape_morph_tile(scene, layout.shape_rect, key, checked, fill, shapes, checked_radius);
    if let Some(alpha) = state_layer(model, hit) {
        let layer = mix_rgba(
            rgba(theme.on_surface, alpha),
            rgba(theme.on_primary, alpha),
            ct,
        );
        draw_shape_morph_tile(scene, layout.shape_rect, key, checked, layer, shapes, checked_radius);
    }
    let icon_size = look.dp(22.0).max(15.0).min(layout.icon.w);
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
        mix_rgba(rgba(theme.on_surface_variant, 1.0), rgba(theme.on_surface, 1.0), ct),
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
                text_vcenter(layout.art.cy(), glyph),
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
            text_vcenter(layout.art.cy(), glyph),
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
            let title = if title.is_empty() { "Unknown track" } else { title };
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
    let stack_h: f32 = lines.iter().map(|(_, size, _, _)| line_height(*size)).sum::<f32>()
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
            let progress = (position as f32 / length as f32).clamp(0.0, 1.0);
            let wave_h = look.dp(4.0).max(2.0);
            let track = Rect {
                y: layout.progress.cy() - wave_h * 0.5,
                h: wave_h,
                ..layout.progress
            };
            crate::render::slider::Slider {
                track,
                handle_w: look.dp(4.0).max(2.0),
                handle_h: look.dp(14.0).max(8.0),
                gap: look.dp(5.0).max(2.0),
                active: rgba(theme.primary, 1.0),
                inactive: color_alpha(rgba(theme.surface_container_highest, 1.0), 0.95),
            }
            .paint(
                scene,
                progress,
                Some(crate::render::slider::WaveSpec {
                    phase: anim.wave_phase,
                    amplitude: if playing { look.dp(3.5) } else { 0.0 },
                    wavelength: look.dp(26.0).max(12.0),
                    stop: Some((look.dp(4.0).max(2.0), 0.55)),
                }),
            );
        }
    }

    let enabled_ink = rgba(theme.on_surface, 1.0);
    let disabled_ink = color_alpha(enabled_ink, 0.38);
    let previous_hover = state_layer(model, ControlCentreHit::MediaPrevious);
    let next_hover = state_layer(model, ControlCentreHit::MediaNext);
    for (rect, glyph, layer) in [
        (layout.previous, "skip_previous", previous_hover),
        (layout.next, "skip_next", next_hover),
    ] {
        if let Some(alpha) = layer {
            scene.circle(rect.cx(), rect.cy(), rect.w * 0.5, rgba(theme.on_surface, alpha));
        }
        let glyph_size = look.dp(18.0).max(14.0).min(rect.w * 0.8);
        draw_icon(
            scene,
            rect,
            glyph,
            glyph_size,
            if has_media { enabled_ink } else { disabled_ink },
        );
    }
    let play_layer = state_layer(model, ControlCentreHit::MediaPlayPause);
    let play_fill = if has_media {
        rgba(theme.primary, 1.0)
    } else {
        color_alpha(rgba(theme.primary, 1.0), 0.38)
    };
    scene.circle(layout.play.cx(), layout.play.cy(), layout.play.w * 0.5, play_fill);
    if let Some(alpha) = play_layer {
        scene.circle(
            layout.play.cx(),
            layout.play.cy(),
            layout.play.w * 0.5,
            rgba(theme.on_primary, alpha),
        );
    }
    let play_glyph = if playing { "pause" } else { "play_arrow" };
    let play_size = (layout.play.w * 0.5).max(15.0);
    draw_icon(
        scene,
        layout.play,
        play_glyph,
        play_size,
        if has_media {
            rgba(theme.on_primary, 1.0)
        } else {
            color_alpha(rgba(theme.on_primary, 1.0), 0.45)
        },
    );
}

pub fn ring_arc(value: f32, thickness: f32) -> Option<Arc<ShapeGeometry>> {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.001 || !value.is_finite() {
        return None;
    }
    let sweep = TAU * value;
    let start = -PI * 0.5;
    let steps = ((sweep / (TAU / 72.0)).ceil() as usize).clamp(3, 96);
    let outer_r = 0.44;
    let inner_r = (outer_r - thickness.clamp(0.02, 0.4)).max(0.05);
    let mut points = Vec::with_capacity((steps + 1) * 2 + 1);
    for index in 0..=steps {
        let angle = start + sweep * index as f32 / steps as f32;
        points.push([
            0.5 + outer_r * angle.cos(),
            0.5 + outer_r * angle.sin(),
        ]);
    }
    for index in (0..=steps).rev() {
        let angle = start + sweep * index as f32 / steps as f32;
        points.push([
            0.5 + inner_r * angle.cos(),
            0.5 + inner_r * angle.sin(),
        ]);
    }
    points.push(points[0]);
    let mut cubics = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if (a[0] - b[0]).abs() > 1e-6 || (a[1] - b[1]).abs() > 1e-6 {
            cubics.push(Cubic::straight_line(a[0], a[1], b[0], b[1]));
        }
    }
    if cubics.is_empty() {
        return None;
    }
    Some(Arc::new(ShapeGeometry::new(cubics, [0.5, 0.5])))
}

pub struct GaugeReading {
    pub value: f32,
    pub center: String,
    pub label: &'static str,
    pub detail: String,
    pub error: bool,
}

pub fn gauge_readings(model: &ControlCentreModel) -> [GaugeReading; 4] {
    let percent = |value: f32| -> String {
        format!("{:.0}", value.clamp(0.0, 1.0) * 100.0)
    };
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
        _ if model.system.cpu_mhz.is_some_and(|mhz| mhz.is_finite() && mhz > 0.0) => {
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
    let battery_low = battery_present
        .is_some_and(|battery| battery.percent <= 20 && !battery.charging);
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
    let tone = if reading.error { theme.error } else { theme.primary };
    let ring = layout.ring;
    let thickness = look.dp(4.5).max(3.0).min(ring.w * 0.25);
    let track_color = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.92);
    scene.outlined_round_rect(
        ring.x,
        ring.y,
        ring.w,
        ring.h,
        ring.w * 0.5,
        thickness,
        [0.0; 4],
        track_color,
    );
    if let Some(arc) = ring_arc(reading.value, thickness / ring.w.max(1.0)) {
        scene.shape_outline(ring.x, ring.y, ring.w, ring.h, arc, rgba(tone, 1.0));
    }
    let center_size = look.fs(13.0).max(10.0).min(ring.w * 0.38);
    scene.text_anchored(
        ring.cx(),
        text_vcenter(ring.cy(), center_size),
        reading.center.clone(),
        center_size,
        700,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    let label_size = look.fs(11.5).max(9.0);
    let detail_size = look.fs(9.5).max(8.0);
    let label_y = ring.bottom() + look.dp(3.0).max(2.0);
    scene.text_anchored(
        layout.cell.cx(),
        label_y,
        capped_text(reading.label, layout.cell.w, label_size),
        label_size,
        560,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if !reading.detail.is_empty() {
        scene.text_anchored(
            layout.cell.cx(),
            label_y + line_height(label_size),
            capped_text(&reading.detail, layout.cell.w, detail_size),
            detail_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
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

/// Paints header and body of the control centre (no panel background), used
/// both by the normal scene and the morph transition. During a view switch
/// the outgoing and incoming views slide side by side, as in Lucid.
pub fn control_centre_content_scene(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) -> Scene {
    let progress = anim.view_progress();
    let from = anim.view_from();
    let to = model.view;
    if progress >= 0.999 || from == to {
        return paint_view_scene(model, theme, look, anim, layout);
    }
    let from_pos = if from == ControlCentreView::Main { 0.0 } else { 1.0 };
    let to_pos = if to == ControlCentreView::Main { 0.0 } else { 1.0 };
    let pos = from_pos + (to_pos - from_pos) * progress;
    let mut scene = Scene::new([0.0; 4]);
    for (view, view_pos) in [(from, from_pos), (to, to_pos)] {
        let offset = (view_pos - pos) * layout.panel.w;
        if offset.abs() >= layout.panel.w {
            continue;
        }
        let mut view_model = model.clone();
        view_model.view = view;
        let view_layout = control_centre_layout(&view_model, look);
        let page = paint_view_scene(&view_model, theme, look, anim, &view_layout);
        scene.append_transformed(&page, (offset, 0.0), 1.0);
    }
    scene
}

pub fn paint_view_scene(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
    layout: &ControlCentreLayout,
) -> Scene {
    let mut scene = Scene::new([0.0; 4]);
    if model.view != ControlCentreView::Main {
        views::paint_subview_scene(&mut scene, model, theme, look, layout, anim);
        return scene;
    }

    // Header: title and close button.
    let title_size = look.fs(16.0).max(12.5);
    scene.text(
        layout.title_x,
        layout.title_y,
        if model.date.is_empty() { "Control Centre" } else { &model.date },
        title_size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    if !model.uptime.is_empty() {
        let size = look.fs(12.);
        scene.text(layout.title_x, text_vcenter(layout.header.cy() + look.dp(10.), size),
            model.uptime.clone(), size, 450, rgba(theme.on_surface_variant, 1.), FontFamily::Sans);
    }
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
            scene.round_rect(quick.rect.x, quick.rect.y, quick.rect.w, quick.rect.h, r, fill);
        }
        if let Some(alpha) = state_layer(model, hit) {
            let layer_ink = if armed {
                theme.on_error_container
            } else if is_power {
                theme.on_secondary_container
            } else {
                theme.on_surface
            };
            scene.round_rect(quick.rect.x, quick.rect.y, quick.rect.w, quick.rect.h, r, rgba(layer_ink, alpha));
        }
        let fg = if armed {
            rgba(theme.on_error_container, 1.0)
        } else if is_power {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        };
        draw_icon(&mut scene, quick.rect, quick.action.icon(), quick_icon_size, fg);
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

    if layout.custom.is_some() {
        views::paint_custom_main_scene(&mut scene, model, theme, look, layout, anim);
        return scene;
    }

    // Sliders sit directly on the panel glass, matching Lucid's CcLyingSlider:
    // brightness first, then volume with its output-picker foot button.
    draw_slider(
        &mut scene,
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
        &mut scene,
        model,
        anim,
        &layout.volume,
        SliderKind::Volume,
        model.volume_percent,
        model.volume_muted,
        theme,
        look,
    );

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
    let wifi_name = if model.wifi_wired { "Ethernet" } else { "Wi-Fi" };
    let wifi_subtitle = model.wifi_subtitle();
    draw_big_tile(
        &mut scene,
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
        &mut scene,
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

    // Small tiles: DND, Mic, Sound.
    draw_small_tile(
        &mut scene,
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
        &mut scene,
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
        &mut scene,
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

    // Media block.
    draw_media(&mut scene, model, anim, &layout.media, theme, look);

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
    for (gauge_layout, reading) in layout
        .gauges_layout
        .iter()
        .zip(readings.iter())
    {
        paint_gauge(&mut scene, gauge_layout, reading, model, theme, look);
    }

    paint_power_block(&mut scene, model, layout, theme, look);

    scene
}

pub fn paint_power_block(
    scene: &mut Scene,
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    theme: &ThemePalette,
    look: &LookConfig,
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
        let pill = rect.h * 0.5;
        let lead = if on || index == 0 { pill } else { look.dp(8.0) };
        let tail = if on || index + 1 == count { pill } else { look.dp(8.0) };
        let radii = [lead, tail, tail, lead];
        let fill = if on {
            rgba(theme.primary, 1.0)
        } else {
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88)
        };
        scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, radii, fill);
        let ink = if on {
            rgba(theme.on_primary, 1.0)
        } else {
            rgba(theme.on_surface, 1.0)
        };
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
            if on { 650 } else { 550 },
            ink,
            FontFamily::Sans,
        );
    }
}

pub fn paint_panel_shell(scene: &mut Scene, panel: Rect, radius: f32, theme: &ThemePalette, look: &LookConfig) {
    let panel_fill = color_alpha(rgba(theme.surface_container, 1.0), glass_alpha(look));
    let panel_border = color_alpha(rgba(theme.outline_variant, 1.0), 0.45);
    scene.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        radius,
        1.0,
        panel_fill,
        panel_border,
    );
}

/// Paints the control centre with smooth slider and toggle tile animations.
pub fn control_centre_scene_animated(
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) -> Scene {
    let layout = control_centre_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    paint_panel_shell(&mut scene, layout.panel, layout.radius, theme, look);
    let content = control_centre_content_scene(model, theme, look, anim, &layout);
    scene.append_transformed(&content, (0.0, 0.0), 1.0);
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
    let content = control_centre_content_scene(model, theme, look, anim, &layout);
    let mut morph = views::control_centre_morph(model, &layout, look, elapsed, closing, reduced);
    let sliding = !closing
        && !reduced
        && anim.view_progress() < 0.999
        && anim.view_from() != model.view;
    if sliding {
        let mut from_model = model.clone();
        from_model.view = anim.view_from();
        let from_layout = control_centre_layout(&from_model, look);
        let t = anim.view_progress();
        morph.panel.h = from_layout.panel.h + (layout.panel.h - from_layout.panel.h) * t;
        morph.panel.y = from_layout.panel.y + (layout.panel.y - from_layout.panel.y) * t;
    }
    let mut frame = views::apply_morph_scene(content, &layout, theme, look, &morph);
    if sliding {
        frame.clip = Some([morph.panel.x, morph.panel.y, morph.panel.w, morph.panel.h]);
    }
    frame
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
