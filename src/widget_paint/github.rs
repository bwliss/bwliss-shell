// SPDX-License-Identifier: LicenseRef-Unknown
//! GitHub contribution widget painting.

use super::*;

// ---------------------------------------------------------------------------
// GitHub
// ---------------------------------------------------------------------------

pub fn paint_github(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let opts = &inst.opts;
    let editing = ctx
        .editing_user
        .filter(|(uid, _)| *uid == inst.uid.as_str())
        .map(|(_, text)| text);
    let user = opts.user.trim();
    let hovered_here = ctx.hovered_uid == Some(inst.uid.as_str());
    let hover_action = if hovered_here {
        ctx.hovered_action
    } else {
        None
    };
    // Lucid: the asking face shows while editing, even with a stored user.
    if let Some(typed) = editing {
        canvas.widget_target(WidgetAction::GithubEditUser, 0.0, 0.0, canvas.w, canvas.h);
        paint_github_asking_edit(
            canvas,
            style,
            typed,
            user,
            ctx.editing_cursor,
            ctx.editing_anchor,
        );
        return;
    }
    if user.is_empty() {
        canvas.widget_target(WidgetAction::GithubEditUser, 0.0, 0.0, canvas.w, canvas.h);
        paint_github_asking(canvas, style, None, user);
        return;
    }
    let report = match &ctx.data.github {
        GithubStatus::Ready(report) if report.user.eq_ignore_ascii_case(user) => Some(report),
        _ => None,
    };

    // Shared head: icon + username left, totals right.
    let head_x = canvas.u(16.0);
    let head_y = canvas.u(14.0);
    let head_h = canvas.u(22.0);
    let head_w = (canvas.w - canvas.u(32.0)).max(1.0);
    let head_cy = head_y + head_h * 0.5;
    let icon_size = canvas.u(16.0);
    canvas.icon(
        "code",
        head_x,
        head_cy - icon_size * 0.5,
        icon_size,
        style.accent,
        1.0,
    );
    let total_text = match report {
        Some(report) if inst.variant == "streak" => {
            if report.stale {
                "offline".to_string()
            } else {
                String::new()
            }
        }
        Some(report) => {
            let mut text = plural(report.total, "contribution", "contributions");
            if report.stale {
                text.push_str(" · offline");
            }
            text
        }
        None => String::new(),
    };
    let total_size = canvas.u(12.0);
    let total_w = if total_text.is_empty() {
        0.0
    } else {
        text_width(&total_text, total_size, 560)
    };
    let name_x = head_x + icon_size + canvas.u(8.0);
    let name_max = (head_x + head_w - total_w - canvas.u(40.0) - name_x).max(1.0);
    let name_w = text_width(user, canvas.u(13.0), 560).min(name_max);
    canvas.text_at(
        name_x,
        head_cy,
        user,
        canvas.u(13.0),
        560,
        if hover_action == Some(WidgetAction::GithubEditUser) {
            style.accent
        } else {
            style.ink
        },
        TextAnchor::Start,
        Some(name_max),
    );
    canvas.widget_target(
        WidgetAction::GithubEditUser,
        head_x,
        head_y,
        (name_x + name_w - head_x + canvas.u(6.0)).max(1.0),
        head_h,
    );
    if !total_text.is_empty() {
        // Lucid head total: labelMedium with tabular figures.
        canvas.tabular_text_at(
            head_x + head_w,
            head_cy,
            total_text,
            total_size,
            560,
            style.dim,
            TextAnchor::End,
            Some(total_w),
        );
    }

    let Some(report) = report else {
        // Lucid loading face is centred text only (no spinner).
        let problem = match &ctx.data.github {
            GithubStatus::Error(err) => err.message(user),
            _ => "Asking GitHub…".to_string(),
        };
        let width = (canvas.w - canvas.u(40.0)).max(1.0);
        let text_y = canvas.h * 0.5;
        canvas.text_at(
            canvas.w * 0.5,
            text_y,
            problem,
            canvas.u(13.0),
            420,
            style.faint,
            TextAnchor::Center,
            Some(width),
        );
        return;
    };

    let profile_y = head_y + head_h + canvas.u(4.0);
    canvas.widget_target(
        WidgetAction::GithubProfile,
        0.0,
        profile_y,
        canvas.w,
        (canvas.h - profile_y).max(1.0),
    );
    if inst.variant == "streak" {
        paint_github_streak(canvas, report, style, hover_action);
    } else {
        paint_github_year(canvas, report, style, opts, head_y, head_h, hover_action);
    }
}

