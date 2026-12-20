// SPDX-License-Identifier: LicenseRef-Unknown
//! Lockscreen scene painting and UI builder.

use super::*;

pub fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

pub fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, color[3] * alpha.clamp(0.0, 1.0))
}

pub fn mix_rgb8(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
    ]
}

pub fn success_rgb(theme: &ThemePalette) -> [u8; 3] {
    theme.tertiary
}

pub fn warning_rgb(theme: &ThemePalette) -> [u8; 3] {
    mix_rgb8(theme.tertiary, theme.error, 0.35)
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".into();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub fn elide_to_width(text: &str, width: f32, size: f32) -> String {
    let max_chars = ((width.max(0.0)) / (size.max(1.0) * 0.56)).floor() as usize;
    truncate_chars(text, max_chars)
}

pub fn transform_rect(rect: Rect, origin: (f32, f32), scale: f32, offset: (f32, f32)) -> Rect {
    Rect {
        x: origin.0 + (rect.x - origin.0) * scale + offset.0,
        y: origin.1 + (rect.y - origin.1) * scale + offset.1,
        w: rect.w * scale,
        h: rect.h * scale,
    }
}

pub fn draw_glyph(scene: &mut Scene, cx: f32, cy: f32, glyph: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        cx,
        text_vcenter(cy, size),
        glyph,
        size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_weather(
    scene: &mut Scene,
    weather: &LockWeather,
    theme: &ThemePalette,
    look: &LookConfig,
    x: f32,
    y: f32,
    alpha: f32,
    focus_k: f32,
    reveal_y: f32,
) -> Rect {
    let base = alpha * (1.0 - focus_k * 0.6);
    if base <= 0.005 {
        return Rect { x, y, w: 0.0, h: 0.0 };
    }
    let icon = look.dp(52.0);
    let temp_size = look.fs(26.0).max(16.0);
    let desc_size = look.fs(14.0).max(10.0);
    let detail_size = look.fs(11.0).max(8.0);
    let ox = x;
    let oy = y + reveal_y;
    let accent = color_alpha(rgba(theme.primary, 1.0), base);
    let cloud = color_alpha(rgba(theme.on_surface, 1.0), base);
    let glyph = weather.glyph();
    if matches!(glyph, "wb_sunny" | "bedtime") {
        draw_glyph(scene, ox + icon * 0.5, oy + icon * 0.5, glyph, icon, accent);
    } else {
        draw_glyph(scene, ox + icon * 0.5, oy + icon * 0.5, glyph, icon, cloud);
    }
    let tx = ox + icon + look.dp(14.0);
    scene.text(
        tx,
        text_vcenter(oy + icon * 0.5, temp_size),
        weather.temp_text.clone(),
        temp_size,
        520,
        color_alpha(rgba(theme.on_surface, 1.0), base),
        FontFamily::Sans,
    );
    let temp_w = weather.temp_text.chars().count() as f32 * temp_size * 0.56;
    let sep_x = tx + temp_w + look.dp(14.0);
    scene.rect(
        sep_x,
        oy + (icon - look.dp(26.0)) * 0.5,
        1.0,
        look.dp(26.0),
        color_alpha(rgba(theme.outline, 1.0), 0.45 * base),
    );
    let dx = sep_x + look.dp(14.0);
    let desc_w = weather.description.chars().count() as f32 * desc_size * 0.56;
    let detail_w = weather.detail.chars().count() as f32 * detail_size * 0.56;
    let total_w = icon + look.dp(14.0) + temp_w + look.dp(14.0) + 1.0 + look.dp(14.0)
        + desc_w.max(detail_w);
    scene.text(
        dx,
        text_vcenter(oy + icon * 0.5 - look.dp(10.0), desc_size),
        weather.description.clone(),
        desc_size,
        420,
        color_alpha(rgba(theme.on_surface, 1.0), base),
        FontFamily::Sans,
    );
    scene.text(
        dx,
        text_vcenter(oy + icon * 0.5 + look.dp(11.0), detail_size),
        weather.detail.clone(),
        detail_size,
        420,
        color_alpha(rgba(theme.on_surface_variant, 1.0), 0.8 * base),
        FontFamily::Sans,
    );
    Rect {
        x: ox,
        y: oy,
        w: total_w,
        h: icon,
    }
}

pub struct ChipSpec {
    pub glyph: &'static str,
    pub label: String,
    pub tone: Rgba,
    pub width: f32,
}

pub fn chip_specs(
    chips: &LockStatusChips,
    theme: &ThemePalette,
    look: &LookConfig,
    base: f32,
) -> Vec<ChipSpec> {
    let label_size = look.fs(13.0).max(9.0);
    let icon_size = look.dp(18.0);
    let width_for = |label: &str| -> f32 {
        label_size * 0.56 * label.chars().count() as f32 + icon_size + look.dp(9.0) + look.dp(32.0)
    };
    let mut out = Vec::new();
    if let Some(percent) = chips.battery_percent {
        let tone = if chips.battery_low() {
            rgba(theme.error, 1.0)
        } else if chips.charging {
            rgba(success_rgb(theme), 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        };
        let label = format!("{}%", percent.min(100));
        out.push(ChipSpec {
            glyph: chips.battery_glyph(),
            width: width_for(&label),
            label,
            tone: color_alpha(tone, base),
        });
    }
    let net_tone = if chips.network_up {
        rgba(theme.primary, 1.0)
    } else {
        rgba(theme.on_surface_variant, 1.0)
    };
    let net_label = if chips.network_label.trim().is_empty() {
        "Offline".to_owned()
    } else {
        chips.network_label.clone()
    };
    out.push(ChipSpec {
        glyph: chips.network_glyph(),
        width: width_for(&net_label),
        label: net_label,
        tone: color_alpha(net_tone, base),
    });
    if let Some(bt) = &chips.bluetooth {
        let label = bt.label();
        let glyph = if bt.enabled {
            "bluetooth"
        } else {
            "bluetooth_disabled"
        };
        let tone = if bt.enabled && !bt.connected_names.is_empty() {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        };
        out.push(ChipSpec {
            glyph,
            width: width_for(&label),
            label,
            tone: color_alpha(tone, base),
        });
    }
    if chips.dnd {
        let label = "Do not disturb".to_owned();
        out.push(ChipSpec {
            glyph: "notifications_off",
            width: width_for(&label),
            label,
            tone: color_alpha(rgba(warning_rgb(theme), 1.0), base),
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn draw_chips(
    scene: &mut Scene,
    chips: &LockStatusChips,
    theme: &ThemePalette,
    look: &LookConfig,
    right_x: f32,
    top_y: f32,
    alpha: f32,
    focus_k: f32,
    reveal_y: f32,
) -> Rect {
    let base = alpha * (1.0 - focus_k * 0.6);
    if base <= 0.005 {
        return Rect {
            x: right_x,
            y: top_y,
            w: 0.0,
            h: 0.0,
        };
    }
    let specs = chip_specs(chips, theme, look, base);
    if specs.is_empty() {
        return Rect {
            x: right_x,
            y: top_y,
            w: 0.0,
            h: 0.0,
        };
    }
    let height = look.dp(40.0);
    let gap = look.dp(3.0);
    let total_w: f32 = specs.iter().map(|s| s.width).sum::<f32>()
        + gap * (specs.len().saturating_sub(1)) as f32;
    let start_x = right_x - total_w;
    let y = top_y + reveal_y;
    let mut x = start_x;
    let small = look.dp(8.0);
    let label_size = look.fs(13.0).max(9.0);
    let icon_size = look.dp(18.0);
    for (i, spec) in specs.iter().enumerate() {
        let lead = i == 0;
        let tail = i + 1 == specs.len();
        let radii = [
            if lead { height * 0.5 } else { small },
            if tail { height * 0.5 } else { small },
            if tail { height * 0.5 } else { small },
            if lead { height * 0.5 } else { small },
        ];
        scene.round_rect_radii(
            x,
            y,
            spec.width,
            height,
            radii,
            color_alpha(rgba(theme.surface_container, 1.0), base),
        );
        let content_x = x + look.dp(16.0);
        draw_glyph(
            scene,
            content_x + icon_size * 0.5,
            y + height * 0.5,
            spec.glyph,
            icon_size,
            spec.tone,
        );
        let label_x = content_x + icon_size + look.dp(9.0);
        scene.text(
            label_x,
            text_vcenter(y + height * 0.5, label_size),
            spec.label.clone(),
            label_size,
            520,
            color_alpha(rgba(theme.on_surface, 1.0), base),
            FontFamily::Sans,
        );
        x += spec.width + gap;
    }
    Rect {
        x: start_x,
        y,
        w: total_w,
        h: height,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_auth_card(
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    x: f32,
    y: f32,
    width: f32,
    now_ms: u64,
    shake_x: f32,
) -> (Scene, AuthCardLayout) {
    let mut scene = Scene::new([0.0; 4]);
    let pad = look.dp(24.0);
    let avatar = look.dp(84.0);
    let field_h = look.dp(56.0);
    let spacing = look.dp(14.0);
    let name_size = look.fs(20.0).max(14.0);
    let user_size = look.fs(12.0).max(9.0);
    let field_size = look.fs(15.0).max(11.0);
    let status_size = look.fs(12.0).max(9.0);
    let label_sm = look.fs(11.0).max(8.0);
    let show_user = !state.user.username.is_empty()
        && state.user.username != state.user.display_name;
    let name_block_h = line_height(name_size)
        + if show_user {
            look.dp(2.0) + line_height(user_size)
        } else {
            0.0
        };
    let has_status = state.has_status(now_ms);
    let status_h = if has_status { look.dp(22.0) } else { 0.0 };
    let spacer = look.dp(6.0);
    let mut children = vec![avatar, name_block_h, spacer, field_h];
    if has_status {
        children.push(status_h);
    }
    let content_h: f32 = children.iter().sum::<f32>()
        + spacing * (children.len().saturating_sub(1)) as f32;
    let card_h = (pad * 2.0 + content_h).max(look.dp(120.0));
    let card = Rect {
        x,
        y,
        w: width,
        h: card_h,
    };
    let good = state.granted();
    let bad = state.locked_out(now_ms)
        || matches!(state.phase, LockPhase::Failed | LockPhase::Error);
    let surface = rgba(theme.surface_container, 1.0);
    let surface_highest = rgba(theme.surface_container_highest, 1.0);
    let text_color = rgba(theme.on_surface, 1.0);
    let subtext = rgba(theme.on_surface_variant, 1.0);
    let accent = rgba(theme.primary, 1.0);
    let error = rgba(theme.error, 1.0);
    let success = rgba(success_rgb(theme), 1.0);
    let card_radius = look.rad(28.0);
    scene.round_rect(x, y, width, card_h, card_radius, surface);

    // Avatar with scalloped ring.
    let ax = x + (width - avatar) * 0.5;
    let mut cy = y + pad;
    let ring = avatar + look.dp(10.0);
    if state.focused || good || bad {
        let ring_color = if good {
            success
        } else if bad {
            error
        } else {
            color_alpha(accent, 0.7)
        };
        scene.material_shape_rotated(
            ax - look.dp(5.0),
            cy - look.dp(5.0),
            ring,
            ring,
            MaterialShape::Cookie12Sided,
            0.0,
            ring_color,
        );
    }
    scene.material_shape_rotated(
        ax,
        cy,
        avatar,
        avatar,
        MaterialShape::Cookie12Sided,
        0.0,
        rgba(theme.primary_container, 1.0),
    );
    let initials_size = look.fs(28.0).max(18.0);
    scene.text_anchored(
        ax + avatar * 0.5,
        text_vcenter(cy + avatar * 0.5, initials_size),
        state.user.initials.clone(),
        initials_size,
        560,
        rgba(theme.on_primary_container, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    cy += avatar + spacing;

    // Names.
    scene.text_anchored(
        x + width * 0.5,
        cy,
        elide_to_width(
            if state.user.display_name.is_empty() {
                &state.user.username
            } else {
                &state.user.display_name
            },
            width - pad * 2.0,
            name_size,
        ),
        name_size,
        520,
        text_color,
        FontFamily::Sans,
        TextAnchor::Center,
    );
    if show_user {
        scene.text_anchored(
            x + width * 0.5,
            cy + line_height(name_size) + look.dp(2.0),
            elide_to_width(&state.user.username, width - pad * 2.0, user_size),
            user_size,
            420,
            color_alpha(subtext, 0.75),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    cy += name_block_h + spacing;
    cy += spacer + spacing;
    let field_y = cy;

    // Field pill (translated by the wrong-password shake).
    let pill_x = x + pad + shake_x;
    let pill_w = width - pad * 2.0;
    let pill = Rect {
        x: pill_x,
        y: field_y,
        w: pill_w,
        h: field_h,
    };
    let pill_fill = if good {
        color_alpha(success, 0.16)
    } else if bad {
        color_alpha(error, 0.14)
    } else {
        surface_highest
    };
    let pill_radius = look.pill(field_h);
    let bordered = state.focused || bad || good;
    let border_color = if good {
        success
    } else if bad {
        error
    } else {
        accent
    };
    if bordered {
        scene.outlined_round_rect(
            pill.x, pill.y, pill.w, pill.h, pill_radius, 2.0, pill_fill, border_color,
        );
    } else {
        scene.round_rect(pill.x, pill.y, pill.w, pill.h, pill_radius, pill_fill);
    }

    // Leading glyph.
    let leading_size = look.dp(20.0);
    let leading_glyph = if good {
        "lock_open"
    } else if state.phase == LockPhase::Prompting {
        "key"
    } else {
        "lock"
    };
    let leading_color = if good {
        success
    } else if bad {
        error
    } else if state.focused {
        accent
    } else {
        subtext
    };
    let leading_cx = pill.x + look.dp(20.0) + leading_size * 0.5;
    draw_glyph(
        &mut scene,
        leading_cx,
        pill.cy(),
        leading_glyph,
        leading_size,
        leading_color,
    );

    // Trailing buttons.
    let submit_d = look.dp(44.0);
    let submit = Rect {
        x: pill.right() - look.dp(6.0) - submit_d,
        y: pill.cy() - submit_d * 0.5,
        w: submit_d,
        h: submit_d,
    };
    let eye_visible = state.field.secret
        && !state.field.is_empty()
        && !state.busy()
        && state.accepts_input(now_ms);
    let eye = eye_visible.then(|| {
        let d = look.dp(40.0);
        Rect {
            x: submit.x - look.dp(2.0) - d,
            y: pill.cy() - d * 0.5,
            w: d,
            h: d,
        }
    });
    let text_left = pill.x + look.dp(20.0) + leading_size + look.dp(14.0);
    let text_right = (eye.map(|r| r.x).unwrap_or(submit.x)) - look.dp(10.0);
    let text_w = (text_right - text_left).max(1.0);
    let field_color = if good {
        success
    } else if bad {
        error
    } else {
        text_color
    };

    if state.field.is_empty() {
        let placeholder = if state.locked_out(now_ms) {
            "Locked"
        } else if state.phase == LockPhase::Prompting && !state.prompt.is_empty() {
            &state.prompt
        } else {
            "Password"
        };
        if !state.busy() {
            let size = field_size.min(field_h * 0.4);
            scene.text(
                text_left,
                text_vcenter(pill.cy(), size),
                elide_to_width(placeholder, text_w, size),
                size,
                420,
                color_alpha(
                    if state.focused { subtext } else { subtext },
                    if state.focused { 0.9 } else { 0.6 },
                ),
                FontFamily::Sans,
            );
        }
    } else if state.field.secret && !state.field.reveal {
        // PasswordEcho beads.
        let dot_d = look.dp(9.0).max(2.0);
        let spacing_dot = dot_d + look.dp(5.0);
        let max_dots = ((text_w + look.dp(5.0)) / spacing_dot).floor().max(1.0) as usize;
        let count = state.field.char_count();
        let selection = state.field.selection();
        let shown = count.min(max_dots);
        for i in 0..shown {
            let cx = text_left + dot_d * 0.5 + i as f32 * spacing_dot;
            if selection.is_some_and(|(a, b)| i >= a && i < b) {
                scene.round_rect(
                    cx - dot_d * 0.75,
                    pill.cy() - dot_d * 0.75,
                    dot_d * 1.5,
                    dot_d * 1.5,
                    dot_d * 0.75,
                    color_alpha(accent, 0.35),
                );
            }
            let color = if selection.is_some_and(|(a, b)| i >= a && i < b) {
                accent
            } else {
                field_color
            };
            scene.circle(cx, pill.cy(), dot_d * 0.5, color);
        }
        let busy = state.busy();
        if busy {
            // Small trailing ellipsis while PAM owns the turn.
            let _ = count;
        }
    } else {
        // Normal echo (PAM asked for visible text, or the eye is toggled).
        let size = field_size;
        let visible = elide_to_width(state.field.text(), text_w - look.dp(4.0), size);
        scene.text(
            text_left,
            text_vcenter(pill.cy(), size),
            visible,
            size,
            420,
            field_color,
            FontFamily::Sans,
        );
        if state.focused {
            let chars_before = state.field.cursor.min(state.field.char_count());
            let raw_x = text_left + chars_before as f32 * size * 0.56;
            let cursor_x = raw_x.clamp(text_left, text_right - dp2(look));
            scene.rect(
                cursor_x,
                pill.cy() - line_height(size) * 0.5,
                look.dp(2.0).max(1.0),
                line_height(size),
                color_alpha(accent, if state.busy() { 0.4 } else { 1.0 }),
            );
        }
    }

    if let Some(eye_rect) = eye {
        let glyph = if state.field.reveal {
            "visibility_off"
        } else {
            "visibility"
        };
        draw_glyph(
            &mut scene,
            eye_rect.cx(),
            eye_rect.cy(),
            glyph,
            look.dp(19.0),
            subtext,
        );
    }

    // Submit button.
    let can_submit = !state.field.is_empty() && state.accepts_input(now_ms);
    let submit_fill = if good {
        success
    } else if can_submit || state.busy() {
        accent
    } else {
        color_alpha(rgba(theme.outline, 1.0), 0.35)
    };
    scene.round_rect(
        submit.x,
        submit.y,
        submit.w,
        submit.h,
        look.pill(submit.w),
        submit_fill,
    );
    if state.busy() {
        let dots = 8usize;
        let radius = look.dp(7.0);
        let phase = (now_ms / 90) % dots as u64;
        let spinner_color = if can_submit {
            rgba(theme.on_primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.8)
        };
        for i in 0..dots {
            let angle =
                std::f32::consts::TAU * i as f32 / dots as f32;
            let cx = submit.cx() + angle.cos() * radius;
            let cy_s = submit.cy() + angle.sin() * radius;
            let a = if (i as u64 + phase) % 3 == 0 { 1.0 } else { 0.35 };
            scene.circle(cx, cy_s, look.dp(1.6).max(1.0), color_alpha(spinner_color, a));
        }
    } else {
        let glyph = if good { "check" } else { "arrow_forward" };
        let color = if good {
            rgba(theme.on_tertiary, 1.0)
        } else if can_submit {
            rgba(theme.on_primary, 1.0)
        } else {
            color_alpha(subtext, 0.6)
        };
        draw_glyph(
            &mut scene,
            submit.cx(),
            submit.cy(),
            glyph,
            look.dp(20.0),
            color,
        );
    }

    // Status line.
    let status_y = field_y + field_h + spacing;
    let status = Rect {
        x: x + pad,
        y: status_y,
        w: width - pad * 2.0,
        h: status_h,
    };
    if has_status {
        let status_text = state.status_text(now_ms);
        let status_kind = state.status_kind(now_ms);
        let mut marks_left = status.right();
        let layout_short = state.layout_short();
        if !layout_short.is_empty() && state.focused && state.accepts_input(now_ms) {
            let chip_h = look.dp(20.0);
            let chip_w = label_sm * 0.56 * layout_short.chars().count() as f32 + look.dp(18.0);
            let chip_x = marks_left - chip_w;
            scene.round_rect(
                chip_x,
                status.cy() - chip_h * 0.5,
                chip_w,
                chip_h,
                chip_h * 0.5,
                surface_highest,
            );
            scene.text_anchored(
                chip_x + chip_w * 0.5,
                text_vcenter(status.cy(), label_sm),
                layout_short,
                label_sm,
                520,
                subtext,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            marks_left = chip_x - look.dp(6.0);
        }
        if state.caps_lock {
            let chip_h = look.dp(20.0);
            let icon_size = look.dp(13.0);
            let label = "Caps Lock";
            let label_w = label_sm * 0.56 * label.chars().count() as f32;
            let row_w = icon_size + look.dp(4.0) + label_w;
            let chip_w = row_w + look.dp(16.0);
            let chip_x = marks_left - chip_w;
            let warning = rgba(warning_rgb(theme), 1.0);
            scene.round_rect(
                chip_x,
                status.cy() - chip_h * 0.5,
                chip_w,
                chip_h,
                chip_h * 0.5,
                color_alpha(warning, 0.18),
            );
            let row_x = chip_x + look.dp(8.0);
            draw_glyph(
                &mut scene,
                row_x + icon_size * 0.5,
                status.cy(),
                "keyboard_capslock",
                icon_size,
                warning,
            );
            scene.text(
                row_x + icon_size + look.dp(4.0),
                text_vcenter(status.cy(), label_sm),
                label,
                label_sm,
                520,
                warning,
                FontFamily::Sans,
            );
            marks_left = chip_x - look.dp(6.0);
        }
        if !status_text.is_empty() {
            let status_color = match status_kind {
                LockStatusKind::Error => error,
                LockStatusKind::Good => success,
                LockStatusKind::Info => subtext,
                LockStatusKind::None => color_alpha(subtext, 0.65),
            };
            let max_w = (marks_left - status.x - look.dp(8.0)).max(1.0);
            scene.text(
                status.x,
                text_vcenter(status.cy(), status_size),
                elide_to_width(&status_text, max_w, status_size),
                status_size,
                if status_kind == LockStatusKind::Error {
                    520
                } else {
                    420
                },
                status_color,
                FontFamily::Sans,
            );
        }
    }

    (
        scene,
        AuthCardLayout {
            card,
            pill,
            eye,
            submit,
            status,
        },
    )
}

pub fn dp2(look: &LookConfig) -> f32 {
    look.dp(2.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_media_card(
    media: &LockMedia,
    theme: &ThemePalette,
    look: &LookConfig,
    x: f32,
    y: f32,
    width: f32,
) -> (Scene, Rect, [Rect; 3]) {
    let mut scene = Scene::new([0.0; 4]);
    let height = look.dp(124.0);
    let card = Rect {
        x,
        y,
        w: width,
        h: height,
    };
    scene.round_rect(x, y, width, height, look.rad(28.0), rgba(theme.surface_container, 1.0));
    let art_size = look.dp(80.0);
    let art = Rect {
        x: x + look.dp(18.0),
        y: card.cy() - art_size * 0.5,
        w: art_size,
        h: art_size,
    };
    scene.round_rect(
        art.x,
        art.y,
        art.w,
        art.h,
        look.rad(16.0),
        rgba(theme.primary_container, 1.0),
    );
    draw_glyph(
        &mut scene,
        art.cx(),
        art.cy(),
        "music_note",
        look.dp(30.0),
        rgba(theme.on_primary_container, 1.0),
    );

    // Transport buttons right-aligned.
    let d_prev = look.dp(36.0);
    let d_play = look.dp(40.0);
    let d_next = look.dp(36.0);
    let transport_w = d_prev + d_play + d_next;
    let prev = Rect {
        x: x + width - look.dp(12.0) - transport_w,
        y: card.cy() - d_prev * 0.5,
        w: d_prev,
        h: d_prev,
    };
    let play = Rect {
        x: prev.right(),
        y: card.cy() - d_play * 0.5,
        w: d_play,
        h: d_play,
    };
    let next = Rect {
        x: play.right(),
        y: card.cy() - d_next * 0.5,
        w: d_next,
        h: d_next,
    };
    let subtext = rgba(theme.on_surface_variant, 1.0);
    let accent = rgba(theme.primary, 1.0);
    let dim = color_alpha(subtext, 0.35);
    draw_glyph(
        &mut scene,
        prev.cx(),
        prev.cy(),
        "skip_previous",
        look.dp(19.0),
        if media.can_previous { subtext } else { dim },
    );
    draw_glyph(
        &mut scene,
        play.cx(),
        play.cy(),
        if media.playing { "pause" } else { "play_arrow" },
        look.dp(22.0),
        accent,
    );
    draw_glyph(
        &mut scene,
        next.cx(),
        next.cy(),
        "skip_next",
        look.dp(19.0),
        if media.can_next { subtext } else { dim },
    );

    // Text column.
    let col_x = art.right() + look.dp(16.0);
    let col_w = (prev.x - look.dp(12.0) - col_x).max(1.0);
    let title_size = look.fs(15.0).max(11.0);
    let artist_size = look.fs(12.0).max(9.0);
    let time_size = look.fs(11.0).max(8.0);
    let show_progress = media.length_secs.is_finite() && media.length_secs > 0.0;
    let gap = look.dp(3.0);
    let mut h = line_height(title_size) + gap + line_height(artist_size);
    if show_progress {
        h += gap + look.dp(6.0) + gap + line_height(time_size);
    }
    let mut ty = card.cy() - h * 0.5;
    scene.text(
        col_x,
        ty,
        elide_to_width(&media.title, col_w, title_size),
        title_size,
        520,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    ty += line_height(title_size) + gap;
    scene.text(
        col_x,
        ty,
        elide_to_width(&media.artist, col_w, artist_size),
        artist_size,
        420,
        color_alpha(subtext, 0.75),
        FontFamily::Sans,
    );
    ty += line_height(artist_size) + gap;
    if show_progress {
        let bar_h = look.dp(6.0);
        let track = color_alpha(rgba(theme.on_surface_variant, 1.0), 0.22);
        scene.round_rect(col_x, ty + (bar_h - look.dp(4.0)) * 0.5, col_w, look.dp(4.0).max(2.0), look.dp(2.0), track);
        let fill_w = col_w * media.progress();
        if fill_w > 0.5 {
            scene.round_rect(
                col_x,
                ty + (bar_h - look.dp(4.0)) * 0.5,
                fill_w,
                look.dp(4.0).max(2.0),
                look.dp(2.0),
                accent,
            );
        }
        ty += bar_h + gap;
        scene.text(
            col_x,
            ty,
            LockMedia::format_time(media.position_secs),
            time_size,
            480,
            color_alpha(subtext, 0.75),
            FontFamily::Sans,
        );
        scene.text_anchored(
            col_x + col_w,
            ty,
            LockMedia::format_time(media.length_secs),
            time_size,
            480,
            color_alpha(subtext, 0.75),
            FontFamily::Sans,
            TextAnchor::End,
        );
    }
    (scene, card, [prev, play, next])
}

/// Computes the notification card height for the remaining column room.
pub fn notif_card_height(
    state: &LockscreenState,
    look: &LookConfig,
    max_available: f32,
) -> f32 {
    let head = look.dp(52.0);
    let empty = state.notifications.is_empty();
    let rows_visible = state.notifications.len().min(4);
    let row_h = look.dp(54.0);
    let row_gap = look.dp(6.0);
    let content = head
        + if empty {
            look.dp(96.0)
        } else {
            rows_visible as f32 * (row_h + row_gap) + look.dp(10.0)
        };
    content.min(max_available.max(look.dp(120.0)))
}

pub fn draw_notifs_card(
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> (Scene, Rect) {
    let mut scene = Scene::new([0.0; 4]);
    let card = Rect { x, y, w: width, h: height };
    scene.round_rect(x, y, width, height, look.rad(28.0), rgba(theme.surface_container, 1.0));
    let head_h = look.dp(52.0);
    let title_size = look.fs(15.0).max(11.0);
    let text = rgba(theme.on_surface, 1.0);
    let subtext = rgba(theme.on_surface_variant, 1.0);
    let accent = rgba(theme.primary, 1.0);
    scene.text(
        x + look.dp(22.0),
        text_vcenter(y + head_h * 0.5, title_size),
        "Notifications",
        title_size,
        520,
        text,
        FontFamily::Sans,
    );
    if !state.notifications.is_empty() {
        let count_label = state.notifications.len().to_string();
        let badge_size = look.fs(11.0).max(8.0);
        let badge_h = look.dp(22.0);
        let title_w = title_size * 0.56 * "Notifications".chars().count() as f32;
        let badge_w = (badge_size * 0.56 * count_label.chars().count() as f32 + look.dp(14.0))
            .max(look.dp(22.0));
        let bx = x + look.dp(22.0) + title_w + look.dp(10.0);
        scene.round_rect(
            bx,
            y + head_h * 0.5 - badge_h * 0.5,
            badge_w,
            badge_h,
            badge_h * 0.5,
            accent,
        );
        scene.text_anchored(
            bx + badge_w * 0.5,
            text_vcenter(y + head_h * 0.5, badge_size),
            count_label,
            badge_size,
            520,
            rgba(theme.on_primary, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    if state.notifications.is_empty() {
        let icon_size = look.dp(26.0);
        let center_y = y + head_h + (height - head_h) * 0.5 - look.dp(8.0);
        draw_glyph(
            &mut scene,
            x + width * 0.5,
            center_y - look.dp(12.0),
            if state.status_chips.dnd {
                "notifications_off"
            } else {
                "notifications"
            },
            icon_size,
            color_alpha(subtext, 0.7),
        );
        let empty_size = look.fs(12.0).max(9.0);
        let empty_text = if state.status_chips.dnd {
            "Notifications are paused"
        } else {
            "You are all caught up"
        };
        scene.text_anchored(
            x + width * 0.5,
            text_vcenter(center_y + look.dp(16.0), empty_size),
            empty_text,
            empty_size,
            420,
            color_alpha(subtext, 0.75),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return (scene, card);
    }

    // Compact read-only rows (no actions, no reply, no launch).
    let row_gap = look.dp(6.0);
    let row_h = look.dp(54.0);
    let inset = look.dp(14.0);
    let row_w = (width - inset * 2.0).max(1.0);
    let app_size = look.fs(11.0).max(8.0);
    let time_size = look.fs(10.0).max(8.0);
    let row_title = look.fs(13.0).max(9.0);
    let row_body = look.fs(11.0).max(8.0);
    let mut ry = y + head_h;
    let bottom_limit = y + height - look.dp(8.0);
    for notif in state.notifications.iter().take(4) {
        if ry + row_h > bottom_limit + 0.5 {
            break;
        }
        let row = Rect {
            x: x + inset,
            y: ry,
            w: row_w,
            h: row_h,
        };
        scene.round_rect(
            row.x,
            row.y,
            row.w,
            row.h,
            look.rad(12.0),
            rgba(theme.surface_container_high, 1.0),
        );
        let app = if notif.app.trim().is_empty() {
            "Notification"
        } else {
            notif.app.as_str()
        };
        scene.text(
            row.x + look.dp(10.0),
            row.y + look.dp(6.0),
            elide_to_width(app, row.w - look.dp(70.0), app_size),
            app_size,
            600,
            color_alpha(subtext, 0.8),
            FontFamily::Sans,
        );
        if !notif.time.is_empty() {
            scene.text_anchored(
                row.right() - look.dp(10.0),
                row.y + look.dp(6.0),
                notif.time.clone(),
                time_size,
                450,
                color_alpha(subtext, 0.6),
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
        scene.text(
            row.x + look.dp(10.0),
            row.y + look.dp(20.0),
            elide_to_width(&notif.title, row.w - look.dp(20.0), row_title),
            row_title,
            520,
            text,
            FontFamily::Sans,
        );
        if !notif.body.is_empty() {
            scene.text(
                row.x + look.dp(10.0),
                row.y + look.dp(35.0),
                elide_to_width(&notif.body, row.w - look.dp(20.0), row_body),
                row_body,
                420,
                color_alpha(subtext, 0.75),
                FontFamily::Sans,
            );
        }
        ry += row_h + row_gap;
    }
    (scene, card)
}

pub struct PowerBarParts {
    pub scene: Scene,
    pub bar: Rect,
    pub buttons: Vec<(SessionAction, Rect)>,
    pub cancel: Option<Rect>,
    pub confirm: Option<Rect>,
}

pub fn draw_power_bar(
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    x: f32,
    bottom_y: f32,
) -> PowerBarParts {
    let mut scene = Scene::new([0.0; 4]);
    let bar_h = look.dp(60.0);
    let surface = rgba(theme.surface_container, 1.0);
    let text = rgba(theme.on_surface, 1.0);
    let subtext = rgba(theme.on_surface_variant, 1.0);
    let error = rgba(theme.error, 1.0);
    let bar_radius = look.pill(bar_h);
    let y = bottom_y - bar_h;

    if let Some(pending) = state.power_pending {
        let label_size = look.fs(15.0).max(11.0);
        let label = format!("{}?", pending.menu_label());
        let label_w = label_size * 0.56 * label.chars().count() as f32 + look.dp(14.0);
        let cancel_label = "Cancel";
        let go_label = pending.menu_label();
        let cancel_w = label_size * 0.56 * cancel_label.chars().count() as f32 + look.dp(28.0);
        let go_w = label_size * 0.56 * go_label.chars().count() as f32 + look.dp(32.0);
        let spacing = look.dp(10.0);
        let bar_w = label_w + cancel_w + go_w + spacing * 2.0 + look.dp(28.0);
        let bar = Rect { x, y, w: bar_w, h: bar_h };
        scene.round_rect(x, y, bar_w, bar_h, bar_radius, surface);
        let mut cx = x + look.dp(14.0);
        scene.text(
            cx + look.dp(4.0),
            text_vcenter(bar.cy(), label_size),
            label,
            label_size,
            520,
            text,
            FontFamily::Sans,
        );
        cx += label_w + spacing;
        let btn_h = look.dp(40.0);
        let cancel = Rect {
            x: cx,
            y: bar.cy() - btn_h * 0.5,
            w: cancel_w,
            h: btn_h,
        };
        scene.text_anchored(
            cancel.cx(),
            text_vcenter(cancel.cy(), label_size),
            cancel_label,
            label_size,
            520,
            subtext,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        cx += cancel_w + spacing;
        let confirm = Rect {
            x: cx,
            y: bar.cy() - btn_h * 0.5,
            w: go_w,
            h: btn_h,
        };
        scene.round_rect(
            confirm.x,
            confirm.y,
            confirm.w,
            confirm.h,
            look.pill(btn_h),
            error,
        );
        scene.text_anchored(
            confirm.cx(),
            text_vcenter(confirm.cy(), label_size),
            go_label,
            label_size,
            520,
            rgba(theme.on_error, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return PowerBarParts {
            scene,
            bar,
            buttons: Vec::new(),
            cancel: Some(cancel),
            confirm: Some(confirm),
        };
    }

    let button_d = look.dp(48.0);
    let gap = look.dp(2.0);
    let pad_x = look.dp(12.0);
    let count = LOCK_POWER_ACTIONS.len();
    let bar_w = pad_x * 2.0 + count as f32 * button_d + (count.saturating_sub(1)) as f32 * gap;
    let bar = Rect { x, y, w: bar_w, h: bar_h };
    scene.round_rect(x, y, bar_w, bar_h, bar_radius, surface);
    let mut buttons = Vec::with_capacity(count);
    for (i, action) in LOCK_POWER_ACTIONS.iter().enumerate() {
        let rect = Rect {
            x: x + pad_x + i as f32 * (button_d + gap),
            y: bar.cy() - button_d * 0.5,
            w: button_d,
            h: button_d,
        };
        let color = if *action == SessionAction::Shutdown {
            color_alpha(error, 0.85)
        } else {
            subtext
        };
        draw_glyph(
            &mut scene,
            rect.cx(),
            rect.cy(),
            action.icon(),
            look.dp(21.0),
            color,
        );
        buttons.push((*action, rect));
    }
    PowerBarParts {
        scene,
        bar,
        buttons,
        cancel: None,
        confirm: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_clock_block(
    scene: &mut Scene,
    clock: &ClockParts,
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    anchor_x: f32,
    top: f32,
    unit: f32,
    focus_k: f32,
    alpha: f32,
    centered: bool,
    translate: (f32, f32),
) {
    if alpha <= 0.005 {
        return;
    }
    let k = 1.0 - 0.48 * focus_k;
    let hour_color = rgba(mix_rgb8(theme.primary, theme.on_surface, 0.45), 1.0);
    let minute_color = rgba(theme.primary, 1.0);
    let mut stack = Scene::new([0.0; 4]);
    let anchor = if centered {
        TextAnchor::Center
    } else {
        TextAnchor::Start
    };
    let hour_size = unit.round();
    stack.text_anchored(
        0.0,
        0.0,
        clock.hour.clone(),
        hour_size,
        560,
        hour_color,
        FontFamily::Display,
        anchor,
    );
    stack.text_anchored(
        0.0,
        (unit * 0.82).round(),
        clock.minute.clone(),
        hour_size,
        560,
        minute_color,
        FontFamily::Display,
        anchor,
    );
    if !clock.meridiem.is_empty() {
        let ampm_size = (unit * 0.16).max(9.0);
        let ampm_x = if centered { unit * 0.66 } else { unit * 1.18 + look.dp(12.0) };
        stack.text(
            ampm_x,
            (unit * 1.26).round(),
            clock.meridiem.clone(),
            ampm_size,
            520,
            color_alpha(minute_color, 0.7),
            FontFamily::Sans,
        );
    }
    scene.append_scaled_transformed(
        &stack,
        (0.0, 0.0),
        k,
        (anchor_x + translate.0, top + translate.1),
        alpha,
    );
    let stack_h = unit * 1.64 * k;
    let meta_top = top + translate.1 + stack_h + look.dp(18.0);
    let date_size = look.fs(22.0).max(15.0);
    let greet_size = look.fs(15.0).max(11.0);
    let date_x = anchor_x + translate.0;
    scene.text_anchored(
        date_x,
        meta_top,
        clock.date.clone(),
        date_size,
        520,
        color_alpha(rgba(theme.on_surface, 1.0), alpha),
        FontFamily::Sans,
        anchor,
    );
    let mut greeting = clock.greeting.clone();
    let first = state.user.first_name();
    if !first.is_empty() {
        greeting.push_str(", ");
        greeting.push_str(first);
    }
    scene.text_anchored(
        date_x,
        meta_top + line_height(date_size) + look.dp(4.0),
        greeting,
        greet_size,
        420,
        color_alpha(rgba(theme.on_surface_variant, 1.0), alpha),
        FontFamily::Sans,
        anchor,
    );
}

/// Builds the complete lock-screen scene and hit targets for one output.
/// `now` is the wall clock in Unix milliseconds: it drives the clock/date
/// (via `/1000` plus `state.utc_offset_secs`), lockout countdown, shake,
/// power-confirmation recant and enter/exit animation frames.
pub fn build_lockscreen_ui(
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now: u64,
) -> LockscreenUi {
    let width = if width.is_finite() && width > 0.0 { width } else { 1920.0 };
    let height = if height.is_finite() && height > 0.0 { height } else { 1080.0 };
    let now_ms = now;
    let now_secs = (now / 1_000) as i64;
    let frame = state.frame_at(now_ms, look);
    let mut scene = Scene::new([0.0; 4]);
    if !state.locked && state.leave_started_ms.is_none() && frame.shade <= 0.0 {
        return LockscreenUi {
            scene,
            layout: LockscreenLayout::empty(),
            frame,
            hits: Vec::new(),
            wallpaper_blur: 0.0,
        };
    }
    let mut hits: Vec<LockscreenHit> = Vec::new();
    hits.push(LockscreenHit {
        rect: Rect { x: 0.0, y: 0.0, w: width, h: height },
        target: LockscreenTarget::Backdrop,
    });

    // Backdrop: wallpaper is painted/blurred by the wayland layer underneath;
    // this scene layers the Lucid scrim gradient and wallpaper accent tint.
    let shade = frame.shade.clamp(0.0, 1.0);
    let scrim = rgba(theme.scrim, 1.0);
    let focus_k = frame.focus_k;
    let top_shade = shade * (0.34 + focus_k * 0.14);
    let scrim_index = scene.rects.len();
    scene.rect(
        0.0,
        0.0,
        width,
        height,
        color_alpha(scrim, top_shade),
    );
    if let Some(rect) = scene.rects.get_mut(scrim_index) {
        rect.mask = crate::render::RectMask::VerticalAlpha([0.75, 0.95, 1.0]);
    }
    scene.rect(
        0.0,
        0.0,
        width,
        height,
        color_alpha(rgba(theme.primary, 1.0), shade * 0.07),
    );
    let mut layout = LockscreenLayout::empty();
    layout.primary = state.primary;
    layout.pad = (look.dp(36.0).max(12.0))
        .max((height * 0.062).min(look.dp(76.0).max(24.0)));
    let stages = frame.stage_alpha;
    let clock = clock_parts(now_secs, state.utc_offset_secs, state.clock_24h);

    if !state.primary {
        // Secondary outputs: centred clock and a quiet lock mark only.
        let unit = (height * 0.17).min(look.dp(200.0).max(40.0));
        let clock_y = height * 0.5 - unit * 1.64 * 0.5 - look.dp(40.0);
        let rv = frame.reveal(0.08);
        draw_clock_block(
            &mut scene,
            &clock,
            state,
            theme,
            look,
            width * 0.5,
            clock_y,
            unit,
            focus_k,
            stages * rv.max(0.001),
            true,
            (0.0, (1.0 - rv) * look.dp(24.0)),
        );
        layout.clock_rect = Rect {
            x: width * 0.5 - unit,
            y: clock_y,
            w: unit * 2.0,
            h: unit * 1.64 + look.dp(80.0),
        };
        let rv_lock = frame.reveal(0.08);
        let lock_y = clock_y + unit * 1.64 + look.dp(64.0);
        let lock_size = look.fs(14.0).max(10.0);
        let mark_y = lock_y;
        draw_glyph(
            &mut scene,
            width * 0.5 - look.dp(34.0),
            mark_y + lock_size * 0.5,
            "lock",
            look.dp(17.0),
            color_alpha(rgba(theme.on_surface_variant, 1.0), stages * rv_lock),
        );
        scene.text(
            width * 0.5 - look.dp(20.0),
            text_vcenter(mark_y + lock_size * 0.5, lock_size),
            "Locked",
            lock_size,
            420,
            color_alpha(rgba(theme.on_surface_variant, 1.0), stages * rv_lock),
            FontFamily::Sans,
        );
        return LockscreenUi {
            scene,
            layout,
            frame,
            hits,
            wallpaper_blur: frame.blur_radius,
        };
    }

    let pad = layout.pad;
    let left_x = pad + look.dp(14.0);
    let right_width = (width * 0.25).clamp(look.dp(340.0).max(240.0), look.dp(440.0).max(280.0));
    let two_column =
        width >= look.dp(1000.0).max(820.0) && height >= look.dp(560.0).max(440.0);
    layout.compact = !two_column;

    if two_column {
        // Weather top-left.
        if let Some(weather) = &state.weather {
            let rv = frame.reveal(0.0);
            let rect = draw_weather(
                &mut scene,
                weather,
                theme,
                look,
                left_x,
                pad,
                stages * rv.max(0.001),
                focus_k,
                (1.0 - rv) * -look.dp(24.0),
            );
            layout.weather_rect = Some(rect);
        }
        // Chips top-right.
        let rv = frame.reveal(0.06);
        let chips = draw_chips(
            &mut scene,
            &state.status_chips,
            theme,
            look,
            width - pad,
            pad,
            stages * rv.max(0.001),
            focus_k,
            (1.0 - rv) * -look.dp(24.0),
        );
        if chips.w > 0.0 {
            layout.chips_rect = Some(chips);
        }

        // Big clock, left, vertically centred.
        let unit = (height * 0.155).min(look.dp(178.0).max(48.0));
        let k = 1.0 - 0.48 * focus_k;
        let date_size = look.fs(22.0).max(15.0);
        let greet_size = look.fs(15.0).max(11.0);
        let stack_h = unit * 1.64 * k;
        let total_h = stack_h + look.dp(18.0) + line_height(date_size) + look.dp(4.0) + line_height(greet_size);
        let clock_top = (height * 0.5 - total_h * 0.5).max(pad + look.dp(72.0));
        let rv = frame.reveal(0.1);
        draw_clock_block(
            &mut scene,
            &clock,
            state,
            theme,
            look,
            left_x,
            clock_top,
            unit,
            focus_k,
            stages * rv.max(0.001),
            false,
            ((1.0 - rv) * -look.dp(30.0), (1.0 - rv) * look.dp(22.0)),
        );
        layout.clock_rect = Rect {
            x: left_x,
            y: clock_top,
            w: unit * 2.4,
            h: total_h,
        };

        // Right column: auth card, optional media, optional notifications.
        let col_x = width - pad - right_width;
        let chips_h = layout.chips_rect.map(|r| r.h).unwrap_or(0.0);
        let col_top = pad + chips_h + look.dp(26.0);
        let col_bottom = height - pad - look.dp(64.0);
        let col_h = (col_bottom - col_top).max(1.0);
        let card_spacing = look.dp(18.0);

        // Measure auth card without drawing by reusing layout math.
        let auth_probe = draw_auth_card(state, theme, look, col_x, 0.0, right_width, now_ms, 0.0);
        let auth_h = auth_probe.1.card.h;
        let media_h = if state.media.is_some() {
            look.dp(124.0)
        } else {
            0.0
        };
        let non_notif_h = auth_h
            + if state.media.is_some() {
                card_spacing + media_h
            } else {
                0.0
            };
        let max_notif = col_h - non_notif_h - card_spacing;
        let notif_h = if max_notif > look.dp(100.0) {
            notif_card_height(state, look, max_notif)
        } else {
            0.0
        };
        let column_h = non_notif_h
            + if notif_h > 0.0 {
                card_spacing + notif_h
            } else {
                0.0
            };
        let col_y = col_top + ((col_h - column_h) * 0.5).max(0.0);
        let shake_x = state.shake_offset(now_ms, look);

        // Auth card (rv 0.16, slide from right 44dp, scale 0.96→1).
        let rv_auth = frame.reveal(0.16);
        let alpha_auth = stages * rv_auth.max(0.001);
        let auth_top = col_y;
        let (auth_scene, auth) =
            draw_auth_card(state, theme, look, col_x, auth_top, right_width, now_ms, shake_x);
        let scale_auth = 0.96 + 0.04 * rv_auth;
        let origin_auth = (col_x + right_width, auth_top + auth.card.h * 0.5);
        let offset_auth = ((1.0 - rv_auth) * look.dp(44.0), 0.0);
        scene.append_scaled_transformed(
            &auth_scene,
            origin_auth,
            scale_auth,
            offset_auth,
            alpha_auth,
        );
        if alpha_auth > 0.05 {
            let hit_xform = |rect: Rect| transform_rect(rect, origin_auth, scale_auth, offset_auth);
            hits.push(LockscreenHit { rect: hit_xform(auth.card), target: LockscreenTarget::Card });
            hits.push(LockscreenHit { rect: hit_xform(auth.pill), target: LockscreenTarget::Field });
            hits.push(LockscreenHit { rect: hit_xform(auth.submit), target: LockscreenTarget::Submit });
            if let Some(eye) = auth.eye {
                hits.push(LockscreenHit { rect: hit_xform(eye), target: LockscreenTarget::ToggleReveal });
            }
        }
        layout.auth = Some(auth);

        let mut next_y = auth_top + auth.card.h;
        if let Some(media) = &state.media {
            next_y += card_spacing;
            let rv_media = frame.reveal(0.32);
            let alpha_media = stages * rv_media.max(0.001) * (1.0 - focus_k * 0.5);
            let (media_scene, media_card, buttons) =
                draw_media_card(media, theme, look, col_x, next_y, right_width);
            let scale = 0.96 + 0.04 * rv_media;
            let origin = (col_x + right_width, next_y + media_card.h * 0.5);
            let offset = ((1.0 - rv_media) * look.dp(44.0), 0.0);
            scene.append_scaled_transformed(&media_scene, origin, scale, offset, alpha_media);
            if alpha_media > 0.05 {
                let hit_xform = |rect: Rect| transform_rect(rect, origin, scale, offset);
                hits.push(LockscreenHit { rect: hit_xform(buttons[0]), target: LockscreenTarget::MediaPrevious });
                hits.push(LockscreenHit { rect: hit_xform(buttons[1]), target: LockscreenTarget::MediaToggle });
                hits.push(LockscreenHit { rect: hit_xform(buttons[2]), target: LockscreenTarget::MediaNext });
                layout.media_buttons = [
                    Some(hit_xform(buttons[0])),
                    Some(hit_xform(buttons[1])),
                    Some(hit_xform(buttons[2])),
                ];
            }
            layout.media_card = Some(media_card);
            next_y += media_card.h;
        }
        if notif_h > 0.0 {
            next_y += card_spacing;
            let rv_notif = frame.reveal(0.42);
            let alpha_notif = stages * rv_notif.max(0.001) * (1.0 - focus_k * 0.5);
            let (notif_scene, notif_card) =
                draw_notifs_card(state, theme, look, col_x, next_y, right_width, notif_h);
            let scale = 0.96 + 0.04 * rv_notif;
            let origin = (col_x + right_width, next_y + notif_card.h * 0.5);
            let offset = ((1.0 - rv_notif) * look.dp(44.0), 0.0);
            scene.append_scaled_transformed(&notif_scene, origin, scale, offset, alpha_notif);
            layout.notif_card = Some(notif_card);
        }

        // Power bar bottom-left.
        let rv_power = frame.reveal(0.5);
        let alpha_power = stages * rv_power.max(0.001) * (1.0 - focus_k * 0.6);
        let parts = draw_power_bar(state, theme, look, left_x, height - pad);
        let offset = (0.0, (1.0 - rv_power) * look.dp(30.0));
        scene.append_transformed(&parts.scene, offset, alpha_power);
        if alpha_power > 0.05 {
            for (action, rect) in &parts.buttons {
                hits.push(LockscreenHit {
                    rect: Rect { x: rect.x + offset.0, y: rect.y + offset.1, w: rect.w, h: rect.h },
                    target: LockscreenTarget::Power(*action),
                });
            }
            if let Some(cancel) = parts.cancel {
                hits.push(LockscreenHit {
                    rect: Rect { x: cancel.x, y: cancel.y + offset.1, w: cancel.w, h: cancel.h },
                    target: LockscreenTarget::PowerCancel,
                });
            }
            if let Some(confirm) = parts.confirm {
                hits.push(LockscreenHit {
                    rect: Rect { x: confirm.x, y: confirm.y + offset.1, w: confirm.w, h: confirm.h },
                    target: LockscreenTarget::PowerConfirm,
                });
            }
            layout.power_buttons = parts
                .buttons
                .iter()
                .map(|(a, r)| (*a, Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h }))
                .collect();
            layout.power_cancel = parts.cancel.map(|r| Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h });
            layout.power_confirm = parts.confirm.map(|r| Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h });
            layout.power_bar = Some(Rect {
                x: parts.bar.x,
                y: parts.bar.y + offset.1,
                w: parts.bar.w,
                h: parts.bar.h,
            });
        }
    } else {
        // Compact single-column layout for narrow or short outputs.
        let side = look.dp(18.0).max(8.0).min(pad.max(look.dp(18.0)));
        let card_w = (width - side * 2.0).clamp(look.dp(260.0).min(width - side * 2.0).max(120.0), look.dp(420.0).max(280.0).min(width - side * 2.0));
        let card_x = ((width - card_w) * 0.5).round();

        let clock_unit = (height * 0.12).clamp(look.dp(44.0), look.dp(118.0));
        let k = 1.0 - 0.40 * focus_k;
        let top = pad.max(side);
        let clock_h = clock_unit * 1.64 * k + look.dp(14.0)
            + line_height(look.fs(18.0).max(13.0)).min(clock_unit * 0.6)
            + line_height(look.fs(13.0).max(10.0));
        let rv_clock = frame.reveal(0.08);
        draw_clock_block(
            &mut scene,
            &clock,
            state,
            theme,
            look,
            width * 0.5,
            top,
            clock_unit,
            focus_k,
            stages * rv_clock.max(0.001),
            true,
            (0.0, (1.0 - rv_clock) * look.dp(18.0)),
        );
        layout.clock_rect = Rect {
            x: width * 0.5 - clock_unit,
            y: top,
            w: clock_unit * 2.0,
            h: clock_h,
        };

        // Compact media height is a little shorter.
        let media_h = if state.media.is_some() {
            look.dp(112.0)
        } else {
            0.0
        };
        let card_gap = look.dp(12.0);
        let power_reserve = look.dp(76.0);
        let available_top = top + clock_h + look.dp(10.0);
        let available_bottom = height - side - power_reserve.max(look.dp(64.0));
        // Probe auth height for fitting.
        let probe = draw_auth_card(state, theme, look, card_x, 0.0, card_w, now_ms, 0.0);
        let auth_h = probe.1.card.h;
        let desired_h = auth_h + if state.media.is_some() { card_gap + media_h } else { 0.0 };
        let col_h = (available_bottom - available_top).max(1.0);
        let auth_top = available_top + ((col_h - desired_h) * 0.5).max(0.0);
        let shake_x = state.shake_offset(now_ms, look);
        let rv_auth = frame.reveal(0.14);
        let alpha_auth = stages * rv_auth.max(0.001);
        let (auth_scene, auth) =
            draw_auth_card(state, theme, look, card_x, auth_top, card_w, now_ms, shake_x);
        let scale_auth = 0.96 + 0.04 * rv_auth;
        let origin_auth = (card_x + card_w, auth_top + auth.card.h * 0.5);
        let offset_auth = ((1.0 - rv_auth) * look.dp(24.0), 0.0);
        scene.append_scaled_transformed(
            &auth_scene,
            origin_auth,
            scale_auth,
            offset_auth,
            alpha_auth,
        );
        if alpha_auth > 0.05 {
            let hit_xform = |rect: Rect| transform_rect(rect, origin_auth, scale_auth, offset_auth);
            hits.push(LockscreenHit { rect: hit_xform(auth.card), target: LockscreenTarget::Card });
            hits.push(LockscreenHit { rect: hit_xform(auth.pill), target: LockscreenTarget::Field });
            hits.push(LockscreenHit { rect: hit_xform(auth.submit), target: LockscreenTarget::Submit });
            if let Some(eye) = auth.eye {
                hits.push(LockscreenHit { rect: hit_xform(eye), target: LockscreenTarget::ToggleReveal });
            }
        }
        layout.auth = Some(auth);

        if let Some(media) = &state.media {
            let media_top = auth_top + auth.card.h + card_gap;
            if media_top + media_h <= available_bottom + look.dp(12.0) {
                let rv_media = frame.reveal(0.26);
                let alpha_media = stages * rv_media.max(0.001) * (1.0 - focus_k * 0.5);
                let (media_scene, media_card, buttons) =
                    draw_media_card(media, theme, look, card_x, media_top, card_w);
                let scale = 0.96 + 0.04 * rv_media;
                let origin = (card_x + card_w, media_top + media_card.h * 0.5);
                let offset = ((1.0 - rv_media) * look.dp(24.0), 0.0);
                scene.append_scaled_transformed(&media_scene, origin, scale, offset, alpha_media);
                if alpha_media > 0.05 {
                    let hit_xform = |rect: Rect| transform_rect(rect, origin, scale, offset);
                    hits.push(LockscreenHit { rect: hit_xform(buttons[0]), target: LockscreenTarget::MediaPrevious });
                    hits.push(LockscreenHit { rect: hit_xform(buttons[1]), target: LockscreenTarget::MediaToggle });
                    hits.push(LockscreenHit { rect: hit_xform(buttons[2]), target: LockscreenTarget::MediaNext });
                    layout.media_buttons = [
                        Some(hit_xform(buttons[0])),
                        Some(hit_xform(buttons[1])),
                        Some(hit_xform(buttons[2])),
                    ];
                }
                layout.media_card = Some(media_card);
            }
        }

        // Compact chips top-right if they fit beside the clock (skipped when crowded).
        if width >= look.dp(560.0) {
            let specs = chip_specs(&state.status_chips, theme, look, 1.0);
            let total_w: f32 = specs.iter().map(|s| s.width).sum::<f32>()
                + look.dp(3.0) * specs.len().saturating_sub(1) as f32;
            if total_w < width * 0.4 {
                let rv = frame.reveal(0.06);
                if let Some(rect) = layout_chips(
                    &mut scene,
                    state,
                    theme,
                    look,
                    width - side,
                    top,
                    stages * rv.max(0.001),
                    (1.0 - rv) * -look.dp(16.0),
                ) {
                    layout.chips_rect = Some(rect);
                }
            }
        }

        // Power bar bottom-left (compact width).
        let rv_power = frame.reveal(0.4);
        let alpha_power = stages * rv_power.max(0.001) * (1.0 - focus_k * 0.6);
        let parts = draw_power_bar(state, theme, look, side, height - side);
        let offset = (0.0, (1.0 - rv_power) * look.dp(20.0));
        scene.append_transformed(&parts.scene, offset, alpha_power);
        if alpha_power > 0.05 {
            for (action, rect) in &parts.buttons {
                hits.push(LockscreenHit {
                    rect: Rect { x: rect.x, y: rect.y + offset.1, w: rect.w, h: rect.h },
                    target: LockscreenTarget::Power(*action),
                });
            }
            if let Some(cancel) = parts.cancel {
                hits.push(LockscreenHit {
                    rect: Rect { x: cancel.x, y: cancel.y + offset.1, w: cancel.w, h: cancel.h },
                    target: LockscreenTarget::PowerCancel,
                });
            }
            if let Some(confirm) = parts.confirm {
                hits.push(LockscreenHit {
                    rect: Rect { x: confirm.x, y: confirm.y + offset.1, w: confirm.w, h: confirm.h },
                    target: LockscreenTarget::PowerConfirm,
                });
            }
            layout.power_buttons = parts
                .buttons
                .iter()
                .map(|(a, r)| (*a, Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h }))
                .collect();
            layout.power_cancel = parts.cancel.map(|r| Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h });
            layout.power_confirm = parts.confirm.map(|r| Rect { x: r.x, y: r.y + offset.1, w: r.w, h: r.h });
            layout.power_bar = Some(Rect {
                x: parts.bar.x,
                y: parts.bar.y + offset.1,
                w: parts.bar.w,
                h: parts.bar.h,
            });
        }
    }

    LockscreenUi {
        scene,
        layout,
        frame,
        hits,
        wallpaper_blur: frame.blur_radius,
    }
}
