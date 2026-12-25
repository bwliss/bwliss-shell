// SPDX-License-Identifier: LicenseRef-Unknown
//! Startup loading layer: a full-screen dim + blur wash with the
//! "Loading Bwliss..." title and Lucid's morphing loading indicator,
//! shown while the shell builds its first frame. The phase machine is
//! driven purely by wall-clock stamps, so the enter/hold/exit always
//! play in full no matter how fast (or slow) startup happens to be.

use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;
use glint::motion::{self, MotionRole, MotionScheme, SpringSpec};

use crate::render::paint::cubic_bezier_ease;
use crate::render::{with_alpha, Rgba, Scene};

pub const LOADING_ENTER_MS: f32 = 450.0;
pub const LOADING_EXIT_MS: f32 = 420.0;
/// Brief opaque-black stillness between loading fade-out and desktop reveal.
pub const LOADING_BLACK_HOLD_MS: f32 = 90.0;
/// Unhurried 3D multi-plane reveal from black driven by time-dilated Material
/// 3 Expressive springs (damping strictly in `SlowSpatial..=FastSpatial`,
/// critically damped `SlowEffects` for opacity, focus blur and lift shadow).
pub const LOADING_BAKE_MS: f32 = 1850.0;
/// Quick crossfade from the baked reveal into the real desktop.
pub const LOADING_DESKTOP_FADE_MS: f32 = 166.0;
/// Simulated spring seconds mapped onto `LOADING_BAKE_MS`.
const REVEAL_SPRING_SECS: f32 = 1.95;
/// Damping-ratio steps loosened off every reveal spatial spring (M3
/// Expressive tokens sit at 0.6..=0.8; this moves them ~5 points softer
/// while never passing `FastSpatial - one step`, so the reveal keeps its
/// unhurried character with a slightly deeper swing past rest.
const REVEAL_SPRING_SOFTNESS: f32 = 0.05;
/// Shared camera focal distance in logical dp for calm architectural depth.
pub const REVEAL_FOCAL_DP: f32 = 1400.0;

/// Interpolates between M3 Expressive `SlowSpatial` and `FastSpatial` and
/// dilates time uniformly by `pace`, keeping exact M3 Expressive damping ratio
/// and curve shape while slowing the settle to an unhurried reveal pace.
/// `REVEAL_SPRING_SOFTNESS` then loosens the ratio a fixed step below the
/// token blend: at full token damping the reveal read as stiff — this lets
/// every layer swing a touch past rest without turning the boot bouncy.
fn expressive_spatial(mix_fast: f32, pace: f32) -> SpringSpec {
    let slow = motion::spec(MotionScheme::Expressive, MotionRole::SlowSpatial);
    let fast = motion::spec(MotionScheme::Expressive, MotionRole::FastSpatial);
    let t = clamp01(mix_fast);
    let base_k = slow.stiffness + (fast.stiffness - slow.stiffness) * t;
    SpringSpec {
        damping: (slow.damping + (fast.damping - slow.damping) * t - REVEAL_SPRING_SOFTNESS)
            .max(fast.damping - 2.0 * REVEAL_SPRING_SOFTNESS),
        stiffness: base_k * pace * pace,
    }
}

/// Evaluates normalized reveal progress `(bake_t, bake_done)` from monotonic
/// sub-millisecond elapsed seconds since capture finished.
pub fn reveal_progress_at(elapsed_secs: f32, look: &LookConfig) -> (f32, bool) {
    let hold_secs = (look.ms(LOADING_BLACK_HOLD_MS).max(0.0)) / 1000.0;
    let dur_secs = (look.ms(LOADING_BAKE_MS).max(1.0)) / 1000.0;
    let active = (elapsed_secs - hold_secs).max(0.0);
    let t = clamp01(active / dur_secs);
    (t, t >= 1.0)
}
/// Evaluates the reveal-overlay opacity and completion for the quick
/// crossfade into the real desktop after the bake finishes.
pub fn reveal_fade_at(elapsed_secs: f32, look: &LookConfig) -> (f32, bool) {
    let hold_secs = (look.ms(LOADING_BLACK_HOLD_MS).max(0.0)) / 1000.0;
    let bake_secs = (look.ms(LOADING_BAKE_MS).max(1.0)) / 1000.0;
    let fade_secs = (look.ms(LOADING_DESKTOP_FADE_MS).max(1.0)) / 1000.0;
    let active = (elapsed_secs - hold_secs).max(0.0);
    let t = clamp01((active - bake_secs) / fade_secs);
    (1.0 - smoothstep(t), t >= 1.0)
}

