// SPDX-License-Identifier: LicenseRef-Unknown
//! Lockscreen layout types and chip layout helper.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthCardLayout {
    pub card: Rect,
    pub pill: Rect,
    pub eye: Option<Rect>,
    pub submit: Rect,
    pub status: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockscreenLayout {
    pub compact: bool,
    pub primary: bool,
    pub pad: f32,
    pub clock_rect: Rect,
    pub weather_rect: Option<Rect>,
    pub chips_rect: Option<Rect>,
    pub auth: Option<AuthCardLayout>,
    pub media_card: Option<Rect>,
    pub media_buttons: [Option<Rect>; 3],
    pub notif_card: Option<Rect>,
    pub power_bar: Option<Rect>,
    pub power_buttons: Vec<(SessionAction, Rect)>,
    pub power_cancel: Option<Rect>,
    pub power_confirm: Option<Rect>,
}

impl LockscreenLayout {
    pub fn empty() -> Self {
        let zero = Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        Self {
            compact: false,
            primary: false,
            pad: 0.0,
            clock_rect: zero,
            weather_rect: None,
            chips_rect: None,
            auth: None,
            media_card: None,
            media_buttons: [None; 3],
            notif_card: None,
            power_bar: None,
            power_buttons: Vec::new(),
            power_cancel: None,
            power_confirm: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LockscreenHit {
    pub rect: Rect,
    pub target: LockscreenTarget,
}

#[derive(Clone, Debug)]
pub struct LockscreenUi {
    pub scene: Scene,
    pub layout: LockscreenLayout,
    pub frame: LockFrame,
    pub hits: Vec<LockscreenHit>,
    /// Suggested blur radius for the wallpaper layer beneath the lock.
    pub wallpaper_blur: f32,
}

impl LockscreenUi {
    pub fn hit_test(&self, x: f32, y: f32) -> Option<LockscreenTarget> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(x, y))
            .map(|hit| hit.target)
    }
}
#[allow(clippy::too_many_arguments)]
pub fn layout_chips(
    scene: &mut Scene,
    state: &LockscreenState,
    theme: &ThemePalette,
    look: &LookConfig,
    right_x: f32,
    top_y: f32,
    alpha: f32,
    reveal_y: f32,
) -> Option<Rect> {
    let rect = draw_chips(
        scene,
        &state.status_chips,
        theme,
        look,
        right_x,
        top_y,
        alpha,
        0.0,
        reveal_y,
    );
    (rect.w > 0.0).then_some(rect)
}
