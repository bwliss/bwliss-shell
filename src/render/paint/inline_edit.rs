// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared single-line inline text-field painter used by shell dialogs.

use super::*;

/// Truncates `text` with an ellipsis so its measured width fits `max_w`.
pub fn fit_inline_text(text: &str, max_w: f32, size: f32) -> String {
    if max_w <= 0.0 || full_text_width(text, size, 0.0) <= max_w {
        return text.to_owned();
    }
    let ellipsis_w = full_text_width("…", size, 0.0);
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if full_text_width(&probe, size, 0.0) + ellipsis_w > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

/// Paints one single-line editable field: selection highlight, capped
/// text/placeholder, and a caret at the shared edit cursor.
#[allow(clippy::too_many_arguments)]
pub fn paint_inline_text_edit(
    scene: &mut Scene,
    text: &str,
    cursor: usize,
    anchor: usize,
    text_x: f32,
    center_y: f32,
    size: f32,
    weight: u16,
    max_w: f32,
    placeholder: &str,
    text_color: Rgba,
    placeholder_color: Rgba,
    selection_color: Rgba,
    caret_color: Rgba,
    caret_visible: bool,
) {
    let clamp = |idx: usize| {
        let mut i = idx.min(text.len());
        while i > 0 && !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let cursor = clamp(cursor);
    let anchor = clamp(anchor);
    let sel_start = anchor.min(cursor);
    let sel_end = anchor.max(cursor);

    // Scroll-follow window: when the text outgrows the box, elide from
    // the LEFT far enough that the caret's prefix still fits, so the
    // caret always tracks the edit point instead of pinning to the
    // right edge over an invisible tail.
    let total_w = full_text_width(text, size, 0.0);
    let mut start = 0usize;
    if total_w > max_w && !text.is_empty() {
        let ellipsis_w = full_text_width("…", size, 0.0);
        let budget = (max_w - ellipsis_w).max(0.0);
        if full_text_width(&text[..cursor], size, 0.0) > budget {
            let mut s = 0usize;
            while s < cursor && full_text_width(&text[s..cursor], size, 0.0) > budget {
                let next = text[s..]
                    .chars()
                    .next()
                    .map_or(text.len(), |ch| s + ch.len_utf8());
                if next >= cursor {
                    break;
                }
                s = next;
            }
            start = s;
        }
    }
    let shown_full = if start > 0 {
        format!("…{}", &text[start..])
    } else {
        text.to_owned()
    };
    let shown = fit_inline_text(&shown_full, max_w, size);
    // Absolute byte index -> byte index in `shown` (clamped to its end).
    let shown_pos = |idx: usize| -> usize {
        let pos = if start > 0 {
            if idx <= start {
                "…".len()
            } else {
                "…".len() + (idx - start)
            }
        } else {
            idx
        };
        let mut pos = pos.min(shown.len());
        while pos > 0 && !shown.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    };

    if sel_end > sel_start && !text.is_empty() {
        let sx = text_x + full_text_width(&shown[..shown_pos(sel_start)], size, 0.0);
        let ex =
            (text_x + full_text_width(&shown[..shown_pos(sel_end)], size, 0.0)).min(text_x + max_w);
        if ex - sx > 0.5 {
            scene.round_rect(
                sx,
                center_y - size * 0.76,
                ex - sx,
                size * 1.5,
                4.0,
                selection_color,
            );
        }
    }
    if text.is_empty() {
        scene.text(
            text_x,
            text_vcenter(center_y, size),
            placeholder,
            size,
            weight,
            placeholder_color,
            FontFamily::Sans,
        );
    } else {
        scene.text(
            text_x,
            text_vcenter(center_y, size),
            &shown,
            size,
            weight,
            text_color,
            FontFamily::Sans,
        );
    }
    if caret_visible {
        let caret_x = (text_x + full_text_width(&shown[..shown_pos(cursor)], size, 0.0) + 1.0)
            .clamp(text_x, (text_x + max_w).max(text_x));
        glint::widgets::text_caret(
            scene,
            caret_x,
            center_y,
            size * 1.4,
            1.5,
            caret_color,
            true,
        );
    }
}