pub fn paint_github_asking_edit(
    canvas: &mut Canvas,
    style: &Style,
    typed: &str,
    stored_user: &str,
    cursor: usize,
    anchor: usize,
) {
    // Same card as paint_github_asking, plus selection band and caret
    // aligned to the shared edit state.
    let width = (canvas.w - canvas.u(40.0)).max(1.0);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    canvas.icon_centered(
        "code",
        cx,
        cy - canvas.u(40.0),
        canvas.u(26.0),
        style.accent,
        1.0,
    );
    canvas.text_at(
        cx,
        cy - canvas.u(16.0),
        "Your GitHub username",
        canvas.u(14.0),
        560,
        style.ink,
        TextAnchor::Center,
        Some(width),
    );
    let pill_w = width.min(canvas.u(240.0)).max(1.0);
    let pill_h = canvas.u(40.0);
    canvas.rect(
        cx - pill_w * 0.5,
        cy - pill_h * 0.5,
        pill_w,
        pill_h,
        pill_h * 0.5,
        with_alpha(style.accent, 0.14),
    );
    canvas.items.push(DrawItem::Rect {
        x: cx - pill_w * 0.5,
        y: cy - pill_h * 0.5,
        w: pill_w,
        h: pill_h,
        radii: [pill_h * 0.5; 4],
        fill: CLEAR,
        border: Some((2.0, style.accent)),
    });
    let size = canvas.u(13.0);
    let max_w = (pill_w - canvas.u(24.0)).max(1.0);
    let (shown, ink) = if typed.is_empty() {
        (fit_text("octocat", size, 420, max_w), style.faint)
    } else {
        (fit_text(typed, size, 420, max_w), style.ink)
    };
    let shown_w = text_width(&shown, size, 420);
    let left = cx - shown_w * 0.5;
    if !typed.is_empty() {
        if let Some((sx, sw)) =
            inline_selection_band(&shown, cursor, anchor, left, max_w.max(shown_w), size, 420)
        {
            let lh = line_height(size);
            canvas.rect(
                sx,
                cy - lh * 0.5,
                sw,
                lh,
                3.0,
                with_alpha(style.accent, 0.28),
            );
        }
    }
    canvas.text_at(
        cx,
        cy,
        shown.as_str(),
        size,
        420,
        ink,
        TextAnchor::Center,
        Some(max_w),
    );
    let caret_x = inline_caret_x(
        if typed.is_empty() { "" } else { &shown },
        if typed.is_empty() { 0 } else { cursor },
        left,
        size,
        420,
    )
    .clamp(cx - max_w * 0.5, cx + max_w * 0.5);
    let lh = line_height(size);
    canvas.rect(
        caret_x,
        cy - lh * 0.5,
        canvas.u(1.5).max(1.0),
        lh,
        1.0,
        style.accent,
    );
    let hint = if stored_user.is_empty() {
        "Enter to save".to_string()
    } else {
        format!("Enter to save · Esc to keep {stored_user}")
    };
    canvas.text_at(
        cx,
        cy + canvas.u(34.0),
        hint,
        canvas.u(12.0),
        420,
        style.faint,
        TextAnchor::Center,
        Some(width),
    );
}

pub fn paint_github_asking(
    canvas: &mut Canvas,
    style: &Style,
    typed: Option<&str>,
    stored_user: &str,
) {
    let width = (canvas.w - canvas.u(40.0)).max(1.0);
    let cx = canvas.w * 0.5;
    let cy = canvas.h * 0.5;
    canvas.icon_centered(
        "code",
        cx,
        cy - canvas.u(40.0),
        canvas.u(26.0),
        style.accent,
        1.0,
    );
    canvas.text_at(
        cx,
        cy - canvas.u(16.0),
        "Your GitHub username",
        canvas.u(14.0),
        560,
        style.ink,
        TextAnchor::Center,
        Some(width),
    );
    let pill_w = width.min(canvas.u(240.0)).max(1.0);
    let pill_h = canvas.u(40.0);
    canvas.rect(
        cx - pill_w * 0.5,
        cy - pill_h * 0.5,
        pill_w,
        pill_h,
        pill_h * 0.5,
        if typed.is_some() {
            with_alpha(style.accent, 0.14)
        } else {
            with_alpha(style.ink, 0.06)
        },
    );
    let (shown, ink) = match typed {
        Some(text) if !text.is_empty() => (text.to_string(), style.ink),
        Some(_) => ("octocat".to_string(), style.faint),
        None => ("octocat".to_string(), style.faint),
    };
    if typed.is_some() {
        canvas.items.push(DrawItem::Rect {
            x: cx - pill_w * 0.5,
            y: cy - pill_h * 0.5,
            w: pill_w,
            h: pill_h,
            radii: [pill_h * 0.5; 4],
            fill: CLEAR,
            border: Some((2.0, style.accent)),
        });
    }
    canvas.text_at(
        cx,
        cy,
        shown.as_str(),
        canvas.u(13.0),
        420,
        ink,
        TextAnchor::Center,
        Some(pill_w - canvas.u(24.0)),
    );
    let hint = if typed.is_some() {
        if stored_user.is_empty() {
            "Enter to save".to_string()
        } else {
            format!("Enter to save · Esc to keep {stored_user}")
        }
    } else {
        "Public contributions, no token needed".to_string()
    };
    canvas.text_at(
        cx,
        cy + canvas.u(34.0),
        hint,
        canvas.u(12.0),
        420,
        style.faint,
        TextAnchor::Center,
        Some(width),
    );
}

