// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Weather widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Weather
// ---------------------------------------------------------------------------

fn weather_condition_name(kind: WeatherKind) -> &'static str {
    match kind {
        WeatherKind::Clear => "Clear",
        WeatherKind::PartlyCloudy => "Partly cloudy",
        WeatherKind::Cloudy => "Cloudy",
        WeatherKind::Fog => "Foggy",
        WeatherKind::Drizzle => "Drizzle",
        WeatherKind::Rain => "Rain",
        WeatherKind::Snow => "Snow",
        WeatherKind::Thunder => "Thunderstorm",
    }
}

fn paint_weather_loading(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    canvas.loading_indicator(canvas.w * 0.5, canvas.h * 0.4, canvas.u(36.0), ctx.loading_t, style.accent, None);
    canvas.text_at(canvas.w * 0.5, canvas.h * 0.64, "Fetching weather", canvas.u(14.0), 560, style.dim, TextAnchor::Center, None);
}

fn paint_weather_current(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, w: &WeatherInfo) {
    let _ = inst;
    let pad = canvas.u(18.0);
    canvas.tabular_text_at(
        pad,
        canvas.u(52.0),
        w.temp_text(ctx.data.use_celsius),
        canvas.u(52.0),
        700,
        style.ink,
        TextAnchor::Start,
        None,
    );
    canvas.text_at(
        pad,
        canvas.u(92.0),
        weather_condition_name(w.kind()),
        canvas.u(15.0),
        560,
        style.ink,
        TextAnchor::Start,
        None,
    );
    canvas.text_at(
        pad,
        canvas.u(114.0),
        format!("Feels like {}", w.feels_text(ctx.data.use_celsius)),
        canvas.u(13.0),
        520,
        style.dim,
        TextAnchor::Start,
        None,
    );
    // Rotating sunny shape behind the condition icon (Lucid current).
    let cx = canvas.w - canvas.u(66.0);
    let cy = canvas.u(64.0);
    let rotation = (ctx.frame_seconds * 360.0 / 90.0) % 360.0;
    paint_shape(canvas, MaterialShape::Sunny, cx, cy, canvas.u(96.0), rotation, with_alpha(style.ink, 0.10));
    canvas.icon_centered(w.icon_name(w.night()), cx, cy, canvas.u(64.0), style.accent, 1.0);
    let place = if w.place_short().is_empty() { "Here" } else { w.place_short() };
    canvas.text_at(pad, canvas.h - canvas.u(16.0), place.to_string(), canvas.u(12.0), 520, style.faint, TextAnchor::Start, Some(canvas.w - pad * 2.0));
}

