// SPDX-License-Identifier: MPL-2.0
//! Full-screen Material 3 Expressive onboarding stage shown after the startup
//! loading screen and before the 3D desktop reveal.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use bwliss_shell::health::{self, HealthCheck, HealthFix, HealthStatus};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::matugen::MATUGEN_SCHEMES;
use bwliss_shell::motion::{MotionRole, MotionScheme, Spring};
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::typography::TypeRole;
use glint::render::{icon_vcenter, with_alpha, Card3dItem, FontFamily, Rect, Rgba, Scene, TextAnchor};
use glint::widgets::RippleTween;

pub const STEP_COUNT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnboardingHit {
    StartSetup,
    SkipDefaults,
    Back,
    Next,
    Finish,
    StepDot(usize),
    ToggleDontShowAgain,
    HealthRerun,
    HealthFix(HealthFix),
    SelectWallpaper(usize),
    ChooseWallpaperFolder,
    ColorMode(&'static str),
    MatugenScheme(&'static str),
    MatugenContrast(i32),
    InstallMatugenTemplates,
    GlassLevel(i32),
    BarStyle(&'static str),
    BarPosition(&'static str),
    DockStyle(&'static str),
    DockAutoHide,
    OsdStyle(&'static str),
    OsdPosition(&'static str),
    WindowLayout(&'static str),
    WorkspaceTransition(&'static str),
    GapsPreset(i32),
    RoundingPreset(i32),
    MotionPace(i32),
    GenieToggle,
    UiScalePreset(i32),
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
    pub dock_auto_hide: bool,
    pub osd_style: String,
    pub osd_position: String,
    pub window_layout: String,
    pub workspace_transition: String,
    pub window_gaps_in: f64,
    pub window_rounding: f64,
    pub motion_scale: f64,
    pub genie_enabled: bool,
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
        Self {
            wallpaper: None,
            wallpaper_folder: s("wallpaperFolder", ""),
            color_mode: s("colorMode", "dark"),
            matugen_scheme: s("matugenScheme", "scheme-tonal-spot"),
            matugen_contrast: f("matugenContrast", 0.0),
            glass_amount: f("glassAmount", 0.4),
            bar_style: s("barStyle", "island"),
            bar_position: s("barPosition", "top"),
            dock_style: s("dockStyle", "island"),
            dock_auto_hide: b("dockAutoHide", true),
            osd_style: s("osdStyle", "notch"),
            osd_position: s("osdPosition", "top_left"),
            window_layout: s("windowLayout", "grid"),
            workspace_transition: s("workspaceTransition", "slidefade"),
            window_gaps_in: f("windowGapsIn", 12.0),
            window_rounding: f("windowRounding", 20.0),
            motion_scale: f("motionScale", 0.5),
            genie_enabled: b("compositorGenieEnabled", true),
            ui_scale: f("uiScale", 0.85),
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
        extra.insert("dockAutoHide".into(), Value::Bool(self.dock_auto_hide));
        extra.insert("osdStyle".into(), Value::String(self.osd_style.clone()));
        extra.insert("osdPosition".into(), Value::String(self.osd_position.clone()));
        extra.insert("windowLayout".into(), Value::String(self.window_layout.clone()));
        extra.insert("workspaceTransition".into(), Value::String(self.workspace_transition.clone()));
        extra.insert("windowGapsIn".into(), Value::from(self.window_gaps_in));
        extra.insert("windowRounding".into(), Value::from(self.window_rounding));
        extra.insert("motionScale".into(), Value::from(self.motion_scale));
        extra.insert("compositorGenieEnabled".into(), Value::Bool(self.genie_enabled));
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
    pub cta_hover: Spring,
    pub cta_press: Spring,
    pub cta_mag_x: Spring,
    pub cta_mag_y: Spring,
    pub exit_fade: Spring,
    pub exiting: bool,
    pub exit_complete_action: Option<OnboardingExit>,
    pub ripples: Vec<(OnboardingHit, (f32, f32), RippleTween)>,
    pub regions: Vec<(Rect, OnboardingHit)>,
    pub checks: Vec<HealthCheck>,
    pub wallpapers: Vec<OnboardingWallpaper>,
    pub wallpaper_idx: usize,
    pub carousel_pos: Spring,
    pub draft: OnboardingDraft,
    pub status_toast: Option<(String, Instant)>,
    pub dot_widths: [Spring; STEP_COUNT],
    pub bg_light_mix: Spring,
    pub matugen_ready: bool,
    pub matugen_generating: bool,
    pub viewport: (f32, f32),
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
            cta_hover: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_press: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_mag_x: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            cta_mag_y: Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::FastSpatial),
            exit_fade: Spring::effects(0.0, MotionScheme::Expressive, MotionRole::SlowEffects),
            exiting: false,
            exit_complete_action: None,
            ripples: Vec::new(),
            regions: Vec::new(),
            checks,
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
            matugen_ready,
            matugen_generating: false,
            viewport: (1280.0, 800.0),
        }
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
        self.step_anim = Spring::spatial(0.0, MotionScheme::Expressive, MotionRole::SlowSpatial);
        self.step_anim.retarget(1.0);
        for (i, dot) in self.dot_widths.iter_mut().enumerate() {
            dot.retarget(if i == target { 34.0 } else { 10.0 });
        }
        self.hover = None;
        self.pressed = None;
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    pub fn refresh_health(&mut self, extra: &serde_json::Map<String, serde_json::Value>) {
        self.checks = health::run_all_checks(extra);
        self.matugen_ready = bwliss_shell::matugen::probe_status(extra).templates_ready();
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
        self.bg_light_mix
            .retarget(if self.draft.color_mode == "light" { 1.0 } else { 0.0 });
        self.bg_light_mix.step(dt);

        let cta_h = matches!(self.hover, Some(OnboardingHit::StartSetup | OnboardingHit::Finish));
        let cta_p = matches!(self.pressed, Some(OnboardingHit::StartSetup | OnboardingHit::Finish));
        self.cta_hover.retarget(if cta_h { 1.0 } else { 0.0 });
        self.cta_press.retarget(if cta_p { 1.0 } else { 0.0 });
        self.cta_hover.step(dt);
        self.cta_press.step(dt);

        if cta_h {
            let (vw, vh) = self.viewport;
            let cx = vw * 0.5;
            let cy = if self.step == 0 { vh * 0.64 } else { vh * 0.72 };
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
            if at.elapsed().as_secs_f32() > 3.0 {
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

    pub fn on_pointer_move(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        let (w, h) = (self.viewport.0.max(1.0), self.viewport.1.max(1.0));
        self.pointer_norm_x.retarget(((x / w) - 0.5) * 2.0);
        self.pointer_norm_y.retarget(((y / h) - 0.5) * 2.0);
        self.hover = self
            .regions
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
    }

    pub fn on_pointer_press(&mut self, x: f32, y: f32) {
        self.on_pointer_move(x, y);
        self.pressed = self.hover.clone();
        if let Some(hit) = self.pressed.clone() {
            let mut ripple = RippleTween::new();
            ripple.start();
            self.ripples.push((hit, (x, y), ripple));
        }
    }

    pub fn on_pointer_release(&mut self, x: f32, y: f32) -> OnboardingAction {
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
            OnboardingHit::HealthRerun => OnboardingAction::RunHealthFix(HealthFix::RefreshFontCache),
            OnboardingHit::HealthFix(fix) => OnboardingAction::RunHealthFix(fix),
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
                OnboardingAction::SetColorMode(m.to_owned())
            }
            OnboardingHit::MatugenScheme(s) => {
                self.draft.matugen_scheme = s.to_owned();
                OnboardingAction::RegenerateMatugen
            }
            OnboardingHit::MatugenContrast(c_tenths) => {
                self.draft.matugen_contrast = c_tenths as f64 / 10.0;
                OnboardingAction::RegenerateMatugen
            }
            OnboardingHit::InstallMatugenTemplates => OnboardingAction::InstallMatugenTemplates,
            OnboardingHit::GlassLevel(pct) => {
                self.draft.glass_amount = pct as f64 / 100.0;
                OnboardingAction::None
            }
            OnboardingHit::BarStyle(s) => {
                self.draft.bar_style = s.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::BarPosition(p) => {
                self.draft.bar_position = p.to_owned();
                OnboardingAction::None
            }
            OnboardingHit::DockStyle(s) => {
                self.draft.dock_style = s.to_owned();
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
            OnboardingHit::GapsPreset(g) => {
                self.draft.window_gaps_in = g as f64;
                OnboardingAction::None
            }
            OnboardingHit::RoundingPreset(r) => {
                self.draft.window_rounding = r as f64;
                OnboardingAction::None
            }
            OnboardingHit::MotionPace(pct) => {
                self.draft.motion_scale = pct as f64 / 100.0;
                OnboardingAction::None
            }
            OnboardingHit::GenieToggle => {
                self.draft.genie_enabled = !self.draft.genie_enabled;
                OnboardingAction::None
            }
            OnboardingHit::UiScalePreset(pct) => {
                self.draft.ui_scale = pct as f64 / 100.0;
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

    pub fn build_scene(&mut self, theme: &ThemePalette, w: f32, h: f32) -> Scene {
        self.viewport = (w, h);
        self.regions.clear();

        let light = self.bg_light_mix.value.clamp(0.0, 1.0);
        let bg = [light, light, light, 1.0];
        let mut scene = Scene::new(bg);

        let rgb = |c: [u8; 3], a: f32| {
            [
                f32::from(c[0]) / 255.0,
                f32::from(c[1]) / 255.0,
                f32::from(c[2]) / 255.0,
                a.clamp(0.0, 1.0),
            ]
        };
        let mix_c = |a: Rgba, b: Rgba, t: f32| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                a[3] + (b[3] - a[3]) * t,
            ]
        };

        let primary = rgb(theme.primary, 1.0);
        let secondary = rgb(theme.secondary, 1.0);
        let tertiary = rgb(theme.tertiary, 1.0);
        let primary_c = rgb(theme.primary_container, 1.0);
        let on_primary = rgb(theme.on_primary, 1.0);
        let on_primary_c = rgb(theme.on_primary_container, 1.0);
        let error = rgb(theme.error, 1.0);
        let ink = mix_c([0.96, 0.96, 0.98, 1.0], [0.08, 0.08, 0.11, 1.0], light);
        let dim = mix_c([0.66, 0.66, 0.72, 1.0], [0.36, 0.36, 0.42, 1.0], light);
        let surface_card = mix_c([0.09, 0.09, 0.12, 0.88], [0.94, 0.95, 0.98, 0.92], light);
        let surface_chip = mix_c([0.14, 0.14, 0.18, 0.92], [0.89, 0.90, 0.94, 0.95], light);

        let t = self.time_secs;
        let px = self.pointer_norm_x.value;
        let py = self.pointer_norm_y.value;
        let exit_a = (1.0 - self.exit_fade.value).clamp(0.0, 1.0);

        // Ambient chromatic aura drifting organically across pure black / pure white
        let aura_a = if light > 0.5 { 0.16 } else { 0.24 } * exit_a;
        let ox1 = w * (0.24 + 0.09 * (t * 0.27).sin()) - px * 26.0;
        let oy1 = h * (0.28 + 0.08 * (t * 0.21).cos()) - py * 20.0;
        let r1 = w.max(h) * 0.42;
        scene.soft_shadow_round_rect(ox1 - r1 * 0.5, oy1 - r1 * 0.5, r1, r1, r1 * 0.5, r1 * 0.35, with_alpha(primary, aura_a));

        let ox2 = w * (0.76 + 0.08 * (t * 0.19 + 1.8).cos()) - px * 32.0;
        let oy2 = h * (0.68 + 0.09 * (t * 0.23 + 0.9).sin()) - py * 24.0;
        let r2 = w.max(h) * 0.38;
        scene.soft_shadow_round_rect(ox2 - r2 * 0.5, oy2 - r2 * 0.5, r2, r2, r2 * 0.5, r2 * 0.34, with_alpha(tertiary, aura_a * 0.85));

        let ox3 = w * (0.52 + 0.12 * (t * 0.15 + 3.4).sin()) + px * 18.0;
        let oy3 = h * (0.50 + 0.10 * (t * 0.18 + 2.2).cos()) + py * 14.0;
        let r3 = w.max(h) * 0.30;
        scene.soft_shadow_round_rect(ox3 - r3 * 0.5, oy3 - r3 * 0.5, r3, r3, r3 * 0.5, r3 * 0.3, with_alpha(secondary, aura_a * 0.55));

        // Floating sculpted M3 Expressive parallax silhouettes in the corners
        let step_shapes = [
            (MaterialShape::SoftBurst, MaterialShape::Cookie12Sided),
            (MaterialShape::Cookie12Sided, MaterialShape::Clover8Leaf),
            (MaterialShape::Clover8Leaf, MaterialShape::Flower),
            (MaterialShape::Flower, MaterialShape::Sunny),
            (MaterialShape::Sunny, MaterialShape::Gem),
            (MaterialShape::Gem, MaterialShape::Arch),
            (MaterialShape::Arch, MaterialShape::Cookie9Sided),
            (MaterialShape::Cookie9Sided, MaterialShape::Burst),
        ];
        let (sh_a, sh_b) = step_shapes[self.step];
        let morph_t = 0.5 + 0.5 * (t * 0.7).sin();
        let bg_sh_sz = (w.min(h) * 0.28).clamp(180.0, 340.0);
        scene.shape_morph_rotated(
            w * 0.86 - bg_sh_sz * 0.5 - px * 22.0,
            h * 0.16 - bg_sh_sz * 0.5 - py * 18.0,
            bg_sh_sz,
            bg_sh_sz,
            sh_a,
            sh_b,
            morph_t,
            t * 0.14,
            with_alpha(primary, (if light > 0.5 { 0.08 } else { 0.11 }) * exit_a),
        );
        let bg_sh_sz2 = bg_sh_sz * 0.74;
        scene.shape_morph_rotated(
            w * 0.12 - bg_sh_sz2 * 0.5 + px * 16.0,
            h * 0.82 - bg_sh_sz2 * 0.5 + py * 12.0,
            bg_sh_sz2,
            bg_sh_sz2,
            sh_b,
            sh_a,
            1.0 - morph_t,
            -t * 0.18,
            with_alpha(tertiary, (if light > 0.5 { 0.07 } else { 0.10 }) * exit_a),
        );

        // Luminous drifting orbital particles
        for i in 0..14 {
            let fi = i as f32;
            let px_i = w * (0.08 + 0.84 * (0.5 + 0.5 * (t * (0.12 + fi * 0.017) + fi * 1.9).sin()));
            let py_i = h * (0.10 + 0.80 * (0.5 + 0.5 * (t * (0.15 + fi * 0.013) + fi * 2.7).cos()));
            let sz = 3.0 + (fi % 4.0) * 2.4;
            let pulse = 0.25 + 0.75 * (0.5 + 0.5 * (t * 1.1 + fi).sin());
            let pcol = match i % 3 {
                0 => primary,
                1 => secondary,
                _ => tertiary,
            };
            scene.round_rect(px_i, py_i, sz, sz, sz * 0.5, with_alpha(pcol, 0.28 * pulse * exit_a));
        }

        // Foreground stage transformed with 3D-feel step spring & exit fade
        let s_prog = self.step_anim.value;
        let step_alpha = s_prog.clamp(0.0, 1.0) * exit_a;
        let step_scale = 0.94 + 0.06 * s_prog;
        let slide_x = (1.0 - s_prog) * 76.0 * self.step_dir;
        let mut stage = Scene::new([0.0; 4]);

        let intro_t = (self.intro_started.elapsed().as_secs_f32() / 1.35).clamp(0.0, 1.0);
        let step_elapsed = self.step_started.elapsed().as_secs_f32();
        let rv = move |delay: f32| {
            let u = ((step_elapsed - delay) / 0.62).clamp(0.0, 1.0);
            1.0 - (1.0 - u).powi(5)
        };

        let ctx = PaintCtx {
            w,
            h,
            t,
            px,
            py,
            light,
            primary,
            secondary,
            tertiary,
            primary_c,
            on_primary,
            on_primary_c,
            error,
            ink,
            dim,
            surface_card,
            surface_chip,
            intro_t,
        };

        match self.step {
            0 => self.paint_welcome(&mut stage, &ctx, rv),
            1 => self.paint_health(&mut stage, &ctx, rv),
            2 => self.paint_wallpapers(&mut stage, &ctx, rv),
            3 => self.paint_matugen(&mut stage, &ctx, rv),
            4 => self.paint_shell_layout(&mut stage, &ctx, rv),
            5 => self.paint_kitwm(&mut stage, &ctx, rv),
            6 => self.paint_typography(&mut stage, &ctx, rv),
            _ => self.paint_finale(&mut stage, &ctx, rv),
        }

        scene.append_scaled_transformed(
            &stage,
            (slide_x, 0.0),
            step_scale,
            (w * 0.5, h * 0.5),
            step_alpha,
        );

        // Top progress pill dots (clickable)
        if self.step > 0 {
            let gap = 8.0;
            let total_w: f32 = self.dot_widths.iter().map(|d| d.value).sum::<f32>()
                + gap * (STEP_COUNT as f32 - 1.0);
            let mut dx = w * 0.5 - total_w * 0.5;
            let dy = 28.0;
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
                    with_alpha(ink, 0.16)
                };
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, 4.0, with_alpha(col, col[3] * exit_a));
                self.regions.push((
                    Rect::new(rect.x - 4.0, rect.y - 10.0, rect.w + 8.0, 28.0),
                    OnboardingHit::StepDot(i),
                ));
                dx += dw + gap;
            }
        }

        // Bottom persistent navigation chrome
        self.paint_footer(&mut scene, &ctx, exit_a);

        // Transient status toast
        if let Some((msg, at)) = &self.status_toast {
            let age = at.elapsed().as_secs_f32();
            let ta = (age / 0.18).min(1.0) * ((3.0 - age) / 0.35).clamp(0.0, 1.0) * exit_a;
            if ta > 0.01 {
                let tw = (glint::desktop_widgets::text_width(msg, 13.0, 560) + 34.0).clamp(160.0, 440.0);
                let tx = w * 0.5 - tw * 0.5;
                let ty = h - 108.0 - (1.0 - ta) * 8.0;
                scene.round_rect(tx, ty, tw, 36.0, 18.0, with_alpha(surface_card, 0.96 * ta));
                scene.text_anchored(
                    tx + tw * 0.5,
                    ty + 18.0 - 6.0,
                    msg,
                    13.0,
                    560,
                    with_alpha(ink, ta),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }

        // Click ripples
        for (hit, (rx, ry), tween) in &self.ripples {
            if let Some((rect, _)) = self.regions.iter().find(|(_, h)| h == hit) {
                let (grow, fade) = tween.progress();
                let r = grow * rect.w.max(rect.h) * 0.75;
                let a = (1.0 - fade) * 0.22 * exit_a;
                if a > 0.005 {
                    scene.round_rect(rx - r, ry - r, r * 2.0, r * 2.0, r, with_alpha(on_primary, a));
                }
            }
        }

        scene
    }

    fn paint_welcome(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let cy = ctx.h * 0.42;

        // Expressive morphing crest + orbiting rings
        let e0 = rv(0.0);
        let crest_sz = 136.0 * (0.68 + 0.32 * e0);
        let halo_pulse = 1.0 + 0.09 * (ctx.t * 1.9).sin();
        scene.soft_shadow_round_rect(
            cx - crest_sz * 0.72 * halo_pulse,
            cy - 104.0 - crest_sz * 0.72 * halo_pulse,
            crest_sz * 1.44 * halo_pulse,
            crest_sz * 1.44 * halo_pulse,
            crest_sz * 0.72 * halo_pulse,
            64.0,
            with_alpha(ctx.primary, 0.28 * e0),
        );
        let r_outer = crest_sz * 0.78;
        scene.ring_arc(
            cx - r_outer,
            cy - 104.0 - r_outer,
            r_outer * 2.0,
            r_outer * 2.0,
            2.2,
            ctx.t * 0.65,
            2.3,
            with_alpha(ctx.primary, 0.42 * e0),
        );
        let r_outer2 = crest_sz * 0.92;
        scene.ring_arc(
            cx - r_outer2,
            cy - 104.0 - r_outer2,
            r_outer2 * 2.0,
            r_outer2 * 2.0,
            1.6,
            -ctx.t * 0.45 + 1.0,
            1.9,
            with_alpha(ctx.tertiary, 0.35 * e0),
        );
        scene.shape_morph_rotated(
            cx - crest_sz * 0.5,
            cy - 104.0 - crest_sz * 0.5,
            crest_sz,
            crest_sz,
            MaterialShape::Cookie12Sided,
            MaterialShape::SoftBurst,
            0.5 + 0.5 * (ctx.t * 0.9).sin(),
            ctx.t * 0.22,
            with_alpha(ctx.primary_c, 0.92 * e0),
        );
        let mark_tint = [
            (ctx.on_primary_c[0] * 255.0).round() as u8,
            (ctx.on_primary_c[1] * 255.0).round() as u8,
            (ctx.on_primary_c[2] * 255.0).round() as u8,
        ];
        scene.mark(cx - 32.0, cy - 104.0 - 32.0, 64.0, Some(mark_tint), e0);

        // Monumental staggered display headline
        let e1 = rv(0.14);
        let headline_size = (ctx.w * 0.058).clamp(48.0, 80.0);
        scene.text_anchored(
            cx,
            cy + 4.0 + (1.0 - e1) * 28.0,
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
            cy + headline_size + 14.0 + (1.0 - e2) * 18.0,
            "Your desktop, tuned the way you think.",
            20.0,
            420,
            with_alpha(ctx.dim, e2),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        // Signature lively animated CTA button: "Start setting up Bwliss"
        let e3 = rv(0.42);
        let btn_w = 296.0 + self.cta_hover.value * 14.0 - self.cta_press.value * 10.0;
        let btn_h = 62.0 + self.cta_hover.value * 4.0 - self.cta_press.value * 4.0;
        let btn_r = (btn_h * 0.5) * (1.0 - 0.28 * self.cta_press.value) + 12.0 * self.cta_press.value;
        let bx = cx - btn_w * 0.5 + self.cta_mag_x.value;
        let by = ctx.h * 0.65 - btn_h * 0.5 + (1.0 - e3) * 24.0 + self.cta_mag_y.value;
        let btn_rect = Rect::new(bx, by, btn_w, btn_h);

        let pulse = 0.5 + 0.5 * (ctx.t * 2.8).sin();
        scene.soft_shadow_round_rect(
            bx - 12.0,
            by - 8.0,
            btn_w + 24.0,
            btn_h + 18.0,
            btn_r + 10.0,
            32.0,
            with_alpha(ctx.primary, (0.28 + 0.16 * pulse + 0.18 * self.cta_hover.value) * e3),
        );
        scene.round_rect(bx, by, btn_w, btn_h, btn_r, with_alpha(ctx.primary, e3));
        // Travelling shimmer sheen across the pill
        let sweep = ((ctx.t * 0.52) % 1.65) - 0.32;
        if sweep > 0.0 && sweep < 1.0 {
            let sx = bx + sweep * (btn_w - 64.0);
            let sa = (1.0 - (sweep - 0.5).abs() * 2.0).max(0.0) * 0.24 * e3;
            scene.round_rect(sx, by + 4.0, 64.0, btn_h - 8.0, (btn_h - 8.0) * 0.5, with_alpha([1.0, 1.0, 1.0, 1.0], sa));
        }
        if self.cta_hover.value > 0.01 {
            scene.round_rect(bx, by, btn_w, btn_h, btn_r, with_alpha(ctx.on_primary, 0.08 * self.cta_hover.value));
        }
        scene.text_anchored(
            btn_rect.cx() - 10.0,
            btn_rect.cy() - 8.0,
            "Start setting up Bwliss",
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
        let card_w = (ctx.w - 140.0).clamp(560.0, 820.0);
        let x = cx - card_w * 0.5;

        let e0 = rv(0.0);
        scene.text_anchored(
            cx,
            70.0 + (1.0 - e0) * 16.0,
            "System health check",
            40.0,
            700,
            with_alpha(ctx.ink, e0),
            FontFamily::Display,
            TextAnchor::Center,
        );
        scene.text_anchored(
            cx,
            122.0 + (1.0 - e0) * 12.0,
            format!("{ok} passing · {warn} warnings · {fail} failing"),
            15.0,
            450,
            with_alpha(ctx.dim, e0),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let visible = self.checks.len().min(9);
        let row_h = 52.0;
        let start_y = 166.0;
        for (i, check) in self.checks.iter().take(visible).enumerate() {
            let er = rv(0.06 + i as f32 * 0.045);
            let ry = start_y + i as f32 * (row_h + 6.0) + (1.0 - er) * 18.0;
            let tr = if i == 0 { 18.0 } else { 6.0 };
            let br = if i + 1 == visible { 18.0 } else { 6.0 };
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
            scene.text(
                x + 48.0,
                ry + 9.0,
                check.title,
                14.0,
                620,
                with_alpha(ctx.ink, er),
                FontFamily::Sans,
            );
            scene.text(
                x + 48.0,
                ry + 28.0,
                &check.detail,
                12.0,
                420,
                with_alpha(ctx.dim, er),
                FontFamily::Sans,
            );
            if let Some(fix) = check.fix {
                let btn = Rect::new(x + card_w - 134.0, ry + 11.0, 118.0, 30.0);
                scene.round_rect(btn.x, btn.y, btn.w, btn.h, 15.0, with_alpha(ctx.primary_c, er));
                scene.text_anchored(
                    btn.cx(),
                    btn.cy() - 5.5,
                    "Fix",
                    12.5,
                    650,
                    with_alpha(ctx.on_primary_c, er),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                self.regions.push((btn, OnboardingHit::HealthFix(fix)));
            }
        }
    }

    fn paint_wallpapers(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let e0 = rv(0.0);
        scene.text_anchored(
            cx,
            68.0 + (1.0 - e0) * 16.0,
            "Pick a wallpaper",
            40.0,
            700,
            with_alpha(ctx.ink, e0),
            FontFamily::Display,
            TextAnchor::Center,
        );
        scene.text_anchored(
            cx,
            120.0,
            "Your palette generates live from the wallpaper you select.",
            15.0,
            430,
            with_alpha(ctx.dim, e0),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        // Polarity chips
        let modes = [("dark", "Dark"), ("light", "Light"), ("auto", "Auto")];
        let mw = 92.0;
        let mx0 = cx - (modes.len() as f32 * mw + 16.0) * 0.5;
        for (i, (val, label)) in modes.into_iter().enumerate() {
            let r = Rect::new(mx0 + i as f32 * (mw + 8.0), 156.0, mw, 36.0);
            let active = self.draft.color_mode == val;
            scene.round_rect(
                r.x, r.y, r.w, r.h, 18.0,
                if active { ctx.primary } else { ctx.surface_chip },
            );
            scene.text_anchored(
                r.cx(), r.cy() - 6.0, label, 13.0, if active { 650 } else { 500 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, OnboardingHit::ColorMode(val)));
        }

        // 3D perspective wallpaper carousel using libglint's ray-plane Card3dItem shader!
        let card_w = (ctx.w * 0.34).clamp(280.0, 440.0);
        let card_h = card_w * (9.0 / 16.0);
        let center_y = ctx.h * 0.50;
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
            let z = abs_d * 140.0;
            let rot_y = (-d * 0.38).clamp(-0.9, 0.9) - ctx.px * 0.08;
            let rot_x = -ctx.py * 0.06;
            let alpha = (1.0 - abs_d * 0.28).clamp(0.0, 1.0) * e0;
            let blur = (abs_d * 3.5).min(8.0);
            let card_cx = cx + offset_x;
            let item = &self.wallpapers[i];
            if let Some(asset) = item.asset.clone() {
                scene.card3d(Card3dItem {
                    center: [card_cx, center_y, z],
                    size: [card_w, card_h],
                    camera: [cx, center_y],
                    focal: 1100.0,
                    rot_x,
                    rot_y,
                    radius: 22.0,
                    asset,
                    crop: None,
                    alpha,
                    blur,
                    dim_near: 0.0,
                    dim_far: (abs_d * 0.26).clamp(0.0, 0.65),
                    grad_dir: if d < -0.1 { -1.0 } else if d > 0.1 { 1.0 } else { 0.0 },
                    desat: (abs_d * 0.25).clamp(0.0, 0.6),
                    sheen: (1.0 - abs_d * 0.3).max(0.0) * 0.4,
                    shadow_alpha: 0.36 * alpha,
                    shadow_blur: 28.0,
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
            let hit_w = card_w * (1.0 - abs_d * 0.16).max(0.5);
            let hit_h = card_h * (1.0 - abs_d * 0.16).max(0.5);
            self.regions.push((
                Rect::new(card_cx - hit_w * 0.5, center_y - hit_h * 0.5, hit_w, hit_h),
                OnboardingHit::SelectWallpaper(i),
            ));
        }

        if let Some(current) = self.wallpapers.get(self.wallpaper_idx) {
            scene.text_anchored(
                cx,
                center_y + card_h * 0.5 + 24.0,
                &current.label,
                16.0,
                620,
                ctx.ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }

        let folder_btn = Rect::new(cx - 108.0, center_y + card_h * 0.5 + 56.0, 216.0, 36.0);
        scene.round_rect(folder_btn.x, folder_btn.y, folder_btn.w, folder_btn.h, 18.0, ctx.surface_chip);
        scene.text_anchored(
            folder_btn.cx(),
            folder_btn.cy() - 5.5,
            "Choose wallpaper folder",
            12.5,
            560,
            ctx.ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        self.regions.push((folder_btn, OnboardingHit::ChooseWallpaperFolder));
    }

    fn paint_matugen(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 160.0).clamp(540.0, 780.0);
        let x = cx - card_w * 0.5;
        let e0 = rv(0.0);

        scene.text_anchored(
            cx, 68.0 + (1.0 - e0) * 16.0, "Matugen & glass", 40.0, 700,
            with_alpha(ctx.ink, e0), FontFamily::Display, TextAnchor::Center,
        );
        scene.text_anchored(
            cx, 120.0, "Installs Bwliss and KitWM templates only; your existing templates stay untouched.",
            14.5, 430, with_alpha(ctx.dim, e0), FontFamily::Sans, TextAnchor::Center,
        );

        // Live palette strip
        let sw_cols = [ctx.primary, ctx.secondary, ctx.tertiary, ctx.primary_c, ctx.surface_card];
        let gap = 10.0;
        let sw_w = (card_w - gap * (sw_cols.len() as f32 - 1.0)) / sw_cols.len() as f32;
        for (i, c) in sw_cols.iter().enumerate() {
            scene.round_rect(x + i as f32 * (sw_w + gap), 162.0, sw_w, 48.0, 14.0, *c);
        }

        // Scheme 3x3 grid
        let cols = 3;
        let cg = 10.0;
        let cw = (card_w - cg * (cols as f32 - 1.0)) / cols as f32;
        for (i, &(val, label)) in MATUGEN_SCHEMES.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = Rect::new(x + col as f32 * (cw + cg), 236.0 + row as f32 * 52.0, cw, 42.0);
            let active = self.draft.matugen_scheme == val;
            scene.round_rect(
                r.x, r.y, r.w, r.h, if active { 21.0 } else { 12.0 },
                if active { ctx.primary } else { ctx.surface_chip },
            );
            scene.text_anchored(
                r.cx(), r.cy() - 6.0, label, 13.5, if active { 650 } else { 500 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, OnboardingHit::MatugenScheme(val)));
        }

        // Contrast & glass rows
        let row_y = 414.0;
        scene.text(x, row_y + 8.0, "Contrast", 14.0, 600, ctx.ink, FontFamily::Sans);
        let con_opts = [(-4, "-0.4"), (0, "0.0"), (3, "0.3"), (6, "0.6"), (10, "1.0")];
        for (i, &(val, label)) in con_opts.iter().enumerate() {
            let r = Rect::new(x + card_w - (5 - i) as f32 * 64.0 + 6.0, row_y, 58.0, 34.0);
            let active = ((self.draft.matugen_contrast * 10.0).round() as i32) == val;
            scene.round_rect(r.x, r.y, r.w, r.h, 17.0, if active { ctx.primary_c } else { ctx.surface_chip });
            scene.text_anchored(
                r.cx(), r.cy() - 6.0, label, 12.5, if active { 650 } else { 500 },
                if active { ctx.on_primary_c } else { ctx.ink }, FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, OnboardingHit::MatugenContrast(val)));
        }

        let gy = 468.0;
        scene.text(x, gy + 8.0, "Glass depth", 14.0, 600, ctx.ink, FontFamily::Sans);
        let g_opts = [(15, "Low"), (40, "Medium"), (65, "Heavy"), (90, "Full")];
        for (i, &(pct, label)) in g_opts.iter().enumerate() {
            let r = Rect::new(x + card_w - (4 - i) as f32 * 86.0 + 6.0, gy, 80.0, 34.0);
            let active = ((self.draft.glass_amount * 100.0).round() as i32 - pct).abs() < 8;
            scene.round_rect(r.x, r.y, r.w, r.h, 17.0, if active { ctx.primary_c } else { ctx.surface_chip });
            scene.text_anchored(
                r.cx(), r.cy() - 6.0, label, 12.5, if active { 650 } else { 500 },
                if active { ctx.on_primary_c } else { ctx.ink }, FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, OnboardingHit::GlassLevel(pct)));
        }

        let tpl_btn = Rect::new(cx - 148.0, 534.0, 296.0, 42.0);
        scene.round_rect(
            tpl_btn.x, tpl_btn.y, tpl_btn.w, tpl_btn.h, 21.0,
            if self.matugen_ready { ctx.surface_chip } else { ctx.primary },
        );
        scene.text_anchored(
            tpl_btn.cx(), tpl_btn.cy() - 6.0,
            if self.matugen_ready { "Matugen templates installed" } else { "Install Bwliss & KitWM templates" },
            13.5, 620,
            if self.matugen_ready { ctx.ink } else { ctx.on_primary },
            FontFamily::Sans, TextAnchor::Center,
        );
        self.regions.push((tpl_btn, OnboardingHit::InstallMatugenTemplates));
    }

    fn paint_shell_layout(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(620.0, 860.0);
        let x = cx - card_w * 0.5;
        let e0 = rv(0.0);

        scene.text_anchored(
            cx, 66.0 + (1.0 - e0) * 16.0, "Shell layout", 40.0, 700,
            with_alpha(ctx.ink, e0), FontFamily::Display, TextAnchor::Center,
        );

        // Live miniature desktop stage
        let mw = 360.0;
        let mh = 202.0;
        let mx = cx - mw * 0.5;
        let my = 128.0;
        scene.soft_shadow_round_rect(mx, my + 8.0, mw, mh, 20.0, 32.0, with_alpha(ctx.primary, 0.22));
        scene.round_rect(mx, my, mw, mh, 20.0, ctx.surface_card);
        let bar_y = if self.draft.bar_position == "bottom" { my + mh - 24.0 } else { my + 8.0 };
        let bar_pad = if self.draft.bar_style == "full" { 0.0 } else { 14.0 };
        scene.round_rect(mx + bar_pad, bar_y, mw - bar_pad * 2.0, 16.0, if self.draft.bar_style == "full" { 0.0 } else { 8.0 }, ctx.primary);
        let dock_w = if self.draft.dock_style == "split" { 130.0 } else { 112.0 };
        let dock_y = if self.draft.bar_position == "bottom" { my + 12.0 } else { my + mh - 28.0 };
        scene.round_rect(mx + (mw - dock_w) * 0.5, dock_y, dock_w, 20.0, 10.0, ctx.primary_c);
        // OSD preview indicator
        let (ox, oy) = match self.draft.osd_position.as_str() {
            "top_left" => (mx + 14.0, my + 32.0),
            "top_center" => (mx + mw * 0.5 - 32.0, my + 32.0),
            "top_right" => (mx + mw - 78.0, my + 32.0),
            "bottom_left" => (mx + 14.0, my + mh - 54.0),
            "bottom_right" => (mx + mw - 78.0, my + mh - 54.0),
            _ => (mx + mw * 0.5 - 32.0, my + mh - 54.0),
        };
        scene.round_rect(ox, oy, 64.0, 16.0, if self.draft.osd_style == "notch" { 4.0 } else { 8.0 }, ctx.tertiary);

        let y0 = 360.0;
        self.paint_choice_row(scene, ctx, x, y0, card_w, "Bar style", &[("island", "Island"), ("full", "Full"), ("notch", "Notch")], &self.draft.bar_style.clone(), OnboardingHit::BarStyle);
        self.paint_choice_row(scene, ctx, x, y0 + 50.0, card_w, "Bar position", &[("top", "Top"), ("bottom", "Bottom")], &self.draft.bar_position.clone(), OnboardingHit::BarPosition);
        self.paint_choice_row(scene, ctx, x, y0 + 100.0, card_w, "Dock style", &[("island", "Island"), ("notch", "Notch"), ("split", "Split")], &self.draft.dock_style.clone(), OnboardingHit::DockStyle);
        self.paint_choice_row(scene, ctx, x, y0 + 150.0, card_w, "OSD style", &[("notch", "Notch"), ("island", "Island"), ("toast", "Toast")], &self.draft.osd_style.clone(), OnboardingHit::OsdStyle);
        self.paint_choice_row(scene, ctx, x, y0 + 200.0, card_w, "OSD position", &[("top_left", "TL"), ("top_center", "TC"), ("top_right", "TR"), ("bottom_left", "BL"), ("bottom_center", "BC"), ("bottom_right", "BR")], &self.draft.osd_position.clone(), OnboardingHit::OsdPosition);
    }

    fn paint_kitwm(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(600.0, 820.0);
        let x = cx - card_w * 0.5;
        let e0 = rv(0.0);
        scene.text_anchored(
            cx, 72.0 + (1.0 - e0) * 16.0, "KitWM & motion", 40.0, 700,
            with_alpha(ctx.ink, e0), FontFamily::Display, TextAnchor::Center,
        );
        scene.text_anchored(
            cx, 126.0, "Tune tiling geometry, workspace transitions, and genie speed.",
            15.0, 430, with_alpha(ctx.dim, e0), FontFamily::Sans, TextAnchor::Center,
        );
        let y0 = 192.0;
        self.paint_choice_row(scene, ctx, x, y0, card_w, "Window layout", &[("grid", "Grid"), ("dwindle", "Dwindle"), ("master", "Master"), ("scroller", "Scroller"), ("floating", "Float")], &self.draft.window_layout.clone(), OnboardingHit::WindowLayout);
        self.paint_choice_row(scene, ctx, x, y0 + 58.0, card_w, "Workspace transition", &[("slidefade", "Slide fade"), ("slide", "Slide"), ("fade", "Fade"), ("none", "None")], &self.draft.workspace_transition.clone(), OnboardingHit::WorkspaceTransition);
        let gap_label = (self.draft.window_gaps_in.round() as i32).to_string();
        self.paint_int_row(scene, ctx, x, y0 + 116.0, card_w, "Window gaps", &[(6, "6 px"), (12, "12 px"), (20, "20 px")], self.draft.window_gaps_in.round() as i32, OnboardingHit::GapsPreset);
        self.paint_int_row(scene, ctx, x, y0 + 174.0, card_w, "Corner radius", &[(8, "8 px"), (16, "16 px"), (20, "20 px"), (26, "26 px")], self.draft.window_rounding.round() as i32, OnboardingHit::RoundingPreset);
        self.paint_int_row(scene, ctx, x, y0 + 232.0, card_w, "Motion pace", &[(35, "Snappy"), (50, "Calm"), (100, "Standard")], (self.draft.motion_scale * 100.0).round() as i32, OnboardingHit::MotionPace);
        let _ = gap_label;
        let genie_r = Rect::new(x + card_w - 130.0, y0 + 294.0, 130.0, 36.0);
        scene.text(x, y0 + 302.0, "Genie minimize animation", 14.5, 580, ctx.ink, FontFamily::Sans);
        scene.round_rect(genie_r.x, genie_r.y, genie_r.w, genie_r.h, 18.0, if self.draft.genie_enabled { ctx.primary } else { ctx.surface_chip });
        scene.text_anchored(
            genie_r.cx(), genie_r.cy() - 6.0,
            if self.draft.genie_enabled { "On (420 ms)" } else { "Off" },
            13.0, 620,
            if self.draft.genie_enabled { ctx.on_primary } else { ctx.ink },
            FontFamily::Sans, TextAnchor::Center,
        );
        self.regions.push((genie_r, OnboardingHit::GenieToggle));
    }

    fn paint_typography(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let card_w = (ctx.w - 140.0).clamp(560.0, 780.0);
        let x = cx - card_w * 0.5;
        let e0 = rv(0.0);
        scene.text_anchored(
            cx, 72.0 + (1.0 - e0) * 16.0, "Scale & locale", 40.0, 700,
            with_alpha(ctx.ink, e0), FontFamily::Display, TextAnchor::Center,
        );
        scene.round_rect(x, 148.0, card_w, 128.0, 22.0, ctx.surface_card);
        scene.text(x + 28.0, 174.0, "Allo Variable & Figtree", 28.0, 700, ctx.ink, FontFamily::Display);
        scene.text(x + 28.0, 222.0, "Crisp display headings paired with readable document copy across every Bwliss surface.", 14.5, 420, ctx.dim, FontFamily::Sans);
        self.paint_int_row(scene, ctx, x, 314.0, card_w, "Interface scale", &[(85, "0.85x"), (100, "1.0x"), (115, "1.15x"), (125, "1.25x")], (self.draft.ui_scale * 100.0).round() as i32, OnboardingHit::UiScalePreset);
        let clock_r = Rect::new(x + card_w - 120.0, 382.0, 120.0, 36.0);
        scene.text(x, 390.0, "24-hour clock", 14.5, 580, ctx.ink, FontFamily::Sans);
        scene.round_rect(clock_r.x, clock_r.y, clock_r.w, clock_r.h, 18.0, if self.draft.clock_24h { ctx.primary } else { ctx.surface_chip });
        scene.text_anchored(
            clock_r.cx(), clock_r.cy() - 6.0,
            if self.draft.clock_24h { "24-hour" } else { "12-hour" },
            13.0, 620, if self.draft.clock_24h { ctx.on_primary } else { ctx.ink },
            FontFamily::Sans, TextAnchor::Center,
        );
        self.regions.push((clock_r, OnboardingHit::Clock24h));
        self.paint_choice_row(scene, ctx, x, 446.0, card_w, "Units", &[("metric", "Metric"), ("imperial", "Imperial")], &self.draft.units.clone(), OnboardingHit::Units);
    }

    fn paint_finale(&mut self, scene: &mut Scene, ctx: &PaintCtx, rv: impl Fn(f32) -> f32) {
        let cx = ctx.w * 0.5;
        let cy = ctx.h * 0.36;
        let e0 = rv(0.0);
        let sz = 116.0 * (0.7 + 0.3 * e0);
        scene.soft_shadow_round_rect(cx - sz * 0.7, cy - sz * 0.7, sz * 1.4, sz * 1.4, sz * 0.7, 56.0, with_alpha(ctx.primary, 0.32 * e0));
        scene.shape_morph_rotated(
            cx - sz * 0.5, cy - sz * 0.5, sz, sz,
            MaterialShape::Burst, MaterialShape::Cookie9Sided, 0.5 + 0.5 * (ctx.t * 1.1).sin(),
            ctx.t * 0.25, with_alpha(ctx.primary, e0),
        );
        scene.check_mark(cx - 22.0, cy - 22.0, 44.0, 5.0, e0, ctx.on_primary);

        let e1 = rv(0.14);
        scene.text_anchored(
            cx, cy + 92.0 + (1.0 - e1) * 20.0,
            "You're all set up!",
            52.0, 720, with_alpha(ctx.ink, e1), FontFamily::Display, TextAnchor::Center,
        );
        let summary = format!(
            "{} · {} · {} · {} bar · {} dock",
            self.draft.color_mode,
            self.draft.matugen_scheme.trim_start_matches("scheme-"),
            self.draft.window_layout,
            self.draft.bar_style,
            self.draft.dock_style,
        );
        scene.text_anchored(
            cx, cy + 162.0, summary, 15.0, 450, with_alpha(ctx.dim, e1), FontFamily::Sans, TextAnchor::Center,
        );

        // "Don't show this again" checkbox (ON by default)
        let cb_w = 218.0;
        let cb_rect = Rect::new(cx - cb_w * 0.5, ctx.h * 0.62, cb_w, 36.0);
        let box_rect = Rect::new(cb_rect.x + 12.0, cb_rect.cy() - 10.0, 20.0, 20.0);
        if self.draft.dont_show_again {
            scene.round_rect(box_rect.x, box_rect.y, 20.0, 20.0, 6.0, ctx.primary);
            scene.check_mark(box_rect.x + 3.0, box_rect.y + 3.0, 14.0, 2.2, 1.0, ctx.on_primary);
        } else {
            scene.outlined_round_rect(box_rect.x, box_rect.y, 20.0, 20.0, 6.0, 1.8, [0.0; 4], with_alpha(ctx.ink, 0.45));
        }
        scene.text(box_rect.right() + 12.0, cb_rect.cy() - 7.0, "Don't show this again", 14.0, 520, ctx.ink, FontFamily::Sans);
        self.regions.push((cb_rect, OnboardingHit::ToggleDontShowAgain));

        // Enter Bwliss primary CTA
        let btn_w = 248.0 + self.cta_hover.value * 12.0 - self.cta_press.value * 8.0;
        let btn_h = 58.0;
        let bx = cx - btn_w * 0.5 + self.cta_mag_x.value;
        let by = ctx.h * 0.72 - btn_h * 0.5 + self.cta_mag_y.value;
        let btn = Rect::new(bx, by, btn_w, btn_h);
        scene.soft_shadow_round_rect(bx - 8.0, by - 6.0, btn_w + 16.0, btn_h + 14.0, 32.0, 28.0, with_alpha(ctx.primary, 0.34));
        scene.round_rect(bx, by, btn_w, btn_h, btn_h * 0.5, ctx.primary);
        scene.text_anchored(btn.cx(), btn.cy() - 7.0, "Enter Bwliss", 16.5, 660, ctx.on_primary, FontFamily::Sans, TextAnchor::Center);
        self.regions.push((btn, OnboardingHit::Finish));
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
        scene.text(x, y + 8.0, label, 14.5, 580, ctx.ink, FontFamily::Sans);
        let cw = if options.len() > 4 { 48.0 } else { 88.0 };
        let gap = 6.0;
        let total = options.len() as f32 * cw + (options.len() as f32 - 1.0) * gap;
        let mut rx = x + w - total;
        for &(val, opt_label) in options {
            let r = Rect::new(rx, y, cw, 34.0);
            let active = current == val;
            scene.round_rect(r.x, r.y, r.w, r.h, 17.0, if active { ctx.primary } else { ctx.surface_chip });
            scene.text_anchored(
                r.cx(), r.cy() - 5.5, opt_label, 12.5, if active { 650 } else { 500 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, mk_hit(val)));
            rx += cw + gap;
        }
    }

    fn paint_int_row(
        &mut self,
        scene: &mut Scene,
        ctx: &PaintCtx,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        options: &[(i32, &'static str)],
        current: i32,
        mk_hit: fn(i32) -> OnboardingHit,
    ) {
        scene.text(x, y + 8.0, label, 14.5, 580, ctx.ink, FontFamily::Sans);
        let cw = 84.0;
        let gap = 6.0;
        let total = options.len() as f32 * cw + (options.len() as f32 - 1.0) * gap;
        let mut rx = x + w - total;
        for &(val, opt_label) in options {
            let r = Rect::new(rx, y, cw, 34.0);
            let active = current == val;
            scene.round_rect(r.x, r.y, r.w, r.h, 17.0, if active { ctx.primary } else { ctx.surface_chip });
            scene.text_anchored(
                r.cx(), r.cy() - 5.5, opt_label, 12.5, if active { 650 } else { 500 },
                if active { ctx.on_primary } else { ctx.ink },
                FontFamily::Sans, TextAnchor::Center,
            );
            self.regions.push((r, mk_hit(val)));
            rx += cw + gap;
        }
    }

    fn paint_footer(&mut self, scene: &mut Scene, ctx: &PaintCtx, exit_a: f32) {
        let y = ctx.h - 62.0;
        // Small quiet "Just let me in..." skip button centered at the bottom
        let skip_rect = Rect::new(ctx.w * 0.5 - 88.0, y, 176.0, 32.0);
        let skip_hov = self.hover == Some(OnboardingHit::SkipDefaults);
        if skip_hov {
            scene.round_rect(skip_rect.x, skip_rect.y, skip_rect.w, skip_rect.h, 16.0, with_alpha(ctx.ink, 0.08 * exit_a));
        }
        scene.text_anchored(
            skip_rect.cx(),
            skip_rect.cy() - 5.5,
            "Just let me in...",
            13.0,
            480,
            with_alpha(ctx.dim, (if skip_hov { 1.0 } else { 0.78 }) * exit_a),
            FontFamily::Sans,
            TextAnchor::Center,
        );
        self.regions.push((skip_rect, OnboardingHit::SkipDefaults));

        if self.step > 0 {
            let back = Rect::new(40.0, y - 4.0, 96.0, 38.0);
            scene.round_rect(back.x, back.y, back.w, back.h, 19.0, with_alpha(ctx.surface_chip, exit_a));
            scene.text_anchored(back.cx(), back.cy() - 6.0, "Back", 13.5, 580, with_alpha(ctx.ink, exit_a), FontFamily::Sans, TextAnchor::Center);
            self.regions.push((back, OnboardingHit::Back));
        }
        if self.step > 0 && self.step < STEP_COUNT - 1 {
            let next = Rect::new(ctx.w - 156.0, y - 4.0, 116.0, 38.0);
            scene.round_rect(next.x, next.y, next.w, next.h, 19.0, with_alpha(ctx.primary, exit_a));
            scene.text_anchored(next.cx(), next.cy() - 6.0, "Continue", 13.5, 640, with_alpha(ctx.on_primary, exit_a), FontFamily::Sans, TextAnchor::Center);
            self.regions.push((next, OnboardingHit::Next));
        }
    }
}

struct PaintCtx {
    w: f32,
    h: f32,
    t: f32,
    px: f32,
    py: f32,
    light: f32,
    primary: Rgba,
    secondary: Rgba,
    tertiary: Rgba,
    primary_c: Rgba,
    on_primary: Rgba,
    on_primary_c: Rgba,
    error: Rgba,
    ink: Rgba,
    dim: Rgba,
    surface_card: Rgba,
    surface_chip: Rgba,
    intro_t: f32,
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
    fn onboarding_defaults_and_dont_show_again_on_by_default() {
        let extra = serde_json::Map::new();
        let st = OnboardingState::new(&extra, Vec::new());
        assert!(st.draft.dont_show_again);
        assert_eq!(st.step, 0);
    }

    #[test]
    fn onboarding_builds_all_steps_without_panic() {
        let extra = serde_json::Map::new();
        let theme = ThemePalette::default();
        let mut st = OnboardingState::new(&extra, Vec::new());
        for s in 0..STEP_COUNT {
            st.set_step(s);
            let _ = st.tick(Some(0.016));
            let scene = st.build_scene(&theme, 1280.0, 800.0);
            assert!(!scene.rects.is_empty() || !scene.shapes.is_empty());
        }
    }
}
