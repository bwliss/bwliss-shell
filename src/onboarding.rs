// SPDX-License-Identifier: MPL-2.0
//! Full-screen Material 3 Expressive onboarding stage shown after the startup
//! loading screen and before the 3D desktop reveal (and reopenable from
//! Settings → About).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use bwliss_shell::health::{self, HealthCheck, HealthFix, HealthStatus};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::matugen::MATUGEN_SCHEMES;
use bwliss_shell::motion::{MotionRole, MotionScheme, Spring};
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;
use glint::desktop_widgets::text_width;
use glint::render::{
    icon_vcenter, slider::Slider, text_vcenter, with_alpha, BlurClip, Card3dItem, FontFamily,
    Rect, Rgba, Scene, TextAnchor,
};
use glint::widgets::RippleTween;

pub const STEP_COUNT: usize = 8;

/// Exact dark Material 3 palette extracted from `m3e-iris-bloom.png`
/// (`scheme-tonal-spot`, `--source-color-index 0`) so onboarding starts
/// vibrant from frame zero instead of inheriting monochrome host caches.
pub fn iris_bloom_dark() -> ThemePalette {
    ThemePalette {
        source_color: [0x65, 0x50, 0xc8],
        primary: [0xc9, 0xbe, 0xff],
        on_primary: [0x31, 0x28, 0x5f],
        primary_container: [0x48, 0x3f, 0x77],
        on_primary_container: [0xe6, 0xde, 0xff],
        inverse_primary: [0x60, 0x57, 0x90],
        secondary: [0xc9, 0xc3, 0xdc],
        on_secondary: [0x31, 0x2e, 0x41],
        secondary_container: [0x48, 0x44, 0x59],
        on_secondary_container: [0xe6, 0xdf, 0xf9],
        tertiary: [0xed, 0xb8, 0xcc],
        on_tertiary: [0x48, 0x25, 0x35],
        tertiary_container: [0x62, 0x3b, 0x4c],
        on_tertiary_container: [0xff, 0xd8, 0xe6],
        error: [0xff, 0xb4, 0xab],
        on_error: [0x69, 0x00, 0x03],
        error_container: [0x93, 0x00, 0x0a],
        on_error_container: [0xff, 0xda, 0xd6],
        surface: [0x14, 0x13, 0x18],
        on_surface: [0xe6, 0xe1, 0xe9],
        surface_variant: [0x48, 0x45, 0x4e],
        on_surface_variant: [0xc9, 0xc5, 0xd0],
        surface_dim: [0x14, 0x13, 0x18],
        surface_bright: [0x3a, 0x38, 0x3e],
        surface_tint: [0xc9, 0xbe, 0xff],
        surface_container_lowest: [0x0f, 0x0d, 0x13],
        surface_container_low: [0x1c, 0x1b, 0x20],
        surface_container: [0x20, 0x1f, 0x25],
        surface_container_high: [0x2b, 0x29, 0x2f],
        surface_container_highest: [0x36, 0x34, 0x3a],
        outline: [0x93, 0x8f, 0x99],
        outline_variant: [0x48, 0x45, 0x4e],
        inverse_surface: [0xe6, 0xe1, 0xe9],
        inverse_on_surface: [0x31, 0x2f, 0x36],
        shadow: [0x00, 0x00, 0x00],
        scrim: [0x00, 0x00, 0x00],
    }
}

