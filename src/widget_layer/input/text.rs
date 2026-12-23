// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared text-edit cursor/selection/clipboard operations for widget panel
//! search and inline widget fields.

use super::*;
use glint::text_input::TextEdit;

/// Maximum length of the widget-panel search query.
pub(super) const MAX_PANEL_QUERY_CHARS: usize = 512;
pub(super) const MAX_NOTES_CHARS: usize = 16384;
pub(super) const MAX_GITHUB_USER_CHARS: usize = 39;

fn allow_panel_char(ch: char) -> bool {
    !ch.is_control()
}
fn allow_github_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '-'
}
fn allow_notes_char(ch: char) -> bool {
    ch == '\n' || !ch.is_control()
}
fn allow_todo_char(ch: char) -> bool {
    !ch.is_control()
}

fn clamp_insert_text(
    edit: &TextEdit,
    text: &str,
    max_chars: usize,
    allow: fn(char) -> bool,
) -> String {
    let selected = if edit.has_selection() {
        edit.selected_text().chars().count()
    } else {
        0
    };
    let current = edit.text().chars().count();
    let available = max_chars.saturating_sub(current.saturating_sub(selected));
    text.chars()
        .filter(|ch| allow(*ch))
        .take(available)
        .collect()
}

/// The key operations shared by all widget text fields. Returns
/// `Some((handled, text_changed))` when `key` is a text-editing action.
fn apply_edit_key(
    edit: &mut TextEdit,
    key: &DesktopKey,
    clipboard: &str,
    result: &mut RouteResult,
    max_chars: usize,
    allow: fn(char) -> bool,
    multiline_paste: bool,
) -> Option<(bool, bool)> {
    match key {
        DesktopKey::Char(ch) => {
            let handled = true;
            let changed = if allow(*ch) && !ch.is_control() {
                let text = clamp_insert_text(edit, &ch.to_string(), max_chars, allow);
                if text.is_empty() {
                    false
                } else {
                    edit.insert_text(&text)
                }
            } else {
                false
            };
            Some((handled, changed))
        }
        DesktopKey::Space => {
            let text = clamp_insert_text(edit, " ", max_chars, allow);
            let changed = if text.is_empty() {
                false
            } else if multiline_paste {
                edit.insert_text_raw(&text)
            } else {
                edit.insert_text(&text)
            };
            Some((true, changed))
        }
        DesktopKey::Backspace => Some((true, edit.backspace())),
        DesktopKey::Delete => Some((true, edit.delete())),
        DesktopKey::Left => {
            edit.move_cursor(-1, false, false);
            Some((true, false))
        }
        DesktopKey::Right => {
            edit.move_cursor(1, false, false);
            Some((true, false))
        }
        DesktopKey::LeftShift => {
            edit.move_cursor(-1, true, false);
            Some((true, false))
        }
        DesktopKey::RightShift => {
            edit.move_cursor(1, true, false);
            Some((true, false))
        }
        DesktopKey::Home => {
            edit.home(false);
            Some((true, false))
        }
        DesktopKey::End => {
            edit.end(false);
            Some((true, false))
        }
        DesktopKey::HomeShift => {
            edit.home(true);
            Some((true, false))
        }
        DesktopKey::EndShift => {
            edit.end(true);
            Some((true, false))
        }
        DesktopKey::WordLeft => {
            edit.move_cursor(-1, false, true);
            Some((true, false))
        }
        DesktopKey::WordRight => {
            edit.move_cursor(1, false, true);
            Some((true, false))
        }
        DesktopKey::WordLeftShift => {
            edit.move_cursor(-1, true, true);
            Some((true, false))
        }
        DesktopKey::WordRightShift => {
            edit.move_cursor(1, true, true);
            Some((true, false))
        }
        DesktopKey::WordBackspace => Some((true, edit.delete_word_left())),
        DesktopKey::WordDelete => Some((true, edit.delete_word_right())),
        DesktopKey::CtrlA => {
            edit.select_all();
            Some((true, false))
        }
        DesktopKey::CtrlC => {
            if edit.has_selection() {
                result.clipboard_copy = Some(edit.selected_text().to_owned());
            }
            Some((true, false))
        }
        DesktopKey::CtrlX => {
            if edit.has_selection() {
                result.clipboard_copy = Some(edit.selected_text().to_owned());
                Some((true, edit.delete_selection()))
            } else {
                Some((true, false))
            }
        }
        DesktopKey::CtrlV => {
            let text = clamp_insert_text(edit, clipboard, max_chars, allow);
            let changed = if text.is_empty() {
                false
            } else if multiline_paste {
                edit.insert_text_raw(&text)
            } else {
                edit.insert_text(&text)
            };
            Some((true, changed))
        }
        DesktopKey::CtrlY => Some((true, edit.redo())),
        DesktopKey::CtrlZ => Some((true, edit.undo())),
        _ => None,
    }
}

