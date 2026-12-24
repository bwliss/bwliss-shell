// SPDX-License-Identifier: LicenseRef-Unknown
//! Calendar widget painting.

use super::*;

// ---------------------------------------------------------------------------
// Calendar
// ---------------------------------------------------------------------------

pub fn paint_calendar(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    match inst.variant.as_str() {
        "week" => paint_calendar_week(canvas, inst, style, ctx),
        "today" => paint_calendar_today(canvas, style, ctx),
        "agenda" => paint_calendar_agenda(canvas, style, ctx),
        _ => paint_calendar_month(canvas, inst, style, ctx),
    }
}

pub fn paint_calendar_month(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let opts = &inst.opts;
    let now = ctx.data.now;
    let cal = ctx.calendar;
    let (display_year, display_month) = shift_year_month(now.year, now.month, cal.month_offset);
    let show_header = opts.show_month_name;
    let chrome = (if show_header {
        canvas.u(36.0) + canvas.u(6.0)
    } else {
        0.0
    }) + canvas.u(22.0);
    let cell = (((canvas.w - canvas.u(28.0)) / 7.0).floor())
        .min(((canvas.h - canvas.u(20.0) - chrome) / 6.0).floor())
        .max(8.0);
    let grid_w = cell * 7.0;
    let grid_h = chrome + cell * 6.0;
    let gx = ((canvas.w - grid_w) / 2.0).round();
    let gy = ((canvas.h - grid_h) / 2.0).round();

    canvas.calendar_targets.push(CalendarTarget {
        action: CalendarAction::Card,
        bounds: WidgetBounds {
            x: 0.0,
            y: 0.0,
            w: canvas.w,
            h: canvas.h,
        },
    });

    let mut cursor_y = gy;
    if show_header {
        let head_h = canvas.u(36.0);
        let center_y = cursor_y + head_h * 0.5;
        let month_name = crate::widgets::month_name(display_month);
        let month_size = canvas.u(16.0);
        let month_x = gx + canvas.u(6.0);
        canvas.text_at(
            month_x,
            center_y,
            month_name,
            month_size,
            600,
            style.accent,
            TextAnchor::Start,
            None,
        );
        let year = display_year.to_string();
        let year_x = month_x + text_width(month_name, month_size, 600) + canvas.u(6.0);
        canvas.text_at(
            year_x,
            center_y,
            year,
            month_size,
            420,
            style.dim,
            TextAnchor::Start,
            None,
        );
        if cal.hovered {
            // Lucid IconButton xs: 30dp button, 18dp icon, icon always dim.
            let btn = canvas.u(30.0);
            let right_x = gx + grid_w;
            let next_rect = WidgetBounds {
                x: right_x - btn,
                y: center_y - btn * 0.5,
                w: btn,
                h: btn,
            };
            let prev_rect = WidgetBounds {
                x: next_rect.x - btn,
                y: next_rect.y,
                w: btn,
                h: btn,
            };
            for (rect, action, icon, hovered) in [
                (
                    prev_rect,
                    CalendarAction::Prev,
                    "chevron_left",
                    cal.hover_prev,
                ),
                (
                    next_rect,
                    CalendarAction::Next,
                    "chevron_right",
                    cal.hover_next,
                ),
            ] {
                if hovered {
                    canvas.circle(
                        rect.x + rect.w * 0.5,
                        rect.y + rect.h * 0.5,
                        rect.w * 0.5,
                        mul_alpha(style.ink, 0.08),
                    );
                }
                let icon_size = canvas.u(18.0);
                canvas.icon(
                    icon,
                    rect.x + (rect.w - icon_size) * 0.5,
                    rect.y + (rect.h - icon_size) * 0.5,
                    icon_size,
                    style.dim,
                    1.0,
                );
                canvas.calendar_targets.push(CalendarTarget {
                    action,
                    bounds: rect,
                });
            }
            if cal.month_offset != 0 {
                let reset_rect = WidgetBounds {
                    x: prev_rect.x - btn,
                    y: next_rect.y,
                    w: btn,
                    h: btn,
                };
                if cal.hover_reset {
                    canvas.circle(
                        reset_rect.x + reset_rect.w * 0.5,
                        reset_rect.y + reset_rect.h * 0.5,
                        reset_rect.w * 0.5,
                        mul_alpha(style.ink, 0.08),
                    );
                }
                let icon_size = canvas.u(18.0);
                canvas.icon(
                    "today",
                    reset_rect.x + (reset_rect.w - icon_size) * 0.5,
                    reset_rect.y + (reset_rect.h - icon_size) * 0.5,
                    icon_size,
                    style.dim,
                    1.0,
                );
                canvas.calendar_targets.push(CalendarTarget {
                    action: CalendarAction::Reset,
                    bounds: reset_rect,
                });
            }
        }
        cursor_y += head_h + canvas.u(6.0);
    }

    let slide_x = cal.slide_x;
    let slide_alpha = cal.slide_opacity.clamp(0.0, 1.0);
    let col_alpha = |cx: f32| -> f32 {
        let margin = cell * 0.35;
        let dist_left = cx - (gx - margin);
        let dist_right = (gx + grid_w + margin) - cx;
        let edge = dist_left.min(dist_right);
        if edge <= 0.0 {
            0.0
        } else {
            (edge / (cell * 0.55)).clamp(0.0, 1.0) * slide_alpha
        }
    };

    let weekday_h = canvas.u(22.0);
    let wd_size = canvas.u(12.0);
    let wd_names: [&str; 7] = if ctx.data.week_starts_monday {
        ["M", "T", "W", "T", "F", "S", "S"]
    } else {
        ["S", "M", "T", "W", "T", "F", "S"]
    };
    for (index, label) in wd_names.iter().enumerate() {
        let is_weekend = if ctx.data.week_starts_monday {
            index >= 5
        } else {
            index == 0 || index == 6
        };
        let cx = gx + slide_x + cell * (index as f32 + 0.5);
        let alpha = col_alpha(cx);
        if alpha <= 0.01 {
            continue;
        }
        let color = mul_alpha(if is_weekend { style.accent } else { style.dim }, alpha);
        canvas.text_at(
            cx,
            cursor_y + weekday_h * 0.5,
            *label,
            wd_size,
            560,
            color,
            TextAnchor::Center,
            None,
        );
    }
    cursor_y += weekday_h;

    let cells = month_cells(
        display_year,
        display_month,
        now,
        ctx.data.week_starts_monday,
        &ctx.data.agenda_marks,
    );
    let day_size = canvas.u(13.0);
    let dot_r = canvas.u(2.5).max(1.0);
    let today_scale = cal.today_scale.clamp(0.5, 1.5);
    let (rot_sin, rot_cos) = cal.today_rotation.to_radians().sin_cos();
    for (index, day) in cells.iter().enumerate() {
        let row = (index / 7) as f32;
        let col = (index % 7) as f32;
        let base_cx = gx + col * cell + cell * 0.5;
        let cx = base_cx + slide_x;
        let cy = cursor_y + row * cell + cell * 0.5;
        canvas.calendar_targets.push(CalendarTarget {
            action: CalendarAction::Day {
                year: day.year,
                month: day.month,
                day: day.day,
                today: day.today,
            },
            bounds: WidgetBounds {
                x: base_cx - cell * 0.48,
                y: cy - cell * 0.48,
                w: cell * 0.96,
                h: cell * 0.96,
            },
        });
        let alpha = col_alpha(cx);
        if alpha <= 0.01 {
            continue;
        }
        let selected = cal.selected_day == Some((day.year, day.month, day.day));
        if selected && !day.today {
            // Lucid picked fill: a circle of cell - 4dp.
            canvas.circle(
                cx,
                cy,
                (cell - canvas.u(4.0)) * 0.5,
                mul_alpha(style.ink, 0.1 * alpha),
            );
        }
        if day.today {
            // Lucid today pentagon is exactly cell-sized (scaled by hover).
            let shape_size = cell * today_scale;
            // Lucid's MonthView draws the pure pentagon (no morph target);
            // blending toward the circle fattened it past the reference.
            let raw = shape_outline_points(
                MaterialShape::Pentagon,
                MaterialShape::Circle,
                0.0,
                -shape_size * 0.5,
                -shape_size * 0.5,
                shape_size,
            );
            let points = raw
                .into_iter()
                .map(|(px, py)| {
                    (
                        cx + px * rot_cos - py * rot_sin,
                        cy + px * rot_sin + py * rot_cos,
                    )
                })
                .collect();
            canvas.polygon(
                points,
                mul_alpha(style.accent, alpha),
                Some(DrawItem::Rect {
                    x: cx - cell * 0.44 * today_scale,
                    y: cy - cell * 0.44 * today_scale,
                    w: cell * 0.88 * today_scale,
                    h: cell * 0.88 * today_scale,
                    radii: [cell * 0.44 * today_scale; 4],
                    fill: mul_alpha(style.accent, alpha),
                    border: None,
                }),
            );
        }
        let color = mul_alpha(
            if day.today {
                style.fg_accent
            } else if day.other_month {
                mul_alpha(style.ink, 0.35)
            } else {
                style.ink
            },
            alpha,
        );
        let weight = if day.today || selected { 650 } else { 440 };
        canvas.text_at(
            cx,
            cy,
            day.day.to_string(),
            day_size,
            weight,
            color,
            TextAnchor::Center,
            None,
        );
        if day.marked {
            let dot_y = cursor_y + row * cell + cell - canvas.u(5.0).max(dot_r + 1.0);
            let dot_color = mul_alpha(
                if day.today {
                    style.fg_accent
                } else {
                    style.accent
                },
                alpha,
            );
            canvas.circle(cx, dot_y, dot_r, dot_color);
        }
    }
}

