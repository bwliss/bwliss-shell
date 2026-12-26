// SPDX-License-Identifier: MPL-2.0
//! Launcher entrance/morph animations and scene composition.

use super::*;

/// One press ripple on a mode tab, in tab-local coordinates. Timings are
/// Lucid `StateLayer`'s, already scaled by the caller's motion settings:
/// the wave grows over `grow_secs`, holds, then fades over `fade_secs`
/// starting at `fade_delay_secs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherTabRipple {
    pub mode: LauncherMode,
    /// Press point relative to the tab rect's top-left at press time. The
    /// painter re-anchors it to the tab's current (sliding) rect, matching
    /// Lucid's ripple living inside the moving pill item.
    pub dx: f32,
    pub dy: f32,
    pub elapsed: f32,
    pub grow_secs: f32,
    pub fade_delay_secs: f32,
    pub fade_secs: f32,
}

impl LauncherTabRipple {
    /// Wave radius factor: 0.1 growing to 1 with OutCubic over `grow_secs`.
    #[must_use]
    pub fn grow(&self) -> f32 {
        let progress = (self.elapsed / self.grow_secs.max(0.001)).clamp(0.0, 1.0);
        1.0 - 0.9 * (1.0 - progress).powi(3)
    }

    /// Fade factor 0..1 across the fade window (1 = gone).
    #[must_use]
    pub fn fade(&self) -> f32 {
        ((self.elapsed - self.fade_delay_secs) / self.fade_secs.max(0.001)).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.fade() >= 1.0
    }
}

/// The previous mode's body, preserved through a tab switch so it can
/// slide/fade out while the incoming body slides/fades in (Lucid's
/// `modeFade` content area, with directional travel added).
#[derive(Clone, Debug)]
pub struct LauncherOutgoingAnim {
    pub model: LauncherModel,
    pub slide_x: f32,
    pub fade: f32,
}

/// Animated values consumed by the launcher painter.
#[derive(Clone, Debug)]
pub struct LauncherAnim {
    /// Spatial entrance progress 0..1 (panel rise + subtle scale).
    pub open: f32,
    pub morph: f32,
    /// Panel content fade progress 0..1 (fast effects).
    pub content: f32,
    /// Selected-row highlight y position (fast spatial).
    pub selection_y: f32,
    /// Selected-row highlight visibility 0..1 (fast effects).
    pub selection_alpha: f32,
    /// Per-row hover/pressed state-layer opacity keyed by result index.
    pub layers: Vec<(usize, f32)>,
    /// Loading-indicator phase in shape steps (650ms per step).
    pub loading_t: f32,
    /// Per-tab expansion fraction (collapsed pill 0 .. labelled pill 1,
    /// with slight spring overshoot). Tabs slide as these cross-fade.
    pub tab_expansions: Vec<(LauncherMode, f32)>,
    /// Per-tab active fade 0..1 driving pill fill, content colour and the
    /// label opacity (Lucid's fast-effects behaviours).
    pub tab_alphas: Vec<(LauncherMode, f32)>,
    /// Body (search + results) entry offset in pixels on a mode switch:
    /// the new mode's content slides in from the direction of travel.
    pub content_slide_x: f32,
    /// Body entry fade 0..1 on a mode switch.
    pub content_fade: f32,
    /// Press ripple on a mode tab, while it is still running.
    pub tab_ripple: Option<LauncherTabRipple>,
    /// Per-tab staggered entrance (scale, alpha) while the tab row
    /// assembles on open; empty once settled (painter falls back to 1,1).
    pub tab_entrance: Vec<(LauncherMode, f32, f32)>,
    /// Outgoing body preserved across a mode switch, while it slides out.
    pub outgoing: Option<LauncherOutgoingAnim>,
    /// Wallpaper-picker transition: settled rects of every card before the
    /// last selection step, keyed by result index, lerped toward the
    /// layout's settled slots by `picker_t` (Lucid `WallpaperSlots`
    /// 300ms emphasized-decel behaviours on x/y/width/height/radius).
    pub picker_from: Vec<(usize, Rect, f32, f32)>,
    /// Eased picker transition progress 0..1 (1 = settled).
    pub picker_t: f32,
    /// Animated panel size while a mode/content change resizes the
    /// launcher; `None` when settled (painter uses the layout's size).
    pub panel_w: Option<f32>,
    pub panel_h: Option<f32>,
    /// Picker scrollbar hover/press progress (Settings-style thumb).
    pub picker_sb_hover: f32,
    pub picker_sb_press: f32,
    /// Animated picker scrollbar thumb fraction 0..1 (`None` = snap to index).
    pub picker_sb_pos: Option<f32>,
    /// Per-row entrance progress 0..1 for newly arrived clipboard entries.
    pub clip_enter: Vec<(usize, f32)>,
}

impl LauncherAnim {
    pub fn snap(model: &LauncherModel) -> Self {
        let layout = launcher_layout_for_model(model, &LookConfig::default());
        let selected_y = model.selected_entry.and_then(|entry| {
            layout
                .row_rects
                .iter()
                .find(|(candidate, _)| *candidate == entry)
                .map(|(_, rect)| rect.y)
        });
        Self {
            open: 1.0,
            morph: 1.0,
            content: 1.0,
            selection_y: selected_y.unwrap_or(0.0),
            selection_alpha: if selected_y.is_some() { 1.0 } else { 0.0 },
            layers: Vec::new(),
            loading_t: 0.0,
            tab_expansions: LauncherMode::TABS
                .iter()
                .map(|mode| (*mode, if *mode == model.mode { 1.0 } else { 0.0 }))
                .collect(),
            tab_alphas: LauncherMode::TABS
                .iter()
                .map(|mode| (*mode, if *mode == model.mode { 1.0 } else { 0.0 }))
                .collect(),
            content_slide_x: 0.0,
            content_fade: 1.0,
            tab_ripple: None,
            tab_entrance: Vec::new(),
            outgoing: None,
            picker_from: Vec::new(),
            picker_t: 1.0,
            picker_sb_hover: 0.0,
            picker_sb_press: 0.0,
            picker_sb_pos: None,
            panel_w: None,
            panel_h: None,
            clip_enter: Vec::new(),
        }
    }

    pub fn layer(&self, entry: usize) -> Option<f32> {
        self.layers
            .iter()
            .find(|(candidate, _)| *candidate == entry)
            .map(|(_, alpha)| *alpha)
    }

    /// Expansion fraction for `mode`; `None` when this snapshot carries no
    /// tab state (the painter then falls back to the model's active tab).
    pub fn tab_expansion(&self, mode: LauncherMode) -> Option<f32> {
        self.tab_expansions
            .iter()
            .find(|(candidate, _)| *candidate == mode)
            .map(|(_, value)| *value)
    }