fn paint_weather_forecast(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, w: &WeatherInfo) {
    let _ = inst;
    let pad = canvas.u(16.0);
    let days = &w.days[..w.days.len().min(4)];
    if days.is_empty() {
        paint_weather_current(canvas, inst, style, ctx, w);
        return;
    }
    let lo = days.iter().map(|d| if ctx.data.use_celsius { d.min_c } else { d.min_f }).min().unwrap_or(0);
    let hi = days.iter().map(|d| if ctx.data.use_celsius { d.max_c } else { d.max_f }).max().unwrap_or(1);
    let span = (hi - lo).max(1) as f32;
    let row_h = (canvas.h - canvas.u(16.0)) / days.len() as f32;
    for (i, day) in days.iter().enumerate() {
        let y = canvas.u(8.0) + i as f32 * row_h;
        let cy = y + row_h * 0.5;
        let name = if i == 0 {
            "Today".to_string()
        } else if !day.date.is_empty() {
            parse_iso_date(&day.date)
                .map(|(yy, mm, dd)| {
                    let dt = DateTime::new(yy, mm, dd, 12, 0, 0).unwrap_or(ctx.data.now);
                    dt.short_weekday_name().to_string()
                })
                .unwrap_or_else(|| format!("Day {}", i + 1))
        } else {
            ctx.data.now.add_days(i as i64).short_weekday_name().to_string()
        };
        canvas.text_at(pad, cy, name, canvas.u(13.5), 600, style.ink, TextAnchor::Start, Some(canvas.u(52.0)));
        let night = false;
        canvas.icon_centered(weather_kind(day.code).icon_name(night), pad + canvas.u(66.0), cy, canvas.u(22.0), style.accent, 1.0);
        let (min_t, max_t) = if ctx.data.use_celsius { (day.min_c, day.max_c) } else { (day.min_f, day.max_f) };
        canvas.tabular_text_at(
            pad + canvas.u(96.0),
            cy,
            format!("{min_t}°"),
            canvas.u(13.0),
            560,
            style.dim,
            TextAnchor::Start,
            None,
        );
        // Range bar.
        let bar_x = pad + canvas.u(128.0);
        let bar_w = canvas.w - bar_x - canvas.u(96.0);
        let bar_h = canvas.u(8.0);
        canvas.rect(bar_x, cy - bar_h * 0.5, bar_w, bar_h, bar_h * 0.5, track_color(style));
        let seg_x = bar_x + bar_w * ((min_t - lo) as f32 / span);
        let seg_w = (bar_w * ((max_t - min_t).max(0) as f32 / span)).max(bar_h);
        canvas.rect(seg_x, cy - bar_h * 0.5, seg_w.min(bar_x + bar_w - seg_x).max(1.0), bar_h, bar_h * 0.5, style.accent);
        canvas.tabular_text_at(
            canvas.w - pad - canvas.u(34.0),
            cy,
            format!("{max_t}°"),
            canvas.u(13.0),
            600,
            style.ink,
            TextAnchor::End,
            None,
        );
        if day.pop > 0 {
            canvas.text_at(
                canvas.w - pad,
                cy,
                format!("{}%", day.pop),
                canvas.u(11.0),
                520,
                style.faint,
                TextAnchor::End,
                None,
            );
        }
    }
}

fn paint_weather_compact(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, w: &WeatherInfo) {
    let _ = inst;
    canvas.icon_centered(w.icon_name(w.night()), canvas.w * 0.34, canvas.h * 0.5, canvas.u(40.0), style.accent, 1.0);
    canvas.tabular_text_at(
        canvas.w * 0.34 + canvas.u(38.0),
        canvas.h * 0.5,
        w.temp_text(ctx.data.use_celsius),
        canvas.u(36.0),
        660,
        style.ink,
        TextAnchor::Start,
        None,
    );
}

fn paint_weather_hourly(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, w: &WeatherInfo) {
    let hours = w.sampled_hours();
    if hours.is_empty() {
        paint_weather_current(canvas, inst, style, ctx, w);
        return;
    }
    let _ = inst;
    let pad = canvas.u(16.0);
    let n = hours.len() as f32;
    let cell_w = (canvas.w - pad * 2.0) / n;
    let temps: Vec<i16> = hours.iter().map(|h| if ctx.data.use_celsius { h.temp_c } else { h.temp_f }).collect();
    let lo = *temps.iter().min().unwrap_or(&0) as f32;
    let hi = *temps.iter().max().unwrap_or(&1) as f32;
    let span = (hi - lo).max(1.0);
    let curve_top = canvas.u(52.0);
    let curve_bot = canvas.h - canvas.u(62.0);
    let pts: Vec<(f32, f32)> = temps
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let x = pad + cell_w * i as f32 + cell_w * 0.5;
            let y = curve_bot - ((*t as f32 - lo) / span) * (curve_bot - curve_top);
            (x, y)
        })
        .collect();
    if pts.len() >= 2 {
        let mut area = pts.clone();
        area.push((pts.last().unwrap().0, canvas.h - canvas.u(44.0)));
        area.push((pts[0].0, canvas.h - canvas.u(44.0)));
        canvas.polygon(area, with_alpha(style.accent, 0.16), None);
        canvas.items.push(DrawItem::Polyline {
            points: pts.clone(),
            width: 2.5,
            color: style.accent,
            closed: false,
            fill: None,
            fallback: None,
        });
    }
    for (i, h) in hours.iter().enumerate() {
        let cx = pad + cell_w * i as f32 + cell_w * 0.5;
        let (x, y) = pts[i];
        canvas.circle(x, y, canvas.u(3.5), style.accent);
        canvas.icon_centered(weather_kind(h.code).icon_name(!h.is_day), cx, canvas.u(20.0), canvas.u(20.0), style.dim, 1.0);
        canvas.tabular_text_at(cx, y - canvas.u(14.0), format!("{}°", temps[i]), canvas.u(13.0), 620, style.ink, TextAnchor::Center, None);
        let label = if i == 0 {
            "Now".to_string()
        } else if !h.time.is_empty() {
            h.time
                .split('T')
                .nth(1)
                .map(|t| t.split(':').next().unwrap_or("").to_string())
                .filter(|s| !s.is_empty())
                .map(|hh| {
                    let hour: u16 = hh.parse().unwrap_or(0);
                    format_clock_minute(hour * 60, ctx.data.use_24h)
                        .trim_end_matches(":00")
                        .to_string()
                })
                .unwrap_or_else(|| format!("+{}h", i * 3))
        } else {
            format!("+{}h", i * 3)
        };
        canvas.text_at(cx, canvas.h - canvas.u(14.0), label, canvas.u(11.5), 520, style.dim, TextAnchor::Center, Some(cell_w));
    }
}