/// Brief minimum hold after entrance before exit may start once ready.
pub const LOADING_MIN_HOLD_MS: f32 = 350.0;
pub const LOADING_WORD_STAGGER_MS: f32 = 120.0;
pub const LOADING_WORD_MS: f32 = 380.0;
pub const LOADING_INDICATOR_STEP_MS: f32 = glint::loading::STEP_MS;

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn smoothstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * (3.0 - 2.0 * c)
}

/// Quintic smootherstep (C2 continuous) so the final settle tail introduces
/// zero velocity or acceleration kink on handoff.
fn smootherstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * c * (c * (6.0 * c - 15.0) + 10.0)
}

fn back_out(t: f32) -> f32 {
    let c1 = 1.70158f32;
    let c3 = c1 + 1.0;
    let u = clamp01(t) - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingWordFrame {
    /// Raw 0..1 progress of this word's entrance (before easing).
    pub u_raw: f32,
    pub opacity: f32,
    pub y_off: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingFrame {
    pub dim: f32,
    pub words: [LoadingWordFrame; 2],
    /// Loading-indicator morph time, in 650ms steps.
    pub indicator_t: f32,
    pub indicator_scale: f32,
    pub indicator_alpha: f32,
    pub done: bool,
    /// 0..1 progress of the post-exit bake zoom-out (0 before the
    /// bake starts; the caller stamps `mark_bake_started` once the
    /// desktop snapshot exists).
    pub bake_t: f32,
    pub bake_done: bool,
}

/// Startup phase state. `started_ms` stamps when the loading surface is
/// created; `ready_ms` stamps when the first bar frame has presented
/// and the startup prefetch (apps, wallpapers, clipboard, network
/// lists) has drained — or the safety cap elapsed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingState {
    pub started_ms: Option<u64>,
    pub ready_ms: Option<u64>,
    pub bake_started_ms: Option<u64>,
}

impl Default for LoadingState {
    fn default() -> Self {
        Self {
            started_ms: None,
            ready_ms: None,
            bake_started_ms: None,
        }
    }
}

impl LoadingState {
    pub fn new(started_ms: u64) -> Self {
        Self {
            started_ms: Some(started_ms),
            ready_ms: None,
            bake_started_ms: None,
        }
    }

    pub fn mark_ready(&mut self, now_ms: u64) {
        if self.ready_ms.is_none() {
            self.ready_ms = Some(now_ms);
        }
    }

    /// Stamps the start of the bake zoom-out (called by the shell
    /// once the desktop snapshot has been captured).
    pub fn mark_bake_started(&mut self, now_ms: u64) {
        if self.bake_started_ms.is_none() {
            self.bake_started_ms = Some(now_ms);
        }
    }

    /// Exit cannot start before the enter finished plus the minimum
    /// hold, even when the shell was ready instantly.
    pub fn exit_start_ms(&self, look: &LookConfig) -> Option<u64> {
        let started = self.started_ms?;
        let ready = self.ready_ms?;
        let earliest =
            started + look.ms(LOADING_ENTER_MS) as u64 + look.ms(LOADING_MIN_HOLD_MS) as u64;
        Some(ready.max(earliest))
    }

    pub fn frame_at(&self, now_ms: u64, look: &LookConfig) -> LoadingFrame {
        let started = self.started_ms.unwrap_or(now_ms);
        let elapsed = now_ms.saturating_sub(started) as f32;
        let enter_dur = look.ms(LOADING_ENTER_MS).max(1.0);
        let exit_dur = look.ms(LOADING_EXIT_MS).max(1.0);
        let enter_t = clamp01(elapsed / enter_dur);
        let exit_t = self.exit_start_ms(look).map_or(0.0, |exit_start| {
            clamp01(now_ms.saturating_sub(exit_start) as f32 / exit_dur)
        });
        let done = self.ready_ms.is_some() && exit_t >= 1.0;
        let black_hold = look.ms(LOADING_BLACK_HOLD_MS).max(0.0);
        let bake_t = self.bake_started_ms.map_or(0.0, |bake_start| {
            let elapsed_bake = (now_ms.saturating_sub(bake_start) as f32 - black_hold).max(0.0);
            clamp01(elapsed_bake / look.ms(LOADING_BAKE_MS).max(1.0))
        });
        let bake_done = self.bake_started_ms.is_some() && bake_t >= 1.0;

        let dim_in = cubic_bezier_ease(enter_t, 0.05, 0.7, 0.1, 1.0);
        let dim = dim_in * (1.0 - smoothstep(exit_t));

        let mut words = [LoadingWordFrame {
            u_raw: 0.0,
            opacity: 0.0,
            y_off: 0.0,
            scale: 1.0,
        }; 2];
        for (index, word) in words.iter_mut().enumerate() {
            let delay = look.ms(LOADING_WORD_STAGGER_MS * index as f32);
            let u_raw = clamp01((elapsed - delay) / look.ms(LOADING_WORD_MS).max(1.0));
            let eased = back_out(u_raw);
            // Exit runs the stagger in reverse order.
            let exit_delay = look.ms(LOADING_WORD_STAGGER_MS * (1 - index) as f32);
            let exit_elapsed = self.exit_start_ms(look).map_or(0.0, |exit_start| {
                now_ms.saturating_sub(exit_start + exit_delay as u64) as f32
            });
            let exit_u = clamp01(exit_elapsed / look.ms(300.0).max(1.0));
            let exit_ease = cubic_bezier_ease(exit_u, 0.3, 0.0, 0.8, 0.15);
            *word = LoadingWordFrame {
                u_raw,
                opacity: smoothstep(u_raw) * (1.0 - exit_ease),
                y_off: look.dp(14.0) * (1.0 - eased) - look.dp(10.0) * exit_ease,
                scale: (0.9 + 0.1 * eased) * (1.0 - 0.08 * exit_ease),
            };
        }

        let indicator_t = elapsed / look.ms(LOADING_INDICATOR_STEP_MS).max(1.0);
        let indicator_scale = (0.85 + 0.15 * back_out(enter_t)) * (1.0 - 0.15 * smoothstep(exit_t));
        let indicator_alpha = dim_in * (1.0 - smoothstep(exit_t));

        LoadingFrame {
            dim,
            words,
            indicator_t,
            indicator_scale,
            indicator_alpha,
            done,
            bake_t,
            bake_done,
        }
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

/// Per-layer 3D reveal transform computed from `glint::motion::SpringSpec`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealMotionLayer {
    pub z_dp: f32,
    pub rot_x: f32,
    pub rot_y: f32,
    pub y_offset_dp: f32,
    pub alpha: f32,
    pub focus_blur_dp: f32,
    pub sheen: f32,
}

impl RevealMotionLayer {
    /// Apparent scale factor at the layer pivot (`focal / (focal + z)`).
    #[cfg(test)]
    pub fn pivot_scale(self, focal_dp: f32) -> f32 {
        focal_dp / (focal_dp + self.z_dp).max(100.0)
    }
}

/// Complete 3D multi-plane desktop reveal pose at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealMotionFrame {
    pub focal_dp: f32,
    pub wall: RevealMotionLayer,
    pub widgets: RevealMotionLayer,
    pub visualiser: RevealMotionLayer,
    pub bar: RevealMotionLayer,
    pub dock: RevealMotionLayer,
    pub edge_blur_ramp_dp: f32,
    pub edge_dim: f32,
    pub glass_blur_dp: f32,
}

/// Per-window reveal motion with depth-coupled floating shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealWindowMotion {
    pub layer: RevealMotionLayer,
    pub shadow_alpha: f32,
    pub shadow_spread_dp: f32,
}