pub fn paint_calendar_week(
    canvas: &mut Canvas,
    _inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let now = ctx.data.now;
    let margin = canvas.u(16.0);
    let inner_w = (canvas.w - margin * 2.0).max(1.0);
    let title = format!("{} {}", now.month_name(), now.year);
    let title_size = canvas.u(14.0);
    canvas.text_at(
        margin,
        margin + line_height(title_size) * 0.5,
        title,
        title_size,
        560,
        style.accent,
        TextAnchor::Start,
        Some(inner_w),
    );
    let days = week_cells(now, ctx.data.week_starts_monday, &ctx.data.agenda_marks);
    let col_w = inner_w / 7.0;
    // Lucid week cells are a fixed 72dp; the label/number/dot column is
    // centred in the cell with 2dp spacing (dot space always reserved).
    let cell_h = canvas.u(72.0);
    let title_bottom = margin + line_height(title_size);
    let y0 = (canvas.h - margin - cell_h).max(title_bottom + canvas.u(8.0));
    let name_size = canvas.u(11.0);
    let num_size = canvas.u(19.0);
    let name_lh = line_height(name_size);
    let num_lh = line_height(num_size);
    let dot_d = canvas.u(5.0);
    let col_h = name_lh + canvas.u(2.0) + num_lh + canvas.u(2.0) + dot_d;
    let col_top = y0 + (cell_h - col_h) * 0.5;
    for (index, day) in days.iter().enumerate() {
        let cx = margin + col_w * (index as f32 + 0.5);
        if day.today {
            canvas.rect(
                cx - col_w * 0.5 + canvas.u(2.0),
                y0 + canvas.u(2.0),
                (col_w - canvas.u(4.0)).max(1.0),
                (cell_h - canvas.u(4.0)).max(1.0),
                (col_w - canvas.u(4.0)).max(1.0) * 0.5,
                style.accent,
            );
        }
        let date = DateTime::new(day.year, day.month, day.day, 0, 0, 0).unwrap_or(now);
        let fg = if day.today {
            style.fg_accent
        } else {
            style.ink
        };
        let dim = if day.today {
            mul_alpha(style.fg_accent, 0.8)
        } else {
            style.dim
        };
        let weekday = date
            .short_weekday_name()
            .chars()
            .take(2)
            .collect::<String>();
        canvas.text_at(
            cx,
            col_top + name_lh * 0.5,
            weekday,
            name_size,
            560,
            dim,
            TextAnchor::Center,
            None,
        );
        canvas.text_at(
            cx,
            col_top + name_lh + canvas.u(2.0) + num_lh * 0.5,
            day.day.to_string(),
            num_size,
            if day.today { 680 } else { 500 },
            fg,
            TextAnchor::Center,
            None,
        );
        if day.marked {
            // Lucid: the mark keeps the accent hue unless today (on-accent).
            let dot_color = if day.today {
                style.fg_accent
            } else {
                style.accent
            };
            let dot_cy = col_top + name_lh + canvas.u(2.0) + num_lh + canvas.u(2.0) + dot_d * 0.5;
            canvas.circle(cx, dot_cy, dot_d * 0.5, dot_color);
        }
    }
}

