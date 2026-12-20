// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher surface layout and painting.

use super::*;
use crate::launcher::{
    launcher_scroll_window, trailing_action_hint, LauncherRowMetrics, LauncherScrollbar,
    LauncherScrollWindow, CALC_GLYPH,
};

mod anim;
mod layout;
mod painting;
#[cfg(test)]
mod tests;

pub use anim::*;
pub use layout::*;
use painting::*;

pub(super) fn capped_text(text: &str, max_width: f32, font_size: f32) -> String {
    let max_chars = (max_width / (font_size * TEXT_CHAR_WIDTH)).floor().max(1.0) as usize;
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}
