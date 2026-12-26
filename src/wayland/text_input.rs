// SPDX-License-Identifier: MPL-2.0
//! Shared text-input event mapping and clipboard glue for shell fields.

use super::*;
use glint::text_input::{TextEdit, TextEditOutcome, TextInputKey};

/// Maps one Wayland key event to the shared text-edit key vocabulary.
///
/// Ctrl+letter shortcuts are decoded from the keysym rather than `utf8`:
/// XKB reports control characters (`U+0001`..`U+001A`) for many Ctrl chords,
/// which used to be filtered out before reaching `TextEdit::apply_key`.
pub fn text_input_key(event: &KeyEvent, ctrl: bool, alt: bool) -> Option<TextInputKey> {
    match event.keysym {
        Keysym::BackSpace => return Some(TextInputKey::Backspace),
        Keysym::Delete => return Some(TextInputKey::Delete),
        Keysym::Left => return Some(TextInputKey::Left),
        Keysym::Right => return Some(TextInputKey::Right),
        Keysym::Home => return Some(TextInputKey::Home),
        Keysym::End => return Some(TextInputKey::End),
        _ => {}
    }
    if alt {
        return None;
    }
    if ctrl {
        let raw = event.keysym.raw();
        let letter = match raw {
            0x61..=0x7a => Some(raw as u8 as char),
            0x41..=0x5a => Some((raw as u8).to_ascii_lowercase() as char),
            0x01..=0x1a => Some((b'a' + (raw as u8 - 1)) as char),
            _ => event
                .utf8
                .as_deref()
                .and_then(|text| text.chars().next())
                .filter(|ch| ('\u{1}'..='\u{1a}').contains(ch))
                .map(|ch| (b'a' + (ch as u8 - 1)) as char),
        };
        return letter.map(|ch| TextInputKey::Insert(ch.to_string()));
    }
    event
        .utf8
        .as_deref()
        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        .map(|text| TextInputKey::Insert(text.to_owned()))
}

/// Right-click inside an existing selection keeps that selection intact;
/// right-click elsewhere collapses it and places the caret at the click.
/// `x` is relative to the field's text origin.
pub fn right_click_edit(edit: &mut TextEdit, x: f32, measure: &impl Fn(&str) -> f32) -> bool {
    if edit.has_selection() {
        let (start, end) = edit.selection();
        let start_x = measure(&edit.text()[..start]);
        let end_x = measure(&edit.text()[..end]);
        let (lo, hi) = (start_x.min(end_x), start_x.max(end_x));
        if x >= lo - 1.0 && x <= hi + 1.0 {
            return false;
        }
    }
    edit.place_cursor_at_x(x, false, measure);
    true
}

/// Clamps text about to be inserted/pasted so the field never exceeds
/// `max_chars` characters (replacing an active selection frees its span).
pub fn clamp_insert_for_edit(edit: &TextEdit, text: &str, max_chars: usize) -> String {
    let selected = if edit.has_selection() {
        edit.selected_text().chars().count()
    } else {
        0
    };
    let current = edit.text().chars().count();
    let available = max_chars.saturating_sub(current.saturating_sub(selected));
    text.chars().take(available).collect()
}

/// Applies a mapped key to `edit`, clamping typed/pasted text to
/// `max_chars` when a field has a length cap. Clipboard I/O stays with the
/// caller via the returned outcome flags.
pub fn apply_text_key_limited(
    edit: &mut TextEdit,
    key: &TextInputKey,
    shift: bool,
    ctrl: bool,
    max_chars: Option<usize>,
) -> TextEditOutcome {
    match key {
        TextInputKey::Insert(text) if !ctrl => {
            let clipped = match max_chars {
                Some(limit) => clamp_insert_for_edit(edit, text, limit),
                None => text.clone(),
            };
            let was_empty = clipped.is_empty() && !text.is_empty();
            let mut outcome = edit.apply_key(&TextInputKey::Insert(clipped), shift, ctrl);
            if was_empty {
                outcome.handled = true;
            }
            outcome
        }
        _ => edit.apply_key(key, shift, ctrl),
    }
}