    /// Active fade for `mode`; see [`Self::tab_expansion`].
    pub fn tab_alpha(&self, mode: LauncherMode) -> Option<f32> {
        self.tab_alphas
            .iter()
            .find(|(candidate, _)| *candidate == mode)
            .map(|(_, value)| *value)
    }

    /// Entrance (scale, alpha) for `mode`; `None` once settled.
    pub fn tab_entrance(&self, mode: LauncherMode) -> Option<(f32, f32)> {
        self.tab_entrance
            .iter()
            .find(|(candidate, _, _)| *candidate == mode)
            .map(|(_, scale, alpha)| (*scale, *alpha))
    }

    /// Eased entrance progress 0..1 for a newly arrived clipboard row.
    pub fn clip_enter(&self, entry: usize) -> f32 {
        self.clip_enter
            .iter()
            .find(|(candidate, _)| *candidate == entry)
            .map_or(1.0, |(_, p)| lucid_out_cubic(p.clamp(0.0, 1.0)))
    }
}

/// Persistent spring state for launcher entrance, selection highlight and
/// per-row state layers. Closing is intentionally immediate so the overlay
/// surface is released promptly; only opening is animated.
#[derive(Clone, Debug)]
pub struct LauncherMotion {
    open: Spring,
    content: Spring,
    selection_y: Spring,
    selection_alpha: Spring,
    layers: Vec<(usize, Spring)>,
    selection_initialized: bool,
    morph_elapsed: f32,
    morph_duration: f32,
    morph_delay: f32,
    content_fade: f32,
    morph_active: bool,
    closing: bool,
    loading_t: f32,
    /// Per-tab width springs (fraction × `PROGRESS_SPRING_SCALE`), retargeted
    /// on every mode change; retargeting preserves value and velocity so a
    /// tab tapped mid-slide reverses smoothly.
    tab_width: Vec<(LauncherMode, Spring)>,
    /// Per-tab active-fade springs (pill fill + label opacity).
    tab_alpha: Vec<(LauncherMode, Spring)>,
    /// False until the first `sync` after an open: tab springs snap to that
    /// mode instead of animating in from the previous session's mode.
    tab_initialized: bool,
    /// Mode last synced, for direction detection on a switch.
    tab_mode: Option<LauncherMode>,
    /// Body entry slide (pixels) and fade on a mode switch.
    mode_slide: Spring,
    mode_fade: Spring,
    tab_ripple: Option<LauncherTabRipple>,
    /// Lucid motion scale (1 = authored durations): tab/body springs step
    /// with `dt / motion_scale` so a smaller scale runs proportionally
    /// faster, like `look.ms` durations elsewhere. Morph is already scaled
    /// through its timings and the ripple carries pre-scaled durations.
    motion_scale: f32,
    /// Staggered tab entrance on open (Lucid `arrive`): per-tab delay and
    /// duration in seconds, already scaled by `look.ms` at start.
    entrance_pending: bool,
    entrance_elapsed: f32,
    entrance_tabs: Vec<(LauncherMode, f32, f32)>,
    /// Last synced model, captured as the outgoing body on a switch.
    last_model: Option<LauncherModel>,
    outgoing_model: Option<LauncherModel>,
    out_slide: Spring,
    out_fade: Spring,
    /// Picker transition (see `LauncherAnim::picker_from`): elapsed and
    /// pre-scaled duration in seconds, the last synced picker selection
    /// (item index), style and item count for snap detection.
    picker_from: Vec<(usize, Rect, f32, f32)>,
    picker_elapsed: f32,
    picker_duration: f32,
    picker_current: Option<usize>,
    picker_style: String,
    picker_count: usize,
    picker_scroll_to: f32,
    /// Panel size springs (px), retargeted at the settled layout size on
    /// every sync so mode/content switches morph the panel instead of
    /// jumping. Retargeting preserves value+velocity (smooth reversal).
    panel_w: Spring,
    panel_h: Spring,
    panel_initialized: bool,
    /// Wallpaper-picker scrollbar hover/press springs + pointer state.
    picker_sb: glint::widgets::ScrollbarMotion,
    picker_sb_hovered: bool,
    picker_sb_pressed: bool,
    picker_sb_pos: Spring,
    picker_sb_pos_initialized: bool,
    picker_sb_drag_frac: Option<f32>,
    /// Newly arrived clipboard rows animating in (`(result_index, progress 0..1)`).
    clip_enter: Vec<(usize, f32)>,
}

/// Direction (+1 enters from the right, -1 from the left) for a switch from
/// `prev` to `next`, taking the short way round the tab cycle: Tab from the
/// last tab wraps forward, Ctrl+digit jumps the short way.
fn launcher_tab_direction(prev: LauncherMode, next: LauncherMode) -> f32 {
    let prev_at = LauncherMode::TABS.iter().position(|mode| *mode == prev);
    let next_at = LauncherMode::TABS.iter().position(|mode| *mode == next);
    match (prev_at, next_at) {
        (Some(i), Some(j)) => {
            let count = LauncherMode::TABS.len() as i32;
            let forward = (j as i32 - i as i32).rem_euclid(count);
            if forward * 2 <= count {
                1.0
            } else {
                -1.0
            }
        }
        (None, Some(_)) => -1.0,
        _ => 1.0,
    }
}

