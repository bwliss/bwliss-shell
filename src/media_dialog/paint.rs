// SPDX-License-Identifier: LicenseRef-Unknown

//! Scene painting helpers for the media dialog.

use super::*;

pub fn draw_icon_button(
    scene: &mut Scene,
    rect: Rect,
    glyph: &str,
    glyph_size: f32,
    color: Rgba,
    theme: &ThemePalette,
    hovered: bool,
    pressed: bool,
    filled: bool,
) {
    if hovered || pressed {
        let layer = rgba(
            theme.on_surface,
            if pressed { STATE_PRESSED } else { STATE_HOVER },
        );
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.w * 0.5, layer);
    }
    scene.text_anchored(
        rect.cx(),
        text_vcenter(rect.cy(), glyph_size),
        glyph,
        glyph_size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if filled {
        if let Some(last) = scene.texts.last_mut() {
            last.symbol_filled = true;
        }
    }
}

pub fn paint_cover(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    model: &MediaDialogModel,
    theme: &ThemePalette,
) {
    if let Some(art) = model.art.as_ref() {
        scene.image_rounded(
            layout.cover.x,
            layout.cover.y,
            layout.cover.w,
            layout.cover.h,
            layout.cover_radius,
            Arc::clone(art),
            1.0,
        );
        scene.outlined_round_rect(
            layout.cover.x,
            layout.cover.y,
            layout.cover.w,
            layout.cover.h,
            layout.cover_radius,
            1.0,
            [0.0; 4],
            color_alpha(rgba(theme.outline_variant, 1.0), 0.45),
        );
    } else {
        scene.round_rect(
            layout.cover.x,
            layout.cover.y,
            layout.cover.w,
            layout.cover.h,
            layout.cover_radius,
            rgba(theme.secondary_container, 1.0),
        );
        let glyph = (layout.cover.w * 0.42).max(20.0);
        scene.text_anchored(
            layout.cover.cx(),
            text_vcenter(layout.cover.cy(), glyph),
            "music_note",
            glyph,
            400,
            rgba(theme.on_secondary_container, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
}

pub fn paint_progress(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let Some(media) = model.media.as_ref() else {
        return;
    };
    let length = media.length_ms.unwrap_or(0);
    let raw_position = media.position_ms.unwrap_or(0);
    let position = if length > 0 {
        raw_position.min(length)
    } else {
        raw_position
    };
    let track = layout.progress;
    let inactive = rgba(theme.on_surface_variant, 0.20);
    let accent = rgba(theme.primary, 1.0);
    let time_size = look.fs(11.0).max(9.5);
    let time_color = rgba(theme.on_surface_variant, 0.9);

    if length > 0 {
        let progress = (position as f32 / length as f32).clamp(0.0, 1.0);
        let slider = Slider {
            track,
            handle_w: look.dp(4.0),
            handle_h: look.dp(model.handle_h),
            gap: look.dp(6.0),
            active: accent,
            inactive,
        };
        slider.paint(
            scene,
            progress,
            Some(WaveSpec {
                phase: model.wave_phase,
                amplitude: look.dp(model.wave_amp),
                wavelength: look.dp(26.0),
                stop: Some((look.dp(4.0), 0.55)),
            }),
        );
        scene.text(
            track.x,
            layout.time_y,
            format_time_ms(position),
            time_size,
            500,
            time_color,
            FontFamily::Mono,
        );
        scene.text_anchored(
            track.right(),
            layout.time_y,
            format_time_ms(length),
            time_size,
            500,
            time_color,
            FontFamily::Mono,
            TextAnchor::End,
        );
    } else {
        let label = format!("Live  ·  {}", format_time_ms(position));
        let dot = look.dp(6.0).max(4.0);
        let label_w = text_width(&label, time_size);
        let total = dot + look.dp(6.0) + label_w;
        let start_x = layout.panel.cx() - total * 0.5;
        let row_cy = layout.time_y + line_height(time_size) * 0.5;
        scene.circle(start_x + dot * 0.5, row_cy, dot * 0.5, accent);
        scene.text(
            start_x + dot + look.dp(6.0),
            layout.time_y,
            label,
            time_size,
            500,
            time_color,
            FontFamily::Mono,
        );
    }
}

pub fn paint_dialog_panel(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    // Glass panel. The dialog lives on a transparent overlay, so the glass
    // alpha exposes the desktop behind it the same way notification cards do.
    let panel_fill = rgba(theme.surface_container, glass_alpha(look));
    let panel_border = rgba(theme.outline_variant, 0.45);
    scene.outlined_round_rect(
        layout.panel.x,
        layout.panel.y,
        layout.panel.w,
        layout.panel.h,
        layout.radius,
        1.0,
        panel_fill,
        panel_border,
    );
}

pub fn paint_page_header(
    scene: &mut Scene,
    layout: &MediaDialogLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    title: &str,
) {
    let back = back_button_rect(layout, look);
    draw_icon_button(
        scene,
        back,
        "arrow_back",
        look.dp(18.0).max(15.0),
        rgba(theme.on_surface, 0.95),
        theme,
        false,
        false,
        false,
    );
    let title_size = look.fs(14.0).max(11.5);
    let x = back.right() + look.dp(8.0).max(6.0);
    let width = (layout.panel.right() - layout.pad - x).max(1.0);
    scene.text(
        x,
        text_vcenter(back.cy(), title_size),
        capped_text(title, width, title_size),
        title_size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
}

/// Paints the complete media dialog into a transparent full-output scene.
pub fn media_dialog_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
) -> Scene {
    media_dialog_scene_with_extras(model, theme, look, &MediaDialogExtras::default())
}

/// Scene builder hook for additive dialog pages (lyrics, queue/player switcher,
/// visualiser overlay and wheel feedback). Existing callers can keep using
/// [`media_dialog_scene`].
pub fn media_dialog_scene_with_extras(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
) -> Scene {
    media_dialog_page_scene(model, theme, look, extras, true)
}

pub fn media_dialog_page_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    match extras.page {
        MediaDialogPage::Player => media_dialog_player_scene(model, theme, look, extras, include_panel),
        MediaDialogPage::Lyrics => media_dialog_lyrics_scene(model, theme, look, extras, include_panel),
        MediaDialogPage::Queue => media_dialog_queue_scene(model, theme, look, extras, include_panel),
    }
}

/// Paints a horizontal page slide under a fixed panel, matching Lucid's
/// side-by-side Mpris pages. Returns `(panel, Some(content))` while sliding;
/// the content scene carries the panel clip for layered rendering.
pub fn media_dialog_scene_with_slide(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    page_pos: f32,
) -> (Scene, Option<Scene>) {
    let target = extras.page.index() as f32;
    if !page_pos.is_finite() || (page_pos - target).abs() < 0.001 {
        return (media_dialog_scene_with_extras(model, theme, look, extras), None);
    }
    let layout = media_dialog_layout(model, look);
    let mut panel = Scene::new([0.0; 4]);
    paint_dialog_panel(&mut panel, &layout, theme, look);
    let mut content = Scene::new([0.0; 4]);
    content.clip = Some([
        layout.panel.x + 1.0,
        layout.panel.y + 1.0,
        (layout.panel.w - 2.0).max(1.0),
        (layout.panel.h - 2.0).max(1.0),
    ]);
    for page in MediaDialogPage::ALL {
        let offset = (page.index() as f32 - page_pos) * layout.panel.w;
        if offset.abs() >= layout.panel.w {
            continue;
        }
        let mut page_extras = extras.clone();
        page_extras.page = page;
        let page_scene = media_dialog_page_scene(model, theme, look, &page_extras, false);
        content.append_transformed(&page_scene, (offset, 0.0), 1.0);
    }
    (panel, Some(content))
}

pub fn media_dialog_player_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(&mut scene, &layout, theme, look);
    }

    paint_cover(&mut scene, &layout, model, theme);

    let (title, artist, player) = display_fields(model.media.as_ref());
    let title_size = look.fs(18.0).max(14.0);
    let artist_size = look.fs(13.0).max(10.5);
    let source_size = look.fs(11.0).max(9.0);
    let line_gap = look.dp(3.0).max(2.0);

    let mut stack_h = line_height(title_size);
    if !artist.is_empty() {
        stack_h += line_gap + line_height(artist_size);
    }
    if !player.is_empty() {
        stack_h += line_gap + line_height(source_size);
    }
    let stack_y = layout.cover.y + ((layout.cover.h - stack_h) * 0.5).max(0.0);
    let title_text = capped_text(&title, layout.header_w, title_size);
    scene.text(
        layout.info_x,
        stack_y,
        title_text,
        title_size,
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    let mut cursor_y = stack_y + line_height(title_size);
    if !artist.is_empty() {
        cursor_y += line_gap;
        let artist_text = capped_text(&artist, layout.info_w, artist_size);
        scene.text(
            layout.info_x,
            cursor_y,
            artist_text,
            artist_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        cursor_y += line_height(artist_size);
    }
    let _ = cursor_y;
    if !player.is_empty() {
        cursor_y += line_gap;
        let chip = layout.source_chip;
        if chip.w > 0.0 {
            scene.round_rect(
                chip.x,
                chip.y,
                chip.w,
                chip.h,
                chip.h * 0.5,
                color_alpha(rgba(theme.surface_container_highest, 1.0), 0.9),
            );
            let many = extras.players.len() > 1;
            let text_x = chip.x + look.dp(10.0).max(6.0);
            let text_w = (chip.w - look.dp(20.0).max(12.0)).max(10.0);
            scene.text(
                text_x,
                text_vcenter(chip.cy(), source_size),
                capped_text(&player, text_w, source_size),
                source_size,
                600,
                rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
            );
            if many {
                let icon_size = look.dp(14.0).max(10.0);
                scene.text_anchored(
                    chip.right() - look.dp(8.0).max(5.0) - icon_size * 0.5,
                    text_vcenter(chip.cy(), icon_size),
                    "swap_horiz",
                    icon_size,
                    400,
                    rgba(theme.on_surface_variant, 1.0),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
    }

    let has_media = model.media.is_some();
    let close_hover = model.hover == Some(MediaDialogAction::Close);
    let close_pressed = model.pressed == Some(MediaDialogAction::Close);
    draw_icon_button(
        &mut scene,
        layout.close,
        "close",
        look.dp(18.0).max(15.0),
        rgba(theme.on_surface_variant, 1.0),
        theme,
        close_hover,
        close_pressed,
        false,
    );
    let (lyrics_button, queue_button) = player_page_buttons(&layout, look);
    let extra_icon = look.dp(17.0).max(14.0);
    draw_icon_button(
        &mut scene,
        lyrics_button,
        "lyrics",
        extra_icon,
        rgba(theme.on_surface_variant, 1.0),
        theme,
        false,
        false,
        false,
    );
    draw_icon_button(
        &mut scene,
        queue_button,
        "list",
        extra_icon,
        rgba(theme.on_surface_variant, 1.0),
        theme,
        false,
        false,
        false,
    );

    paint_progress(&mut scene, &layout, model, theme, look);

    // Transport: previous / play-pause / next around the pill.
    let previous_hover = model.hover == Some(MediaDialogAction::Previous);
    let previous_pressed = model.pressed == Some(MediaDialogAction::Previous);
    let next_hover = model.hover == Some(MediaDialogAction::Next);
    let next_pressed = model.pressed == Some(MediaDialogAction::Next);
    let side_glyph = look.dp(26.0).max(20.0);
    let enabled_ink = rgba(theme.on_surface, 1.0);
    let disabled_ink = color_alpha(enabled_ink, 0.38);
    draw_icon_button(
        &mut scene,
        layout.previous,
        "skip_previous",
        side_glyph,
        if has_media { enabled_ink } else { disabled_ink },
        theme,
        has_media && (previous_hover || previous_pressed),
        has_media && previous_pressed,
        true,
    );
    draw_icon_button(
        &mut scene,
        layout.next,
        "skip_next",
        side_glyph,
        if has_media { enabled_ink } else { disabled_ink },
        theme,
        has_media && (next_hover || next_pressed),
        has_media && next_pressed,
        true,
    );

    let play_hover = model.hover == Some(MediaDialogAction::PlayPause);
    let play_pressed = model.pressed == Some(MediaDialogAction::PlayPause);
    let scale = if has_media { model.play_scale } else { 1.0 };
    let play_w = layout.play.w * scale;
    let play_h = layout.play.h * scale;
    let play_rect = Rect {
        x: layout.play.cx() - play_w * 0.5,
        y: layout.play.cy() - play_h * 0.5,
        w: play_w,
        h: play_h,
    };
    let base_radius = play_h * 0.5;
    let pressed_radius = layout.play.h * 0.28;
    let play_radius = if has_media {
        (base_radius + (pressed_radius - base_radius) * model.play_radius_t)
            .clamp(look.dp(4.0).min(base_radius), base_radius)
    } else {
        base_radius
    };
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
    if has_media && (play_hover || play_pressed) {
        let layer = rgba(
            theme.on_primary,
            if play_pressed {
                STATE_PRESSED
            } else {
                STATE_HOVER
            },
        );
        scene.round_rect(
            play_rect.x,
            play_rect.y,
            play_rect.w,
            play_rect.h,
            play_radius,
            layer,
        );
    }
    let playing = model
        .media
        .as_ref()
        .is_some_and(|media| media.status == PlaybackState::Playing);
    let play_glyph = if playing { "pause" } else { "play_arrow" };
    let glyph_size = (layout.play.h * 0.5).max(18.0);
    scene.text_anchored(
        layout.play.cx(),
        text_vcenter(layout.play.cy(), glyph_size),
        play_glyph,
        glyph_size,
        400,
        if has_media {
            rgba(theme.on_primary, 1.0)
        } else {
            color_alpha(rgba(theme.on_primary, 1.0), 0.45)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }

    if let Some(frame) = extras.visualizer.as_ref() {
        if frame.levels.len() > 1 && (frame.active || frame.max_level() > 0.01) {
            let visualizer_area = Rect {
                x: layout.cover.x + look.dp(6.0),
                y: layout.cover.y + layout.cover.h * 0.58,
                w: (layout.cover.w - look.dp(12.0)).max(1.0),
                h: (layout.cover.h * 0.34).max(1.0),
            };
            let bars = visualizer_bar_rects(visualizer_area, &frame.levels, 16);
            for bar in bars {
                scene.round_rect(
                    bar.x,
                    bar.y,
                    bar.w,
                    bar.h,
                    bar.w * 0.5,
                    rgba(theme.primary, if frame.active { 0.9 } else { 0.5 }),
                );
            }
        }
    }
    if let Some(percent) = extras.volume_percent {
        let label = format!("Vol {percent}%");
        let size = look.fs(11.0).max(9.5);
        let glyph = if percent == 0 {
            "volume_off"
        } else if percent < 50 {
            "volume_down"
        } else {
            "volume_up"
        };
        let chip_w = text_width(&label, size) + look.dp(24.0);
        let chip_h = look.dp(22.0).max(18.0);
        let chip = Rect {
            x: layout.cover.x + look.dp(4.0),
            y: layout.cover.y + look.dp(4.0),
            w: chip_w.min(layout.cover.w - look.dp(8.0)).max(1.0),
            h: chip_h,
        };
        scene.round_rect(
            chip.x,
            chip.y,
            chip.w,
            chip.h,
            chip.h * 0.5,
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.72),
        );
        scene.text(
            chip.x + look.dp(6.0),
            text_vcenter(chip.cy(), size),
            glyph,
            size,
            400,
            rgba(theme.on_surface, 1.0),
            FontFamily::Icons,
        );
        scene.text(
            chip.x + look.dp(20.0),
            text_vcenter(chip.cy(), size),
            label,
            size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Mono,
        );
    }
    if let Some(seek_ms) = extras.seek_preview_ms {
        let size = look.fs(11.0).max(9.5);
        let label = format!("→ {}", format_time_ms(seek_ms));
        let text_h = line_height(size);
        let y = layout.progress.y - text_h - look.dp(4.0);
        scene.text(
            layout.progress.x,
            y,
            label,
            size,
            600,
            rgba(theme.primary, 1.0),
            FontFamily::Mono,
        );
    }

    scene
}

pub fn media_dialog_lyrics_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(&mut scene, &layout, theme, look);
    }
    let (title, artist, _) = display_fields(model.media.as_ref());
    let header = if artist.is_empty() {
        title
    } else {
        format!("{title}  ·  {artist}")
    };
    paint_page_header(&mut scene, &layout, theme, look, &header);
    let body = page_body_rect(&layout, look);
    let Some(state) = extras.lyrics.as_ref() else {
        let size = look.fs(13.0).max(10.5);
        scene.text(
            body.x,
            body.y,
            "No lyrics loaded",
            size,
            500,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
        return scene;
    };
    if state.lyrics.lines.is_empty() {
        let size = look.fs(13.0).max(10.5);
        scene.text(
            body.x,
            body.y,
            "No lyrics found",
            size,
            500,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
        return scene;
    }
    let geometry = lyrics_view_geometry(
        body,
        state,
        if state.lyrics.synced {
            None
        } else {
            Some(extras.lyrics_scroll_lines)
        },
        look,
    );
    let font_size = look.fs(16.0).max(12.0);
    let text_h = line_height(font_size);
    for line_box in geometry.lines {
        let Some(entry) = state.lyrics.lines.get(line_box.index) else {
            continue;
        };
        let text = capped_text(entry.text.trim(), body.w, font_size);
        if text.is_empty() {
            continue;
        }
        let current = line_box.current;
        let distance = state
            .current_index
            .map(|index| index.abs_diff(line_box.index))
            .unwrap_or(0);
        let color = if current {
            rgba(theme.primary, 1.0)
        } else if !state.lyrics.synced {
            rgba(theme.on_surface, 0.9)
        } else {
            let alpha = (0.68 - 0.10 * distance.min(3) as f32).max(0.32);
            color_alpha(rgba(theme.on_surface_variant, 1.0), alpha)
        };
        let y = line_box.rect.y + (line_box.rect.h - text_h).max(0.0) * 0.5;
        scene.text(
            body.x,
            y,
            text,
            font_size,
            if current { 600 } else { 450 },
            color,
            FontFamily::Sans,
        );
        if current {
            let progress = state.line_progress();
            if progress > 0.0 {
                let bar_h = look.dp(2.0).max(1.5);
                scene.round_rect(
                    body.x,
                    line_box.rect.bottom() - look.dp(3.0).max(2.0),
                    (body.w * progress).max(1.0),
                    bar_h,
                    bar_h * 0.5,
                    rgba(theme.primary, 0.85),
                );
            }
        }
    }
    scene
}

pub fn media_dialog_queue_scene(
    model: &MediaDialogModel,
    theme: &ThemePalette,
    look: &LookConfig,
    extras: &MediaDialogExtras,
    include_panel: bool,
) -> Scene {
    let layout = media_dialog_layout(model, look);
    let mut scene = Scene::new([0.0; 4]);
    if include_panel {
        paint_dialog_panel(&mut scene, &layout, theme, look);
    }
    let active_index = extras.active_player_index();
    let header = match active_index.and_then(|index| extras.players.get(index)) {
        Some(player) if extras.players.len() > 1 => {
            format!("{}  ·  {}/{}", player.name, active_index.unwrap_or(0) + 1, extras.players.len())
        }
        _ => "Queue".to_owned(),
    };
    paint_page_header(&mut scene, &layout, theme, look, &header);
    let body = page_body_rect(&layout, look);
    let entries = extras
        .queue
        .as_ref()
        .map(|queue| queue.entries.as_slice())
        .unwrap_or(&[]);
    let queue_layout = queue_view_layout(
        body,
        extras.players.len(),
        entries.len(),
        extras.queue.as_ref().and_then(|queue| queue.current),
        look,
    );
    let row_font = look.fs(12.5).max(10.5);
    let row_text_h = line_height(row_font);
    for (index, row) in queue_layout.player_rows.iter().enumerate() {
        let Some(player) = extras.players.get(index) else {
            continue;
        };
        let active = active_index == Some(index);
        if active {
            scene.round_rect(
                row.x,
                row.y + look.dp(2.0),
                row.w,
                (row.h - look.dp(4.0)).max(1.0),
                look.rad(8.0),
                color_alpha(rgba(theme.primary, 1.0), 0.16),
            );
        }
        let dot_r = look.dp(3.0).max(2.0);
        scene.circle(
            row.x + dot_r + look.dp(4.0),
            row.cy(),
            dot_r,
            if player.status == Some(PlaybackState::Playing) {
                rgba(theme.primary, 1.0)
            } else {
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.55)
            },
        );
        let label = if player.name.trim().is_empty() {
            player.instance.clone()
        } else {
            player.name.clone()
        };
        let text_x = row.x + look.dp(16.0);
        let max_w = (row.w - look.dp(28.0)).max(1.0);
        scene.text(
            text_x,
            row.y + (row.h - row_text_h).max(0.0) * 0.5,
            capped_text(&label, max_w, row_font),
            row_font,
            if active { 650 } else { 450 },
            if active {
                rgba(theme.on_surface, 1.0)
            } else {
                rgba(theme.on_surface_variant, 0.9)
            },
            FontFamily::Sans,
        );
        if extras.players.len() > 1 {
            scene.text_anchored(
                row.right() - look.dp(4.0),
                text_vcenter(row.cy(), look.dp(14.0)),
                "swap_horiz",
                look.dp(14.0),
                400,
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.8),
                FontFamily::Icons,
                TextAnchor::End,
            );
        }
    }
    for (slot, row) in queue_layout.queue_rows.iter().enumerate() {
        let index = queue_layout.queue_start + slot;
        let Some(entry) = entries.get(index) else {
            continue;
        };
        let current = extras
            .queue
            .as_ref()
            .and_then(|queue| queue.current)
            == Some(index);
        if current {
            scene.round_rect(
                row.x,
                row.y + look.dp(2.0),
                row.w,
                (row.h - look.dp(4.0)).max(1.0),
                look.rad(8.0),
                color_alpha(rgba(theme.primary, 1.0), 0.16),
            );
        }
        let text = if entry.artist.trim().is_empty() {
            entry.title.clone()
        } else {
            format!("{} — {}", entry.title, entry.artist)
        };
        scene.text(
            row.x + look.dp(6.0),
            row.y + (row.h - row_text_h).max(0.0) * 0.5,
            capped_text(&text, (row.w - look.dp(12.0)).max(1.0), row_font),
            row_font,
            if current { 650 } else { 450 },
            if current {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.on_surface_variant, 0.92)
            },
            FontFamily::Sans,
        );
    }
    if extras.players.is_empty() && entries.is_empty() {
        let size = look.fs(13.0).max(10.5);
        scene.text(
            body.x,
            body.y,
            "No players or queue",
            size,
            500,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
    } else if entries.is_empty() && !extras.players.is_empty() {
        let y = body.y
            + queue_layout.player_rows.len() as f32 * queue_layout.row_height
            + look.dp(4.0);
        if y < body.bottom() {
            let size = look.fs(12.0).max(10.0);
            scene.text(
                body.x + look.dp(6.0),
                y,
                "Queue unavailable",
                size,
                500,
                rgba(theme.on_surface_variant, 0.8),
                FontFamily::Sans,
            );
        }
    }
    scene
}