pub fn paint_calendar_today(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    let now = ctx.data.now;
    let size_title = canvas.u(16.0);
    canvas.text_at(
        canvas.u(20.0),
        canvas.u(16.0) + line_height(size_title) * 0.5,
        now.weekday_name(),
        size_title,
        600,
        style.accent,
        TextAnchor::Start,
        Some((canvas.w - canvas.u(40.0)).max(1.0)),
    );
    let big = canvas.u(96.0).min(canvas.h * 0.5).max(canvas.u(28.0));
    canvas.text_at(
        canvas.w * 0.5,
        canvas.h * 0.5 + canvas.u(4.0),
        now.day.to_string(),
        big,
        620,
        style.ink,
        TextAnchor::Center,
        None,
    );
    let month_size = canvas.u(13.0);
    let base_y = canvas.h - canvas.u(16.0) - line_height(month_size) * 0.5;
    let month = now.month_name();
    // labelLarge carries the role weight 560 (Lucid sets no override).
    canvas.text_at(
        canvas.u(20.0),
        base_y,
        month,
        month_size,
        560,
        style.dim,
        TextAnchor::Start,
        None,
    );
    let count = ctx
        .data
        .agenda_events
        .iter()
        .filter(|event| {
            event.when.year == now.year
                && event.when.month == now.month
                && event.when.day == now.day
        })
        .count()
        .min(3);
    let dot = canvas.u(6.0).max(2.0);
    let start = canvas.u(20.0) + text_width(month, month_size, 560) + canvas.u(6.0) + dot * 0.5;
    for i in 0..count {
        canvas.circle(
            start + i as f32 * (dot + canvas.u(6.0)),
            base_y,
            dot * 0.5,
            style.accent,
        );
    }
}