/// Evaluates an M3 Expressive spring over `bake_t` with a C2 quintic tail
/// over the final 12% (after natural decay is already ~99.9%) for exact zero.
fn spring_disp(spec: SpringSpec, bake_t: f32, delay_secs: f32) -> f32 {
    let secs = (clamp01(bake_t) * REVEAL_SPRING_SECS - delay_secs).max(0.0);
    if bake_t <= 0.0 || secs <= 0.0 {
        return 1.0;
    }
    let tail = 1.0 - smootherstep((bake_t - 0.88) / 0.12);
    spec.displacement(secs) * tail
}

fn effect_progress(spec: SpringSpec, bake_t: f32, delay_secs: f32, speed: f32) -> f32 {
    let secs = (clamp01(bake_t) * REVEAL_SPRING_SECS - delay_secs).max(0.0) * speed;
    if secs <= 0.0 {
        return 0.0;
    }
    let tail = 1.0 - smootherstep((bake_t - 0.88) / 0.12);
    1.0 - spec.displacement(secs) * tail
}

fn reveal_layer(
    bake_t: f32,
    delay_secs: f32,
    z_spec: SpringSpec,
    z_start_dp: f32,
    tilt_spec: SpringSpec,
    rot_x_deg: f32,
    cam_pitch: f32,
    cam_yaw: f32,
    y_delta_dp: f32,
    blur_dp: f32,
    sheen_peak: f32,
) -> RevealMotionLayer {
    let effects = motion::spec(MotionScheme::Expressive, MotionRole::SlowEffects);
    let disp_z = spring_disp(z_spec, bake_t, delay_secs);
    let disp_tilt = spring_disp(tilt_spec, bake_t, delay_secs);
    let alpha = clamp01(effect_progress(effects, bake_t, delay_secs, 0.25));
    let focus_keep = 1.0 - clamp01(effect_progress(effects, bake_t, delay_secs, 0.21));
    let local_rx = rot_x_deg.to_radians() * disp_tilt;
    let rot_x = cam_pitch + local_rx;
    let rot_y = cam_yaw;
    // Soft C-infinity magnitude avoids a specular flicker when tilt crosses 0.
    let soft_tilt = (local_rx * local_rx + cam_yaw * cam_yaw * 0.25 + 0.0004).sqrt() - 0.02;
    let tilt_energy = (soft_tilt / 0.16).clamp(0.0, 1.0);
    RevealMotionLayer {
        z_dp: z_start_dp * disp_z,
        rot_x,
        rot_y,
        y_offset_dp: y_delta_dp * disp_z,
        alpha,
        focus_blur_dp: blur_dp * focus_keep,
        sheen: sheen_peak * tilt_energy * alpha,
    }
}