impl Default for LauncherMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl LauncherMotion {
    pub fn new() -> Self {
        // Body cross-slide spring: deliberately calmer than the
        // expressive default (ζ=0.8, k=380) — higher damping and lower
        // stiffness make the travel slower with well under 1%
        // overshoot, still perceptible as a soft settle rather than a
        // bounce. (Simulated with libglint's integrator: old spec
        // ζ=.812/k=380 overshot ~1.4% of travel and settled in ~0.45s;
        // this spec overshoots ~0.5% and settles in ~0.51s.)
        let slide_spec = bwliss_shell::motion::SpringSpec {
            damping: 0.86,
            stiffness: 290.0,
        };
        Self {
            open: spatial(0.0, MotionRole::FastSpatial),
            content: effects(0.0, MotionRole::FastEffects),
            selection_y: spatial(0.0, MotionRole::FastSpatial),
            selection_alpha: effects(0.0, MotionRole::FastEffects),
            layers: Vec::new(),
            selection_initialized: false,
            morph_elapsed: 0.0,
            morph_duration: 0.54,
            morph_delay: 0.0,
            content_fade: 0.225,
            morph_active: false,
            closing: false,
            loading_t: 0.0,
            tab_width: Vec::new(),
            tab_alpha: Vec::new(),
            tab_initialized: false,
            tab_mode: None,
            mode_slide: Spring::new(0.0, slide_spec),
            mode_fade: effects(1.0, MotionRole::FastEffects),
            tab_ripple: None,
            motion_scale: 1.0,
            entrance_pending: false,
            entrance_elapsed: 0.0,
            entrance_tabs: Vec::new(),
            last_model: None,
            outgoing_model: None,
            out_slide: Spring::new(0.0, slide_spec),
            out_fade: effects(1.0, MotionRole::FastEffects),
            picker_from: Vec::new(),
            picker_elapsed: 0.0,
            picker_duration: 0.3,
            picker_current: None,
            picker_style: String::new(),
            picker_count: 0,
            picker_scroll_to: 0.0,
            panel_w: Spring::new(
                0.0,
                bwliss_shell::motion::SpringSpec {
                    damping: 0.85,
                    stiffness: 320.0,
                },
            ),
            panel_h: Spring::new(
                0.0,
                bwliss_shell::motion::SpringSpec {
                    damping: 0.85,
                    stiffness: 320.0,
                },
            ),
            panel_initialized: false,
            picker_sb: glint::widgets::ScrollbarMotion::new(),
            picker_sb_hovered: false,
            picker_sb_pressed: false,
            picker_sb_pos: Spring::new(
                0.0,
                bwliss_shell::motion::SpringSpec {
                    damping: 0.92,
                    stiffness: 460.0,
                },
            ),
            picker_sb_pos_initialized: false,
            picker_sb_drag_frac: None,
            clip_enter: Vec::new(),
        }
    }

    /// Sets picker-scrollbar hover/press targets from pointer state;
    /// true when either changed (caller should repaint).
    pub fn set_picker_scrollbar(&mut self, hovered: bool, pressed: bool) -> bool {
        let changed = self.picker_sb_hovered != hovered || self.picker_sb_pressed != pressed;
        self.picker_sb_hovered = hovered;
        self.picker_sb_pressed = pressed;
        changed
    }

    /// Tracks continuous scrollbar drag progress (0..1) so the thumb glides
    /// smoothly under the pointer instead of snapping to discrete indices.
    pub fn set_picker_scrollbar_drag_frac(&mut self, frac: Option<f32>) {
        self.picker_sb_drag_frac = frac.map(|f| f.clamp(0.0, 1.0));
        if let Some(f) = self.picker_sb_drag_frac {
            let scaled = f * PROGRESS_SPRING_SCALE;
            if !self.picker_sb_pos_initialized {
                self.picker_sb_pos.value = scaled;
                self.picker_sb_pos.velocity = 0.0;
                self.picker_sb_pos_initialized = true;
            }
            self.picker_sb_pos.retarget(scaled);
        }
    }

    fn scaled_motion_scale(look: &LookConfig) -> f32 {
        let scale = look.motion_scale;
        if scale.is_finite() && scale > 0.0 {
            scale.clamp(0.1, 4.0)
        } else {
            1.0
        }
    }

    /// True while tab geometry is moving (expansion/alpha springs, the
    /// staggered entrance, or an outgoing body): hover must be re-hit
    /// tested against the animated rects, as stationary pointers otherwise
    /// keep a stale tab under sliding pills.
    pub fn tab_animating(&self) -> bool {
        !self.entrance_tabs.is_empty()
            || self
                .tab_width
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .tab_alpha
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || (self.outgoing_model.is_some()
                && (!self.out_slide.is_settled() || !self.out_fade.is_settled()))
    }

    /// Starts a press ripple on `mode` at tab-local point `(dx, dy)`.
    /// Durations are seconds already scaled by the caller's motion
    /// settings (Lucid `StateLayer`: 420ms grow, 160ms hold, 300ms fade).
    pub fn start_tab_ripple(
        &mut self,
        mode: LauncherMode,
        dx: f32,
        dy: f32,
        grow_secs: f32,
        fade_delay_secs: f32,
        fade_secs: f32,
    ) {
        if !(dx.is_finite() && dy.is_finite() && grow_secs > 0.0 && fade_secs > 0.0) {
            return;
        }
        self.tab_ripple = Some(LauncherTabRipple {
            mode,
            dx,
            dy,
            elapsed: 0.0,
            grow_secs,
            fade_delay_secs: fade_delay_secs.max(0.0),
            fade_secs,
        });
    }

    /// Whether a tab ripple is still running.
    pub fn tab_ripple_active(&self) -> bool {
        self.tab_ripple
            .as_ref()
            .is_some_and(|ripple| !ripple.is_finished())
    }

    pub fn set_morph_timings(&mut self, duration_secs: f32, delay_secs: f32, fade_secs: f32) {
        if duration_secs > 0.0 {
            self.morph_duration = duration_secs;
        }
        self.morph_delay = delay_secs.max(0.0);
        if fade_secs > 0.0 {
            self.content_fade = fade_secs;
        }
    }

    pub fn start_close(&mut self) {
        if self.morph_elapsed > 0.0 && self.morph_duration > 0.0 {
            self.closing = true;
            self.morph_active = true;
        } else {
            self.closing = false;
            self.morph_active = false;
        }
        self.content.retarget(0.0);
        self.content.snap();
    }

    pub fn close_finished(&self) -> bool {
        !self.closing && self.morph_elapsed <= 0.0 && !self.morph_active
    }

    #[must_use]
    pub fn morph_elapsed(&self) -> f32 {
        self.morph_elapsed
    }

    #[must_use]
    pub fn morph_duration(&self) -> f32 {
        self.morph_duration
    }

    #[must_use]
    pub fn content_delay(&self) -> f32 {
        self.morph_delay
    }

    #[must_use]
    pub fn content_fade(&self) -> f32 {
        self.content_fade
    }

    #[must_use]
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    #[must_use]
    pub fn is_morph_active(&self) -> bool {
        self.morph_active
    }

    pub fn morph_progress(&self) -> f32 {
        if self.morph_duration <= 0.0 {
            return 1.0;
        }
        lucid_morph_curve((self.morph_elapsed / self.morph_duration).clamp(0.0, 1.0))
    }

    pub fn content_progress(&self) -> f32 {
        if self.content_fade <= 0.0 {
            return if self.morph_elapsed >= self.morph_delay {
                1.0
            } else {
                0.0
            };
        }
        lucid_out_cubic(
            ((self.morph_elapsed - self.morph_delay) / self.content_fade).clamp(0.0, 1.0),
        )
    }