pub fn paint_calendar_agenda(canvas: &mut Canvas, style: &Style, ctx: &PaintContext<'_>) {
    let now = ctx.data.now;
    let margin = canvas.u(16.0);
    let inner_w = (canvas.w - margin * 2.0).max(1.0);
    let head_size = canvas.u(16.0);
    let head_cy = margin + line_height(head_size) * 0.5;
    canvas.text_at(
        margin,
        head_cy,
        "Coming up",
        head_size,
        600,
        style.accent,
        TextAnchor::Start,
        None,
    );
    let date_text = format!(
        "{} {} {}",
        now.short_weekday_name(),
        now.day,
        now.short_month_name()
    );
    let date_size = canvas.u(12.0);
    let date_x = margin + text_width("Coming up", head_size, 600) + canvas.u(8.0);
    canvas.text_at(
        date_x,
        head_cy,
        date_text,
        date_size,
        560,
        style.dim,
        TextAnchor::Start,
        Some((margin + inner_w - date_x).max(1.0)),
    );

    let today = (now.year, now.month, now.day);
    let mut events: Vec<&AgendaEvent> = ctx
        .data
        .agenda_events
        .iter()
        .filter(|event| (event.when.year, event.when.month, event.when.day) >= today)
        .collect();
    events.sort_by_key(|event| event.when.naive_unix_seconds());
    let list_y = head_cy + line_height(head_size) * 0.5 + canvas.u(10.0);
    let available = (canvas.h - margin - list_y).max(1.0);
    let row_h = canvas.u(40.0);
    let row_gap = canvas.u(3.0);
    let max_rows = (((available + row_gap) / (row_h + row_gap)).floor() as usize).max(1);
    if events.is_empty() {
        // Lucid pins the empty column directly under the header
        // (18dp top padding, 6dp spacing), it does not centre it.
        let icon_cy = list_y + canvas.u(18.0) + canvas.u(15.0);
        canvas.icon_centered(
            "event_available",
            canvas.w * 0.5,
            icon_cy,
            canvas.u(30.0),
            style.faint,
            1.0,
        );
        canvas.text_at(
            canvas.w * 0.5,
            icon_cy + canvas.u(15.0) + canvas.u(6.0) + line_height(canvas.u(13.0)) * 0.5,
            "Nothing coming up",
            canvas.u(13.0),
            420,
            style.dim,
            TextAnchor::Center,
            Some(inner_w),
        );
        return;
    }
    let radius = canvas.u(18.0);
    for (index, event) in events.iter().take(max_rows).enumerate() {
        let y = list_y + index as f32 * (row_h + row_gap);
        let top_round = if index == 0 { radius } else { canvas.u(5.0) };
        let bottom_round = if index + 1 == max_rows.min(events.len()) {
            radius
        } else {
            canvas.u(5.0)
        };
        canvas.rect_radii(
            margin,
            y,
            inner_w,
            row_h,
            [top_round, top_round, bottom_round, bottom_round],
            with_alpha(style.ink, 0.07),
        );
        let date = DateTime::new(event.when.year, event.when.month, event.when.day, 0, 0, 0)
            .unwrap_or(now);
        let soon = event.when.naive_unix_seconds() - now.naive_unix_seconds() < 6 * 86_400;
        let stamp = if soon {
            date.short_weekday_name().to_uppercase()
        } else {
            date.short_month_name().to_uppercase()
        };
        canvas.text_at(
            margin + canvas.u(12.0),
            y + row_h * 0.34,
            stamp,
            canvas.u(11.0),
            560,
            style.accent,
            TextAnchor::Start,
            Some(canvas.u(44.0)),
        );
        canvas.text_at(
            margin + canvas.u(12.0),
            y + row_h * 0.67,
            date.day.to_string(),
            canvas.u(14.0),
            660,
            style.ink,
            TextAnchor::Start,
            Some(canvas.u(44.0)),
        );
        let time = event.clock_label(ctx.data.use_24h);
        let time_size = canvas.u(12.0);
        let time_w = text_width(&time, time_size, 560).min(inner_w * 0.35);
        canvas.text_at(
            margin + inner_w - canvas.u(12.0),
            y + row_h * 0.5,
            time,
            time_size,
            560,
            style.dim,
            TextAnchor::End,
            Some(time_w),
        );
        let title_x = margin + canvas.u(60.0);
        let title_w =
            (margin + inner_w - canvas.u(12.0) - time_w - canvas.u(10.0) - title_x).max(1.0);
        canvas.text_at(
            title_x,
            y + row_h * 0.5,
            event.title.clone(),
            canvas.u(13.0),
            520,
            style.ink,
            TextAnchor::Start,
            Some(title_w),
        );
    }
}