/// Complementary light Material 3 palette for `m3e-iris-bloom.png`.
pub fn iris_bloom_light() -> ThemePalette {
    ThemePalette {
        source_color: [0x65, 0x50, 0xc8],
        primary: [0x60, 0x57, 0x90],
        on_primary: [0xff, 0xff, 0xff],
        primary_container: [0xe6, 0xde, 0xff],
        on_primary_container: [0x1c, 0x11, 0x49],
        inverse_primary: [0xc9, 0xbe, 0xff],
        secondary: [0x60, 0x5c, 0x71],
        on_secondary: [0xff, 0xff, 0xff],
        secondary_container: [0xe6, 0xdf, 0xf9],
        on_secondary_container: [0x1c, 0x19, 0x2b],
        tertiary: [0x7c, 0x52, 0x63],
        on_tertiary: [0xff, 0xff, 0xff],
        tertiary_container: [0xff, 0xd8, 0xe6],
        on_tertiary_container: [0x30, 0x11, 0x20],
        error: [0xba, 0x1a, 0x1a],
        on_error: [0xff, 0xff, 0xff],
        error_container: [0xff, 0xda, 0xd6],
        on_error_container: [0x41, 0x00, 0x02],
        surface: [0xfd, 0xf8, 0xff],
        on_surface: [0x1c, 0x1b, 0x20],
        surface_variant: [0xe6, 0xe0, 0xec],
        on_surface_variant: [0x48, 0x45, 0x4e],
        surface_dim: [0xdd, 0xd8, 0xe0],
        surface_bright: [0xfd, 0xf8, 0xff],
        surface_tint: [0x60, 0x57, 0x90],
        surface_container_lowest: [0xff, 0xff, 0xff],
        surface_container_low: [0xf7, 0xf2, 0xfa],
        surface_container: [0xf1, 0xec, 0xf4],
        surface_container_high: [0xeb, 0xe6, 0xee],
        surface_container_highest: [0xe6, 0xe1, 0xe9],
        outline: [0x79, 0x75, 0x7f],
        outline_variant: [0xca, 0xc4, 0xcf],
        inverse_surface: [0x31, 0x2f, 0x36],
        inverse_on_surface: [0xf4, 0xef, 0xf7],
        shadow: [0x00, 0x00, 0x00],
        scrim: [0x00, 0x00, 0x00],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliderId {
    MatugenContrast,
    GlassIntensity,
    WindowGaps,
    CornerRadius,
    MotionPace,
    GenieStrength,
    UiScale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DropdownId {
    IconTheme,
    CursorTheme,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum OnboardingHit {
    StartSetup,
    SkipDefaults,
    Back,
    Next,
    Finish,
    StepDot(usize),
    ToggleDontShowAgain,
    HealthFix(HealthFix),
    SelectWallpaper(usize),
    ChooseWallpaperFolder,
    ColorMode(&'static str),
    MatugenScheme(&'static str),
    InstallMatugenTemplates,
    BarStyle(&'static str),
    BarPosition(&'static str),
    DockStyle(&'static str),
    DockPosition(&'static str),
    DockAutoHide,
    OsdStyle(&'static str),
    OsdPosition(&'static str),
    WindowLayout(&'static str),
    WorkspaceTransition(&'static str),
    Slider(SliderId),
    DropdownTrigger(DropdownId),
    DropdownOption(DropdownId, usize),
    Clock24h,
    Units(&'static str),
}

#[derive(Clone, Debug)]
pub struct OnboardingDraft {
    pub wallpaper: Option<PathBuf>,
    pub wallpaper_folder: String,
    pub color_mode: String,
    pub matugen_scheme: String,
    pub matugen_contrast: f64,
    pub glass_amount: f64,
    pub bar_style: String,
    pub bar_position: String,
    pub dock_style: String,
    pub dock_position: String,
    pub dock_auto_hide: bool,
    pub osd_style: String,
    pub osd_position: String,
    pub window_layout: String,
    pub workspace_transition: String,
    pub window_gaps_in: f64,
    pub window_rounding: f64,
    pub motion_scale: f64,
    /// 0.0 = off, >0.0..=1.0 = genie minimize expressiveness (no raw ms shown).
    pub genie_strength: f64,
    pub icon_theme: String,
    pub cursor_theme: String,
    pub cursor_size: f64,
    pub ui_scale: f64,
    pub clock_24h: bool,
    pub units: String,
    pub dont_show_again: bool,
}

impl OnboardingDraft {
    pub fn from_prefs(extra: &serde_json::Map<String, serde_json::Value>) -> Self {
        let s = |k: &str, d: &str| {
            extra
                .get(k)
                .and_then(serde_json::Value::as_str)
                .filter(|v| !v.is_empty())
                .unwrap_or(d)
                .to_owned()
        };
        let f = |k: &str, d: f64| extra.get(k).and_then(serde_json::Value::as_f64).unwrap_or(d);
        let b = |k: &str, d: bool| extra.get(k).and_then(serde_json::Value::as_bool).unwrap_or(d);
        let scheme = s("matugenScheme", "scheme-tonal-spot");
        // Never force monochrome as the onboarding starting scheme.
        let safe_scheme = if scheme == "scheme-monochrome" {
            "scheme-tonal-spot".to_owned()
        } else {
            scheme
        };
        let genie_enabled = b("compositorGenieEnabled", true);
        let fold_ms = f("genieFoldMs", 420.0);
        let genie_strength = if !genie_enabled {
            0.0
        } else {
            ((fold_ms - 200.0) / 460.0).clamp(0.15, 1.0)
        };
        let default_icon = bwliss_shell::prefs_schema::icon_themes()
            .into_iter()
            .find(|n| n == "MacTahoe-dark" || n == "WhiteSur-dark" || n == "Adwaita")
            .unwrap_or_default();
        let default_cursor = bwliss_shell::prefs_schema::cursor_themes()
            .into_iter()
            .find(|n| n == "aosp-cursors")
            .unwrap_or_else(|| "aosp-cursors".to_owned());
        Self {
            wallpaper: None,
            wallpaper_folder: s("wallpaperFolder", ""),
            color_mode: s("colorMode", "dark"),
            matugen_scheme: safe_scheme,
            matugen_contrast: f("matugenContrast", 0.0).clamp(0.0, 1.0),
            glass_amount: f("glassAmount", 0.4).clamp(0.15, 0.90),
            bar_style: s("barStyle", "island"),
            bar_position: s("barPosition", "top"),
            dock_style: s("dockStyle", "island"),
            dock_position: {
                let bp = s("barPosition", "top");
                let dp = s("dockPosition", "");
                if dp.is_empty() {
                    if bp == "bottom" { "bottom".to_owned() } else { "bottom".to_owned() }
                } else {
                    dp
                }
            },
            dock_auto_hide: b("dockAutoHide", true),
            osd_style: s("osdStyle", "notch"),
            osd_position: s("osdPosition", "top_left"),
            window_layout: s("windowLayout", "grid"),
            workspace_transition: s("workspaceTransition", "slidefade"),
            window_gaps_in: f("windowGapsIn", 12.0).clamp(0.0, 32.0),
            window_rounding: f("windowRounding", 20.0).clamp(0.0, 32.0),
            motion_scale: f("motionScale", 0.5).clamp(0.25, 1.5),
            genie_strength,
            icon_theme: s("envIconTheme", &default_icon),
            cursor_theme: s("envCursorTheme", &default_cursor),
            cursor_size: f("cursorSize", 24.0),
            ui_scale: f("uiScale", 1.0).clamp(0.75, 1.5),
            clock_24h: b("clock24h", false),
            units: s("units", "metric"),
            dont_show_again: true,
        }
    }

    pub fn apply_to(&self, extra: &mut serde_json::Map<String, serde_json::Value>) {
        use serde_json::Value;
        extra.insert("wallpaperFolder".into(), Value::String(self.wallpaper_folder.clone()));
        extra.insert("colorMode".into(), Value::String(self.color_mode.clone()));
        extra.insert("envThemeMode".into(), Value::String(self.color_mode.clone()));
        extra.insert("envColorScheme".into(), Value::String(self.color_mode.clone()));
        extra.insert("matugenScheme".into(), Value::String(self.matugen_scheme.clone()));
        extra.insert("matugenContrast".into(), Value::from(self.matugen_contrast));
        extra.insert("glassAmount".into(), Value::from(self.glass_amount));
        extra.insert("barStyle".into(), Value::String(self.bar_style.clone()));
        extra.insert("barPosition".into(), Value::String(self.bar_position.clone()));
        extra.insert("dockStyle".into(), Value::String(self.dock_style.clone()));
        extra.insert("dockPosition".into(), Value::String(self.dock_position.clone()));
        extra.insert("dockAutoHide".into(), Value::Bool(self.dock_auto_hide));
        extra.insert("osdStyle".into(), Value::String(self.osd_style.clone()));
        extra.insert("osdPosition".into(), Value::String(self.osd_position.clone()));
        extra.insert("windowLayout".into(), Value::String(self.window_layout.clone()));
        extra.insert("workspaceTransition".into(), Value::String(self.workspace_transition.clone()));
        extra.insert("windowGapsIn".into(), Value::from(self.window_gaps_in));
        extra.insert("windowRounding".into(), Value::from(self.window_rounding));
        extra.insert("motionScale".into(), Value::from(self.motion_scale));
        let genie_on = self.genie_strength > 0.02;
        extra.insert("compositorGenieEnabled".into(), Value::Bool(genie_on));
        if genie_on {
            let fold = (200.0 + self.genie_strength * 460.0).round();
            let unfold = (160.0 + self.genie_strength * 360.0).round();
            extra.insert("genieFoldMs".into(), Value::from(fold));
            extra.insert("genieUnfoldMs".into(), Value::from(unfold));
        }
        if !self.icon_theme.trim().is_empty() {
            extra.insert("envIconTheme".into(), Value::String(self.icon_theme.clone()));
        }
        if !self.cursor_theme.trim().is_empty() {
            extra.insert("envCursorTheme".into(), Value::String(self.cursor_theme.clone()));
        }
        extra.insert("cursorSize".into(), Value::from(self.cursor_size));
        extra.insert("uiScale".into(), Value::from(self.ui_scale));
        extra.insert("clock24h".into(), Value::Bool(self.clock_24h));
        extra.insert("units".into(), Value::String(self.units.clone()));
        if self.wallpaper.is_some() {
            extra.insert("themeId".into(), Value::String("matugen".into()));
            extra.insert("palettePreset".into(), Value::String("matugen".into()));
        }
        extra.insert("onboardingCompleted".into(), Value::Bool(self.dont_show_again));
    }
}

pub enum OnboardingAction {
    None,
    SkipWithDefaults,
    Complete,
    ApplyWallpaper(PathBuf),
    RegenerateMatugen,
    InstallMatugenTemplates,
    ChooseWallpaperFolder,
    RunHealthFix(HealthFix),
    SetColorMode(String),
}

pub struct OnboardingWallpaper {
    pub path: PathBuf,
    pub label: String,
    pub asset: Option<Arc<IconAsset>>,
}

#[derive(Clone, Copy, Debug)]
struct PaletteF {
    primary: [f32; 3],
    on_primary: [f32; 3],
    primary_container: [f32; 3],
    on_primary_container: [f32; 3],
    secondary: [f32; 3],
    secondary_container: [f32; 3],
    tertiary: [f32; 3],
    error: [f32; 3],
    surface: [f32; 3],
    surface_container: [f32; 3],
    surface_container_high: [f32; 3],
    on_surface: [f32; 3],
    on_surface_variant: [f32; 3],
    outline_variant: [f32; 3],
}

impl PaletteF {
    fn from_palette(p: &ThemePalette) -> Self {
        let f = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
        Self {
            primary: f(p.primary),
            on_primary: f(p.on_primary),
            primary_container: f(p.primary_container),
            on_primary_container: f(p.on_primary_container),
            secondary: f(p.secondary),
            secondary_container: f(p.secondary_container),
            tertiary: f(p.tertiary),
            error: f(p.error),
            surface: f(p.surface),
            surface_container: f(p.surface_container),
            surface_container_high: f(p.surface_container_high),
            on_surface: f(p.on_surface),
            on_surface_variant: f(p.on_surface_variant),
            outline_variant: f(p.outline_variant),
        }
    }

    fn lerp_toward(&mut self, target: &Self, k: f32) {
        let l = |a: &mut [f32; 3], b: &[f32; 3]| {
            a[0] += (b[0] - a[0]) * k;
            a[1] += (b[1] - a[1]) * k;
            a[2] += (b[2] - a[2]) * k;
        };
        l(&mut self.primary, &target.primary);
        l(&mut self.on_primary, &target.on_primary);
        l(&mut self.primary_container, &target.primary_container);
        l(&mut self.on_primary_container, &target.on_primary_container);
        l(&mut self.secondary, &target.secondary);
        l(&mut self.secondary_container, &target.secondary_container);
        l(&mut self.tertiary, &target.tertiary);
        l(&mut self.error, &target.error);
        l(&mut self.surface, &target.surface);
        l(&mut self.surface_container, &target.surface_container);
        l(&mut self.surface_container_high, &target.surface_container_high);
        l(&mut self.on_surface, &target.on_surface);
        l(&mut self.on_surface_variant, &target.on_surface_variant);
        l(&mut self.outline_variant, &target.outline_variant);
    }

    fn rgba(c: [f32; 3], a: f32) -> Rgba {
        [c[0], c[1], c[2], a.clamp(0.0, 1.0)]
    }
}

pub struct OnboardingState {
    pub step: usize,
    pub prev_step: usize,
    pub step_dir: f32,
    pub step_anim: Spring,
    pub intro_started: Instant,
    pub step_started: Instant,
    pub last_tick: Instant,
    pub time_secs: f32,
    pub pointer: (f32, f32),
    pub pointer_norm_x: Spring,
    pub pointer_norm_y: Spring,
    pub hover: Option<OnboardingHit>,
    pub pressed: Option<OnboardingHit>,
    pub active_slider: Option<SliderId>,
    pub slider_tracks: Vec<(SliderId, Rect)>,
    pub open_dropdown: Option<DropdownId>,
    pub dropdown_anchor: Rect,
    pub dropdown_scroll: f32,
    pub dropdown_scroll_target: f32,
    pub dropdown_panel_rect: Rect,
    pub dropdown_scrollbar_track: Rect,
    pub dropdown_scrollbar_drag: bool,
    pub icon_themes: Vec<String>,
    pub cursor_themes: Vec<String>,
    pub cta_hover: Spring,
    pub cta_press: Spring,
    pub cta_mag_x: Spring,
    pub cta_mag_y: Spring,
    pub cta_center: (f32, f32),
    pub dock_hide_spring: Spring,
    pub clock24_spring: Spring,
    pub dont_show_spring: Spring,
    pub skip_x_spring: Spring,
    pub skip_x_init: bool,
    pub bg_blur: Spring,
    pub exit_fade: Spring,
    pub exiting: bool,
    pub exit_complete_action: Option<OnboardingExit>,
    pub ripples: Vec<(OnboardingHit, (f32, f32), RippleTween)>,
    pub hover_anim: HashMap<OnboardingHit, f32>,
    pub press_anim: HashMap<OnboardingHit, f32>,
    pub regions: Vec<(Rect, OnboardingHit)>,
    pub checks: Vec<HealthCheck>,
    pub fixing: Option<HealthFix>,
    pub wallpapers: Vec<OnboardingWallpaper>,
    pub wallpaper_idx: usize,
    pub carousel_pos: Spring,
    pub draft: OnboardingDraft,
    pub status_toast: Option<(String, Instant)>,
    pub dot_widths: [Spring; STEP_COUNT],
    pub bg_light_mix: Spring,
    palette_cur: PaletteF,
    palette_tgt: PaletteF,
    pub matugen_ready: bool,
    pub matugen_generating: bool,
    pub viewport: (f32, f32),
    deband_asset: Option<Arc<IconAsset>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingExit {
    SkipWithDefaults,
    Complete,
}

impl OnboardingState {
    pub fn new(extra: &serde_json::Map<String, serde_json::Value>, wallpapers: Vec<PathBuf>) -> Self {
        let now = Instant::now();
        let mut draft = OnboardingDraft::from_prefs(extra);
        let wp_items: Vec<OnboardingWallpaper> = wallpapers
            .into_iter()
            .map(|path| {
                let raw = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Wallpaper");
                let label = prettify_wallpaper_name(raw);
                OnboardingWallpaper {
                    path,
                    label,
                    asset: None,
                }
            })
            .collect();
        if let Some(first) = wp_items.first() {
            draft.wallpaper = Some(first.path.clone());
        }
        let checks = health::run_all_checks(extra);
        let matugen_ready = bwliss_shell::matugen::probe_status(extra).templates_ready();
        let is_light = draft.color_mode == "light";
        let initial_pal = if is_light {
            iris_bloom_light()
        } else {
            iris_bloom_dark()
        };
        let pal_f = PaletteF::from_palette(&initial_pal);
        let mut icon_themes = bwliss_shell::prefs_schema::icon_themes();
        if icon_themes.is_empty() {
            icon_themes.push("Adwaita".to_owned());
        }
        if !draft.icon_theme.is_empty() && !icon_themes.iter().any(|t| t == &draft.icon_theme) {
            icon_themes.insert(0, draft.icon_theme.clone());
        }
        let mut cursor_themes = bwliss_shell::prefs_schema::cursor_themes();
        if cursor_themes.is_empty() {
            cursor_themes.push("aosp-cursors".to_owned());
        }
        if !draft.cursor_theme.is_empty() && !cursor_themes.iter().any(|t| t == &draft.cursor_theme)
        {
            cursor_themes.insert(0, draft.cursor_theme.clone());
        }
        let mut dot_widths = std::array::from_fn(|_| {
            Spring::spatial(10.0, MotionScheme::Expressive, MotionRole::FastSpatial)
        });
        dot_widths[0] = Spring::spatial(34.0, MotionScheme::Expressive, MotionRole::FastSpatial);
        let mut step_anim = Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::SlowSpatial);
        step_anim.retarget(1.0);
        Self {
            step: 0,
            prev_step: 0,
            step_dir: 1.0,
            step_anim,
            intro_started: now,
            step_started: now,
            last_tick: now,
            time_secs: 0.0,
            pointer: (640.0, 400.0),
            pointer_norm_x: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::DefaultSpatial),
            pointer_norm_y: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::DefaultSpatial),
            hover: None,
            pressed: None,
            active_slider: None,
            slider_tracks: Vec::new(),
            open_dropdown: None,
            dropdown_anchor: Rect::new(0.0, 0.0, 0.0, 0.0),
            dropdown_scroll: 0.0,
            dropdown_scroll_target: 0.0,
            dropdown_panel_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            dropdown_scrollbar_track: Rect::new(0.0, 0.0, 0.0, 0.0),
            dropdown_scrollbar_drag: false,
            icon_themes,
            cursor_themes,
            cta_hover: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_press: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_mag_x: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_mag_y: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_center: (640.0, 520.0),
            dock_hide_spring: Spring::spatial(
                if draft.dock_auto_hide { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::FastSpatial,
            ),
            clock24_spring: Spring::spatial(
                if draft.clock_24h { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::FastSpatial,
            ),
            dont_show_spring: Spring::spatial(
                if draft.dont_show_again { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::FastSpatial,
            ),
            skip_x_spring: Spring::spatial(
                0.0,
                MotionScheme::Expressive,
                MotionRole::DefaultSpatial,
            ),
            skip_x_init: false,
            bg_blur: Spring::effects(8.0, MotionScheme::Expressive, MotionRole::SlowEffects),
            exit_fade: Spring::effects(0.0, MotionScheme::Expressive, MotionRole::SlowEffects),
            exiting: false,
            exit_complete_action: None,
            ripples: Vec::new(),
            hover_anim: HashMap::new(),
            press_anim: HashMap::new(),
            regions: Vec::new(),
            checks,
            fixing: None,
            wallpapers: wp_items,
            wallpaper_idx: 0,
            carousel_pos: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::DefaultSpatial),
            draft,
            status_toast: None,
            dot_widths,
            bg_light_mix: Spring::effects(
                if is_light { 1.0 } else { 0.0 },
                MotionScheme::Expressive,
                MotionRole::SlowEffects,
            ),
            palette_cur: pal_f,
            palette_tgt: pal_f,
            matugen_ready,
            matugen_generating: false,
            viewport: (1280.0, 800.0),
            deband_asset: build_deband_noise_asset(128),
        }
    }

    pub fn set_preview_palette(&mut self, palette: ThemePalette) {
        self.palette_tgt = PaletteF::from_palette(&palette);
    }

    pub fn set_step(&mut self, next: usize) {
        let target = next.min(STEP_COUNT - 1);
        if target == self.step {
            return;
        }
        self.prev_step = self.step;
        self.step_dir = if target > self.step { 1.0 } else { -1.0 };
        self.step = target;
        self.step_started = Instant::now();
        self.step_anim = Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::DefaultSpatial);
        self.step_anim.retarget(1.0);
        for (i, dot) in self.dot_widths.iter_mut().enumerate() {
            dot.retarget(if i == target { 34.0 } else { 10.0 });
        }
        let blur_target = match target {
            0 => 8.0,
            7 => 14.0,
            _ => 36.0,
        };
        self.bg_blur.retarget(blur_target);
        self.hover = None;
        self.pressed = None;
        self.active_slider = None;
        self.open_dropdown = None;
        self.dropdown_scrollbar_drag = false;
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    pub fn tick(&mut self, dt_override: Option<f32>) -> Option<OnboardingExit> {
        let now = Instant::now();
        let dt = dt_override
            .unwrap_or_else(|| now.saturating_duration_since(self.last_tick).as_secs_f32())
            .clamp(0.001, 0.05);
        self.last_tick = now;
        self.time_secs += dt;

        self.step_anim.step(dt);
        self.pointer_norm_x.step(dt);
        self.pointer_norm_y.step(dt);
        self.carousel_pos.step(dt);
        self.bg_blur.step(dt);
        self.bg_light_mix
            .retarget(if self.draft.color_mode == "light" { 1.0 } else { 0.0 });
        self.bg_light_mix.step(dt);

        // Smooth real-time palette interpolation
        let pal_k = 1.0 - (-dt * 8.0).exp();
        self.palette_cur.lerp_toward(&self.palette_tgt, pal_k);

        self.dock_hide_spring
            .retarget(if self.draft.dock_auto_hide { 1.0 } else { 0.0 });
        self.dock_hide_spring.step(dt);
        self.clock24_spring
            .retarget(if self.draft.clock_24h { 1.0 } else { 0.0 });
        self.clock24_spring.step(dt);
        self.dont_show_spring
            .retarget(if self.draft.dont_show_again { 1.0 } else { 0.0 });
        self.dont_show_spring.step(dt);
        self.skip_x_spring.step(dt);
        let dd_k = 1.0 - (-dt * 16.0).exp();
        self.dropdown_scroll += (self.dropdown_scroll_target - self.dropdown_scroll) * dd_k;
        if (self.dropdown_scroll_target - self.dropdown_scroll).abs() < 0.1 {
            self.dropdown_scroll = self.dropdown_scroll_target;
        }

        // Smooth per-widget hover and press transitions
        let hov_k = 1.0 - (-dt * 18.0).exp();
        let prs_k = 1.0 - (-dt * 24.0).exp();
        if let Some(h_hit) = self.hover.clone() {
            self.hover_anim.entry(h_hit).or_insert(0.0);
        }
        for (k, v) in self.hover_anim.iter_mut() {
            let tgt = if self.hover.as_ref() == Some(k) { 1.0 } else { 0.0 };
            *v += (tgt - *v) * hov_k;
        }
        self.hover_anim.retain(|k, v| *v > 0.005 || self.hover.as_ref() == Some(k));

        if let Some(p_hit) = self.pressed.clone() {
            self.press_anim.entry(p_hit).or_insert(0.0);
        }
        for (k, v) in self.press_anim.iter_mut() {
            let tgt = if self.pressed.as_ref() == Some(k) { 1.0 } else { 0.0 };
            *v += (tgt - *v) * prs_k;
        }
        self.press_anim.retain(|k, v| *v > 0.005 || self.pressed.as_ref() == Some(k));

        let cta_h = matches!(self.hover, Some(OnboardingHit::StartSetup | OnboardingHit::Finish));
        let cta_p = matches!(self.pressed, Some(OnboardingHit::StartSetup | OnboardingHit::Finish));
        self.cta_hover.retarget(if cta_h { 1.0 } else { 0.0 });
        self.cta_press.retarget(if cta_p { 1.0 } else { 0.0 });
        self.cta_hover.step(dt);
        self.cta_press.step(dt);

        if cta_h {
            let (cx, cy) = self.cta_center;
            let dx = ((self.pointer.0 - cx) / 140.0).clamp(-1.0, 1.0) * 10.0;
            let dy = ((self.pointer.1 - cy) / 60.0).clamp(-1.0, 1.0) * 6.0;
            self.cta_mag_x.retarget(dx);
            self.cta_mag_y.retarget(dy);
        } else {
            self.cta_mag_x.retarget(0.0);
            self.cta_mag_y.retarget(0.0);
        }
        self.cta_mag_x.step(dt);
        self.cta_mag_y.step(dt);

        for dot in &mut self.dot_widths {
            dot.step(dt);
        }
        for (_, _, r) in &mut self.ripples {
            r.advance(dt);
        }
        self.ripples.retain(|(_, _, r)| r.is_active());

        if let Some((_, at)) = &self.status_toast {
            if at.elapsed().as_secs_f32() > 3.2 {
                self.status_toast = None;
            }
        }

        if self.exiting {
            self.exit_fade.retarget(1.0);
            self.exit_fade.step(dt);
            if self.exit_fade.value >= 0.985 {
                return self.exit_complete_action.take();
            }
        }
        None
    }

    pub fn on_scroll(&mut self, delta: f32) {
        if let Some(dd) = self.open_dropdown {
            let count = match dd {
                DropdownId::IconTheme => self.icon_themes.len(),
                DropdownId::CursorTheme => self.cursor_themes.len(),
            };
            let max_scroll = ((count as f32 * 34.0) - (self.dropdown_panel_rect.h - 12.0)).max(0.0);
            self.dropdown_scroll_target = (self.dropdown_scroll_target + delta).clamp(0.0, max_scroll);
        }
    }

    fn apply_slider_at(&mut self, id: SliderId, x: f32) {
        let Some((_, track)) = self.slider_tracks.iter().find(|(s, _)| *s == id).copied() else {
            return;
        };
        let t = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        match id {
            SliderId::MatugenContrast => {
                let v = ((t * 20.0).round() / 20.0) as f64;
                self.draft.matugen_contrast = v.clamp(0.0, 1.0);
            }
            SliderId::GlassIntensity => {
                let raw = 0.15 + t * 0.75;
                let snapped = (raw * 20.0).round() / 20.0;
                self.draft.glass_amount = (snapped as f64).clamp(0.15, 0.90);
            }
            SliderId::WindowGaps => {
                let raw = t * 32.0;
                self.draft.window_gaps_in = ((raw / 2.0).round() * 2.0).clamp(0.0, 32.0) as f64;
            }
            SliderId::CornerRadius => {
                let raw = t * 32.0;
                self.draft.window_rounding = ((raw / 2.0).round() * 2.0).clamp(0.0, 32.0) as f64;
            }
            SliderId::MotionPace => {
                let raw = 0.25 + t * 1.25;
                self.draft.motion_scale = (((raw * 20.0).round() / 20.0) as f64).clamp(0.25, 1.50);
            }
            SliderId::GenieStrength => {
                let v = ((t * 20.0).round() / 20.0) as f64;
                self.draft.genie_strength = if v < 0.06 { 0.0 } else { v.clamp(0.1, 1.0) };
            }
            SliderId::UiScale => {
                let raw = 0.75 + t * 0.75;
                self.draft.ui_scale = (((raw * 20.0).round() / 20.0) as f64).clamp(0.75, 1.50);
            }
        }
    }

    fn scroll_dropdown_to_y(&mut self, y: f32) {
        let Some(dd) = self.open_dropdown else {
            return;
        };
        let count = match dd {
            DropdownId::IconTheme => self.icon_themes.len(),
            DropdownId::CursorTheme => self.cursor_themes.len(),
        };
        let row_h = 34.0;
        let visible_h = (self.dropdown_panel_rect.h - 12.0).max(row_h);
        let max_scroll = ((count as f32 * row_h) - visible_h).max(0.0);
        if max_scroll <= 0.5 || self.dropdown_scrollbar_track.h <= 1.0 {
            return;
        }
        let frac = ((y - self.dropdown_scrollbar_track.y) / self.dropdown_scrollbar_track.h)
            .clamp(0.0, 1.0);
        self.dropdown_scroll_target = frac * max_scroll;
        self.dropdown_scroll = self.dropdown_scroll_target;
    }

    pub fn on_pointer_leave(&mut self) {
        self.hover = None;
        self.pressed = None;
        self.active_slider = None;
        self.dropdown_scrollbar_drag = false;
    }

    pub fn on_pointer_move(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        let (w, h) = (self.viewport.0.max(1.0), self.viewport.1.max(1.0));
        self.pointer_norm_x.retarget(((x / w) - 0.5) * 2.0);
        self.pointer_norm_y.retarget(((y / h) - 0.5) * 2.0);
        if self.dropdown_scrollbar_drag {
            self.scroll_dropdown_to_y(y);
            return;
        }
        if self.active_slider.is_some() && self.pressed.is_none() {
            self.active_slider = None;
        }
        if let Some(slider) = self.active_slider {
            self.apply_slider_at(slider, x);
            self.hover = Some(OnboardingHit::Slider(slider));
            return;
        }
        self.hover = self
            .regions
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
    }

    pub fn on_pointer_press(&mut self, x: f32, y: f32) {
        self.on_pointer_move(x, y);
        if let Some(dd) = self.open_dropdown {
            // Interactable scrollbar track hit area (slightly wider for easy grabbing)
            let sb = self.dropdown_scrollbar_track;
            if sb.w > 0.0 && sb.h > 0.0 && Rect::new(sb.x - 10.0, sb.y, sb.w + 16.0, sb.h).contains(x, y) {
                self.dropdown_scrollbar_drag = true;
                self.scroll_dropdown_to_y(y);
                return;
            }
            let in_panel = self.dropdown_panel_rect.contains(x, y);
            let in_trigger = matches!(self.hover, Some(OnboardingHit::DropdownTrigger(t)) if t == dd);
            if !in_panel && !in_trigger {
                self.open_dropdown = None;
                self.dropdown_scrollbar_drag = false;
                self.pressed = None;
                return;
            }
        }
        if let Some(OnboardingHit::Slider(id)) = self.hover.clone() {
            self.active_slider = Some(id);
            self.pressed = Some(OnboardingHit::Slider(id));
            self.apply_slider_at(id, x);
            return;
        }
        self.pressed = self.hover.clone();
        if let Some(hit) = self.pressed.clone() {
            let mut ripple = RippleTween::new();
            ripple.start();
            self.ripples.push((hit, (x, y), ripple));
        }
    }

    pub fn on_pointer_release(&mut self, x: f32, y: f32) -> OnboardingAction {
        if self.dropdown_scrollbar_drag {
            self.dropdown_scrollbar_drag = false;
            return OnboardingAction::None;
        }
        if let Some(slider) = self.active_slider.take() {
            self.apply_slider_at(slider, x);
            self.pressed = None;
            if slider == SliderId::MatugenContrast {
                return OnboardingAction::RegenerateMatugen;
            }
            return OnboardingAction::None;
        }
        self.on_pointer_move(x, y);
        let hit = self.pressed.take();
        if hit.is_some() && hit == self.hover {
            return self.activate(hit.unwrap());
        }
        OnboardingAction::None
    }

    pub fn activate(&mut self, hit: OnboardingHit) -> OnboardingAction {
        if self.exiting {
            return OnboardingAction::None;
        }
        match hit {
            OnboardingHit::StartSetup => {
                self.set_step(1);
                OnboardingAction::None
            }
            OnboardingHit::SkipDefaults => {
                self.exiting = true;
                self.exit_complete_action = Some(OnboardingExit::SkipWithDefaults);
                OnboardingAction::SkipWithDefaults
            }
            OnboardingHit::Finish => {
                self.exiting = true;
                self.exit_complete_action = Some(OnboardingExit::Complete);
                OnboardingAction::Complete
            }
            OnboardingHit::Back => {
                if self.step > 0 {
                    self.set_step(self.step - 1);
                }
                OnboardingAction::None
            }
            OnboardingHit::Next => {
                if self.step + 1 < STEP_COUNT {
                    self.set_step(self.step + 1);
                }
                OnboardingAction::None
            }
            OnboardingHit::StepDot(idx) => {
                self.set_step(idx);
                OnboardingAction::None
            }
            OnboardingHit::ToggleDontShowAgain => {
                self.draft.dont_show_again = !self.draft.dont_show_again;
                OnboardingAction::None
            }
            OnboardingHit::HealthFix(fix) => {
                if self.fixing.is_some() {
                    OnboardingAction::None
                } else {
                    OnboardingAction::RunHealthFix(fix)
                }
            }
            OnboardingHit::SelectWallpaper(idx) => {
                if let Some(item) = self.wallpapers.get(idx) {
                    self.wallpaper_idx = idx;
                    self.carousel_pos.retarget(idx as f32);
                    let path = item.path.clone();
                    self.draft.wallpaper = Some(path.clone());
                    self.matugen_generating = true;
                    return OnboardingAction::ApplyWallpaper(path);
                }
                OnboardingAction::None
            }
            OnboardingHit::ChooseWallpaperFolder => OnboardingAction::ChooseWallpaperFolder,
            OnboardingHit::ColorMode(m) => {
                self.draft.color_mode = m.to_owned();
                if m == "light" {
                    self.palette_tgt = PaletteF::from_palette(&iris_bloom_light());
                } else {
                    self.palette_tgt = PaletteF::from_palette(&iris_bloom_dark());
                }
                OnboardingAction::SetColorMode(m.to_owned())
            }
            OnboardingHit::MatugenScheme(s) => {
                self.draft.matugen_scheme = s.to_owned();
                OnboardingAction::RegenerateMatugen
            }
            OnboardingHit::InstallMatugenTemplates => {
                if self.fixing.is_some() {
                    OnboardingAction::None
                } else {
                    OnboardingAction::InstallMatugenTemplates
                }
            }
            OnboardingHit::BarStyle(s) => {
                self.draft.bar_style = s.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::BarPosition(p) => {
                self.draft.bar_position = p.to_owned();
                if p == "bottom" {
                    self.draft.dock_position = "bottom".to_owned();
                }
                OnboardingAction::None
            }
            OnboardingHit::DockStyle(s) => {
                self.draft.dock_style = s.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::DockPosition(p) => {
                self.draft.dock_position = p.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::DockAutoHide => {
                self.draft.dock_auto_hide = !self.draft.dock_auto_hide;
                OnboardingAction::None
            }
            OnboardingHit::OsdStyle(s) => {
                self.draft.osd_style = s.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::OsdPosition(p) => {
                self.draft.osd_position = p.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::WindowLayout(l) => {
                self.draft.window_layout = l.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::WorkspaceTransition(t) => {
                self.draft.workspace_transition = t.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::Slider(_) => OnboardingAction::None,
            OnboardingHit::DropdownTrigger(dd) => {
                if self.open_dropdown == Some(dd) {
                    self.open_dropdown = None;
                    self.dropdown_scrollbar_drag = false;
                } else {
                    self.open_dropdown = Some(dd);
                    self.dropdown_scrollbar_drag = false;
                    // Scroll directly to the currently selected option when opened.
                    let (list, current) = match dd {
                        DropdownId::IconTheme => (&self.icon_themes, &self.draft.icon_theme),
                        DropdownId::CursorTheme => (&self.cursor_themes, &self.draft.cursor_theme),
                    };
                    let row_h = 34.0;
                    let max_rows = 6usize;
                    let shown_rows = list.len().clamp(1, max_rows) as f32;
                    let max_scroll = ((list.len() as f32 * row_h) - (shown_rows * row_h)).max(0.0);
                    if let Some(sel_idx) = list.iter().position(|n| n == current) {
                        let target = (sel_idx as f32 - (shown_rows - 1.0) * 0.5) * row_h;
                        self.dropdown_scroll = target.clamp(0.0, max_scroll);
                        self.dropdown_scroll_target = self.dropdown_scroll;
                    } else {
                        self.dropdown_scroll = 0.0;
                        self.dropdown_scroll_target = 0.0;
                    }
                }
                OnboardingAction::None
            }
            OnboardingHit::DropdownOption(dd, idx) => {
                match dd {
                    DropdownId::IconTheme => {
                        if let Some(name) = self.icon_themes.get(idx).cloned() {
                            self.draft.icon_theme = name;
                        }
                    }
                    DropdownId::CursorTheme => {
                        if let Some(name) = self.cursor_themes.get(idx).cloned() {
                            self.draft.cursor_theme = name;
                        }
                    }
                }
                self.open_dropdown = None;
                OnboardingAction::None
            }
            OnboardingHit::Clock24h => {
                self.draft.clock_24h = !self.draft.clock_24h;
                OnboardingAction::None
            }
            OnboardingHit::Units(u) => {
                self.draft.units = u.to_owned();
                OnboardingAction::None
            }
        }
    }

    /// Builds strictly ordered GPU layers so blurred backdrops, sharp preview
    /// wallpapers, per-surface frosted glass blur slices, clipped desktop UI,
    /// sharp onboarding chrome, and floating dropdown overlays ALWAYS composite
    /// in exact back-to-front order (never letting `append_transformed` unwrap
    /// `foreground_blur` into the wrong pass).
    pub fn build_layers(&mut self, w: f32, h: f32) -> Vec<Scene> {
        self.viewport = (w, h);
        self.regions.clear();
        self.slider_tracks.clear();

        let light = self.bg_light_mix.value.clamp(0.0, 1.0);
        let p = &self.palette_cur;
        let bg_col = [light, light, light, 1.0];
        let mut bg = Scene::new(bg_col);

        let mix_c = |a: Rgba, b: Rgba, t: f32| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                a[3] + (b[3] - a[3]) * t,
            ]
        };

        // Live contrast tuning: smoothly pushes foreground/surface/border
        // separation in real time as the Contrast slider moves (before and
        // after matugen --dry-run resolves).
        let contrast = self.draft.matugen_contrast.clamp(0.0, 1.0) as f32;
        let dark_floor = [0.02, 0.02, 0.03, 1.0];
        let light_ceil = [1.0, 1.0, 1.0, 1.0];
        let primary = mix_c(
            PaletteF::rgba(p.primary, 1.0),
            if light > 0.5 { [0.22, 0.16, 0.45, 1.0] } else { [0.94, 0.90, 1.0, 1.0] },
            contrast * 0.22,
        );
        let secondary = PaletteF::rgba(p.secondary, 1.0);
        let tertiary = PaletteF::rgba(p.tertiary, 1.0);
        let primary_c = mix_c(
            PaletteF::rgba(p.primary_container, 1.0),
            if light > 0.5 { light_ceil } else { dark_floor },
            contrast * 0.18,
        );
        let on_primary = PaletteF::rgba(p.on_primary, 1.0);
        let on_primary_c = PaletteF::rgba(p.on_primary_container, 1.0);
        let secondary_c = PaletteF::rgba(p.secondary_container, 1.0);
        let error = PaletteF::rgba(p.error, 1.0);
        let surf_hi_raw = PaletteF::rgba(p.surface_container_high, 1.0);
        let surf_raw = PaletteF::rgba(p.surface_container, 1.0);
        let surf_hi = mix_c(
            surf_hi_raw,
            if light > 0.5 { light_ceil } else { dark_floor },
            contrast * 0.24,
        );
        let surf = mix_c(
            surf_raw,
            if light > 0.5 { light_ceil } else { dark_floor },
            contrast * 0.34,
        );
        let ink_base = mix_c(PaletteF::rgba(p.on_surface, 1.0), [0.09, 0.08, 0.12, 1.0], light * 0.65);
        let ink = mix_c(
            ink_base,
            if light > 0.5 { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 1.0, 1.0, 1.0] },
            contrast * 0.55,
        );
        let dim_base = mix_c(
            PaletteF::rgba(p.on_surface_variant, 1.0),
            [0.34, 0.33, 0.40, 1.0],
            light * 0.55,
        );
        let dim = mix_c(dim_base, ink, contrast * 0.42);
        // Higher Glass intensity = MORE translucent (glassy); lower = more solid.
        let glass = (self.draft.glass_amount as f32).clamp(0.15, 0.90);
        let card_alpha = (1.0 - glass * 0.78).clamp(0.18, 0.92);
        let chip_alpha = (card_alpha + 0.14).clamp(0.28, 0.96);
        let surface_card = with_alpha(surf, card_alpha);
        let surface_chip = with_alpha(surf_hi, chip_alpha);
        let border_alpha = ((if light > 0.5 { 0.46 } else { 0.38 }) + contrast * 0.42).clamp(0.20, 0.92);
        let border_subtle = with_alpha(
            mix_c(PaletteF::rgba(p.outline_variant, 1.0), ink, contrast * 0.50),
            border_alpha,
        );

        let t = self.time_secs;
        let px = self.pointer_norm_x.value;
        let py = self.pointer_norm_y.value;
        let exit_a = (1.0 - self.exit_fade.value).clamp(0.0, 1.0);

        // Subtle ambient chromatic aura drifting across pure black / pure white
        let aura_a = if light > 0.5 { 0.06 } else { 0.09 } * exit_a;
        let ox1 = w * (0.24 + 0.09 * (t * 0.25).sin()) - px * 24.0;
        let oy1 = h * (0.26 + 0.08 * (t * 0.19).cos()) - py * 18.0;
        let r1 = w.max(h) * 0.44;
        bg.soft_shadow_round_rect(
            ox1 - r1 * 0.5,
            oy1 - r1 * 0.5,
            r1,
            r1,
            r1 * 0.5,
            r1 * 0.38,
            with_alpha(primary, aura_a),
        );

        let ox2 = w * (0.76 + 0.08 * (t * 0.17 + 1.8).cos()) - px * 28.0;
        let oy2 = h * (0.70 + 0.08 * (t * 0.21 + 0.9).sin()) - py * 20.0;
        let r2 = w.max(h) * 0.40;
        bg.soft_shadow_round_rect(
            ox2 - r2 * 0.5,
            oy2 - r2 * 0.5,
            r2,
            r2,
            r2 * 0.5,
            r2 * 0.36,
            with_alpha(tertiary, aura_a * 0.80),
        );

        let ox3 = w * (0.50 + 0.10 * (t * 0.14 + 3.1).sin()) + px * 14.0;
        let oy3 = h * (0.48 + 0.09 * (t * 0.16 + 2.0).cos()) + py * 12.0;
        let r3 = w.max(h) * 0.30;
        bg.soft_shadow_round_rect(
            ox3 - r3 * 0.5,
            oy3 - r3 * 0.5,
            r3,
            r3,
            r3 * 0.5,
            r3 * 0.32,
            with_alpha(secondary, aura_a * 0.50),
        );

        // Soft, lower-amplitude rounded silhouettes (blended gently toward Circle)
        let step_shapes = [
            MaterialShape::Cookie12Sided,
            MaterialShape::Puffy,
            MaterialShape::Clover8Leaf,
            MaterialShape::Flower,
            MaterialShape::Cookie9Sided,
            MaterialShape::Bun,
            MaterialShape::Cookie7Sided,
            MaterialShape::Cookie12Sided,
        ];
        let sh = step_shapes[self.step];
        // Blending ~36-46% toward Circle keeps lobes round & decreases amplitude gently.
        let soften_t = 0.38 + 0.08 * (t * 0.55).sin();
        let bg_sh_sz = (w.min(h) * 0.30).clamp(190.0, 360.0);
        bg.shape_morph_rotated(
            w * 0.85 - bg_sh_sz * 0.5 - px * 20.0,
            h * 0.17 - bg_sh_sz * 0.5 - py * 16.0,
            bg_sh_sz,
            bg_sh_sz,
            sh,
            MaterialShape::Circle,
            soften_t,
            t * 0.10,
            with_alpha(primary, (if light > 0.5 { 0.045 } else { 0.06 }) * exit_a),
        );
        let bg_sh_sz2 = bg_sh_sz * 0.78;
        bg.shape_morph_rotated(
            w * 0.13 - bg_sh_sz2 * 0.5 + px * 14.0,
            h * 0.81 - bg_sh_sz2 * 0.5 + py * 10.0,
            bg_sh_sz2,
            bg_sh_sz2,
            sh,
            MaterialShape::Circle,
            0.42 - 0.06 * (t * 0.55).sin(),
            -t * 0.12,
            with_alpha(tertiary, (if light > 0.5 { 0.04 } else { 0.05 }) * exit_a),
        );

        // Subtle drifting orbital particles
        for i in 0..10 {
            let fi = i as f32;
            let px_i = w * (0.08 + 0.84 * (0.5 + 0.5 * (t * (0.11 + fi * 0.015) + fi * 1.9).sin()));
            let py_i = h * (0.10 + 0.80 * (0.5 + 0.5 * (t * (0.14 + fi * 0.012) + fi * 2.7).cos()));
            let sz = 2.5 + (fi % 3.0) * 1.8;
            let pulse = 0.25 + 0.75 * (0.5 + 0.5 * (t * 1.0 + fi).sin());
            let pcol = match i % 3 {
                0 => primary,
                1 => secondary,
                _ => tertiary,
            };
            bg.round_rect(px_i, py_i, sz, sz, sz * 0.5, with_alpha(pcol, 0.11 * pulse * exit_a));
        }

        let blur_r = self.bg_blur.value.max(0.0);
        let bg_layer = if blur_r > 0.5 { bg.blurred(blur_r) } else { bg };

        let mut mid = Scene::new([0.0; 4]);
        let mut preview_blurs: Vec<Scene> = Vec::new();
        let mut preview_fg_layers: Vec<Scene> = Vec::new();
        let mut fg = Scene::new([0.0; 4]);
        let s_prog = self.step_anim.value;
        let step_alpha = s_prog.clamp(0.0, 1.0) * exit_a;
        let step_scale = 0.93 + 0.07 * s_prog;
        let slide_x = (1.0 - s_prog) * 86.0 * self.step_dir;
        let slide_y = (1.0 - s_prog) * 16.0;
        let mut stage = Scene::new([0.0; 4]);

        let intro_t = (self.intro_started.elapsed().as_secs_f32() / 1.3).clamp(0.0, 1.0);
        let step_elapsed = self.step_started.elapsed().as_secs_f32();
        let rv = move |delay: f32| {
            let u = ((step_elapsed - delay) / 0.52).clamp(0.0, 1.0);
            1.0 - (1.0 - u).powi(5)
        };

        let ctx = PaintCtx {
            w,
            h,
            t,
            primary,
            secondary,
            tertiary,
            primary_c,
            secondary_c,
            on_primary,
            on_primary_c,
            error,
            ink,
            dim,
            surface_card,
            surface_chip,
            border_subtle,
            intro_t,
        };

        match self.step {
            0 => self.paint_welcome(&mut stage, &ctx, rv),
            1 => self.paint_health(&mut stage, &ctx, rv),
            2 => self.paint_wallpapers(&mut stage, &ctx, rv),
            3 => self.paint_matugen(&mut stage, &ctx, rv),
            4 => self.paint_shell_layout(&mut mid, &mut preview_blurs, &mut preview_fg_layers, &mut stage, &ctx, rv),
            5 => self.paint_kitwm(&mut mid, &mut preview_blurs, &mut preview_fg_layers, &mut stage, &ctx, rv),
            6 => self.paint_typography(&mut stage, &ctx, rv),
            _ => self.paint_finale(&mut stage, &ctx, rv),
        }

        fg.append_scaled_transformed(
            &stage,
            (w * 0.5, h * 0.5),
            step_scale,
            (slide_x, slide_y),
            step_alpha,
        );

        // Top progress pill dots (clickable)
        if self.step > 0 {
            let gap = 8.0;
            let total_w: f32 = self.dot_widths.iter().map(|d| d.value).sum::<f32>()
                + gap * (STEP_COUNT as f32 - 1.0);
            let mut dx = w * 0.5 - total_w * 0.5;
            let dy = 24.0;
            for i in 0..STEP_COUNT {
                let dw = self.dot_widths[i].value.max(8.0);
                let active = i == self.step;
                let done = i < self.step;
                let rect = Rect::new(dx, dy, dw, 8.0);
                let col = if active {
                    primary
                } else if done {
                    with_alpha(primary, 0.55)
                } else {
                    with_alpha(ink, 0.18)
                };
                fg.round_rect(rect.x, rect.y, rect.w, rect.h, 4.0, with_alpha(col, col[3] * exit_a));
                self.regions.push((
                    Rect::new(rect.x - 4.0, rect.y - 10.0, rect.w + 8.0, 28.0),
                    OnboardingHit::StepDot(i),
                ));
                dx += dw + gap;
            }
        }

        // Bottom persistent navigation chrome
        self.paint_footer(&mut fg, &ctx, exit_a);

        // Open dropdown popover and status toast live in a dedicated overlay
        // layer composited AFTER `fg` so their backgrounds always occlude
        // underlying text glyphs (glint batches rects before glyphs per scene).
        let mut overlay = Scene::new([0.0; 4]);
        if let Some(dd) = self.open_dropdown {
            self.paint_dropdown_popover(&mut overlay, &ctx, dd);
        }

        // Transient status toast
        if let Some((msg, at)) = &self.status_toast {
            let age = at.elapsed().as_secs_f32();
            let ta = (age / 0.18).min(1.0) * ((3.2 - age) / 0.35).clamp(0.0, 1.0) * exit_a;
            if ta > 0.01 {
                let tw = (text_width(msg, 13.0, 560) + 36.0).clamp(180.0, 520.0);
                let tx = w * 0.5 - tw * 0.5;
                let ty = h - 108.0 - (1.0 - ta) * 8.0;
                overlay.outlined_round_rect(
                    tx,
                    ty,
                    tw,
                    36.0,
                    18.0,
                    1.0,
                    with_alpha(surface_card, 0.98 * ta),
                    with_alpha(border_subtle, ta),
                );
                overlay.text_anchored(
                    tx + tw * 0.5,
                    text_vcenter(ty + 18.0, 13.0),
                    msg,
                    13.0,
                    560,
                    with_alpha(ink, ta),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }

        let mut layers = Vec::with_capacity(6 + preview_blurs.len() + preview_fg_layers.len());
        layers.push(bg_layer);
        // Subtle 8-bit post-blur debanding grain over the ambient glow backdrop.
        if let Some(noise) = self.deband_asset.clone() {
            let mut grain = Scene::new([0.0; 4]);
            let tile = 128.0;
            let mut gy = 0.0;
            while gy < h {
                let mut gx = 0.0;
                while gx < w {
                    grain.image_rounded(gx, gy, tile, tile, 0.0, noise.clone(), if light > 0.5 { 0.018 } else { 0.026 });
                    gx += tile;
                }
                gy += tile;
            }
            layers.push(grain);
        }
        if !mid.images.is_empty() || !mid.rects.is_empty() {
            layers.push(mid);
        }
        layers.extend(preview_blurs);
        layers.extend(preview_fg_layers);
        layers.push(fg);
        if !overlay.rects.is_empty() || !overlay.texts.is_empty() || !overlay.images.is_empty() {
            layers.push(overlay);
        }
        layers
    }

    /// Single-scene convenience wrapper used by headless geometry unit tests.
    pub fn build_scene(&mut self, _theme: &ThemePalette, w: f32, h: f32) -> Scene {
        let layers = self.build_layers(w, h);
        let mut out = Scene::new([0.0; 4]);
        for l in layers {
            out.append_transformed(&l, (0.0, 0.0), 1.0);
        }
        out
    }

    fn hover_t(&self, hit: &OnboardingHit) -> f32 {
        self.hover_anim.get(hit).copied().unwrap_or(0.0).clamp(0.0, 1.0)
    }

    fn press_t(&self, hit: &OnboardingHit) -> f32 {
        self.press_anim.get(hit).copied().unwrap_or(0.0).clamp(0.0, 1.0)
    }

    /// Draws an Android/Material-style ripple strictly clipped inside the widget's
    /// rounded rect bounds so no unclipped click circle ever bleeds across the screen.
    fn paint_widget_ripple(
        &self,
        scene: &mut Scene,
        rect: Rect,
        radius: f32,
        hit: &OnboardingHit,
        color: Rgba,
    ) {
        let matching: Vec<_> = self
            .ripples
            .iter()
            .filter(|(h, _, _)| h == hit)
            .collect();
        if matching.is_empty() {
            return;
        }
        let mut sub = Scene::new([0.0; 4]);
        for (_, (rx, ry), tween) in matching {
            let (grow, fade) = tween.progress();
            let max_r = (rect.w * rect.w + rect.h * rect.h).sqrt() * 0.65;
            let r = (grow * max_r).max(1.0);
            let a = (1.0 - fade) * 0.28;
            if a > 0.004 {
                sub.round_rect(rx - r, ry - r, r * 2.0, r * 2.0, r, with_alpha(color, a));
            }
        }
        if !sub.rects.is_empty() {
            let clipped = sub.clipped_rounded(
                0.0,
                BlurClip {
                    rect: [rect.x, rect.y, rect.w, rect.h],
                    radius,
                    feather: 0.0,
                },
            );
            scene.append_transformed(&clipped, (0.0, 0.0), 1.0);
        }
    }

    fn paint_step_header(
        &self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        eyebrow: &str,
        title: &str,
        subtitle: &str,
        e0: f32,
    ) {
        let cx = ctx.w * 0.5;
        scene.text_anchored(
            cx,
            46.0 + (1.0 - e0) * 10.0,
            eyebrow,
            11.5,
            680,
            with_alpha(ctx.primary, e0 * 0.92),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        scene.text_anchored(
            cx,
            64.0 + (1.0 - e0) * 14.0,
            title,
            34.0,
            720,
            with_alpha(ctx.ink, e0),
            FontFamily::Display,
            TextAnchor::Center,
        );
        if !subtitle.is_empty() {
            scene.text_anchored(
                cx,
                108.0 + (1.0 - e0) * 10.0,
                subtitle,
                14.0,
                430,
                with_alpha(ctx.dim, e0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }

    fn paint_card(&self, scene: &mut Scene, ctx: &PaintCtx, r: Rect, radius: f32, alpha: f32) {
        scene.outlined_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            radius,
            1.0,
            with_alpha(ctx.surface_card, ctx.surface_card[3] * alpha),
            with_alpha(ctx.border_subtle, ctx.border_subtle[3] * alpha),
        );
    }

    fn paint_welcome(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let footer_top = ctx.h - 86.0;

        let e0 = rv(0.0);
        let crest_base = (ctx.h * 0.145).clamp(96.0, 128.0);
        let r_outer2 = crest_base * 0.90;
        let headline_size = (ctx.w * 0.052).clamp(40.0, 70.0);
        let sub_size = 18.0;
        let btn_h_base = 60.0;
        let gap1 = 36.0;
        let gap2 = 16.0;
        let gap3 = 44.0;
        let stack_h = r_outer2 * 2.0 + gap1 + headline_size + gap2 + sub_size + gap3 + btn_h_base;
        let top_y = ((footer_top - stack_h) * 0.5).max(32.0);
        let crest_cy = top_y + r_outer2;
        let headline_y = top_y + r_outer2 * 2.0 + gap1;
        let sub_y = headline_y + headline_size + gap2;
        let btn_cy = sub_y + sub_size + gap3 + btn_h_base * 0.5;

        let intro_bloom = 0.76 + 0.24 * ctx.intro_t;
        let crest_sz = crest_base * (0.70 + 0.30 * e0);
        // Gentle, very slow vertical hover (no rings around the logo).
        let bob_y = (ctx.t * 0.65).sin() * 6.0;
        let logo_cy = crest_cy + bob_y;
        let halo_pulse = (1.0 + 0.05 * (ctx.t * 1.1).sin()) * intro_bloom;
        scene.soft_shadow_round_rect(
            cx - crest_sz * 0.68 * halo_pulse,
            logo_cy - crest_sz * 0.68 * halo_pulse,
            crest_sz * 1.36 * halo_pulse,
            crest_sz * 1.36 * halo_pulse,
            crest_sz * 0.68 * halo_pulse,
            56.0,
            with_alpha(ctx.primary, 0.08 * e0),
        );
        // Rounder, softer amplitude crest morphing between Cookie12Sided & Circle
        scene.shape_morph_rotated(
            cx - crest_sz * 0.5,
            logo_cy - crest_sz * 0.5,
            crest_sz,
            crest_sz,
            MaterialShape::Cookie12Sided,
            MaterialShape::Circle,
            0.34 + 0.14 * (ctx.t * 0.55).sin(),
            ctx.t * 0.10,
            with_alpha(ctx.primary_c, 0.94 * e0),
        );
        let mark_sz = crest_base * 0.48;
        let mark_tint = [
            (ctx.on_primary_c[0] * 255.0).round() as u8,
            (ctx.on_primary_c[1] * 255.0).round() as u8,
            (ctx.on_primary_c[2] * 255.0).round() as u8,
        ];
        scene.mark(cx - mark_sz * 0.5, logo_cy - mark_sz * 0.5, mark_sz, Some(mark_tint), e0);

        let e1 = rv(0.14);
        scene.text_anchored(
            cx,
            headline_y + (1.0 - e1) * 24.0,
            "Welcome to Bwliss",
            headline_size,
            720,
            with_alpha(ctx.ink, e1),
            FontFamily::Display,
            TextAnchor::Center,
        );
        let e2 = rv(0.28);
        scene.text_anchored(
            cx,
            sub_y + (1.0 - e2) * 16.0,
            "A blazingly fast, yet beautiful desktop for KitWM.",
            sub_size,
            430,
            with_alpha(ctx.dim, e2),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let e3 = rv(0.42);
        let cta_label = "Start setting up Bwliss";
        let base_btn_w = (text_width(cta_label, 17.0, 660) + 92.0).max(280.0);
        let btn_w = base_btn_w + self.cta_hover.value * 14.0 - self.cta_press.value * 10.0;
        let btn_h = btn_h_base + self.cta_hover.value * 4.0 - self.cta_press.value * 4.0;
        let btn_r = (btn_h * 0.5) * (1.0 - 0.28 * self.cta_press.value) + 12.0 * self.cta_press.value;
        let bx = cx - btn_w * 0.5 + self.cta_mag_x.value;
        let by = btn_cy - btn_h * 0.5 + (1.0 - e3) * 22.0 + self.cta_mag_y.value;
        let btn_rect = Rect::new(bx, by, btn_w, btn_h);
        self.cta_center = (cx, btn_cy);

        let pulse = 0.5 + 0.5 * (ctx.t * 2.6).sin();
        scene.soft_shadow_round_rect(
            bx - 12.0,
            by - 8.0,
            btn_w + 24.0,
            btn_h + 18.0,
            btn_r + 10.0,
            28.0,
            with_alpha(ctx.primary, (0.08 + 0.04 * pulse + 0.06 * self.cta_hover.value) * e3),
        );
        scene.round_rect(bx, by, btn_w, btn_h, btn_r, with_alpha(ctx.primary, e3));
        let sweep = ((ctx.t * 0.52) % 1.65) - 0.32;
        if sweep > 0.0 && sweep < 1.0 {
            let sx = bx + sweep * (btn_w - 64.0);
            let sa = (1.0 - (sweep - 0.5).abs() * 2.0).max(0.0) * 0.24 * e3;
            scene.round_rect(
                sx,
                by + 4.0,
                64.0,
                btn_h - 8.0,
                (btn_h - 8.0) * 0.5,
                with_alpha([1.0, 1.0, 1.0, 1.0], sa),
            );
        }
        if self.cta_hover.value > 0.01 {
            scene.round_rect(
                bx,
                by,
                btn_w,
                btn_h,
                btn_r,
                with_alpha(ctx.on_primary, 0.08 * self.cta_hover.value),
            );
        }
        self.paint_widget_ripple(scene, btn_rect, btn_r, &OnboardingHit::StartSetup, ctx.on_primary);
        scene.text_anchored(
            btn_rect.cx() - 12.0,
            text_vcenter(btn_rect.cy(), 17.0),
            cta_label,
            17.0,
            660,
            with_alpha(ctx.on_primary, e3),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let arrow_nudge = self.cta_hover.value * 5.0 + (ctx.t * 3.0).sin() * 1.5;
        scene.text_anchored(
            btn_rect.right() - 28.0 + arrow_nudge,
            icon_vcenter(btn_rect.cy(), 20.0),
            "arrow_forward",
            20.0,
            400,
            with_alpha(ctx.on_primary, e3),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        self.regions.push((btn_rect, OnboardingHit::StartSetup));
    }

    fn paint_health(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let (ok, warn, fail) = health::summarize(&self.checks);
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(560.0, 860.0);
        let x = cx - card_w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 1 OF 6",
            "System health check",
            &format!("{ok} passing · {warn} warnings · {fail} failing"),
            e0,
        );

        let start_y = 140.0;
        let avail = (footer_top - start_y - 12.0).max(200.0);
        let visible = self.checks.len().min(11);
        let gap = 5.0;
        let row_h = ((avail - gap * (visible.saturating_sub(1) as f32)) / visible.max(1) as f32)
            .clamp(38.0, 52.0);
        for (i, check) in self.checks.iter().take(visible).enumerate() {
            let er = rv(0.04 + i as f32 * 0.035);
            let ry = start_y + i as f32 * (row_h + gap) + (1.0 - er) * 14.0;
            let tr = if i == 0 { 18.0 } else { 7.0 };
            let br = if i + 1 == visible { 18.0 } else { 7.0 };
            scene.round_rect_radii(
                x,
                ry,
                card_w,
                row_h,
                [tr, tr, br, br],
                with_alpha(ctx.surface_card, ctx.surface_card[3] * er),
            );
            let (glyph_name, col) = match check.status {
                HealthStatus::Ok => ("check_circle", ctx.primary),
                HealthStatus::Warn => ("warning", ctx.tertiary),
                HealthStatus::Fail => ("error", ctx.error),
            };
            scene.text_anchored(
                x + 24.0,
                icon_vcenter(ry + row_h * 0.5, 19.0),
                glyph_name,
                19.0,
                400,
                with_alpha(col, er),
                FontFamily::Icons,
                TextAnchor::Center,
            );
            let is_fixing = check.fix.is_some() && self.fixing == check.fix;
            let fix_w = if is_fixing { 112.0 } else { 96.0 };
            let fix_reserve = if check.fix.is_some() { fix_w + 28.0 } else { 20.0 };
            let max_detail_w = (card_w - 52.0 - fix_reserve).max(120.0);
            let detail = ellipsize_text(&check.detail, 12.0, 420, max_detail_w);
            scene.text(
                x + 48.0,
                text_vcenter(ry + row_h * 0.34, 13.5),
                check.title,
                13.5,
                620,
                with_alpha(ctx.ink, er),
                FontFamily::Sans,
            );
            scene.text(
                x + 48.0,
                text_vcenter(ry + row_h * 0.70, 12.0),
                &detail,
                12.0,
                420,
                with_alpha(ctx.dim, er),
                FontFamily::Sans,
            );
            if let Some(fix) = check.fix {
                let hit = OnboardingHit::HealthFix(fix);
                let hov = self.hover_t(&hit);
                let prs = self.press_t(&hit);
                let bh = (row_h - 14.0).clamp(26.0, 30.0) - prs * 2.0;
                let bw = fix_w + hov * 4.0 - prs * 4.0;
                let btn = Rect::new(
                    x + card_w - fix_w - 16.0 + (fix_w - bw) * 0.5,
                    ry + (row_h - bh) * 0.5,
                    bw,
                    bh,
                );
                let bg_c = if is_fixing {
                    ctx.surface_chip
                } else {
                    ctx.primary_c
                };
                scene.round_rect(btn.x, btn.y, btn.w, btn.h, bh * 0.5, with_alpha(bg_c, er));
                if !is_fixing && hov > 0.01 {
                    scene.round_rect(btn.x, btn.y, btn.w, btn.h, bh * 0.5, with_alpha(ctx.on_primary_c, 0.09 * hov));
                }
                self.paint_widget_ripple(scene, btn, bh * 0.5, &hit, ctx.on_primary_c);
                if is_fixing {
                    let spin_sz = 14.0;
                    scene.ring_arc(
                        btn.x + 12.0,
                        btn.cy() - spin_sz * 0.5,
                        spin_sz,
                        spin_sz,
                        2.0,
                        ctx.t * 5.2,
                        4.2,
                        with_alpha(ctx.primary, er),
                    );
                    scene.text(
                        btn.x + 33.0,
                        text_vcenter(btn.cy(), 12.0),
                        "Fixing…",
                        12.0,
                        620,
                        with_alpha(ctx.ink, er),
                        FontFamily::Sans,
                    );
                } else {
                    scene.text_anchored(
                        btn.cx(),
                        text_vcenter(btn.cy(), 12.5),
                        "Fix",
                        12.5,
                        650,
                        with_alpha(ctx.on_primary_c, er),
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                    self.regions.push((btn, hit));
                }
            }
        }
    }

    fn paint_wallpapers(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 2 OF 6",
            "Pick a wallpaper",
            "",
            e0,
        );

        // Polarity segmented pills
        let modes = [("dark", "Dark"), ("light", "Light"), ("auto", "Auto")];
        let mw = 92.0;
        let mx0 = cx - (modes.len() as f32 * mw + 16.0) * 0.5;
        for (i, (val, label)) in modes.into_iter().enumerate() {
            let hit = OnboardingHit::ColorMode(val);
            let hov = self.hover_t(&hit);
            let prs = self.press_t(&hit);
            let r = Rect::new(mx0 + i as f32 * (mw + 8.0), 140.0 + prs * 1.0, mw, 36.0 - prs * 2.0);
            let active = self.draft.color_mode == val;
            let rad = if active { r.h * 0.5 } else { 18.0 - prs * 4.0 };
            scene.outlined_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                1.0,
                if active { ctx.primary } else { ctx.surface_chip },
                if active { [0.0; 4] } else { ctx.border_subtle },
            );
            if hov > 0.01 {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    with_alpha(if active { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
                );
            }
            self.paint_widget_ripple(scene, r, rad, &hit, if active { ctx.on_primary } else { ctx.primary });
            scene.text_anchored(
                r.cx(),
                text_vcenter(r.cy(), 13.0),
                label,
                13.0,
                if active { 650 } else { 520 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((r, hit));
        }

        // Opaque 3D perspective carousel (no see-through overlap on distant cards)
        let carousel_top = 192.0;
        let bottom_chrome = 104.0;
        let avail_h = (footer_top - bottom_chrome - carousel_top).max(160.0);
        let max_card_h = (ctx.w * 0.34).clamp(260.0, 440.0) * (9.0 / 16.0);
        let card_h = (avail_h * 0.90).min(max_card_h).max(152.0);
        let card_w = card_h * (16.0 / 9.0);
        let center_y = carousel_top + avail_h * 0.5;
        let pos = self.carousel_pos.value;
        let count = self.wallpapers.len();
        let mut draw_order: Vec<usize> = (0..count)
            .filter(|&i| (i as f32 - pos).abs() < 3.4)
            .collect();
        draw_order.sort_by(|&a, &b| {
            (b as f32 - pos)
                .abs()
                .partial_cmp(&(a as f32 - pos).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        for i in draw_order {
            let d = i as f32 - pos;
            let abs_d = d.abs();
            let offset_x = d * (card_w * 0.72);
            let z = abs_d * 145.0;
            let rot_y = (-d * 0.36).clamp(-0.85, 0.85);
            // Keep cards fully opaque so stacked cards read like solid prints instead
            // of ghostly see-through panes; fade only beyond the far edge.
            let edge_fade = if abs_d > 2.35 {
                (1.0 - (abs_d - 2.35) / 1.05).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let alpha = edge_fade * e0;
            let blur = (abs_d * 3.0).min(7.5);
            let card_cx = cx + offset_x;
            let item = &self.wallpapers[i];
            if let Some(asset) = item.asset.clone() {
                scene.card3d(Card3dItem {
                    center: [card_cx, center_y, z],
                    size: [card_w, card_h],
                    camera: [cx, center_y],
                    focal: 1120.0,
                    rot_x: 0.0,
                    rot_y,
                    radius: 22.0,
                    asset,
                    crop: None,
                    alpha,
                    blur,
                    dim_near: 0.0,
                    dim_far: (abs_d * 0.28).clamp(0.0, 0.68),
                    grad_dir: if d < -0.1 { -1.0 } else if d > 0.1 { 1.0 } else { 0.0 },
                    desat: (abs_d * 0.22).clamp(0.0, 0.55),
                    sheen: (1.0 - abs_d * 0.32).max(0.0) * 0.35,
                    shadow_alpha: 0.42 * alpha,
                    shadow_blur: 30.0,
                    shadow_offset_y: 18.0,
                    border_width: if i == self.wallpaper_idx { 2.5 } else { 1.0 },
                    border_color: if i == self.wallpaper_idx {
                        ctx.primary
                    } else {
                        with_alpha(ctx.ink, 0.16)
                    },
                    rim_color: [ctx.primary[0], ctx.primary[1], ctx.primary[2]],
                    overlay: [0.0; 4],
                    clip: None,
                });
            } else {
                let sw = card_w * (1.0 - abs_d * 0.12);
                let sh = card_h * (1.0 - abs_d * 0.12);
                scene.round_rect(
                    card_cx - sw * 0.5,
                    center_y - sh * 0.5,
                    sw,
                    sh,
                    22.0,
                    with_alpha(ctx.surface_card, alpha),
                );
            }
            let hit_w = (card_w * 0.68).max(80.0);
            let hit_h = (card_h * (1.0 - abs_d * 0.16).max(0.5)).min(avail_h);
            let rect = Rect::new(card_cx - hit_w * 0.5, center_y - hit_h * 0.5, hit_w, hit_h);
            if rect.right() > 0.0 && rect.x < ctx.w {
                let clipped = Rect::new(
                    rect.x.max(12.0),
                    rect.y,
                    (rect.right().min(ctx.w - 12.0) - rect.x.max(12.0)).max(0.0),
                    rect.h,
                );
                if clipped.w > 12.0 {
                    self.regions.push((clipped, OnboardingHit::SelectWallpaper(i)));
                }
            }
        }

        // Active wallpaper title + live extracted palette dots
        let info_y = center_y + card_h * 0.5 + 22.0;
        if let Some(current) = self.wallpapers.get(self.wallpaper_idx) {
            scene.text_anchored(
                cx,
                text_vcenter(info_y, 15.5),
                &current.label,
                15.5,
                640,
                ctx.ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        let dots = [ctx.primary, ctx.secondary, ctx.tertiary, ctx.primary_c];
        let dot_sz = 12.0;
        let dot_gap = 6.0;
        let dots_w = dots.len() as f32 * dot_sz + (dots.len() - 1) as f32 * dot_gap;
        let dots_x = cx - dots_w * 0.5;
        let dots_y = info_y + 16.0;
        for (idx, c) in dots.iter().enumerate() {
            scene.round_rect(
                dots_x + idx as f32 * (dot_sz + dot_gap),
                dots_y,
                dot_sz,
                dot_sz,
                dot_sz * 0.5,
                *c,
            );
        }
        if self.matugen_generating {
            scene.ring_arc(
                dots_x + dots_w + 10.0,
                dots_y - 1.0,
                14.0,
                14.0,
                2.0,
                ctx.t * 5.0,
                4.0,
                ctx.primary,
            );
        }

        let folder_hit = OnboardingHit::ChooseWallpaperFolder;
        let f_hov = self.hover_t(&folder_hit);
        let f_prs = self.press_t(&folder_hit);
        let folder_label = "Choose wallpaper folder";
        let folder_w = (text_width(folder_label, 12.5, 560) + 42.0).max(204.0) - f_prs * 6.0;
        let folder_h = 36.0 - f_prs * 2.0;
        let folder_btn = Rect::new(cx - folder_w * 0.5, dots_y + 24.0 + f_prs * 1.0, folder_w, folder_h);
        scene.outlined_round_rect(
            folder_btn.x,
            folder_btn.y,
            folder_btn.w,
            folder_btn.h,
            folder_h * 0.5,
            1.0,
            ctx.surface_chip,
            ctx.border_subtle,
        );
        if f_hov > 0.01 {
            scene.round_rect(
                folder_btn.x,
                folder_btn.y,
                folder_btn.w,
                folder_btn.h,
                folder_h * 0.5,
                with_alpha(ctx.ink, 0.08 * f_hov),
            );
        }
        self.paint_widget_ripple(scene, folder_btn, folder_h * 0.5, &folder_hit, ctx.primary);
        scene.text_anchored(
            folder_btn.cx(),
            text_vcenter(folder_btn.cy(), 12.5),
            folder_label,
            12.5,
            560,
            ctx.ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        self.regions.push((folder_btn, folder_hit));
    }

    fn paint_matugen(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(560.0, 840.0);
        let x = cx - card_w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 3 OF 6",
            "Colors",
            "",
            e0,
        );

        // 1. Live labeled palette hero strip
        let hero_y = 140.0;
        let hero_h = 84.0;
        self.paint_card(scene, ctx, Rect::new(x, hero_y, card_w, hero_h), 22.0, e0);
        let swatches = [
            ("Primary", ctx.primary, ctx.on_primary),
            ("Secondary", ctx.secondary, ctx.on_primary),
            ("Tertiary", ctx.tertiary, ctx.on_primary),
            ("Container", ctx.primary_c, ctx.on_primary_c),
            ("Surface", ctx.surface_chip, ctx.ink),
        ];
        let sw_gap = 10.0;
        let sw_w = ((card_w - 32.0) - sw_gap * (swatches.len() as f32 - 1.0)) / swatches.len() as f32;
        for (i, (label, bg, fg)) in swatches.into_iter().enumerate() {
            let sx = x + 16.0 + i as f32 * (sw_w + sw_gap);
            scene.round_rect(sx, hero_y + 16.0, sw_w, 52.0, 14.0, bg);
            scene.text_anchored(
                sx + sw_w * 0.5,
                text_vcenter(hero_y + 42.0, 12.0),
                label,
                12.0,
                620,
                fg,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        // 2. Colour scheme 3x3 card
        let scheme_y = hero_y + hero_h + 14.0;
        let scheme_h = 176.0;
        self.paint_card(scene, ctx, Rect::new(x, scheme_y, card_w, scheme_h), 22.0, e0);
        scene.text(
            x + 22.0,
            scheme_y + 18.0,
            "Colour scheme",
            14.0,
            650,
            ctx.ink,
            FontFamily::Sans,
        );
        let cols = 3;
        let cg = 10.0;
        let cw = ((card_w - 44.0) - cg * (cols as f32 - 1.0)) / cols as f32;
        let chip_h = 34.0;
        for (i, &(val, label)) in MATUGEN_SCHEMES.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let hit = OnboardingHit::MatugenScheme(val);
            let hov = self.hover_t(&hit);
            let prs = self.press_t(&hit);
            let r = Rect::new(
                x + 22.0 + col as f32 * (cw + cg) + prs * 1.5,
                scheme_y + 48.0 + row as f32 * 40.0 + prs * 1.0,
                cw - prs * 3.0,
                chip_h - prs * 2.0,
            );
            let active = self.draft.matugen_scheme == val;
            let rad = if active { r.h * 0.5 } else { 12.0 + hov * 3.0 };
            scene.round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                if active { ctx.primary } else { ctx.surface_chip },
            );
            if hov > 0.01 {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    with_alpha(if active { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
                );
            }
            self.paint_widget_ripple(scene, r, rad, &hit, if active { ctx.on_primary } else { ctx.primary });
            scene.text_anchored(
                r.cx(),
                text_vcenter(r.cy(), 13.0),
                label,
                13.0,
                if active { 650 } else { 520 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((r, hit));
        }

        // 3. Contrast & Glass intensity sliders card (matches Settings)
        let tune_y = scheme_y + scheme_h + 14.0;
        let tune_h = (footer_top - tune_y - 56.0).clamp(112.0, 148.0);
        self.paint_card(scene, ctx, Rect::new(x, tune_y, card_w, tune_h), 22.0, e0);
        let row_pitch = tune_h * 0.5;
        let con_t = self.draft.matugen_contrast.clamp(0.0, 1.0) as f32;
        let con_label = format!("{:.2}", self.draft.matugen_contrast);
        self.paint_slider_row(
            scene,
            ctx,
            x + 22.0,
            tune_y + row_pitch * 0.5 - 16.0,
            card_w - 44.0,
            "Contrast",
            &con_label,
            con_t,
            SliderId::MatugenContrast,
        );
        let glass_t = ((self.draft.glass_amount - 0.15) / 0.75).clamp(0.0, 1.0) as f32;
        let glass_label = format!("{}%", (self.draft.glass_amount * 100.0).round() as i32);
        self.paint_slider_row(
            scene,
            ctx,
            x + 22.0,
            tune_y + row_pitch * 1.5 - 16.0,
            card_w - 44.0,
            "Glass intensity",
            &glass_label,
            glass_t,
            SliderId::GlassIntensity,
        );

        let tpl_busy = self.fixing == Some(HealthFix::InstallMatugenTemplates);
        let tpl_label = if tpl_busy {
            "Installing templates…"
        } else if self.matugen_ready {
            "Matugen templates installed"
        } else {
            "Install Bwliss & KitWM templates"
        };
        let tpl_hit = OnboardingHit::InstallMatugenTemplates;
        let tpl_hov = self.hover_t(&tpl_hit);
        let tpl_prs = self.press_t(&tpl_hit);
        let tpl_w = (text_width(tpl_label, 13.0, 620) + 56.0).max(264.0) - tpl_prs * 6.0;
        let tpl_h = 38.0 - tpl_prs * 2.0;
        let tpl_y = (tune_y + tune_h + 12.0).min(footer_top - 48.0) + tpl_prs * 1.0;
        let tpl_btn = Rect::new(cx - tpl_w * 0.5, tpl_y, tpl_w, tpl_h);
        scene.outlined_round_rect(
            tpl_btn.x,
            tpl_btn.y,
            tpl_btn.w,
            tpl_btn.h,
            tpl_h * 0.5,
            1.0,
            if self.matugen_ready || tpl_busy {
                ctx.surface_chip
            } else {
                ctx.primary
            },
            if self.matugen_ready || tpl_busy {
                ctx.border_subtle
            } else {
                [0.0; 4]
            },
        );
        if !tpl_busy && tpl_hov > 0.01 {
            scene.round_rect(
                tpl_btn.x,
                tpl_btn.y,
                tpl_btn.w,
                tpl_btn.h,
                tpl_h * 0.5,
                with_alpha(if self.matugen_ready { ctx.ink } else { ctx.on_primary }, 0.08 * tpl_hov),
            );
        }
        if !tpl_busy {
            self.paint_widget_ripple(
                scene,
                tpl_btn,
                tpl_h * 0.5,
                &tpl_hit,
                if self.matugen_ready { ctx.primary } else { ctx.on_primary },
            );
        }
        if tpl_busy {
            scene.ring_arc(tpl_btn.x + 16.0, tpl_btn.cy() - 7.0, 14.0, 14.0, 2.0, ctx.t * 5.2, 4.0, ctx.primary);
        }
        scene.text_anchored(
            tpl_btn.cx() + if tpl_busy { 8.0 } else { 0.0 },
            text_vcenter(tpl_btn.cy(), 13.0),
            tpl_label,
            13.0,
            620,
            if self.matugen_ready || tpl_busy {
                ctx.ink
            } else {
                ctx.on_primary
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
        if !tpl_busy {
            self.regions.push((tpl_btn, OnboardingHit::InstallMatugenTemplates));
        }
    }

    fn paint_desktop_preview(
        &self,
        mid_scene: &mut Scene,
        preview_blurs: &mut Vec<Scene>,
        preview_fg_layers: &mut Vec<Scene>,
        scene: &mut Scene,
        ctx: &PaintCtx,
        rect: Rect,
    ) {
        let s_prog = self.step_anim.value;
        let slide_x = (1.0 - s_prog) * 86.0 * self.step_dir;
        let slide_y = (1.0 - s_prog) * 16.0;
        let rect = Rect::new(rect.x + slide_x, rect.y + slide_y, rect.w, rect.h);
        // Outer bezel + soft accent shadow (drawn below the wallpaper mid-layer?
        // Actually the bezel border sits on fg_scene around the mid_scene screen.)
        let pad = 4.0;
        let sx = rect.x + pad;
        let sy = rect.y + pad;
        let sw = rect.w - pad * 2.0;
        let sh = rect.h - pad * 2.0;
        let sr = 16.0;

        // Real selected wallpaper image rendered into `mid_scene` (sharp layer
        // strictly BELOW `fg_scene`) so miniature windows, bar, dock, and OSD
        // always render crisp and cleanly on top of the wallpaper.
        mid_scene.soft_shadow_round_rect(
            rect.x,
            rect.y + 8.0,
            rect.w,
            rect.h,
            20.0,
            28.0,
            with_alpha(ctx.primary, 0.12),
        );
        mid_scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            20.0,
            1.5,
            ctx.surface_card,
            ctx.border_subtle,
        );
        if let Some(asset) = self
            .wallpapers
            .get(self.wallpaper_idx)
            .and_then(|w| w.asset.clone())
        {
            mid_scene.image_rounded(sx, sy, sw, sh, sr, asset, 1.0);
            mid_scene.cover_crop_last_image();
        } else {
            mid_scene.round_rect(sx, sy, sw, sh, sr, ctx.primary_c);
        }
        // Subtle bezel frame outline on fg_scene around the screen edge (unshifted
        // by outer `fg.append_scaled_transformed` since `rect` already includes slide).
        let mut bezel = Scene::new([0.0; 4]);
        bezel.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            20.0,
            1.5,
            [0.0; 4],
            ctx.border_subtle,
        );
        let _ = scene;

        let bar_h = 18.0;
        let dock_h = 22.0;
        let bar_bottom = self.draft.bar_position == "bottom";
        let dock_bottom = self.draft.dock_position == "bottom";
        let same_edge = bar_bottom == dock_bottom;
        let bar_y = match (bar_bottom, self.draft.bar_style.as_str()) {
            (false, "full" | "notch") => sy,
            (false, _) => sy + 5.0,
            (true, "full" | "notch") => sy + sh - bar_h,
            (true, _) => sy + sh - bar_h - 5.0,
        };
        let glass_a = (1.0 - (self.draft.glass_amount as f32) * 0.65).clamp(0.26, 0.92);
        let glass_bg = with_alpha(ctx.surface_card, glass_a);
        let glass_hi = with_alpha(ctx.surface_chip, (glass_a + 0.14).min(0.96));

        // Miniature desktop windows matching layout, gaps, and corner rounding
        let win_gap = ((self.draft.window_gaps_in as f32) * 0.28).clamp(2.0, 11.0);
        let win_r = ((self.draft.window_rounding as f32) * 0.42).clamp(0.0, 13.0);
        let top_safe = match (bar_bottom, dock_bottom) {
            (false, false) => bar_y + bar_h + dock_h + 10.0,
            (false, true) => bar_y + bar_h + 7.0,
            (true, false) => sy + dock_h + 10.0,
            (true, true) => sy + 10.0,
        };
        let bot_safe = match (bar_bottom, dock_bottom) {
            (true, true) => bar_y - dock_h - 10.0,
            (true, false) => bar_y - 7.0,
            (false, true) => sy + sh - dock_h - 10.0,
            (false, false) => sy + sh - 10.0,
        };
        let wa = Rect::new(sx + 10.0, top_safe, sw - 20.0, (bot_safe - top_safe).max(40.0));
        let wins: Vec<Rect> = match self.draft.window_layout.as_str() {
            "master" => {
                let lw = (wa.w - win_gap) * 0.56;
                let rw = wa.w - lw - win_gap;
                let rh = (wa.h - win_gap) * 0.5;
                vec![
                    Rect::new(wa.x, wa.y, lw, wa.h),
                    Rect::new(wa.x + lw + win_gap, wa.y, rw, rh),
                    Rect::new(wa.x + lw + win_gap, wa.y + rh + win_gap, rw, wa.h - rh - win_gap),
                ]
            }
            "dwindle" => {
                let lw = (wa.w - win_gap) * 0.52;
                let rw = wa.w - lw - win_gap;
                let rh = (wa.h - win_gap) * 0.54;
                vec![
                    Rect::new(wa.x, wa.y, lw, wa.h),
                    Rect::new(wa.x + lw + win_gap, wa.y, rw, rh),
                    Rect::new(wa.x + lw + win_gap, wa.y + rh + win_gap, rw, wa.h - rh - win_gap),
                ]
            }
            "scroller" => {
                let ww = (wa.w - win_gap) * 0.58;
                vec![
                    Rect::new(wa.x, wa.y, ww, wa.h),
                    Rect::new(wa.x + ww + win_gap, wa.y, wa.w - ww - win_gap, wa.h),
                ]
            }
            "floating" => vec![
                Rect::new(wa.x + 12.0, wa.y + 8.0, wa.w * 0.56, wa.h * 0.72),
                Rect::new(wa.x + wa.w * 0.36, wa.y + wa.h * 0.22, wa.w * 0.54, wa.h * 0.68),
            ],
            _ => {
                let hw = (wa.w - win_gap) * 0.5;
                let hh = (wa.h - win_gap) * 0.5;
                vec![
                    Rect::new(wa.x, wa.y, hw, wa.h),
                    Rect::new(wa.x + hw + win_gap, wa.y, hw, hh),
                    Rect::new(wa.x + hw + win_gap, wa.y + hh + win_gap, hw, hh),
                ]
            }
        };
        // Live frosted blur behind miniature windows, bar, dock, and OSD:
        // blur the preview wallpaper once and append clipped slices onto `mid_scene`
        // directly behind every translucent desktop surface.
        let (bar_x, bar_w, bar_radii) = match self.draft.bar_style.as_str() {
            "full" => (
                sx,
                sw,
                if bar_bottom { [0.0, 0.0, sr, sr] } else { [sr, sr, 0.0, 0.0] },
            ),
            "notch" => {
                let nw = sw * 0.64;
                (
                    sx + (sw - nw) * 0.5,
                    nw,
                    if bar_bottom { [9.0, 9.0, 0.0, 0.0] } else { [0.0, 0.0, 9.0, 9.0] },
                )
            }
            _ => (sx + 8.0, sw - 16.0, [bar_h * 0.5; 4]),
        };
        let dock_y = match (dock_bottom, same_edge, self.draft.dock_style.as_str()) {
            (true, true, _) => bar_y - dock_h - 4.0,
            (true, false, "notch") => sy + sh - dock_h,
            (true, false, _) => sy + sh - dock_h - 5.0,
            (false, true, _) => bar_y + bar_h + 4.0,
            (false, false, "notch") => sy,
            (false, false, _) => sy + 5.0,
        };
        let osd_w = 72.0;
        let osd_h = 18.0;
        let osd_notch = self.draft.osd_style == "notch";
        let (ox, oy, osd_radii) = if osd_notch {
            let r = 9.0;
            match self.draft.osd_position.as_str() {
                "top_right" => (sx + sw - osd_w, sy, [0.0, 0.0, 0.0, r]),
                "top_center" => (sx + (sw - osd_w) * 0.5, sy, [0.0, 0.0, r, r]),
                "bottom_left" => (sx, sy + sh - osd_h, [0.0, r, 0.0, 0.0]),
                "bottom_right" => (sx + sw - osd_w, sy + sh - osd_h, [r, 0.0, 0.0, 0.0]),
                "bottom_center" => (sx + (sw - osd_w) * 0.5, sy + sh - osd_h, [r, r, 0.0, 0.0]),
                _ => (sx, sy, [0.0, 0.0, r, 0.0]),
            }
        } else {
            let (px, py) = match self.draft.osd_position.as_str() {
                "top_left" => (sx + 8.0, if bar_bottom { sy + 8.0 } else { bar_y }),
                "top_center" => (sx + (sw - osd_w) * 0.5, sy + if bar_bottom { 10.0 } else { bar_h + 10.0 }),
                "top_right" => (sx + sw - osd_w - 8.0, if bar_bottom { sy + 8.0 } else { bar_y }),
                "bottom_left" => (sx + 10.0, sy + sh - osd_h - if bar_bottom { bar_h + 10.0 } else { 32.0 }),
                "bottom_right" => (sx + sw - osd_w - 10.0, sy + sh - osd_h - if bar_bottom { bar_h + 10.0 } else { 32.0 }),
                _ => (sx + (sw - osd_w) * 0.5, sy + sh - osd_h - if bar_bottom { bar_h + 10.0 } else { 32.0 }),
            };
            (px, py, [9.0; 4])
        };

        if let Some(wp_asset) = self
            .wallpapers
            .get(self.wallpaper_idx)
            .and_then(|w| w.asset.clone())
        {
            let mut blur_rects: Vec<(Rect, f32)> = wins.iter().map(|wr| (*wr, win_r)).collect();
            blur_rects.push((
                Rect::new(bar_x, bar_y, bar_w, bar_h),
                bar_radii.iter().copied().fold(0.0f32, f32::max),
            ));
            if self.draft.dock_style == "split" {
                let lw = 72.0;
                let rw = 36.0;
                let total = lw + 8.0 + rw;
                let dx = sx + (sw - total) * 0.5;
                blur_rects.push((Rect::new(dx, dock_y, lw, dock_h), 11.0));
                blur_rects.push((Rect::new(dx + lw + 8.0, dock_y, rw, dock_h), 11.0));
            } else {
                let dock_w = 112.0;
                let dx = sx + (sw - dock_w) * 0.5;
                blur_rects.push((Rect::new(dx, dock_y, dock_w, dock_h), 10.0));
            }
            blur_rects.push((
                Rect::new(ox, oy, osd_w, osd_h),
                osd_radii.iter().copied().fold(0.0f32, f32::max),
            ));
            for (br, rad) in blur_rects {
                let mut blur_src = Scene::new([0.0; 4]);
                blur_src.image_rounded(sx, sy, sw, sh, sr, wp_asset.clone(), 1.0);
                blur_src.cover_crop_last_image();
                preview_blurs.push(blur_src.blurred_clipped(
                    16.0,
                    BlurClip {
                        rect: [br.x, br.y, br.w, br.h],
                        radius: rad,
                        feather: 0.0,
                    },
                ));
            }
        }
        // Clip all preview foreground elements (windows, bar, dock, OSD) inside
        // the rounded monitor screen bounds so notch OSD never bleeds outside.
        let mut screen_fg = Scene::new([0.0; 4]);
        let scene_ref = &mut screen_fg;
        for (idx, wr) in wins.into_iter().enumerate() {
            scene_ref.outlined_round_rect(
                wr.x,
                wr.y,
                wr.w,
                wr.h,
                win_r,
                1.0,
                if idx == 0 { glass_hi } else { glass_bg },
                with_alpha(if idx == 0 { ctx.primary } else { ctx.ink }, if idx == 0 { 0.45 } else { 0.12 }),
            );
            // Tiny titlebar dots
            if wr.h > 26.0 && wr.w > 48.0 {
                for (di, c) in [ctx.error, ctx.tertiary, ctx.secondary].into_iter().enumerate() {
                    scene_ref.round_rect(wr.x + 8.0 + di as f32 * 8.0, wr.y + 6.5, 4.5, 4.5, 2.25, with_alpha(c, 0.85));
                }
            }
        }

        // Real miniature Bar
        scene_ref.round_rect_radii(bar_x, bar_y, bar_w, bar_h, bar_radii, glass_hi);
        // Workspace dots on bar left
        for d in 0..4 {
            let dw = if d == 0 { 10.0 } else { 4.0 };
            scene_ref.round_rect(
                bar_x + 10.0 + d as f32 * 7.0 + if d > 0 { 6.0 } else { 0.0 },
                bar_y + 7.0,
                dw,
                4.0,
                2.0,
                if d == 0 { ctx.primary } else { with_alpha(ctx.ink, 0.35) },
            );
        }
        // Live mini clock honoring clock_24h
        let sample_time = if self.draft.clock_24h { "14:30" } else { "2:30" };
        scene_ref.text_anchored(
            bar_x + bar_w * 0.5,
            text_vcenter(bar_y + bar_h * 0.5, 8.5),
            sample_time,
            8.5,
            650,
            ctx.ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        // Status dots on bar right
        for d in 0..3 {
            scene_ref.round_rect(bar_x + bar_w - 26.0 + d as f32 * 7.0, bar_y + 7.0, 4.0, 4.0, 2.0, with_alpha(ctx.ink, 0.55));
        }

        // Real miniature Dock (follows dock_position; stacks with bar when on same edge)
        let app_cols = [ctx.primary, ctx.tertiary, ctx.secondary, ctx.primary_c, ctx.ink];
        if self.draft.dock_style == "split" {
            let lw = 72.0;
            let rw = 36.0;
            let total = lw + 8.0 + rw;
            let dx = sx + (sw - total) * 0.5;
            scene_ref.round_rect(dx, dock_y, lw, dock_h, 11.0, glass_hi);
            scene_ref.round_rect(dx + lw + 8.0, dock_y, rw, dock_h, 11.0, glass_hi);
            for (i, c) in app_cols[..4].iter().enumerate() {
                scene_ref.round_rect(dx + 8.0 + i as f32 * 14.5, dock_y + 5.0, 11.0, 11.0, 3.5, with_alpha(*c, 0.90));
            }
            scene_ref.round_rect(dx + lw + 16.0, dock_y + 5.0, 11.0, 11.0, 3.5, with_alpha(ctx.primary, 0.92));
            scene_ref.round_rect(dx + lw + 30.0, dock_y + 5.0, 8.0, 11.0, 3.0, with_alpha(ctx.ink, 0.40));
        } else {
            let dock_w = 112.0;
            let dx = sx + (sw - dock_w) * 0.5;
            let dr = if self.draft.dock_style == "notch" {
                if dock_bottom { [10.0, 10.0, 0.0, 0.0] } else { [0.0, 0.0, 10.0, 10.0] }
            } else {
                [11.0; 4]
            };
            let dy = dock_y;
            scene_ref.round_rect_radii(dx, dy, dock_w, dock_h, dr, glass_hi);
            for (i, c) in app_cols.iter().enumerate() {
                let ix = dx + 13.0 + i as f32 * 18.0;
                scene_ref.round_rect(ix, dy + 4.5, 12.0, 12.0, 4.0, with_alpha(*c, 0.90));
                if i < 2 {
                    scene_ref.round_rect(ix + 4.0, dy + 18.0, 4.0, 2.0, 1.0, ctx.primary);
                }
            }
        }

        // Draw OSD on its own layer directly above `screen_fg` so its frosted
        // blur slice cleanly covers any underlying wallpaper, window, or bar.
        let osd_fill = with_alpha(ctx.surface_chip, (glass_a * 0.72).clamp(0.18, 0.62));
        let mut osd_scene = Scene::new([0.0; 4]);
        if osd_notch {
            osd_scene.round_rect_radii(ox, oy, osd_w, osd_h, osd_radii, osd_fill);
        } else {
            osd_scene.outlined_round_rect_radii(ox, oy, osd_w, osd_h, osd_radii, 1.0, osd_fill, with_alpha(ctx.primary, 0.4));
        }
        osd_scene.round_rect(ox + 7.0, oy + 6.0, 6.0, 6.0, 3.0, ctx.primary);
        osd_scene.round_rect(ox + 17.0, oy + 7.0, osd_w - 25.0, 4.0, 2.0, with_alpha(ctx.ink, 0.22));
        osd_scene.round_rect(ox + 17.0, oy + 7.0, (osd_w - 25.0) * 0.65, 4.0, 2.0, ctx.primary);

        preview_fg_layers.push(screen_fg.clipped_rounded(
            0.0,
            BlurClip {
                rect: [sx, sy, sw, sh],
                radius: sr,
                feather: 0.0,
            },
        ));
        if let Some(wp_asset) = self
            .wallpapers
            .get(self.wallpaper_idx)
            .and_then(|w| w.asset.clone())
        {
            let mut osd_blur = Scene::new([0.0; 4]);
            osd_blur.image_rounded(sx, sy, sw, sh, sr, wp_asset, 1.0);
            osd_blur.cover_crop_last_image();
            preview_fg_layers.push(osd_blur.blurred_clipped(
                16.0,
                BlurClip {
                    rect: [ox, oy, osd_w, osd_h],
                    radius: osd_radii.iter().copied().fold(0.0f32, f32::max),
                    feather: 0.0,
                },
            ));
        }
        preview_fg_layers.push(osd_scene.clipped_rounded(
            0.0,
            BlurClip {
                rect: [sx, sy, sw, sh],
                radius: sr,
                feather: 0.0,
            },
        ));
        preview_fg_layers.push(bezel);
    }

    fn paint_shell_layout(
        &mut self,
        mid_scene: &mut Scene,
        preview_blurs: &mut Vec<Scene>,
        preview_fg_layers: &mut Vec<Scene>,
        scene: &mut Scene,
        ctx: &PaintCtx,
        rv: impl Fn(f32) -> f32,
    ) {
        let cx = ctx.w * 0.5;
        let total_w = (ctx.w - 120.0).clamp(640.0, 960.0);
        let x = cx - total_w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 4 OF 6",
            "Shell layout",
            "",
            e0,
        );

        let cards_h = 204.0;
        let preview_y = 132.0;
        let preview_h = (footer_top - preview_y - cards_h - 24.0).clamp(180.0, 276.0);
        let preview_w = (preview_h * (16.0 / 9.0)).min(total_w * 0.74);
        let preview_rect = Rect::new(cx - preview_w * 0.5, preview_y, preview_w, preview_h);
        self.paint_desktop_preview(mid_scene, preview_blurs, preview_fg_layers, scene, ctx, preview_rect);

        // Two-column frosted control cards below
        let cy = preview_y + preview_h + 18.0;
        let col_gap = 14.0;
        let lw = (total_w - col_gap) * 0.52;
        let rw = total_w - lw - col_gap;
        let left_card = Rect::new(x, cy, lw, cards_h);
        let right_card = Rect::new(x + lw + col_gap, cy, rw, cards_h);
        self.paint_card(scene, ctx, left_card, 22.0, e0);
        self.paint_card(scene, ctx, right_card, 22.0, e0);

        self.paint_choice_row(scene, ctx, left_card.x + 20.0, left_card.y + 18.0, left_card.w - 40.0, "Bar style", &[("island", "Island"), ("full", "Full"), ("notch", "Notch")], &self.draft.bar_style.clone(), OnboardingHit::BarStyle);
        // Compact side-by-side Bar position + Dock position row
        let half_pos = ((left_card.w - 40.0) - 14.0) * 0.5;
        self.paint_choice_row(scene, ctx, left_card.x + 20.0, left_card.y + 62.0, half_pos, "Bar", &[("top", "Top"), ("bottom", "Bottom")], &self.draft.bar_position.clone(), OnboardingHit::BarPosition);
        self.paint_choice_row(scene, ctx, left_card.x + 20.0 + half_pos + 14.0, left_card.y + 62.0, half_pos, "Dock", &[("top", "Top"), ("bottom", "Bottom")], &self.draft.dock_position.clone(), OnboardingHit::DockPosition);
        self.paint_choice_row(scene, ctx, left_card.x + 20.0, left_card.y + 106.0, left_card.w - 40.0, "Dock style", &[("island", "Island"), ("notch", "Notch"), ("split", "Split")], &self.draft.dock_style.clone(), OnboardingHit::DockStyle);
        self.paint_toggle_row(scene, ctx, left_card.x + 20.0, left_card.y + 150.0, left_card.w - 40.0, "Dock auto-hide", self.draft.dock_auto_hide, self.dock_hide_spring.value, OnboardingHit::DockAutoHide);

        self.paint_choice_row(scene, ctx, right_card.x + 20.0, right_card.y + 24.0, right_card.w - 40.0, "OSD style", &[("notch", "Notch"), ("island", "Island")], &self.draft.osd_style.clone(), OnboardingHit::OsdStyle);

        // OSD position 3x2 directional arrow grid using Material Symbols
        let pos_y = right_card.y + 82.0;
        scene.text(
            right_card.x + 20.0,
            pos_y,
            "OSD position",
            14.0,
            580,
            ctx.ink,
            FontFamily::Sans,
        );
        let arrows = [
            ("top_left", "north_west"),
            ("top_center", "north"),
            ("top_right", "north_east"),
            ("bottom_left", "south_west"),
            ("bottom_center", "south"),
            ("bottom_right", "south_east"),
        ];
        let cols = 3;
        let ag = 8.0;
        let aw = ((right_card.w - 40.0) - ag * (cols as f32 - 1.0)) / cols as f32;
        let ah = 36.0;
        for (idx, &(val, glyph)) in arrows.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let hit = OnboardingHit::OsdPosition(val);
            let hov = self.hover_t(&hit);
            let prs = self.press_t(&hit);
            let r = Rect::new(
                right_card.x + 20.0 + col as f32 * (aw + ag) + prs * 1.5,
                pos_y + 28.0 + row as f32 * (ah + 8.0) + prs * 1.0,
                aw - prs * 3.0,
                ah - prs * 2.0,
            );
            let active = self.draft.osd_position == val;
            let rad = if active { r.h * 0.5 } else { 12.0 + hov * 3.0 };
            scene.outlined_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                1.0,
                if active { ctx.primary } else { ctx.surface_chip },
                if active { [0.0; 4] } else { ctx.border_subtle },
            );
            if hov > 0.01 {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    with_alpha(if active { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
                );
            }
            self.paint_widget_ripple(scene, r, rad, &hit, if active { ctx.on_primary } else { ctx.primary });
            scene.text_anchored(
                r.cx(),
                icon_vcenter(r.cy(), 19.0),
                glyph,
                19.0,
                500,
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Icons,
                TextAnchor::Center,
            );
            self.regions.push((r, hit));
        }
    }

    fn paint_kitwm(
        &mut self,
        mid_scene: &mut Scene,
        preview_blurs: &mut Vec<Scene>,
        preview_fg_layers: &mut Vec<Scene>,
        scene: &mut Scene,
        ctx: &PaintCtx,
        rv: impl Fn(f32) -> f32,
    ) {
        let cx = ctx.w * 0.5;
        let total_w = (ctx.w - 120.0).clamp(640.0, 960.0);
        let x = cx - total_w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 5 OF 6",
            "KitWM & motion",
            "",
            e0,
        );

        let top_h = (footer_top - 132.0 - 252.0).clamp(150.0, 224.0);
        let preview_w = (top_h * (16.0 / 9.0)).min(total_w * 0.68);
        self.paint_desktop_preview(mid_scene, preview_blurs, preview_fg_layers, scene, ctx, Rect::new(cx - preview_w * 0.5, 132.0, preview_w, top_h));

        let cy = 132.0 + top_h + 18.0;
        let card_h = 228.0;
        let col_gap = 14.0;
        let half_w = (total_w - col_gap) * 0.5;
        let left_card = Rect::new(x, cy, half_w, card_h);
        let right_card = Rect::new(x + half_w + col_gap, cy, half_w, card_h);
        self.paint_card(scene, ctx, left_card, 22.0, e0);
        self.paint_card(scene, ctx, right_card, 22.0, e0);

        // Left card: layout & transition chips stacked neatly
        scene.text(left_card.x + 22.0, left_card.y + 20.0, "Window layout", 14.0, 620, ctx.ink, FontFamily::Sans);
        let layouts = [("grid", "Grid"), ("dwindle", "Dwindle"), ("master", "Master"), ("scroller", "Scroller"), ("floating", "Float")];
        self.paint_chip_wrap(scene, ctx, left_card.x + 22.0, left_card.y + 48.0, left_card.w - 44.0, &layouts, &self.draft.window_layout.clone(), OnboardingHit::WindowLayout);

        scene.text(left_card.x + 22.0, left_card.y + 128.0, "Workspace transition", 14.0, 620, ctx.ink, FontFamily::Sans);
        let transitions = [("slidefade", "Slide fade"), ("slide", "Slide"), ("fade", "Fade"), ("none", "None")];
        self.paint_chip_wrap(scene, ctx, left_card.x + 22.0, left_card.y + 156.0, left_card.w - 44.0, &transitions, &self.draft.workspace_transition.clone(), OnboardingHit::WorkspaceTransition);

        // Right card: 4 smooth sliders (no milliseconds on genie!)
        let sx = right_card.x + 22.0;
        let sw = right_card.w - 44.0;
        let gaps_t = (self.draft.window_gaps_in / 32.0).clamp(0.0, 1.0) as f32;
        self.paint_slider_row(scene, ctx, sx, right_card.y + 20.0, sw, "Window gaps", &format!("{} px", self.draft.window_gaps_in.round() as i32), gaps_t, SliderId::WindowGaps);

        let rad_t = (self.draft.window_rounding / 32.0).clamp(0.0, 1.0) as f32;
        self.paint_slider_row(scene, ctx, sx, right_card.y + 72.0, sw, "Corner radius", &format!("{} px", self.draft.window_rounding.round() as i32), rad_t, SliderId::CornerRadius);

        let pace_t = ((self.draft.motion_scale - 0.25) / 1.25).clamp(0.0, 1.0) as f32;
        let pace_label = if self.draft.motion_scale < 0.45 {
            "Snappy"
        } else if self.draft.motion_scale < 0.85 {
            "Balanced"
        } else if self.draft.motion_scale < 1.2 {
            "Calm"
        } else {
            "Lush"
        };
        self.paint_slider_row(scene, ctx, sx, right_card.y + 124.0, sw, "Motion pace", pace_label, pace_t, SliderId::MotionPace);

        let genie_t = self.draft.genie_strength.clamp(0.0, 1.0) as f32;
        let genie_label = if genie_t < 0.04 {
            "Off"
        } else if genie_t < 0.35 {
            "Swift"
        } else if genie_t < 0.65 {
            "Balanced"
        } else if genie_t < 0.85 {
            "Smooth"
        } else {
            "Dramatic"
        };
        self.paint_slider_row(scene, ctx, sx, right_card.y + 176.0, sw, "Genie minimize", genie_label, genie_t, SliderId::GenieStrength);
    }

    fn paint_typography(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(560.0, 820.0);
        let x = cx - card_w * 0.5;
        let e0 = rv(0.0);

        self.paint_step_header(
            scene,
            ctx,
            "STEP 6 OF 6",
            "Scale, icons & locale",
            "",
            e0,
        );

        // Live typography + sample clock card
        let hero_y = 132.0;
        let hero_h = 122.0;
        self.paint_card(scene, ctx, Rect::new(x, hero_y, card_w, hero_h), 22.0, e0);
        let scale_vis = (self.draft.ui_scale as f32).clamp(0.85, 1.25);
        scene.text(
            x + 26.0,
            hero_y + 18.0,
            "Typography preview",
            (25.0 * scale_vis).clamp(21.0, 31.0),
            700,
            ctx.ink,
            FontFamily::Display,
        );
        let time_line = if self.draft.clock_24h {
            "The time is 14:30"
        } else {
            "The time is 2:30 PM"
        };
        scene.text(
            x + 26.0,
            hero_y + 58.0,
            time_line,
            (16.0 * scale_vis).clamp(14.0, 19.0),
            620,
            ctx.primary,
            FontFamily::Sans,
        );
        let copy = ellipsize_text(
            "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore.",
            (13.0 * scale_vis).clamp(11.5, 15.0),
            420,
            card_w - 52.0,
        );
        scene.text(x + 26.0, hero_y + 88.0, &copy, 13.0, 420, ctx.dim, FontFamily::Sans);

        // Controls card
        let panel_y = hero_y + hero_h + 16.0;
        let panel_h = 266.0;
        self.paint_card(scene, ctx, Rect::new(x, panel_y, card_w, panel_h), 22.0, e0);
        let ix = x + 24.0;
        let iw = card_w - 48.0;

        let ui_t = ((self.draft.ui_scale - 0.75) / 0.75).clamp(0.0, 1.0) as f32;
        self.paint_slider_row(
            scene,
            ctx,
            ix,
            panel_y + 20.0,
            iw,
            "Interface scale",
            &format!("{:.2}x", self.draft.ui_scale),
            ui_t,
            SliderId::UiScale,
        );

        let icon_label = if self.draft.icon_theme.is_empty() {
            "System default".to_owned()
        } else {
            self.draft.icon_theme.clone()
        };
        self.paint_dropdown_row(
            scene,
            ctx,
            ix,
            panel_y + 76.0,
            iw,
            "Icon theme",
            &icon_label,
            DropdownId::IconTheme,
        );

        let cursor_label = if self.draft.cursor_theme.is_empty() {
            "aosp-cursors".to_owned()
        } else {
            self.draft.cursor_theme.clone()
        };
        self.paint_dropdown_row(
            scene,
            ctx,
            ix,
            panel_y + 128.0,
            iw,
            "Cursor theme",
            &cursor_label,
            DropdownId::CursorTheme,
        );

        self.paint_toggle_row(
            scene,
            ctx,
            ix,
            panel_y + 178.0,
            iw,
            "24-hour clock",
            self.draft.clock_24h,
            self.clock24_spring.value,
            OnboardingHit::Clock24h,
        );

        self.paint_choice_row(
            scene,
            ctx,
            ix,
            panel_y + 220.0,
            iw,
            "Units",
            &[("metric", "Metric"), ("imperial", "Imperial")],
            &self.draft.units.clone(),
            OnboardingHit::Units,
        );
    }

    fn paint_finale(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let footer_top = ctx.h - 86.0;
        let e0 = rv(0.0);

        let sz_base = 112.0;
        let headline_size = 48.0;
        let sub_size = 15.0;
        let cb_h = 36.0;
        let btn_h_base = 58.0;
        let stack_h = sz_base + 30.0 + headline_size + 14.0 + sub_size + 30.0 + cb_h + 26.0 + btn_h_base;
        let top_y = ((footer_top - stack_h) * 0.5).max(32.0);
        let crest_cy = top_y + sz_base * 0.5;
        let headline_y = top_y + sz_base + 30.0;
        let sub_y = headline_y + headline_size + 14.0;
        let cb_y = sub_y + sub_size + 30.0;
        let btn_cy = cb_y + cb_h + 26.0 + btn_h_base * 0.5;

        let sz = sz_base * (0.72 + 0.28 * e0);
        scene.soft_shadow_round_rect(
            cx - sz * 0.7,
            crest_cy - sz * 0.7,
            sz * 1.4,
            sz * 1.4,
            sz * 0.7,
            52.0,
            with_alpha(ctx.primary, 0.11 * e0),
        );
        // Slowly spinning cookie badge
        scene.shape_morph_rotated(
            cx - sz * 0.5,
            crest_cy - sz * 0.5,
            sz,
            sz,
            MaterialShape::Cookie9Sided,
            MaterialShape::Circle,
            0.22,
            ctx.t * 0.16,
            with_alpha(ctx.primary, e0),
        );
        scene.check_mark(cx - 22.0, crest_cy - 22.0, 44.0, 5.0, e0, ctx.on_primary);

        let e1 = rv(0.14);
        scene.text_anchored(
            cx,
            headline_y + (1.0 - e1) * 18.0,
            "You're all set up!",
            headline_size,
            720,
            with_alpha(ctx.ink, e1),
            FontFamily::Display,
            TextAnchor::Center,
        );
        scene.text_anchored(
            cx,
            sub_y,
            "More can be changed later in Configure System.",
            sub_size,
            450,
            with_alpha(ctx.dim, e1),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let cb_hit = OnboardingHit::ToggleDontShowAgain;
        let cb_hov = self.hover_t(&cb_hit);
        let cb_prs = self.press_t(&cb_hit);
        let cb_t = self.dont_show_spring.value;
        let cb_t_clamped = cb_t.clamp(0.0, 1.0);
        let cb_label = "Don't show this again";
        let cb_w = 22.0 + 12.0 + text_width(cb_label, 14.0, 520) + 28.0;
        let cb_rect = Rect::new(cx - cb_w * 0.5, cb_y, cb_w, cb_h);
        if cb_hov > 0.01 {
            scene.round_rect(
                cb_rect.x,
                cb_rect.y,
                cb_rect.w,
                cb_rect.h,
                cb_h * 0.5,
                with_alpha(ctx.ink, 0.07 * cb_hov),
            );
        }
        self.paint_widget_ripple(scene, cb_rect, cb_h * 0.5, &cb_hit, ctx.primary);

        let box_scale = 1.0 + (cb_t - cb_t_clamped) * 0.35 + cb_hov * 0.06 - cb_prs * 0.14;
        let box_sz = (20.0 * box_scale).clamp(16.0, 25.0);
        let box_cx = cb_rect.x + 22.0;
        let box_cy = cb_rect.cy();
        let box_rect = Rect::new(box_cx - box_sz * 0.5, box_cy - box_sz * 0.5, box_sz, box_sz);
        let box_r = 6.0 + (1.0 - cb_t_clamped) * 1.5;
        let fill_col = with_alpha(ctx.primary, cb_t_clamped);
        let border_col = with_alpha(ctx.ink, 0.45 * (1.0 - cb_t_clamped));
        scene.outlined_round_rect(
            box_rect.x,
            box_rect.y,
            box_rect.w,
            box_rect.h,
            box_r,
            1.8,
            fill_col,
            border_col,
        );
        if cb_t_clamped > 0.08 {
            scene.check_mark(
                box_rect.x + box_sz * 0.16,
                box_rect.y + box_sz * 0.16,
                box_sz * 0.68,
                2.2,
                cb_t_clamped,
                with_alpha(ctx.on_primary, cb_t_clamped),
            );
        }
        scene.text(
            cb_rect.x + 44.0,
            text_vcenter(cb_rect.cy(), 14.0),
            cb_label,
            14.0,
            520,
            ctx.ink,
            FontFamily::Sans,
        );
        self.regions.push((cb_rect, cb_hit));

        let enter_label = "Enter Bwliss";
        let btn_w = (text_width(enter_label, 16.5, 660) + 84.0).max(230.0)
            + self.cta_hover.value * 12.0
            - self.cta_press.value * 8.0;
        let btn_h = btn_h_base - self.cta_press.value * 4.0;
        let btn_r = btn_h * 0.5;
        let bx = cx - btn_w * 0.5 + self.cta_mag_x.value;
        let by = btn_cy - btn_h * 0.5 + self.cta_mag_y.value;
        let btn = Rect::new(bx, by, btn_w, btn_h);
        self.cta_center = (cx, btn_cy);
        scene.soft_shadow_round_rect(
            bx - 8.0,
            by - 6.0,
            btn_w + 16.0,
            btn_h + 14.0,
            32.0,
            24.0,
            with_alpha(ctx.primary, 0.10 + 0.05 * self.cta_hover.value),
        );
        scene.round_rect(bx, by, btn_w, btn_h, btn_r, ctx.primary);
        if self.cta_hover.value > 0.01 {
            scene.round_rect(bx, by, btn_w, btn_h, btn_r, with_alpha(ctx.on_primary, 0.08 * self.cta_hover.value));
        }
        self.paint_widget_ripple(scene, btn, btn_r, &OnboardingHit::Finish, ctx.on_primary);
        scene.text_anchored(
            btn.cx(),
            text_vcenter(btn.cy(), 16.5),
            enter_label,
            16.5,
            660,
            ctx.on_primary,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        self.regions.push((btn, OnboardingHit::Finish));
    }

    fn paint_slider_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value_label: &str,
        t: f32,
        id: SliderId,
    ) {
        let t = t.clamp(0.0, 1.0);
        let row_h = 38.0;
        let cy = y + row_h * 0.5;
        let label_w = (w * 0.32).clamp(112.0, 178.0);
        let val_w = 72.0;
        let track_x = x + label_w;
        let track_w = (w - label_w - val_w - 12.0).max(96.0);
        let active = self.active_slider == Some(id);
        let hovered = self.hover == Some(OnboardingHit::Slider(id));
        let hot_t: f32 = if active || hovered { 1.0 } else { 0.0 };
        let drag_t: f32 = if active { 1.0 } else { 0.0 };
        let base_w: f32 = 4.0 + (5.5 - 4.0) * hot_t;
        let handle_w = (base_w + (2.5 - base_w) * drag_t).max(2.0);
        let handle_h: f32 = 32.0 + (36.0 - 32.0) * hot_t;

        let track_rect = Rect::new(track_x, cy - 8.0, track_w, 16.0);
        let slider = Slider {
            track: track_rect,
            handle_w,
            handle_h,
            gap: 6.0,
            active: ctx.primary,
            inactive: with_alpha(ctx.ink, if hovered { 0.19 } else { 0.13 }),
        };

        scene.text(x, text_vcenter(cy, 14.0), label, 14.0, 580, ctx.ink, FontFamily::Sans);
        slider.paint(scene, t, None);

        // Canonical M3E stop dot at end of inactive track when handle clears it
        let end_x = slider.center(1.0).clamp(track_x + 6.0, track_x + track_w - 6.0);
        if (end_x - slider.center(t)).abs() >= 10.0 {
            scene.circle(end_x, cy, 2.0, with_alpha(ctx.ink, 0.36));
        }

        scene.text_anchored(
            x + w,
            text_vcenter(cy, 13.0),
            value_label,
            13.0,
            620,
            if active { ctx.primary } else { ctx.dim },
            FontFamily::Mono,
            TextAnchor::End,
        );

        self.slider_tracks.push((id, track_rect));
        let hit_rect = Rect::new(track_rect.x - 10.0, y, track_rect.w + 20.0, row_h);
        self.regions.push((hit_rect, OnboardingHit::Slider(id)));
    }

    fn paint_toggle_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        on: bool,
        anim_t: f32,
        hit: OnboardingHit,
    ) {
        let row_h = 34.0;
        let cy = y + row_h * 0.5;
        scene.text(x, text_vcenter(cy, 14.0), label, 14.0, 580, ctx.ink, FontFamily::Sans);
        let tw = 52.0;
        let th = 30.0;
        let hov = self.hover_t(&hit);
        let prs = self.press_t(&hit);
        let tr_pad = prs * 1.5;
        let tr = Rect::new(x + w - tw + tr_pad, cy - th * 0.5 + tr_pad, tw - tr_pad * 2.0, th - tr_pad * 2.0);
        let t = anim_t.clamp(0.0, 1.0);
        let track_col = if on { ctx.primary } else { ctx.surface_chip };
        scene.outlined_round_rect(
            tr.x,
            tr.y,
            tr.w,
            tr.h,
            tr.h * 0.5,
            1.5,
            track_col,
            if on { [0.0; 4] } else { ctx.border_subtle },
        );
        if hov > 0.01 {
            scene.round_rect(
                tr.x,
                tr.y,
                tr.w,
                tr.h,
                tr.h * 0.5,
                with_alpha(if on { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
            );
        }
        self.paint_widget_ripple(scene, tr, tr.h * 0.5, &hit, if on { ctx.on_primary } else { ctx.primary });
        let thumb_sz = (18.0 + 6.0 * t + hov * 1.5 + prs * 2.0).min(tr.h - 4.0);
        let thumb_x = tr.x + 6.0 + t * (tr.w - 12.0 - thumb_sz);
        let thumb_y = tr.cy() - thumb_sz * 0.5;
        scene.round_rect(
            thumb_x,
            thumb_y,
            thumb_sz,
            thumb_sz,
            thumb_sz * 0.5,
            if on { ctx.on_primary } else { ctx.dim },
        );
        if t > 0.6 {
            scene.check_mark(
                thumb_x + 5.0,
                thumb_y + 5.0,
                thumb_sz - 10.0,
                2.0,
                ((t - 0.6) / 0.4).clamp(0.0, 1.0),
                ctx.primary,
            );
        }
        self.regions.push((tr, hit));
    }

    fn paint_dropdown_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value: &str,
        id: DropdownId,
    ) {
        let row_h = 38.0;
        let cy = y + row_h * 0.5;
        scene.text(x, text_vcenter(cy, 14.0), label, 14.0, 580, ctx.ink, FontFamily::Sans);
        let bw = (w * 0.56).clamp(180.0, 320.0);
        let hit = OnboardingHit::DropdownTrigger(id);
        let hov = self.hover_t(&hit);
        let prs = self.press_t(&hit);
        let rect = Rect::new(x + w - bw + prs * 1.0, y + 1.0 + prs * 0.8, bw - prs * 2.0, row_h - 2.0 - prs * 1.6);
        let open = self.open_dropdown == Some(id);
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            12.0,
            if open { 1.6 } else { 1.0 },
            ctx.surface_chip,
            if open { ctx.primary } else { ctx.border_subtle },
        );
        if hov > 0.01 {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, 12.0, with_alpha(ctx.ink, 0.07 * hov));
        }
        self.paint_widget_ripple(scene, rect, 12.0, &hit, ctx.primary);
        let shown = ellipsize_text(value, 13.0, 560, rect.w - 46.0);
        scene.text(rect.x + 14.0, text_vcenter(rect.cy(), 13.0), &shown, 13.0, 560, ctx.ink, FontFamily::Sans);
        scene.text_anchored(
            rect.right() - 18.0,
            icon_vcenter(rect.cy(), 19.0),
            if open { "expand_less" } else { "expand_more" },
            19.0,
            500,
            ctx.dim,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if open {
            self.dropdown_anchor = rect;
        }
        self.regions.push((rect, hit));
    }

    fn paint_dropdown_popover(&mut self, scene: &mut Scene, ctx: &PaintCtx, dd: DropdownId) {
        let list = match dd {
            DropdownId::IconTheme => self.icon_themes.clone(),
            DropdownId::CursorTheme => self.cursor_themes.clone(),
        };
        let current = match dd {
            DropdownId::IconTheme => self.draft.icon_theme.clone(),
            DropdownId::CursorTheme => self.draft.cursor_theme.clone(),
        };
        let anchor = self.dropdown_anchor;
        let row_h = 34.0;
        let max_rows = 6usize;
        let shown_rows = list.len().clamp(1, max_rows);
        let panel_h = shown_rows as f32 * row_h + 12.0;
        let space_below = ctx.h - 90.0 - anchor.bottom();
        let py = if space_below >= panel_h + 8.0 {
            anchor.bottom() + 6.0
        } else {
            (anchor.y - panel_h - 6.0).max(16.0)
        };
        let panel = Rect::new(anchor.x, py, anchor.w, panel_h);
        self.dropdown_panel_rect = panel;

        scene.soft_shadow_round_rect(
            panel.x,
            panel.y + 6.0,
            panel.w,
            panel.h,
            16.0,
            24.0,
            with_alpha([0.0, 0.0, 0.0, 1.0], 0.42),
        );
        // Solid-frosted dropdown popover on dedicated overlay layer so it always
        // cleanly occludes underlying rows & text.
        scene.outlined_round_rect(
            panel.x,
            panel.y,
            panel.w,
            panel.h,
            16.0,
            1.2,
            with_alpha(ctx.surface_card, 0.985),
            ctx.border_subtle,
        );

        let max_scroll = ((list.len() as f32 * row_h) - (panel_h - 12.0)).max(0.0);
        self.dropdown_scroll = self.dropdown_scroll.clamp(0.0, max_scroll);
        let first_idx = (self.dropdown_scroll / row_h).floor() as usize;
        for (offset, (idx, name)) in list
            .iter()
            .enumerate()
            .skip(first_idx)
            .take(max_rows)
            .enumerate()
        {
            let ry = panel.y + 6.0 + offset as f32 * row_h;
            let r = Rect::new(panel.x + 6.0, ry, panel.w - 12.0, row_h);
            let active = *name == current;
            let hovered = self.hover == Some(OnboardingHit::DropdownOption(dd, idx));
            if active || hovered {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    10.0,
                    if active {
                        ctx.secondary_c
                    } else {
                        with_alpha(ctx.ink, 0.08)
                    },
                );
            }
            let shown = ellipsize_text(name, 13.0, if active { 640 } else { 500 }, r.w - 42.0);
            scene.text(
                r.x + 12.0,
                text_vcenter(r.cy(), 13.0),
                &shown,
                13.0,
                if active { 640 } else { 500 },
                if active { ctx.on_primary_c } else { ctx.ink },
                FontFamily::Sans,
            );
            if active {
                scene.text_anchored(
                    r.right() - 16.0,
                    icon_vcenter(r.cy(), 17.0),
                    "check",
                    17.0,
                    600,
                    ctx.primary,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
            self.regions.push((r, OnboardingHit::DropdownOption(dd, idx)));
        }
        // Interactable scrollbar track & thumb when overflowing
        if max_scroll > 1.0 {
            let track_h = panel_h - 16.0;
            let track_x = panel.right() - 8.0;
            let track_y = panel.y + 8.0;
            let sb_w = if self.dropdown_scrollbar_drag { 6.0 } else { 4.0 };
            self.dropdown_scrollbar_track = Rect::new(track_x, track_y, 8.0, track_h);
            scene.round_rect(
                track_x + (8.0 - sb_w) * 0.5,
                track_y,
                sb_w,
                track_h,
                sb_w * 0.5,
                with_alpha(ctx.ink, 0.08),
            );
            let thumb_h = (track_h * (shown_rows as f32 / list.len().max(1) as f32)).clamp(24.0, track_h);
            let frac = self.dropdown_scroll / max_scroll;
            let ty = track_y + frac * (track_h - thumb_h);
            scene.round_rect(
                track_x + (8.0 - sb_w) * 0.5,
                ty,
                sb_w,
                thumb_h,
                sb_w * 0.5,
                with_alpha(
                    if self.dropdown_scrollbar_drag { ctx.primary } else { ctx.ink },
                    if self.dropdown_scrollbar_drag { 0.85 } else { 0.36 },
                ),
            );
        } else {
            self.dropdown_scrollbar_track = Rect::new(0.0, 0.0, 0.0, 0.0);
        }
    }

    fn paint_chip_wrap(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        options: &[(&'static str, &'static str)],
        current: &str,
        mk_hit: fn(&'static str) -> OnboardingHit,
    ) {
        let gap = 8.0;
        let h = 34.0;
        let mut cx = x;
        let mut cy = y;
        for &(val, label) in options {
            let cw = (text_width(label, 12.5, 620) + 28.0).max(66.0);
            if cx + cw > x + w && cx > x {
                cx = x;
                cy += h + 8.0;
            }
            let hit = mk_hit(val);
            let hov = self.hover_t(&hit);
            let prs = self.press_t(&hit);
            let r = Rect::new(cx + prs * 1.5, cy + prs * 1.0, cw - prs * 3.0, h - prs * 2.0);
            let active = current == val;
            let rad = if active { r.h * 0.5 } else { 11.0 + hov * 3.0 };
            scene.outlined_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                1.0,
                if active { ctx.primary } else { ctx.surface_chip },
                if active { [0.0; 4] } else { ctx.border_subtle },
            );
            if hov > 0.01 {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    with_alpha(if active { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
                );
            }
            self.paint_widget_ripple(scene, r, rad, &hit, if active { ctx.on_primary } else { ctx.primary });
            scene.text_anchored(
                r.cx(),
                text_vcenter(r.cy(), 12.5),
                label,
                12.5,
                if active { 650 } else { 520 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((r, hit));
            cx += cw + gap;
        }
    }

    fn paint_choice_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        options: &[(&'static str, &'static str)],
        current: &str,
        mk_hit: fn(&'static str) -> OnboardingHit,
    ) {
        let items: Vec<(&'static str, bool, OnboardingHit)> = options
            .iter()
            .map(|&(val, opt_label)| (opt_label, current == val, mk_hit(val)))
            .collect();
        self.paint_pill_row(scene, ctx, x, y, w, label, items);
    }

    fn paint_pill_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        items: Vec<(&'static str, bool, OnboardingHit)>,
    ) {
        let row_h = 34.0;
        scene.text(x, text_vcenter(y + row_h * 0.5, 14.0), label, 14.0, 580, ctx.ink, FontFamily::Sans);
        let label_w = text_width(label, 14.0, 580);
        let avail = (w - label_w - 18.0).max(150.0);
        let gap = 6.0;
        let text_widths: Vec<f32> = items
            .iter()
            .map(|(opt_label, _, _)| text_width(opt_label, 12.5, 640))
            .collect();
        let mut widths: Vec<f32> = text_widths
            .iter()
            .map(|tw| (tw + 26.0).max(56.0))
            .collect();
        let gaps_total = gap * (items.len().saturating_sub(1) as f32);
        let total: f32 = widths.iter().sum::<f32>() + gaps_total;
        if total > avail {
            let text_sum: f32 = text_widths.iter().sum();
            let extra = (avail - gaps_total - text_sum).max(0.0);
            let pad = (extra / items.len().max(1) as f32).max(12.0);
            for (cw, tw) in widths.iter_mut().zip(&text_widths) {
                *cw = *tw + pad;
            }
        }
        let final_total: f32 = widths.iter().sum::<f32>() + gaps_total;
        let mut rx = x + w - final_total;
        for ((opt_label, active, hit), cw) in items.into_iter().zip(widths) {
            let hov = self.hover_t(&hit);
            let prs = self.press_t(&hit);
            let r = Rect::new(rx + prs * 1.2, y + prs * 0.9, cw - prs * 2.4, row_h - prs * 1.8);
            let rad = r.h * 0.5;
            scene.outlined_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                1.0,
                if active { ctx.primary } else { ctx.surface_chip },
                if active { [0.0; 4] } else { ctx.border_subtle },
            );
            if hov > 0.01 {
                scene.round_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    with_alpha(if active { ctx.on_primary } else { ctx.ink }, 0.08 * hov),
                );
            }
            self.paint_widget_ripple(scene, r, rad, &hit, if active { ctx.on_primary } else { ctx.primary });
            scene.text_anchored(
                r.cx(),
                text_vcenter(r.cy(), 12.5),
                opt_label,
                12.5,
                if active { 650 } else { 520 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((r, hit));
            rx += cw + gap;
        }
    }

    fn paint_footer(&mut self, scene: &mut Scene, ctx: &PaintCtx, exit_a: f32) {
        let y = ctx.h - 62.0;
        let has_next = self.step > 0 && self.step < STEP_COUNT - 1;
        let next_rect = has_next.then(|| {
            let next_w = (text_width("Continue", 13.5, 640) + 48.0).max(116.0);
            Rect::new(ctx.w - 40.0 - next_w, y - 2.0, next_w, 38.0)
        });

        // Quiet "Just let me in..." button smoothly glides left when Continue
        // appears after clicking "Start setting up Bwliss" (hidden on Finale).
        if self.step < STEP_COUNT - 1 {
            let skip_label = "Just let me in...";
            let skip_w = (text_width(skip_label, 13.0, 500) + 34.0).max(148.0);
            let target_skip_x = match next_rect {
                Some(next) => next.x - 14.0 - skip_w,
                None => ctx.w - 40.0 - skip_w,
            };
            if !self.skip_x_init {
                self.skip_x_spring.retarget(target_skip_x);
                self.skip_x_spring.snap();
                self.skip_x_init = true;
            } else {
                self.skip_x_spring.retarget(target_skip_x);
            }
            let skip_x = self.skip_x_spring.value;
            let skip_rect = Rect::new(skip_x, y, skip_w, 34.0);
            let skip_hit = OnboardingHit::SkipDefaults;
            let skip_hov = self.hover_t(&skip_hit);
            if skip_hov > 0.01 {
                scene.round_rect(
                    skip_rect.x,
                    skip_rect.y,
                    skip_rect.w,
                    skip_rect.h,
                    17.0,
                    with_alpha(ctx.ink, 0.09 * skip_hov * exit_a),
                );
            }
            self.paint_widget_ripple(scene, skip_rect, 17.0, &skip_hit, ctx.primary);
            scene.text_anchored(
                skip_rect.cx(),
                text_vcenter(skip_rect.cy(), 13.0),
                skip_label,
                13.0,
                500,
                with_alpha(ctx.dim, (0.80 + 0.20 * skip_hov) * exit_a),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((skip_rect, skip_hit));
        }

        if self.step > 0 {
            let back_hit = OnboardingHit::Back;
            let b_hov = self.hover_t(&back_hit);
            let b_prs = self.press_t(&back_hit);
            let back_w = (text_width("Back", 13.5, 580) + 46.0).max(96.0) - b_prs * 4.0;
            let back_h = 38.0 - b_prs * 2.0;
            let back = Rect::new(40.0 + b_prs * 2.0, y - 2.0 + b_prs * 1.0, back_w, back_h);
            scene.outlined_round_rect(
                back.x,
                back.y,
                back.w,
                back.h,
                back_h * 0.5,
                1.0,
                with_alpha(ctx.surface_chip, exit_a),
                with_alpha(ctx.border_subtle, exit_a),
            );
            if b_hov > 0.01 {
                scene.round_rect(back.x, back.y, back.w, back.h, back_h * 0.5, with_alpha(ctx.ink, 0.08 * b_hov * exit_a));
            }
            self.paint_widget_ripple(scene, back, back_h * 0.5, &back_hit, ctx.primary);
            scene.text_anchored(
                back.cx(),
                text_vcenter(back.cy(), 13.5),
                "Back",
                13.5,
                580,
                with_alpha(ctx.ink, exit_a),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((back, back_hit));
        }
        if let Some(next_base) = next_rect {
            let next_hit = OnboardingHit::Next;
            let n_hov = self.hover_t(&next_hit);
            let n_prs = self.press_t(&next_hit);
            let next = Rect::new(
                next_base.x + n_prs * 2.0 - n_hov * 2.0,
                next_base.y + n_prs * 1.0,
                next_base.w - n_prs * 4.0 + n_hov * 4.0,
                next_base.h - n_prs * 2.0,
            );
            scene.round_rect(next.x, next.y, next.w, next.h, next.h * 0.5, with_alpha(ctx.primary, exit_a));
            if n_hov > 0.01 {
                scene.round_rect(next.x, next.y, next.w, next.h, next.h * 0.5, with_alpha(ctx.on_primary, 0.09 * n_hov * exit_a));
            }
            self.paint_widget_ripple(scene, next, next.h * 0.5, &next_hit, ctx.on_primary);
            scene.text_anchored(
                next.cx(),
                text_vcenter(next.cy(), 13.5),
                "Continue",
                13.5,
                640,
                with_alpha(ctx.on_primary, exit_a),
                FontFamily::Sans,
                TextAnchor::Center,
            );
            self.regions.push((next, next_hit));
        }
    }
}

fn ellipsize_text(s: &str, size: f32, weight: u16, max_w: f32) -> String {
    if text_width(s, size, weight) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let mut next = out.clone();
        next.push(ch);
        next.push('…');
        if text_width(&next, size, weight) > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

struct PaintCtx {
    w: f32,
    h: f32,
    t: f32,
    primary: Rgba,
    secondary: Rgba,
    tertiary: Rgba,
    primary_c: Rgba,
    secondary_c: Rgba,
    on_primary: Rgba,
    on_primary_c: Rgba,
    error: Rgba,
    ink: Rgba,
    dim: Rgba,
    surface_card: Rgba,
    surface_chip: Rgba,
    border_subtle: Rgba,
    intro_t: f32,
}

fn build_deband_noise_asset(size: u32) -> Option<Arc<IconAsset>> {
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let mut seed: u32 = 0x9e37_79b9;
    for chunk in pixels.chunks_exact_mut(4) {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let v = (seed & 0xff) as u8;
        chunk[0] = v;
        chunk[1] = v;
        chunk[2] = v;
        chunk[3] = 255;
    }
    IconAsset::from_premultiplied_rgba(size, size, pixels).ok().map(Arc::new)
}

fn prettify_wallpaper_name(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("m3e-") {
        let pretty = rest.replace('-', " ");
        let mut chars = pretty.chars();
        return match chars.next() {
            Some(c) => format!("{}{} (M3E)", c.to_uppercase(), chars.as_str()),
            None => raw.to_owned(),
        };
    }
    raw.replace(['-', '_'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_defaults_purple_palette_and_1x_scale() {
        let extra = serde_json::Map::new();
        let st = OnboardingState::new(&extra, Vec::new());
        assert!(st.draft.dont_show_again);
        assert_eq!(st.step, 0);
        assert_eq!(st.draft.ui_scale, 1.0);
        assert_ne!(st.draft.matugen_scheme, "scheme-monochrome");
        assert!(st.palette_cur.primary[2] > st.palette_cur.primary[1]);
    }

    #[test]
    fn onboarding_builds_all_steps_without_panic() {
        let extra = serde_json::Map::new();
        let theme = iris_bloom_dark();
        let mut st = OnboardingState::new(&extra, Vec::new());
        for s in 0..STEP_COUNT {
            st.set_step(s);
            let _ = st.tick(Some(0.016));
            let scene = st.build_scene(&theme, 1280.0, 800.0);
            assert!(!scene.rects.is_empty() || !scene.shapes.is_empty());
        }
    }

    #[test]
    fn onboarding_geometry_stays_in_bounds_centered_and_disjoint() {
        let extra = serde_json::Map::new();
        let theme = iris_bloom_dark();
        let walls = (0..5)
            .map(|i| PathBuf::from(format!("/tmp/w-{i}.png")))
            .collect::<Vec<_>>();
        for (w, h) in [(1280.0, 720.0), (1360.0, 840.0)] {
            let mut st = OnboardingState::new(&extra, walls.clone());
            for s in 0..STEP_COUNT {
                st.set_step(s);
                st.step_started = Instant::now() - std::time::Duration::from_secs(2);
                st.step_anim.retarget(1.0);
                st.step_anim.snap();
                st.skip_x_init = false;
                let scene = st.build_scene(&theme, w, h);
                if s == 0 {
                    let welcome_text = scene
                        .texts
                        .iter()
                        .find(|t| t.text == "Welcome to Bwliss")
                        .expect("welcome headline missing");
                    assert!(
                        (welcome_text.x - w * 0.5).abs() < 1.0,
                        "welcome headline off-center at ({}, {}) for {w}x{h}",
                        welcome_text.x,
                        welcome_text.y
                    );
                    let (cta_rect, _) = st
                        .regions
                        .iter()
                        .find(|(_, hit)| *hit == OnboardingHit::StartSetup)
                        .expect("cta region missing");
                    assert!(
                        (cta_rect.cx() - w * 0.5).abs() < 1.0,
                        "cta off-center at {} for {w}x{h}",
                        cta_rect.cx()
                    );
                }
                if s > 0 && s < STEP_COUNT - 1 {
                    let (skip_r, _) = st
                        .regions
                        .iter()
                        .find(|(_, hit)| *hit == OnboardingHit::SkipDefaults)
                        .expect("skip region missing");
                    let (next_r, _) = st
                        .regions
                        .iter()
                        .find(|(_, hit)| *hit == OnboardingHit::Next)
                        .expect("next region missing");
                    assert!(
                        skip_r.right() < next_r.x && (skip_r.cy() - next_r.cy()).abs() <= 2.0,
                        "step {s}: skip {skip_r:?} should sit to the left of next {next_r:?}"
                    );
                }
                for (i, (a, ha)) in st.regions.iter().enumerate() {
                    assert!(
                        a.x >= 0.0 && a.y >= 0.0 && a.right() <= w && a.bottom() <= h,
                        "step {s} region {ha:?} out of bounds {a:?} on {w}x{h}"
                    );
                    for (b, hb) in &st.regions[i + 1..] {
                        let ox = a.right().min(b.right()) - a.x.max(b.x);
                        let oy = a.bottom().min(b.bottom()) - a.y.max(b.y);
                        assert!(
                            !(ox > 1.0 && oy > 1.0),
                            "step {s} overlapping regions {ha:?} {a:?} and {hb:?} {b:?} on {w}x{h}"
                        );
                    }
                }
            }
        }
    }
}
