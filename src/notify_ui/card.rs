// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification card drawing.

use super::*;

#[allow(clippy::too_many_arguments)]
pub fn draw_card(
    scene: &mut Scene,
    hits: &mut Vec<(HitBox, NotifyHit)>,
    notification: &Notification,
    prefs: &NotificationPrefs,
    x: f32,
    y: f32,
    width: f32,
    options: CardOptions<'_>,
    theme: &ThemePalette,
    look: &LookConfig,
    icons: &HashMap<u32, Arc<IconAsset>>,
    now_ms: u64,
) -> CardPaint {
    let shade = options.shade;
    let pad_x = look.dp(14.0);
    let pad_y = look.dp(11.0);
    let inner_w = (width - pad_x * 2.0).max(40.0);
    let close_size = look.dp(22.0).max(20.0);
    let app_size = look.fs(10.0).max(8.5);
    let summary_size = look.fs(12.0).max(9.5);
    let body_size = look.fs(11.0).max(9.0);
    let action_size = look.fs(10.0).max(8.0);
    let show_icons = prefs.notif_show_icons && options.show_avatar;
    let avatar = look.dp(28.0).max(20.0);
    let text_indent = if show_icons {
        avatar + look.dp(10.0)
    } else {
        0.0
    };
    let text_col_w = (inner_w - text_indent).max(40.0);
    let group_trailing = options.group_count > 1;

    let summary_lines = wrap_text(&notification.summary, text_col_w, summary_size, 2);
    let body_lines = if prefs.toast_show_body && !notification.body.trim().is_empty() {
        wrap_text(
            &notification.body,
            text_col_w,
            body_size,
            if shade { 6 } else { prefs.body_lines() },
        )
    } else {
        Vec::new()
    };
    let body_h = if body_lines.is_empty() {
        0.0
    } else {
        body_lines.len() as f32 * line_height(body_size) + look.dp(2.0)
    };
    let thumbnail = options
        .thumbnail
        .filter(|_| !shade || prefs.notif_progress || true);
    let thumb_w = inner_w;
    let thumb_h = thumbnail.map_or(0.0, |asset| {
        let aspect = if asset.width > 0 {
            asset.height as f32 / asset.width as f32
        } else {
            0.5
        };
        (thumb_w * aspect).clamp(look.dp(56.0), look.dp(168.0))
    });
    let thumb_gap = if thumbnail.is_some() {
        look.dp(8.0)
    } else {
        0.0
    };
    let show_progress = prefs.notif_progress && notification.progress.is_some();
    let progress_gap = if show_progress { look.dp(6.0) } else { 0.0 };
    let progress_h = if show_progress {
        look.dp(4.0).max(2.0)
    } else {
        0.0
    };
    let actions: Vec<_> = if prefs.toast_show_actions {
        notification
            .actions
            .iter()
            .filter(|action| action.key != DEFAULT_ACTION_KEY)
            .filter(|action| {
                let key = action.key.to_ascii_lowercase();
                !(options.inline_reply && (key == "inline-reply" || key == "inline_reply"))
            })
            .take(3)
            .collect()
    } else {
        Vec::new()
    };
    let can_reply = options.inline_reply && inline_reply_action(notification).is_some();
    let has_action_row = !actions.is_empty() || can_reply;
    let action_h = if options.reply_open && can_reply {
        look.dp(32.0).max(28.0)
    } else {
        look.dp(26.0).max(22.0)
    };
    let action_gap = look.dp(6.0);
    let header_h = if show_icons {
        avatar.max(close_size.max(line_height(app_size)))
    } else if group_trailing {
        close_size.max(line_height(app_size))
    } else {
        close_size.max(line_height(app_size))
    };

    let text_stack_h = header_h
        + look.dp(3.0)
        + summary_lines.len() as f32 * line_height(summary_size)
        + body_h
        + thumb_gap
        + thumb_h
        + progress_gap
        + progress_h
        + if has_action_row {
            look.dp(6.0) + action_h
        } else {
            0.0
        };
    let min_avatar_h = if show_icons { avatar } else { 0.0 };
    let height = pad_y + text_stack_h.max(min_avatar_h) + pad_y;

    let radius = if shade {
        look.rad(22.0).max(12.0)
    } else {
        look.rad(24.0).max(14.0)
    };
    let hovered = card_hovered(&options, notification.id);
    let mut fill = card_surface(theme, look, shade);
    if hovered {
        fill = mix(fill, rgba(theme.on_surface, 1.0), 0.045);
    }
    if (shade && !options.reply_open) || !shade {
        scene.outlined_round_rect(x, y, width, height, radius, 1.0, fill, card_outline(theme));
    } else {
        scene.outlined_round_rect(x, y, width, height, radius, 1.0, fill, card_outline(theme));
    }

    let card_hit = if group_trailing {
        NotifyHit::ToggleGroup(
            options
                .group_key
                .map(str::to_owned)
                .unwrap_or_else(|| group_key(notification)),
        )
    } else if has_default_action(notification) {
        NotifyHit::Default(notification.id)
    } else if shade {
        NotifyHit::Noop
    } else {
        NotifyHit::OpenCenter
    };
    hits.push((
        HitBox {
            x,
            y,
            w: width,
            h: height,
        },
        card_hit,
    ));

    let urgent = notification.urgency == Urgency::Critical;
    let avatar_bg = if urgent {
        rgba(theme.error_container, 0.95)
    } else {
        color_alpha(rgba(theme.surface_container_highest, 1.0), 0.95)
    };
    let avatar_fg = if urgent {
        rgba(theme.on_error_container, 1.0)
    } else {
        accent(theme)
    };
    let avatar_x = x + pad_x;
    let avatar_y = y + pad_y + (avatar - avatar).max(0.0);
    let app = notification.app_name.trim();
    if show_icons {
        if let Some(asset) = icons.get(&notification.id) {
            scene.image_rounded(
                avatar_x,
                avatar_y,
                avatar,
                avatar,
                avatar * 0.5,
                Arc::clone(asset),
                1.0,
            );
        } else {
            scene.circle(
                avatar_x + avatar * 0.5,
                avatar_y + avatar * 0.5,
                avatar * 0.5,
                avatar_bg,
            );
            let initial: String = app
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().collect())
                .unwrap_or_else(|| "?".to_owned());
            let avatar_fs = (avatar * 0.45).max(8.0);
            scene.text_anchored(
                avatar_x + avatar * 0.5,
                avatar_y + (avatar - avatar_fs * 1.22) * 0.5,
                initial,
                avatar_fs,
                640,
                avatar_fg,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }

    let text_x = x + pad_x + text_indent;
    let app_label = if app.is_empty() { "Unknown" } else { app };
    let mut header_label = String::new();
    if options.show_app_name {
        let age = if prefs.notif_timestamps {
            relative_age_label(notification.timestamp_ms, now_ms)
        } else {
            String::new()
        };
        header_label = if age.is_empty() {
            app_label.to_owned()
        } else {
            format!("{app_label} · {age}")
        };
    } else if prefs.notif_timestamps {
        header_label = relative_age_label(notification.timestamp_ms, now_ms);
    }
    let close_x = x + width - pad_x - close_size;
    let trailing_w = if group_trailing {
        let count_w = look.dp(18.0).max(
            options.group_count.to_string().chars().count() as f32 * look.fs(10.0) * 0.6
                + look.dp(12.0),
        );
        count_w + look.dp(2.0) + close_size
    } else if options.show_close {
        close_size
    } else {
        0.0
    };
    let right_limit = close_x
        - if trailing_w > 0.0 {
            trailing_w - close_size + look.dp(6.0)
        } else {
            0.0
        };
    let app_w = (right_limit - text_x).max(20.0);
    if !header_label.is_empty() {
        scene.text(
            text_x,
            y + pad_y + (header_h.min(avatar) - app_size * 1.2) * 0.5,
            single_line(&header_label, app_w, app_size),
            app_size,
            430,
            if urgent {
                rgba(theme.error, 1.0)
            } else {
                text_dim(theme)
            },
            FontFamily::Sans,
        );
    }

    if group_trailing {
        let count_text = options.group_count.to_string();
        let count_w = look
            .dp(18.0)
            .max(count_text.chars().count() as f32 * look.fs(10.0) * 0.6 + look.dp(12.0));
        let toggle_x = close_x;
        let toggle_y = y + pad_y;
        let toggle_hit = NotifyHit::ToggleGroup(
            options
                .group_key
                .map(str::to_owned)
                .unwrap_or_else(|| group_key(notification)),
        );
        let hover = hit_hovered(&options, &toggle_hit) || hovered;
        let pressed = hit_pressed(&options, &toggle_hit);
        let count_x = toggle_x - look.dp(2.0) - count_w;
        let count_bg = rgba(theme.surface_container_highest, 0.95);
        scene.round_rect(
            count_x,
            toggle_y + (close_size - look.dp(18.0)) * 0.5,
            count_w,
            look.dp(18.0),
            look.dp(9.0),
            count_bg,
        );
        scene.text_anchored(
            count_x + count_w * 0.5,
            toggle_y + (close_size - look.fs(10.0) * 1.22) * 0.5,
            count_text,
            look.fs(10.0),
            650,
            text_secondary(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        if hover || pressed {
            scene.circle(
                toggle_x + close_size * 0.5,
                toggle_y + close_size * 0.5,
                close_size * 0.5,
                state_layer(text_primary(theme), if pressed { 0.12 } else { 0.07 }),
            );
        }
        scene.text_anchored(
            toggle_x + close_size * 0.5,
            toggle_y + (close_size - look.dp(15.0)) * 0.5,
            "expand_more",
            look.dp(15.0).max(12.0),
            400,
            if hover {
                text_primary(theme)
            } else {
                text_secondary(theme)
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((
            HitBox {
                x: count_x,
                y: toggle_y,
                w: toggle_x + close_size - count_x,
                h: close_size,
            },
            toggle_hit,
        ));
    } else if options.show_close {
        let close_y = y + pad_y;
        let close_hit = NotifyHit::Close(notification.id);
        let close_hover = hit_hovered(&options, &close_hit);
        let close_pressed = hit_pressed(&options, &close_hit);
        if hovered || close_hover || close_pressed {
            scene.circle(
                close_x + close_size * 0.5,
                close_y + close_size * 0.5,
                close_size * 0.5,
                state_layer(text_primary(theme), if close_pressed { 0.12 } else { 0.06 }),
            );
        }
        scene.text_anchored(
            close_x + close_size * 0.5,
            close_y + (close_size - look.dp(15.0)) * 0.5,
            "close",
            look.dp(15.0).max(12.0),
            400,
            if close_hover || hovered {
                text_primary(theme)
            } else {
                state_layer(text_secondary(theme), 0.55)
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        hits.push((
            HitBox {
                x: close_x,
                y: close_y,
                w: close_size,
                h: close_size,
            },
            close_hit,
        ));
    }

    let mut cursor_y = y + pad_y + header_h + look.dp(3.0);
    let content_x = x + pad_x;
    for line in &summary_lines {
        scene.text(
            content_x + text_indent,
            cursor_y,
            line.clone(),
            summary_size,
            600,
            if urgent {
                rgba(theme.error, 1.0)
            } else {
                text_primary(theme)
            },
            FontFamily::Sans,
        );
        cursor_y += line_height(summary_size);
    }
    if !body_lines.is_empty() {
        cursor_y += look.dp(2.0);
        for line in &body_lines {
            scene.text(
                content_x + text_indent,
                cursor_y,
                line.clone(),
                body_size,
                430,
                text_secondary(theme),
                FontFamily::Sans,
            );
            cursor_y += line_height(body_size);
        }
    }
    if let Some(asset) = thumbnail {
        cursor_y += thumb_gap;
        let image_x = content_x;
        let image_y = cursor_y;
        scene.image_rounded(
            image_x,
            image_y,
            thumb_w,
            thumb_h,
            look.dp(12.0).min(thumb_h * 0.25),
            Arc::clone(asset),
            1.0,
        );
        cursor_y += thumb_h;
    }
    if show_progress {
        if let Some(percent) = notification.progress {
            cursor_y += progress_gap;
            let bar_x = content_x + text_indent;
            let bar_w = (x + width - pad_x - bar_x).max(1.0);
            let frac = f32::from(percent.min(100)) / 100.0;
            let dot = look.dp(4.0).max(2.0);
            let gap = look.dp(4.0);
            let active_w = (frac * (bar_w - dot - gap).max(0.0)).max(0.0);
            let tint = if urgent {
                rgba(theme.error, 1.0)
            } else {
                accent(theme)
            };
            scene.round_rect(
                bar_x,
                cursor_y,
                active_w,
                progress_h,
                progress_h * 0.5,
                tint,
            );
            let track_x = bar_x + active_w + gap;
            let track_w = (bar_w - active_w - dot - gap * 2.0).max(0.0);
            if track_w > 0.0 {
                scene.round_rect(
                    track_x,
                    cursor_y,
                    track_w,
                    progress_h,
                    progress_h * 0.5,
                    color_alpha(rgba(theme.surface_container_highest, 1.0), 0.95),
                );
            }
            let dot_x = bar_x + bar_w - dot * 0.5;
            let dot_y = cursor_y + progress_h * 0.5;
            scene.circle(dot_x, dot_y, dot * 0.5, tint);
        }
    }

    if has_action_row {
        let ay = y + height - pad_y - action_h;
        if options.reply_open && can_reply {
            let row_x = content_x + text_indent;
            let row_w = (x + width - pad_x - row_x).max(60.0);
            let send_size = look.dp(32.0).max(28.0);
            let box_w = (row_w - send_size - action_gap).max(30.0);
            let send_hit = NotifyHit::ReplySend(notification.id);
            let has_text = !options.reply_text.is_empty();
            scene.outlined_round_rect(
                row_x,
                ay,
                box_w,
                action_h,
                action_h * 0.5,
                1.0,
                rgba(theme.surface_container_highest, 0.95),
                if has_text {
                    accent(theme)
                } else {
                    rgba(theme.outline_variant, 0.55)
                },
            );
            if options.reply_text.is_empty() {
                scene.text(
                    row_x + look.dp(12.0),
                    ay + (action_h - body_size * 1.22) * 0.5,
                    "Message…",
                    body_size,
                    430,
                    text_dim(theme),
                    FontFamily::Sans,
                );
            } else {
                let label = single_line(
                    options.reply_text,
                    (box_w - look.dp(24.0)).max(10.0),
                    body_size,
                );
                scene.text(
                    row_x + look.dp(12.0),
                    ay + (action_h - body_size * 1.22) * 0.5,
                    label,
                    body_size,
                    430,
                    text_primary(theme),
                    FontFamily::Sans,
                );
            }
            hits.push((
                HitBox {
                    x: row_x,
                    y: ay,
                    w: box_w,
                    h: action_h,
                },
                NotifyHit::Noop,
            ));
            let send_x = row_x + box_w + action_gap;
            let pressed = hit_pressed(&options, &send_hit);
            scene.round_rect(
                send_x,
                ay,
                send_size,
                action_h,
                if pressed {
                    look.rad(10.0)
                } else {
                    action_h * 0.5
                },
                if has_text {
                    accent(theme)
                } else {
                    rgba(theme.surface_container_highest, 0.95)
                },
            );
            scene.text_anchored(
                send_x + send_size * 0.5,
                ay + (action_h - look.dp(17.0)) * 0.5,
                "send",
                look.dp(17.0).max(13.0),
                400,
                if has_text {
                    on_accent(theme)
                } else {
                    text_secondary(theme)
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
            hits.push((
                HitBox {
                    x: send_x,
                    y: ay,
                    w: send_size,
                    h: action_h,
                },
                send_hit,
            ));
            if hit_pressed(&options, &NotifyHit::ReplyCancel) {
                // ReplyCancel is keyboard/programmatic; no visible button here.
            }
        } else {
            let mut ax = content_x + text_indent;
            let chips_h = look.dp(26.0).max(22.0);
            let chip_y = ay + (action_h - chips_h).max(0.0) * 0.5;
            let mut pushed = 0usize;
            if can_reply {
                let reply_hit = NotifyHit::ReplyOpen(notification.id);
                let label = "Reply";
                let icon = look.dp(14.0);
                let text_w = label.chars().count() as f32 * action_size * 0.58;
                let pill_w = (look.dp(10.0) + icon + look.dp(4.0) + text_w + look.dp(10.0))
                    .min(inner_w - text_indent)
                    .max(look.dp(40.0));
                let hovered = hit_hovered(&options, &reply_hit);
                let pressed = hit_pressed(&options, &reply_hit);
                let fill = if pressed {
                    mix(chip_surface(theme), chip_ink(theme), 0.12)
                } else if hovered {
                    mix(chip_surface(theme), chip_ink(theme), 0.07)
                } else {
                    chip_surface(theme)
                };
                scene.round_rect(
                    ax,
                    chip_y,
                    pill_w,
                    chips_h,
                    if pressed {
                        look.rad(8.0)
                    } else {
                        chips_h * 0.5
                    },
                    fill,
                );
                scene.text_anchored(
                    ax + look.dp(10.0) + icon * 0.5,
                    chip_y + (chips_h - look.dp(14.0)) * 0.5,
                    "reply",
                    icon,
                    400,
                    chip_ink(theme),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.text(
                    ax + look.dp(10.0) + icon + look.dp(4.0),
                    chip_y + (chips_h - action_size * 1.22) * 0.5,
                    label,
                    action_size,
                    640,
                    chip_ink(theme),
                    FontFamily::Sans,
                );
                hits.push((
                    HitBox {
                        x: ax,
                        y: chip_y,
                        w: pill_w,
                        h: chips_h,
                    },
                    reply_hit,
                ));
                ax += pill_w + action_gap;
                pushed += 1;
            }
            for action in actions {
                if pushed >= 4 {
                    break;
                }
                let label = single_line(&action.label, inner_w * 0.45, action_size);
                let text_w = (label.chars().count() as f32 * action_size * 0.58).max(12.0);
                let pill_w = (text_w + look.dp(20.0))
                    .min(inner_w * 0.62)
                    .max(look.dp(40.0));
                if ax + pill_w > x + width - pad_x + 0.5 {
                    break;
                }
                let action_hit = NotifyHit::Invoke(notification.id, action.key.clone());
                let hovered = hit_hovered(&options, &action_hit);
                let pressed = hit_pressed(&options, &action_hit);
                let fill = if pressed {
                    mix(chip_surface(theme), chip_ink(theme), 0.12)
                } else if hovered {
                    mix(chip_surface(theme), chip_ink(theme), 0.07)
                } else {
                    chip_surface(theme)
                };
                scene.round_rect(
                    ax,
                    chip_y,
                    pill_w,
                    chips_h,
                    if pressed {
                        look.rad(8.0)
                    } else {
                        chips_h * 0.5
                    },
                    fill,
                );
                scene.text_anchored(
                    ax + pill_w * 0.5,
                    chip_y + (chips_h - action_size * 1.22) * 0.5,
                    label,
                    action_size,
                    640,
                    chip_ink(theme),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                hits.push((
                    HitBox {
                        x: ax,
                        y: chip_y,
                        w: pill_w,
                        h: chips_h,
                    },
                    action_hit,
                ));
                ax += pill_w + action_gap;
                pushed += 1;
            }
        }
    }
    CardPaint { height }
}
