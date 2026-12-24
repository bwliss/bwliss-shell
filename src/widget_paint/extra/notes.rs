// SPDX-License-Identifier: LicenseRef-Unknown
//! Painting for the Notes widget kind (extracted from `extra.rs`).

use super::*;

// ---------------------------------------------------------------------------
// Notes
// ---------------------------------------------------------------------------

fn paint_notes_lined_header(canvas: &mut Canvas, style: &Style, inst: &WidgetInstance) {
    let pad = canvas.u(20.0);
    canvas.icon(
        "sticky_note_2",
        pad,
        canvas.u(14.0),
        canvas.u(18.0),
        style.accent,
        1.0,
    );
    canvas.text_at(
        pad + canvas.u(26.0),
        canvas.u(23.0),
        "Note",
        canvas.u(15.0),
        600,
        style.ink,
        TextAnchor::Start,
        None,
    );
    let words = note_word_count(&inst.opts.note_text);
    if words > 0 {
        canvas.text_at(
            canvas.w - pad,
            canvas.u(23.0),
            if words == 1 {
                "1 word".to_string()
            } else {
                format!("{words} words")
            },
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
    let now_ms = if ctx.data.frame_ms > 0 {
        ctx.data.frame_ms
    } else {
        (ctx.data.now.naive_unix_seconds().max(0) as u64) * 1000
    };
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

/// One wrapped display line of a Notes body with its original byte span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteTextLine {
    pub text: String,
    pub start_byte: usize,
    pub end_byte: usize,
}

/// Lay out a Notes body into wrapped lines while preserving each line's
/// byte range in the source text (used by both painting and pointer caret
/// placement so selection highlights and clicks agree).
pub fn note_text_lines(text: &str, size: f32, weight: u16, max_width: f32) -> Vec<NoteTextLine> {
    if max_width <= 0.0 || size <= 0.0 {
        return vec![NoteTextLine {
            text: String::new(),
            start_byte: 0,
            end_byte: 0,
        }];
    }
    let mut lines = Vec::new();
    let mut para_start = 0usize;
    for para in text.split('\n') {
        let para_end = para_start + para.len();
        let mut words: Vec<(usize, usize)> = Vec::new();
        let mut word_start: Option<usize> = None;
        for (index, ch) in para.char_indices() {
            if ch.is_whitespace() {
                if let Some(start) = word_start.take() {
                    words.push((start, index));
                }
            } else if word_start.is_none() {
                word_start = Some(index);
            }
        }
        if let Some(start) = word_start.take() {
            words.push((start, para.len()));
        }
        if words.is_empty() {
            lines.push(NoteTextLine {
                text: para.to_string(),
                start_byte: para_start,
                end_byte: para_end,
            });
        } else {
            let mut line_start = words[0].0;
            let mut line_end = words[0].1;
            for &(ws, we) in &words[1..] {
                if text_width(&para[line_start..we], size, weight) <= max_width {
                    line_end = we;
                } else {
                    lines.push(NoteTextLine {
                        text: para[line_start..line_end].to_string(),
                        start_byte: para_start + line_start,
                        end_byte: para_start + line_end,
                    });
                    line_start = ws;
                    line_end = we;
                }
            }
            lines.push(NoteTextLine {
                text: para[line_start..line_end].to_string(),
                start_byte: para_start + line_start,
                end_byte: para_start + line_end,
            });
        }
        para_start = para_end + 1;
    }
    if lines.is_empty() {
        lines.push(NoteTextLine {
            text: String::new(),
            start_byte: 0,
            end_byte: 0,
        });
    }
    lines
}

fn note_line_selection_band(
    line: &NoteTextLine,
    selection: (usize, usize),
    origin_x: f32,
    size: f32,
    weight: u16,
    max_w: f32,
) -> Option<(f32, f32)> {
    let start = selection.0.max(line.start_byte);
    let end = selection.1.min(line.end_byte);
    if end <= start || start < line.start_byte || end > line.end_byte {
        return None;
    }
    let rel_start = start - line.start_byte;
    let rel_end = end - line.start_byte;
    if !line.text.is_char_boundary(rel_start) || !line.text.is_char_boundary(rel_end) {
        return None;
    }
    let sx = origin_x + text_width(&line.text[..rel_start], size, weight);
    let ex = origin_x + text_width(&line.text[..rel_end], size, weight);
    ((ex - sx) > 0.5).then_some((sx, (ex - sx).min(max_w.max(0.0))))
}

fn note_line_caret_x(
    line: &NoteTextLine,
    cursor: usize,
    origin_x: f32,
    size: f32,
    weight: u16,
    max_w: f32,
) -> f32 {
    let mut rel = cursor.saturating_sub(line.start_byte).min(line.text.len());
    while rel > 0 && !line.text.is_char_boundary(rel) {
        rel -= 1;
    }
    (origin_x + text_width(&line.text[..rel], size, weight))
        .clamp(origin_x, origin_x + max_w.max(0.0))
}

pub fn paint_notes(
    canvas: &mut Canvas,
    inst: &WidgetInstance,
    style: &Style,
    ctx: &PaintContext<'_>,
) {
    let pad = canvas.u(20.0);
    let headline = inst.variant == "headline";
    let lined = inst.variant == "lined";
    // Inline editor hit area (Lucid TextEdit scroller): click focuses,
    // click-drag still moves the card via the frame grab.
    let edit_top = if lined { canvas.u(48.0) } else { pad };
    canvas.widget_target(
        WidgetAction::NotesEdit,
        pad,
        edit_top,
        (canvas.w - pad * 2.0).max(1.0),
        (canvas.h - edit_top - canvas.u(34.0)).max(1.0),
    );
    let raw_text = inst.opts.note_text.as_str();
    let editing = ctx
        .editing_user
        .filter(|(uid, _)| *uid == inst.uid.as_str());
    let selection = editing.and_then(|(_, buffer)| {
        let a = clamp_text_index(buffer, ctx.editing_anchor).min(raw_text.len());
        let b = clamp_text_index(buffer, ctx.editing_cursor).min(raw_text.len());
        (a != b).then_some((a.min(b), a.max(b)))
    });
    let cursor =
        editing.map(|(_, buffer)| clamp_text_index(buffer, ctx.editing_cursor).min(raw_text.len()));
    if lined {
        paint_notes_lined_header(canvas, style, inst);
    }
    if raw_text.trim().is_empty() {
        // Lucid placeholders: headline centred ("One line, big"),
        // lined/sticky top-left in ink at 36% (no edited footer there:
        // the footer is lined-only and the note is empty anyway).
        if headline {
            canvas.text_at(
                canvas.w * 0.5,
                canvas.h * 0.5,
                "One line, big",
                canvas.u(24.0),
                500,
                with_alpha(style.ink, 0.36),
                TextAnchor::Center,
                Some(canvas.w - pad * 2.0),
            );
        } else {
            let ph_size = canvas.u(14.0);
            canvas.text_at(
                pad,
                edit_top + line_height(ph_size) * 0.5,
                if lined {
                    "Type here. It stays put across reboots."
                } else {
                    "Write something…"
                },
                ph_size,
                500,
                with_alpha(style.ink, 0.36),
                TextAnchor::Start,
                Some(canvas.w - pad * 2.0),
            );
        }
        if editing.is_some() && !headline {
            let size = canvas.u(14.0);
            let lh = line_height(size);
            canvas.rect(pad, edit_top, canvas.u(1.5).max(1.0), lh, 1.0, style.accent);
        }
        if lined {
            note_footer(canvas, style, inst, ctx);
        }
        return;
    }
    if headline {
        // Lucid fit: step down from 64dp by 2 until the wrapped text
        // fits both the scroller width and height; draw centred.
        let avail_w = canvas.w - pad * 2.0;
        let avail_h = canvas.h - pad * 2.0;
        let mut size = canvas.u(64.0);
        let mut lines = note_text_lines(raw_text, size, 620, avail_w);
        loop {
            let h = line_height(size) * lines.len().max(1) as f32;
            let widest = lines
                .iter()
                .map(|l| text_width(&l.text, size, 620))
                .fold(0.0f32, f32::max);
            if (h <= avail_h && widest <= avail_w + 0.5) || size <= canvas.u(14.0) {
                break;
            }
            size -= canvas.u(2.0);
            lines = note_text_lines(raw_text, size, 620, avail_w);
        }
        let lh = line_height(size);
        let block_h = lh * lines.len().max(1) as f32;
        let top = canvas.h * 0.5 - block_h * 0.5;
        if let Some(sel) = selection {
            for (index, line) in lines.iter().enumerate() {
                let line_w = text_width(&line.text, size, 620);
                let origin = canvas.w * 0.5 - line_w * 0.5;
                if let Some((sx, sw)) =
                    note_line_selection_band(line, sel, origin, size, 620, avail_w)
                {
                    canvas.rect(
                        sx,
                        top + lh * index as f32 + lh * 0.12,
                        sw,
                        lh * 0.76,
                        3.0,
                        with_alpha(style.accent, 0.25),
                    );
                }
            }
        }
        for (index, line) in lines.iter().enumerate() {
            if !line.text.is_empty() {
                canvas.text_at(
                    canvas.w * 0.5,
                    top + lh * index as f32 + lh * 0.5,
                    fit_text_clip(&line.text, size, 620, avail_w),
                    size,
                    620,
                    style.ink,
                    TextAnchor::Center,
                    Some(avail_w),
                );
            }
        }
        if let Some(cursor) = cursor {
            let index = lines
                .iter()
                .position(|line| cursor >= line.start_byte && cursor <= line.end_byte)
                .unwrap_or(lines.len().saturating_sub(1));
            if let Some(line) = lines.get(index) {
                let line_w = text_width(&line.text, size, 620);
                let origin = canvas.w * 0.5 - line_w * 0.5;
                let caret_x =
                    note_line_caret_x(line, cursor, origin, size, 620, line_w.max(avail_w));
                canvas.rect(
                    caret_x,
                    top + lh * index as f32,
                    canvas.u(1.5).max(1.0),
                    lh,
                    1.0,
                    style.accent,
                );
            }
        }
        return;
    }
    let size = if inst.variant == "sticky" {
        canvas.u(17.0)
    } else {
        canvas.u(14.0)
    };
    let weight = if inst.variant == "sticky" { 480 } else { 420 };
    let top = if lined { canvas.u(48.0) } else { pad };
    let avail_w = (canvas.w - pad * 2.0).max(1.0);
    let lines = note_text_lines(raw_text, size, weight, avail_w);
    let lh = line_height(size);
    if lined {
        // Rules under every line of the viewport (and content beyond
        // it), clipped to the scroller's bottom margin (30dp).
        let scroller_h = (canvas.h - top - canvas.u(30.0)).max(0.0);
        let content_h = lh * lines.len().max(1) as f32;
        let rule_count = (scroller_h.max(content_h) / lh).ceil() as usize;
        for i in 0..rule_count {
            let ry = top + lh * (i as f32 + 1.0) + 1.0;
            if ry < canvas.h - canvas.u(30.0) {
                canvas.rect(
                    pad,
                    ry,
                    canvas.w - pad * 2.0,
                    1.0,
                    0.5,
                    with_alpha(style.ink, 0.10),
                );
            }
        }
    }
    let max_lines = (((canvas.h - top - canvas.u(34.0)) / lh).floor().max(1.0)) as usize;
    if let Some(sel) = selection {
        for (index, line) in lines.iter().take(max_lines).enumerate() {
            if let Some((sx, sw)) = note_line_selection_band(line, sel, pad, size, weight, avail_w)
            {
                canvas.rect(
                    sx,
                    top + lh * index as f32 + lh * 0.12,
                    sw,
                    lh * 0.76,
                    3.0,
                    with_alpha(style.accent, 0.25),
                );
            }
        }
    }
    for (index, line) in lines.iter().take(max_lines).enumerate() {
        if line.text.is_empty() {
            continue;
        }
        canvas.text_top(
            pad,
            top + lh * index as f32,
            fit_text_clip(&line.text, size, weight, avail_w),
            size,
            weight,
            style.ink,
            TextAnchor::Start,
            Some(avail_w),
            false,
        );
    }
    if let Some(cursor) = cursor {
        let index = lines
            .iter()
            .position(|line| cursor >= line.start_byte && cursor <= line.end_byte)
            .unwrap_or(lines.len().saturating_sub(1))
            .min(max_lines.saturating_sub(1));
        if let Some(line) = lines.get(index) {
            let caret_x = note_line_caret_x(line, cursor, pad, size, weight, avail_w);
            canvas.rect(
                caret_x,
                top + lh * index as f32,
                canvas.u(1.5).max(1.0),
                lh,
                1.0,
                style.accent,
            );
        }
    }
    // Untouched variants show no footer in Lucid (lined only).
    if lined {
        note_footer(canvas, style, inst, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_lines_track_byte_ranges_and_wrap() {
        let text = "Buy milk\nCall Ana today";
        let lines = note_text_lines(text, 14.0, 420, 500.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Buy milk");
        assert_eq!(&text[lines[0].start_byte..lines[0].end_byte], "Buy milk");
        assert_eq!(lines[1].text, "Call Ana today");
        assert_eq!(
            &text[lines[1].start_byte..lines[1].end_byte],
            "Call Ana today"
        );
        // Narrow width wraps words while keeping exact source spans.
        let wrapped = note_text_lines("alpha beta gamma", 14.0, 420, 80.0);
        assert!(wrapped.len() >= 2);
        for line in &wrapped {
            assert_eq!(
                &"alpha beta gamma"[line.start_byte..line.end_byte],
                line.text
            );
        }
        // Selection span computation stays within a single wrapped line.
        let sel = (6, 10);
        let band = note_line_selection_band(&wrapped[0], sel, 0.0, 14.0, 420, 80.0);
        assert!(band.is_some());
        // A multi-line selection produces one highlight band per covered line.
        let text = "alpha beta\ngamma delta";
        let lines = note_text_lines(text, 14.0, 420, 500.0);
        let sel = (text.find("beta").unwrap(), text.find("delta").unwrap() + 5);
        let bands: Vec<_> = lines
            .iter()
            .filter_map(|line| note_line_selection_band(line, sel, 0.0, 14.0, 420, 500.0))
            .collect();
        assert_eq!(bands.len(), 2, "one selection band on each covered line");
        assert!(bands.iter().all(|(_, width)| *width > 0.0));
    }
}
