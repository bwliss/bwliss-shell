// SPDX-License-Identifier: LicenseRef-Unknown

//! The Today page painter for the clock dialog.

use super::*;

#[allow(clippy::too_many_arguments)]
pub fn paint_today(
    scene: &mut Scene,
    hits: &mut Vec<(Rect, ClockHit)>,
    vp: Rect,
    state: &ClockDialogState,
    now: DateTime,
    weather: Option<&WeatherInfo>,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let gap = look.dp(12.0);
    let next_h = look.dp(62.0);
    let top_h = (vp.h - next_h - gap).max(160.0);
    let hero_w = look.dp(250.0).min(vp.w * 0.42);
    let hero = Rect { x: vp.x, y: vp.y, w: hero_w, h: top_h };
    let wcard = Rect {
        x: hero.right() + gap,
        y: vp.y,
        w: (vp.w - hero_w - gap).max(120.0),
        h: top_h,
    };
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.84, 0.96);

    scene.round_rect(hero.x, hero.y, hero.w, hero.h, card_r, rgba(theme.primary_container, card_glass));
    let cookie_sz = look.dp(206.0).min(hero.w - look.dp(20.0));
    scene.material_shape_rotated(
        hero.cx() - cookie_sz * 0.5,
        hero.cy() - cookie_sz * 0.5 + look.dp(6.0),
        cookie_sz,
        cookie_sz,
        MaterialShape::Cookie12Sided,
        f32::from(now.second) * 6.0,
        with_alpha(rgba(theme.on_primary_container, 1.0), 0.09),
    );
    let mon0 = weekday_mon0(now.year, now.month, now.day);
    scene.text(
        hero.x + look.dp(22.0),
        hero.y + look.dp(20.0),
        weekday_name(mon0),
        look.fs(15.0),
        600,
        rgba(theme.on_primary_container, 1.0),
        FontFamily::Display,
    );
    scene.text(
        hero.x + look.dp(22.0),
        hero.y + look.dp(40.0),
        format!("{} {}", now.day, month_name(now.month)),
        look.fs(13.0),
        450,
        with_alpha(rgba(theme.on_primary_container, 1.0), 0.75),
        FontFamily::Sans,
    );
    let hour_display = if look.bar.clock_24h {
        format!("{:02}", now.hour)
    } else {
        let h12 = match now.hour % 12 { 0 => 12, h => h };
        format!("{h12:02}")
    };
    let big_s = look.fs(68.0);
    scene.text_anchored(
        hero.cx(),
        text_vcenter(hero.cy() - look.dp(24.0), big_s),
        hour_display,
        big_s,
        620,
        rgba(theme.on_primary_container, 1.0),
        FontFamily::Display,
        TextAnchor::Center,
    );
    scene.text_anchored(
        hero.cx(),
        text_vcenter(hero.cy() + look.dp(34.0), big_s),
        format!("{:02}", now.minute),
        big_s,
        620,
        rgba(theme.primary, 1.0),
        FontFamily::Display,
        TextAnchor::Center,
    );
    scene.text_anchored(
        hero.cx(),
        text_vcenter(hero.cy() + look.dp(82.0), look.fs(22.0)),
        format!("{:02}", now.second),
        look.fs(22.0),
        600,
        with_alpha(rgba(theme.on_primary_container, 1.0), 0.58),
        FontFamily::Mono,
        TextAnchor::Center,
    );
    if !look.bar.clock_24h {
        let pill_w = look.dp(44.0);
        let pill_h = look.dp(24.0);
        scene.round_rect(
            hero.cx() - pill_w * 0.5,
            hero.bottom() - look.dp(40.0),
            pill_w,
            pill_h,
            pill_h * 0.5,
            with_alpha(rgba(theme.on_primary_container, 1.0), 0.12),
        );
        scene.text_anchored(
            hero.cx(),
            text_vcenter(hero.bottom() - look.dp(40.0) + pill_h * 0.5, look.fs(11.5)),
            if now.hour >= 12 { "PM" } else { "AM" },
            look.fs(11.5),
            600,
            rgba(theme.on_primary_container, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // Weather card.
    scene.round_rect(wcard.x, wcard.y, wcard.w, wcard.h, card_r, rgba(theme.surface_container_high, card_glass));
    if let Some(w) = weather {
        let (icon, label) = weather_icon_and_label(w.code, w.is_day);
        let badge = look.dp(64.0);
        let bx = wcard.x + look.dp(22.0);
        let by = wcard.y + look.dp(24.0);
        scene.material_shape_rotated(
            bx,
            by,
            badge,
            badge,
            MaterialShape::Sunny,
            8.0,
            rgba(theme.secondary_container, 1.0),
        );
        scene.text_anchored(
            bx + badge * 0.5,
            text_vcenter(by + badge * 0.5, look.dp(32.0)),
            icon,
            look.dp(32.0),
            400,
            rgba(theme.on_secondary_container, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let (temp, unit) = if look.bar.units == "imperial" {
            (w.temp_f, "°F")
        } else {
            (w.temp_c, "°C")
        };
        scene.text(
            bx + badge + look.dp(16.0),
            by + look.dp(4.0),
            format!("{temp}{unit}"),
            look.fs(32.0),
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Display,
        );
        scene.text(
            bx + badge + look.dp(16.0),
            by + look.dp(42.0),
            label,
            look.fs(14.0),
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        let chips_y = by + badge + look.dp(24.0);
        let mut cx = wcard.x + look.dp(22.0);
        let chip_data = [
            ("umbrella", format!("{}% rain", w.pop)),
            ("wb_twilight", w.sunrise_minute.map_or("--:--".to_owned(), |m| format!("{:02}:{:02}", m / 60, m % 60))),
            ("nights_stay", w.sunset_minute.map_or("--:--".to_owned(), |m| format!("{:02}:{:02}", m / 60, m % 60))),
        ];
        for (ico, text) in chip_data {
            let cw = look.dp(38.0) + text.chars().count() as f32 * look.fs(12.0) * 0.56;
            scene.round_rect(
                cx,
                chips_y,
                cw,
                look.dp(28.0),
                look.dp(14.0),
                rgba(theme.surface_container_highest, card_glass),
            );
            scene.text_anchored(
                cx + look.dp(14.0),
                text_vcenter(chips_y + look.dp(14.0), look.dp(15.0)),
                ico,
                look.dp(15.0),
                400,
                rgba(theme.primary, 1.0),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            scene.text(
                cx + look.dp(26.0),
                text_vcenter(chips_y + look.dp(14.0), look.fs(12.0)),
                text,
                look.fs(12.0),
                560,
                rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
            );
            cx += cw + look.dp(8.0);
        }
        scene.text(
            wcard.x + look.dp(22.0),
            wcard.bottom() - look.dp(42.0),
            if w.is_day { "Daylight · cached report" } else { "Night · cached report" },
            look.fs(12.5),
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
    } else {
        scene.text_anchored(
            wcard.cx(),
            text_vcenter(wcard.cy() - look.dp(14.0), look.dp(34.0)),
            "cloud_off",
            look.dp(34.0),
            400,
            rgba(theme.on_surface_variant, 0.7),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text_anchored(
            wcard.cx(),
            text_vcenter(wcard.cy() + look.dp(20.0), look.fs(14.0)),
            "No weather cache yet",
            look.fs(14.0),
            500,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    // Bottom upcoming reminder strip.
    let strip = Rect { x: vp.x, y: hero.bottom() + gap, w: vp.w, h: next_h };
    scene.round_rect(strip.x, strip.y, strip.w, strip.h, card_r, rgba(theme.surface_container_high, card_glass));
    let upcoming = state.reminders.iter().min_by_key(|r| (r.year, r.month, r.day, r.hour, r.minute));
    let badge_s = look.dp(38.0);
    let badge_x = strip.x + look.dp(14.0);
    let badge_y = strip.cy() - badge_s * 0.5;
    scene.material_shape(
        badge_x,
        badge_y,
        badge_s,
        badge_s,
        MaterialShape::Cookie9Sided,
        if upcoming.is_some() {
            rgba(theme.secondary_container, 1.0)
        } else {
            rgba(theme.surface_container_highest, 1.0)
        },
    );
    scene.text_anchored(
        badge_x + badge_s * 0.5,
        text_vcenter(strip.cy(), look.dp(19.0)),
        if upcoming.is_some() { "notifications_active" } else { "event_available" },
        look.dp(19.0),
        400,
        if upcoming.is_some() {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.on_surface_variant, 1.0)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let (title, sub) = if let Some(r) = upcoming {
        (
            r.title.clone(),
            format!("{} {} · {}", r.day, month_name(r.month), format_clock_hm(r.hour, r.minute, look.bar.clock_24h)),
        )
    } else {
        ("Nothing coming up".to_owned(), "Add reminders from the Calendar tab".to_owned())
    };
    scene.text(
        badge_x + badge_s + look.dp(12.0),
        text_vcenter(strip.cy() - look.dp(8.0), look.fs(14.0)),
        title,
        look.fs(14.0),
        600,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    scene.text(
        badge_x + badge_s + look.dp(12.0),
        text_vcenter(strip.cy() + look.dp(9.0), look.fs(12.0)),
        sub,
        look.fs(12.0),
        420,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    let btn = Rect {
        x: strip.right() - look.dp(116.0),
        y: strip.cy() - look.dp(18.0),
        w: look.dp(104.0),
        h: look.dp(36.0),
    };
    let btn_hit = ClockHit::NewReminderShortcut;
    scene.round_rect(btn.x, btn.y, btn.w, btn.h, look.dp(18.0), rgba(theme.secondary_container, 1.0));
    state_overlay(scene, btn, look.dp(18.0), theme, &btn_hit, state);
    scene.text_anchored(
        btn.cx(),
        text_vcenter(btn.cy(), look.fs(13.0)),
        "+ Reminder",
        look.fs(13.0),
        600,
        rgba(theme.on_secondary_container, 1.0),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    hits.push((btn, btn_hit));
}