impl WidgetInput {
    pub fn panel_query_edit(&self) -> TextEdit {
        TextEdit::from_parts_with_history(
            self.panel.query.clone(),
            self.panel.query_cursor,
            self.panel.query_anchor,
            self.panel.query_history.clone(),
        )
    }

    /// Stores the panel query edit state (lowercasing ASCII like Lucid's
    /// search input). Returns whether the query text changed.
    pub fn store_panel_query_edit(&mut self, edit: TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let text = text.to_ascii_lowercase();
        let changed = text != self.panel.query;
        self.panel.query = text;
        self.panel.query_cursor = cursor.min(self.panel.query.len());
        self.panel.query_anchor = anchor.min(self.panel.query.len());
        self.panel.query_history = history;
        let default = self.panel.query_anchor == self.panel.query_cursor;
        self.panel.search_select_all = !default;
        if changed {
            self.panel.scroll = 0.0;
            self.panel.scroll_target = 0.0;
            let index = match self.panel.tab {
                PanelTab::Add => 0,
                PanelTab::Placed => 1,
                PanelTab::Layouts => 2,
            };
            self.panel.scrolls[index] = 0.0;
            self.panel.scroll_targets[index] = 0.0;
        }
        changed
    }

    pub fn inline_text_edit(&self) -> Option<TextEdit> {
        let (_, text) = self.text_edit.as_ref()?;
        Some(TextEdit::from_parts_with_history(
            text.clone(),
            self.text_edit_cursor,
            self.text_edit_anchor,
            self.text_edit_history.clone(),
        ))
    }

    pub fn store_inline_text_edit(&mut self, edit: TextEdit) -> bool {
        let history = edit.history();
        let (text, cursor, anchor) = edit.into_parts();
        let Some((_, buffer)) = self.text_edit.as_mut() else {
            return false;
        };
        self.text_edit_history = history;
        let changed = *buffer != text;
        *buffer = text;
        self.text_edit_cursor = cursor;
        self.text_edit_anchor = anchor;
        changed
    }

    pub(super) fn apply_panel_text_key(
        &mut self,
        key: &DesktopKey,
        result: &mut RouteResult,
    ) -> Option<(bool, bool)> {
        if matches!(key, DesktopKey::CtrlZ) && !self.panel_query_edit().can_undo() {
            return None;
        }
        if matches!(key, DesktopKey::CtrlY) && !self.panel_query_edit().can_redo() {
            return None;
        }
        let mut edit = self.panel_query_edit();
        let clipboard = self.clipboard.clone();
        let outcome = apply_edit_key(
            &mut edit,
            key,
            &clipboard,
            result,
            MAX_PANEL_QUERY_CHARS,
            allow_panel_char,
            false,
        )?;
        let changed = self.store_panel_query_edit(edit);
        Some((outcome.0, changed || outcome.1))
    }

