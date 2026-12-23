//! Notification controls for Configure System.
// SPDX-License-Identifier: LicenseRef-Unknown

use bwliss_shell::notify::{
    NotificationPrefs, KEY_DND_ALLOW_CRITICAL, KEY_DND_FULLSCREEN, KEY_DO_NOT_DISTURB,
    KEY_NOTIF_GROUPING, KEY_NOTIF_INLINE_REPLY, KEY_NOTIF_MAX_HISTORY, KEY_NOTIF_PROGRESS,
    KEY_NOTIF_SHOW_ICONS, KEY_NOTIF_SOUND, KEY_NOTIF_SOUND_URGENT_ONLY, KEY_NOTIF_TIMESTAMPS,
    KEY_QUIET_FROM, KEY_QUIET_HOURS, KEY_QUIET_TO, KEY_TOAST_BODY_LINES, KEY_TOAST_CRITICAL_STICKY,
    KEY_TOAST_ENABLED, KEY_TOAST_MAX_VISIBLE, KEY_TOAST_SHOW_ACTIONS, KEY_TOAST_SHOW_BODY,
    KEY_TOAST_TIMEOUT, KEY_TOAST_USE_APP_TIMEOUT, NOTIF_MAX_HISTORY_MAX, NOTIF_MAX_HISTORY_MIN,
    TOAST_BODY_LINES_MAX, TOAST_BODY_LINES_MIN, TOAST_MAX_VISIBLE_MAX, TOAST_MAX_VISIBLE_MIN,
    TOAST_TIMEOUT_MAX_SECS, TOAST_TIMEOUT_MIN_SECS,
};

