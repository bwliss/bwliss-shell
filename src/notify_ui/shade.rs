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

/// Measures the height of a collapsed group card and peek plates.
pub fn group_head_height(
    group: &ShadeGroup,
    prefs: &NotificationPrefs,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    icons: &HashMap<u32, Arc<IconAsset>>,
    thumbnails: &HashMap<u32, Arc<IconAsset>>,
    now_ms: u64,
    show_icons: bool,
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
        thumbnail: thumbnails.get(&first.id),
        ..CardOptions::default()
    };
    let paint = draw_card(
        &mut scratch,
        &mut hits,
        first,
        prefs,
        look.dp(14.0),
        look.dp(8.0),
        width,
        options,
        theme,
        look,
        icons,
        now_ms,
    );
    let _ = show_icons;
    let peek = if group.count() > 2 {
        look.dp(11.0)
    } else if group.count() > 1 {
        look.dp(6.0)
    } else {
        0.0
    };
    // Approximate height is independent of x/y, so subtract measurements.
    let height = paint.height + peek;
    (height, paint.height, group.count())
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
    let panel_w = look.dp(380.0).min(width - side * 2.0).max(220.0);
    let panel_x = width - side - panel_w;
    let max_h = (height - top - look.dp(12.0)).max(160.0);
    let panel_radius = look.rad(28.0).max(16.0);
    let header_h = look.dp(30.0);
    let count_h = look.dp(22.0);
    let footer_h = look.dp(34.0);
    let column_gap = look.dp(8.0);
    let title_size = look.fs(15.0).max(11.5);
    let list_w = (panel_w - pad * 2.0).max(100.0);

    let rows = build_rows(snapshot, prefs, state, now_ms);

    // Measure row heights first so the panel height hugs its content.
    let mut measured: Vec<(f32, Option<f32>)> = Vec::with_capacity(rows.len());
    let mut content_height = 0.0_f32;
    for (index, row) in rows.iter().enumerate() {
        match row {
            ShadeRow::Header(_) => {
                let h = look.dp(24.0);
                measured.push((h, None));
                content_height += h;
            }
            ShadeRow::Group(group) => {
                let mut group_h = 0.0;
                let mut heading_h = None;
                if group.expanded && group.count() > 1 {
                    let h = look.dp(28.0);
                    heading_h = Some(h);
                    group_h += h + GROUP_GAP;
                }
                let collapsed_stack = group.count() > 1 && !group.expanded;
                if collapsed_stack {
                    let (h, head, _) = group_head_height(
                        group,
                        prefs,
                        theme,
                        look,
                        list_w,
                        icons,
                        &state.thumbnails,
                        now_ms,
                        prefs.notif_show_icons,
                    );
                    // Store head height in the Option slot's low bits via a tuple hack:
                    let _ = head;
                    measured.push((h, Some(0.0)));
                    content_height += h + GROUP_GAP;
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
                            thumbnail: state.thumbnails.get(&item.id),
                            ..CardOptions::default()
                        };
                        let paint = draw_card(
                            &mut scratch,
                            &mut scratch_hits,
                            item,
                            prefs,
                            look.dp(14.0),
                            look.dp(8.0),
                            list_w,
                            options,
                            theme,
                            look,
                            icons,
                            now_ms,
                        );
                        if item_index > 0 {
                            group_h += GROUP_GAP;
                        }
                        group_h += paint.height;
                    }
                    if heading_h.is_some() {
                        // Heading was added above with a gap; card loop adds gap
                        // between items only.
                        let _ = index;
                    }
                    measured.push((group_h, heading_h));
                    content_height += group_h + GROUP_GAP;
                }
            }
        }
    }
    let chrome_h = pad * 2.0 + header_h + count_h + footer_h + column_gap * 3.0;
    let max_list_h = (max_h - chrome_h).max(look.dp(40.0));
    let empty_h = if rows.is_empty() { look.dp(132.0) } else { 0.0 };
    let list_content_needed = if rows.is_empty() {
        empty_h
    } else {
        content_height + look.dp(6.0)
    };
    let desired_viewport_h = list_content_needed.min(max_list_h);
    let panel_h = (chrome_h + desired_viewport_h).min(max_h);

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
    chrome.text(
        panel_x + pad,
        header_y + (look.dp(28.0) - title_size * 1.22) * 0.5,
        "Notifications",
        title_size,
        600,
        text_primary(theme),
        FontFamily::Sans,
    );

    let button_h = look.dp(26.0).max(22.0);
    let button_y = header_y + (header_h - button_h) * 0.5;
    let settings_x = panel_x + panel_w - pad - button_h;
    let dnd_x = settings_x - look.dp(2.0) - button_h;
    let draw_ghost = |scene: &mut Scene,
                      cx: f32,
                      cy: f32,
                      icon: &str,
                      active: bool,
                      hovered: bool,
                      pressed: bool| {
        if active {
            scene.circle(cx, cy, button_h * 0.5, accent(theme));
        } else if hovered || pressed {
            scene.circle(
                cx,
                cy,
                button_h * 0.5,
                state_layer(text_primary(theme), if pressed { 0.12 } else { 0.07 }),
            );
        }
        scene.text_anchored(
            cx,
            cy - look.dp(17.0) * 0.61,
            icon,
            look.dp(17.0).max(13.0),
            400,
            if active {
                on_accent(theme)
            } else {
                text_secondary(theme)
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
    };
    let dnd_hit = NotifyHit::ToggleDnd;
    draw_ghost(
        &mut chrome,
        dnd_x + button_h * 0.5,
        button_y + button_h * 0.5,
        "bedtime",
        snapshot.dnd,
        state.hover.as_ref() == Some(&dnd_hit),
        state.pressed.as_ref() == Some(&dnd_hit),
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
        button_y + button_h * 0.5,
        "settings",
        false,
        state.hover.as_ref() == Some(&settings_hit),
        state.pressed.as_ref() == Some(&settings_hit),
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

    let count_y = header_y + header_h + column_gap;
    let count_size = look.fs(11.0).max(9.0);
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
    chrome.text(
        panel_x + pad,
        count_y + (count_h - count_size * 1.22) * 0.5,
        count_text,
        count_size,
        430,
        if snapshot.dnd || quiet_now {
            accent(theme)
        } else {
            text_secondary(theme)
        },
        FontFamily::Sans,
    );
    if prefs.notif_grouping && !rows.is_empty() {
        let expand_all_hit = NotifyHit::ExpandAll;
        let label = "Expand all";
        let label_size = look.fs(11.0).max(9.0);
        let text_w = label.chars().count() as f32 * label_size * 0.58;
        let pill_w = text_w + look.dp(20.0);
        let pill_h = look.dp(24.0);
        let pill_x = panel_x + panel_w - pad - pill_w;
        let pill_y = count_y + (count_h - pill_h) * 0.5;
        let hover = state.hover.as_ref() == Some(&expand_all_hit);
        let pressed = state.pressed.as_ref() == Some(&expand_all_hit);
        if hover || pressed {
            chrome.round_rect(
                pill_x,
                pill_y,
                pill_w,
                pill_h,
                pill_h * 0.5,
                state_layer(text_secondary(theme), if pressed { 0.14 } else { 0.08 }),
            );
        }
        chrome.text_anchored(
            pill_x + pill_w * 0.5,
            pill_y + (pill_h - label_size * 1.22) * 0.5,
            label,
            label_size,
            650,
            text_secondary(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        hits.push((
            HitBox {
                x: pill_x,
                y: pill_y,
                w: pill_w,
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

    if rows.is_empty() {
        let cx = panel_x + panel_w * 0.5;
        let cy = list_top + viewport_h * 0.5;
        content.text_anchored(
            cx,
            cy - look.dp(34.0),
            "done_all",
            look.dp(34.0),
            400,
            text_dim(theme),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        content.text_anchored(
            cx,
            cy + look.dp(2.0),
            "You're all caught up",
            look.fs(12.0).max(9.5),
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
        content.text_anchored(
            cx,
            cy + look.dp(22.0),
            sub,
            look.fs(10.0).max(8.5),
            430,
            text_dim(theme),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    } else {
        let card_x = panel_x + pad;
        for (index, row) in rows.iter().enumerate() {
            match row {
                ShadeRow::Header(section) => {
                    let h = look.dp(24.0);
                    if y + h > list_top && y < list_bottom {
                        content.text(
                            card_x + look.dp(4.0),
                            y + h - look.dp(4.0) - look.fs(10.0) * 1.22,
                            SECTION_NAMES[(*section).min(3)],
                            look.fs(10.0).max(8.5),
                            600,
                            text_dim(theme),
                            FontFamily::Sans,
                        );
                    }
                    y += h;
                }
                ShadeRow::Group(group) => {
                    let expanded = group.expanded && group.count() > 1;
                    if expanded {
                        let heading_h = look.dp(28.0);
                        if y + heading_h > list_top && y < list_bottom {
                            let avatar = look.dp(20.0);
                            let first = group.items.first();
                            if prefs.notif_show_icons {
                                if let Some(asset) = first.and_then(|item| icons.get(&item.id)) {
                                    content.image_rounded(
                                        card_x + look.dp(4.0),
                                        y + (heading_h - avatar) * 0.5,
                                        avatar,
                                        avatar,
                                        avatar * 0.5,
                                        Arc::clone(asset),
                                        1.0,
                                    );
                                } else {
                                    content.circle(
                                        card_x + look.dp(4.0) + avatar * 0.5,
                                        y + heading_h * 0.5,
                                        avatar * 0.5,
                                        rgba(theme.surface_container_highest, 0.95),
                                    );
                                }
                            }
                            let name_x = card_x
                                + look.dp(4.0)
                                + if prefs.notif_show_icons {
                                    avatar + look.dp(8.0)
                                } else {
                                    0.0
                                };
                            content.text(
                                name_x,
                                y + (heading_h - look.fs(11.0) * 1.22) * 0.5,
                                group.app_name.clone(),
                                look.fs(11.0).max(9.0),
                                600,
                                text_primary(theme),
                                FontFamily::Sans,
                            );
                            // Collapse ghost button on the right.
                            let collapse_hit = NotifyHit::ToggleGroup(group.key.clone());
                            let ghost_size = look.dp(22.0);
                            let ghost_x = card_x + list_w - ghost_size;
                            let ghost_y = y + (heading_h - ghost_size) * 0.5;
                            if state.hover.as_ref() == Some(&collapse_hit) {
                                content.circle(
                                    ghost_x + ghost_size * 0.5,
                                    ghost_y + ghost_size * 0.5,
                                    ghost_size * 0.5,
                                    state_layer(text_primary(theme), 0.07),
                                );
                            }
                            content.text_anchored(
                                ghost_x + ghost_size * 0.5,
                                ghost_y + (ghost_size - look.dp(15.0)) * 0.5,
                                "expand_less",
                                look.dp(15.0).max(12.0),
                                400,
                                text_secondary(theme),
                                FontFamily::Icons,
                                TextAnchor::Center,
                            );
                            if viewport
                                .contains(ghost_x + ghost_size * 0.5, ghost_y + ghost_size * 0.5)
                            {
                                hits.push((
                                    HitBox {
                                        x: ghost_x,
                                        y: ghost_y,
                                        w: ghost_size,
                                        h: ghost_size,
                                    },
                                    collapse_hit,
                                ));
                            }
                            // Clear text button.
                            let clear_hit = NotifyHit::ClearGroup(group.key.clone());
                            let clear_label = "Clear";
                            let clear_size = look.fs(11.0).max(9.0);
                            let clear_w = clear_label.chars().count() as f32 * clear_size * 0.58
                                + look.dp(20.0);
                            let clear_x = ghost_x - look.dp(2.0) - clear_w;
                            if state.hover.as_ref() == Some(&clear_hit) {
                                content.round_rect(
                                    clear_x,
                                    ghost_y,
                                    clear_w,
                                    ghost_size,
                                    ghost_size * 0.5,
                                    state_layer(text_secondary(theme), 0.08),
                                );
                            }
                            content.text_anchored(
                                clear_x + clear_w * 0.5,
                                ghost_y + (ghost_size - clear_size * 1.22) * 0.5,
                                clear_label,
                                clear_size,
                                650,
                                text_secondary(theme),
                                FontFamily::Sans,
                                TextAnchor::Center,
                            );
                            if viewport
                                .contains(clear_x + clear_w * 0.5, ghost_y + ghost_size * 0.5)
                            {
                                hits.push((
                                    HitBox {
                                        x: clear_x,
                                        y: ghost_y,
                                        w: clear_w,
                                        h: ghost_size,
                                    },
                                    clear_hit,
                                ));
                            }
                        }
                        y += heading_h + GROUP_GAP;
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
                                hover: state.hover.as_ref(),
                                pressed: state.pressed.as_ref(),
                                inline_reply: prefs.notif_inline_reply,
                                reply_open: state.reply_open == Some(item.id),
                                reply_text: &state.reply_text,
                                thumbnail: state.thumbnails.get(&item.id),
                                ..CardOptions::default()
                            };
                            let paint = draw_card(
                                &mut scratch,
                                &mut scratch_hits,
                                item,
                                prefs,
                                card_x,
                                y,
                                list_w,
                                options,
                                theme,
                                look,
                                icons,
                                now_ms,
                            );
                            let card_box = HitBox {
                                x: card_x,
                                y,
                                w: list_w,
                                h: paint.height,
                            };
                            if card_box.intersects_x(viewport) || card_box.y < list_bottom {
                                if let Some(clipped) = card_box.intersect(viewport) {
                                    if clipped.h > 0.0 {
                                        content.append_transformed(&scratch, (0.0, 0.0), 1.0);
                                        hits.extend(scratch_hits);
                                    }
                                }
                            }
                            y += paint.height;
                            if item_index + 1 < group.items.len() {
                                y += GROUP_GAP;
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
                            &state.thumbnails,
                            now_ms,
                            prefs.notif_show_icons,
                        );
                        let card_box = HitBox {
                            x: card_x,
                            y,
                            w: list_w,
                            h: head_h,
                        };
                        if card_box.y < list_bottom && card_box.y + head_h > list_top {
                            let plate_radius = look.rad(22.0).max(12.0);
                            if count > 2 {
                                content.round_rect(
                                    card_x + look.dp(14.0),
                                    y,
                                    (list_w - look.dp(28.0)).max(0.0),
                                    head_h + look.dp(11.0),
                                    plate_radius,
                                    mix(card_surface(theme, look, true), text_primary(theme), 0.05),
                                );
                            }
                            content.round_rect(
                                card_x + look.dp(7.0),
                                y,
                                (list_w - look.dp(14.0)).max(0.0),
                                head_h + look.dp(6.0),
                                plate_radius,
                                mix(card_surface(theme, look, true), text_primary(theme), 0.025),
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
                                inline_reply: prefs.notif_inline_reply,
                                reply_text: &state.reply_text,
                                thumbnail: None,
                                ..CardOptions::default()
                            };
                            if let Some(first) = group.items.first() {
                                draw_card(
                                    &mut scratch,
                                    &mut scratch_hits,
                                    first,
                                    prefs,
                                    card_x,
                                    y,
                                    list_w,
                                    options,
                                    theme,
                                    look,
                                    icons,
                                    now_ms,
                                );
                                content.append_transformed(&scratch, (0.0, 0.0), 1.0);
                                hits.extend(
                                    scratch_hits
                                        .into_iter()
                                        .filter(|(rect, _)| rect.intersects_x(viewport)),
                                );
                            }
                        }
                        let peek = if count > 2 { look.dp(11.0) } else { look.dp(6.0) };
                        y += group_h.max(head_h + peek);
                    } else {
                        let card_h = measured.get(index).map_or(0.0, |(height, _)| *height);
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
                            inline_reply: prefs.notif_inline_reply,
                            reply_open: group
                                .items
                                .first()
                                .is_some_and(|item| state.reply_open == Some(item.id)),
                            reply_text: &state.reply_text,
                            thumbnail: group
                                .items
                                .first()
                                .and_then(|item| state.thumbnails.get(&item.id)),
                            ..CardOptions::default()
                        };
                        let Some(first) = group.items.first() else {
                            continue;
                        };
                        let paint = draw_card(
                            &mut scratch,
                            &mut scratch_hits,
                            first,
                            prefs,
                            card_x,
                            y,
                            list_w,
                            options,
                            theme,
                            look,
                            icons,
                            now_ms,
                        );
                        let _ = card_h;
                        let card_box = HitBox {
                            x: card_x,
                            y,
                            w: list_w,
                            h: paint.height,
                        };
                        if card_box.y < list_bottom && card_box.y + paint.height > list_top {
                            content.append_transformed(&scratch, (0.0, 0.0), 1.0);
                            hits.extend(scratch_hits);
                        }
                        y += paint.height;
                    }
                    y += GROUP_GAP;
                }
            }
        }
    }

    // Scrollbar in the gutter beside the list.
    if list_content_needed > viewport_h + 0.5 && viewport_h > 1.0 {
        let thumb_h = (viewport_h * viewport_h / list_content_needed).max(look.dp(20.0));
        let travel = (viewport_h - thumb_h).max(0.0);
        let frac = if max_scroll > 0.0 {
            (scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_w = look.dp(3.0).max(2.0);
        let bar_x = panel_x + panel_w - look.dp(5.0) - bar_w;
        chrome.round_rect(
            bar_x,
            list_top + travel * frac,
            bar_w,
            thumb_h,
            bar_w * 0.5,
            accent(theme),
        );
    }

    // Footer separator and Clear all.
    chrome.round_rect(
        panel_x + pad,
        footer_y,
        panel_w - pad * 2.0,
        1.0,
        0.0,
        color_alpha(rgba(theme.outline, 1.0), 0.5),
    );
    let clear_label = "Clear all";
    let clear_size = look.fs(11.0).max(9.0);
    let clear_w =
        (clear_label.chars().count() as f32 * clear_size * 0.58 + look.dp(20.0)).max(look.dp(58.0));
    let clear_h = look.dp(26.0);
    let clear_x = panel_x + panel_w - pad - clear_w;
    let clear_y = footer_y + (footer_h - clear_h) * 0.5;
    let can_clear = !snapshot.history.is_empty();
    let clear_hit = NotifyHit::ClearAll;
    if can_clear {
        let hover = state.hover.as_ref() == Some(&clear_hit);
        let pressed = state.pressed.as_ref() == Some(&clear_hit);
        if hover || pressed {
            chrome.round_rect(
                clear_x,
                clear_y,
                clear_w,
                clear_h,
                clear_h * 0.5,
                state_layer(text_secondary(theme), if pressed { 0.14 } else { 0.08 }),
            );
        }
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
        clear_y + (clear_h - clear_size * 1.22) * 0.5,
        clear_label,
        clear_size,
        650,
        if can_clear {
            text_secondary(theme)
        } else {
            state_layer(text_secondary(theme), 0.38)
        },
        FontFamily::Sans,
        TextAnchor::Center,
    );

    // Flattened scene for entry/exit frames and tests.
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
        content_clip: Some(HitBox {
            x: panel_x,
            y: list_top,
            w: panel_w,
            h: viewport_h,
        }),
        hits,
        history_area: Some(HitBox {
            x: panel_x,
            y: list_top,
            w: panel_w,
            h: viewport_h,
        }),
        history_has_more: list_content_needed > scroll + viewport_h + 0.5,
        max_scroll,
        popup_overflow: 0,
        popup_rects: Vec::new(),
    }
}