    pub(super) fn apply_inline_text_key(
        &mut self,
        key: &DesktopKey,
        result: &mut RouteResult,
    ) -> Option<(bool, bool)> {
        let mut edit = self.inline_text_edit()?;
        let clipboard = self.clipboard.clone();
        let (max_chars, multiline, allow): (usize, bool, fn(char) -> bool) =
            match self.text_kind {
                TextFieldKind::GithubUser => (MAX_GITHUB_USER_CHARS, false, allow_github_char),
                TextFieldKind::Notes => (MAX_NOTES_CHARS, true, allow_notes_char),
                TextFieldKind::TodoAdd => (MAX_TODO_TEXT, false, allow_todo_char),
            };
        let outcome = apply_edit_key(
            &mut edit,
            key,
            &clipboard,
            result,
            max_chars,
            allow,
            multiline,
        )?;
        let changed = self.store_inline_text_edit(edit);
        Some((outcome.0, changed || outcome.1))
    }

    /// Inserts a newline into the multi-line Notes editor at its cursor.
    pub(super) fn insert_inline_newline(&mut self) -> bool {
        let Some(mut edit) = self.inline_text_edit() else {
            return false;
        };
        let text = clamp_insert_text(&edit, "\n", MAX_NOTES_CHARS, allow_notes_char);
        if text.is_empty() {
            return false;
        }
        let changed = edit.insert_text_raw(&text);
        self.store_inline_text_edit(edit);
        changed
    }
}

/// Text origin, available width and font size for the widget-panel search
/// field, matching `sheet.rs` painting.
pub(super) fn panel_search_text_metrics(
    layout: &super::super::desktop::PanelLayout,
    scale: f32,
) -> Option<(f32, f32, f32)> {
    let dp = |px: f32| (px * scale).round();
    let rect = layout.search;
    let text_x = rect.x + dp(46.0);
    let max_w = (rect.w - dp(64.0)).max(1.0);
    let size = dp(14.0).max(10.0);
    Some((text_x, max_w, size))
}

