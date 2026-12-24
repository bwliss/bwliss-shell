// SPDX-License-Identifier: LicenseRef-Unknown

//! The Today page painter for the clock dialog.

use super::*;
use crate::render::icon_vcenter;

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
    let hero = Rect {
        x: vp.x,
        y: vp.y,
        w: hero_w,
        h: top_h,
    };
    let wcard = Rect {
        x: hero.right() + gap,
        y: vp.y,
        w: (vp.w - hero_w - gap).max(120.0),
        h: top_h,
    };
    let card_r = look.rad(28.0);
    let card_glass = look.glass_alpha.clamp(0.0, 1.0);

    scene.round_rect(
        hero.x,
        hero.y,
        hero.w,
        hero.h,
        card_r,
        rgba(theme.primary_container, card_glass),
    );
    let cookie_sz = look.dp(206.0).min(hero.w - look.dp(20.0));
    scene.material_shape_rotated(
        hero.cx() - cookie_sz * 0.5,
        hero.cy() - cookie_sz * 0.5 + look.dp(6.0),
        cookie_sz,
        cookie_sz,
        MaterialShape::Cookie12Sided,
        state.second_angle_deg(),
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
        let h12 = match now.hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{h12}")
    };
    let big_s = look.fs(74.0);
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
    scene.text_anchored_styled(
        hero.cx(),
        text_vcenter(hero.cy() + look.dp(82.0), look.fs(26.0)),
        format!("{:02}", now.second),
        look.fs(26.0),
        620,
        with_alpha(rgba(theme.on_primary_container, 1.0), 0.58),
        FontFamily::Sans,
        TextAnchor::Center,
        true,
        None,
    );
    {
        let greeting = match now.hour {
            0..=4 => "Still up?",
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            18..=21 => "Good evening",
            _ => "Good night",
        };
        let user = std::env::var("USER").unwrap_or_default();
        let greeting = if user.is_empty() {
            greeting.to_owned()
        } else {
            format!("{greeting}, {user}")
        };
        let greeting_w = greeting.chars().count() as f32 * look.fs(11.5) * 0.54;
        let pill_w = look.dp(44.0);
        let pill_h = look.dp(24.0);
        let row_w = greeting_w
            + if look.bar.clock_24h {
                0.0
            } else {
                pill_w + look.dp(6.0)
            };
        let row_x = hero.cx() - row_w * 0.5;
        if !look.bar.clock_24h {
            scene.round_rect(
                row_x,
                hero.bottom() - look.dp(40.0),
                pill_w,
                pill_h,
                pill_h * 0.5,
                with_alpha(rgba(theme.on_primary_container, 1.0), 0.12),
            );
            scene.text_anchored(
                row_x + pill_w * 0.5,
                text_vcenter(hero.bottom() - look.dp(40.0) + pill_h * 0.5, look.fs(11.5)),
                if now.hour >= 12 { "PM" } else { "AM" },
                look.fs(11.5),
                600,
                rgba(theme.on_primary_container, 1.0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        scene.text(
            row_x
                + if look.bar.clock_24h {
                    0.0
                } else {
                    pill_w + look.dp(6.0)
                },
            text_vcenter(hero.bottom() - look.dp(40.0) + pill_h * 0.5, look.fs(11.5)),
            greeting,
            look.fs(11.5),
            600,
            with_alpha(rgba(theme.on_primary_container, 1.0), 0.75),
            FontFamily::Sans,
        );
    }

    // Weather card.
    scene.round_rect(
        wcard.x,
        wcard.y,
        wcard.w,
        wcard.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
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
            icon_vcenter(by + badge * 0.5, look.dp(32.0)),
            icon,
            look.dp(32.0),
            400,
            rgba(theme.on_secondary_container, 1.0),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if let Some(text) = scene.texts.last_mut() {
            text.symbol_filled = true;
        }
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
        // Lucid ClockToday appends today's hi/lo to the condition.
        let label = if let Some(today) = w.days.first() {
            let (mx, mn) = if look.bar.units == "imperial" {
                (today.max_f, today.min_f)
            } else {
                (today.max_c, today.min_c)
            };
            let text = format!("{label} · {mx}° / {mn}°");
            let avail = wcard.right() - (bx + badge + look.dp(16.0)) - look.dp(22.0);
            if text.chars().count() as f32 * look.fs(14.0) * 0.56 <= avail {
                text
            } else {
                label.to_owned()
            }
        } else {
            label.to_owned()
        };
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
            (
                "wb_twilight",
                w.sunrise_minute.map_or("--:--".to_owned(), |m| {
                    format!("{:02}:{:02}", m / 60, m % 60)
                }),
            ),
            (
                "nights_stay",
                w.sunset_minute.map_or("--:--".to_owned(), |m| {
                    format!("{:02}:{:02}", m / 60, m % 60)
                }),
            ),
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
                icon_vcenter(chips_y + look.dp(14.0), look.dp(15.0)),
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
        // Forecast, following Lucid ClockToday: sampled next-hours
        // columns over a divider, then the next five days. Each block
        // paints only when the card has room for it.
        let imperial = look.bar.units == "imperial";
        let hours = w.sampled_hours();
        let days: Vec<_> = w.days.iter().skip(1).take(5).collect();
        let hourly_h = look.dp(11.0) + look.dp(4.0) + look.dp(26.0) + look.dp(4.0) + look.fs(15.0);
        let daily_h = look.dp(34.0);
        let mut cursor_y = chips_y + look.dp(28.0);
        let show_hourly = !hours.is_empty()
            && cursor_y + look.dp(14.0) + hourly_h <= wcard.bottom() - look.dp(16.0);
        if show_hourly {
            cursor_y += look.dp(14.0);
            let col_w = (wcard.w - look.dp(44.0)) / hours.len().max(1) as f32;
            for (i, h) in hours.iter().enumerate() {
                let cx = wcard.x + look.dp(22.0) + col_w * (i as f32 + 0.5);
                let label = if i == 0 {
                    "Now".to_owned()
                } else {
                    h.time
                        .split('T')
                        .nth(1)
                        .and_then(|t| t.split(':').next())
                        .and_then(|hh| hh.parse::<u16>().ok())
                        .map(|hour| {
                            format_clock_hm(hour as u8, 0, look.bar.clock_24h).replace(":00", "")
                        })
                        .unwrap_or_else(|| format!("+{}h", i * 3))
                };
                scene.text_anchored(
                    cx,
                    text_vcenter(cursor_y + look.dp(11.0) * 0.5, look.fs(11.0)),
                    label,
                    look.fs(11.0),
                    500,
                    if i == 0 {
                        rgba(theme.primary, 1.0)
                    } else {
                        rgba(theme.on_surface_variant, 1.0)
                    },
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                let (ico, _) = weather_icon_and_label(h.code, h.is_day);
                let icon_cy = cursor_y + look.dp(11.0) + look.dp(4.0) + look.dp(13.0);
                scene.text_anchored(
                    cx,
                    icon_vcenter(icon_cy, look.dp(26.0)),
                    ico,
                    look.dp(26.0),
                    400,
                    rgba(theme.primary, 1.0),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                if let Some(text) = scene.texts.last_mut() {
                    text.symbol_filled = true;
                }
                let temp = if imperial { h.temp_f } else { h.temp_c };
                scene.text_anchored(
                    cx,
                    text_vcenter(cursor_y + hourly_h - look.fs(15.0) * 0.5, look.fs(15.0)),
                    format!("{temp}°"),
                    look.fs(15.0),
                    600,
                    rgba(theme.on_surface, 1.0),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
            cursor_y += hourly_h;
        }
        let daily_lead = if show_hourly {
            look.dp(12.0) + look.dp(1.0) + look.dp(10.0)
        } else {
            look.dp(14.0)
        };
        let show_daily =
            !days.is_empty() && cursor_y + daily_lead + daily_h <= wcard.bottom() - look.dp(16.0);
        if show_daily {
            if show_hourly {
                scene.round_rect(
                    wcard.x + look.dp(22.0),
                    cursor_y + look.dp(12.0),
                    wcard.w - look.dp(44.0),
                    1.0,
                    0.5,
                    rgba(theme.outline_variant, 0.6),
                );
                cursor_y += look.dp(12.0) + look.dp(1.0) + look.dp(10.0);
            } else {
                cursor_y += look.dp(14.0);
            }
            const SHORT_WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            let col_w = (wcard.w - look.dp(44.0)) / 5.0;
            for (i, day) in days.iter().enumerate() {
                let x = wcard.x + look.dp(22.0) + col_w * i as f32;
                let mut parts = day.date.split('-');
                let mon0 = match (
                    parts.next().and_then(|s| s.parse::<i32>().ok()),
                    parts.next().and_then(|s| s.parse::<u8>().ok()),
                    parts.next().and_then(|s| s.parse::<u8>().ok()),
                ) {
                    (Some(y), Some(m), Some(d)) => weekday_mon0(y, m, d),
                    _ => (weekday_mon0(now.year, now.month, now.day) + (i as u8 + 1)) % 7,
                };
                let name = SHORT_WEEKDAYS[mon0 as usize % 7];
                let (mx, mn) = if imperial {
                    (day.max_f, day.min_f)
                } else {
                    (day.max_c, day.min_c)
                };
                let range = format!("{mx}° {mn}°");
                let text_w = [
                    name.chars().count() as f32 * look.fs(12.0) * 0.56,
                    range.chars().count() as f32 * look.fs(11.0) * 0.56,
                ]
                .into_iter()
                .fold(0.0f32, f32::max);
                scene.text(
                    x,
                    text_vcenter(cursor_y + look.dp(7.0), look.fs(12.0)),
                    name,
                    look.fs(12.0),
                    500,
                    rgba(theme.on_surface, 1.0),
                    FontFamily::Sans,
                );
                scene.text(
                    x,
                    text_vcenter(cursor_y + look.dp(22.0), look.fs(11.0)),
                    range,
                    look.fs(11.0),
                    450,
                    rgba(theme.on_surface_variant, 1.0),
                    FontFamily::Sans,
                );
                let (ico, _) = weather_icon_and_label(day.code, true);
                let icon_cx =
                    (x + text_w + look.dp(4.0) + look.dp(12.0)).min(x + col_w - look.dp(12.0));
                scene.text_anchored(
                    icon_cx,
                    icon_vcenter(cursor_y + daily_h * 0.5, look.dp(24.0)),
                    ico,
                    look.dp(24.0),
                    400,
                    rgba(theme.primary, 1.0),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                if let Some(text) = scene.texts.last_mut() {
                    text.symbol_filled = true;
                }
            }
        }
    } else {
        scene.text_anchored(
            wcard.cx(),
            icon_vcenter(wcard.cy() - look.dp(14.0), look.dp(34.0)),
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
    let strip = Rect {
        x: vp.x,
        y: hero.bottom() + gap,
        w: vp.w,
        h: next_h,
    };
    scene.round_rect(
        strip.x,
        strip.y,
        strip.w,
        strip.h,
        card_r,
        rgba(theme.surface_container_high, card_glass),
    );
    let upcoming = state
        .reminders
        .iter()
        .min_by_key(|r| (r.year, r.month, r.day, r.hour, r.minute));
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
        icon_vcenter(strip.cy(), look.dp(19.0)),
        if upcoming.is_some() {
            "notifications_active"
        } else {
            "event_available"
        },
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
            format!(
                "{} {} · {}",
                r.day,
                month_name(r.month),
                format_clock_hm(r.hour, r.minute, look.bar.clock_24h)
            ),
        )
    } else {
        (
            "Nothing coming up".to_owned(),
            "Add reminders from the Calendar tab".to_owned(),
        )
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
    scene.round_rect(
        btn.x,
        btn.y,
        btn.w,
        btn.h,
        look.dp(18.0),
        rgba(theme.secondary_container, 1.0),
    );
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
