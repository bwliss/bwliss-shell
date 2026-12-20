// SPDX-License-Identifier: LicenseRef-Unknown
//! Visual composition for the Bwliss bar and the Configure System window.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use bwliss_shell::design::{
    effects, spatial, SHAPE_L, SHAPE_L_INC, SHAPE_M, SHAPE_S, SHAPE_XL, STATE_DISABLED,
    STATE_FOCUS, STATE_HOVER, STATE_PRESSED,
};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::launcher::{LauncherMode, PowerAction};
use bwliss_shell::look::{js_round, parse_hex_rgb, LookConfig};
use bwliss_shell::prefs_schema::PrefControl;
use bwliss_shell::motion::{MotionRole, Spring};
use bwliss_shell::shapes::{self, Cubic, MaterialShape, ShapeGeometry, RADIAL_SAMPLES};
use bwliss_shell::status::PlaybackState;
use bwliss_shell::theme::{LogoColor, Rgb, ThemePalette};
use bwliss_shell::widgets::WeatherInfo;
use bwliss_shell::workspaces::{BarWorkspace, WorkspaceBar, MAX_VISIBLE_WORKSPACES};

use super::{hex, mix_rgb, text_vcenter, with_alpha, FontFamily, RectItem, Rgba, Scene, TextAnchor};
pub use super::Rect;

mod compositor_settings;
mod launcher;
pub use launcher::*;
use launcher::capped_text;

mod bar_layout;
mod bar_scene;
mod dock;
mod settings_layout;
mod settings_scene;
pub use bar_layout::*;
pub use bar_scene::*;
pub use dock::*;
pub use settings_layout::*;
pub use settings_scene::*;

pub const BAR_HEIGHT: f32 = 35.0;
pub const BAR_COMPACT_HEIGHT: f32 = 28.0;

pub const SETTINGS_DEFAULT_W: u32 = 1180;
pub const SETTINGS_DEFAULT_H: u32 = 800;
pub const SETTINGS_MIN_W: u32 = 720;
pub const SETTINGS_MIN_H: u32 = 520;
pub const RAIL_WIDE: f32 = 268.0;
pub const RAIL_NARROW: f32 = 88.0;
pub const PANE_INSET: f32 = 12.0;
pub const PANE_RADIUS: f32 = SHAPE_XL;

/// Shared conservative advance width used by layout estimates and text fitting.
const TEXT_CHAR_WIDTH: f32 = 0.56;
/// Spatial springs settle within 0.25 units, so 0..1 progress values are
/// carried as 0..100 to keep sub-percent precision.
const PROGRESS_SPRING_SCALE: f32 = 100.0;

fn rgba(rgb: Rgb, alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}

/// Port of Lucid `Theme.containerFill(seed, 20)` for `fgOnFill`: rebuild the
/// seed's hue at the container saturation floor and drop it to M3 tone 20.
fn theme_fg_on_fill(theme: &ThemePalette) -> Rgb {
    let seed = if theme.primary_container == [0, 0, 0] {
        theme.primary
    } else {
        theme.primary_container
    };
    let to01 = |v: u8| v as f32 / 255.0;
    let (r, g, b) = (to01(seed[0]), to01(seed[1]), to01(seed[2]));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    let s = if d <= 1e-6 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)
    };
    let h = if d <= 1e-6 {
        None
    } else {
        Some(if (max - r).abs() < 1e-6 {
            ((g - b) / d).rem_euclid(6.0) / 6.0
        } else if (max - g).abs() < 1e-6 {
            ((b - r) / d + 2.0) / 6.0
        } else {
            ((r - g) / d + 4.0) / 6.0
        })
    };
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let gam = |c: f32| {
        let v = if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    let y_at = |t: f32| {
        if t <= 8.0 {
            t / 903.2963
        } else {
            ((t + 16.0) / 116.0).powi(3)
        }
    };
    let Some(hue) = h else {
        let target = y_at(20.0);
        let linear = if target <= 0.0031308 {
            target / 12.92
        } else {
            ((target + 0.055) / 1.055).powf(2.4)
        };
        let channel = gam(linear);
        return [channel, channel, channel];
    };
    let sat = s.max(0.22);
    let c = sat;
    let hp = hue * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = 0.5 - c * 0.5;
    let (r2, g2, b2) = (r1 + m, g1 + m, b1 + m);
    let mut lr = lin(r2);
    let mut lg = lin(g2);
    let mut lb = lin(b2);
    let y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
    if y <= 1e-9 {
        return [0, 0, 0];
    }
    let target = y_at(20.0);
    let k = target / y;
    lr *= k;
    lg *= k;
    lb *= k;
    let peak = lr.max(lg).max(lb);
    if peak > 1.0 {
        lr /= peak;
        lg /= peak;
        lb /= peak;
        let yb = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        let w = if yb >= 1.0 {
            0.0
        } else {
            ((target - yb) / (1.0 - yb)).clamp(0.0, 1.0)
        };
        lr += (1.0 - lr) * w;
        lg += (1.0 - lg) * w;
        lb += (1.0 - lb) * w;
    }
    [gam(lr), gam(lg), gam(lb)]
}