    pub fn start_open(&mut self) {
        // Reversing a close mid-flight keeps the morph position and spring
        // momentum; only a fresh open starts from zero.
        let reversing = self.closing;
        self.closing = false;
        if reversing {
            self.morph_active =
                self.morph_duration > 0.0 && self.morph_elapsed < self.morph_duration;
            self.open.retarget(PROGRESS_SPRING_SCALE);
            self.content.retarget(1.0);
            // The head reassembles as the panel reopens (Lucid bumps its
            // entrance whenever the face becomes visible again).
            self.entrance_pending = true;
            return;
        }
        self.morph_elapsed = 0.0;
        self.morph_active = self.morph_duration > 0.0;
        self.open.value = 0.0;
        self.open.velocity = 0.0;
        self.open.retarget(PROGRESS_SPRING_SCALE);
        self.content.value = 0.0;
        self.content.velocity = 0.0;
        self.content.retarget(1.0);
        self.selection_alpha.retarget(0.0);
        self.selection_alpha.snap();
        self.selection_y.velocity = 0.0;
        self.layers.clear();
        self.selection_initialized = false;
        // Tabs snap to the opening mode on the first sync (no carry-over
        // slide or body entry from the previous session), then stagger in.
        self.tab_initialized = false;
        self.tab_mode = None;
        self.tab_ripple = None;
        self.mode_slide.retarget(0.0);
        self.mode_slide.snap();
        self.mode_fade.retarget(1.0);
        self.mode_fade.snap();
        self.last_model = None;
        self.outgoing_model = None;
        self.out_slide.retarget(0.0);
        self.out_slide.snap();
        self.out_fade.retarget(1.0);
        self.out_fade.snap();
        self.entrance_pending = true;
        self.entrance_elapsed = 0.0;
        self.entrance_tabs.clear();
        self.picker_current = None;
        self.picker_style.clear();
        self.picker_count = 0;
        self.picker_from.clear();
        self.picker_elapsed = 0.0;
        self.panel_initialized = false;
    }

    pub fn reset(&mut self) {
        self.morph_elapsed = 0.0;
        self.morph_active = false;
        self.closing = false;
        self.open.retarget(0.0);
        self.open.snap();
        self.content.retarget(0.0);
        self.content.snap();
        self.selection_y.retarget(0.0);
        self.selection_y.snap();
        self.selection_alpha.retarget(0.0);
        self.selection_alpha.snap();
        self.layers.clear();
        self.selection_initialized = false;
        self.tab_width.clear();
        self.tab_alpha.clear();
        self.tab_initialized = false;
        self.tab_mode = None;
        self.tab_ripple = None;
        self.mode_slide.retarget(0.0);
        self.mode_slide.snap();
        self.mode_fade.retarget(1.0);
        self.mode_fade.snap();
        self.last_model = None;
        self.outgoing_model = None;
        self.out_slide.retarget(0.0);
        self.out_slide.snap();
        self.out_fade.retarget(1.0);
        self.out_fade.snap();
        self.entrance_pending = false;
        self.entrance_elapsed = 0.0;
        self.entrance_tabs.clear();
        self.picker_current = None;
        self.picker_style.clear();
        self.picker_count = 0;
        self.picker_from.clear();
        self.picker_elapsed = 0.0;
        self.panel_initialized = false;
    }

    pub fn sync(&mut self, model: &LauncherModel, look: &LookConfig) {
        let layout = launcher_layout_for_model(model, look);
        // Panel size morph: chase the settled layout size (mode switches
        // and content changes both resize through here).
        if !self.panel_initialized {
            self.panel_w.value = layout.panel.w;
            self.panel_w.velocity = 0.0;
            self.panel_w.retarget(layout.panel.w);
            self.panel_h.value = layout.panel.h;
            self.panel_h.velocity = 0.0;
            self.panel_h.retarget(layout.panel.h);
            self.panel_initialized = true;
        } else {
            self.panel_w.retarget(layout.panel.w);
            self.panel_h.retarget(layout.panel.h);
        }
        let selected_y = model.selected_entry.and_then(|entry| {
            layout
                .row_rects
                .iter()
                .find(|(candidate, _)| *candidate == entry)
                .map(|(_, rect)| rect.y)
        });
        if !self.selection_initialized {
            if let Some(y) = selected_y {
                self.selection_y.value = y;
                self.selection_y.velocity = 0.0;
                self.selection_y.retarget(y);
                self.selection_alpha.value = 1.0;
                self.selection_alpha.velocity = 0.0;
                self.selection_alpha.retarget(1.0);
            } else {
                let fallback = layout.panel.y;
                self.selection_y.value = fallback;
                self.selection_y.velocity = 0.0;
                self.selection_y.retarget(fallback);
                self.selection_alpha.retarget(0.0);
                self.selection_alpha.snap();
            }
            self.selection_initialized = true;
        } else {
            match selected_y {
                Some(y) => {
                    self.selection_y.retarget(y);
                    self.selection_alpha.retarget(1.0);
                }
                None => self.selection_alpha.retarget(0.0),
            }
        }

        self.layers
            .retain(|(_, spring)| !spring.is_settled() || spring.value.abs() > 1e-6);
        for (entry, spring) in &mut self.layers {
            let hovered = model.hover == Some(LauncherHit::Entry(*entry));
            let pressed = model.pressed == Some(LauncherHit::Entry(*entry));
            spring.retarget(state_layer_target(hovered, pressed));
        }
        for hit in [model.hover, model.pressed].into_iter().flatten() {
            let LauncherHit::Entry(entry) = hit else {
                continue;
            };
            if self.layers.iter().any(|(candidate, _)| *candidate == entry) {
                continue;
            }
            let hovered = model.hover == Some(LauncherHit::Entry(entry));
            let pressed = model.pressed == Some(LauncherHit::Entry(entry));
            let mut spring = effects(0.0, MotionRole::FastEffects);
            spring.retarget(state_layer_target(hovered, pressed));
            self.layers.push((entry, spring));
        }

        if self.entrance_pending {
            self.entrance_pending = false;
            self.entrance_elapsed = 0.0;
            self.entrance_tabs = LauncherMode::TABS
                .iter()
                .enumerate()
                .map(|(index, mode)| {
                    let delay = look.ms(30.0 + 34.0 * index as f32) / 1000.0;
                    let duration = (look.ms(320.0) / 1000.0).max(0.001);
                    (*mode, delay, duration)
                })
                .collect();
        }

        // Bodies cross-slide like clock-dialog pages: travel is 18% of
        // the panel width so outgoing and incoming text do not ghost
        // over each other at the crossing point, without the calmer
        // slide reading as a long throw.
        let travel = (layout.panel.w * 0.18).max(look.dp(18.0));
        self.picker_sb
            .sync(self.picker_sb_hovered, self.picker_sb_pressed);
        self.sync_tabs(model, look, travel);
        self.sync_picker(model, look, &layout);
        self.last_model = Some(model.clone());
    }

