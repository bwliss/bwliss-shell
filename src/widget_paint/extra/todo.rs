// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Todo widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Todo
// ---------------------------------------------------------------------------

fn paint_todo_adder(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    // Lucid adder pill: always under the list (draft shows while editing).
    let editing = ctx
        .editing_user
        .filter(|(uid, _)| *uid == inst.uid.as_str());
    let x = canvas.u(10.0);
    let w = (canvas.w - x * 2.0).max(1.0);
    let h = canvas.u(44.0);
    let y = canvas.h - canvas.u(10.0) - h;
    let cy = y + h * 0.5;
    let fill = if editing.is_some() {
        with_alpha(style.accent, 0.14)
    } else {
        with_alpha(style.ink, 0.06)
    };
    if editing.is_some() {
        canvas.items.push(DrawItem::Rect {
            x,
            y,
            w,
            h,
            radii: [h * 0.5; 4],
            fill,
            border: Some((2.0, style.accent)),
        });
    } else {
        canvas.rect(x, y, w, h, h * 0.5, fill);
    }
    canvas.icon_centered(
        "add",
        x + canvas.u(24.0),
        cy,
        canvas.u(20.0),
        if editing.is_some() {
            style.accent
        } else {
            style.dim
        },
        1.0,
    );
    let text_x = x + canvas.u(44.0);
    let max_w = (x + w - text_x - canvas.u(12.0)).max(1.0);
    let size = canvas.u(14.0);
    match editing {
        Some((_, draft)) if !draft.is_empty() => {
            if let Some((sx, sw)) = inline_selection_band(
                draft,
                ctx.editing_cursor,
                ctx.editing_anchor,
                text_x,
                max_w,
                size,
                420,
            ) {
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
            canvas.text_at(
                text_x,
                cy,
                draft.to_string(),
                size,
                420,
                style.ink,
                TextAnchor::Start,
                Some(max_w),
            );
            let caret_x = inline_caret_x(draft, ctx.editing_cursor, text_x, size, 420)
                .clamp(text_x, text_x + max_w);
            let lh = line_height(size);
            canvas.rect(
                caret_x,
                cy - lh * 0.5,
                canvas.u(1.5).max(1.0),
                lh,
                1.0,
                style.accent,
            );
        }
        Some(_) => {
            canvas.text_at(
                text_x,
                cy,
                "Type, then Enter",
                size,
                420,
                style.faint,
                TextAnchor::Start,
                Some(max_w),
            );
            let lh = line_height(size);
            canvas.rect(
                text_x,
                cy - lh * 0.5,
                canvas.u(1.5).max(1.0),
                lh,
                1.0,
                style.accent,
            );
        }
        None => {
            canvas.text_at(
                text_x,
                cy,
                "Add a task",
                size,
                420,
                style.faint,
                TextAnchor::Start,
                Some(max_w),
            );
        }
    }
    canvas.widget_target(WidgetAction::TodoAdd, x, y, w, h);
}

/// Shared Lucid header: 28dp animated progress ring with its glyph, title
/// over a dim subtitle. Returns the header bottom y.
fn paint_todo_header(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
    focus: bool,
) -> f32 {
    let items = &inst.opts.todo_items;
    let anim = ctx.todo_state(&inst.uid);
    let pad = canvas.u(18.0);
    let ring_d = canvas.u(28.0);
    let raw_frac = if items.is_empty() {
        0.0
    } else {
        TodoItem::done_count(items) as f32 / items.len() as f32
    };
    let frac = anim.map_or(raw_frac, |a| a.ring);
    let pulse = anim.map_or(0.0, |a| a.pulse);
    let ring_cy = canvas.u(12.0) + canvas.u(18.0);
    let ring_draw_d = ring_d * (1.0 + 0.10 * (pulse * std::f32::consts::PI).sin().max(0.0));
    canvas.circular_progress(
        pad + ring_d * 0.5,
        ring_cy,
        ring_draw_d,
        canvas.u(3.5),
        frac,
        style.accent,
        with_alpha(style.ink, 0.12),
        false,
    );
    canvas.icon_centered(
        if focus { "flag" } else { "checklist" },
        pad + ring_d * 0.5,
        ring_cy,
        canvas.u(15.0) * (1.0 + 0.08 * pulse),
        style.accent,
        1.0,
    );
    let col_x = pad + ring_d + canvas.u(10.0);
    let title_size = canvas.u(16.0);
    let sub_size = canvas.u(11.0);
    let col_h = line_height(title_size) - canvas.u(3.0) + line_height(sub_size);
    let top = ring_cy - col_h * 0.5;
    canvas.text_at(
        col_x,
        top + line_height(title_size) * 0.5,
        if focus { "Up next" } else { "To-do" },
        title_size,
        620,
        style.ink,
        TextAnchor::Start,
        None,
    );
    if !items.is_empty() {
        let open = items.len() - TodoItem::done_count(items);
        let sub = if focus {
            if open == 0 {
                "all done".to_string()
            } else {
                let idx = anim.map_or(0, |a| a.focus_index.min(open.saturating_sub(1)));
                if open > 1 {
                    format!("{} of {open} left", idx + 1)
                } else {
                    "1 left".to_string()
                }
            }
        } else {
            format!("{} of {} done", TodoItem::done_count(items), items.len())
        };
        canvas.text_at(
            col_x,
            top + line_height(title_size) - canvas.u(3.0) + line_height(sub_size) * 0.5,
            sub,
            sub_size,
            520,
            style.dim,
            TextAnchor::Start,
            None,
        );
    }
    // Spatial chevrons in Up next header when there are multiple open tasks.
    if focus {
        let open = items.len() - TodoItem::done_count(items);
        if open > 1 {
            let idx = anim.map_or(0, |a| a.focus_index.min(open.saturating_sub(1)));
            let btn_d = canvas.u(26.0);
            let gap = canvas.u(4.0);
            let right_x = canvas.w - pad - btn_d;
            let left_x = right_x - gap - btn_d;
            let by = ring_cy - btn_d * 0.5;
            let prev_hot = ctx.hovered_uid == Some(inst.uid.as_str())
                && ctx.hovered_action == Some(WidgetAction::TodoFocusPrev);
            let next_hot = ctx.hovered_uid == Some(inst.uid.as_str())
                && ctx.hovered_action == Some(WidgetAction::TodoFocusNext);
            let can_prev = idx > 0;
            let can_next = idx + 1 < open;
            canvas.rect(
                left_x,
                by,
                btn_d,
                btn_d,
                btn_d * 0.5,
                with_alpha(style.ink, if prev_hot && can_prev { 0.14 } else { 0.06 }),
            );
            canvas.icon_centered(
                "chevron_left",
                left_x + btn_d * 0.5,
                ring_cy,
                canvas.u(16.0),
                if can_prev {
                    style.ink
                } else {
                    with_alpha(style.dim, 0.45)
                },
                1.0,
            );
            canvas.widget_target(WidgetAction::TodoFocusPrev, left_x, by, btn_d, btn_d);

            canvas.rect(
                right_x,
                by,
                btn_d,
                btn_d,
                btn_d * 0.5,
                with_alpha(style.ink, if next_hot && can_next { 0.14 } else { 0.06 }),
            );
            canvas.icon_centered(
                "chevron_right",
                right_x + btn_d * 0.5,
                ring_cy,
                canvas.u(16.0),
                if can_next {
                    style.ink
                } else {
                    with_alpha(style.dim, 0.45)
                },
                1.0,
            );
            canvas.widget_target(WidgetAction::TodoFocusNext, right_x, by, btn_d, btn_d);
        }
    }
    canvas.u(12.0) + canvas.u(36.0)
}

fn paint_todo_list(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let items = &inst.opts.todo_items;
    let hide_done = inst.opts.hide_done;
    let shown = TodoItem::shown(items, hide_done);
    let anim = ctx.todo_state(&inst.uid);
    let head_bottom = paint_todo_header(canvas, inst, style, ctx, false);
    let row_x = canvas.u(10.0);
    let row_w = (canvas.w - row_x * 2.0).max(1.0);
    let mut y = head_bottom + canvas.u(8.0);
    let row_h = canvas.u(44.0);
    let list_bottom = canvas.h - canvas.u(10.0) - canvas.u(44.0) - canvas.u(8.0);
    let has_exiting = anim.is_some_and(|a| !a.exiting.is_empty());
    if shown.is_empty() && !has_exiting {
        // Centred empty column (Lucid): glyph over dim text.
        let area_h = (list_bottom - y).max(1.0);
        let icon_d = canvas.u(30.0);
        let text_size = canvas.u(14.0);
        let col_h = icon_d + canvas.u(6.0) + line_height(text_size);
        let top = y + ((area_h - col_h) * 0.5).max(0.0);
        canvas.icon_centered(
            if items.is_empty() {
                "edit_note"
            } else {
                "task_alt"
            },
            canvas.w * 0.5,
            top + icon_d * 0.5,
            icon_d,
            style.faint,
            1.0,
        );
        canvas.text_at(
            canvas.w * 0.5,
            top + icon_d + canvas.u(6.0) + line_height(text_size) * 0.5,
            if items.is_empty() {
                "Nothing on the list"
            } else {
                "Everything's done"
            },
            text_size,
            520,
            style.dim,
            TextAnchor::Center,
            Some(row_w),
        );
        paint_todo_adder(canvas, inst, style, ctx);
        return;
    }
    let shown_len = shown.len();
    for (row_idx, &(at, item)) in shown.iter().enumerate() {
        let task_anim = anim.and_then(|a| a.tasks.iter().find(|t| t.index == at));
        let enter_raw = task_anim.map_or(1.0, |t| t.enter);
        let enter_t = enter_raw.clamp(0.0, 1.0);
        let cur_h = row_h * enter_t;
        if cur_h < 2.0 || y + cur_h > list_bottom + row_h * 0.25 {
            continue;
        }
        let slide_y = (1.0 - enter_raw) * canvas.u(10.0);
        let ry = y + slide_y;
        let alpha = enter_t;
        let hover_t = task_anim.map_or(0.0, |t| t.hover);
        let strike_t = task_anim.map_or(if item.done { 1.0 } else { 0.0 }, |t| t.strike);
        let cb_state = task_anim.map_or_else(
            || {
                let v = if item.done { 1.0 } else { 0.0 };
                glint::checkbox::CheckboxState {
                    fill: v,
                    check: v,
                    press: 1.0,
                    hover: hover_t,
                    ripple: 1.0,
                    ripple_active: false,
                }
            },
            |t| {
                let mut s = t.checkbox;
                s.hover = s.hover.max(hover_t);
                s
            },
        );
        let r_top = if row_idx == 0 {
            canvas.u(16.0)
        } else {
            canvas.u(4.0)
        };
        let r_bot = if row_idx + 1 == shown_len {
            canvas.u(16.0)
        } else {
            canvas.u(4.0)
        };
        canvas.rect_radii(
            row_x,
            ry,
            row_w,
            cur_h,
            [r_top, r_top, r_bot, r_bot],
            with_alpha(style.ink, (0.06 + 0.05 * hover_t) * alpha),
        );
        let cy = ry + cur_h * 0.5;
        let box_d = canvas.u(20.0);
        let box_x = row_x + canvas.u(12.0);
        canvas.items.push(DrawItem::Checkbox {
            cx: box_x + box_d * 0.5,
            cy,
            size: box_d,
            state: cb_state,
            accent: with_alpha(style.accent, style.accent[3] * alpha),
            on_accent: with_alpha(style.fg_accent, style.fg_accent[3] * alpha),
            outline: with_alpha(style.dim, style.dim[3] * alpha),
        });
        let tx = row_x + canvas.u(44.0);
        let del_x = row_x + row_w - canvas.u(4.0) - canvas.u(30.0);
        let max_w = (del_x - canvas.u(4.0) - tx).max(1.0);
        let text_color = [
            style.ink[0] + (style.faint[0] - style.ink[0]) * strike_t,
            style.ink[1] + (style.faint[1] - style.ink[1]) * strike_t,
            style.ink[2] + (style.faint[2] - style.ink[2]) * strike_t,
            (style.ink[3] + (style.faint[3] - style.ink[3]) * strike_t) * alpha,
        ];
        let text_size = canvas.u(14.0);
        canvas.text_at(
            tx,
            cy,
            item.text.clone(),
            text_size,
            520,
            text_color,
            TextAnchor::Start,
            Some(max_w),
        );
        if strike_t > 0.01 {
            let tw =
                text_width(&fit_text(&item.text, text_size, 520, max_w), text_size, 520).min(max_w);
            let sw = tw * strike_t;
            canvas.rect(
                tx,
                cy - 0.75,
                sw,
                1.5,
                0.75,
                with_alpha(style.faint, style.faint[3] * alpha),
            );
        }
        canvas.widget_target(WidgetAction::TodoToggle(at), row_x, ry, row_w, cur_h);
        if hover_t > 0.02 {
            let del_hot = ctx.hovered_uid == Some(inst.uid.as_str())
                && ctx.hovered_action == Some(WidgetAction::TodoDelete(at));
            canvas.icon_centered(
                "close",
                del_x + canvas.u(15.0),
                cy,
                canvas.u(18.0),
                with_alpha(if del_hot { style.ink } else { style.dim }, hover_t * alpha),
                1.0,
            );
        }
        canvas.widget_target(
            WidgetAction::TodoDelete(at),
            del_x,
            cy - canvas.u(15.0),
            canvas.u(30.0),
            canvas.u(30.0),
        );
        y += cur_h + canvas.u(2.0) * enter_t;
    }

    // Smooth exit collapse/slide for recently dismissed tasks.
    if let Some(a) = anim {
        for ex in &a.exiting {
            let t = ex.enter.clamp(0.0, 1.0);
            if t <= 0.02 || y > list_bottom {
                continue;
            }
            let cur_h = row_h * t;
            let slide_x = (1.0 - t) * canvas.u(22.0);
            canvas.rect(
                row_x + slide_x,
                y,
                (row_w - slide_x).max(1.0),
                cur_h,
                canvas.u(10.0) * t,
                with_alpha(style.ink, 0.05 * t),
            );
            let cy = y + cur_h * 0.5;
            let tx = row_x + slide_x + canvas.u(44.0);
            let max_w = (row_x + row_w - canvas.u(14.0) - tx).max(1.0);
            canvas.text_at(
                tx,
                cy,
                ex.text.clone(),
                canvas.u(14.0),
                520,
                with_alpha(if ex.done { style.faint } else { style.ink }, t * 0.8),
                TextAnchor::Start,
                Some(max_w),
            );
            y += cur_h + canvas.u(2.0) * t;
        }
    }
    paint_todo_adder(canvas, inst, style, ctx);
}

fn paint_todo_focus(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let items = &inst.opts.todo_items;
    let anim = ctx.todo_state(&inst.uid);
    let pad = canvas.u(18.0);
    let head_bottom = paint_todo_header(canvas, inst, style, ctx, true);
    let focus_bottom = canvas.h - canvas.u(10.0) - canvas.u(44.0) - canvas.u(8.0);
    let open_items: Vec<(usize, &str)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| !it.done)
        .map(|(i, it)| (i, it.text.as_str()))
        .collect();
    let open = open_items.len();
    let btn_h = canvas.u(32.0);
    let btn_y = focus_bottom - btn_h;
    let dots_h = if open > 1 { canvas.u(14.0) } else { 0.0 };
    let area_top = head_bottom + canvas.u(4.0);
    let area_bottom = if open > 0 {
        btn_y - dots_h - canvas.u(4.0)
    } else {
        focus_bottom
    };
    let area_h = (area_bottom - area_top).max(canvas.u(20.0));
    let area_w = (canvas.w - pad * 2.0).max(1.0);

    if open_items.is_empty() {
        let empty = if items.is_empty() {
            "Add the one thing that matters next."
        } else {
            "All clear."
        };
        let pulse = anim.map_or(0.0, |a| a.pulse);
        let mut size =
            canvas.u(24.0) * (1.0 + 0.04 * (pulse * std::f32::consts::PI).sin().max(0.0));
        loop {
            let lines = wrap_text(empty, size, 560, area_w);
            if line_height(size) * lines.len().min(3) as f32 <= area_h || size <= canvas.u(14.0) {
                break;
            }
            size -= canvas.u(2.0);
        }
        let lines = wrap_text(empty, size, 560, area_w);
        let shown: Vec<&String> = lines.iter().take(3).collect();
        let block_h = line_height(size) * shown.len().max(1) as f32;
        let mut ly = area_top + (area_h - block_h) * 0.5 + line_height(size) * 0.5;
        for line in &shown {
            canvas.text_at(
                pad,
                ly,
                (*line).clone(),
                size,
                560,
                style.dim,
                TextAnchor::Start,
                Some(area_w),
            );
            ly += line_height(size);
        }
        paint_todo_adder(canvas, inst, style, ctx);
        return;
    }

    // Spatial horizontal carousel over open tasks with depth/scale/opacity parallax.
    let active_idx = anim.map_or(0, |a| a.focus_index.min(open - 1));
    let focus_offset = anim.map_or(active_idx as f32, |a| a.focus_offset);
    let span = canvas.w.max(120.0);
    for (idx, (_, text)) in open_items.iter().enumerate() {
        let rel = idx as f32 - focus_offset;
        if rel.abs() > 1.25 {
            continue;
        }
        let proximity = (1.0 - rel.abs().clamp(0.0, 1.0)).powf(1.35);
        let alpha = proximity;
        if alpha <= 0.02 {
            continue;
        }
        let depth_scale = 0.88 + 0.12 * proximity;
        let dx = rel * span * 0.92;
        let mut size = canvas.u(24.0) * depth_scale;
        loop {
            let lines = wrap_text(text, size, 560, area_w);
            let shown = lines.len().min(3);
            if line_height(size) * shown as f32 <= area_h || size <= canvas.u(13.0) {
                break;
            }
            size -= canvas.u(1.5);
        }
        let lines = wrap_text(text, size, 560, area_w);
        let shown: Vec<&String> = lines.iter().take(3).collect();
        let block_h = line_height(size) * shown.len().max(1) as f32;
        let mut ly = area_top + (area_h - block_h) * 0.5 + line_height(size) * 0.5;
        let color = with_alpha(style.ink, style.ink[3] * alpha);
        for line in &shown {
            canvas.text_at(
                pad + dx,
                ly,
                (*line).clone(),
                size,
                560,
                color,
                TextAnchor::Start,
                Some(area_w),
            );
            ly += line_height(size);
        }
    }
    // Click-drag track area across the focus task text.
    canvas.widget_target(WidgetAction::TodoFocusTrack, pad, area_top, area_w, area_h);

    // Material 3 stretching pill pagination dots when multiple open tasks exist.
    if open > 1 {
        let dot_h = canvas.u(5.0).max(4.0);
        let gap = canvas.u(5.0).max(4.0);
        let active_w = canvas.u(16.0).max(12.0);
        let dot_w = dot_h;
        let total_w = active_w + dot_w * (open - 1) as f32 + gap * (open - 1) as f32;
        let mut dx = canvas.w * 0.5 - total_w * 0.5;
        let dy = btn_y - canvas.u(10.0) - dot_h * 0.5;
        for i in 0..open {
            let act = (1.0 - (i as f32 - focus_offset).abs()).clamp(0.0, 1.0);
            let w = dot_w + (active_w - dot_w) * act;
            let color = [
                style.dim[0] + (style.accent[0] - style.dim[0]) * act,
                style.dim[1] + (style.accent[1] - style.dim[1]) * act,
                style.dim[2] + (style.accent[2] - style.dim[2]) * act,
                0.35 + 0.65 * act,
            ];
            canvas.rect(dx, dy, w, dot_h, dot_h * 0.5, color);
            dx += w + gap;
        }
    }

    let (active_at, _) = open_items[active_idx];
    let chip = |canvas: &mut Canvas,
                x: f32,
                icon: &'static str,
                label: &str,
                fill: Rgba,
                fg: Rgba|
     -> f32 {
        let icon_d = canvas.u(16.0);
        let w = icon_d + canvas.u(6.0) + text_width(label, canvas.u(14.0), 620) + canvas.u(24.0);
        canvas.rect(x, btn_y, w, btn_h, btn_h * 0.5, fill);
        canvas.icon_centered(
            icon,
            x + canvas.u(12.0) + icon_d * 0.5,
            btn_y + btn_h * 0.5,
            icon_d,
            fg,
            1.0,
        );
        canvas.text_at(
            x + canvas.u(12.0) + icon_d + canvas.u(6.0),
            btn_y + btn_h * 0.5,
            label.to_string(),
            canvas.u(14.0),
            620,
            fg,
            TextAnchor::Start,
            None,
        );
        w
    };
    let done_hot = ctx.hovered_uid == Some(inst.uid.as_str())
        && ctx.hovered_action == Some(WidgetAction::TodoToggle(active_at));
    let done_w = chip(
        canvas,
        pad,
        "check",
        "Done",
        if done_hot {
            with_alpha(style.accent, 0.90)
        } else {
            style.accent
        },
        style.fg_accent,
    );
    canvas.widget_target(
        WidgetAction::TodoToggle(active_at),
        pad,
        btn_y,
        done_w,
        btn_h,
    );
    if open > 1 {
        let later_hot = ctx.hovered_uid == Some(inst.uid.as_str())
            && ctx.hovered_action == Some(WidgetAction::TodoLater(active_at));
        let later_x = pad + done_w + canvas.u(8.0);
        let later_w = chip(
            canvas,
            later_x,
            "schedule",
            "Later",
            with_alpha(style.ink, if later_hot { 0.16 } else { 0.10 }),
            style.ink,
        );
        canvas.widget_target(
            WidgetAction::TodoLater(active_at),
            later_x,
            btn_y,
            later_w,
            btn_h,
        );
    }
    paint_todo_adder(canvas, inst, style, ctx);
}

pub fn paint_todo(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    if inst.variant == "focus" {
        paint_todo_focus(canvas, inst, style, ctx);
    } else {
        paint_todo_list(canvas, inst, style, ctx);
    }
}
