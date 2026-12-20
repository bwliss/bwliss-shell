// SPDX-License-Identifier: LicenseRef-Unknown
//! Weather, network stats and agenda subview painting.

use super::*;
use super::super::{NetworkStats, capped_text, text_width};
use super::controls::paint_button;

pub fn paint_weather_block(
    scene: &mut Scene,
    model: &ControlCentreModel,
    area: Rect,
    theme: &ThemePalette,
    look: &LookConfig,
    metric: bool,
) {
    let Some(report) = model.weather.as_ref() else {
        let color = rgba(theme.on_surface_variant, 0.82);
        draw_icon(
            scene,
            rect(area.x, area.cy() - look.dp(14.0), look.dp(28.0), look.dp(28.0)),
            "partly_cloudy_day",
            look.dp(22.0),
            color,
        );
        scene.text(
            area.x + look.dp(38.0),
            text_vcenter(area.cy(), look.fs(12.0).max(10.0)),
            if model.weather_error.is_some() {
                "No forecast yet"
            } else {
                "Looking outside"
            },
            look.fs(12.0).max(10.0),
            500,
            color,
            FontFamily::Sans,
        );
        return;
    };
    let temp_size = look.fs(22.0).max(15.0);
    let desc_size = look.fs(10.5).max(8.5);
    let temp_text = WeatherReport::temp_text(report.temp_c, report.temp_f, metric);
    let desc = format!(
        "{}{}",
        WeatherReport::desc_for_code(report.code),
        if report.place.trim().is_empty() {
            String::new()
        } else {
            format!(" · {}", report.place.trim())
        }
    );
    scene.text(
        area.x + look.dp(4.0),
        area.cy() - line_height(temp_size) * 0.85,
        temp_text,
        temp_size,
        650,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    scene.text(
        area.x + look.dp(4.0),
        area.cy() + look.dp(4.0),
        capped_text(&desc, area.w - look.dp(10.0), desc_size),
        desc_size,
        450,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    if let Some(high_low) = report.high_low_text(metric) {
        let size = look.fs(10.0).max(8.0);
        scene.text_anchored(
            area.right() - look.dp(4.0),
            area.cy() - line_height(size) * 0.5,
            high_low,
            size,
            550,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::End,
        );
    }
    draw_icon(
        scene,
        rect(area.right() - look.dp(42.0), area.y, look.dp(28.0), look.dp(28.0)),
        report.glyph(),
        look.dp(22.0),
        rgba(theme.primary, 1.0),
    );
}

pub fn paint_weather_view(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let sub = &layout.subview;
    let card = sub.body;
    let card_h = look.dp(78.0).max(64.0).min(card.h);
    scene.round_rect(
        card.x,
        card.y,
        card.w,
        card_h,
        look.rad(18.0).max(12.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.88),
    );
    paint_weather_block(
        scene,
        model,
        rect(
            card.x + look.dp(12.0),
            card.y + look.dp(8.0),
            card.w - look.dp(24.0),
            card_h - look.dp(16.0),
        ),
        theme,
        look,
        look.units_is_metric(),
    );
    let Some(report) = model.weather.as_ref() else {
        return;
    };
    let mut y = card.y + card_h + look.dp(6.0);
    if !report.hours.is_empty() {
        let count = report.hours.len().min(6);
        let cell_w = card.w / count.max(1) as f32;
        let size = look.fs(9.5).max(8.0);
        for (i, hour) in report.hours.iter().take(count).enumerate() {
            let cx = card.x + i as f32 * cell_w + cell_w * 0.5;
            scene.text_anchored(
                cx,
                y,
                capped_text(&hour.label, cell_w, size),
                size,
                500,
                rgba(theme.on_surface_variant, 1.0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            draw_icon(
                scene,
                rect(
                    cx - look.dp(10.0),
                    y + line_height(size) + 2.0,
                    look.dp(20.0),
                    look.dp(20.0),
                ),
                WeatherReport::icon_for_code(hour.code, hour.is_day),
                look.dp(18.0),
                rgba(theme.primary, 1.0),
            );
            scene.text_anchored(
                cx,
                y + line_height(size) + look.dp(24.0),
                WeatherReport::temp_text(hour.temp_c, hour.temp_f, look.units_is_metric()),
                look.fs(11.0).max(9.0),
                600,
                rgba(theme.on_surface, 1.0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        y += look.dp(72.0).max(56.0);
    }
    let day_size = look.fs(10.5).max(8.5);
    for day in report.days.iter().take(4) {
        scene.text(
            card.x + look.dp(8.0),
            y,
            day.label.clone(),
            day_size,
            500,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        draw_icon(
            scene,
            rect(
                card.x + card.w * 0.5 - look.dp(10.0),
                y + 1.0,
                look.dp(20.0),
                look.dp(20.0),
            ),
            WeatherReport::icon_for_code(day.code, true),
            look.dp(16.0),
            rgba(theme.primary, 1.0),
        );
        scene.text_anchored(
            card.right() - look.dp(8.0),
            y,
            format!(
                "{} / {}",
                WeatherReport::temp_text(day.high_c, day.high_f, look.units_is_metric()),
                WeatherReport::temp_text(day.low_c, day.low_f, look.units_is_metric())
            ),
            day_size,
            550,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
            TextAnchor::End,
        );
        y += look.dp(28.0);
    }
}

pub fn paint_network_stats(
    scene: &mut Scene,
    model: &ControlCentreModel,
    area: Rect,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let stats = model.network_stats.as_ref();
    let down = stats.map_or(0, |s| s.down_bps);
    let up = stats.map_or(0, |s| s.up_bps);
    let label_size = look.fs(10.0).max(8.0);
    let value_size = look.fs(13.0).max(10.0);
    draw_icon(
        scene,
        rect(area.x + 2.0, area.y + 2.0, look.dp(16.0), look.dp(16.0)),
        "arrow_downward",
        look.dp(14.0),
        rgba(theme.primary, 1.0),
    );
    scene.text(
        area.x + look.dp(22.0),
        area.y,
        "Down",
        label_size,
        500,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    scene.text(
        area.x + look.dp(22.0),
        area.y + line_height(label_size),
        NetworkStats::format_rate(down),
        value_size,
        640,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    let second_x = area.x + area.w * 0.5;
    draw_icon(
        scene,
        rect(second_x, area.y + 2.0, look.dp(16.0), look.dp(16.0)),
        "arrow_upward",
        look.dp(14.0),
        rgba(theme.tertiary, 1.0),
    );
    scene.text(
        second_x + look.dp(20.0),
        area.y,
        "Up",
        label_size,
        500,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    scene.text(
        second_x + look.dp(20.0),
        area.y + line_height(label_size),
        NetworkStats::format_rate(up),
        value_size,
        640,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    let spark_top = area.y + line_height(label_size) + line_height(value_size) + look.dp(6.0);
    let spark_h = (area.bottom() - spark_top).max(10.0);
    let spark_bottom = spark_top + spark_h;
    // CcNetwork's graph look draws both rates as curves on one shared
    // scale (down filled under its line, up as a line), peaking at 1.15x
    // the busiest sample with a 64KiB/s floor.
    let down_history: &[u64] = stats.map(|s| s.down_history.as_slice()).unwrap_or(&[]);
    let up_history: &[u64] = stats.map(|s| s.up_history.as_slice()).unwrap_or(&[]);
    fn recent64(history: &[u64]) -> &[u64] {
        let start = history.len().saturating_sub(64);
        &history[start..]
    }
    let peak = down_history
        .iter()
        .chain(up_history.iter())
        .copied()
        .max()
        .unwrap_or(0) as f32;
    let peak = (peak * 1.15).max(65536.0);
    let sample_at = |history: &[u64], t: f32| -> f32 {
        if history.is_empty() {
            return 0.0;
        }
        if history.len() == 1 {
            return history[0] as f32;
        }
        let pos = t.clamp(0.0, 1.0) * (history.len() - 1) as f32;
        let lo = pos.floor() as usize;
        let hi = (lo + 1).min(history.len() - 1);
        let frac = pos - lo as f32;
        history[lo] as f32 * (1.0 - frac) + history[hi] as f32 * frac
    };
    for (history, color, filled) in [
        (recent64(down_history), rgba(theme.primary, 0.9), true),
        (recent64(up_history), rgba(theme.tertiary, 0.9), false),
    ] {
        if history.is_empty() {
            scene.round_rect(
                area.x,
                spark_bottom - 1.0,
                area.w,
                1.0,
                0.5,
                color_alpha(color, 0.35),
            );
            continue;
        }
        let step = look.dp(2.0).max(1.5);
        let mut x = area.x;
        while x < area.right() {
            let t = ((x - area.x) / area.w.max(1.0)).clamp(0.0, 1.0);
            let v = (sample_at(history, t) / peak).clamp(0.0, 1.0);
            let y = spark_bottom - v * spark_h;
            if filled && spark_bottom - y > step {
                scene.round_rect(
                    x,
                    y,
                    step,
                    spark_bottom - y,
                    0.0,
                    color_alpha(color, 0.16),
                );
            }
            scene.round_rect(x, y - step * 0.5, step, step, step * 0.5, color);
            x += step;
        }
    }
    // The interface name rides along in the wide network view only; in a
    // half-width block it would collide with the Up rate.
    if area.w >= look.dp(300.0).max(200.0) {
        if let Some(interface) = stats
            .map(|s| s.interface.trim())
            .filter(|s| !s.is_empty())
        {
            scene.text_anchored(
                area.right(),
                area.y,
                interface,
                look.fs(9.5).max(8.0),
                500,
                rgba(theme.on_surface_variant, 0.85),
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
    }
}

pub fn paint_network_view(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let sub = &layout.subview;
    let stats_rect = sub.body;
    scene.round_rect(
        stats_rect.x,
        stats_rect.y,
        stats_rect.w,
        stats_rect.h,
        look.rad(18.0).max(12.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.88),
    );
    paint_network_stats(
        scene,
        model,
        rect(
            stats_rect.x + look.dp(12.0),
            stats_rect.y + look.dp(10.0),
            stats_rect.w - look.dp(24.0),
            stats_rect.h - look.dp(20.0),
        ),
        theme,
        look,
    );
    if let Some(row) = sub.rows.first() {
        let target = ControlCentreTarget::OpenView(ControlCentreView::Wifi);
        paint_button(
            scene,
            row.primary,
            "Wi-Fi",
            Some("chevron_right"),
            model,
            &target,
            theme,
            look,
        );
    }
}

pub fn paint_agenda_block(
    scene: &mut Scene,
    model: &ControlCentreModel,
    area: Rect,
    theme: &ThemePalette,
    look: &LookConfig,
    compact: bool,
) {
    let label_size = look.fs(10.5).max(8.5);
    scene.text(
        area.x,
        area.y,
        "Up next",
        label_size,
        500,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    let head_h = look.dp(22.0).max(16.0);
    let row_h = if compact {
        look.dp(38.0).max(30.0)
    } else {
        look.dp(44.0).max(36.0)
    };
    let row_gap = look.dp(4.0).max(2.0);
    if model.agenda.is_empty() {
        let badge = look.dp(28.0).max(22.0);
        let y = area.y + head_h;
        scene.circle(
            area.x + badge * 0.5,
            y + row_h * 0.5,
            badge * 0.5,
            color_alpha(rgba(theme.on_surface, 1.0), 0.08),
        );
        draw_icon(
            scene,
            rect(area.x, y + row_h * 0.5 - badge * 0.5, badge, badge),
            "event_available",
            look.dp(16.0),
            rgba(theme.on_surface_variant, 1.0),
        );
        scene.text(
            area.x + badge + look.dp(10.0),
            y + row_h * 0.5 - line_height(look.fs(10.5).max(8.5)),
            "Nothing coming up",
            look.fs(10.5).max(8.5),
            550,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text(
            area.x + badge + look.dp(10.0),
            y + row_h * 0.5 + 1.0,
            capped_text(
                "Reminders set in the clock show here",
                area.w - badge - look.dp(10.0),
                look.fs(9.0).max(7.5),
            ),
            look.fs(9.0).max(7.5),
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        return;
    }
    for (i, entry) in model
        .agenda
        .iter()
        .take(if compact { 1 } else { 5 })
        .enumerate()
    {
        let y = area.y + head_h + i as f32 * (row_h + row_gap);
        let badge = if compact {
            look.dp(34.0).max(26.0)
        } else {
            look.dp(28.0).max(22.0)
        };
        scene.round_rect(
            area.x,
            y + row_h * 0.5 - badge * 0.5,
            badge,
            badge,
            if entry.live {
                look.rad(10.0).max(6.0)
            } else {
                badge * 0.5
            },
            if entry.live {
                rgba(theme.tertiary_container, 1.0)
            } else {
                rgba(theme.secondary_container, 1.0)
            },
        );
        draw_icon(
            scene,
            rect(area.x, y + row_h * 0.5 - badge * 0.5, badge, badge),
            if entry.icon.trim().is_empty() {
                "event"
            } else {
                &entry.icon
            },
            look.dp(16.0),
            if entry.live {
                rgba(theme.on_tertiary_container, 1.0)
            } else {
                rgba(theme.on_secondary_container, 1.0)
            },
        );
        let text_x = area.x + badge + look.dp(10.0);
        let when_size = look.fs(10.5).max(8.5);
        let when_w = text_width(&entry.when, when_size);
        let text_w = (area.right() - when_w - look.dp(6.0) - text_x).max(20.0);
        let title_size = look.fs(11.0).max(9.0);
        scene.text(
            text_x,
            y + row_h * 0.5 - line_height(title_size),
            capped_text(
                if entry.title.trim().is_empty() {
                    "Reminder"
                } else {
                    &entry.title
                },
                text_w,
                title_size,
            ),
            title_size,
            if compact { 600 } else { 500 },
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        scene.text(
            text_x,
            y + row_h * 0.5 + 1.0,
            capped_text(&entry.subtitle, text_w, look.fs(9.0).max(7.5)),
            look.fs(9.0).max(7.5),
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
        scene.text_anchored(
            area.right(),
            text_vcenter(y + row_h * 0.5, when_size),
            entry.when.clone(),
            when_size,
            620,
            if entry.live {
                rgba(theme.tertiary, 1.0)
            } else {
                rgba(theme.on_surface, 1.0)
            },
            FontFamily::Mono,
            TextAnchor::End,
        );
    }
}

pub fn paint_agenda_view(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let body = layout.subview.body;
    scene.round_rect(
        body.x,
        body.y,
        body.w,
        body.h,
        look.rad(18.0).max(12.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.88),
    );
    paint_agenda_block(
        scene,
        model,
        rect(
            body.x + look.dp(10.0),
            body.y + look.dp(10.0),
            body.w - look.dp(20.0),
            body.h - look.dp(20.0),
        ),
        theme,
        look,
        false,
    );
}
