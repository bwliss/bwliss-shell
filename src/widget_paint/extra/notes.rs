// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Notes widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Notes
// ---------------------------------------------------------------------------

fn paint_notes_lined_header(canvas: &mut Canvas, style: &Style, inst: &WidgetInstance) {
    let pad = canvas.u(20.0);
    canvas.icon("sticky_note_2", pad, canvas.u(14.0), canvas.u(18.0), style.accent, 1.0);
    canvas.text_at(pad + canvas.u(26.0), canvas.u(23.0), "Note", canvas.u(15.0), 600, style.ink, TextAnchor::Start, None);
    let words = note_word_count(&inst.opts.note_text);
    if words > 0 {
        canvas.text_at(
            canvas.w - pad,
            canvas.u(23.0),
            if words == 1 { "1 word".to_string() } else { format!("{words} words") },
            canvas.u(12.0),
            520,
            style.faint,
            TextAnchor::End,
            None,
        );
    }
}

fn note_footer(canvas: &mut Canvas, style: &Style, inst: &WidgetInstance, ctx: &PaintContext<'_>) {
    if inst.opts.note_edited_ms == 0 {
        return;
    }
    let now_ms = if ctx.data.frame_ms > 0 { ctx.data.frame_ms } else { (ctx.data.now.naive_unix_seconds().max(0) as u64) * 1000 };
    let ago = note_edited_ago(inst.opts.note_edited_ms, now_ms);
    let footer = if ago.ends_with("d ago") && now_ms > inst.opts.note_edited_ms + 86400_000 {
        let dt = DateTime::from_unix((inst.opts.note_edited_ms / 1000) as i64, 0);
        format!("edited {} {}", dt.day, dt.short_month_name())
    } else {
        ago
    };
    if !footer.is_empty() {
        canvas.text_at(
            canvas.u(20.0),
            canvas.h - canvas.u(14.0),
            footer,
            canvas.u(11.0),
            500,
            style.faint,
            TextAnchor::Start,
            Some(canvas.w - canvas.u(40.0)),
        );
    }
}

pub fn paint_notes(canvas: &mut Canvas, inst: &WidgetInstance, style: &Style, ctx: &PaintContext<'_>) {
    let pad = canvas.u(20.0);
    let headline = inst.variant == "headline";
    let lined = inst.variant == "lined";
    let text = inst.opts.note_text.trim();
    if lined {
        paint_notes_lined_header(canvas, style, inst);
    }
    if text.is_empty() {
        canvas.text_at(
            pad,
            if lined { canvas.u(70.0) } else { canvas.u(42.0) },
            if headline { "Headline" } else { "Jot something down" },
            canvas.u(if headline { 28.0 } else { 15.0 }),
            500,
            style.faint,
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0),
        );
        note_footer(canvas, style, inst, ctx);
        return;
    }
    if headline {
        // One line, sized to fill the card width (then height-clamped).
        let first_line = text.lines().next().unwrap_or(text);
        let mut size = canvas.u(64.0);
        while size > canvas.u(14.0) && text_width(first_line, size, 620) > canvas.w - pad * 2.0 {
            size -= canvas.u(2.0);
        }
        let size = size.min((canvas.h * 0.62 / 1.32).max(canvas.u(14.0)));
        canvas.text_at(
            pad,
            canvas.h * 0.5,
            first_line.to_string(),
            size,
            620,
            style.ink,
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0),
        );
        note_footer(canvas, style, inst, ctx);
        return;
    }
    let size = if inst.variant == "sticky" { canvas.u(17.0) } else { canvas.u(14.0) };
    let weight = if inst.variant == "sticky" { 480 } else { 420 };
    let top = if lined { canvas.u(48.0) } else { pad };
    let lines = wrap_text(text, size, weight, canvas.w - pad * 2.0);
    if lined {
        // Rules under each text line.
        let lh = line_height(size);
        for i in 0..lines.len() {
            let ry = top + lh * (i as f32 + 1.0) + 1.0;
            if ry < canvas.h - canvas.u(24.0) {
                canvas.rect(pad, ry, canvas.w - pad * 2.0, 1.0, 0.5, with_alpha(style.ink, 0.10));
            }
        }
    }
    let lh = line_height(size);
    let max_lines = (((canvas.h - top - canvas.u(34.0)) / lh).floor().max(1.0)) as usize;
    for (i, line) in lines.iter().take(max_lines).enumerate() {
        if line.is_empty() {
            continue;
        }
        canvas.text_top(
            pad,
            top + lh * i as f32,
            line.clone(),
            size,
            weight,
            style.ink,
            TextAnchor::Start,
            Some(canvas.w - pad * 2.0),
            false,
        );
    }
    note_footer(canvas, style, inst, ctx);
}

