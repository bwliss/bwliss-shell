// SPDX-License-Identifier: LicenseRef-Unknown
//! Glance widget painting.

use super::*;

// ---------------------------------------------------------------------------
// Glance
// ---------------------------------------------------------------------------

/// Lucid WeatherIcon symbol for the glance row (clear night uses
/// `clear_night`, not the bar's bedtime glyph).
fn glance_weather_glyph(weather: &WeatherInfo) -> &'static str {
    let night = weather.night();
    match weather.kind() {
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

pub fn paint_glance(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let bare = inst.variant == "line";
    let now = ctx.data.now;
    let date_size = canvas.u(28.0);
    let date_text = format!(
        "{}, {} {}",
        now.weekday_name(),
        now.day,
        now.short_month_name()
    );
    let date_w = text_width(&date_text, date_size, 560);
    let weather = ctx.data.weather.as_ref();
    let temp_text = weather.map(|w| w.temp_text(ctx.data.use_celsius));
    let temp_size = canvas.u(28.0);
    let temp_w = temp_text
        .as_ref()
        .map(|t| text_width(t, temp_size, 560))
        .unwrap_or(0.0);
    let icon_size = canvas.u(30.0);
    let divider_w = 1.5;
    let spacing = canvas.u(12.0);
    let weather_spacing = canvas.u(6.0);
    let row1_w = date_w
        + if weather.is_some() {
            spacing + divider_w + spacing + icon_size + weather_spacing + temp_w
        } else {
            0.0
        };
    let row1_h = line_height(date_size).max(icon_size);

    let context = ctx.data.glance_context();
    let ctx_icon_size = canvas.u(26.0);
    let ctx_icon = canvas.u(16.0);
    let ctx_gap = canvas.u(8.0);
    let ctx_size = canvas.u(16.0);
    let ctx_max_w = (canvas.w - canvas.u(60.0)).max(1.0);
    let (ctx_text, ctx_w) = match &context {
        Some((_, text)) => {
            let fitted = fit_text(text, ctx_size, 480, ctx_max_w);
            let w = ctx_icon_size + ctx_gap + text_width(&fitted, ctx_size, 480);
            (Some(fitted), w)
        }
        None => (None, 0.0),
    };
    let row2_h = if context.is_some() {
        ctx_icon_size
    } else {
        0.0
    };
    let stack_gap = if context.is_some() {
        canvas.u(6.0)
    } else {
        0.0
    };
    let stack_w = row1_w.max(ctx_w);
    let stack_h = row1_h + stack_gap + row2_h;
    let stack_y = (canvas.h - stack_h) * 0.5;
    let stack_x = if bare {
        canvas.u(6.0)
    } else {
        (canvas.w - stack_w) * 0.5
    };
    let row1_x = if bare {
        stack_x
    } else {
        stack_x + (stack_w - row1_w) * 0.5
    };
    let row1_cy = stack_y + row1_h * 0.5;
    canvas.widget_target(WidgetAction::Glance, 0.0, 0.0, canvas.w, canvas.h);
    if weather.is_some() {
        let weather_x = row1_x + date_w + spacing;
        let weather_w = (divider_w + spacing + icon_size + weather_spacing + temp_w).max(0.0);
        canvas.widget_target(
            WidgetAction::Weather,
            weather_x,
            row1_cy - icon_size * 0.5 - canvas_u(4.0, 1.0),
            weather_w + canvas_u(8.0, 1.0),
            icon_size + canvas_u(8.0, 1.0),
        );
    }
    let fg = style.ink;
    let fg_dim = style.dim;
    canvas.shadow_text(
        row1_x,
        row1_cy,
        date_text,
        date_size,
        560,
        fg,
        TextAnchor::Start,
        None,
        bare,
    );
    if let (Some(weather), Some(temp)) = (weather, temp_text.as_ref()) {
        let divider_x = row1_x + date_w + spacing;
        let divider_h = canvas.u(22.0);
        canvas.rect(
            divider_x,
            row1_cy - divider_h * 0.5,
            divider_w,
            divider_h,
            1.0,
            with_alpha(fg, 0.4),
        );
        let icon_x = divider_x + divider_w + spacing;
        canvas.icon(
            glance_weather_glyph(weather),
            icon_x,
            row1_cy - icon_size * 0.5,
            icon_size,
            if bare { style.accent } else { style.accent },
            1.0,
        );
        let temp_x = icon_x + icon_size + weather_spacing;
        canvas.shadow_text(
            temp_x,
            row1_cy,
            temp.clone(),
            temp_size,
            560,
            fg,
            TextAnchor::Start,
            None,
            bare,
        );
    }
    if let (Some((icon, _)), Some(text)) = (context, ctx_text) {
        let row2_x = if bare {
            stack_x
        } else {
            stack_x + (stack_w - ctx_w) * 0.5
        };
        let row2_top = stack_y + row1_h + stack_gap;
        let row2_cy = row2_top + row2_h * 0.5;
        canvas.widget_target(
            WidgetAction::Glance,
            row2_x,
            row2_top,
            ctx_w.max(ctx_icon_size + ctx_gap + 1.0),
            row2_h,
        );
        let circle_fill = if bare {
            with_alpha(WHITE, 0.2)
        } else {
            with_alpha(style.accent, 0.18)
        };
        canvas.circle(
            row2_x + ctx_icon_size * 0.5,
            row2_cy,
            ctx_icon_size * 0.5,
            circle_fill,
        );
        let ctx_icon_color = if bare { style.fg_accent } else { style.accent };
        canvas.icon_centered(
            icon,
            row2_x + ctx_icon_size * 0.5,
            row2_cy,
            ctx_icon,
            ctx_icon_color,
            1.0,
        );
        canvas.shadow_text(
            row2_x + ctx_icon_size + ctx_gap,
            row2_cy,
            text,
            ctx_size,
            480,
            fg_dim,
            TextAnchor::Start,
            Some(ctx_max_w),
            bare,
        );
    }
}