pub fn paint_github_year(
    canvas: &mut Canvas,
    report: &GithubReport,
    style: &Style,
    opts: &WidgetOptions,
    head_y: f32,
    head_h: f32,
    hover_action: Option<WidgetAction>,
) {
    let area_x = canvas.u(16.0);
    let area_w = (canvas.w - canvas.u(32.0)).max(1.0);
    let area_y = head_y + head_h + canvas.u(8.0);
    let area_h = (canvas.h - area_y - canvas.u(12.0)).max(1.0);
    let months = opts.months;
    let month_h = if months { canvas.u(16.0) } else { 0.0 };
    let grid_offset = month_h + if months { canvas.u(4.0) } else { 0.0 };
    let foot_size = canvas.u(12.0);
    let foot_lh = line_height(foot_size);
    let grid_area_h = (area_h - grid_offset - foot_lh - canvas.u(8.0)).max(1.0);
    let cell = ((grid_area_h - 6.0 * canvas.u(3.0)) / 7.0)
        .max(canvas.u(6.0))
        .min(canvas.u(22.0));
    let gap = (cell * 0.22).round().max(2.0);
    let cell_radius = (cell * 0.28).max(2.0);
    let days = &report.days;

    // Footer is drawn from the same anchor whether or not there are cells.
    let hovered_day = match hover_action {
        Some(WidgetAction::GithubDay { year, month, day }) => report
            .days
            .iter()
            .find(|d| d.year == year && d.month == month && d.day == day),
        _ => None,
    };
    let foot_text = if let Some(day) = hovered_day {
        github_day_text(day)
    } else if report.streak > 0 {
        format!(
            "{} in a row · best {}",
            plural(report.streak, "day", "days"),
            report.longest
        )
    } else {
        format!(
            "Longest run this year: {}",
            plural(report.longest, "day", "days")
        )
    };
    // Lucid year footer: bodySmall with tabular figures.
    canvas.tabular_text_at(
        canvas.w * 0.5,
        canvas.h - canvas.u(12.0) - foot_lh * 0.5,
        foot_text,
        foot_size,
        420,
        if hovered_day.is_some() {
            style.ink
        } else {
            style.dim
        },
        TextAnchor::Center,
        Some(area_w),
    );

    if days.is_empty() {
        return;
    }
    let first =
        DateTime::new(days[0].year, days[0].month, days[0].day, 0, 0, 0).unwrap_or_default();
    let lead = (first.weekday() + 1) % 7; // GitHub columns start on Sunday
    let total_slots = lead as usize + days.len();
    let columns = total_slots.div_ceil(7);
    let fits = ((area_w + gap) / (cell + gap)).floor().max(1.0) as usize;
    let fits = fits.min(columns).max(1);
    let first_column = columns.saturating_sub(fits);
    let grid_w = fits as f32 * (cell + gap) - gap;
    let grid_x = area_x + (area_w - grid_w) * 0.5;

    if months {
        let room = (canvas.u(30.0) / (cell + gap)).ceil() as i32;
        let mut marks: Vec<(i32, u8)> = Vec::new();
        let mut last_month = 0u8;
        for c in first_column..columns {
            let raw = (c * 7) as i64 - i64::from(lead);
            let index = raw.max(0) as usize;
            if index >= days.len() {
                break;
            }
            let month = days[index].month;
            if month != last_month {
                marks.push(((c - first_column) as i32, month));
                last_month = month;
            }
        }
        let mut kept: VecDeque<(i32, u8)> = VecDeque::new();
        for mark in marks.iter().rev() {
            let keep = kept
                .front()
                .map_or(true, |first: &(i32, u8)| first.0 - mark.0 >= room);
            if keep {
                kept.push_front(*mark);
            }
        }
        for (col, month) in kept {
            let x = grid_x + col as f32 * (cell + gap);
            canvas.text_at(
                x,
                area_y + month_h * 0.5,
                month_short(month),
                canvas.u(11.0),
                560,
                style.faint,
                TextAnchor::Start,
                None,
            );
        }
    }

    let grid_y = area_y + grid_offset;
    for (index, day) in days.iter().enumerate() {
        let slot = lead as usize + index;
        let col = slot / 7;
        if col < first_column {
            continue;
        }
        let local_col = col - first_column;
        let row = slot % 7;
        let x = grid_x + local_col as f32 * (cell + gap);
        let y = grid_y + row as f32 * (cell + gap);
        let fill = github_level_color(day.level, style);
        canvas.rect(x, y, cell, cell, cell_radius, fill);
        let action = WidgetAction::GithubDay {
            year: day.year,
            month: day.month,
            day: day.day,
        };
        canvas.widget_target(action, x, y, cell, cell);
        if hover_action == Some(action) {
            canvas.items.push(DrawItem::Rect {
                x,
                y,
                w: cell,
                h: cell,
                radii: [cell_radius; 4],
                fill: CLEAR,
                border: Some((1.5, style.ink)),
            });
        }
    }
}

