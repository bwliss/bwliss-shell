// SPDX-License-Identifier: LicenseRef-Unknown
//! Shell adapter for the shared Glint inline text-field painter.

use super::*;

/// Truncates `text` with an ellipsis so its measured width fits `max_w`.
pub fn fit_inline_text(text: &str, max_w: f32, size: f32) -> String {
    glint::field::fit_inline_text(text, max_w, size)
}

/// Paints one single-line editable field: selection highlight, capped
/// text/placeholder, and a caret at the shared edit cursor.
///
/// All geometry and painting live in [`glint::field::paint_inline_edit`];
/// this wrapper keeps the shell's historical call signature.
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
    let spec = glint::field::TextFieldSpec {
        text,
        cursor,
        anchor,
        placeholder,
        caret_visible,
    };
    let colors = glint::field::TextFieldColors {
        text: text_color,
        placeholder: placeholder_color,
        selection: selection_color,
        caret: caret_color,
        leading: text_color,
        trailing: text_color,
    };
    glint::field::paint_inline_edit(
        scene, text_x, center_y, size, weight, max_w, &spec, &colors,
    );
}