/// Evaluates one running app window's staggered Z-ordered reveal pose.
/// `index = 0` is bottommost and emerges first behind closer windows.
pub fn reveal_window_motion(
    bake_t: f32,
    index: usize,
    cam_pitch: f32,
    cam_yaw: f32,
) -> RevealWindowMotion {
    let tier = index.min(6) as f32;
    let delay = 0.18 + tier * 0.065;
    let z_start = -270.0 - tier * 22.0;
    let rot_x = 2.4 + tier * 0.35;
    let z_spec = expressive_spatial(0.22, 0.42);
    let tilt_spec = expressive_spatial(0.10, 0.40);
    let layer = reveal_layer(
        bake_t, delay, z_spec, z_start, tilt_spec, rot_x, cam_pitch, cam_yaw, 12.0, 8.0, 0.12,
    );
    // Critically damped SlowEffects decay keeps the extra lift shadow strictly
    // monotonic into KitWM's exact settled shadow (no overshoot pulse).
    let effects = motion::spec(MotionScheme::Expressive, MotionRole::SlowEffects);
    let lift = (1.0 - clamp01(effect_progress(effects, bake_t, delay, 0.28))).clamp(0.0, 1.0);
    RevealWindowMotion {
        layer,
        shadow_alpha: 0.08 * lift,
        shadow_spread_dp: 10.0 * lift,
    }
}

