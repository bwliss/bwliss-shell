// SPDX-License-Identifier: MPL-2.0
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
use bwliss_shell::motion::{MotionRole, Spring};
use bwliss_shell::prefs_schema::PrefControl;
use bwliss_shell::shapes::{self, Cubic, MaterialShape, ShapeGeometry, RADIAL_SAMPLES};
use bwliss_shell::status::PlaybackState;
use bwliss_shell::theme::{LogoColor, Rgb, ThemePalette};
use bwliss_shell::widgets::WeatherInfo;
use bwliss_shell::workspaces::{BarWorkspace, WorkspaceBar, MAX_VISIBLE_WORKSPACES};

pub use super::Rect;
use super::{
    hex, mix_rgb, text_vcenter, with_alpha, FontFamily, RectItem, RectMask, Rgba, Scene, TextAnchor,
};
pub use bwliss_shell::typography::TypeRole;

mod compositor_settings;
mod emoji;
pub use emoji::*;
mod health_settings;
mod inline_edit;
pub use inline_edit::*;
mod launcher;
use launcher::capped_text;
pub use launcher::*;
mod matugen_settings;

mod bar_layout;
mod bar_scene;
mod dock;
mod dock_preview;
mod settings_layout;
mod settings_scene;
mod wallpaper_strip;
mod weather_icon;
pub use bar_layout::*;
pub use bar_scene::*;
pub use dock::*;
pub use dock_preview::*;
pub use settings_layout::*;
pub use settings_scene::*;
pub use wallpaper_strip::*;

pub const BAR_HEIGHT: f32 = 35.0;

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
    on_surface: Rgba,
    on_surface_rgb: Rgb,
    on_surface_variant: Rgba,
    outline: Rgba,
    outline_variant: Rgba,
    primary: Rgba,
    primary_rgb: Rgb,
    on_primary: Rgba,
    /* Lucid `fgOnFill`: tone 98 in light schemes, tone 20 in dark ones. */
    fg_on_fill: Rgba,
    secondary: Rgba,
    secondary_container: Rgba,
    on_secondary_container: Rgba,
    error: Rgba,
    error_rgb: Rgb,
    on_error_rgb: Rgb,
    /* Lucid Theme.fs(): authored type sizes through fontScale * 0.9 * uiScale. */
    type_scale: f32,
    is_light: bool,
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

    fn from_theme_with_look(theme: &ThemePalette, look: &LookConfig) -> Self {
        let mut palette = Self::from_theme_with_glass(theme, look.glass_alpha);
        palette.type_scale = look.type_scale;
        palette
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
            on_surface: rgba(theme.on_surface, 1.0),
            on_surface_rgb: theme.on_surface,
            on_surface_variant: rgba(theme.on_surface_variant, 1.0),
            outline: rgba(theme.outline, 1.0),
            outline_variant: rgba(theme.outline_variant, 1.0),
            primary: rgba(theme.primary, 1.0),
            primary_rgb: theme.primary,
            on_primary: rgba(theme.on_primary, 1.0),
            fg_on_fill: rgba(theme.on_fill_ink(), 1.0),
            secondary: rgba(theme.secondary, 1.0),
            secondary_container: rgba(theme.secondary_container, 1.0),
            on_secondary_container: rgba(theme.on_secondary_container, 1.0),
            error: rgba(theme.error, 1.0),
            error_rgb: theme.error,
            on_error_rgb: theme.on_error,
            type_scale: 0.9,
            is_light: theme.is_light(),
        }
    }

    /// Lucid `Theme.fs(px)`: an authored size through the active type scale.
    pub fn fs(&self, authored_px: f32) -> f32 {
        js_round(authored_px * self.type_scale)
    }

    /// An authored role through the active type scale.
    pub fn role_size(&self, role: bwliss_shell::typography::TypeRole) -> f32 {
        bwliss_shell::typography::role_size(role, self.type_scale)
    }

    pub fn is_light(&self) -> bool {
        self.is_light
    }

    /// Lucid `Theme.divider`: outline variant at a lower alpha in light
    /// schemes so hairlines read as separators rather than borders.
    pub fn divider(&self) -> Rgba {
        with_alpha(self.outline_variant, if self.is_light { 0.7 } else { 0.55 })
    }

    fn with_blur(&self, color: Rgba) -> Rgba {
        with_alpha(color, self.glass_alpha)
    }

    fn to_tooltip_theme(&self) -> ThemePalette {
        let to_rgb = |c: Rgba| -> Rgb {
            [
                (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            ]
        };
        ThemePalette {
            primary: to_rgb(self.primary),
            surface_container_high: to_rgb(self.container_high),
            outline_variant: to_rgb(self.outline_variant),
            on_surface: to_rgb(self.on_surface),
            on_surface_variant: to_rgb(self.on_surface_variant),
            ..ThemePalette::default()
        }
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

pub mod keybinds_ui;
mod notification_settings;
mod pref_page;
pub use keybinds_ui::{KeybindCaptureTarget, KeybindDraft, KeybindDraftFocus, KeybindsUiModel};
pub use notification_settings::NotificationSetting;
pub use pref_page::PrefRowLayout;
pub use pref_page::{FontPanelLayout, FONT_ITEM_H, FONT_VISIBLE_ROWS};

#[cfg(test)]
mod paint_bar_tests;
#[cfg(test)]
mod paint_dock_tests;
#[cfg(test)]
mod paint_launcher_tests;
#[cfg(test)]
mod paint_live_tests;
#[cfg(test)]
mod paint_proof_tests;
#[cfg(test)]
mod paint_settings_tests;
#[cfg(test)]
mod paint_shapes_tests;
#[cfg(test)]
mod paint_test_support;