fn text_index_at_byte_boundary(text: &str, index: usize) -> usize {
    let mut i = index.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

impl WidgetInput {
    pub(super) fn panel_search_text_click(
        &mut self,
        layout: &super::super::desktop::PanelLayout,
        scale: f32,
        x: f32,
        extend: bool,
    ) -> bool {
        let Some((text_x, max_w, size)) = panel_search_text_metrics(layout, scale) else {
            return false;
        };
        let mut edit = self.panel_query_edit();
        let measure = |text: &str| bwliss_shell::widget_paint::text_width(text, size, 400);
        edit.place_cursor_at_x(
            (x - text_x).clamp(0.0, max_w),
            extend,
            measure,
        );
        self.store_panel_query_edit(edit);
        true
    }

    /// Places the active inline field's caret/selection from screen `(x, y)`
    /// using the same layout and metrics as the widget painter.
    pub(super) fn place_inline_caret_at(
        &mut self,
        board: &WidgetBoard,
        screen_w: f32,
        screen_h: f32,
        x: f32,
        y: f32,
        extend: bool,
    ) -> bool {
        let Some((uid, _)) = self.text_edit.clone() else {
            return false;
        };
        let Some(inst) = board.instance(&uid) else {
            return false;
        };
        let kind = self.text_kind;
        let layout = board.layout_of(inst, screen_w, screen_h, 1.0);
        let zoom = layout.effective_zoom();
        if !zoom.is_finite() || zoom <= 0.0 {
            return false;
        }
        let local_x = (x - layout.x) / zoom;
        let local_y = (y - layout.y) / zoom;
        let laid = if board.laid_scale.is_finite() && board.laid_scale > 0.0 {
            board.laid_scale
        } else {
            1.0
        };
        let u = |value: f32| (value * laid).round();
        let body_w = layout.body_w;
        let body_h = layout.body_h;
        let Some(mut edit) = self.inline_text_edit() else {
            return false;
        };
        let text = edit.text().to_owned();
        match kind {
            TextFieldKind::GithubUser => {
                let width = (body_w - u(40.0)).max(1.0);
                let cx = body_w * 0.5;
                let pill_w = width.min(u(240.0)).max(1.0);
                let size = u(13.0);
                let max_w = (pill_w - u(24.0)).max(1.0);
                let shown = if text.is_empty() {
                    "octocat".to_owned()
                } else {
                    bwliss_shell::widget_paint::fit_text(&text, size, 420, max_w)
                };
                let shown_w = bwliss_shell::widget_paint::text_width(&shown, size, 420);
                let left = cx - shown_w * 0.5;
                if text.is_empty() {
                    edit.set_cursor(0, extend);
                } else {
                    let display_w = bwliss_shell::widget_paint::text_width(&shown, size, 420);
                    let rel = (local_x - left).clamp(0.0, display_w.max(0.0));
                    let measure =
                        |value: &str| bwliss_shell::widget_paint::text_width(value, size, 420);
                    edit.place_cursor_at_x(rel, extend, measure);
                }
            }
            TextFieldKind::TodoAdd => {
                let x_local = u(10.0);
                let w_local = (body_w - x_local * 2.0).max(1.0);
                let h_local = u(44.0);
                let _y_local = body_h - u(10.0) - h_local;
                let text_x = x_local + u(44.0);
                let max_w = (x_local + w_local - text_x - u(12.0)).max(1.0);
                let size = u(14.0);
                let rel = (local_x - text_x).clamp(0.0, max_w);
                let measure =
                    |value: &str| bwliss_shell::widget_paint::text_width(value, size, 420);
                edit.place_cursor_at_x(rel, extend, measure);
            }
            TextFieldKind::Notes => {
                let pad = u(20.0);
                let headline = inst.variant == "headline";
                let lined = inst.variant == "lined";
                let avail_w = (body_w - pad * 2.0).max(1.0);
                let (size, weight, top, lines) = if headline {
                    let avail_h = (body_h - pad * 2.0).max(1.0);
                    let mut size = u(64.0);
                    let mut lines = bwliss_shell::widget_paint::note_text_lines(
                        &text, size, 620, avail_w,
                    );
                    loop {
                        let h = 1.32 * size * lines.len().max(1) as f32;
                        let widest = lines
                            .iter()
                            .map(|line| {
                                bwliss_shell::widget_paint::text_width(&line.text, size, 620)
                            })
                            .fold(0.0f32, f32::max);
                        if (h <= avail_h && widest <= avail_w + 0.5) || size <= u(14.0) {
                            break;
                        }
                        size -= u(2.0);
                        lines = bwliss_shell::widget_paint::note_text_lines(
                            &text, size, 620, avail_w,
                        );
                    }
                    let lh = 1.32 * size;
                    let block_h = lh * lines.len().max(1) as f32;
                    (size, 620, body_h * 0.5 - block_h * 0.5, lines)
                } else {
                    let size = if inst.variant == "sticky" {
                        u(17.0)
                    } else {
                        u(14.0)
                    };
                    let weight = if inst.variant == "sticky" { 480 } else { 420 };
                    let top = if lined { u(48.0) } else { pad };
                    let lines = bwliss_shell::widget_paint::note_text_lines(
                        &text, size, weight, avail_w,
                    );
                    (size, weight, top, lines)
                };
                let lh = 1.32 * size;
                if lines.is_empty() {
                    edit.set_cursor(0, extend);
                } else {
                    let line_f = ((local_y - top) / lh).floor();
                    let line_idx = line_f
                        .clamp(0.0, (lines.len() - 1) as f32)
                        .round() as usize;
                    let line = &lines[line_idx.min(lines.len() - 1)];
                    let line_w =
                        bwliss_shell::widget_paint::text_width(&line.text, size, weight);
                    let origin = if headline {
                        body_w * 0.5 - line_w * 0.5
                    } else {
                        pad
                    };
                    let rel = (local_x - origin).clamp(0.0, avail_w);
                    let measure = |value: &str| {
                        bwliss_shell::widget_paint::text_width(value, size, weight)
                    };
                    let local_idx =
                        glint::text_input::index_for_x(&line.text, rel, &measure);
                    let span = line.end_byte.saturating_sub(line.start_byte);
                    let index = line.start_byte
                        + local_idx.min(span).min(line.text.len());
                    let index = (line.start_byte
                        + text_index_at_byte_boundary(&line.text, index - line.start_byte))
                        .min(text.len());
                    edit.set_cursor(index, extend);
                }
            }
        }
        self.store_inline_text_edit(edit);
        true
    }
}