pub fn github_day_text(day: &crate::widgets::GithubDay) -> String {
    let date = DateTime::new(day.year, day.month, day.day, 0, 0, 0).unwrap_or_default();
    let when = format!(
        "{} {} {}",
        date.short_weekday_name(),
        date.day,
        date.short_month_name()
    );
    if day.count == 0 {
        format!("No contributions on {when}")
    } else {
        format!(
            "{} on {when}",
            plural(day.count, "contribution", "contributions")
        )
    }
}

pub fn month_short(month: u8) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    NAMES
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("")
}

pub fn github_level_color(level: u8, style: &Style) -> Rgba {
    match level {
        0 => with_alpha(style.ink, 0.08),
        1 => with_alpha(style.accent, 0.32),
        2 => with_alpha(style.accent, 0.54),
        3 => with_alpha(style.accent, 0.78),
        _ => with_alpha(style.accent, 1.0),
    }
}

pub fn paint_github_streak(
    canvas: &mut Canvas,
    report: &GithubReport,
    style: &Style,
    _hover_action: Option<WidgetAction>,
) {
    let x = canvas.u(16.0);
    let top = canvas.u(46.0);
    let big = canvas.u(42.0);
    // Lucid streak headline: displayMedium with tabular figures.
    canvas.tabular_text_at(
        x,
        top + line_height(big) * 0.5,
        report.streak.to_string(),
        big,
        500,
        style.accent,
        TextAnchor::Start,
        Some(canvas.w * 0.5),
    );
    canvas.text_at(
        x,
        top + line_height(big) + canvas.u(4.0),
        if report.streak == 1 {
            "day in a row"
        } else {
            "days in a row"
        },
        canvas.u(12.0),
        560,
        style.dim,
        TextAnchor::Start,
        None,
    );
    let right = canvas.w - canvas.u(16.0);
    let rows = [
        ("Today", report.days.last().map_or(0, |day| day.count)),
        ("Best run", report.longest),
        ("This year", report.total),
    ];
    for (index, (label, value)) in rows.iter().enumerate() {
        let cy = top + canvas.u(8.0) + index as f32 * (line_height(canvas.u(12.0)) + canvas.u(4.0));
        canvas.text_at(
            right - canvas.u(58.0),
            cy,
            *label,
            canvas.u(12.0),
            420,
            style.faint,
            TextAnchor::End,
            Some(canvas.u(80.0)),
        );
        // Lucid streak side values: labelLarge with tabular figures.
        canvas.tabular_text_at(
            right,
            cy,
            value.to_string(),
            canvas.u(13.0),
            560,
            style.ink,
            TextAnchor::End,
            None,
        );
    }
    // Last days that fit along the bottom edge.
    let cell = canvas.u(12.0);
    let gap = canvas.u(4.0);
    let bottom_y = canvas.h - canvas.u(14.0) - cell;
    let max_count = (((canvas.w - canvas.u(32.0) + gap) / (cell + gap)).floor() as usize).max(1);
    let start = report.days.len().saturating_sub(max_count);
    let shown = &report.days[start..];
    let total_w = shown.len() as f32 * cell + shown.len().saturating_sub(1) as f32 * gap;
    let x0 = (canvas.w - total_w) * 0.5;
    for (index, day) in shown.iter().enumerate() {
        let x = x0 + index as f32 * (cell + gap);
        canvas.rect(
            x,
            bottom_y,
            cell,
            cell,
            canvas.u(3.0),
            github_level_color(day.level, style),
        );
        // Lucid streak cells are click-only (profile), no hover day state.
    }
}
