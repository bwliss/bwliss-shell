// SPDX-License-Identifier: LicenseRef-Unknown
//! Workspace overview model, grid layout, drag state machine and scene
//! builder modelled on Lucid's `Workspaces.qml`.
//!
//! Windows are described by [`OverviewWindow`]; [`OverviewModel`] groups them
//! into workspace tiles with clamped preview geometry. [`OverviewState`] owns
//! pointer/keyboard state (including cross-workspace, cross-monitor and swap
//! drags) and [`build_overview_ui`] paints the animated overlay.

use std::collections::HashSet;

use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

pub const OVERVIEW_OPEN_MS: f32 = 420.0;
pub const OVERVIEW_CLOSE_MS: f32 = 200.0;
/// Pending optimistic moves/swaps are dropped after this long (`pendingMoves`
/// in Workspaces.qml).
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