/// The active Material 3 colours resolved once per scene build. Alphas for
/// state layers and translucent pills live here so palette changes only swap
/// the RGB role values.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    glass_alpha: f32,
    #[allow(dead_code)]
    surface: Rgba,
    container_lowest: Rgba,
    /* Lucid Theme.withBlur(bgSunken): translucent glass alpha. */
    container_low: Rgba,
    /* Lucid Theme.bg: surface_container at glass alpha. */
    container: Rgba,
    /* Opaque bgTile / bgHigh roles. */
    container_high: Rgba,
    container_highest: Rgba,
    container_opaque: Rgba,
    on_surface: Rgba,
    on_surface_rgb: Rgb,
    on_surface_variant: Rgba,
    outline: Rgba,
    outline_variant: Rgba,
    primary: Rgba,
    primary_rgb: Rgb,
    on_primary: Rgba,
    /* Lucid `fgOnFill` = containerFill(primary_container, tone 20). */
    fg_on_fill: Rgba,
    secondary: Rgba,
    secondary_container: Rgba,
    on_secondary_container: Rgba,
    error: Rgba,
}

impl Default for Palette {
    fn default() -> Self {
        Self::from_theme(&ThemePalette::default())
    }
}

impl Palette {
    fn from_theme(theme: &ThemePalette) -> Self {
        Self::from_theme_with_glass(theme, 1.0)
    }

    fn from_theme_with_glass(theme: &ThemePalette, glass_alpha: f32) -> Self {
        let glass_alpha = glass_alpha.clamp(0.0, 1.0);
        Self {
            glass_alpha,
            surface: rgba(theme.surface, 1.0),
            container_lowest: rgba(theme.surface_container_lowest, 1.0),
            container_low: rgba(theme.surface_container_low, glass_alpha),
            container: rgba(theme.surface_container, glass_alpha),
            container_high: rgba(theme.surface_container_high, 1.0),
            container_highest: rgba(theme.surface_container_highest, 1.0),
            container_opaque: rgba(theme.surface_container, 1.0),
            on_surface: rgba(theme.on_surface, 1.0),
            on_surface_rgb: theme.on_surface,
            on_surface_variant: rgba(theme.on_surface_variant, 1.0),
            outline: rgba(theme.outline, 1.0),
            outline_variant: rgba(theme.outline_variant, 1.0),
            primary: rgba(theme.primary, 1.0),
            primary_rgb: theme.primary,
            on_primary: rgba(theme.on_primary, 1.0),
            fg_on_fill: rgba(theme_fg_on_fill(theme), 1.0),
            secondary: rgba(theme.secondary, 1.0),
            secondary_container: rgba(theme.secondary_container, 1.0),
            on_secondary_container: rgba(theme.on_secondary_container, 1.0),
            error: rgba(theme.error, 1.0),
        }
    }

    fn with_blur(&self, color: Rgba) -> Rgba {
        with_alpha(color, self.glass_alpha)
    }

    #[allow(dead_code)]
    fn state_layer(&self, content: Rgba, pressed: bool) -> Rgba {
        // StateLayerTokens: HoverOpacity=0.08, PressedOpacity=0.10.
        with_alpha(content, if pressed { STATE_PRESSED } else { STATE_HOVER })
    }

    #[allow(dead_code)]
    fn state_hover(&self) -> Rgba {
        self.state_layer(self.on_surface, false)
    }

    #[allow(dead_code)]
    fn state_pressed(&self) -> Rgba {
        self.state_layer(self.on_surface, true)
    }

    fn state_focus(&self, content: Rgba) -> Rgba {
        with_alpha(content, STATE_FOCUS)
    }

}

// ---------------------------------------------------------------------------
// Configure System
// ---------------------------------------------------------------------------

mod notification_settings;
mod pref_page;
pub use notification_settings::NotificationSetting;
pub use pref_page::PrefRowLayout;
pub use pref_page::{FontPanelLayout, FONT_ITEM_H, FONT_VISIBLE_ROWS};


#[cfg(test)]
mod paint_test_support;
#[cfg(test)]
mod paint_bar_tests;
#[cfg(test)]
mod paint_settings_tests;
#[cfg(test)]
mod paint_launcher_tests;
#[cfg(test)]
mod paint_dock_tests;
#[cfg(test)]
mod paint_shapes_tests;
#[cfg(test)]
mod paint_live_tests;