    /// Capture the picker's pre-step card rects when the selection moves so
    /// the painter can glide every card into its new slot. A style change,
    /// a changed item list (search filter) or the first picker sync snaps.
    fn sync_picker(&mut self, model: &LauncherModel, look: &LookConfig, layout: &LauncherLayout) {
        let Some(picker) = model.wallpaper_picker.as_ref() else {
            self.picker_current = None;
            self.picker_from.clear();
            self.picker_sb_pos_initialized = false;
            self.picker_sb_drag_frac = None;
            return;
        };
        let current = picker.current.min(picker.items.len().saturating_sub(1));
        let snap = self.picker_current.is_none()
            || self.picker_style != picker.config.style
            || self.picker_count != picker.items.len();
        let count = picker.items.len();
        let sb_target = self.picker_sb_drag_frac.unwrap_or_else(|| {
            if count > 1 {
                current as f32 / (count - 1) as f32
            } else {
                0.0
            }
        }) * PROGRESS_SPRING_SCALE;
        if snap || !self.picker_sb_pos_initialized {
            self.picker_sb_pos.value = sb_target;
            self.picker_sb_pos.velocity = 0.0;
            self.picker_sb_pos.retarget(sb_target);
            self.picker_sb_pos_initialized = true;
        } else {
            self.picker_sb_pos.retarget(sb_target);
        }
        if snap {
            self.picker_from.clear();
            self.picker_elapsed = self.picker_duration;
        } else if self.picker_current != Some(current) {
            let metrics = wallpaper_picker_metrics(
                &picker.config,
                picker.items.len(),
                model.width,
                model.height,
                look,
            );
            let previous = self.picker_current.unwrap_or(current);
            let from_slots = wallpaper_picker_slots(
                picker,
                layout.picker_area,
                metrics,
                Some(previous),
                self.picker_scroll_to,
                look,
            );
            self.picker_from = from_slots
                .into_iter()
                .map(|slot| (slot.result_index, slot.rect, slot.radius, slot.opacity))
                .collect();
            self.picker_duration = (look.ms(300.0) / 1000.0).max(0.001);
            self.picker_elapsed = 0.0;
        }
        self.picker_current = Some(current);
        self.picker_style.clone_from(&picker.config.style);
        self.picker_count = picker.items.len();
        self.picker_scroll_to = layout.picker_scroll_x;
    }

    fn picker_progress(&self) -> f32 {
        if self.picker_duration <= 0.0 {
            return 1.0;
        }
        let p = (self.picker_elapsed / self.picker_duration).clamp(0.0, 1.0);
        cubic_bezier_ease(p, 0.05, 0.7, 0.1, 1.0)
    }

    /// Retargets the tab springs at the model's mode and, on an actual
    /// switch, enters the new body from the direction of travel. Springs
    /// keep their value and velocity across a retarget, so tapping another
    /// tab mid-slide reverses from the current expansion.
    fn sync_tabs(&mut self, model: &LauncherModel, look: &LookConfig, travel: f32) {
        self.motion_scale = Self::scaled_motion_scale(look);
        if !self.tab_initialized {
            self.tab_width.clear();
            self.tab_alpha.clear();
            for mode in LauncherMode::TABS {
                let on = mode == model.mode;
                let width = if on { PROGRESS_SPRING_SCALE } else { 0.0 };
                let mut width_spring = Spring::new(
                    width,
                    bwliss_shell::motion::SpringSpec {
                        damping: 0.63,
                        stiffness: 800.0,
                    },
                );
                width_spring.retarget(width);
                self.tab_width.push((mode, width_spring));
                let alpha = if on { 1.0 } else { 0.0 };
                let mut alpha_spring = effects(alpha, MotionRole::FastEffects);
                alpha_spring.retarget(alpha);
                self.tab_alpha.push((mode, alpha_spring));
            }
            self.tab_initialized = true;
            self.tab_mode = Some(model.mode);
            self.mode_slide.retarget(0.0);
            self.mode_slide.snap();
            self.mode_fade.retarget(1.0);
            self.mode_fade.snap();
            return;
        }

        if self.tab_mode != Some(model.mode) {
            let prev = self.tab_mode.unwrap_or(LauncherMode::Apps);
            let direction = launcher_tab_direction(prev, model.mode);
            let distance = travel.max(1.0);
            // Preserve the outgoing body: it starts from the incoming
            // body's current rendered offset/fade (settled, or wherever an
            // interrupted entry had reached) and slides/fades out the way
            // the new body enters. A still-outgoing older body is dropped,
            // as in a two-page cross-slide.
            if let Some(previous) = self.last_model.clone() {
                let mut outgoing = previous;
                outgoing.hover = None;
                outgoing.pressed = None;
                self.outgoing_model = Some(outgoing);
                self.out_slide.value = self.mode_slide.value;
                self.out_slide.velocity = self.mode_slide.velocity;
                self.out_slide.retarget(-direction * distance);
                self.out_fade.value = self.mode_fade.value;
                self.out_fade.velocity = self.mode_fade.velocity;
                self.out_fade.retarget(0.0);
            }
            self.mode_slide.value = direction * distance;
            // Entry velocity: enough to feel like travel, reduced from
            // the old 160 factor so the body arrives gently instead of
            // shooting past the resting point (the perceived "bounce").
            self.mode_slide.velocity = -direction * 105.0 * (distance / 18.0).max(0.25);
            self.mode_slide.retarget(0.0);
            self.mode_fade.value = 0.0;
            self.mode_fade.velocity = 0.0;
            self.mode_fade.retarget(1.0);
            self.tab_mode = Some(model.mode);
        }

        for (mode, spring) in &mut self.tab_width {
            spring.retarget(if *mode == model.mode {
                PROGRESS_SPRING_SCALE
            } else {
                0.0
            });
        }
        for (mode, spring) in &mut self.tab_alpha {
            spring.retarget(if *mode == model.mode { 1.0 } else { 0.0 });
        }
    }

    pub fn is_animating(&self) -> bool {
        self.morph_active
            || !self.open.is_settled()
            || !self.content.is_settled()
            || !self.selection_y.is_settled()
            || !self.selection_alpha.is_settled()
            || self.layers.iter().any(|(_, spring)| !spring.is_settled())
            || self
                .tab_width
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .tab_alpha
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || !self.mode_slide.is_settled()
            || !self.mode_fade.is_settled()
            || self.tab_ripple_active()
            || !self.entrance_tabs.is_empty()
            || (self.outgoing_model.is_some()
                && (!self.out_slide.is_settled() || !self.out_fade.is_settled()))
            || (!self.picker_from.is_empty() && self.picker_elapsed < self.picker_duration)
            || (self.panel_initialized
                && (!self.panel_w.is_settled() || !self.panel_h.is_settled()))
            || self.picker_sb.is_animating()
            || (self.picker_sb_pos_initialized && !self.picker_sb_pos.is_settled())
            || !self.clip_enter.is_empty()
    }

