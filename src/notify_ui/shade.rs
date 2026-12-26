// SPDX-License-Identifier: MPL-2.0
//! Notification shade grouping, sections and layout.

use super::*;

pub fn group_key(notification: &Notification) -> String {
    let app = notification.app_name.trim();
    let key = if !app.is_empty() {
        app
    } else if let Some(entry) = notification.desktop_entry.as_deref() {
        entry
    } else {
        "Unknown"
    };
    key.to_lowercase()
}

pub fn section_of(timestamp_ms: u64, now_ms: u64) -> usize {
    let age = now_ms.saturating_sub(timestamp_ms);
    if age < 300_000 {
        return 0;
    }
    let offset = local_utc_offset_minutes((now_ms / 1000) as i64);
    let date = DateTime::from_unix((timestamp_ms / 1000) as i64, offset);
    let now = DateTime::from_unix((now_ms / 1000) as i64, offset);
    if date.year == now.year && date.month == now.month && date.day == now.day {
        return 1;
    }
    let yesterday = DateTime::from_unix((now_ms / 1000).saturating_sub(86_400) as i64, offset);
    if date.year == yesterday.year && date.month == yesterday.month && date.day == yesterday.day {
        return 2;
    }
    3
}

pub const SECTION_NAMES: [&str; 4] = ["New", "Earlier today", "Yesterday", "Older"];

#[derive(Clone)]
pub struct ShadeGroup {
    key: String,
    app_name: String,
    items: Vec<Notification>,
    expanded: bool,
}

impl ShadeGroup {
    pub fn count(&self) -> usize {
        self.items.len()
    }
}

pub enum ShadeRow {
    Header(usize),
    Group(ShadeGroup),
}

pub fn build_rows(
    snapshot: &NotificationStoreSnapshot,
    prefs: &NotificationPrefs,
    state: &NotifyUiState,
    now_ms: u64,
) -> Vec<ShadeRow> {
    let mut groups: Vec<ShadeGroup> = Vec::new();
    if prefs.notif_grouping {
        for notification in &snapshot.history {
            let key = group_key(notification);
            if let Some(group) = groups.iter_mut().find(|group| group.key == key) {
                group.items.push(notification.clone());
            } else {
                let app_name = if notification.app_name.trim().is_empty() {
                    "Unknown".to_owned()
                } else {
                    notification.app_name.trim().to_owned()
                };
                groups.push(ShadeGroup {
                    key,
                    app_name,
                    items: vec![notification.clone()],
                    expanded: false,
                });
            }
        }
    } else {
        for notification in &snapshot.history {
            groups.push(ShadeGroup {
                key: format!("n{}", notification.id),
                app_name: if notification.app_name.trim().is_empty() {
                    "Unknown".to_owned()
                } else {
                    notification.app_name.trim().to_owned()
                },
                items: vec![notification.clone()],
                expanded: false,
            });
        }
    }
    let mut rows = Vec::new();
    let mut last_section: Option<usize> = None;
    for mut group in groups {
        let newest = group
            .items
            .iter()
            .map(|item| item.timestamp_ms)
            .max()
            .unwrap_or(0);
        let section = section_of(newest, now_ms);
        if last_section != Some(section) {
            rows.push(ShadeRow::Header(section));
            last_section = Some(section);
        }
        group.expanded = group.count() > 1 && state.expanded_groups.contains(&group.key);
        rows.push(ShadeRow::Group(group));
    }
    rows
}

/// Measures the height of a collapsed group card plus its stacked peek plates.
pub fn group_head_height(
    group: &ShadeGroup,
    prefs: &NotificationPrefs,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    now_ms: u64,
    _show_icons: bool,
) -> (f32, f32, usize) {
    let Some(first) = group.items.first() else {
        return (0.0, 0.0, 0);
    };
    let mut scratch = Scene::new([0.0; 4]);
    let mut hits = Vec::new();
    let options = CardOptions {
        shade: true,
        show_close: false,
        show_app_name: true,
        show_avatar: true,
        group_count: group.count(),
        group_key: Some(&group.key),
        inline_reply: prefs.notif_inline_reply,
        ..CardOptions::default()
    };
    let paint = draw_card(
        &mut scratch,
        &mut hits,
        first,
        prefs,
        0.0,
        0.0,
        width,
        options,
        theme,
        look,
        icons,
        now_ms,
    );
    let peek = if group.count() > 2 {
        look.dp(10.0)
    } else if group.count() > 1 {
        look.dp(5.0)
    } else {
        0.0
    };
    (paint.height + peek, paint.height, group.count())
}

fn push_clipped_hits(
    hits: &mut Vec<(HitBox, NotifyHit)>,
    incoming: Vec<(HitBox, NotifyHit)>,
    viewport: HitBox,
) {
    for (rect, hit) in incoming {
        if let Some(clipped) = rect.intersect(viewport) {
            if clipped.w > 0.5 && clipped.h > 0.5 {
                hits.push((clipped, hit));
            }
        }
    }
}

