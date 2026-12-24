// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Weather widget kind (extracted from `extra.rs`).
//!
//! Faces follow Lucid `WeatherWidget.qml`: place over a big bottom-left
//! reading with a rotating sunny backdrop on current, a cookie9 chip on
//! compact, place/icon/temp/desc beside a wavy divider on detail, a
//! header plus next-five-days ranges on forecast, and a smooth unfilled
//! curve in a fixed band on hourly. Condition glyphs use Lucid's
//! WeatherIcon symbol names (clear_day/clear_night included).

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

/// Lucid `WeatherIcon` symbol for a condition (the bar's mapping keeps
/// its own bedtime glyph; widget faces use these names). The segmented
/// per-part animation (rain fall, cloud drift, sun spin) needs path
/// parts the Icon draw item cannot express, so glyphs stay static here.
fn weather_glyph(kind: WeatherKind, night: bool) -> &'static str {
    match kind {
        WeatherKind::Clear if night => "clear_night",
        WeatherKind::Clear => "clear_day",
        WeatherKind::PartlyCloudy if night => "partly_cloudy_night",
        WeatherKind::PartlyCloudy => "partly_cloudy_day",
        WeatherKind::Cloudy => "cloud",
        WeatherKind::Fog => "foggy",
        WeatherKind::Drizzle | WeatherKind::Rain => "rainy",
        WeatherKind::Snow => "weather_snowy",
        WeatherKind::Thunder => "thunderstorm",
    }
}

fn paint_weather_loading(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    canvas.loading_indicator(
        canvas.w * 0.5,
        canvas.h * 0.4,
        canvas.u(36.0),
        ctx.loading_t,
        style.accent,
        None,
    );
    canvas.text_at(
        canvas.w * 0.5,
        canvas.h * 0.64,
        "Fetching weather",
        canvas.u(14.0),
        560,
        style.dim,
        TextAnchor::Center,
        None,
    );
}

fn paint_weather_current(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    w: &WeatherInfo,
) {
    let _ = inst;
    let place = if w.place_short().is_empty() {
        "Here"
    } else {
        w.place_short()
    };
    canvas.text_at(
        canvas.u(20.0),
        canvas.u(16.0) + line_height(canvas.u(14.0)) * 0.5,
        place.to_string(),
        canvas.u(14.0),
        560,
        style.dim,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(40.0)),
    );
    // Desc column anchored to the bottom (16dp), temp above it.
    let desc_size = canvas.u(14.0);
    let sub_size = canvas.u(12.0);
    let desc_h = line_height(desc_size) + line_height(sub_size);
    let desc_top = canvas.h - canvas.u(16.0) - desc_h;
    let (hi, lo) = match w.days.first() {
        Some(d) => {
            if ctx.data.use_celsius {
                (d.max_c, d.min_c)
            } else {
                (d.max_f, d.min_f)
            }
        }
        None => (0, 0),
    };
    canvas.text_at(
        canvas.u(20.0),
        desc_top + line_height(desc_size) * 0.5,
        weather_condition_name(w.kind()),
        desc_size,
        560,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(40.0)),
    );
    if !w.days.is_empty() {
        canvas.text_at(
            canvas.u(20.0),
            desc_top + line_height(desc_size) + line_height(sub_size) * 0.5,
            format!("High {hi}° · Low {lo}°"),
            sub_size,
            520,
            style.dim,
            TextAnchor::Start,
            Some(canvas.w - canvas.u(40.0)),
        );
    }
    let temp_size = canvas.u(64.0);
    let temp_cy = desc_top + canvas.u(8.0) - line_height(temp_size) * 0.5;
    canvas.tabular_text_at(
        canvas.u(16.0),
        temp_cy,
        w.temp_text(ctx.data.use_celsius),
        temp_size,
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    // Rotating sunny backdrop (96dp box, right/top 12dp) + 72dp icon.
    let cx = canvas.w - canvas.u(60.0);
    let cy = canvas.u(60.0);
    let rotation = (ctx.frame_seconds * 360.0 / 90.0) % 360.0;
    paint_shape(
        canvas,
        MaterialShape::Sunny,
        cx,
        cy,
        canvas.u(96.0),
        rotation,
        with_alpha(style.ink, 0.10),
    );
    canvas.icon_centered(
        weather_glyph(w.kind(), w.night()),
        cx,
        cy,
        canvas.u(72.0),
        style.accent,
        1.0,
    );
}