/// Evaluates the unhurried, staggered 3D reveal choreography from black using
/// time-dilated Material 3 Expressive springs. Wallpaper moves the least in Z
/// and softly cushions past `Z = 0` into motion-tiled, gradient-blurred edges.
pub fn reveal_motion_at(bake_t: f32, bar_bottom: bool) -> RevealMotionFrame {
    let t = clamp01(bake_t);
    let bar_dir = if bar_bottom { 1.0 } else { -1.0 };
    let cam_spec = expressive_spatial(0.0, 0.34);
    let cam_disp = spring_disp(cam_spec, t, 0.0);
    let cam_pitch = 1.8_f32.to_radians() * cam_disp;
    let cam_yaw = -1.0_f32.to_radians() * cam_disp;
    let chrome_tilt = expressive_spatial(0.12, 0.42);
    RevealMotionFrame {
        focal_dp: REVEAL_FOCAL_DP,
        wall: reveal_layer(
            t,
            0.00,
            expressive_spatial(0.35, 0.36),
            -215.0,
            cam_spec,
            0.0,
            cam_pitch,
            cam_yaw,
            0.0,
            11.0,
            0.0,
        ),
        widgets: reveal_layer(
            t,
            0.10,
            expressive_spatial(0.15, 0.40),
            -255.0,
            chrome_tilt,
            3.0,
            cam_pitch * 1.05,
            cam_yaw * 1.05,
            0.0,
            9.0,
            0.09,
        ),
        visualiser: reveal_layer(
            t,
            0.24,
            expressive_spatial(0.25, 0.42),
            -300.0,
            chrome_tilt,
            3.4,
            cam_pitch,
            cam_yaw,
            12.0,
            6.5,
            0.0,
        ),
        bar: reveal_layer(
            t,
            0.28,
            expressive_spatial(0.35, 0.44),
            -335.0,
            chrome_tilt,
            bar_dir * 6.0,
            cam_pitch * 0.9,
            cam_yaw * 0.9,
            bar_dir * 14.0,
            6.5,
            0.14,
        ),
        dock: reveal_layer(
            t,
            0.34,
            expressive_spatial(0.45, 0.44),
            -375.0,
            chrome_tilt,
            8.0,
            cam_pitch * 0.9,
            cam_yaw * 0.9,
            18.0,
            6.5,
            0.16,
        ),
        edge_blur_ramp_dp: 54.0,
        edge_dim: 0.08,
        glass_blur_dp: 14.0,
    }
}

/// Opaque pure-black frame used between loading exit and desktop reveal.
pub fn build_black_scene() -> Scene {
    Scene::new([0.0, 0.0, 0.0, 1.0])
}