fn shade_scroll_fade(
    y: f32,
    top: f32,
    bottom: f32,
    scroll: f32,
    max_scroll: f32,
    row_h: f32,
) -> f32 {
    if max_scroll <= 0.5 {
        return 1.0;
    }
    let smooth01 = |t: f32| -> f32 {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let row_h = row_h.max(1.0);
    let edge = (row_h * 0.65).min((bottom - top) * 0.25).max(1.0);
    let ramp = (row_h * 0.55).max(1.0);
    let top_strength = smooth01(scroll / ramp);
    let bottom_strength = smooth01((max_scroll - scroll) / ramp);
    let top_t = smooth01((y - top) / edge);
    let bottom_t = smooth01((bottom - y) / edge);
    (1.0 - top_strength + top_strength * top_t)
        * (1.0 - bottom_strength + bottom_strength * bottom_t)
}

fn shade_card_drag(state: &NotifyUiState, id: u32, look: &LookConfig) -> (f32, f32) {
    match state.drag_card {
        Some((drag_id, dx, _)) if drag_id == id => {
            let threshold = look.dp(84.0).max(56.0);
            let alpha = (1.0 - (dx.abs() / (threshold * 1.8)) * 0.65).clamp(0.25, 1.0);
            (dx, alpha)
        }
        _ => (0.0, 1.0),
    }
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn normal_count_label(count: usize) -> String {
    if count == 0 {
        "Nothing waiting".to_owned()
    } else if count == 1 {
        "1 notification".to_owned()
    } else {
        format!("{count} notifications")
    }
}

fn dnd_count_label(count: usize) -> String {
    format!("Do Not Disturb · {count} waiting")
}

fn group_expanded_height(
    group: &ShadeGroup,
    prefs: &NotificationPrefs,
    theme: &ThemePalette,
    look: &LookConfig,
    list_w: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    state: &NotifyUiState,
    now_ms: u64,
    expanded_heading_h: f32,
    row_gap: f32,
) -> (f32, Vec<f32>) {
    let mut group_h = expanded_heading_h + row_gap;
    let mut item_heights = Vec::with_capacity(group.items.len());
    for (item_index, item) in group.items.iter().enumerate() {
        let mut scratch = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let options = CardOptions {
            shade: true,
            show_close: true,
            show_app_name: false,
            show_avatar: false,
            group_count: 0,
            group_key: None,
            inline_reply: prefs.notif_inline_reply,
            reply_open: state.reply_open == Some(item.id),
            reply_text: &state.reply_text,
            reply_cursor: state.reply_cursor,
            reply_anchor: state.reply_anchor,
            reply_caret_visible: state.reply_history.blink_visible_at(now_ms),
            ..CardOptions::default()
        };
        let paint = draw_card(
            &mut scratch,
            &mut scratch_hits,
            item,
            prefs,
            0.0,
            0.0,
            list_w,
            options,
            theme,
            look,
            icons,
            now_ms,
        );
        if item_index > 0 {
            group_h += row_gap;
        }
        group_h += paint.height;
        item_heights.push(paint.height);
    }
    (group_h, item_heights)
}

#[allow(clippy::too_many_arguments)]
pub fn build_shade(
    snapshot: &NotificationStoreSnapshot,
    prefs: &NotificationPrefs,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    top: f32,
    side: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    state: &NotifyUiState,
    now_ms: u64,
    quiet_now: bool,
) -> NotificationsUi {
    let mut background = Scene::new([0.0, 0.0, 0.0, 0.0]);
    let mut content = Scene::new([0.0, 0.0, 0.0, 0.0]);
    let mut chrome = Scene::new([0.0, 0.0, 0.0, 0.0]);
    let mut hits: Vec<(HitBox, NotifyHit)> = Vec::new();

    // Modal barrier closes the shade when clicking outside it.
    hits.push((
        HitBox {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        },
        NotifyHit::ClosePanel,
    ));

    let pad = look.dp(14.0);
    let row_gap = group_gap(look);
    let avail_w = (width - side * 2.0).max(1.0);
    let panel_w = look
        .dp(380.0)
        .min(avail_w)
        .max(avail_w.min(220.0))
        .min(width);
    let panel_x = (width - side - panel_w).max(0.0);
    let avail_h = (height - top - look.dp(14.0)).max(120.0);
    let max_h = look.dp(560.0).min(avail_h).min(height - top).max(120.0);
    let header_h = look.dp(28.0);
    let count_h = look.dp(22.0);
    let footer_h = look.dp(34.0);
    let column_gap = look.dp(8.0);
    let title_size = look.fs(16.0).max(12.0);
    let list_w = (panel_w - pad * 2.0).max(100.0);
    let section_h = look.dp(22.0);
    let expanded_heading_h = look.dp(28.0);
    let text_btn_pad_x = look.dp(9.0);
    let card_right = panel_x + panel_w - pad;
    let right_btn_edge = (card_right + text_btn_pad_x).min(panel_x + panel_w - look.dp(4.0));
    let right_icon_edge = (card_right + look.dp(4.0)).min(panel_x + panel_w - look.dp(4.0));

    let rows = build_rows(snapshot, prefs, state, now_ms);
    let multi_total = rows
        .iter()
        .filter(|row| matches!(row, ShadeRow::Group(group) if group.count() > 1))
        .count();
    let any_collapsed = rows
        .iter()
        .any(|row| matches!(row, ShadeRow::Group(group) if group.count() > 1 && !group.expanded));

    let mut content_height = 0.0_f32;
    for (row_index, row) in rows.iter().enumerate() {
        if row_index > 0 {
            match row {
                ShadeRow::Header(_) => content_height += look.dp(4.0),
                ShadeRow::Group(_) => {}
            }
        }
        match row {
            ShadeRow::Header(_) => {
                content_height += section_h;
            }
            ShadeRow::Group(group) => {
                let group_h = if group.count() > 1 {
                    let unfold = state.group_progress_for(&group.key, group.expanded);
                    let (collapsed_h, _, _) = group_head_height(
                        group,
                        prefs,
                        theme,
                        look,
                        list_w,
                        icons,
                        now_ms,
                        prefs.notif_show_icons,
                    );
                    if unfold <= 0.001 {
                        collapsed_h
                    } else {
                        let (expanded_h, _) = group_expanded_height(
                            group,
                            prefs,
                            theme,
                            look,
                            list_w,
                            icons,
                            state,
                            now_ms,
                            expanded_heading_h,
                            row_gap,
                        );
                        collapsed_h + (expanded_h - collapsed_h) * unfold
                    }
                } else if let Some(item) = group.items.first() {
                    let mut scratch = Scene::new([0.0; 4]);
                    let mut scratch_hits = Vec::new();
                    let options = CardOptions {
                        shade: true,
                        show_close: true,
                        show_app_name: true,
                        show_avatar: true,
                        group_count: 0,
                        group_key: None,
                        inline_reply: prefs.notif_inline_reply,
                        reply_open: state.reply_open == Some(item.id),
                        reply_text: &state.reply_text,
                        reply_cursor: state.reply_cursor,
                        reply_anchor: state.reply_anchor,
                        reply_caret_visible: state.reply_history.blink_visible_at(now_ms),
                        ..CardOptions::default()
                    };
                    let paint = draw_card(
                        &mut scratch,
                        &mut scratch_hits,
                        item,
                        prefs,
                        0.0,
                        0.0,
                        list_w,
                        options,
                        theme,
                        look,
                        icons,
                        now_ms,
                    );
                    let enter_t = state
                        .shade_enter
                        .get(&item.id)
                        .copied()
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0);
                    let h_scale = if enter_t >= 1.0 {
                        1.0
                    } else {
                        crate::render::paint::cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.0)
                    };
                    paint.height * h_scale
                } else {
                    0.0
                };
                content_height += group_h;
                if row_index + 1 < rows.len() {
                    content_height += row_gap;
                }
            }
        }
    }

    let chrome_h = pad * 2.0 + header_h + count_h + footer_h + column_gap * 2.0 + look.dp(4.0);
    let max_list_h = (max_h - chrome_h).max(look.dp(40.0));
    let empty_h = if rows.is_empty() { look.dp(132.0) } else { 0.0 };
    let list_content_needed = if rows.is_empty() {
        empty_h
    } else {
        content_height + look.dp(2.0)
    };
    let desired_viewport_h = list_content_needed.min(max_list_h);
    let panel_h = (chrome_h + desired_viewport_h).min(max_h);
    let panel_radius = look
        .rad(28.0)
        .clamp(look.dp(14.0), look.dp(32.0))
        .min(panel_h * 0.4);

    let panel_radii = look.bar_panel_radii(panel_radius, (panel_x, panel_x + panel_w), None);
    background.outlined_round_rect_radii(
        panel_x,
        top,
        panel_w,
        panel_h,
        panel_radii,
        1.0,
        panel_surface(theme, look),
        panel_outline(theme),
    );
    // Empty panel surface swallows clicks without closing the shade.
    hits.push((
        HitBox {
            x: panel_x,
            y: top,
            w: panel_w,
            h: panel_h,
        },
        NotifyHit::Noop,
    ));

    let header_y = top + pad;
    let header_cy = header_y + header_h * 0.5;
    chrome.text(
        panel_x + pad,
        text_vcenter(header_cy, title_size),
        "Notifications",
        title_size,
        650,
        text_primary(theme),
        FontFamily::Sans,
    );

    let button_h = look.dp(26.0).max(22.0);
    let button_y = header_cy - button_h * 0.5;
    let icon_sz = look.dp(17.0).max(13.0);
    let settings_x = right_icon_edge - button_h;
    let dnd_x = settings_x - look.dp(4.0) - button_h;
    let dnd_hit = NotifyHit::ToggleDnd;
    let dnd_motion = state.control(&dnd_hit);
    let dnd_t = state.dnd_effective_t(snapshot.dnd);
    let dnd_fill = if state.dnd_animating {
        dnd_t
    } else if state.control_anims.contains_key(&dnd_hit) {
        dnd_motion.fill
    } else {
        dnd_t
    };
    let dnd_face = mix(
        rgba(theme.surface_container_highest, 0.9),
        accent(theme),
        dnd_t,
    );
    let dnd_ink = mix(text_secondary(theme), on_accent(theme), dnd_t);
    let dnd_pulse = state.dnd_pulse.clamp(0.0, 1.0);
    let glow_alpha = (0.32 * dnd_t + 0.24 * dnd_pulse).clamp(0.0, 0.72);
    if glow_alpha > 0.01 {
        let pad_g = look.dp(1.0);
        chrome.soft_shadow_round_rect(
            dnd_x - pad_g,
            button_y - pad_g,
            button_h + pad_g * 2.0,
            button_h + pad_g * 2.0,
            (button_h + pad_g * 2.0) * 0.5,
            look.dp(5.0 + 4.0 * dnd_pulse).max(2.0),
            color_alpha(accent(theme), glow_alpha),
        );
    }
    let dnd_rect = glint::render::Rect::new(dnd_x, button_y, button_h, button_h);
    let dnd_icon_scale = (dnd_motion.icon_scale * (1.0 + 0.16 * dnd_pulse)).clamp(0.5, 1.35);
    let (dnd_box, dnd_rad) = crate::media_dialog::draw_icon_button_animated(
        &mut chrome,
        dnd_rect,
        "bedtime",
        icon_sz,
        dnd_ink,
        look,
        dnd_motion.hover,
        dnd_motion.press,
        dnd_motion.radius_t,
        dnd_icon_scale,
        dnd_motion.jelly_stretch,
        dnd_fill,
        Some(dnd_face),
    );
    paint_ripple(
        &mut chrome,
        state.ripple.as_ref(),
        &dnd_hit,
        HitBox {
            x: dnd_box.x,
            y: dnd_box.y,
            w: dnd_box.w,
            h: dnd_box.h,
        },
        [dnd_rad; 4],
        dnd_ink,
    );
    hits.push((
        HitBox {
            x: dnd_x,
            y: button_y,
            w: button_h,
            h: button_h,
        },
        dnd_hit,
    ));
    let settings_hit = NotifyHit::OpenSettings;
    let settings_motion = state.control(&settings_hit);
    let settings_ink = mix(text_secondary(theme), text_primary(theme), settings_motion.hover);
    let settings_rect = glint::render::Rect::new(settings_x, button_y, button_h, button_h);
    let (settings_box, settings_rad) = crate::media_dialog::draw_icon_button_animated(
        &mut chrome,
        settings_rect,
        "settings",
        icon_sz,
        settings_ink,
        look,
        settings_motion.hover,
        settings_motion.press,
        settings_motion.radius_t,
        settings_motion.icon_scale,
        settings_motion.jelly_stretch,
        0.0,
        Some(rgba(theme.surface_container_highest, 0.9)),
    );
    paint_ripple(
        &mut chrome,
        state.ripple.as_ref(),
        &settings_hit,
        HitBox {
            x: settings_box.x,
            y: settings_box.y,
            w: settings_box.w,
            h: settings_box.h,
        },
        [settings_rad; 4],
        settings_ink,
    );
    hits.push((
        HitBox {
            x: settings_x,
            y: button_y,
            w: button_h,
            h: button_h,
        },
        settings_hit,
    ));

    let count_y = header_y + header_h + look.dp(4.0);
    let count_cy = count_y + count_h * 0.5;
    let count_size = look.fs(11.0).max(9.5);
    let normal_count = normal_count_label(snapshot.history.len());
    let dnd_count = dnd_count_label(snapshot.history.len());
    let quiet_count = format!("Quiet hours · {} waiting", snapshot.history.len());
    let show_expand_all = prefs.notif_grouping && multi_total > 0;
    let expand_label = if any_collapsed {
        "Expand all"
    } else {
        "Collapse all"
    };
    let expand_size = look.fs(11.0).max(9.5);
    let expand_w = if show_expand_all {
        measure_text(expand_label, expand_size, 640) + text_btn_pad_x * 2.0
    } else {
        0.0
    };
    let count_max_w = (list_w
        - if show_expand_all {
            expand_w + look.dp(6.0)
        } else {
            0.0
        })
    .max(40.0);
    if !quiet_now && dnd_t > 0.004 && dnd_t < 0.996 {
        let out_t = smooth01((dnd_t / 0.40).clamp(0.0, 1.0));
        let in_t = crate::render::paint::cubic_bezier_ease(
            ((dnd_t - 0.08) / 0.92).clamp(0.0, 1.0),
            0.05,
            0.7,
            0.1,
            1.0,
        );
        let out_scale = 1.0 - 0.08 * out_t;
        if out_t < 0.99 {
            chrome.text(
                panel_x + pad - out_t * look.dp(6.0),
                text_vcenter(count_cy - out_t * look.dp(8.0), count_size * out_scale),
                single_line(&normal_count, count_max_w, count_size * out_scale, 430),
                count_size * out_scale,
                430,
                color_alpha(text_secondary(theme), 1.0 - out_t),
                FontFamily::Sans,
            );
        }
        let in_scale = 0.94 + 0.06 * in_t;
        let shown_dnd = single_line(&dnd_count, count_max_w, count_size * in_scale, 430);
        let full_w = measure_text(&shown_dnd, count_size * in_scale, 430).max(1.0);
        let wipe_edge = look.dp(16.0).min(full_w);
        let wipe_pos = full_w * in_t;
        chrome.text(
            panel_x + pad,
            text_vcenter(count_cy + (1.0 - in_t) * look.dp(6.0), count_size * in_scale),
            shown_dnd,
            count_size * in_scale,
            430,
            color_alpha(accent(theme), smooth01(in_t * 1.2)),
            FontFamily::Sans,
        );
        if let Some(item) = chrome.texts.last_mut() {
            item.fade_right = Some((wipe_pos - wipe_edge, wipe_pos));
        }
    } else {
        let count_text = if snapshot.dnd {
            &dnd_count
        } else if quiet_now {
            &quiet_count
        } else {
            &normal_count
        };
        let count_color = if quiet_now {
            accent(theme)
        } else {
            mix(text_secondary(theme), accent(theme), dnd_t)
        };
        chrome.text(
            panel_x + pad,
            text_vcenter(count_cy, count_size),
            single_line(count_text, count_max_w, count_size, 430),
            count_size,
            430,
            count_color,
            FontFamily::Sans,
        );
    }
    if show_expand_all {
        let expand_all_hit = NotifyHit::ExpandAll;
        let pill_h = look.dp(24.0).max(20.0);
        let pill_x = right_btn_edge - expand_w;
        let pill_y = count_cy - pill_h * 0.5;
        let motion = state.control(&expand_all_hit);
        let (px, py, pw, ph) = motion.jelly_rect(pill_x, pill_y, expand_w, pill_h);
        let rad = glint::widgets::press_corner_radius(ph * 0.5, pw.min(ph), motion.radius_t);
        let ink = mix(text_secondary(theme), text_primary(theme), motion.hover);
        if motion.layer() > 0.002 {
            chrome.round_rect(px, py, pw, ph, rad, state_layer(ink, motion.layer()));
        }
        paint_ripple(
            &mut chrome,
            state.ripple.as_ref(),
            &expand_all_hit,
            HitBox {
                x: px,
                y: py,
                w: pw,
                h: ph,
            },
            [rad; 4],
            ink,
        );
        chrome.text_anchored(
            px + pw * 0.5,
            text_vcenter(py + ph * 0.5, expand_size * motion.scale()),
            expand_label,
            expand_size * motion.scale(),
            640,
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        hits.push((
            HitBox {
                x: pill_x,
                y: pill_y,
                w: expand_w,
                h: pill_h,
            },
            expand_all_hit,
        ));
    }

    let list_top = count_y + count_h + column_gap;
    let footer_y = top + panel_h - pad - footer_h;
    let list_bottom = (footer_y - column_gap).max(list_top);
    let viewport_h = (list_bottom - list_top).max(0.0);
    let viewport = HitBox {
        x: panel_x,
        y: list_top,
        w: panel_w,
        h: viewport_h,
    };
    let max_scroll = (list_content_needed - viewport_h).max(0.0);
    let scroll = state.scroll_px.clamp(0.0, max_scroll);
    let mut y = list_top - scroll;
    let mut row_targets = HashMap::new();
    let mut shade_rects = Vec::new();
    let card_x = panel_x + pad;

    // Leaving cards render beneath live rows while sliding/fading out.
    for leaving in &state.shade_leaving {
        let progress = leaving.progress.clamp(0.0, 1.0);
        if progress >= 1.0 {
            continue;
        }
        let mut scratch = Scene::new([0.0; 4]);
        let mut scratch_hits = Vec::new();
        let options = CardOptions {
            shade: true,
            show_close: true,
            show_app_name: leaving.show_app_name,
            show_avatar: leaving.show_avatar,
            group_count: 0,
            group_key: None,
            inline_reply: prefs.notif_inline_reply,
            ..CardOptions::default()
        };
        draw_card(
            &mut scratch,
            &mut scratch_hits,
            &leaving.notification,
            prefs,
            card_x,
            leaving.y,
            list_w,
            options,
            theme,
            look,
            icons,
            now_ms,
        );
        let eased = crate::render::paint::cubic_bezier_ease(progress, 0.3, 0.0, 0.8, 0.15);
        let slide_x = if leaving.start_dx.abs() > 2.0 {
            leaving.start_dx + leaving.start_dx.signum() * eased * look.dp(140.0)
        } else {
            eased * look.dp(28.0)
        };
        content.append_scaled_transformed(
            &scratch,
            (card_x + list_w * 0.5, leaving.y + leaving.height * 0.5),
            1.0 - 0.06 * eased,
            (slide_x, 0.0),
            (1.0 - eased).clamp(0.0, 1.0),
        );
    }

    if rows.is_empty() {
        let empty_alpha = if state.shade_leaving.is_empty() {
            1.0
        } else {
            let max_p = state
                .shade_leaving
                .iter()
                .map(|l| l.progress.clamp(0.0, 1.0))
                .fold(0.0_f32, f32::max);
            smooth01((max_p - 0.25) / 0.75)
        };
        let cx = panel_x + panel_w * 0.5;
        let empty_icon = look.dp(34.0).max(26.0);
        let empty_title_size = look.fs(12.5).max(10.0);
        let empty_sub_size = look.fs(10.5).max(9.0);
        let gap1 = look.dp(10.0);
        let gap2 = look.dp(4.0);
        let total_stack =
            empty_icon + gap1 + line_height(empty_title_size) + gap2 + line_height(empty_sub_size);
        let top_y = list_top + (viewport_h - total_stack) * 0.5 + (1.0 - empty_alpha) * look.dp(8.0);
        let icon_cy = top_y + empty_icon * 0.5;
        if dnd_t < 0.996 {
            let sz = empty_icon * (1.0 - 0.16 * dnd_t);
            content.text_anchored(
                cx,
                icon_vcenter(icon_cy, sz),
                "done_all",
                sz,
                400,
                color_alpha(text_dim(theme), (1.0 - dnd_t) * empty_alpha),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        if dnd_t > 0.004 {
            let sz = empty_icon * (0.84 + 0.16 * dnd_t) * (1.0 + 0.12 * dnd_pulse);
            content.text_anchored(
                cx,
                icon_vcenter(icon_cy, sz),
                "bedtime",
                sz,
                400,
                color_alpha(accent(theme), dnd_t * empty_alpha),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            content.icon_fill(dnd_t);
        }
        let title_cy = top_y + empty_icon + gap1 + line_height(empty_title_size) * 0.5;
        content.text_anchored(
            cx,
            text_vcenter(title_cy, empty_title_size),
            "You're all caught up",
            empty_title_size,
            600,
            color_alpha(text_secondary(theme), empty_alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let normal_sub = if panel_w < look.dp(340.0) {
            "No notifications"
        } else {
            "New notifications will show up here"
        };
        let dnd_sub = "Notifications are being held back";
        let sub_cy = top_y
            + empty_icon
            + gap1
            + line_height(empty_title_size)
            + gap2
            + line_height(empty_sub_size) * 0.5;
        let slide = look.dp(4.0);
        if dnd_t > 0.004 && dnd_t < 0.996 {
            content.text_anchored(
                cx,
                text_vcenter(sub_cy - dnd_t * slide, empty_sub_size),
                single_line(normal_sub, list_w, empty_sub_size, 430),
                empty_sub_size,
                430,
                color_alpha(text_dim(theme), (1.0 - dnd_t) * empty_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            content.text_anchored(
                cx,
                text_vcenter(sub_cy + (1.0 - dnd_t) * slide, empty_sub_size),
                single_line(dnd_sub, list_w, empty_sub_size, 430),
                empty_sub_size,
                430,
                color_alpha(accent(theme), dnd_t * empty_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        } else {
            let sub = if snapshot.dnd { dnd_sub } else { normal_sub };
            let sub_color = mix(text_dim(theme), accent(theme), dnd_t);
            content.text_anchored(
                cx,
                text_vcenter(sub_cy, empty_sub_size),
                single_line(sub, list_w, empty_sub_size, 430),
                empty_sub_size,
                430,
                color_alpha(sub_color, empty_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    } else {
        // Static tonal sheets give the stack depth. Only the exposed
        // edges show below the opaque front card.
        let plate_tint_1 = rgba(theme.surface_container_high, 0.88);
        let plate_tint_2 = rgba(theme.surface_container_highest, 0.72);
        let plate_border = rgba(theme.outline_variant, 0.20);

        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                if let ShadeRow::Header(_) = row {
                    y += look.dp(4.0);
                }
            }
            match row {
                ShadeRow::Header(section) => {
                    let painted_y =
                        state.row_y(&mut row_targets, NotifyRow::Section(*section), y, scroll);
                    if painted_y + section_h > list_top && painted_y < list_bottom {
                        let edge = shade_scroll_fade(
                            painted_y + section_h * 0.5,
                            list_top,
                            list_bottom,
                            scroll,
                            max_scroll,
                            section_h,
                        );
                        if edge > 0.01 {
                            let label_size = look.fs(10.0).max(9.0);
                            let label_cy = painted_y + section_h * 0.5 + look.dp(1.0);
                            content.text(
                                card_x + look.dp(4.0),
                                text_vcenter(label_cy, label_size),
                                SECTION_NAMES[(*section).min(3)],
                                label_size,
                                600,
                                color_alpha(text_dim(theme), edge),
                                FontFamily::Sans,
                            );
                        }
                    }
                    y += section_h;
                }
                ShadeRow::Group(group) => {
                    let unfold = if group.count() > 1 {
                        state.group_progress_for(&group.key, group.expanded)
                    } else {
                        0.0
                    };
                    let mid_unfold = group.count() > 1 && unfold > 0.001 && unfold < 0.999;
                    let expanded = group.count() > 1 && unfold >= 0.999;
                    if mid_unfold {
                        let (collapsed_h, head_h, count) = group_head_height(
                            group,
                            prefs,
                            theme,
                            look,
                            list_w,
                            icons,
                            now_ms,
                            prefs.notif_show_icons,
                        );
                        let (expanded_h, item_heights) = group_expanded_height(
                            group,
                            prefs,
                            theme,
                            look,
                            list_w,
                            icons,
                            state,
                            now_ms,
                            expanded_heading_h,
                            row_gap,
                        );
                        let group_h = collapsed_h + (expanded_h - collapsed_h) * unfold;
                        let painted_y = state.row_y(
                            &mut row_targets,
                            NotifyRow::Group(group.key.clone()),
                            y,
                            scroll,
                        );
                        if painted_y < list_bottom && painted_y + group_h > list_top {
                            let edge = shade_scroll_fade(
                                painted_y + group_h * 0.5,
                                list_top,
                                list_bottom,
                                scroll,
                                max_scroll,
                                group_h,
                            );
                            let mut group_scene = Scene::new([0.0; 4]);
                            let plate_radius = card_corner_radius(look, true, head_h);
                            let plate_alpha = (1.0 - (unfold / 0.48).clamp(0.0, 1.0)).powi(2);
                            if plate_alpha > 0.01 {
                                let settle = 1.0 - plate_alpha;
                                if count > 2 {
                                    group_scene.outlined_round_rect(
                                        card_x + look.dp(14.0) * (1.0 - settle * 0.5),
                                        painted_y + look.dp(4.0) + unfold * look.dp(10.0),
                                        (list_w - look.dp(28.0) * (1.0 - settle * 0.5)).max(0.0),
                                        head_h + look.dp(6.0),
                                        plate_radius,
                                        1.0,
                                        color_alpha(plate_tint_2, plate_alpha),
                                        color_alpha(plate_border, plate_alpha),
                                    );
                                }
                                group_scene.outlined_round_rect(
                                    card_x + look.dp(7.0) * (1.0 - settle * 0.5),
                                    painted_y + look.dp(2.0) + unfold * look.dp(6.0),
                                    (list_w - look.dp(14.0) * (1.0 - settle * 0.5)).max(0.0),
                                    head_h + look.dp(3.0),
                                    plate_radius,
                                    1.0,
                                    color_alpha(plate_tint_1, plate_alpha),
                                    color_alpha(plate_border, plate_alpha),
                                );
                            }

                            let head_alpha = smooth01(unfold / 0.65);
                            if head_alpha > 0.01 {
                                let mut heading_scene = Scene::new([0.0; 4]);
                                let head_cy = painted_y + expanded_heading_h * 0.5;
                                let avatar = look.dp(20.0).max(16.0);
                                let avatar_x = card_x + look.dp(4.0);
                                let first = group.items.first();
                                if prefs.notif_show_icons {
                                    if let Some(asset) = first.and_then(|item| icons.get(&item.id))
                                    {
                                        let (aw, ah) =
                                            fit_within(asset.width, asset.height, avatar, avatar);
                                        heading_scene.image_rounded(
                                            avatar_x + (avatar - aw) * 0.5,
                                            head_cy - ah * 0.5,
                                            aw,
                                            ah,
                                            aw.min(ah) * 0.5,
                                            Arc::clone(asset),
                                            1.0,
                                        );
                                    } else {
                                        heading_scene.circle(
                                            avatar_x + avatar * 0.5,
                                            head_cy,
                                            avatar * 0.5,
                                            rgba(theme.surface_container_highest, 0.95),
                                        );
                                        let initial: String = group
                                            .app_name
                                            .chars()
                                            .next()
                                            .map(|ch| ch.to_uppercase().collect())
                                            .unwrap_or_else(|| "?".to_owned());
                                        let init_fs = (avatar * 0.5).max(8.5);
                                        heading_scene.text_anchored(
                                            avatar_x + avatar * 0.5,
                                            text_vcenter(head_cy, init_fs),
                                            initial,
                                            init_fs,
                                            640,
                                            accent(theme),
                                            FontFamily::Sans,
                                            TextAnchor::Center,
                                        );
                                    }
                                }
                                let ghost_size = look.dp(22.0).max(20.0);
                                let ghost_x = (card_x + list_w - ghost_size + look.dp(3.0))
                                    .min(panel_x + panel_w - look.dp(4.0) - ghost_size);
                                let clear_label = "Clear";
                                let clear_size = look.fs(10.5).max(9.0);
                                let clear_w =
                                    measure_text(clear_label, clear_size, 640) + look.dp(16.0);
                                let clear_x = ghost_x - look.dp(2.0) - clear_w;
                                let name_x = card_x
                                    + look.dp(4.0)
                                    + if prefs.notif_show_icons {
                                        avatar + look.dp(8.0)
                                    } else {
                                        0.0
                                    };
                                let name_max_w = (clear_x - look.dp(6.0) - name_x).max(24.0);
                                let name_size = look.fs(11.0).max(9.5);
                                let title = format!("{} · {}", group.app_name, group.count());
                                heading_scene.text(
                                    name_x,
                                    text_vcenter(head_cy, name_size),
                                    single_line(&title, name_max_w, name_size, 600),
                                    name_size,
                                    600,
                                    text_primary(theme),
                                    FontFamily::Sans,
                                );
                                heading_scene.text_anchored(
                                    ghost_x + ghost_size * 0.5,
                                    icon_vcenter(head_cy, look.dp(15.0).max(12.0)),
                                    "expand_less",
                                    look.dp(15.0).max(12.0),
                                    400,
                                    text_secondary(theme),
                                    FontFamily::Icons,
                                    TextAnchor::Center,
                                );
                                heading_scene.text_anchored(
                                    clear_x + clear_w * 0.5,
                                    text_vcenter(head_cy, clear_size),
                                    clear_label,
                                    clear_size,
                                    640,
                                    text_secondary(theme),
                                    FontFamily::Sans,
                                    TextAnchor::Center,
                                );
                                group_scene.append_transformed(
                                    &heading_scene,
                                    (0.0, -(1.0 - unfold) * look.dp(6.0)),
                                    head_alpha,
                                );
                                push_clipped_hits(
                                    &mut hits,
                                    vec![(
                                        HitBox {
                                            x: card_x,
                                            y: painted_y,
                                            w: list_w,
                                            h: expanded_heading_h,
                                        },
                                        NotifyHit::ToggleGroup(group.key.clone()),
                                    )],
                                    viewport,
                                );
                            }

                            let mut target_y = painted_y + expanded_heading_h + row_gap;
                            for (item_index, item) in group.items.iter().enumerate() {
                                let item_h = item_heights[item_index];
                                let stagger = (0.07 * item_index.min(4) as f32).min(0.28);
                                let local_t =
                                    ((unfold - stagger) / (1.0 - stagger)).clamp(0.0, 1.0);
                                let local_eased = smooth01(local_t);
                                let start_y = painted_y + (item_index.min(2) as f32) * look.dp(4.0);
                                let cur_y = start_y + (target_y - start_y) * unfold;
                                let mut scratch = Scene::new([0.0; 4]);
                                let mut scratch_hits = Vec::new();
                                let options = CardOptions {
                                    shade: true,
                                    show_close: true,
                                    show_app_name: false,
                                    show_avatar: false,
                                    group_count: 0,
                                    group_key: None,
                                    hover: state.hover.as_ref(),
                                    pressed: state.pressed.as_ref(),
                                    controls: Some(&state.controls),
                                    card_hover: Some(&state.card_hover),
                                    ripple: state.ripple.as_ref(),
                                    inline_reply: prefs.notif_inline_reply,
                                    reply_open: state.reply_open == Some(item.id),
                                    reply_text: &state.reply_text,
                                    reply_cursor: state.reply_cursor,
                                    reply_anchor: state.reply_anchor,
                                    reply_caret_visible: state
                                        .reply_history
                                        .blink_visible_at(now_ms),
                                    ..CardOptions::default()
                                };
                                draw_card(
                                    &mut scratch,
                                    &mut scratch_hits,
                                    item,
                                    prefs,
                                    card_x,
                                    cur_y,
                                    list_w,
                                    options,
                                    theme,
                                    look,
                                    icons,
                                    now_ms,
                                );
                                let card_bottom_limit = painted_y + group_h;
                                let band_fit = if cur_y >= card_bottom_limit {
                                    0.0
                                } else if cur_y + item_h > card_bottom_limit {
                                    smooth01(
                                        (card_bottom_limit - cur_y) / (item_h * 0.5).max(1.0),
                                    )
                                } else {
                                    1.0
                                };
                                let card_alpha = (if item_index == 0 {
                                    smooth01((unfold - 0.12) / 0.45)
                                } else {
                                    local_eased
                                }) * band_fit;
                                let card_scale = if item_index == 0 {
                                    0.98 + 0.02 * unfold
                                } else {
                                    0.95 + 0.05 * local_eased
                                };
                                if card_alpha > 0.01 {
                                    group_scene.append_scaled_transformed(
                                        &scratch,
                                        (card_x + list_w * 0.5, cur_y),
                                        card_scale,
                                        (0.0, 0.0),
                                        card_alpha,
                                    );
                                }
                                target_y += item_h + row_gap;
                            }

                            let collapsed_alpha = (1.0 - (unfold / 0.42).clamp(0.0, 1.0)).powi(2);
                            if collapsed_alpha > 0.01 {
                                if let Some(first) = group.items.first() {
                                    let mut head_scratch = Scene::new([0.0; 4]);
                                    let mut head_hits = Vec::new();
                                    let options = CardOptions {
                                        shade: true,
                                        show_close: false,
                                        show_app_name: true,
                                        show_avatar: true,
                                        group_count: count,
                                        group_key: Some(&group.key),
                                        hover: state.hover.as_ref(),
                                        pressed: state.pressed.as_ref(),
                                        controls: Some(&state.controls),
                                        card_hover: Some(&state.card_hover),
                                        ripple: state.ripple.as_ref(),
                                        inline_reply: prefs.notif_inline_reply,
                                        ..CardOptions::default()
                                    };
                                    draw_card(
                                        &mut head_scratch,
                                        &mut head_hits,
                                        first,
                                        prefs,
                                        card_x,
                                        painted_y,
                                        list_w,
                                        options,
                                        theme,
                                        look,
                                        icons,
                                        now_ms,
                                    );
                                    group_scene.append_transformed(
                                        &head_scratch,
                                        (0.0, 0.0),
                                        collapsed_alpha,
                                    );
                                }
                            }
                            content.append_transformed(&group_scene, (0.0, 0.0), edge);
                        }
                        y += group_h;
                    } else if expanded {
                        let painted_y = state.row_y(
                            &mut row_targets,
                            NotifyRow::Group(group.key.clone()),
                            y,
                            scroll,
                        );
                        if painted_y + expanded_heading_h > list_top && painted_y < list_bottom {
                            let mut heading_scene = Scene::new([0.0; 4]);
                            let head_cy = painted_y + expanded_heading_h * 0.5;
                            let avatar = look.dp(20.0).max(16.0);
                            let avatar_x = card_x + look.dp(4.0);
                            let first = group.items.first();
                            if prefs.notif_show_icons {
                                if let Some(asset) = first.and_then(|item| icons.get(&item.id)) {
                                    let (aw, ah) =
                                        fit_within(asset.width, asset.height, avatar, avatar);
                                    heading_scene.image_rounded(
                                        avatar_x + (avatar - aw) * 0.5,
                                        head_cy - ah * 0.5,
                                        aw,
                                        ah,
                                        aw.min(ah) * 0.5,
                                        Arc::clone(asset),
                                        1.0,
                                    );
                                } else {
                                    heading_scene.circle(
                                        avatar_x + avatar * 0.5,
                                        head_cy,
                                        avatar * 0.5,
                                        rgba(theme.surface_container_highest, 0.95),
                                    );
                                    let initial: String = group
                                        .app_name
                                        .chars()
                                        .next()
                                        .map(|ch| ch.to_uppercase().collect())
                                        .unwrap_or_else(|| "?".to_owned());
                                    let init_fs = (avatar * 0.5).max(8.5);
                                    heading_scene.text_anchored(
                                        avatar_x + avatar * 0.5,
                                        text_vcenter(head_cy, init_fs),
                                        initial,
                                        init_fs,
                                        640,
                                        accent(theme),
                                        FontFamily::Sans,
                                        TextAnchor::Center,
                                    );
                                }
                            }
                            let ghost_size = look.dp(22.0).max(20.0);
                            let ghost_x = (card_x + list_w - ghost_size + look.dp(3.0))
                                .min(panel_x + panel_w - look.dp(4.0) - ghost_size);
                            let ghost_y = head_cy - ghost_size * 0.5;
                            let clear_label = "Clear";
                            let clear_size = look.fs(10.5).max(9.0);
                            let clear_w =
                                measure_text(clear_label, clear_size, 640) + look.dp(16.0);
                            let clear_x = ghost_x - look.dp(2.0) - clear_w;
                            let name_x = card_x
                                + look.dp(4.0)
                                + if prefs.notif_show_icons {
                                    avatar + look.dp(8.0)
                                } else {
                                    0.0
                                };
                            let name_max_w = (clear_x - look.dp(6.0) - name_x).max(24.0);
                            let name_size = look.fs(11.0).max(9.5);
                            let title = format!("{} · {}", group.app_name, group.count());
                            heading_scene.text(
                                name_x,
                                text_vcenter(head_cy, name_size),
                                single_line(&title, name_max_w, name_size, 600),
                                name_size,
                                600,
                                text_primary(theme),
                                FontFamily::Sans,
                            );

                            let collapse_hit = NotifyHit::ToggleGroup(group.key.clone());
                            let collapse_motion = state.control(&collapse_hit);
                            let chev_ink = mix(
                                text_secondary(theme),
                                text_primary(theme),
                                collapse_motion.hover,
                            );
                            let (chev_box, chev_rad) =
                                crate::media_dialog::draw_icon_button_animated(
                                    &mut heading_scene,
                                    glint::render::Rect::new(
                                        ghost_x, ghost_y, ghost_size, ghost_size,
                                    ),
                                    "expand_less",
                                    look.dp(15.0).max(12.0),
                                    chev_ink,
                                    look,
                                    collapse_motion.hover,
                                    collapse_motion.press,
                                    collapse_motion.radius_t,
                                    collapse_motion.icon_scale,
                                    collapse_motion.jelly_stretch,
                                    0.0,
                                    None,
                                );
                            paint_ripple(
                                &mut heading_scene,
                                state.ripple.as_ref(),
                                &collapse_hit,
                                HitBox {
                                    x: chev_box.x,
                                    y: chev_box.y,
                                    w: chev_box.w,
                                    h: chev_box.h,
                                },
                                [chev_rad; 4],
                                chev_ink,
                            );
                            let mut heading_hits = vec![(
                                HitBox {
                                    x: ghost_x,
                                    y: ghost_y,
                                    w: ghost_size,
                                    h: ghost_size,
                                },
                                collapse_hit,
                            )];

                            let clear_hit = NotifyHit::ClearGroup(group.key.clone());
                            let clear_motion = state.control(&clear_hit);
                            let (cx0, cy0, cw, ch) =
                                clear_motion.jelly_rect(clear_x, ghost_y, clear_w, ghost_size);
                            let crad = glint::widgets::press_corner_radius(
                                ch * 0.5,
                                cw.min(ch),
                                clear_motion.radius_t,
                            );
                            let clear_ink = mix(
                                text_secondary(theme),
                                text_primary(theme),
                                clear_motion.hover,
                            );
                            if clear_motion.layer() > 0.002 {
                                heading_scene.round_rect(
                                    cx0,
                                    cy0,
                                    cw,
                                    ch,
                                    crad,
                                    state_layer(clear_ink, clear_motion.layer()),
                                );
                            }
                            paint_ripple(
                                &mut heading_scene,
                                state.ripple.as_ref(),
                                &clear_hit,
                                HitBox {
                                    x: cx0,
                                    y: cy0,
                                    w: cw,
                                    h: ch,
                                },
                                [crad; 4],
                                clear_ink,
                            );
                            heading_scene.text_anchored(
                                cx0 + cw * 0.5,
                                text_vcenter(cy0 + ch * 0.5, clear_size * clear_motion.scale()),
                                clear_label,
                                clear_size * clear_motion.scale(),
                                640,
                                clear_ink,
                                FontFamily::Sans,
                                TextAnchor::Center,
                            );
                            let edge = shade_scroll_fade(
                                head_cy,
                                list_top,
                                list_bottom,
                                scroll,
                                max_scroll,
                                expanded_heading_h,
                            );
                            content.append_transformed(&heading_scene, (0.0, 0.0), edge);
                            heading_hits.push((
                                HitBox {
                                    x: clear_x,
                                    y: ghost_y,
                                    w: clear_w,
                                    h: ghost_size,
                                },
                                clear_hit,
                            ));
                            push_clipped_hits(&mut hits, heading_hits, viewport);
                        }
                        y += expanded_heading_h + row_gap;
                        for (item_index, item) in group.items.iter().enumerate() {
                            let painted_y =
                                state.row_y(&mut row_targets, NotifyRow::Card(item.id), y, scroll);
                            let mut scratch = Scene::new([0.0; 4]);
                            let mut scratch_hits = Vec::new();
                            let options = CardOptions {
                                shade: true,
                                show_close: true,
                                show_app_name: false,
                                show_avatar: false,
                                group_count: 0,
                                group_key: None,
                                hover: state.hover.as_ref(),
                                pressed: state.pressed.as_ref(),
                                controls: Some(&state.controls),
                                card_hover: Some(&state.card_hover),
                                ripple: state.ripple.as_ref(),
                                inline_reply: prefs.notif_inline_reply,
                                reply_open: state.reply_open == Some(item.id),
                                reply_text: &state.reply_text,
                                reply_cursor: state.reply_cursor,
                                reply_anchor: state.reply_anchor,
                                reply_caret_visible: state.reply_history.blink_visible_at(now_ms),
                                ..CardOptions::default()
                            };
                            let paint = draw_card(
                                &mut scratch,
                                &mut scratch_hits,
                                item,
                                prefs,
                                card_x,
                                painted_y,
                                list_w,
                                options,
                                theme,
                                look,
                                icons,
                                now_ms,
                            );
                            if painted_y < list_bottom && painted_y + paint.height > list_top {
                                let edge = shade_scroll_fade(
                                    painted_y + paint.height * 0.5,
                                    list_top,
                                    list_bottom,
                                    scroll,
                                    max_scroll,
                                    paint.height,
                                );
                                let (drag_dx, drag_alpha) = shade_card_drag(state, item.id, look);
                                shade_rects.push((
                                    item.id,
                                    HitBox {
                                        x: card_x,
                                        y: painted_y,
                                        w: list_w,
                                        h: paint.height,
                                    },
                                ));
                                content.append_transformed(
                                    &scratch,
                                    (drag_dx, 0.0),
                                    edge * drag_alpha,
                                );
                                push_clipped_hits(&mut hits, scratch_hits, viewport);
                            }
                            y += paint.height;
                            if item_index + 1 < group.items.len() {
                                y += row_gap;
                            }
                        }
                    } else if group.count() > 1 {
                        let (group_h, head_h, count) = group_head_height(
                            group,
                            prefs,
                            theme,
                            look,
                            list_w,
                            icons,
                            now_ms,
                            prefs.notif_show_icons,
                        );
                        let painted_y = state.row_y(
                            &mut row_targets,
                            NotifyRow::Group(group.key.clone()),
                            y,
                            scroll,
                        );
                        if painted_y < list_bottom && painted_y + group_h > list_top {
                            let mut scratch = Scene::new([0.0; 4]);
                            let mut scratch_hits = Vec::new();
                            let plate_radius = card_corner_radius(look, true, head_h);
                            if count > 2 {
                                scratch.outlined_round_rect(
                                    card_x + look.dp(14.0),
                                    painted_y + look.dp(4.0),
                                    (list_w - look.dp(28.0)).max(0.0),
                                    head_h + look.dp(6.0),
                                    plate_radius,
                                    1.0,
                                    plate_tint_2,
                                    plate_border,
                                );
                            }
                            scratch.outlined_round_rect(
                                card_x + look.dp(7.0),
                                painted_y + look.dp(2.0),
                                (list_w - look.dp(14.0)).max(0.0),
                                head_h + look.dp(3.0),
                                plate_radius,
                                1.0,
                                plate_tint_1,
                                plate_border,
                            );
                            let options = CardOptions {
                                shade: true,
                                show_close: false,
                                show_app_name: true,
                                show_avatar: true,
                                group_count: count,
                                group_key: Some(&group.key),
                                hover: state.hover.as_ref(),
                                pressed: state.pressed.as_ref(),
                                controls: Some(&state.controls),
                                card_hover: Some(&state.card_hover),
                                ripple: state.ripple.as_ref(),
                                inline_reply: prefs.notif_inline_reply,
                                ..CardOptions::default()
                            };
                            if let Some(first) = group.items.first() {
                                draw_card(
                                    &mut scratch,
                                    &mut scratch_hits,
                                    first,
                                    prefs,
                                    card_x,
                                    painted_y,
                                    list_w,
                                    options,
                                    theme,
                                    look,
                                    icons,
                                    now_ms,
                                );
                                let edge = shade_scroll_fade(
                                    painted_y + group_h * 0.5,
                                    list_top,
                                    list_bottom,
                                    scroll,
                                    max_scroll,
                                    group_h,
                                );
                                content.append_transformed(&scratch, (0.0, 0.0), edge);
                                push_clipped_hits(&mut hits, scratch_hits, viewport);
                            }
                        }
                        y += group_h;
                    } else {
                        let Some(first) = group.items.first() else {
                            continue;
                        };
                        let painted_y =
                            state.row_y(&mut row_targets, NotifyRow::Card(first.id), y, scroll);
                        let mut scratch = Scene::new([0.0; 4]);
                        let mut scratch_hits = Vec::new();
                        let options = CardOptions {
                            shade: true,
                            show_close: true,
                            show_app_name: true,
                            show_avatar: true,
                            group_count: 0,
                            group_key: None,
                            hover: state.hover.as_ref(),
                            pressed: state.pressed.as_ref(),
                            controls: Some(&state.controls),
                            card_hover: Some(&state.card_hover),
                            ripple: state.ripple.as_ref(),
                            inline_reply: prefs.notif_inline_reply,
                            reply_open: state.reply_open == Some(first.id),
                            reply_text: &state.reply_text,
                            reply_cursor: state.reply_cursor,
                            reply_anchor: state.reply_anchor,
                            reply_caret_visible: state.reply_history.blink_visible_at(now_ms),
                            ..CardOptions::default()
                        };
                        let paint = draw_card(
                            &mut scratch,
                            &mut scratch_hits,
                            first,
                            prefs,
                            card_x,
                            painted_y,
                            list_w,
                            options,
                            theme,
                            look,
                            icons,
                            now_ms,
                        );
                        let enter_t = state
                            .shade_enter
                            .get(&first.id)
                            .copied()
                            .unwrap_or(1.0)
                            .clamp(0.0, 1.0);
                        let h_scale = if enter_t >= 1.0 {
                            1.0
                        } else {
                            crate::render::paint::cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.0)
                        };
                        let enter_eased = if enter_t >= 1.0 {
                            1.0
                        } else {
                            crate::render::paint::cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.08)
                        };
                        if painted_y < list_bottom && painted_y + paint.height > list_top {
                            let edge = shade_scroll_fade(
                                painted_y + paint.height * 0.5,
                                list_top,
                                list_bottom,
                                scroll,
                                max_scroll,
                                paint.height,
                            );
                            let (drag_dx, drag_alpha) = shade_card_drag(state, first.id, look);
                            shade_rects.push((
                                first.id,
                                HitBox {
                                    x: card_x,
                                    y: painted_y,
                                    w: list_w,
                                    h: paint.height,
                                },
                            ));
                            if enter_t < 1.0 {
                                content.append_scaled_transformed(
                                    &scratch,
                                    (card_x + list_w * 0.5, painted_y + paint.height * 0.5),
                                    0.94 + 0.06 * enter_eased,
                                    (drag_dx + (1.0 - enter_eased) * look.dp(18.0), 0.0),
                                    (edge * drag_alpha * enter_eased).clamp(0.0, 1.0),
                                );
                                if enter_t >= 0.4 {
                                    push_clipped_hits(&mut hits, scratch_hits, viewport);
                                }
                            } else {
                                content.append_transformed(
                                    &scratch,
                                    (drag_dx, 0.0),
                                    edge * drag_alpha,
                                );
                                push_clipped_hits(&mut hits, scratch_hits, viewport);
                            }
                        }
                        y += paint.height * h_scale;
                    }
                    if index + 1 < rows.len() {
                        y += row_gap;
                    }
                }
            }
        }
    }

    // Auto-hiding hover-grow scrollbar matching the media dialog lyrics rail.
    let mut scrollbar_track = None;
    if list_content_needed > viewport_h + 0.5 && viewport_h > look.dp(24.0) {
        let track_inset = look.dp(4.0);
        let track_top = list_top + track_inset;
        let track_h = (viewport_h - track_inset * 2.0).max(1.0);
        let thumb_h = (track_h * viewport_h / list_content_needed)
            .max(look.dp(22.0))
            .min(track_h);
        let travel = (track_h - thumb_h).max(0.0);
        let frac = if max_scroll > 0.0 {
            (scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hit_w = look.dp(12.0).max(8.0);
        let hit_x = panel_x + panel_w - hit_w;
        scrollbar_track = Some(HitBox {
            x: hit_x,
            y: track_top,
            w: hit_w,
            h: track_h,
        });
        let sb_alpha = state.scrollbar_alpha.clamp(0.0, 1.0);
        if sb_alpha > 0.01 {
            let hover_t = state.scrollbar_hover_t.clamp(0.0, 1.0);
            let drag_t = state.scrollbar_drag_t.clamp(0.0, 1.0);
            let bar_w = look.dp(3.0 + 3.0 * hover_t).max(2.0);
            let min_x = panel_x + panel_w - pad + look.dp(2.0);
            let max_x = panel_x + panel_w - look.dp(3.0) - bar_w;
            let bar_x =
                (panel_x + panel_w - pad * 0.5 - bar_w * 0.5).clamp(min_x, max_x.max(min_x));
            let base_c = rgba(theme.primary, 0.72 * sb_alpha);
            let white_c = [1.0, 1.0, 1.0, 0.95 * sb_alpha];
            chrome.round_rect(
                bar_x,
                track_top + travel * frac,
                bar_w,
                thumb_h,
                bar_w * 0.5,
                mix(base_c, white_c, drag_t),
            );
        }
    }

    // Footer separator and Clear all action button.
    chrome.round_rect(
        panel_x + pad,
        footer_y,
        list_w,
        1.0,
        0.0,
        color_alpha(
            rgba(theme.outline_variant, 1.0),
            if theme.is_light() { 0.7 } else { 0.45 },
        ),
    );
    let clear_label = "Clear all";
    let clear_size = look.fs(11.0).max(9.5);
    let clear_w =
        (measure_text(clear_label, clear_size, 640) + text_btn_pad_x * 2.0).max(look.dp(58.0));
    let clear_h = look.dp(26.0).max(22.0);
    let clear_x = right_btn_edge - clear_w;
    let clear_cy = footer_y + look.dp(4.0) + (footer_h - look.dp(4.0)) * 0.5;
    let clear_y = clear_cy - clear_h * 0.5;
    let can_clear = !snapshot.history.is_empty();
    let clear_hit = NotifyHit::ClearAll;
    let clear_motion = state.control(&clear_hit);
    let (cx0, cy0, cw, ch) = clear_motion.jelly_rect(clear_x, clear_y, clear_w, clear_h);
    let crad = glint::widgets::press_corner_radius(ch * 0.5, cw.min(ch), clear_motion.radius_t);
    if can_clear {
        let ink = chip_ink(theme);
        chrome.round_rect(cx0, cy0, cw, ch, crad, chip_surface(theme));
        if clear_motion.layer() > 0.002 {
            chrome.round_rect(cx0, cy0, cw, ch, crad, state_layer(ink, clear_motion.layer()));
        }
        paint_ripple(
            &mut chrome,
            state.ripple.as_ref(),
            &clear_hit,
            HitBox {
                x: cx0,
                y: cy0,
                w: cw,
                h: ch,
            },
            [crad; 4],
            ink,
        );
        hits.push((
            HitBox {
                x: clear_x,
                y: clear_y,
                w: clear_w,
                h: clear_h,
            },
            clear_hit,
        ));
    }
    chrome.text_anchored(
        cx0 + cw * 0.5,
        text_vcenter(cy0 + ch * 0.5, clear_size * clear_motion.scale()),
        clear_label,
        clear_size * clear_motion.scale(),
        640,
        if can_clear {
            chip_ink(theme)
        } else {
            state_layer(text_secondary(theme), 0.38)
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );

    // Flattened scene for geometry tests. The renderer composites each layer separately.
    let mut scene = background.clone();
    let mut clipped_content = Scene::new([0.0; 4]);
    clipped_content.append_transformed(&content, (0.0, 0.0), 1.0);
    clipped_content.clip = Some([panel_x, list_top, panel_w, viewport_h]);
    scene.append_transformed(&clipped_content, (0.0, 0.0), 1.0);
    scene.append_transformed(&chrome, (0.0, 0.0), 1.0);

    NotificationsUi {
        scene,
        background: Some(background),
        content: Some(clipped_content),
        chrome: Some(chrome),
        content_clip: Some(viewport),
        hits,
        history_area: Some(viewport),
        scrollbar_track,
        history_has_more: list_content_needed > scroll + viewport_h + 0.5,
        max_scroll,
        popup_overflow: 0,
        popup_rects: Vec::new(),
        shade_rects,
        row_targets,
    }
}