fn paint_weather_forecast(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    w: &WeatherInfo,
) {
    let _ = inst;
    let pad = canvas.u(16.0);
    // Header: icon 46 + display temp + desc/place column.
    let icon_d = canvas.u(46.0);
    let icon_cx = pad + icon_d * 0.5;
    let head_cy = pad + icon_d * 0.5;
    canvas.icon_centered(
        weather_glyph(w.kind(), w.night()),
        icon_cx,
        head_cy,
        icon_d,
        style.accent,
        1.0,
    );
    let temp_size = canvas.u(36.0); // displaySmall
    let temp_x = pad + icon_d + canvas.u(10.0);
    canvas.tabular_text_at(
        temp_x,
        head_cy,
        w.temp_text(ctx.data.use_celsius),
        temp_size,
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let temp_w = text_width(&w.temp_text(ctx.data.use_celsius), temp_size, 600);
    let col_x = temp_x + temp_w + canvas.u(10.0);
    let desc_size = canvas.u(14.0);
    let place_size = canvas.u(12.0);
    let col_h = line_height(desc_size) + line_height(place_size);
    canvas.text_at(
        col_x,
        head_cy - col_h * 0.5 + line_height(desc_size) * 0.5,
        weather_condition_name(w.kind()),
        desc_size,
        560,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - pad - col_x),
    );
    let place = if w.place_short().is_empty() {
        "Here"
    } else {
        w.place_short()
    };
    canvas.text_at(
        col_x,
        head_cy - col_h * 0.5 + line_height(desc_size) + line_height(place_size) * 0.5,
        place.to_string(),
        place_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some(canvas.w - pad - col_x),
    );
    // Rows: the next five days (days[1..6]), 26dp each, 2dp spacing.
    let days: Vec<&WeatherDay> = w.days.iter().skip(1).take(5).collect();
    if days.is_empty() {
        return;
    }
    let temp_of = |d: &WeatherDay, max: bool| -> i16 {
        match (ctx.data.use_celsius, max) {
            (true, true) => d.max_c,
            (true, false) => d.min_c,
            (false, true) => d.max_f,
            (false, false) => d.min_f,
        }
    };
    let lo = days.iter().map(|d| temp_of(d, false)).min().unwrap_or(0) as f32;
    let hi = days.iter().map(|d| temp_of(d, true)).max().unwrap_or(1) as f32;
    let span = (hi - lo).max(1.0);
    let rows_top = pad + icon_d + canvas.u(10.0);
    let row_h = canvas.u(26.0);
    let content_w = canvas.w - pad * 2.0;
    for (i, day) in days.iter().enumerate() {
        let y = rows_top + i as f32 * (row_h + canvas.u(2.0));
        let cy = y + row_h * 0.5;
        let name = if !day.date.is_empty() {
            parse_iso_date(&day.date)
                .map(|(yy, mm, dd)| {
                    let dt = DateTime::new(yy, mm, dd, 12, 0, 0).unwrap_or(ctx.data.now);
                    dt.short_weekday_name().to_string()
                })
                .unwrap_or_else(|| {
                    ctx.data
                        .now
                        .add_days((i + 1) as i64)
                        .short_weekday_name()
                        .to_string()
                })
        } else {
            ctx.data
                .now
                .add_days((i + 1) as i64)
                .short_weekday_name()
                .to_string()
        };
        canvas.text_at(
            pad,
            cy,
            name,
            canvas.u(14.0),
            560,
            style.ink,
            TextAnchor::Start,
            Some(canvas.u(40.0)),
        );
        canvas.icon_centered(
            weather_glyph(weather_kind(day.code), false),
            pad + canvas.u(42.0) + canvas.u(11.0),
            cy,
            canvas.u(22.0),
            style.accent,
            1.0,
        );
        let (min_t, max_t) = (temp_of(day, false), temp_of(day, true));
        canvas.tabular_text_at(
            pad + canvas.u(104.0),
            cy,
            format!("{min_t}°"),
            canvas.u(12.0),
            560,
            style.dim,
            TextAnchor::End,
            Some(canvas.u(32.0)),
        );
        let bar_x = pad + canvas.u(112.0);
        let bar_w = (content_w - canvas.u(112.0) - canvas.u(40.0)).max(1.0);
        let bar_h = canvas.u(6.0);
        canvas.rect(
            bar_x,
            cy - bar_h * 0.5,
            bar_w,
            bar_h,
            bar_h * 0.5,
            with_alpha(style.ink, 0.12),
        );
        let seg_x = bar_x + bar_w * ((min_t as f32 - lo) / span);
        let seg_w = (bar_w * ((max_t - min_t).max(0) as f32 / span)).max(canvas.u(6.0));
        canvas.rect(
            seg_x,
            cy - bar_h * 0.5,
            seg_w.min(bar_x + bar_w - seg_x).max(1.0),
            bar_h,
            bar_h * 0.5,
            style.accent,
        );
        canvas.tabular_text_at(
            canvas.w - pad,
            cy,
            format!("{max_t}°"),
            canvas.u(12.0),
            620,
            style.ink,
            TextAnchor::End,
            None,
        );
    }
}

