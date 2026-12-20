// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Todo widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Todo
// ---------------------------------------------------------------------------

fn paint_todo_list(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, _ctx: &PaintContext<'_>) {
    let items = &inst.opts.todo_items;
    let hide_done = inst.opts.hide_done;
    let shown = TodoItem::shown(items, hide_done);
    let pad = canvas.u(16.0);
    // Header: progress ring + title + count.
    let ring_d = canvas.u(28.0);
    let frac = if items.is_empty() { 0.0 } else { TodoItem::done_count(items) as f32 / items.len() as f32 };
    canvas.circular_progress(pad + ring_d * 0.5, canvas.u(14.0) + ring_d * 0.5, ring_d, canvas.u(3.5), frac, style.accent, with_alpha(style.ink, 0.12), false);
    canvas.icon_centered("checklist", pad + ring_d * 0.5, canvas.u(14.0) + ring_d * 0.5, canvas.u(14.0), style.accent, 1.0);
    canvas.text_at(
        pad + ring_d + canvas.u(10.0),
        canvas.u(14.0) + ring_d * 0.5,
        "To-do",
        canvas.u(16.0),
        620,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let open = items.len() - TodoItem::done_count(items);
    canvas.text_at(
        canvas.w - pad,
        canvas.u(14.0) + ring_d * 0.5,
        if open == 0 {
            "All done".to_string()
        } else {
            format!("{open} open")
        },
        canvas.u(12.5),
        520,
        style.faint,
        TextAnchor::End,
        None,
    );
    let mut y = canvas.u(54.0);
    let row_h = canvas.u(40.0);
    if shown.is_empty() {
        canvas.text_at(
            pad,
            y + canvas.u(20.0),
            if items.is_empty() { "Nothing here yet" } else { "All done" },
            canvas.u(14.0),
            520,
            style.faint,
            TextAnchor::Start,
            None,
        );
        return;
    }
    for &(at, item) in shown.iter() {
        if y + row_h > canvas.h - canvas.u(8.0) {
            break;
        }
        let cy = y + row_h * 0.5;
        let box_d = canvas.u(20.0);
        let box_x = pad + canvas.u(4.0);
        if item.done {
            canvas.rect(box_x, cy - box_d * 0.5, box_d, box_d, canvas.u(6.0), style.accent);
            canvas.icon_centered("check", box_x + box_d * 0.5, cy, canvas.u(15.0), style.fg_accent, 1.0);
        } else {
            canvas.items.push(DrawItem::Rect {
                x: box_x,
                y: cy - box_d * 0.5,
                w: box_d,
                h: box_d,
                radii: [canvas.u(6.0); 4],
                fill: CLEAR,
                border: Some((2.0, style.dim)),
            });
        }
        let tx = box_x + box_d + canvas.u(12.0);
        let max_w = canvas.w - tx - pad;
        let color = if item.done { style.faint } else { style.ink };
        canvas.text_at(tx, cy, item.text.clone(), canvas.u(14.5), 520, color, TextAnchor::Start, Some(max_w));
        if item.done {
            let tw = text_width(&fit_text(&item.text, canvas.u(14.5), 520, max_w), canvas.u(14.5), 520);
            canvas.rect(tx, cy - 0.75, tw.min(max_w), 1.5, 0.75, style.faint);
        }
        canvas.widget_target(WidgetAction::TodoToggle(at), pad, y, canvas.w - pad * 2.0, row_h);
        y += row_h;
    }
}

fn paint_todo_focus(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, _ctx: &PaintContext<'_>) {
    let items = &inst.opts.todo_items;
    let pad = canvas.u(20.0);
    canvas.icon("flag", pad, canvas.u(14.0), canvas.u(18.0), style.accent, 1.0);
    canvas.text_at(
        pad + canvas.u(26.0),
        canvas.u(23.0),
        "Next up",
        canvas.u(15.0),
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    match TodoItem::next_up(items) {
        None => {
            canvas.icon_centered("check_circle", canvas.w * 0.5, canvas.h * 0.42, canvas.u(40.0), style.accent, 1.0);
            canvas.text_at(canvas.w * 0.5, canvas.h * 0.62, "All done", canvas.u(18.0), 620, style.ink, TextAnchor::Center, None);
        }
        Some((at, text)) => {
            let lines = wrap_text(text, canvas.u(24.0), 640, canvas.w - pad * 2.0);
            let lh = line_height(canvas.u(24.0));
            for (i, line) in lines.iter().take(3).enumerate() {
                canvas.text_top(pad, canvas.u(52.0) + lh * i as f32, line.clone(), canvas.u(24.0), 640, style.ink, TextAnchor::Start, Some(canvas.w - pad * 2.0), false);
            }
            let open = items.len() - TodoItem::done_count(items);
            canvas.text_at(
                pad,
                canvas.h - canvas.u(64.0),
                format!("{open} remaining"),
                canvas.u(13.0),
                520,
                style.dim,
                TextAnchor::Start,
                None,
            );
            // Done / Later buttons.
            let btn_h = canvas.u(38.0);
            let btn_y = canvas.h - pad - btn_h;
            let gap = canvas.u(10.0);
            let btn_w = (canvas.w - pad * 2.0 - gap) * 0.5;
            canvas.rect(pad, btn_y, btn_w, btn_h, btn_h * 0.5, style.accent);
            canvas.text_at(pad + btn_w * 0.5, btn_y + btn_h * 0.5, "Done", canvas.u(14.0), 620, style.fg_accent, TextAnchor::Center, None);
            canvas.widget_target(WidgetAction::TodoToggle(at), pad, btn_y, btn_w, btn_h);
            let later_x = pad + btn_w + gap;
            canvas.rect(later_x, btn_y, btn_w, btn_h, btn_h * 0.5, with_alpha(style.ink, 0.10));
            canvas.text_at(later_x + btn_w * 0.5, btn_y + btn_h * 0.5, "Later", canvas.u(14.0), 620, style.ink, TextAnchor::Center, None);
            canvas.widget_target(WidgetAction::TodoLater(at), later_x, btn_y, btn_w, btn_h);
        }
    }
}

pub fn paint_todo(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    if inst.variant == "focus" {
        paint_todo_focus(canvas, inst, style, ctx);
    } else {
        paint_todo_list(canvas, inst, style, ctx);
    }
}