    pub fn trigger_clip_enter(&mut self, indices: &[usize]) {
        for &index in indices {
            if let Some(entry) = self.clip_enter.iter_mut().find(|(i, _)| *i == index) {
                entry.1 = 0.0;
            } else {
                self.clip_enter.push((index, 0.0));
            }
        }
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.loading_t = (self.loading_t + dt.max(0.0) / 0.65) % 7.0;
        let was_animating = self.is_animating();
        if was_animating {
            if self.morph_active {
                if self.closing {
                    self.morph_elapsed = (self.morph_elapsed - dt.max(0.0)).max(0.0);
                    if self.morph_elapsed <= 0.0 {
                        self.closing = false;
                        self.morph_active = false;
                    }
                } else {
                    self.morph_elapsed =
                        (self.morph_elapsed + dt.max(0.0)).min(self.morph_duration);
                    if self.morph_elapsed >= self.morph_duration {
                        self.morph_active = false;
                    }
                }
            }
            self.open.step(dt);
            self.content.step(dt);
            self.selection_y.step(dt);
            self.selection_alpha.step(dt);
            for (_, spring) in &mut self.layers {
                spring.step(dt);
            }
            // Tab/body springs run on motion-scaled time; entrance delays
            // and the ripple carry pre-scaled durations, so they use raw dt.
            let tab_dt = dt / self.motion_scale.max(0.05);
            for (_, spring) in &mut self.tab_width {
                spring.step(tab_dt);
            }
            for (_, spring) in &mut self.tab_alpha {
                spring.step(tab_dt);
            }
            self.mode_slide.step(tab_dt);
            self.mode_fade.step(tab_dt);
            self.panel_w.step(tab_dt);
            self.panel_h.step(tab_dt);
            self.picker_sb.advance(dt);
            self.picker_sb_pos.step(tab_dt);
            if !self.clip_enter.is_empty() {
                let step = (dt.max(0.0) / (0.28 * self.motion_scale.max(0.05))).max(0.0);
                for (_, p) in &mut self.clip_enter {
                    *p = (*p + step).min(1.0);
                }
                self.clip_enter.retain(|(_, p)| *p < 1.0);
            }
            self.out_slide.step(tab_dt);
            self.out_fade.step(tab_dt);
            if self.outgoing_model.is_some()
                && self.out_fade.value <= 0.001
                && self.out_fade.is_settled()
            {
                self.outgoing_model = None;
                self.out_slide.retarget(0.0);
                self.out_slide.snap();
                self.out_fade.retarget(1.0);
                self.out_fade.snap();
            }
            if !self.entrance_tabs.is_empty() {
                self.entrance_elapsed += dt.max(0.0);
                let finished = self
                    .entrance_tabs
                    .iter()
                    .all(|(_, delay, duration)| self.entrance_elapsed >= *delay + *duration);
                if finished {
                    self.entrance_tabs.clear();
                }
            }
            if let Some(ripple) = self.tab_ripple.as_mut() {
                ripple.elapsed += dt.max(0.0);
            }
            if !self.picker_from.is_empty() {
                self.picker_elapsed += dt.max(0.0);
                if self.picker_elapsed >= self.picker_duration {
                    self.picker_from.clear();
                }
            }
            if self
                .tab_ripple
                .as_ref()
                .is_some_and(|ripple| ripple.is_finished())
            {
                self.tab_ripple = None;
            }
        }
        was_animating || self.is_animating()
    }

    pub fn snap(&mut self) {
        // Reduced-motion: an open snaps to its settled frame, a close to gone.
        if self.closing {
            self.morph_elapsed = 0.0;
        } else {
            self.morph_elapsed = self.morph_duration;
        }
        self.morph_active = false;
        self.closing = false;
        self.open.snap();
        self.content.snap();
        self.selection_y.snap();
        self.selection_alpha.snap();
        for (_, spring) in &mut self.layers {
            spring.snap();
        }
        for (_, spring) in &mut self.tab_width {
            spring.snap();
        }
        for (_, spring) in &mut self.tab_alpha {
            spring.snap();
        }
        self.mode_slide.retarget(0.0);
        self.mode_slide.snap();
        self.mode_fade.retarget(1.0);
        self.mode_fade.snap();
        self.tab_ripple = None;
        self.outgoing_model = None;
        self.out_slide.retarget(0.0);
        self.out_slide.snap();
        self.out_fade.retarget(1.0);
        self.out_fade.snap();
        self.entrance_pending = false;
        self.entrance_tabs.clear();
        self.entrance_elapsed = 0.0;
        self.picker_from.clear();
        self.picker_elapsed = self.picker_duration;
        self.panel_w.snap();
        self.panel_h.snap();
        self.panel_initialized = false;
        self.picker_sb.snap();
        self.picker_sb_pos.snap();
        self.picker_sb_drag_frac = None;
    }

    fn entrance_snapshot(&self) -> Vec<(LauncherMode, f32, f32)> {
        self.entrance_tabs
            .iter()
            .map(|(mode, delay, duration)| {
                let p = ((self.entrance_elapsed - *delay) / duration.max(0.001)).clamp(0.0, 1.0);
                (
                    *mode,
                    cubic_bezier_ease(p, 0.38, 1.19, 0.22, 1.0),
                    lucid_out_cubic(p),
                )
            })
            .collect()
    }

    pub fn snapshot(&self) -> LauncherAnim {
        LauncherAnim {
            open: self.open.value / PROGRESS_SPRING_SCALE,
            morph: self.morph_progress(),
            content: self.content_progress(),
            selection_y: self.selection_y.value,
            selection_alpha: self.selection_alpha.value,
            layers: self
                .layers
                .iter()
                .map(|(entry, spring)| (*entry, spring.value))
                .collect(),
            loading_t: self.loading_t,
            tab_expansions: self
                .tab_width
                .iter()
                .map(|(mode, spring)| (*mode, spring.value / PROGRESS_SPRING_SCALE))
                .collect(),
            tab_alphas: self
                .tab_alpha
                .iter()
                .map(|(mode, spring)| (*mode, spring.value))
                .collect(),
            content_slide_x: self.mode_slide.value,
            content_fade: self.mode_fade.value.clamp(0.0, 1.0),
            tab_ripple: self.tab_ripple.filter(|ripple| !ripple.is_finished()),
            tab_entrance: self.entrance_snapshot(),
            outgoing: self
                .outgoing_model
                .as_ref()
                .filter(|_| self.out_fade.value > 0.0005 || !self.out_fade.is_settled())
                .map(|model| LauncherOutgoingAnim {
                    model: model.clone(),
                    slide_x: self.out_slide.value,
                    fade: self.out_fade.value.clamp(0.0, 1.0),
                }),
            picker_from: self.picker_from.clone(),
            picker_t: self.picker_progress(),
            panel_w: self.panel_initialized.then_some(self.panel_w.value),
            panel_h: self.panel_initialized.then_some(self.panel_h.value),
            picker_sb_hover: self.picker_sb.progress().0,
            picker_sb_press: self.picker_sb.progress().1,
            picker_sb_pos: self
                .picker_sb_pos_initialized
                .then_some((self.picker_sb_pos.value / PROGRESS_SPRING_SCALE).clamp(0.0, 1.0)),
            clip_enter: self.clip_enter.clone(),
        }
    }
}
#[allow(dead_code)]
pub fn launcher_scene(model: &LauncherModel) -> Scene {
    launcher_scene_with_palette(model, &ThemePalette::default())
}

