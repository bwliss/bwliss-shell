// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification card drawing.

use super::*;

/// Largest `(w, h)` with the asset's aspect ratio that fits inside
/// `(max_w, max_h)` — the app avatar is contain-fitted, never stretched.
pub(super) fn fit_within(asset_w: u32, asset_h: u32, max_w: f32, max_h: f32) -> (f32, f32) {
    if asset_w == 0 || asset_h == 0 || max_w <= 0.0 || max_h <= 0.0 {
        return (max_w.max(0.0), max_h.max(0.0));
    }
    let aspect = asset_w as f32 / asset_h as f32;
    if max_w / max_h > aspect {
        (max_h * aspect, max_h)
    } else {
        (max_w, max_w / aspect)
    }
}

/// Shared card corner radius matching Lucid (`radiusLg` popups, `shapeLg` shade)
/// while clamping against capsule bloat on short cards at high `cornerScale`.
pub(super) fn card_corner_radius(look: &LookConfig, shade: bool, height: f32) -> f32 {
    if shade {
        look.rad(16.0)
            .clamp(look.dp(8.0), (height * 0.34).max(look.dp(12.0)))
    } else {
        look.rad(20.0)
            .clamp(look.dp(10.0), (height * 0.36).max(look.dp(14.0)))
    }
}

struct PlacedChip {
    label: String,
    hit: NotifyHit,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    is_reply: bool,
}