fn paint_weather_compact(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    w: &WeatherInfo,
) {
    let _ = inst;
    let shape_cx = canvas.u(14.0) + canvas.u(30.0);
    let cy = canvas.h * 0.5;
    paint_shape(
        canvas,
        MaterialShape::Cookie9Sided,
        shape_cx,
        cy,
        canvas.u(60.0),
        0.0,
        with_alpha(style.ink, 0.10),
    );
    canvas.icon_centered(
        weather_glyph(w.kind(), w.night()),
        shape_cx,
        cy,
        canvas.u(44.0),
        style.accent,
        1.0,
    );
    let col_x = canvas.u(14.0) + canvas.u(60.0) + canvas.u(12.0);
    let temp_size = canvas.u(26.0);
    let desc_size = canvas.u(12.0);
    let total_h = line_height(temp_size) - canvas.u(2.0) + line_height(desc_size);
    let top = cy - total_h * 0.5;
    canvas.tabular_text_at(
        col_x,
        top + line_height(temp_size) * 0.5,
        w.temp_text(ctx.data.use_celsius),
        temp_size,
        620,
        style.ink,
        TextAnchor::Start,
        None,
    );
    canvas.text_at(
        col_x,
        top + line_height(temp_size) - canvas.u(2.0) + line_height(desc_size) * 0.5,
        weather_condition_name(w.kind()),
        desc_size,
        520,
        style.dim,
        TextAnchor::Start,
        Some((canvas.w - col_x - canvas.u(14.0)).max(1.0)),
    );
}

fn paint_weather_hourly(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    w: &WeatherInfo,
) {
    let hours = w.sampled_hours();
    if hours.is_empty() {
        paint_weather_current(canvas, inst, style, ctx, w);
        return;
    }
    let _ = inst;
    let pad = canvas.u(16.0);
    // Header: desc · temp left, place right, both at 14dp.
    let head_size = canvas.u(14.0);
    let head_cy = canvas.u(14.0) + line_height(head_size) * 0.5;
    canvas.text_at(
        canvas.u(18.0),
        head_cy,
        format!(
            "{} · {}",
            weather_condition_name(w.kind()),
            w.temp_text(ctx.data.use_celsius)
        ),
        head_size,
        560,
        style.ink,
        TextAnchor::Start,
        Some(canvas.w - canvas.u(120.0)),
    );
    let place = if w.place_short().is_empty() {
        "Here"
    } else {
        w.place_short()
    };
    canvas.text_at(
        canvas.w - canvas.u(18.0),
        head_cy,
        place.to_string(),
        canvas.u(12.0),
        520,
        style.dim,
        TextAnchor::End,
        Some(canvas.w * 0.4),
    );
    let n = hours.len() as f32;
    let col_w = (canvas.w - canvas.u(32.0)) / n.max(1.0);
    let temps: Vec<i16> = hours
        .iter()
        .map(|h| {
            if ctx.data.use_celsius {
                h.temp_c
            } else {
                h.temp_f
            }
        })
        .collect();
    let lo = *temps.iter().min().unwrap_or(&0) as f32;
    let hi = *temps.iter().max().unwrap_or(&1) as f32;
    let span = (hi - lo).max(1.0);
    // Lucid band: y in [62, 96]dp regardless of card height.
    let y_at = |t: i16| canvas.u(62.0) + (1.0 - (t as f32 - lo) / span) * canvas.u(34.0);
    let x_at = |i: usize| pad + col_w * (i as f32 + 0.5);
    let pts: Vec<(f32, f32)> = temps
        .iter()
        .enumerate()
        .map(|(i, t)| (x_at(i), y_at(*t)))
        .collect();
    // Smooth cubic through the points (Lucid PathSvg control points).
    if pts.len() >= 2 {
        let mut smooth: Vec<(f32, f32)> = Vec::new();
        for seg in 0..pts.len() - 1 {
            let (x0, y0) = pts[seg];
            let (x1, y1) = pts[seg + 1];
            let c0 = (x0 + col_w * 0.5, y0);
            let c1 = (x1 - col_w * 0.5, y1);
            let steps = 8usize;
            for s in 0..steps {
                let t = s as f32 / steps as f32;
                let u = 1.0 - t;
                let px = u * u * u * x0
                    + 3.0 * u * u * t * c0.0
                    + 3.0 * u * t * t * c1.0
                    + t * t * t * x1;
                let py = u * u * u * y0
                    + 3.0 * u * u * t * c0.1
                    + 3.0 * u * t * t * c1.1
                    + t * t * t * y1;
                smooth.push((px, py));
            }
        }
        smooth.push(*pts.last().unwrap());
        canvas.items.push(DrawItem::Polyline {
            points: smooth,
            width: canvas.u(3.0),
            color: style.accent,
            closed: false,
            fill: None,
            fallback: None,
        });
    }
    let label_size = canvas.u(11.0);
    let label_lh = line_height(label_size);
    let hour_label_cy = canvas.h - canvas.u(12.0) - label_lh * 0.5;
    let icon_cy = hour_label_cy - label_lh * 0.5 - canvas.u(2.0) - canvas.u(12.0);
    for (i, h) in hours.iter().enumerate() {
        let cx = x_at(i);
        let (x, y) = pts[i];
        canvas.circle(x, y, canvas.u(4.0), style.accent);
        canvas.tabular_text_at(
            cx,
            y - canvas.u(22.0) + line_height(canvas.u(12.0)) * 0.5,
            format!("{}°", temps[i]),
            canvas.u(12.0),
            640,
            style.ink,
            TextAnchor::Center,
            None,
        );
        canvas.icon_centered(
            weather_glyph(weather_kind(h.code), !h.is_day),
            cx,
            icon_cy,
            canvas.u(24.0),
            style.dim,
            1.0,
        );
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
        canvas.text_at(
            cx,
            hour_label_cy,
            label,
            label_size,
            520,
            if i == 0 { style.accent } else { style.dim },
            TextAnchor::Center,
            Some(col_w),
        );
    }
}