pub fn launcher_scene_with_palette(model: &LauncherModel, palette: &ThemePalette) -> Scene {
    launcher_scene_animated_with_look(
        model,
        palette,
        &LauncherAnim::snap(model),
        &LookConfig::default(),
    )
}

#[allow(dead_code)]
pub fn launcher_scene_animated(
    model: &LauncherModel,
    palette: &ThemePalette,
    anim: &LauncherAnim,
) -> Scene {
    launcher_scene_animated_with_look(model, palette, anim, &LookConfig::default())
}

pub fn launcher_scene_animated_with_look(
    model: &LauncherModel,
    palette: &ThemePalette,
    anim: &LauncherAnim,
    look: &LookConfig,
) -> Scene {
    let palette = Palette::from_theme_with_glass(palette, look.glass_alpha);
    launcher_scene_in(model, &palette, anim, look)
}

/// Where a launcher morph starts: the dock slab, a bar strip, or a hidden-dock
/// edge sliver. The caller supplies the screen-space rect and its corner data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherMorphOrigin {
    pub rect: Rect,
    pub radius: f32,
    /// Square bottom corners, as on a notch dock or a bottom-edge origin.
    pub square_bottom: bool,
}

/// Interpolate the morphing panel bounds between origin and settled panel.
#[must_use]
pub fn launcher_morph_rect(origin: Rect, end: Rect, progress: f32) -> Rect {
    let progress = progress.clamp(0.0, 1.0);
    let between = |start: f32, finish: f32| start + (finish - start) * progress;
    Rect {
        x: between(origin.x, end.x),
        y: between(origin.y, end.y),
        w: between(origin.w, end.w).max(1.0),
        h: between(origin.h, end.h).max(1.0),
    }
}

/// Per-corner interpolated radius for the morphing panel.
#[must_use]
pub fn launcher_morph_radii(
    origin_radius: f32,
    end_radius: f32,
    square_bottom: bool,
    width: f32,
    height: f32,
    progress: f32,
) -> [f32; 4] {
    let progress = progress.clamp(0.0, 1.0);
    let limit = width.min(height).max(1.0) * 0.5;
    let radius = (origin_radius + (end_radius - origin_radius) * progress).clamp(0.0, limit);
    if square_bottom {
        [radius, radius, 0.0, 0.0]
    } else {
        [radius; 4]
    }
}

pub(super) fn launcher_panel_radius(look: &LookConfig) -> f32 {
    look.rad(28.0).max(0.0)
}

/// Paints the preserved outgoing body (previous mode's search + results)
/// into `scene`, or does nothing when no switch is in flight.
fn paint_launcher_outgoing(
    scene: &mut Scene,
    palette: &Palette,
    outgoing: &LauncherOutgoingAnim,
    look: &LookConfig,
) {
    let layout = launcher_layout_for_model(&outgoing.model, look);
    let mut anim = LauncherAnim::snap(&outgoing.model);
    let selected_y = outgoing.model.selected_entry.and_then(|entry| {
        layout
            .row_rects
            .iter()
            .find(|(candidate, _)| *candidate == entry)
            .map(|(_, rect)| rect.y)
    });
    anim.selection_y = selected_y.unwrap_or(layout.panel.y);
    anim.selection_alpha = if selected_y.is_some() { 1.0 } else { 0.0 };
    paint_launcher_body(scene, palette, &outgoing.model, &layout, &anim, look);
}

#[must_use]
pub fn docked_launcher_origin(dock: Rect, look: &LookConfig) -> LauncherMorphOrigin {
    LauncherMorphOrigin {
        rect: dock,
        radius: look.dock_item_radius(),
        square_bottom: look.dock.style == "notch",
    }
}

/// Settled panel rect relative to a dock origin: bottom-aligned to the dock.
#[must_use]
pub fn docked_launcher_end_rect(model: &LauncherModel, look: &LookConfig, dock: Rect) -> Rect {
    let layout = launcher_layout_for_model(model, look);
    let offset = dock.bottom() - layout.panel.bottom();
    Rect {
        x: layout.panel.x,
        y: layout.panel.y + offset,
        w: layout.panel.w,
        h: layout.panel.h,
    }
}

pub fn docked_launcher_offset(model: &LauncherModel, dock: Rect, look: &LookConfig) -> f32 {
    let panel = launcher_layout_for_model(model, look).panel;
    dock.bottom() - panel.bottom()
}