/// Measured wrapping flow layout for action chips so buttons wrap cleanly
/// onto a second row instead of silently disappearing on narrow cards.
#[allow(clippy::too_many_arguments)]
fn layout_action_chips(
    notification_id: u32,
    can_reply: bool,
    actions: &[&bwliss_shell::notify::NotificationAction],
    start_x: f32,
    start_y: f32,
    max_w: f32,
    action_size: f32,
    look: &LookConfig,
) -> (Vec<PlacedChip>, f32) {
    let chip_h = look.dp(26.0).max(22.0);
    let gap_x = look.dp(6.0);
    let gap_y = look.dp(6.0);
    let icon_size = look.dp(14.0).max(12.0);
    let reply_pad_l = look.dp(10.0);
    let reply_pad_r = look.dp(12.0);
    let icon_gap = look.dp(4.0);
    let chip_pad_x = look.dp(11.0);
    let max_rows = 2usize;

    let mut chips: Vec<PlacedChip> = Vec::new();
    let mut x = start_x;
    let mut y = start_y;
    let mut row = 0usize;
    let mut pushed = 0usize;

    let mut place = |raw_label: &str, hit: NotifyHit, is_reply: bool| {
        if pushed >= 4 {
            return;
        }
        let chrome_w = if is_reply {
            reply_pad_l + icon_size + icon_gap + reply_pad_r
        } else {
            chip_pad_x * 2.0
        };
        let label_budget = (max_w - chrome_w).max(20.0);
        let label = single_line(raw_label, label_budget, action_size, 640);
        let text_w = measure_text(&label, action_size, 640);
        let pill_w = (chrome_w + text_w).min(max_w).max(look.dp(40.0));
        if x > start_x && x + pill_w > start_x + max_w + 0.5 {
            if row + 1 >= max_rows {
                return;
            }
            row += 1;
            x = start_x;
            y += chip_h + gap_y;
        }
        chips.push(PlacedChip {
            label,
            hit,
            x,
            y,
            w: pill_w,
            h: chip_h,
            is_reply,
        });
        x += pill_w + gap_x;
        pushed += 1;
    };

    if can_reply {
        place("Reply", NotifyHit::ReplyOpen(notification_id), true);
    }
    for action in actions {
        place(
            &action.label,
            NotifyHit::Invoke(notification_id, action.key.clone()),
            false,
        );
    }

    let total_h = if chips.is_empty() {
        0.0
    } else {
        (row + 1) as f32 * chip_h + row as f32 * gap_y
    };
    (chips, total_h)
}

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
    let pad_x = if shade { look.dp(13.0) } else { look.dp(14.0) };
    let pad_y = if shade { look.dp(11.0) } else { look.dp(12.0) };
    let inner_w = (width - pad_x * 2.0).max(40.0);
    let close_size = look.dp(22.0).max(20.0);
    let app_size = look.fs(10.0).max(9.0);
    let summary_size = look.fs(12.5).max(10.5);
    let body_size = reply_body_size(look);
    let action_size = look.fs(10.5).max(9.0);
    let show_icons = prefs.notif_show_icons && options.show_avatar;
    let avatar = look.dp(28.0).max(22.0);
    let avatar_gap = look.dp(11.0);
    let text_indent = if show_icons { avatar + avatar_gap } else { 0.0 };
    let text_x = x + pad_x + text_indent;
    let text_col_w = (inner_w - text_indent).max(40.0);
    let group_trailing = options.group_count > 1;
    let urgent = notification.urgency == Urgency::Critical;

    let app = notification.app_name.trim();
    let app_label = if app.is_empty() { "Unknown" } else { app };
    let header_label = if options.show_app_name {
        let age = if prefs.notif_timestamps {
            relative_age_label(notification.timestamp_ms, now_ms)
        } else {
            String::new()
        };
        if age.is_empty() {
            app_label.to_owned()
        } else {
            format!("{app_label} · {age}")
        }
    } else if prefs.notif_timestamps {
        relative_age_label(notification.timestamp_ms, now_ms)
    } else {
        String::new()
    };

    let has_header = !header_label.is_empty();
    let has_trailing_ctrl = group_trailing || options.show_close;
    let count_text = options.group_count.to_string();
    let count_size = look.fs(10.0).max(9.0);
    let count_h = look.dp(18.0).max(16.0);
    let count_w = if group_trailing {
        look.dp(18.0)
            .max(measure_text(&count_text, count_size, 640) + look.dp(12.0))
    } else {
        0.0
    };
    let trailing_reserve = if group_trailing {
        count_w + look.dp(4.0) + close_size + look.dp(6.0)
    } else if options.show_close {
        close_size + look.dp(6.0)
    } else {
        0.0
    };

    // Inside expanded groups with timestamps off, let the summary sit beside
    // the close button instead of leaving an empty header strip above it.
    let summary_first_w = if !has_header && has_trailing_ctrl {
        (text_col_w - trailing_reserve).max(40.0)
    } else {
        text_col_w
    };
    let summary_lines = wrap_text(&notification.summary, summary_first_w, summary_size, 650, 2);
    let body_lines = if prefs.toast_show_body && !notification.body.trim().is_empty() {
        wrap_text(
            &notification.body,
            text_col_w,
            body_size,
            430,
            if shade { 6 } else { prefs.body_lines() },
        )
    } else {
        Vec::new()
    };

    let header_row_h = if has_header {
        line_height(app_size).max(look.dp(16.0))
    } else {
        0.0
    };
    let header_to_summary = if has_header { look.dp(3.0) } else { 0.0 };
    let summary_h = summary_lines.len() as f32 * line_height(summary_size);
    let body_gap = if body_lines.is_empty() {
        0.0
    } else {
        look.dp(2.5)
    };
    let body_h = body_lines.len() as f32 * line_height(body_size);

    // Rich `image-data` / `image-path` payloads have no card slot: only the
    // small circular app avatar is rendered so profile pics never inflate height.
    let show_progress = prefs.notif_progress && notification.progress.is_some();
    let progress_gap = if show_progress { look.dp(7.0) } else { 0.0 };
    let progress_h = if show_progress {
        look.dp(4.0).max(3.0)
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
    let (placed_chips, chips_h) = if !(options.reply_open && can_reply) {
        layout_action_chips(
            notification.id,
            can_reply,
            &actions,
            text_x,
            0.0,
            text_col_w,
            action_size,
            look,
        )
    } else {
        (Vec::new(), 0.0)
    };
    let reply_row_h = look.dp(32.0).max(28.0);
    let has_action_row = (options.reply_open && can_reply) || !placed_chips.is_empty();
    let action_block_h = if options.reply_open && can_reply {
        reply_row_h
    } else {
        chips_h
    };
    let action_gap = if has_action_row { look.dp(8.0) } else { 0.0 };

    let text_stack_h = header_row_h
        + header_to_summary
        + summary_h
        + body_gap
        + body_h
        + progress_gap
        + progress_h
        + action_gap
        + action_block_h;
    let min_left_h = if show_icons { avatar } else { 0.0 };
    let min_ctrl_h = if has_trailing_ctrl && !has_header {
        close_size
    } else {
        0.0
    };
    let content_h = text_stack_h.max(min_left_h).max(min_ctrl_h);
    let height = pad_y + content_h + pad_y;

    let radius = card_corner_radius(look, shade, height);
    let hover_t = card_hover_t(&options, notification.id);
    let mut fill = card_surface(theme, look, shade);
    // A collapsed group has decorative sheets behind its front card.
    // Keep their edges from showing through the text and icon surface.
    if group_trailing {
        fill[3] = 1.0;
    }
    if urgent {
        fill = mix(
            fill,
            rgba(theme.error_container, 1.0),
            if theme.is_light() { 0.22 } else { 0.14 },
        );
    }
    if hover_t > 0.002 {
        fill = mix(fill, rgba(theme.on_surface, 1.0), 0.05 * hover_t);
    }
    let base_border = if urgent {
        rgba(theme.error, if theme.is_light() { 0.45 } else { 0.55 })
    } else {
        card_outline(theme)
    };
    let border_color = if hover_t > 0.002 {
        mix(
            base_border,
            if urgent {
                rgba(theme.error, 0.72)
            } else {
                rgba(theme.outline, 0.55)
            },
            hover_t * 0.6,
        )
    } else {
        base_border
    };
    scene.outlined_round_rect(x, y, width, height, radius, 1.0, fill, border_color);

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

    let header_cy = if has_header {
        y + pad_y + header_row_h * 0.5
    } else {
        y + pad_y + line_height(summary_size) * 0.5
    };

    if show_icons {
        let avatar_x = x + pad_x;
        let avatar_y = if !has_action_row && !show_progress && content_h <= avatar + look.dp(10.0) {
            y + (height - avatar) * 0.5
        } else {
            y + pad_y + look.dp(1.0)
        };
        let avatar_bg = if urgent {
            rgba(theme.error_container, 0.95)
        } else {
            rgba(theme.surface_container_highest, 0.95)
        };
        let avatar_fg = if urgent {
            rgba(theme.on_error_container, 1.0)
        } else {
            accent(theme)
        };
        if let Some(asset) = icons.get(&notification.id) {
            let (aw, ah) = fit_within(asset.width, asset.height, avatar, avatar);
            scene.image_rounded(
                avatar_x + (avatar - aw) * 0.5,
                avatar_y + (avatar - ah) * 0.5,
                aw,
                ah,
                aw.min(ah) * 0.5,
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
            if urgent {
                let icon_sz = (avatar * 0.56).max(12.0);
                scene.text_anchored(
                    avatar_x + avatar * 0.5,
                    icon_vcenter(avatar_y + avatar * 0.5, icon_sz),
                    "notifications_active",
                    icon_sz,
                    400,
                    avatar_fg,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            } else {
                let initial: String = app
                    .chars()
                    .next()
                    .map(|ch| ch.to_uppercase().collect())
                    .unwrap_or_else(|| "?".to_owned());
                let avatar_fs = (avatar * 0.44).max(9.0);
                scene.text_anchored(
                    avatar_x + avatar * 0.5,
                    text_vcenter(avatar_y + avatar * 0.5, avatar_fs),
                    initial,
                    avatar_fs,
                    650,
                    avatar_fg,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }

    let close_x = x + width - pad_x - close_size + look.dp(2.0);
    let close_y = (header_cy - close_size * 0.5).max(y + look.dp(5.0));

    if has_header {
        let app_w = (text_col_w - trailing_reserve).max(20.0);
        scene.text(
            text_x,
            text_vcenter(header_cy, app_size),
            single_line(&header_label, app_w, app_size, 450),
            app_size,
            450,
            if urgent {
                rgba(theme.error, 1.0)
            } else {
                text_dim(theme)
            },
            FontFamily::Sans,
        );
    }

    if group_trailing {
        let toggle_hit = NotifyHit::ToggleGroup(
            options
                .group_key
                .map(str::to_owned)
                .unwrap_or_else(|| group_key(notification)),
        );
        let motion = options.control(&toggle_hit);
        let hover = motion.hover.max(hover_t);
        let count_x = close_x - look.dp(4.0) - count_w;
        let count_y = close_y + (close_size - count_h) * 0.5;
        let count_bg = mix(
            rgba(theme.surface_container_highest, 1.0),
            text_primary(theme),
            0.08 * hover,
        );
        scene.round_rect(count_x, count_y, count_w, count_h, count_h * 0.5, count_bg);
        scene.text_anchored(
            count_x + count_w * 0.5,
            text_vcenter(count_y + count_h * 0.5, count_size),
            count_text,
            count_size,
            640,
            text_secondary(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let chev_color = mix(text_secondary(theme), text_primary(theme), hover);
        let chev_rect = glint::render::Rect::new(close_x, close_y, close_size, close_size);
        let (chev_box, chev_rad) = crate::media_dialog::draw_icon_button_animated(
            scene,
            chev_rect,
            "expand_more",
            look.dp(15.0).max(12.0),
            chev_color,
            look,
            hover,
            motion.press,
            motion.radius_t,
            motion.icon_scale,
            motion.jelly_stretch,
            0.0,
            None,
        );
        paint_ripple(
            scene,
            options.ripple,
            &toggle_hit,
            HitBox {
                x: chev_box.x,
                y: chev_box.y,
                w: chev_box.w,
                h: chev_box.h,
            },
            [chev_rad; 4],
            chev_color,
        );
        hits.push((
            HitBox {
                x: count_x,
                y: close_y,
                w: close_x + close_size - count_x,
                h: close_size,
            },
            toggle_hit,
        ));
    } else if options.show_close {
        let close_hit = NotifyHit::Close(notification.id);
        let motion = options.control(&close_hit);
        let resting_ink = mix(
            state_layer(text_secondary(theme), 0.62),
            text_primary(theme),
            hover_t.max(motion.hover),
        );
        let close_rect = glint::render::Rect::new(close_x, close_y, close_size, close_size);
        let (btn_box, btn_rad) = crate::media_dialog::draw_icon_button_animated(
            scene,
            close_rect,
            "close",
            look.dp(15.0).max(12.0),
            resting_ink,
            look,
            motion.hover,
            motion.press,
            motion.radius_t,
            motion.icon_scale,
            motion.jelly_stretch,
            0.0,
            None,
        );
        paint_ripple(
            scene,
            options.ripple,
            &close_hit,
            HitBox {
                x: btn_box.x,
                y: btn_box.y,
                w: btn_box.w,
                h: btn_box.h,
            },
            [btn_rad; 4],
            resting_ink,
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

    let mut cursor_y = y + pad_y + header_row_h + header_to_summary;
    for line in &summary_lines {
        scene.text(
            text_x,
            cursor_y,
            line.clone(),
            summary_size,
            650,
            text_primary(theme),
            FontFamily::Sans,
        );
        cursor_y += line_height(summary_size);
    }
    if !body_lines.is_empty() {
        cursor_y += body_gap;
        for line in &body_lines {
            scene.text(
                text_x,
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
    if show_progress {
        if let Some(percent) = notification.progress {
            cursor_y += progress_gap;
            let bar_w = (x + width - pad_x - text_x).max(1.0);
            let frac = f32::from(percent.min(100)) / 100.0;
            let dot = look.dp(4.0).max(3.0);
            let seg_gap = look.dp(4.0);
            let usable = (bar_w - dot - seg_gap).max(0.0);
            let tint = if urgent {
                rgba(theme.error, 1.0)
            } else {
                accent(theme)
            };
            let track_color = mix(
                rgba(theme.surface_container_highest, 1.0),
                text_primary(theme),
                if theme.is_light() { 0.08 } else { 0.14 },
            );
            let bar_li = if frac <= 0.001 {
                glint::feedback::LinearProgressStyle {
                    height: progress_h,
                    radius: progress_h * 0.5,
                    track: track_color,
                    active: track_color,
                    min_active: 0.0,
                }
            } else {
                glint::feedback::LinearProgressStyle {
                    height: progress_h,
                    radius: progress_h * 0.5,
                    track: track_color,
                    active: tint,
                    min_active: progress_h,
                }
            };
            if frac <= 0.001 {
                if usable > 1.0 {
                    glint::feedback::paint_linear_progress(
                        scene,
                        glint::render::Rect::new(text_x, cursor_y, usable, progress_h),
                        1.0,
                        &bar_li,
                    );
                }
            } else {
                let active_w = (frac * usable).max(progress_h).min(usable);
                glint::feedback::paint_linear_progress(
                    scene,
                    glint::render::Rect::new(text_x, cursor_y, active_w, progress_h),
                    1.0,
                    &bar_li,
                );
                let track_x = text_x + active_w + seg_gap;
                let track_w = (usable - active_w - seg_gap).max(0.0);
                if track_w > 1.0 {
                    let track_style = glint::feedback::LinearProgressStyle {
                        height: progress_h,
                        radius: progress_h * 0.5,
                        track: track_color,
                        active: track_color,
                        min_active: 0.0,
                    };
                    glint::feedback::paint_linear_progress(
                        scene,
                        glint::render::Rect::new(track_x, cursor_y, track_w, progress_h),
                        1.0,
                        &track_style,
                    );
                }
            }
            scene.circle(
                text_x + bar_w - dot * 0.5,
                cursor_y + progress_h * 0.5,
                dot * 0.5,
                tint,
            );
        }
    }

    if has_action_row {
        let ay = y + height - pad_y - action_block_h;
        if options.reply_open && can_reply {
            let gap = look.dp(6.0);
            let send_size = reply_row_h;
            let box_w = (text_col_w - send_size - gap).max(30.0);
            let pad_in = reply_input_pad_x(look);
            let send_hit = NotifyHit::ReplySend(notification.id);
            let has_text = !options.reply_text.is_empty();
            scene.soft_shadow_round_rect(
                text_x,
                ay,
                box_w,
                reply_row_h,
                reply_row_h * 0.5,
                look.dp(4.0).max(2.0),
                color_alpha(accent(theme), 0.22),
            );
            scene.outlined_round_rect(
                text_x,
                ay,
                box_w,
                reply_row_h,
                reply_row_h * 0.5,
                1.0,
                rgba(theme.surface_container_highest, 0.96),
                accent(theme),
            );
            crate::render::paint::paint_inline_text_edit(
                scene,
                options.reply_text,
                options.reply_cursor,
                options.reply_anchor,
                text_x + pad_in,
                ay + reply_row_h * 0.5,
                body_size,
                430,
                (box_w - pad_in * 2.0).max(10.0),
                "Message…",
                text_primary(theme),
                text_dim(theme),
                with_alpha(accent(theme), 0.35),
                accent(theme),
                options.reply_caret_visible,
            );
            hits.push((
                HitBox {
                    x: text_x,
                    y: ay,
                    w: box_w,
                    h: reply_row_h,
                },
                NotifyHit::ReplyInput(notification.id),
            ));
            let send_x = text_x + box_w + gap;
            let send_motion = options.control(&send_hit);
            let send_bg = if has_text {
                accent(theme)
            } else {
                rgba(theme.surface_container_highest, 1.0)
            };
            let send_ink = if has_text {
                on_accent(theme)
            } else {
                text_secondary(theme)
            };
            let (sx, sy, sw, sh) = send_motion.jelly_rect(send_x, ay, send_size, reply_row_h);
            let send_rad = glint::widgets::press_corner_radius(
                sh * 0.5,
                sw.min(sh),
                send_motion.radius_t,
            );
            scene.round_rect(sx, sy, sw, sh, send_rad, send_bg);
            if send_motion.layer() > 0.002 {
                scene.round_rect(
                    sx,
                    sy,
                    sw,
                    sh,
                    send_rad,
                    state_layer(send_ink, send_motion.layer()),
                );
            }
            paint_ripple(
                scene,
                options.ripple,
                &send_hit,
                HitBox {
                    x: sx,
                    y: sy,
                    w: sw,
                    h: sh,
                },
                [send_rad; 4],
                send_ink,
            );
            let send_icon = look.dp(17.0).max(13.0) * send_motion.scale();
            scene.text_anchored(
                sx + sw * 0.5,
                icon_vcenter(sy + sh * 0.5, send_icon),
                "send",
                send_icon,
                400,
                send_ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
            hits.push((
                HitBox {
                    x: send_x,
                    y: ay,
                    w: send_size,
                    h: reply_row_h,
                },
                send_hit,
            ));
        } else {
            let reply_icon = look.dp(14.0).max(12.0);
            let reply_pad_l = look.dp(10.0);
            let icon_gap = look.dp(4.0);
            for chip in placed_chips {
                let chip_y = ay + chip.y;
                let motion = options.control(&chip.hit);
                let (cx0, cy0, cw, ch) = motion.jelly_rect(chip.x, chip_y, chip.w, chip.h);
                let rad =
                    glint::widgets::press_corner_radius(ch * 0.5, cw.min(ch), motion.radius_t);
                let ink = chip_ink(theme);
                scene.round_rect(cx0, cy0, cw, ch, rad, chip_surface(theme));
                if motion.layer() > 0.002 {
                    scene.round_rect(cx0, cy0, cw, ch, rad, state_layer(ink, motion.layer()));
                }
                paint_ripple(
                    scene,
                    options.ripple,
                    &chip.hit,
                    HitBox {
                        x: cx0,
                        y: cy0,
                        w: cw,
                        h: ch,
                    },
                    [rad; 4],
                    ink,
                );
                let cy = cy0 + ch * 0.5;
                let scale = motion.scale();
                if chip.is_reply {
                    let ri = reply_icon * scale;
                    let asz = action_size * scale;
                    let inner_x = cx0 + (cw - chip.w) * 0.5;
                    scene.text_anchored(
                        inner_x + reply_pad_l + reply_icon * 0.5,
                        icon_vcenter(cy, ri),
                        "reply",
                        ri,
                        400,
                        ink,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                    scene.text(
                        inner_x + reply_pad_l + reply_icon + icon_gap,
                        text_vcenter(cy, asz),
                        chip.label,
                        asz,
                        640,
                        ink,
                        FontFamily::Sans,
                    );
                } else {
                    scene.text_anchored(
                        cx0 + cw * 0.5,
                        text_vcenter(cy, action_size * scale),
                        chip.label,
                        action_size * scale,
                        640,
                        ink,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
                hits.push((
                    HitBox {
                        x: chip.x,
                        y: chip_y,
                        w: chip.w,
                        h: chip.h,
                    },
                    chip.hit,
                ));
            }
        }
    }

    CardPaint { height }
}