fn paint_weather_detail(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>, w: &WeatherInfo) {
    let _ = inst;
    let pad = canvas.u(18.0);
    canvas.tabular_text_at(pad, canvas.u(48.0), w.temp_text(ctx.data.use_celsius), canvas.u(46.0), 690, style.ink, TextAnchor::Start, None);
    canvas.icon_centered(w.icon_name(w.night()), pad + canvas.u(30.0), canvas.u(96.0), canvas.u(44.0), style.accent, 1.0);
    canvas.text_at(
        pad,
        canvas.u(142.0),
        weather_condition_name(w.kind()),
        canvas.u(14.0),
        560,
        style.ink,
        TextAnchor::Start,
        Some(canvas.u(120.0)),
    );
    let hi_lo = if let Some(d) = w.days.first() {
        let (mx, mn) = if ctx.data.use_celsius { (d.max_c, d.min_c) } else { (d.max_f, d.min_f) };
        format!("{mx}° · {mn}°")
    } else {
        "–".to_string()
    };
    let facts: [(&str, String); 5] = [
        ("Feels like", w.feels_text(ctx.data.use_celsius)),
        ("High · Low", hi_lo),
        ("Rain", format!("{}%", w.pop)),
        ("Humidity", format!("{}%", w.humidity)),
        (
            "Wind",
            if w.wind_dir.is_empty() {
                w.wind_text(ctx.data.use_celsius)
            } else {
                format!("{} {}", w.wind_text(ctx.data.use_celsius), w.wind_dir)
            },
        ),
    ];
    let list_x = canvas.u(140.0);
    let mut y = canvas.u(36.0);
    for (label, value) in &facts {
        canvas.text_at(list_x, y, *label, canvas.u(12.5), 520, style.dim, TextAnchor::Start, None);
        canvas.tabular_text_at(canvas.w - pad, y, value.clone(), canvas.u(13.5), 620, style.ink, TextAnchor::End, Some((canvas.w - list_x - pad - canvas.u(90.0)).max(1.0)));
        y += canvas.u(30.0);
    }
}

pub fn paint_weather(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    match &ctx.data.weather {
        None => paint_weather_loading(canvas, style, ctx),
        Some(w) => match inst.variant.as_str() {
            "forecast" => paint_weather_forecast(canvas, inst, style, ctx, w),
            "compact" => paint_weather_compact(canvas, inst, style, ctx, w),
            "hourly" => paint_weather_hourly(canvas, inst, style, ctx, w),
            "detail" => paint_weather_detail(canvas, inst, style, ctx, w),
            _ => paint_weather_current(canvas, inst, style, ctx, w),
        },
    }
}