impl App {
    /// Copies `text` to the system clipboard via `wl-copy` (the child owns
    /// the selection until replaced).
    pub(super) fn clipboard_copy_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut command = ProcessCommand::new("wl-copy");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    if stdin.write_all(text.as_bytes()).is_err() {
                        atomical::log_error!("Bwliss: wl-copy write failed");
                    }
                }
                self.launched_children.push(child);
            }
            Err(err) => atomical::log_error!("Bwliss: wl-copy unavailable: {err}"),
        }
    }

    /// Reads text from the Wayland clipboard via `wl-paste`.
    pub(super) fn clipboard_read_text(&self) -> Option<String> {
        let output = ProcessCommand::new("wl-paste")
            .args(["--no-newline"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        (!text.is_empty()).then_some(text)
    }

    /// Maps one key event onto `edit`, performs clipboard copy/paste via
    /// `wl-copy`/`wl-paste` and enforces optional character limits.
    pub(super) fn apply_text_input_event(
        &mut self,
        edit: &mut TextEdit,
        event: &KeyEvent,
        max_chars: Option<usize>,
    ) -> Option<TextEditOutcome> {
        let key = text_input_key(event, self.ctrl_pressed, self.alt_pressed)?;
        let mut outcome = apply_text_key_limited(
            edit,
            &key,
            self.shift_pressed,
            self.ctrl_pressed && !self.alt_pressed,
            max_chars,
        );
        if let Some(copy) = &outcome.copy {
            self.clipboard_copy_text(copy);
        }
        if outcome.paste_requested {
            if let Some(text) = self.clipboard_read_text() {
                let text = match max_chars {
                    Some(limit) => clamp_insert_for_edit(edit, &text, limit),
                    None => text,
                };
                if edit.apply_paste(&text) {
                    outcome.changed = true;
                }
            }
        }
        Some(outcome)
    }

    /// Whether the clipboard currently offers a text type (used for the
    /// Paste menu item's enabled state without reading the payload).
    pub(super) fn clipboard_has_text(&self) -> bool {
        let Ok(output) = ProcessCommand::new("wl-paste")
            .arg("--list-types")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        else {
            return false;
        };
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).lines().any(|line| {
                let ty = line.trim();
                ty.starts_with("text/")
                    || ty.eq_ignore_ascii_case("UTF8_STRING")
                    || ty.eq_ignore_ascii_case("STRING")
                    || ty.eq_ignore_ascii_case("TEXT")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(keysym: Keysym, utf8: Option<&str>) -> KeyEvent {
        KeyEvent {
            time: 0,
            raw_code: 0,
            keysym,
            utf8: utf8.map(str::to_owned),
        }
    }

    #[test]
    fn ctrl_letters_decode_from_keysym_and_control_utf8() {
        // Normal XKB Ctrl+A: keysym `a`, composed/control utf8 U+0001.
        assert_eq!(
            text_input_key(&event(Keysym::a, Some("\u{1}")), true, false),
            Some(TextInputKey::Insert("a".into()))
        );
        // Some layouts report the control keysym itself.
        assert_eq!(
            text_input_key(&event(Keysym::A, Some("\u{1}")), true, false),
            Some(TextInputKey::Insert("a".into()))
        );
        let mut ctrl_byte = event(Keysym::NoSymbol, Some("\u{16}"));
        ctrl_byte.keysym = Keysym::new(0x16);
        assert_eq!(
            text_input_key(&ctrl_byte, true, false),
            Some(TextInputKey::Insert("v".into()))
        );
        assert_eq!(
            text_input_key(&event(Keysym::c, None), true, false),
            Some(TextInputKey::Insert("c".into()))
        );
        // Alt chords and plain control characters never insert text.
        assert_eq!(
            text_input_key(&event(Keysym::a, Some("a")), true, true),
            None
        );
        assert_eq!(
            text_input_key(&event(Keysym::a, Some("\u{1}")), false, false),
            None
        );
        assert_eq!(
            text_input_key(&event(Keysym::BackSpace, None), true, false),
            Some(TextInputKey::Backspace)
        );
        assert_eq!(
            text_input_key(&event(Keysym::space, Some("a")), false, false),
            Some(TextInputKey::Insert("a".into()))
        );
    }

    #[test]
    fn right_click_preserves_selection_inside_but_collapses_outside() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let mut edit = TextEdit::with_text("hello world");
        edit.select_word_at(7);
        assert_eq!(edit.selected_text(), "world");
        // x=60..110 is the selected "world"; right-click inside keeps it.
        assert!(!right_click_edit(&mut edit, 85.0, &measure));
        assert_eq!(edit.selected_text(), "world");
        // Right-click on "hello" moves the caret and clears the selection.
        assert!(right_click_edit(&mut edit, 20.0, &measure));
        assert!(!edit.has_selection());
        assert_eq!(edit.cursor(), 2);
        // Without a selection right-click still places the caret.
        assert!(right_click_edit(&mut edit, 60.0, &measure));
        assert_eq!(edit.cursor(), 6);
    }

    #[test]
    fn limited_apply_clamps_and_still_consumes() {
        let mut edit = TextEdit::with_text("abcd");
        let key = TextInputKey::Insert("ef".into());
        let out = apply_text_key_limited(&mut edit, &key, false, false, Some(5));
        assert!(out.changed && out.handled);
        assert_eq!(edit.text(), "abcde");
        let out = apply_text_key_limited(&mut edit, &key, false, false, Some(5));
        assert!(out.handled && !out.changed);
        assert_eq!(edit.text(), "abcde");
        // Shortcut keys are not length-clamped or inserted.
        let out = apply_text_key_limited(
            &mut edit,
            &TextInputKey::Insert("a".into()),
            false,
            true,
            Some(5),
        );
        assert!(out.handled && edit.has_selection());
    }

    #[test]
    fn clamp_insert_respects_limit_and_selection() {
        let edit = TextEdit::with_text("hello");
        assert_eq!(clamp_insert_for_edit(&edit, " world", 8), " wo");
        let mut edit = TextEdit::with_text("hello");
        edit.select_all();
        assert_eq!(clamp_insert_for_edit(&edit, "replacement", 5), "repla");
        assert_eq!(clamp_insert_for_edit(&edit, "anything", 0), "");
    }
}