/// Builds the full-screen loading scene for one output. The background stays
/// forced opaque (pure black in dark mode, almost-white neutral gray in light
/// mode) throughout enter, hold and exit so the live desktop is never exposed
/// before the post-exit reveal begins.
pub fn build_loading_scene(
    state: &LoadingState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> Scene {
    let frame = state.frame_at(now_ms, look);
    let bg = if theme.is_light() {
        [0.96, 0.96, 0.96, 1.0]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let mut scene = Scene::new(bg);
    if frame.dim > 0.001 {
        scene.rect(
            0.0,
            0.0,
            width,
            height,
            with_alpha(rgba(theme.primary, 1.0), 0.04 * frame.dim),
        );
    }
    if frame.indicator_alpha <= 0.003 {
        return scene;
    }

    let cx = width * 0.5;
    let cy = height * 0.5;
    let glow_size = look.dp(68.0) * frame.indicator_scale;
    scene.soft_shadow_round_rect(
        cx - glow_size * 0.5,
        cy - glow_size * 0.5,
        glow_size,
        glow_size,
        glow_size * 0.5,
        look.dp(28.0),
        with_alpha(rgba(theme.primary, 1.0), 0.22 * frame.indicator_alpha),
    );
    let mut indicator = Scene::new([0.0; 4]);
    indicator.loading_indicator(
        0.0,
        0.0,
        look.dp(44.0),
        frame.indicator_t,
        with_alpha(rgba(theme.primary, 1.0), frame.indicator_alpha),
        None,
    );
    scene.append_scaled_transformed(&indicator, (0.0, 0.0), frame.indicator_scale, (cx, cy), 1.0);

    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> LookConfig {
        LookConfig::default()
    }

    #[test]
    fn fast_load_still_plays_enter_and_exit_in_full() {
        let lk = look();
        let mut state = LoadingState::new(1_000);
        state.mark_ready(1_050); // ready almost instantly
        let earliest_exit = state.exit_start_ms(&lk).unwrap();
        let expect = 1_000 + lk.ms(LOADING_ENTER_MS) as u64 + lk.ms(LOADING_MIN_HOLD_MS) as u64;
        assert_eq!(earliest_exit, expect);
        // Not done before the exit window elapses.
        let before = state.frame_at(expect + lk.ms(LOADING_EXIT_MS) as u64 - 1, &lk);
        assert!(!before.done);
        let done = state.frame_at(expect + lk.ms(LOADING_EXIT_MS) as u64 + 1, &lk);
        assert!(done.done);
        // Mid-enter: second word still arriving, first mostly in.
        let mid = state.frame_at(1_000 + lk.ms(200.0) as u64, &lk);
        assert!(mid.words[0].opacity > mid.words[1].opacity);
        assert!(mid.dim > 0.0 && mid.dim < 1.0);
        // During hold the dim is full.
        let hold = state.frame_at(expect - 1, &lk);
        assert!((hold.dim - 1.0).abs() < 1e-4);
    }

    #[test]
    fn slow_load_holds_until_ready() {
        let lk = look();
        let mut state = LoadingState::new(0);
        let f = state.frame_at(5_000, &lk);
        assert!(!f.done);
        assert_eq!(f.dim, 1.0);
        assert!(
            f.indicator_t > 6.0,
            "indicator keeps morphing: {}",
            f.indicator_t
        );
        state.mark_ready(8_000);
        assert_eq!(state.exit_start_ms(&lk), Some(8_000));
        assert!(
            state
                .frame_at(8_000 + lk.ms(LOADING_EXIT_MS) as u64 + 1, &lk)
                .done
        );
    }

    #[test]
    fn exit_reverses_word_stagger() {
        let lk = look();
        let mut state = LoadingState::new(0);
        state.mark_ready(2_000);
        let start = state.exit_start_ms(&lk).unwrap();
        let early = state.frame_at(start + lk.ms(80.0) as u64, &lk);
        // "Bwliss..." (index 1) leaves first.
        assert!(early.words[1].opacity < early.words[0].opacity);
    }

    #[test]
    fn loading_scene_stays_opaque_black_through_exit() {
        let lk = look();
        let theme = ThemePalette::default();
        let mut state = LoadingState::new(0);
        state.mark_ready(2_000);
        let exit_start = state.exit_start_ms(&lk).unwrap();
        let mid = build_loading_scene(&state, &theme, &lk, 1920.0, 1080.0, 1_000);
        let after = build_loading_scene(
            &state,
            &theme,
            &lk,
            1920.0,
            1080.0,
            exit_start + lk.ms(LOADING_EXIT_MS) as u64 + 10,
        );
        assert_eq!(mid.clear, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(after.clear, [0.0, 0.0, 0.0, 1.0]);
        assert!(after.rects.is_empty());
        assert!(after.shapes.is_empty());
    }

    #[test]
    fn reveal_holds_black_then_overshoots_and_settles_exact() {
        let lk = look();
        let mut state = LoadingState::new(0);
        state.mark_ready(0);
        state.mark_bake_started(2_000);
        let hold_ms = lk.ms(LOADING_BLACK_HOLD_MS) as u64;
        assert_eq!(state.frame_at(2_000 + hold_ms / 2, &lk).bake_t, 0.0);
        assert!(
            state
                .frame_at(2_000 + hold_ms + lk.ms(LOADING_BAKE_MS) as u64 + 1, &lk)
                .bake_done
        );

        let start = reveal_motion_at(0.0, false);
        assert_eq!(start.wall.alpha, 0.0);
        let f = start.focal_dp;
        assert!(start.wall.pivot_scale(f) < start.widgets.pivot_scale(f));
        assert!(start.widgets.pivot_scale(f) < start.bar.pivot_scale(f));
        assert!(start.bar.pivot_scale(f) < start.dock.pivot_scale(f));
        assert!(start.wall.rot_x.abs() > 0.0 && start.wall.rot_y.abs() > 0.0);
        assert!(start.bar.rot_x.abs() > start.wall.rot_x.abs());
        assert!(start.dock.rot_x.abs() > start.bar.rot_x.abs());

        let mut min_wall_scale = f32::MAX;
        let mut min_bar_scale = f32::MAX;
        let mut min_dock_scale = f32::MAX;
        let mut min_dock_rx = f32::MAX;
        for step in 0..=100 {
            let frame = reveal_motion_at(step as f32 / 100.0, false);
            min_wall_scale = min_wall_scale.min(frame.wall.pivot_scale(f));
            min_bar_scale = min_bar_scale.min(frame.bar.pivot_scale(f));
            min_dock_scale = min_dock_scale.min(frame.dock.pivot_scale(f));
            min_dock_rx = min_dock_rx.min(frame.dock.rot_x);
        }
        // Bands hold the springy calibration (softness in
        // `expressive_spatial`): each layer must cushion measurably past
        // rest, but never into bouncy territory.
        assert!(
            min_wall_scale < 0.995 && min_wall_scale > 0.985,
            "wallpaper uses M3 expressive cushion: {min_wall_scale}"
        );
        assert!(
            min_bar_scale < 0.993 && min_bar_scale > 0.98,
            "bar uses M3 expressive cushion: {min_bar_scale}"
        );
        assert!(
            min_dock_scale < 0.990 && min_dock_scale > 0.975,
            "dock uses M3 expressive cushion: {min_dock_scale}"
        );
        assert!(
            min_dock_rx < -0.0045,
            "dock tilt should cushion past 0: {min_dock_rx}"
        );

        let w0 = reveal_window_motion(0.0, 0, start.wall.rot_x, start.wall.rot_y);
        let w1 = reveal_window_motion(0.0, 1, start.wall.rot_x, start.wall.rot_y);
        assert!(
            w1.layer.z_dp < w0.layer.z_dp,
            "higher z-order window floats closer"
        );
        let mut prev_sh = w0.shadow_alpha;
        for step in 1..=100 {
            let wm = reveal_window_motion(step as f32 / 100.0, 0, 0.0, 0.0);
            assert!(
                wm.shadow_alpha <= prev_sh + 1e-6,
                "lift shadow must decay monotonically"
            );
            prev_sh = wm.shadow_alpha;
        }
        let w_end = reveal_window_motion(1.0, 2, 0.0, 0.0);
        assert!((w_end.shadow_alpha).abs() < 1e-5);
        assert!((w_end.shadow_spread_dp).abs() < 1e-5);
        assert!((w_end.layer.z_dp).abs() < 1e-5);
        let (pt0, pd0) = reveal_progress_at(0.05, &lk);
        assert_eq!((pt0, pd0), (0.0, false));
        let (pt1, pd1) = reveal_progress_at(10.0, &lk);
        assert_eq!((pt1, pd1), (1.0, true));

        let end = reveal_motion_at(1.0, false);
        for layer in [end.wall, end.widgets, end.visualiser, end.bar, end.dock] {
            assert!((layer.z_dp).abs() < 1e-5);
            assert!((layer.rot_x).abs() < 1e-5);
            assert!((layer.rot_y).abs() < 1e-5);
            assert!((layer.y_offset_dp).abs() < 1e-5);
            assert!((layer.alpha - 1.0).abs() < 1e-5);
            assert!((layer.focus_blur_dp).abs() < 1e-5);
            assert!((layer.sheen).abs() < 1e-5);
        }
    }
}
