// SPDX-License-Identifier: MPL-2.0
//! Frame timing, easing and motion state.

use super::*;

pub fn human_secs(s: u32) -> String {
    if s >= 90 {
        format!("{} minutes", ((s as f32 / 60.0).round() as u32).max(1))
    } else if s > 45 {
        "a minute".into()
    } else {
        format!("{} seconds", s.max(1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockTick {
    pub changed: bool,
    /// The exit animation finished; the Wayland layer should release the
    /// ext-session-lock surface now.
    pub released: bool,
}

// ---------------------------------------------------------------------------
// Animation frame
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LockFrame {
    pub enter_t: f32,
    pub exit_u: f32,
    pub enter: f32,
    pub out: f32,
    pub stage_alpha: f32,
    pub focus_k: f32,
    pub backdrop_scale: f32,
    pub shade: f32,
    pub blur_radius: f32,
}

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn ease_out_quint(t: f32) -> f32 {
    let c = clamp01(t);
    1.0 - (1.0 - c).powi(5)
}

pub fn smoothstep(t: f32) -> f32 {
    let c = clamp01(t);
    c * c * (3.0 - 2.0 * c)
}

pub fn bezier(c: [f32; 4], x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut s = x;
    for _ in 0..18 {
        s = (lo + hi) * 0.5;
        let r = 1.0 - s;
        let bx = 3.0 * c[0] * s * r * r + 3.0 * c[2] * s * s * r + s * s * s;
        if bx < x {
            lo = s;
        } else {
            hi = s;
        }
    }
    let q = 1.0 - s;
    3.0 * c[1] * s * q * q + 3.0 * c[3] * s * s * q + s * s * s
}

pub const EASE_EMPHASIZED_DECEL: [f32; 4] = [0.05, 0.7, 0.1, 1.0];
pub const EASE_EMPHASIZED_ACCEL: [f32; 4] = [0.3, 0.0, 0.8, 0.15];

impl LockFrame {
    pub fn reveal(&self, delay: f32) -> f32 {
        let d = delay.clamp(0.0, 0.95);
        ease_out_quint((self.enter_t - d) / (1.0 - d))
    }

    /// Staggered dismiss progress in `0..=1` (`0` = fully present,
    /// `1` = fully exited) on the emphasized accelerate curve so elements
    /// leave in layered depth beats like `reveal.rs`.
    pub fn dismiss(&self, delay: f32, span: f32) -> f32 {
        if self.exit_u <= 0.0 {
            return 0.0;
        }
        let d = delay.clamp(0.0, 0.95);
        let s = span.max(0.05);
        bezier(EASE_EMPHASIZED_ACCEL, clamp01((self.exit_u - d) / s))
    }
}

impl LockscreenState {
    pub fn frame_at(&self, now_ms: u64, look: &LookConfig) -> LockFrame {
        if !self.locked && self.leave_started_ms.is_none() {
            return LockFrame {
                enter_t: 0.0,
                exit_u: 0.0,
                enter: 0.0,
                out: 0.0,
                stage_alpha: 0.0,
                focus_k: 0.0,
                backdrop_scale: 1.0,
                shade: 0.0,
                blur_radius: 0.0,
            };
        }
        let enter_dur = look.ms(LOCK_ENTER_MS).max(1.0);
        let enter_t = if self.locked {
            clamp01(now_ms.saturating_sub(self.lock_started_ms) as f32 / enter_dur)
        } else {
            1.0
        };
        let exit_dur = look.ms(LOCK_EXIT_MS).max(1.0);
        let exit_u = if self.leaving {
            self.leave_started_ms
                .map(|started| clamp01(now_ms.saturating_sub(started) as f32 / exit_dur))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let enter = ease_out_quint(enter_t);
        let exit_eased = bezier(EASE_EMPHASIZED_DECEL, exit_u);
        let out = 1.0 - exit_eased;
        // Focus ramps over 520ms (Lucid LockClock `Behavior on k`), driven
        // by the engage/disengage stamps so blur and the clock shrink
        // glide instead of popping.
        let focus_dur = look.ms(520.0).max(1.0);
        let focus_k = if self.focused {
            bezier(
                EASE_EMPHASIZED_DECEL,
                clamp01(now_ms.saturating_sub(self.last_engage_ms) as f32 / focus_dur),
            )
        } else if let Some(since) = self.last_disengage_ms {
            1.0 - bezier(
                EASE_EMPHASIZED_DECEL,
                clamp01(now_ms.saturating_sub(since) as f32 / focus_dur),
            )
        } else {
            0.0
        };
        // Clear the scrim slightly ahead of the final handoff so the
        // wallpaper looks seamless when the lock surface releases.
        let shade_out = (1.0 - smoothstep(clamp01(exit_u / 0.86))).clamp(0.0, 1.0);
        let shade = enter * shade_out;
        // Subtle cinematic push-in & settle to exactly 1.0 at exit_u == 1.0
        // (mirrors `reveal.rs`'s `z_offset_px` pull-back into the desktop).
        let exit_zoom = if exit_u > 0.0 {
            let bell = (exit_u * std::f32::consts::PI).sin().max(0.0);
            0.032 * bell * (1.0 - exit_u * 0.35)
        } else {
            0.0
        };
        let backdrop_scale = 1.0 + (0.035 * (1.0 - enter) + focus_k * 0.025) * out + exit_zoom;
        // Release blur faster than alpha so the desktop comes into razor
        // focus before the final veil clears.
        let blur_out = (1.0 - exit_u).powf(1.8);
        let blur_radius = if self.blur_enabled {
            64.0 * look.blur * (enter * blur_out * (0.5 + focus_k * 0.32)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        LockFrame {
            enter_t,
            exit_u,
            enter,
            out,
            stage_alpha: out,
            focus_k,
            backdrop_scale,
            shade,
            blur_radius,
        }
    }
}