use super::{
    overlay_for, paint_switch, FontFamily, Palette, Rect, Scene, SettingsAnim, SettingsHit,
    SettingsLayout, SettingsModel, TypeRole, SHAPE_L_INC,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationSetting {
    Popups,
    Count,
    Timeout,
    AppTimeout,
    Urgent,
    Body,
    BodyLines,
    Actions,
    DoNotDisturb,
    AllowCritical,
    DndFullscreen,
    QuietHours,
    QuietFrom,
    QuietTo,
    Sound,
    SoundUrgentOnly,
    Grouping,
    InlineReply,
    ShowIcons,
    Timestamps,
    Progress,
    History,
}

use NotificationSetting::*;

const ROWS: [NotificationSetting; 22] = [
    Popups,
    Count,
    Timeout,
    AppTimeout,
    Urgent,
    Body,
    BodyLines,
    Actions,
    DoNotDisturb,
    AllowCritical,
    DndFullscreen,
    QuietHours,
    QuietFrom,
    QuietTo,
    Sound,
    SoundUrgentOnly,
    Grouping,
    InlineReply,
    ShowIcons,
    Timestamps,
    Progress,
    History,
];

impl NotificationSetting {
    pub const ALL: [NotificationSetting; 22] = ROWS;

    pub fn key(self) -> &'static str {
        match self {
            Popups => KEY_TOAST_ENABLED,
            Count => KEY_TOAST_MAX_VISIBLE,
            Timeout => KEY_TOAST_TIMEOUT,
            AppTimeout => KEY_TOAST_USE_APP_TIMEOUT,
            Urgent => KEY_TOAST_CRITICAL_STICKY,
            Body => KEY_TOAST_SHOW_BODY,
            BodyLines => KEY_TOAST_BODY_LINES,
            Actions => KEY_TOAST_SHOW_ACTIONS,
            DoNotDisturb => KEY_DO_NOT_DISTURB,
            AllowCritical => KEY_DND_ALLOW_CRITICAL,
            DndFullscreen => KEY_DND_FULLSCREEN,
            QuietHours => KEY_QUIET_HOURS,
            QuietFrom => KEY_QUIET_FROM,
            QuietTo => KEY_QUIET_TO,
            Sound => KEY_NOTIF_SOUND,
            SoundUrgentOnly => KEY_NOTIF_SOUND_URGENT_ONLY,
            Grouping => KEY_NOTIF_GROUPING,
            InlineReply => KEY_NOTIF_INLINE_REPLY,
            ShowIcons => KEY_NOTIF_SHOW_ICONS,
            Timestamps => KEY_NOTIF_TIMESTAMPS,
            Progress => KEY_NOTIF_PROGRESS,
            History => KEY_NOTIF_MAX_HISTORY,
        }
    }

    pub fn range(self) -> Option<(u32, u32)> {
        match self {
            Count => Some((TOAST_MAX_VISIBLE_MIN as u32, TOAST_MAX_VISIBLE_MAX as u32)),
            Timeout => Some((TOAST_TIMEOUT_MIN_SECS, TOAST_TIMEOUT_MAX_SECS)),
            BodyLines => Some((TOAST_BODY_LINES_MIN as u32, TOAST_BODY_LINES_MAX as u32)),
            QuietFrom | QuietTo => Some((0, 24 * 60 - 1)),
            History => Some((NOTIF_MAX_HISTORY_MIN as u32, NOTIF_MAX_HISTORY_MAX as u32)),
            _ => None,
        }
    }

    fn step(self) -> u32 {
        match self {
            History => 10,
            QuietFrom | QuietTo => 15,
            _ => 1,
        }
    }

    fn copy(self) -> (&'static str, &'static str) {
        match self {
            Popups => (
                "Show popups",
                "Show incoming notifications above the desktop.",
            ),
            Count => ("How many at once", "Extra notifications wait in the list."),
            Timeout => ("How long one stays", "Default popup duration in seconds."),
            AppTimeout => (
                "Let applications set their own",
                "Use the duration requested by the application.",
            ),
            Urgent => (
                "Keep urgent ones up",
                "Urgent popups stay until you dismiss them.",
            ),
            Body => (
                "Show the message",
                "Include the message below the popup title.",
            ),
            BodyLines => ("Lines of message", "Maximum lines displayed in a popup."),
            Actions => ("Show buttons", "Show application actions on popups."),
            DoNotDisturb => (
                "Do not disturb",
                "Keep collecting notifications without showing popups.",
            ),
            AllowCritical => (
                "Let urgent ones through",
                "Critical notifications may still pop up while silenced.",
            ),
            DndFullscreen => (
                "Silence in fullscreen",
                "Hold popups back while a fullscreen window is active.",
            ),
            QuietHours => (
                "Quiet hours",
                "Automatically silence popups during a daily window.",
            ),
            QuietFrom => ("Quiet from", "Minutes after midnight when quiet starts."),
            QuietTo => ("Quiet until", "Minutes after midnight when quiet ends."),
            Sound => ("Play a sound", "Chime when a notification arrives."),
            SoundUrgentOnly => (
                "Only urgent sounds",
                "Skip the chime for low and normal priority notifications.",
            ),
            Grouping => (
                "Group by app",
                "Stack notifications from the same application together.",
            ),
            InlineReply => (
                "Inline replies",
                "Reply directly from a notification card when supported.",
            ),
            ShowIcons => (
                "Show app icons",
                "Show each application's icon in the card header.",
            ),
            Timestamps => (
                "Show timestamps",
                "Show a relative age beside the application name.",
            ),
            Progress => (
                "Show progress",
                "Draw the linear progress bar applications provide.",
            ),
            History => (
                "Notifications to keep",
                "Limit how many notifications are kept in the list.",
            ),
        }
    }

    fn enabled(self, model: &SettingsModel) -> bool {
        match self {
            Popups | DoNotDisturb | AllowCritical | DndFullscreen | QuietHours | History
            | Grouping | InlineReply | ShowIcons | Timestamps | Progress => true,
            QuietFrom | QuietTo => model.notification_value(QuietHours) != 0,
            SoundUrgentOnly => model.notification_value(Sound) != 0,
            BodyLines => {
                model.notification_value(Popups) != 0 && model.notification_value(Body) != 0
            }
            _ => model.notification_value(Popups) != 0,
        }
    }

    pub fn value(self, prefs: &NotificationPrefs) -> u32 {
        match self {
            Popups => u32::from(prefs.toast_enabled),
            Count => prefs.toast_max_visible as u32,
            Timeout => prefs.toast_timeout as u32,
            AppTimeout => u32::from(prefs.toast_use_app_timeout),
            Urgent => u32::from(prefs.toast_critical_sticky),
            Body => u32::from(prefs.toast_show_body),
            BodyLines => prefs.toast_body_lines as u32,
            Actions => u32::from(prefs.toast_show_actions),
            DoNotDisturb => u32::from(prefs.do_not_disturb),
            AllowCritical => u32::from(prefs.dnd_allow_critical),
            DndFullscreen => u32::from(prefs.dnd_fullscreen),
            QuietHours => u32::from(prefs.quiet_hours),
            QuietFrom => prefs.quiet_from as u32,
            QuietTo => prefs.quiet_to as u32,
            Sound => u32::from(prefs.notif_sound),
            SoundUrgentOnly => u32::from(prefs.notif_sound_urgent_only),
            Grouping => u32::from(prefs.notif_grouping),
            InlineReply => u32::from(prefs.notif_inline_reply),
            ShowIcons => u32::from(prefs.notif_show_icons),
            Timestamps => u32::from(prefs.notif_timestamps),
            Progress => u32::from(prefs.notif_progress),
            History => prefs.notif_max_history as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::paint::{settings_layout, SettingsPage};

    #[test]
    fn disabling_popups_keeps_history_controls_available() {
        let mut model = SettingsModel::new(String::new());
        model.page = SettingsPage::Notifications;
        model.notification_settings.toast_enabled = false;
        model.notification_settings.notif_max_history = 50;
        let layout = settings_layout(model.width, 1_200.0, model.page);
        let row_for = |setting| rows(&layout).find(|(key, _)| *key == setting).unwrap().1;

        let popup = row_for(Popups);
        assert_eq!(
            hit(&model, &layout, popup.cx(), popup.cy()),
            Some(SettingsHit::NotificationToggle(Popups))
        );
        let count = slider_bounds(row_for(Count));
        assert_eq!(hit(&model, &layout, count.cx(), count.cy()), None);
        let history = slider_bounds(row_for(History));
        assert_eq!(
            hit(&model, &layout, history.x, history.cy()),
            Some(SettingsHit::NotificationValue(History, 10))
        );
        let defaults = NotificationPrefs::default();
        assert_eq!(ShowIcons.value(&defaults), 1);
        assert_eq!(Timestamps.value(&defaults), 1);
        assert_eq!(Progress.value(&defaults), 1);
    }
}

fn rows(layout: &SettingsLayout) -> impl Iterator<Item = (NotificationSetting, Rect)> + '_ {
    let mut y = layout.pane.y + 138.0;
    ROWS.into_iter().map(move |setting| {
        if matches!(
            setting,
            DoNotDisturb | Sound | Grouping | ShowIcons | History
        ) {
            y += 44.0;
        }
        let h = if setting.range().is_some() {
            144.0
        } else {
            72.0
        };
        let row = Rect {
            x: layout.content_x,
            y,
            w: layout.content_w,
            h,
        };
        y += row.h + 4.0;
        (setting, row)
    })
}

fn slider_bounds(row: Rect) -> Rect {
    Rect {
        x: row.x + 16.0,
        y: row.bottom() - 58.0,
        w: (row.w - 32.0).max(1.0),
        h: 44.0,
    }
}

pub(super) fn hit(
    model: &SettingsModel,
    layout: &SettingsLayout,
    x: f32,
    y: f32,
) -> Option<SettingsHit> {
    let captured = match model.pressed {
        Some(SettingsHit::NotificationValue(setting, _)) => Some(setting),
        _ => None,
    };
    let (setting, row) = rows(layout).find(|(setting, row)| {
        setting.enabled(model) && captured.map_or_else(|| row.contains(x, y), |s| s == *setting)
    })?;
    if let Some((min, max)) = setting.range() {
        let track = slider_bounds(row);
        if captured.is_none() && !track.contains(x, y) {
            return None;
        }
        let step = setting.step();
        let t = crate::render::slider::fraction_at(track, 4., x);
        let steps = (max - min) / step;
        let value = min + (steps as f32 * t).round() as u32 * step;
        return Some(SettingsHit::NotificationValue(setting, value));
    }
    Some(SettingsHit::NotificationToggle(setting))
}

pub(super) fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    for (setting, row) in rows(layout) {
        let heading = match setting {
            Popups => Some("POPUPS"),
            DoNotDisturb => Some("QUIET AND FOCUS"),
            Sound => Some("SOUND"),
            Grouping => Some("BEHAVIOUR"),
            ShowIcons => Some("APPEARANCE"),
            History => Some("HISTORY"),
            _ => None,
        };
        if let Some(heading) = heading {
            scene.text(
                row.x + 16.0,
                row.y - 25.0,
                heading,
                palette.role_size(TypeRole::LabelLarge),
                TypeRole::LabelLarge.weight(),
                palette.primary,
                FontFamily::Sans,
            );
        }
        let enabled = setting.enabled(model);
        let value = match (&model.pressed, &model.hover) {
            (
                Some(SettingsHit::NotificationValue(pressed, _)),
                Some(SettingsHit::NotificationValue(hover, value)),
            ) if *pressed == setting && *hover == setting => *value,
            _ => model.notification_value(setting),
        };
        let (title, description) = setting.copy();
        scene.round_rect(
            row.x,
            row.y,
            row.w,
            row.h,
            SHAPE_L_INC,
            palette.with_blur(palette.container_high),
        );
        if let Some(overlay) = overlay_for(
            model,
            anim,
            &SettingsHit::NotificationToggle(setting),
            palette,
        ) {
            scene.round_rect(row.x, row.y, row.w, row.h, SHAPE_L_INC, overlay);
        }
        let title_ink = if enabled {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        scene.text(
            row.x + 16.0,
            row.y + 12.0,
            title,
            palette.role_size(TypeRole::BodyLarge),
            TypeRole::BodyLarge.weight(),
            title_ink,
            FontFamily::Sans,
        );
        let controls_w = if setting.range().is_some() {
            16.0
        } else {
            78.0
        };
        scene.paragraph(
            row.x + 16.0,
            row.y + 33.0,
            description,
            palette.role_size(TypeRole::BodySmall),
            TypeRole::BodySmall.weight(),
            palette.on_surface_variant,
            (row.w - controls_w - 16.0).max(40.0),
        );

        if let Some((min, max)) = setting.range() {
            let track = slider_bounds(row);
            let t = (value.clamp(min, max) - min) as f32 / (max - min) as f32;
            let label = match setting {
                Timeout => format!("{value} s"),
                QuietFrom | QuietTo => format!("{:02}:{:02}", value / 60, value % 60),
                _ => value.to_string(),
            };
            super::settings_slider(
                scene,
                palette,
                model,
                anim,
                setting.key(),
                track,
                t,
                (max - min) / setting.step(),
                &label,
                enabled,
            );
        } else {
            let switch = Rect {
                x: row.right() - 68.0,
                y: row.cy() - 16.0,
                w: 52.0,
                h: 32.0,
            };
            let on = if value != 0 { 1.0 } else { 0.0 };
            let pos = anim.toggle_pos(setting.key()).unwrap_or(on);
            paint_switch(
                scene,
                palette,
                switch,
                pos,
                if enabled { pos.clamp(0.0, 1.0) } else { 0.0 },
            );
        }
    }
}