/// Morph scene for an arbitrary origin rect (bottom dock, top/bottom bar or
/// hidden-dock slit) to a settled panel rect. This is the general form used by
/// [`docked_launcher_scene`]; integrations can choose `end_panel` to anchor the
/// settled launcher to a bar or screen edge.
pub fn launcher_morph_scene(
    model: &LauncherModel,
    theme: &ThemePalette,
    anim: &LauncherAnim,
    look: &LookConfig,
    origin: LauncherMorphOrigin,
    end_panel: Rect,
) -> Scene {
    let palette = Palette::from_theme_with_glass(theme, look.glass_alpha);
    let layout = launcher_layout_for_model(model, look);
    let progress = anim.morph.clamp(0.0, 1.0);
    // Mode-switch size morph rides the dock morph's end rect: the panel
    // springs between settled sizes, anchored to the end rect's bottom
    // edge so it stays seated on the dock/bar while it resizes.
    let end_panel = match (anim.panel_w, anim.panel_h) {
        (Some(w), Some(h)) => Rect {
            x: end_panel.cx() - w.max(1.0) * 0.5,
            y: end_panel.bottom() - h.max(1.0),
            w: w.max(1.0),
            h: h.max(1.0),
        },
        _ => end_panel,
    };
    let panel = launcher_morph_rect(origin.rect, end_panel, progress);
    let end_radius = launcher_panel_radius(look).min(end_panel.h * 0.5);
    let radii = launcher_morph_radii(
        origin.radius,
        end_radius,
        origin.square_bottom,
        panel.w,
        panel.h,
        progress,
    );
    let mut scene = Scene::new([0.0; 4]);
    scene.rects.push(RectItem {
        x: panel.x,
        y: panel.y,
        w: panel.w,
        h: panel.h,
        radii,
        fill: with_alpha(palette.container, palette.glass_alpha),
        border: (look.bar.outline_width > 0.0)
            .then(|| (look.bar.outline_width, dock_outline_color(&palette, look))),
        mask: Default::default(),
    });
    let content_alpha = anim.content.clamp(0.0, 1.0);
    if content_alpha > 0.0005 {
        // The head (tab row) stays put while the body slides/fades in on a
        // mode switch, so the two are composed separately.
        let mut head = Scene::new([0.0; 4]);
        paint_launcher_mode_bar(&mut head, &palette, model, &layout, anim, look);
        let mut body = Scene::new([0.0; 4]);
        paint_launcher_body(&mut body, &palette, model, &layout, anim, look);
        let mut outgoing_scene = Scene::new([0.0; 4]);
        if let Some(outgoing) = &anim.outgoing {
            paint_launcher_outgoing(&mut outgoing_scene, &palette, outgoing, look);
        }
        let dx = end_panel.x - layout.panel.x;
        let dy = end_panel.y - layout.panel.y;
        let body_alpha = content_alpha * anim.content_fade.clamp(0.0, 1.0);
        let body_offset = (dx + anim.content_slide_x, dy);
        let outgoing_alpha = anim.outgoing.as_ref().map_or(0.0, |outgoing| {
            content_alpha * outgoing.fade.clamp(0.0, 1.0)
        });
        let outgoing_offset = (
            dx + anim
                .outgoing
                .as_ref()
                .map_or(0.0, |outgoing| outgoing.slide_x),
            dy,
        );
        if content_alpha < 0.98 {
            let mut foreground = Scene::new([0.; 4]);
            foreground.append_transformed(
                &head,
                (dx, dy + (1.0 - content_alpha) * look.dp(12.0)),
                content_alpha,
            );
            foreground.append_transformed(
                &outgoing_scene,
                (
                    outgoing_offset.0,
                    dy + (1.0 - content_alpha) * look.dp(12.0),
                ),
                outgoing_alpha,
            );
            foreground.append_transformed(
                &body,
                (body_offset.0, dy + (1.0 - content_alpha) * look.dp(12.0)),
                body_alpha,
            );
            scene.blur_foreground(
                foreground,
                (1.0 - content_alpha) * look.dp(LAUNCHER_MORPH_BLUR),
            );
        } else {
            scene.append_transformed(&head, (dx, dy), content_alpha);
            scene.append_transformed(&outgoing_scene, outgoing_offset, outgoing_alpha);
            scene.append_transformed(&body, body_offset, body_alpha);
        }
    }
    scene.clip = Some([panel.x, panel.y, panel.w, panel.h]);
    scene
}

pub fn docked_launcher_scene(
    model: &LauncherModel,
    theme: &ThemePalette,
    anim: &LauncherAnim,
    look: &LookConfig,
    dock: Rect,
) -> Scene {
    let origin = docked_launcher_origin(dock, look);
    let end_panel = docked_launcher_end_rect(model, look, dock);
    launcher_morph_scene(model, theme, anim, look, origin, end_panel)
}

pub(super) fn launcher_scene_in(
    model: &LauncherModel,
    palette: &Palette,
    anim: &LauncherAnim,
    look: &LookConfig,
) -> Scene {
    let layout = launcher_layout_for_model(model, look);
    let mut scene = Scene::new([0.0; 4]);

    let content_alpha = anim.content.clamp(0.0, 1.0);
    let open_t = anim.open.clamp(0.0, 1.0);
    let rise = (1.0 - open_t) * 12.0;
    let scale = (0.96 + 0.04 * open_t).clamp(0.94, 1.04);
    // Mode/content size morph: the panel springs between settled sizes,
    // centred on the settled panel centre; the clip below follows it, so
    // incoming content is revealed as the panel grows into its new mode.
    let (panel_w, panel_h) = match (anim.panel_w, anim.panel_h) {
        (Some(w), Some(h)) => (w.max(1.0), h.max(1.0)),
        _ => (layout.panel.w, layout.panel.h),
    };
    let panel = Rect {
        x: layout.panel.cx() - panel_w * scale * 0.5,
        y: layout.panel.cy() - panel_h * scale * 0.5 + rise,
        w: panel_w * scale,
        h: panel_h * scale,
    };
    let panel_radius = (launcher_panel_radius(look) * scale).clamp(0.0, panel.w.min(panel.h) * 0.5);
    scene.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        panel_radius,
        1.0,
        with_alpha(palette.container, palette.glass_alpha * content_alpha),
        with_alpha(palette.on_surface, 0.08 * content_alpha),
    );

    let mut head = Scene::new(hex(0x000000, 0.0));
    paint_launcher_mode_bar(&mut head, palette, model, &layout, anim, look);
    let mut body = Scene::new(hex(0x000000, 0.0));
    paint_launcher_body(&mut body, palette, model, &layout, anim, look);
    let mut outgoing_scene = Scene::new(hex(0x000000, 0.0));
    if let Some(outgoing) = &anim.outgoing {
        paint_launcher_outgoing(&mut outgoing_scene, palette, outgoing, look);
    }
    let offset = (0.0, rise);
    let body_alpha = content_alpha * anim.content_fade.clamp(0.0, 1.0);
    let body_offset = (anim.content_slide_x, rise);
    let outgoing_alpha = anim.outgoing.as_ref().map_or(0.0, |outgoing| {
        content_alpha * outgoing.fade.clamp(0.0, 1.0)
    });
    let outgoing_offset = (
        anim.outgoing
            .as_ref()
            .map_or(0.0, |outgoing| outgoing.slide_x),
        rise,
    );
    if content_alpha > 0. && content_alpha < 0.98 {
        let mut foreground = Scene::new([0.; 4]);
        foreground.append_transformed(&head, offset, content_alpha);
        foreground.append_transformed(&outgoing_scene, outgoing_offset, outgoing_alpha);
        foreground.append_transformed(&body, body_offset, body_alpha);
        scene.blur_foreground(
            foreground,
            (1. - content_alpha) * look.dp(LAUNCHER_MORPH_BLUR),
        );
    } else {
        scene.append_transformed(&head, offset, content_alpha);
        scene.append_transformed(&outgoing_scene, outgoing_offset, outgoing_alpha);
        scene.append_transformed(&body, body_offset, body_alpha);
    }
    // The sliding body enters from outside the panel edge; clip it there.
    scene.clip = Some([panel.x, panel.y, panel.w, panel.h]);
    scene
}
