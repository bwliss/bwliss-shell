// SPDX-License-Identifier: LicenseRef-Unknown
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
                let mut group_h = 0.0;
                if group.expanded && group.count() > 1 {
                    group_h += expanded_heading_h + row_gap;
                }
                let collapsed_stack = group.count() > 1 && !group.expanded;
                if collapsed_stack {
                    let (h, _, _) = group_head_height(
                        group,
                        prefs,
                        theme,
                        look,
                        list_w,
                        icons,
                        now_ms,
                        prefs.notif_show_icons,
                    );
                    group_h = h;
                } else {
                    let items: Vec<&Notification> = if group.expanded && group.count() > 1 {
                        group.items.iter().collect()
                    } else {
                        group.items.iter().take(1).collect()
                    };
                    for (item_index, item) in items.iter().enumerate() {
                        let mut scratch = Scene::new([0.0; 4]);
                        let mut scratch_hits = Vec::new();
                        let options = CardOptions {
                            shade: true,
                            show_close: true,
                            show_app_name: !group.expanded,
                            show_avatar: !group.expanded,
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
                    }
                }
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

    background.outlined_round_rect(
        panel_x,
        top,
        panel_w,
        panel_h,
        panel_radius,
        1.0,
        panel_surface(theme, look),
        card_outline(theme),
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
    let dnd_x = settings_x - look.dp(2.0) - button_h;
    let draw_ghost =
        |scene: &mut Scene, cx: f32, cy: f32, icon: &str, active: bool, motion: ControlMotion| {
            let radius = button_h * 0.5 * motion.scale();
            let icon_sz = icon_sz * motion.scale();
            let (face, ink) = if active {
                (accent(theme), on_accent(theme))
            } else {
                (
                    rgba(theme.surface_container_highest, 0.9),
                    text_secondary(theme),
                )
            };
            scene.circle(cx, cy, radius, mix(face, ink, motion.layer()));
            scene.text_anchored(
                cx,
                icon_vcenter(cy, icon_sz),
                icon,
                icon_sz,
                400,
                ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        };
    let dnd_hit = NotifyHit::ToggleDnd;
    draw_ghost(
        &mut chrome,
        dnd_x + button_h * 0.5,
        header_cy,
        "bedtime",
        snapshot.dnd,
        state.control(&dnd_hit),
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
    draw_ghost(
        &mut chrome,
        settings_x + button_h * 0.5,
        header_cy,
        "settings",
        false,
        state.control(&settings_hit),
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
    let count_text = if snapshot.dnd {
        format!("Do Not Disturb · {} waiting", snapshot.history.len())
    } else if quiet_now {
        format!("Quiet hours · {} waiting", snapshot.history.len())
    } else if snapshot.history.is_empty() {
        "Nothing waiting".to_owned()
    } else if snapshot.history.len() == 1 {
        "1 notification".to_owned()
    } else {
        format!("{} notifications", snapshot.history.len())
    };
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
    chrome.text(
        panel_x + pad,
        text_vcenter(count_cy, count_size),
        single_line(&count_text, count_max_w, count_size, 430),
        count_size,
        430,
        if snapshot.dnd || quiet_now {
            accent(theme)
        } else {
            text_secondary(theme)
        },
        FontFamily::Sans,
    );
    if show_expand_all {
        let expand_all_hit = NotifyHit::ExpandAll;
        let pill_h = look.dp(24.0).max(20.0);
        let pill_x = right_btn_edge - expand_w;
        let pill_y = count_cy - pill_h * 0.5;
        let motion = state.control(&expand_all_hit);
        if motion.layer() > 0.0 {
            chrome.round_rect(
                pill_x,
                pill_y,
                expand_w,
                pill_h,
                pill_h * 0.5,
                state_layer(text_secondary(theme), motion.layer()),
            );
        }
        chrome.text_anchored(
            pill_x + expand_w * 0.5,
            text_vcenter(count_cy, expand_size),
            expand_label,
            expand_size,
            640,
            text_secondary(theme),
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

    if rows.is_empty() {
        let cx = panel_x + panel_w * 0.5;
        let empty_icon = look.dp(34.0).max(26.0);
        let empty_title_size = look.fs(12.5).max(10.0);
        let empty_sub_size = look.fs(10.5).max(9.0);
        let gap1 = look.dp(10.0);
        let gap2 = look.dp(4.0);
        let total_stack =
            empty_icon + gap1 + line_height(empty_title_size) + gap2 + line_height(empty_sub_size);
        let top_y = list_top + (viewport_h - total_stack) * 0.5;
        content.text_anchored(
            cx,
            icon_vcenter(top_y + empty_icon * 0.5, empty_icon),
            "done_all",
            empty_icon,
            400,
            text_dim(theme),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let title_cy = top_y + empty_icon + gap1 + line_height(empty_title_size) * 0.5;
        content.text_anchored(
            cx,
            text_vcenter(title_cy, empty_title_size),
            "You're all caught up",
            empty_title_size,
            600,
            text_secondary(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let sub = if snapshot.dnd {
            "Notifications are being held back"
        } else if panel_w < look.dp(340.0) {
            "No notifications"
        } else {
            "New notifications will show up here"
        };
        let sub_cy = top_y
            + empty_icon
            + gap1
            + line_height(empty_title_size)
            + gap2
            + line_height(empty_sub_size) * 0.5;
        content.text_anchored(
            cx,
            text_vcenter(sub_cy, empty_sub_size),
            single_line(sub, list_w, empty_sub_size, 430),
            empty_sub_size,
            430,
            text_dim(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    } else {
        let card_x = panel_x + pad;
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
                        let label_size = look.fs(10.0).max(9.0);
                        let label_cy = painted_y + section_h * 0.5 + look.dp(1.0);
                        content.text(
                            card_x + look.dp(4.0),
                            text_vcenter(label_cy, label_size),
                            SECTION_NAMES[(*section).min(3)],
                            label_size,
                            600,
                            text_dim(theme),
                            FontFamily::Sans,
                        );
                    }
                    y += section_h;
                }
                ShadeRow::Group(group) => {
                    let expanded = group.expanded && group.count() > 1;
                    if expanded {
                        let painted_y = state.row_y(
                            &mut row_targets,
                            NotifyRow::Group(group.key.clone()),
                            y,
                            scroll,
                        );
                        if painted_y + expanded_heading_h > list_top && painted_y < list_bottom {
                            let head_cy = painted_y + expanded_heading_h * 0.5;
                            let avatar = look.dp(20.0).max(16.0);
                            let avatar_x = card_x + look.dp(4.0);
                            let first = group.items.first();
                            if prefs.notif_show_icons {
                                if let Some(asset) = first.and_then(|item| icons.get(&item.id)) {
                                    let (aw, ah) =
                                        fit_within(asset.width, asset.height, avatar, avatar);
                                    content.image_rounded(
                                        avatar_x + (avatar - aw) * 0.5,
                                        head_cy - ah * 0.5,
                                        aw,
                                        ah,
                                        aw.min(ah) * 0.5,
                                        Arc::clone(asset),
                                        1.0,
                                    );
                                } else {
                                    content.circle(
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
                                    content.text_anchored(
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
                            content.text(
                                name_x,
                                text_vcenter(head_cy, name_size),
                                single_line(&title, name_max_w, name_size, 600),
                                name_size,
                                600,
                                text_primary(theme),
                                FontFamily::Sans,
                            );

                            let collapse_hit = NotifyHit::ToggleGroup(group.key.clone());
                            let motion = state.control(&collapse_hit);
                            if motion.layer() > 0.0 {
                                content.circle(
                                    ghost_x + ghost_size * 0.5,
                                    head_cy,
                                    ghost_size * 0.5 * motion.scale(),
                                    state_layer(text_primary(theme), motion.layer()),
                                );
                            }
                            let chev_sz = look.dp(15.0).max(12.0) * motion.scale();
                            content.text_anchored(
                                ghost_x + ghost_size * 0.5,
                                icon_vcenter(head_cy, chev_sz),
                                "expand_less",
                                chev_sz,
                                400,
                                text_secondary(theme),
                                FontFamily::Icons,
                                TextAnchor::Center,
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
                            let motion = state.control(&clear_hit);
                            if motion.layer() > 0.0 {
                                content.round_rect(
                                    clear_x,
                                    ghost_y,
                                    clear_w,
                                    ghost_size,
                                    ghost_size * 0.5,
                                    state_layer(text_secondary(theme), motion.layer()),
                                );
                            }
                            content.text_anchored(
                                clear_x + clear_w * 0.5,
                                text_vcenter(head_cy, clear_size),
                                clear_label,
                                clear_size,
                                640,
                                text_secondary(theme),
                                FontFamily::Sans,
                                TextAnchor::Center,
                            );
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
                                content.append_transformed(&scratch, (0.0, 0.0), 1.0);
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
                            let plate_radius = card_corner_radius(look, true, head_h);
                            if count > 2 {
                                content.outlined_round_rect(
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
                            content.outlined_round_rect(
                                card_x + look.dp(7.0),
                                painted_y + look.dp(2.0),
                                (list_w - look.dp(14.0)).max(0.0),
                                head_h + look.dp(3.0),
                                plate_radius,
                                1.0,
                                plate_tint_1,
                                plate_border,
                            );
                            let mut scratch = Scene::new([0.0; 4]);
                            let mut scratch_hits = Vec::new();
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
                                content.append_transformed(&scratch, (0.0, 0.0), 1.0);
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
                        if painted_y < list_bottom && painted_y + paint.height > list_top {
                            content.append_transformed(&scratch, (0.0, 0.0), 1.0);
                            push_clipped_hits(&mut hits, scratch_hits, viewport);
                        }
                        y += paint.height;
                    }
                    if index + 1 < rows.len() {
                        y += row_gap;
                    }
                }
            }
        }
    }

    // Scrollbar centered cleanly inside the right gutter, inset from the panel curves.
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
        let bar_w = look.dp(3.0).max(2.0);
        let min_x = panel_x + panel_w - pad + look.dp(2.0);
        let max_x = panel_x + panel_w - look.dp(3.0) - bar_w;
        let bar_x = (panel_x + panel_w - pad * 0.5 - bar_w * 0.5).clamp(min_x, max_x.max(min_x));
        chrome.round_rect(
            bar_x,
            track_top + travel * frac,
            bar_w,
            thumb_h,
            bar_w * 0.5,
            accent(theme),
        );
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
    if can_clear {
        let motion = state.control(&clear_hit);
        let scale = motion.scale();
        chrome.round_rect(
            clear_x + clear_w * (1.0 - scale) * 0.5,
            clear_cy - clear_h * scale * 0.5,
            clear_w * scale,
            clear_h * scale,
            clear_h * scale * 0.5,
            mix(chip_surface(theme), chip_ink(theme), motion.layer()),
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
        clear_x + clear_w * 0.5,
        text_vcenter(clear_cy, clear_size),
        clear_label,
        clear_size,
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
        history_has_more: list_content_needed > scroll + viewport_h + 0.5,
        max_scroll,
        popup_overflow: 0,
        popup_rects: Vec::new(),
        row_targets,
    }
}
