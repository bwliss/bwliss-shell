// SPDX-License-Identifier: MPL-2.0
//! Workspace overview model, panel layout, dragging and drawing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{
    text_vcenter, FontFamily, Rgba, Scene, TextAnchor,
};

// The panel moves like every other popup of the bar (see `panel_rect_morph`), so the chosen
// animation style and the bar's speed setting apply to it as well.
pub const OVERVIEW_OPEN_MS: f32 = 360.0;
pub const OVERVIEW_CLOSE_MS: f32 = 200.0;
const CONTENT_DELAY_MS: f32 = 70.0;
const CONTENT_FADE_MS: f32 = 180.0;
/// The most the motion moves on in one frame.
const LONGEST_STEP: Duration = Duration::from_millis(20);
const PICTURE_FADE: Duration = Duration::from_millis(180);
/// How quickly a window glides to its place after it was moved.
const WINDOW_GLIDE_MS: f32 = 58.0;

pub const PENDING_TIMEOUT_MS: u64 = 2_500;
const MAX_PENDING: usize = 64;
const DRAG_THRESHOLD_PX: f32 = 4.0;

mod layout;
mod model;
mod ui;

#[allow(unused_imports)]
pub use layout::*;
#[allow(unused_imports)]
pub use model::*;
#[allow(unused_imports)]
pub use ui::*;