fn paint_weather_detail(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    w: &WeatherInfo,
) {
    let _ = inst;
    let pad = canvas.u(20.0);
    let split = canvas.u(140.0);
    // Left column, vertically centred: place, icon 54, temp 44, desc.
    let place_size = canvas.u(14.0);
    let temp_size = canvas.u(44.0);
    let desc_size = canvas.u(14.0);
    let icon_d = canvas.u(54.0);
    let col_h = line_height(place_size) + icon_d + line_height(temp_size) + line_height(desc_size);
    let mut y = ((canvas.h - col_h) * 0.5).max(0.0);
    let col_w = (split - canvas.u(34.0)).max(1.0);
    let place = if w.place_short().is_empty() {
        "Here"
    } else {
        w.place_short()
    };
    canvas.text_at(
        pad,
        y + line_height(place_size) * 0.5,
        place.to_string(),
        place_size,
        560,
        style.dim,
        TextAnchor::Start,
        Some(col_w),
    );
    y += line_height(place_size);
    canvas.icon_centered(
        weather_glyph(w.kind(), w.night()),
        pad + icon_d * 0.5,
        y + icon_d * 0.5,
        icon_d,
        style.accent,
        1.0,
    );
    y += icon_d;
    canvas.tabular_text_at(
        pad,
        y + line_height(temp_size) * 0.5,
        w.temp_text(ctx.data.use_celsius),
        temp_size,
        600,
        style.ink,
        TextAnchor::Start,
        Some(col_w),
    );
    y += line_height(temp_size);
    canvas.text_at(
        pad,
        y + line_height(desc_size) * 0.5,
        weather_condition_name(w.kind()),
        desc_size,
        560,
        style.ink,
        TextAnchor::Start,
        Some(col_w),
    );
    // Vertical wavy divider at the split (Lucid LinearProgress rotated).
    canvas.wavy_vertical(
        split,
        canvas.u(20.0),
        canvas.h - canvas.u(20.0),
        canvas.u(2.0),
        canvas.u(3.0),
        canvas.u(18.0),
        with_alpha(style.ink, 0.22),
    );
    // Facts column, vertically centred, 5dp spacing.
    let hi_lo = if let Some(d) = w.days.first() {
        let (mx, mn) = if ctx.data.use_celsius {
            (d.max_c, d.min_c)
        } else {
            (d.max_f, d.min_f)
        };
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
    let list_x = split + canvas.u(18.0);
    let row_h = line_height(desc_size);
    let total_h = row_h * facts.len() as f32 + canvas.u(5.0) * (facts.len() - 1) as f32;
    let mut fy = ((canvas.h - total_h) * 0.5).max(0.0);
    for (label, value) in &facts {
        canvas.text_at(
            list_x,
            fy + row_h * 0.5,
            *label,
            canvas.u(14.0),
            520,
            style.dim,
            TextAnchor::Start,
            None,
        );
        canvas.tabular_text_at(
            canvas.w - pad,
            fy + row_h * 0.5,
            value.clone(),
            canvas.u(14.0),
            620,
            style.ink,
            TextAnchor::End,
            Some((canvas.w - list_x - pad - canvas.u(90.0)).max(1.0)),
        );
        fy += row_h + canvas.u(5.0);
    }
}

pub fn paint_weather(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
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
