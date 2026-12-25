// SPDX-License-Identifier: MPL-2.0
//! Bar spring animations, easing curves and morph shape helpers.

use super::*;

/// Animated values consumed by the bar painter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PillAnim {
    /// State-layer opacity in `0..=STATE_PRESSED`.
    pub layer: f32,
    /// Press progress in `0..1` (spatial spring, may overshoot slightly).
    pub press: f32,
}

/// Lucid `Workspaces.qml` `focusShapes` order.
pub const FULL_FOCUS_SHAPE_IDS: [&str; 18] = [
    "slanted",
    "oval",
    "pill",
    "triangle",
    "arrow",
    "diamond",
    "pentagon",
    "gem",
    "verySunny",
    "sunny",
    "cookie4",
    "cookie6",
    "cookie7",
    "cookie9",
    "cookie12",
    "clover4",
    "softBurst",
    "ghostish",
];

pub fn full_focus_shape_pool() -> &'static [MaterialShape; 18] {
    static POOL: OnceLock<[MaterialShape; 18]> = OnceLock::new();
    POOL.get_or_init(|| {
        FULL_FOCUS_SHAPE_IDS.map(|id| {
            MaterialShape::from_id(id).expect("focusShapes id must exist in MaterialShape")
        })
    })
}

pub fn workspace_mark_scale(focused: bool, occupied: bool) -> f32 {
    if focused {
        2.0 / 3.0
    } else if occupied {
        1.0 / 3.0
    } else {
        0.25
    }
}

pub fn deal_focus_shape(previous: Option<MaterialShape>, counter: &mut usize) -> MaterialShape {
    let pool = full_focus_shape_pool();
    for _ in 0..pool.len() {
        let shape = pool[*counter % pool.len()];
        *counter = counter.wrapping_add(1);
        if Some(shape) != previous {
            return shape;
        }
    }
    pool[0]
}

pub fn cubic_bezier_ease(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = js_round(x.clamp(0.0, 1.0) * 10000.0) / 10000.0;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bezier = |t: f32, a: f32, b: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if bezier(mid, x1, x2) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let t = (lo + hi) * 0.5;
    bezier(t, y1, y2)
}

/// Lucid `Theme.curveDefaultSpatial = [0.38, 1.21, 0.22, 1, 1, 1]`.
pub fn lucid_default_spatial_curve(x: f32) -> f32 {
    cubic_bezier_ease(x, 0.38, 1.21, 0.22, 1.0)
}

/// Lucid dock `morphCurve = [0.4, 0, 0.2, 1, 1, 1]`.
pub fn lucid_morph_curve(x: f32) -> f32 {
    cubic_bezier_ease(x, 0.4, 0.0, 0.2, 1.0)
}

pub fn lucid_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn mix_radial(
    a: &[f32; RADIAL_SAMPLES],
    b: &[f32; RADIAL_SAMPLES],
    t: f32,
) -> [f32; RADIAL_SAMPLES] {
    let mut out = [0.0; RADIAL_SAMPLES];
    for i in 0..RADIAL_SAMPLES {
        out[i] = a[i] + (b[i] - a[i]) * t;
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceAnim {
    pub id: u32,
    /// Dot↔active-pill width progress (spatial).
    pub focus: f32,
    /// Occupied/empty→primary colour progress (effects).
    pub color: f32,
    /// State-layer opacity (effects).
    pub layer: f32,
    /// Filled run-surface opacity (`0..=1`, OutCubic).
    pub run: f32,
    pub shape_from: MaterialShape,
    pub shape_to: MaterialShape,
    /// Eased morph progress (Lucid curveDefaultSpatial, may overshoot).
    pub shape_progress: f32,
    pub shape_morphing: bool,
    /// When a morph was interrupted mid-flight, the exact current outline's
    /// radial samples; the next morph starts from these instead of snapping.
    pub shape_radial_from: Option<[f32; RADIAL_SAMPLES]>,
    /// Animated mark size as a fraction of the Lucid workspace cell size.
    pub mark_scale: f32,
    /// Quiet-to-strong mark ink progress (`0..=1`, Lucid 200 ms OutCubic).
    pub ink: f32,
}

impl Default for WorkspaceAnim {
    fn default() -> Self {
        Self {
            id: 0,
            focus: 0.0,
            color: 0.0,
            layer: 0.0,
            run: 0.0,
            shape_from: MaterialShape::Circle,
            shape_to: MaterialShape::Circle,
            shape_progress: 1.0,
            shape_morphing: false,
            shape_radial_from: None,
            mark_scale: 0.0,
            ink: 0.0,
        }
    }
}

const BAR_MODULE_COUNT: usize = FullModuleKey::Power as usize + 1;

pub(crate) fn hovered_module(hit: Option<BarHit>) -> Option<FullModuleKey> {
    Some(match hit? {
        BarHit::Launcher => FullModuleKey::Start,
        BarHit::Workspaces | BarHit::Workspace(_) => FullModuleKey::Workspaces,
        BarHit::Media => FullModuleKey::Media,
        BarHit::Tray(_) => FullModuleKey::Tray,
        BarHit::Clock | BarHit::Configure => FullModuleKey::Clock,
        BarHit::Notifications => FullModuleKey::Notifications,
        BarHit::System | BarHit::KeyboardLayout => FullModuleKey::System,
        BarHit::Window => FullModuleKey::Window,
        BarHit::Apps => FullModuleKey::Apps,
        BarHit::Privacy => FullModuleKey::Privacy,
        BarHit::Power => FullModuleKey::Power,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarAnim {
    pub module_growth: [f32; BAR_MODULE_COUNT],
    pub launcher: PillAnim,
    pub configure: PillAnim,
    pub media: PillAnim,
    pub media_play_press: f32,
    pub media_play_layer: f32,
    pub media_prev_press: f32,
    pub media_prev_layer: f32,
    pub media_next_press: f32,
    pub media_next_layer: f32,
    /// Animated extra title-slot width while a player/title switch settles
    /// (ease from the previous width to the new one, slight overshoot).
    pub media_width_delta: f32,
    /// Bar-media marquee scroll offset in px (0 when inactive/paused).
    pub media_marquee_offset: f32,
    /// Marquee segment width (title + separator) in px, 0 when inactive.
    pub media_marquee_segment: f32,
    /// Active-window marquee scroll offset in px (0 when inactive).
    pub window_marquee_offset: f32,
    /// Active-window marquee segment width (title + separator) in px, 0 when inactive.
    pub window_marquee_segment: f32,
    /// Active-window slide-in progress (`1.0` at change -> `0.0` settled).
    pub window_title_slide: f32,
    pub window_icon_slide: f32,
    /// Animated Material Symbols FILL for the bar power/battery icon.
    pub battery_icon_fill: f32,
    pub notifications: PillAnim,
    pub notification_badge: Option<(u32, bool, f32)>,
    pub system: PillAnim,
    pub tray: PillAnim,
    pub workspaces: Vec<WorkspaceAnim>,
    /// Workspaces row hover / numbers reveal tween (`0..=1`, OutCubic).
    pub row_hover: f32,
    /// Slot whose width includes `lit_grow * row_hover`.
    pub grow_slot: Option<usize>,
    /// Slot covered by the accent active pill (focused or hovered).
    pub lit_slot: Option<usize>,
    /// Per-slot hover growth in `0..=1` (Lucid 300 ms OutCubic width).
    pub slot_growth: Vec<f32>,
    /// Animated active pill rect in workspaces dots-row coordinates.
    pub pill: Option<Rect>,
}

/// Bar-media marquee offset: 0 during the hold, then constant-speed
/// scroll wrapping over the segment. Speed is in px/s (callers stamp
/// 1dp/35ms through `look.bar_dp`), hold in seconds.
pub fn marquee_offset(elapsed: f32, segment_w: f32, speed: f32, hold: f32) -> f32 {
    glint::marquee::marquee_offset(elapsed, segment_w, speed, hold)
}

pub fn state_layer_target(hovered: bool, pressed: bool) -> f32 {
    if pressed {
        STATE_PRESSED
    } else if hovered {
        STATE_HOVER
    } else {
        0.0
    }
}

/// Press corner morph for pill-shaped buttons: the pressed target is
/// a size-aware fraction of the rest radius (see
/// `glint::widgets::press_corner_radius`), with the pill's height as
/// the smaller side.
pub fn pressed_radius(full: f32, press: f32) -> f32 {
    glint::widgets::press_corner_radius(full, full * 2.0, press)
}

pub fn battery_icon_fill_target(battery: Option<BarBattery>, percent: Option<u8>) -> f32 {
    if matches!(battery, Some(BarBattery::Charging)) || percent.is_some_and(|value| value >= 95) {
        1.0
    } else {
        0.0
    }
}

impl BarAnim {
    pub fn snap(model: &BarModel) -> Self {
        let mut anim = Self::snap_parts(model.hover, model.pressed, &model.workspaces);
        anim.battery_icon_fill =
            battery_icon_fill_target(model.status.battery, model.status.battery_percent);
        anim
    }

    /// Static snapshot for a full-style bar on a given look (no motion).
    #[allow(dead_code)]
    pub fn snap_with_look(model: &BarModel, look: &LookConfig) -> Self {
        let mut anim = Self::snap_parts(model.hover, model.pressed, &model.workspaces);
        anim.battery_icon_fill =
            battery_icon_fill_target(model.status.battery, model.status.battery_percent);
        let slot_count = full_workspace_slot_count(&model.workspaces, look);
        let (grow, grow_slot) = workspace_hover_grow(model, look);
        let row_hovered = matches!(model.hover, Some(BarHit::Workspaces | BarHit::Workspace(_)));
        let focused = focused_slot(&model.workspaces, slot_count);
        let hovered = match model.hover {
            Some(BarHit::Workspace(id)) => {
                let idx = id.saturating_sub(1) as usize;
                (id >= 1 && idx < slot_count).then_some(idx)
            }
            _ => None,
        };
        anim.row_hover = if row_hovered { 1.0 } else { 0.0 };
        anim.grow_slot = grow_slot;
        anim.lit_slot = if row_hovered {
            hovered.or(focused)
        } else {
            focused
        };
        let _ = grow;
        anim.slot_growth = vec![0.0; slot_count];
        if let Some(slot) = grow_slot {
            if let Some(value) = anim.slot_growth.get_mut(slot) {
                *value = 1.0;
            }
        }
        let pool = full_focus_shape_pool();
        for workspace in anim.workspaces.iter_mut() {
            let occupied = model
                .workspaces
                .workspaces
                .iter()
                .find(|w| w.id == workspace.id)
                .is_some_and(|w| w.occupied);
            workspace.run = if occupied { 1.0 } else { 0.0 };
            let shape = if workspace.focus >= 0.5 {
                pool[0]
            } else if occupied {
                MaterialShape::Square
            } else {
                MaterialShape::Circle
            };
            workspace.shape_from = shape;
            workspace.shape_to = shape;
            workspace.shape_progress = 1.0;
            workspace.shape_morphing = false;
            workspace.shape_radial_from = None;
        }
        anim
    }

    pub fn snap_parts(
        hover: Option<BarHit>,
        pressed: Option<BarHit>,
        workspaces: &WorkspaceBar,
    ) -> Self {
        let pill = |hit: BarHit| PillAnim {
            layer: state_layer_target(hover == Some(hit), pressed == Some(hit)),
            press: if pressed == Some(hit) { 1.0 } else { 0.0 },
        };
        let workspace_anims = workspaces
            .workspaces
            .iter()
            .take(MAX_VISIBLE_WORKSPACES)
            .map(|workspace| {
                let hit = BarHit::Workspace(workspace.id);
                let focus = if workspace.focused { 1.0 } else { 0.0 };
                let shape = if workspace.focused {
                    MaterialShape::Circle
                } else if workspace.occupied {
                    MaterialShape::Square
                } else {
                    MaterialShape::Circle
                };
                WorkspaceAnim {
                    id: workspace.id,
                    focus,
                    color: focus,
                    layer: state_layer_target(hover == Some(hit), pressed == Some(hit)),
                    run: if workspace.occupied { 1.0 } else { 0.0 },
                    shape_from: shape,
                    shape_to: shape,
                    shape_progress: 1.0,
                    shape_morphing: false,
                    shape_radial_from: None,
                    mark_scale: workspace_mark_scale(workspace.focused, workspace.occupied),
                    ink: if workspace.focused || workspace.occupied {
                        1.0
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        let tray_layer = state_layer_target(
            matches!(hover, Some(BarHit::Tray(_))),
            matches!(pressed, Some(BarHit::Tray(_))),
        );
        let mut module_growth = [0.0; BAR_MODULE_COUNT];
        if let Some(key) = hovered_module(hover) {
            module_growth[key as usize] = 1.0;
        }
        Self {
            module_growth,
            launcher: pill(BarHit::Launcher),
            configure: pill(BarHit::Configure),
            media: pill(BarHit::Media),
            media_play_press: 0.0,
            media_play_layer: 0.0,
            media_prev_press: 0.0,
            media_prev_layer: 0.0,
            media_next_press: 0.0,
            media_next_layer: 0.0,
            media_width_delta: 0.0,
            media_marquee_offset: 0.0,
            media_marquee_segment: 0.0,
            window_marquee_offset: 0.0,
            window_marquee_segment: 0.0,
            window_title_slide: 0.0,
            window_icon_slide: 0.0,
            battery_icon_fill: 0.0,
            notifications: pill(BarHit::Notifications),
            notification_badge: None,
            system: pill(BarHit::System),
            tray: PillAnim {
                layer: tray_layer,
                press: if matches!(pressed, Some(BarHit::Tray(_))) {
                    1.0
                } else {
                    0.0
                },
            },
            workspaces: workspace_anims,
            row_hover: 0.0,
            grow_slot: None,
            lit_slot: None,
            slot_growth: Vec::new(),
            pill: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PillSprings {
    pub layer: Spring,
    pub press: Spring,
}

impl PillSprings {
    pub fn new() -> Self {
        Self {
            layer: effects(0.0, MotionRole::FastEffects),
            press: spatial(0.0, MotionRole::FastSpatial),
        }
    }

    pub fn retarget(&mut self, hovered: bool, pressed: bool) {
        self.layer.retarget(state_layer_target(hovered, pressed));
        self.press
            .retarget(if pressed { PROGRESS_SPRING_SCALE } else { 0.0 });
    }

    pub fn is_animating(&self) -> bool {
        !self.layer.is_settled() || !self.press.is_settled()
    }

    pub fn step(&mut self, dt: f32) {
        self.layer.step(dt);
        self.press.step(dt);
    }

    pub fn snap(&mut self) {
        self.layer.snap();
        self.press.snap();
    }

    pub fn snapshot(&self) -> PillAnim {
        PillAnim {
            layer: self.layer.value,
            press: self.press.value / PROGRESS_SPRING_SCALE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EaseCurve {
    OutCubic,
    Standard,
    DefaultSpatial,
    EmphasizedDecel,
}

impl EaseCurve {
    pub fn ease(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::OutCubic => lucid_out_cubic(t),
            // Lucid `Theme.curveStandard = [0.2, 0, 0, 1, 1, 1]`.
            Self::Standard => cubic_bezier_ease(t, 0.2, 0.0, 0.0, 1.0),
            Self::DefaultSpatial => lucid_default_spatial_curve(t),
            // Lucid `Theme.curveEmphasizedDecel = [0.05, 0.7, 0.1, 1, 1, 1]`.
            Self::EmphasizedDecel => cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EaseTween {
    pub value: f32,
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub curve: EaseCurve,
    pub active: bool,
}

impl EaseTween {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            elapsed: 0.0,
            duration: 0.0,
            curve: EaseCurve::OutCubic,
            active: false,
        }
    }

    pub fn set_value(&mut self, value: f32) {
        self.value = value;
        self.from = value;
        self.to = value;
        self.elapsed = 0.0;
        self.duration = 0.0;
        self.active = false;
    }

    pub fn retarget(&mut self, to: f32, duration: f32) {
        self.retarget_with_curve(to, duration, EaseCurve::OutCubic);
    }

    pub fn retarget_with_curve(&mut self, to: f32, duration: f32, curve: EaseCurve) {
        if (self.to - to).abs() < 1e-5 && (self.active || (self.value - to).abs() < 1e-5) {
            return;
        }
        self.curve = curve;
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = duration.max(0.0);
        if self.duration <= 0.0 || (self.value - to).abs() < 1e-6 {
            self.value = to;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    pub fn restart_with_curve(&mut self, to: f32, duration: f32, curve: EaseCurve) {
        self.curve = curve;
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = duration.max(0.0);
        if self.duration <= 0.0 || (self.value - to).abs() < 1e-6 {
            self.value = to;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    pub fn advance(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= self.duration || self.duration <= 0.0 {
            self.value = self.to;
            self.active = false;
        } else {
            let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
            self.value = self.from + (self.to - self.from) * self.curve.ease(t);
        }
    }

    pub fn is_animating(&self) -> bool {
        self.active
    }

    pub fn snap(&mut self) {
        self.value = self.to;
        self.elapsed = self.duration;
        self.active = false;
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceSprings {
    pub focus: Spring,
    pub color: Spring,
    pub layer: Spring,
    pub run: EaseTween,
    pub ink: EaseTween,
    pub shape_from: MaterialShape,
    pub shape_to: MaterialShape,
    pub shape_progress: f32,
    pub shape_radial_from: Option<[f32; RADIAL_SAMPLES]>,
    pub shape_elapsed: f32,
    pub shape_duration: f32,
    pub shape_settled: bool,
    pub mark_from: f32,
    pub mark_to: f32,
    pub focus_shape: Option<MaterialShape>,
    pub last_focused: bool,
    pub last_occupied: bool,
}

impl WorkspaceSprings {
    pub fn new(workspace: &BarWorkspace, layer: f32, counter: &mut usize) -> Self {
        let focus = if workspace.focused { 1.0 } else { 0.0 };
        let focus_shape = if workspace.focused {
            Some(deal_focus_shape(None, counter))
        } else {
            None
        };
        let shape = if workspace.focused {
            focus_shape.unwrap_or(MaterialShape::Circle)
        } else if workspace.occupied {
            MaterialShape::Square
        } else {
            MaterialShape::Circle
        };
        let mark = workspace_mark_scale(workspace.focused, workspace.occupied);
        Self {
            focus: spatial(focus * PROGRESS_SPRING_SCALE, MotionRole::FastSpatial),
            color: effects(focus, MotionRole::FastEffects),
            layer: effects(layer, MotionRole::FastEffects),
            run: EaseTween::new(if workspace.occupied { 1.0 } else { 0.0 }),
            ink: EaseTween::new(if workspace.focused || workspace.occupied {
                1.0
            } else {
                0.0
            }),
            shape_from: shape,
            shape_to: shape,
            shape_progress: 1.0,
            shape_radial_from: None,
            shape_elapsed: 0.0,
            shape_duration: 0.0,
            shape_settled: true,
            mark_from: mark,
            mark_to: mark,
            focus_shape,
            last_focused: workspace.focused,
            last_occupied: workspace.occupied,
        }
    }

    pub fn current_shape_radii(&self) -> [f32; RADIAL_SAMPLES] {
        if let Some(from) = self.shape_radial_from {
            mix_radial(&from, &self.shape_to.radii(), self.shape_progress)
        } else {
            let outline =
                shapes::Morph::new(self.shape_from, self.shape_to).outline(self.shape_progress);
            let profile = outline.radial_profile(RADIAL_SAMPLES);
            let mut radii = [0.0; RADIAL_SAMPLES];
            if profile.len() == RADIAL_SAMPLES {
                radii.copy_from_slice(&profile);
            } else {
                radii = self.shape_to.radii();
            }
            radii
        }
    }

    pub fn current_mark_scale(&self) -> f32 {
        if self.shape_settled {
            self.mark_to
        } else {
            self.mark_from + (self.mark_to - self.mark_from) * self.shape_progress
        }
    }

    pub fn finish_shape(&mut self) {
        self.shape_progress = 1.0;
        self.shape_from = self.shape_to;
        self.shape_radial_from = None;
        self.shape_elapsed = self.shape_duration;
        self.shape_settled = true;
        self.mark_from = self.mark_to;
    }

    pub fn start_shape_morph(&mut self, target: MaterialShape, duration: f32) {
        if target == self.shape_to && self.shape_settled {
            return;
        }
        if target == self.shape_to && !self.shape_settled {
            return;
        }
        let interrupted = !self.shape_settled;
        let radial = if interrupted {
            Some(self.current_shape_radii())
        } else {
            None
        };
        let from = self.shape_to;
        self.shape_from = from;
        self.shape_radial_from = radial;
        self.shape_to = target;
        self.shape_progress = 0.0;
        self.shape_elapsed = 0.0;
        self.shape_duration = duration.max(0.0);
        self.shape_settled = false;
        if self.shape_duration <= 0.0 {
            self.finish_shape();
        }
    }

    pub fn retarget(
        &mut self,
        workspace: &BarWorkspace,
        layer: f32,
        counter: &mut usize,
        run_duration: f32,
        morph_duration: f32,
        ink_duration: f32,
    ) {
        let focus = if workspace.focused { 1.0 } else { 0.0 };
        self.focus.retarget(focus * PROGRESS_SPRING_SCALE);
        self.color.retarget(focus);
        self.layer.retarget(layer);
        self.run
            .retarget(if workspace.occupied { 1.0 } else { 0.0 }, run_duration);
        self.ink.retarget(
            if workspace.focused || workspace.occupied {
                1.0
            } else {
                0.0
            },
            ink_duration,
        );
        if workspace.focused && !self.last_focused {
            let next = deal_focus_shape(self.focus_shape, counter);
            self.focus_shape = Some(next);
        }
        let target = if workspace.focused {
            self.focus_shape.unwrap_or_else(|| {
                let next = deal_focus_shape(self.focus_shape, counter);
                self.focus_shape = Some(next);
                next
            })
        } else if workspace.occupied {
            MaterialShape::Square
        } else {
            MaterialShape::Circle
        };
        let target_mark = workspace_mark_scale(workspace.focused, workspace.occupied);
        if target != self.shape_to {
            self.mark_from = self.current_mark_scale();
            self.mark_to = target_mark;
            self.start_shape_morph(target, morph_duration);
        } else if (self.mark_to - target_mark).abs() > 1e-6 {
            self.mark_from = target_mark;
            self.mark_to = target_mark;
        }
        self.last_focused = workspace.focused;
        self.last_occupied = workspace.occupied;
    }

    pub fn is_animating(&self) -> bool {
        !self.focus.is_settled()
            || !self.color.is_settled()
            || !self.layer.is_settled()
            || self.run.is_animating()
            || self.ink.is_animating()
            || !self.shape_settled
    }

    pub fn step(&mut self, dt: f32) {
        self.focus.step(dt);
        self.color.step(dt);
        self.layer.step(dt);
        self.run.advance(dt);
        self.ink.advance(dt);
        if !self.shape_settled {
            self.shape_elapsed += dt.max(0.0);
            if self.shape_elapsed >= self.shape_duration || self.shape_duration <= 0.0 {
                self.finish_shape();
            } else {
                let t = self.shape_elapsed / self.shape_duration;
                self.shape_progress = lucid_default_spatial_curve(t);
            }
        }
    }

    pub fn snap(&mut self) {
        self.focus.snap();
        self.color.snap();
        self.layer.snap();
        self.run.snap();
        self.ink.snap();
        if !self.shape_settled {
            self.finish_shape();
        }
    }
}

/// Persistent spring state for bar hover, press, workspace focus, row hover
/// growth, active-pill glide and focus-shape morphing.
#[derive(Clone, Debug)]
pub struct BarMotion {
    module_growth: [EaseTween; BAR_MODULE_COUNT],
    pub launcher: PillSprings,
    pub configure: PillSprings,
    pub media: PillSprings,
    pub media_play_press: EaseTween,
    pub media_play_layer: EaseTween,
    pub media_prev_press: EaseTween,
    pub media_prev_layer: EaseTween,
    pub media_next_press: EaseTween,
    pub media_next_layer: EaseTween,
    /// Title-width delta tween for player/title switches (see
    /// `BarAnim::media_width_delta`); `media_last_*` remember the previous
    /// settled spec so a switch starts from the on-screen width.
    pub media_delta: EaseTween,
    pub media_last_title_w: Option<f32>,
    pub media_last_key: Option<String>,
    /// Bar-media marquee: Lucid scrolls an overflowing title at a
    /// constant speed after a 900ms hold, only while playing. The
    /// speed/hold are stamped at sync time (snapshot has no `look`).
    pub media_marquee_key: Option<String>,
    pub media_marquee_started: Option<std::time::Instant>,
    pub media_marquee_segment: f32,
    pub media_marquee_speed: f32,
    pub media_marquee_hold: f32,
    pub media_marquee_active: bool,
    pub window_marquee_key: Option<String>,
    pub window_marquee_started: Option<std::time::Instant>,
    pub window_marquee_segment: f32,
    pub window_marquee_speed: f32,
    pub window_marquee_hold: f32,
    pub window_marquee_active: bool,
    pub window_title_slide_key: Option<String>,
    pub window_title_slide_started: Option<std::time::Instant>,
    pub window_icon_slide_key: Option<usize>,
    pub window_icon_slide_started: Option<std::time::Instant>,
    pub battery_icon_fill: EaseTween,
    pub notifications: PillSprings,
    badge_current: (u32, bool),
    badge_previous: (u32, bool),
    badge_progress: EaseTween,
    pub system: PillSprings,
    pub tray: PillSprings,
    pub workspaces: Vec<(u32, WorkspaceSprings)>,
    pub row_hover: EaseTween,
    pub slot_growth: Vec<EaseTween>,
    pub grow_slot: Option<usize>,
    pub lit_slot: Option<usize>,
    /// Slot the lit pill is pinned to after focus changed under a
    /// stationary pointer (wheel switching); cleared when the pointer
    /// actually moves to another slot.
    pub focus_pin: Option<usize>,
    pub prev_active_slot: Option<usize>,
    pub prev_hovered_slot: Option<usize>,
    pub pill_target: Option<Rect>,
    pub pill_off_l: EaseTween,
    pub pill_off_r: EaseTween,
    pub pill_off_h: EaseTween,
    pub pill_initialized: bool,
    pub shape_counter: usize,
}

impl Default for PillSprings {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for BarMotion {
    fn default() -> Self {
        Self {
            module_growth: std::array::from_fn(|_| EaseTween::new(0.0)),
            launcher: PillSprings::default(),
            configure: PillSprings::default(),
            media: PillSprings::default(),
            media_play_press: EaseTween::new(0.0),
            media_play_layer: EaseTween::new(0.0),
            media_prev_press: EaseTween::new(0.0),
            media_prev_layer: EaseTween::new(0.0),
            media_next_press: EaseTween::new(0.0),
            media_next_layer: EaseTween::new(0.0),
            media_delta: EaseTween::new(0.0),
            media_last_title_w: None,
            media_last_key: None,
            media_marquee_key: None,
            media_marquee_started: None,
            media_marquee_segment: 0.0,
            media_marquee_speed: 0.0,
            media_marquee_hold: 0.0,
            media_marquee_active: false,
            window_marquee_key: None,
            window_marquee_started: None,
            window_marquee_segment: 0.0,
            window_marquee_speed: 0.0,
            window_marquee_hold: 0.0,
            window_marquee_active: false,
            window_title_slide_key: None,
            window_title_slide_started: None,
            window_icon_slide_key: None,
            window_icon_slide_started: None,
            battery_icon_fill: EaseTween::new(0.0),
            notifications: PillSprings::default(),
            badge_current: (0, false),
            badge_previous: (0, false),
            badge_progress: EaseTween::new(1.0),
            system: PillSprings::default(),
            tray: PillSprings::default(),
            workspaces: Vec::new(),
            row_hover: EaseTween::new(0.0),
            slot_growth: Vec::new(),
            grow_slot: None,
            lit_slot: None,
            focus_pin: None,
            prev_active_slot: None,
            prev_hovered_slot: None,
            pill_target: None,
            pill_off_l: EaseTween::new(0.0),
            pill_off_r: EaseTween::new(0.0),
            pill_off_h: EaseTween::new(0.0),
            pill_initialized: false,
            shape_counter: 0,
        }
    }
}

impl BarMotion {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn sync(
        &mut self,
        workspaces: &WorkspaceBar,
        hover: Option<BarHit>,
        pressed: Option<BarHit>,
    ) {
        self.sync_with_look(workspaces, hover, pressed, &LookConfig::default());
    }

    /// Look-aware sync used by the live shell: adds workspace row growth,
    /// active pill geometry and focus-shape morph timing from `LookConfig`.
    pub fn sync_with_look(
        &mut self,
        workspaces: &WorkspaceBar,
        hover: Option<BarHit>,
        pressed: Option<BarHit>,
        look: &LookConfig,
    ) {
        let hovered = hovered_module(hover).map(|key| key as usize);
        for (index, grow) in self.module_growth.iter_mut().enumerate() {
            let over = hovered == Some(index);
            grow.retarget(
                f32::from(over),
                look.bar_ms(if over { 150.0 } else { 220.0 }) / 1000.0,
            );
        }
        self.launcher.retarget(
            hover == Some(BarHit::Launcher),
            pressed == Some(BarHit::Launcher),
        );
        self.configure.retarget(
            matches!(hover, Some(BarHit::Configure | BarHit::Clock)),
            matches!(pressed, Some(BarHit::Configure | BarHit::Clock)),
        );
        self.media
            .retarget(hover == Some(BarHit::Media), pressed == Some(BarHit::Media));
        self.notifications.retarget(
            hover == Some(BarHit::Notifications),
            pressed == Some(BarHit::Notifications),
        );
        self.system.retarget(
            matches!(hover, Some(BarHit::System | BarHit::KeyboardLayout)),
            matches!(pressed, Some(BarHit::System | BarHit::KeyboardLayout)),
        );
        self.tray.retarget(
            matches!(hover, Some(BarHit::Tray(_))),
            matches!(pressed, Some(BarHit::Tray(_))),
        );

        let run_duration = look.bar_ms(200.0) / 1000.0;
        let morph_duration = look.bar_ms(500.0) / 1000.0;
        let ink_duration = look.bar_ms(200.0) / 1000.0;
        let grow_duration = look.bar_ms(300.0) / 1000.0;
        let visible: Vec<BarWorkspace> = workspaces
            .workspaces
            .iter()
            .take(MAX_VISIBLE_WORKSPACES)
            .copied()
            .collect();
        self.workspaces
            .retain(|(id, _)| visible.iter().any(|workspace| workspace.id == *id));
        for workspace in &visible {
            let hit = BarHit::Workspace(workspace.id);
            let layer = state_layer_target(hover == Some(hit), pressed == Some(hit));
            if let Some((_, springs)) = self
                .workspaces
                .iter_mut()
                .find(|(id, _)| *id == workspace.id)
            {
                let mut counter = self.shape_counter;
                springs.retarget(
                    workspace,
                    layer,
                    &mut counter,
                    run_duration,
                    morph_duration,
                    ink_duration,
                );
                self.shape_counter = counter;
            } else {
                let mut counter = self.shape_counter;
                let springs = WorkspaceSprings::new(workspace, layer, &mut counter);
                self.shape_counter = counter;
                self.workspaces.push((workspace.id, springs));
            }
        }

        let slot_count = full_workspace_slot_count(workspaces, look);
        let active_slot = focused_slot(workspaces, slot_count);
        let hovered_slot = match hover {
            Some(BarHit::Workspace(id)) => {
                let index = id.saturating_sub(1) as usize;
                (id >= 1 && index < slot_count).then_some(index)
            }
            _ => None,
        };
        let row_hovered = matches!(hover, Some(BarHit::Workspaces | BarHit::Workspace(_)));
        if row_hovered {
            if hovered_slot != self.prev_hovered_slot {
                self.focus_pin = None;
            } else if self.prev_active_slot.is_some()
                && active_slot != self.prev_active_slot
                && active_slot.is_some()
            {
                self.focus_pin = active_slot;
            }
        } else {
            self.focus_pin = None;
        }
        self.prev_active_slot = active_slot;
        self.prev_hovered_slot = hovered_slot;
        let new_lit = if row_hovered {
            self.focus_pin.or(hovered_slot).or(active_slot)
        } else {
            active_slot
        };
        let lit_changed = new_lit != self.lit_slot;
        self.lit_slot = new_lit;
        self.row_hover
            .retarget(if row_hovered { 1.0 } else { 0.0 }, grow_duration);
        self.slot_growth
            .resize_with(slot_count, || EaseTween::new(0.0));
        self.slot_growth.truncate(slot_count);
        for (index, tween) in self.slot_growth.iter_mut().enumerate() {
            let target = if row_hovered && self.lit_slot == Some(index) {
                1.0
            } else {
                0.0
            };
            tween.retarget(target, grow_duration);
        }
        if row_hovered {
            self.grow_slot = self.lit_slot;
        }

        if let Some(lit) = self.lit_slot {
            let metrics = full_workspace_metrics(look);
            let mut x = 0.0;
            let mut target = Rect {
                x: 0.0,
                y: 0.0,
                w: metrics.cell_size,
                h: metrics.cell_height,
            };
            for index in 0..slot_count {
                let growth = self
                    .slot_growth
                    .get(index)
                    .map_or(0.0, |tween| tween.value.clamp(0.0, 1.0));
                let w = metrics.cell_size + metrics.lit_grow * growth;
                if index == lit {
                    target = Rect {
                        x,
                        y: 0.0,
                        w,
                        h: metrics.cell_height,
                    };
                    break;
                }
                x += w;
            }
            if !self.pill_initialized || self.pill_target.is_none() {
                self.pill_target = Some(target);
                self.pill_off_l.set_value(0.0);
                self.pill_off_r.set_value(0.0);
                self.pill_off_h.set_value(0.0);
                self.pill_initialized = true;
            } else {
                let old_target = self.pill_target.unwrap_or(target);
                if lit_changed {
                    let current_left = old_target.x + self.pill_off_l.value;
                    let current_right = old_target.x + old_target.w + self.pill_off_r.value;
                    let current_height = old_target.h + self.pill_off_h.value;
                    self.pill_off_l.set_value(current_left - target.x);
                    self.pill_off_r
                        .set_value(current_right - (target.x + target.w));
                    self.pill_off_h.set_value(current_height - target.h);
                    // Hover follows the pointer on the short curve; a
                    // workspace switch stretches the leading edge first.
                    let switch_curve = !row_hovered || self.focus_pin.is_some();
                    let lead = look.bar_ms(if switch_curve { 400.0 } else { 160.0 }) / 1000.0;
                    let trail = lead * 1.5;
                    let forward = target.x >= current_left;
                    let spatial_curve = if switch_curve {
                        EaseCurve::DefaultSpatial
                    } else {
                        EaseCurve::Standard
                    };
                    let left_duration = if forward { trail } else { lead };
                    let right_duration = if forward { lead } else { trail };
                    self.pill_off_l
                        .restart_with_curve(0.0, left_duration, spatial_curve);
                    self.pill_off_r
                        .restart_with_curve(0.0, right_duration, spatial_curve);
                    self.pill_off_h
                        .restart_with_curve(0.0, lead, EaseCurve::Standard);
                }
                self.pill_target = Some(target);
            }
        } else {
            self.pill_initialized = false;
            self.pill_target = None;
            self.pill_off_l.set_value(0.0);
            self.pill_off_r.set_value(0.0);
            self.pill_off_h.set_value(0.0);
        }
    }

    /// Retargets the full-bar media play button separately from the capsule.
    pub fn sync_media_play(&mut self, hovered: bool, pressed: bool, look: &LookConfig) {
        // Small button: snappier than the 350ms base (size-scaled).
        let press_dur = look.ms(glint::motion::press_morph_duration_ms(
            look.bar_dp(24.0),
            350.0,
        )) / 1000.0;
        let layer_dur = look.ms(150.0) / 1000.0;
        self.media_play_press.retarget_with_curve(
            if pressed { 1.0 } else { 0.0 },
            press_dur,
            EaseCurve::DefaultSpatial,
        );
        self.media_play_layer
            .retarget(state_layer_target(hovered, pressed), layer_dur);
    }

    pub fn sync_media_skips(
        &mut self,
        prev_hovered: bool,
        prev_pressed: bool,
        next_hovered: bool,
        next_pressed: bool,
        look: &LookConfig,
    ) {
        let press_dur = look.ms(glint::motion::press_morph_duration_ms(
            look.bar_dp(24.0),
            350.0,
        )) / 1000.0;
        let layer_dur = look.ms(150.0) / 1000.0;
        self.media_prev_press.retarget_with_curve(
            if prev_pressed { 1.0 } else { 0.0 },
            press_dur,
            EaseCurve::DefaultSpatial,
        );
        self.media_prev_layer
            .retarget(state_layer_target(prev_hovered, prev_pressed), layer_dur);
        self.media_next_press.retarget_with_curve(
            if next_pressed { 1.0 } else { 0.0 },
            press_dur,
            EaseCurve::DefaultSpatial,
        );
        self.media_next_layer
            .retarget(state_layer_target(next_hovered, next_pressed), layer_dur);
    }

    /// Animates the media pill's title width when the player or track
    /// changes: the width delta eases from the previous on-screen width
    /// to the new one on the default-spatial curve (slight overshoot), so
    /// the pill and its neighbours glide instead of snapping. Same-width
    /// switches need no motion (nothing moves).
    /// Updates the active-window title marquee so overflowing titles tick
    /// smoothly on every frame (matching `sync_media`).
    pub fn update_window_marquee(&mut self, model: &BarModel, look: &LookConfig) {
        if !look.bar.show_window {
            self.window_marquee_key = None;
            self.window_marquee_started = None;
            self.window_marquee_active = false;
            return;
        }
        let title = model.active_window.as_deref().unwrap_or("").trim();
        let slide_key = if title.is_empty() { "" } else { title };
        if self.window_title_slide_key.as_deref() != Some(slide_key) {
            if self.window_title_slide_key.is_some() {
                self.window_title_slide_started = Some(std::time::Instant::now());
            }
            self.window_title_slide_key = Some(slide_key.to_owned());
        }
        let icon_key = if title.is_empty() {
            usize::MAX
        } else {
            model
                .active_window_icon
                .as_ref()
                .map_or(0, |asset| std::sync::Arc::as_ptr(asset) as usize)
        };
        if self.window_icon_slide_key != Some(icon_key) {
            if self.window_icon_slide_key.is_some() {
                self.window_icon_slide_started = Some(std::time::Instant::now());
            }
            self.window_icon_slide_key = Some(icon_key);
        }
        let text_size = look.bar_fs(12.0);
        let max_title_w = look.bar_dp(look.bar.window_title_width.clamp(80.0, 360.0));
        let measured = full_text_width(title, text_size, 0.2);
        let overflowing = !title.is_empty() && measured > max_title_w + 1.0;
        self.window_marquee_active = overflowing;
        if overflowing {
            let separator = full_text_width("     \u{2022}     ", text_size, 0.0);
            self.window_marquee_segment = (measured + separator).max(max_title_w + 1.0);
            self.window_marquee_speed = look.bar_dp(1000.0 / 35.0);
            self.window_marquee_hold = look.bar_ms(900.0) / 1000.0;
            if self.window_marquee_key.as_deref() != Some(title) {
                self.window_marquee_key = Some(title.to_owned());
                self.window_marquee_started = Some(std::time::Instant::now());
            }
        } else {
            self.window_marquee_key = None;
            self.window_marquee_started = None;
        }
    }

    pub fn sync_media(&mut self, media: Option<&BarMedia>, look: &LookConfig) {
        let Some(media) = media else {
            self.media_last_title_w = None;
            self.media_last_key = None;
            self.media_delta.set_value(0.0);
            self.media_marquee_key = None;
            self.media_marquee_started = None;
            self.media_marquee_active = false;
            return;
        };
        if !look.bar.show_media {
            return;
        }
        let spec = full_media_spec(look, media);
        let key = format!(
            "{}|{:?}|{}|{}|{}|{}",
            media.player, media.status, media.title, media.artist, spec.show_play, spec.cover
        );
        // Marquee stamp: constant-speed scroll (dp/s) after a 900ms
        // hold, only while playing with an overflowing title. A key
        // change (player/track/play-state) restarts the hold, so the
        // title snaps to its start instead of sliding.
        {
            let natural = media_text_width(&spec.title, spec.title_size);
            let separator = media_text_width("     \u{2022}     ", spec.title_size);
            self.media_marquee_active = media.status == PlaybackState::Playing
                && spec.show_title
                && natural > spec.title_w + 0.5;
            self.media_marquee_segment = natural + separator;
            self.media_marquee_speed = look.bar_dp(1000.0 / 35.0);
            self.media_marquee_hold = look.bar_ms(900.0) / 1000.0;
            if self.media_marquee_key.as_deref() != Some(key.as_str()) {
                self.media_marquee_key = Some(key.clone());
                self.media_marquee_started = Some(std::time::Instant::now());
            }
        }
        let target = spec.title_w;
        let Some(last_w) = self.media_last_title_w else {
            self.media_last_title_w = Some(target);
            self.media_last_key = Some(key);
            self.media_delta.set_value(0.0);
            return;
        };
        let changed = self.media_last_key.as_deref() != Some(key.as_str());
        if changed && (last_w - target).abs() > 0.5 {
            let current = last_w + self.media_delta.value;
            self.media_delta.set_value(current - target);
            let duration = look.bar_ms(340.0) / 1000.0;
            self.media_delta
                .restart_with_curve(0.0, duration, EaseCurve::DefaultSpatial);
        }
        self.media_last_title_w = Some(target);
        self.media_last_key = Some(key);
    }

    /// Retargets the power/battery icon's Material Symbols FILL axis when
    /// charging or the >=95% full tier changes.
    pub fn sync_battery(
        &mut self,
        battery: Option<BarBattery>,
        percent: Option<u8>,
        look: &LookConfig,
    ) {
        let target = battery_icon_fill_target(battery, percent);
        let duration = look.ms(200.0) / 1000.0;
        self.battery_icon_fill
            .retarget_with_curve(target, duration, EaseCurve::EmphasizedDecel);
    }

    pub fn sync_notification_badge(
        &mut self,
        unread: u32,
        critical: bool,
        dnd: bool,
        look: &LookConfig,
        reduced: bool,
    ) {
        let count = if dnd {
            0
        } else if look.bar.notifications_style == "dot" {
            u32::from(unread > 0)
        } else {
            unread.min(10)
        };
        let next = (count, count > 0 && critical);
        if next != self.badge_current {
            self.badge_previous = self.badge_current;
            self.badge_current = next;
            self.badge_progress.set_value(0.0);
            self.badge_progress
                .retarget(1.0, look.bar_ms(180.0) / 1000.0);
        }
        if reduced {
            self.badge_progress.snap();
        }
    }

    pub fn is_animating(&self) -> bool {
        self.module_growth.iter().any(EaseTween::is_animating)
            || self.launcher.is_animating()
            || self.configure.is_animating()
            || self.media.is_animating()
            || self.media_play_press.is_animating()
            || self.media_play_layer.is_animating()
            || self.media_prev_press.is_animating()
            || self.media_prev_layer.is_animating()
            || self.media_next_press.is_animating()
            || self.media_next_layer.is_animating()
            || self.media_delta.is_animating()
            || self.media_marquee_active
            || self.window_marquee_active
            || self
                .window_title_slide_started
                .is_some_and(|at| at.elapsed().as_secs_f32() < 0.22)
            || self
                .window_icon_slide_started
                .is_some_and(|at| at.elapsed().as_secs_f32() < 0.22)
            || self.battery_icon_fill.is_animating()
            || self.notifications.is_animating()
            || self.badge_progress.is_animating()
            || self.system.is_animating()
            || self.tray.is_animating()
            || self
                .workspaces
                .iter()
                .any(|(_, springs)| springs.is_animating())
            || self.row_hover.is_animating()
            || self.slot_growth.iter().any(EaseTween::is_animating)
            || self.pill_off_l.is_animating()
            || self.pill_off_r.is_animating()
            || self.pill_off_h.is_animating()
    }

    /// Steps every spring by `dt`; returns true when anything was in motion
    /// before or after the step so the caller can mark the surface dirty.
    pub fn advance(&mut self, dt: f32) -> bool {
        let was_animating = self.is_animating();
        if was_animating {
            for grow in &mut self.module_growth {
                grow.advance(dt);
            }
            self.launcher.step(dt);
            self.configure.step(dt);
            self.media.step(dt);
            self.media_play_press.advance(dt);
            self.media_play_layer.advance(dt);
            self.media_prev_press.advance(dt);
            self.media_prev_layer.advance(dt);
            self.media_next_press.advance(dt);
            self.media_next_layer.advance(dt);
            self.media_delta.advance(dt);
            self.battery_icon_fill.advance(dt);
            self.notifications.step(dt);
            self.badge_progress.advance(dt);
            self.system.step(dt);
            self.tray.step(dt);
            for (_, springs) in &mut self.workspaces {
                springs.step(dt);
            }
            self.row_hover.advance(dt);
            for tween in &mut self.slot_growth {
                tween.advance(dt);
            }
            self.pill_off_l.advance(dt);
            self.pill_off_r.advance(dt);
            self.pill_off_h.advance(dt);
        }
        if !self.row_hover.is_animating() && self.row_hover.value.abs() < 1e-5 {
            self.grow_slot = None;
        }
        was_animating || self.is_animating()
    }

    pub fn snap(&mut self) {
        for grow in &mut self.module_growth {
            grow.snap();
        }
        self.launcher.snap();
        self.configure.snap();
        self.media.snap();
        self.media_play_press.snap();
        self.media_play_layer.snap();
        self.media_prev_press.snap();
        self.media_prev_layer.snap();
        self.media_next_press.snap();
        self.media_next_layer.snap();
        self.media_delta.snap();
        self.battery_icon_fill.snap();
        self.notifications.snap();
        self.badge_progress.snap();
        self.system.snap();
        self.tray.snap();
        for (_, springs) in &mut self.workspaces {
            springs.snap();
        }
        self.row_hover.snap();
        for tween in &mut self.slot_growth {
            tween.snap();
        }
        if self.row_hover.value.abs() < 1e-5 {
            self.grow_slot = None;
        }
        self.pill_off_l.snap();
        self.pill_off_r.snap();
        self.pill_off_h.snap();
    }

    pub fn snapshot(&self) -> BarAnim {
        let pill = if self.pill_initialized && self.lit_slot.is_some() {
            self.pill_target.map(|target| {
                let left = target.x + self.pill_off_l.value;
                let right = target.x + target.w + self.pill_off_r.value;
                Rect {
                    x: left,
                    y: target.y,
                    w: (right - left).max(0.0),
                    h: (target.h + self.pill_off_h.value).max(0.0),
                }
            })
        } else {
            None
        };
        BarAnim {
            module_growth: std::array::from_fn(|i| self.module_growth[i].value.clamp(0.0, 1.0)),
            launcher: self.launcher.snapshot(),
            configure: self.configure.snapshot(),
            media: self.media.snapshot(),
            media_play_press: self.media_play_press.value,
            media_play_layer: self.media_play_layer.value,
            media_prev_press: self.media_prev_press.value,
            media_prev_layer: self.media_prev_layer.value,
            media_next_press: self.media_next_press.value,
            media_next_layer: self.media_next_layer.value,
            media_width_delta: self.media_delta.value,
            media_marquee_offset: if self.media_marquee_active {
                marquee_offset(
                    self.media_marquee_started
                        .map_or(0.0, |started| started.elapsed().as_secs_f32()),
                    self.media_marquee_segment,
                    self.media_marquee_speed,
                    self.media_marquee_hold,
                )
            } else {
                0.0
            },
            media_marquee_segment: if self.media_marquee_active {
                self.media_marquee_segment
            } else {
                0.0
            },
            window_marquee_offset: if self.window_marquee_active {
                marquee_offset(
                    self.window_marquee_started
                        .map_or(0.0, |started| started.elapsed().as_secs_f32()),
                    self.window_marquee_segment,
                    self.window_marquee_speed,
                    self.window_marquee_hold,
                )
            } else {
                0.0
            },
            window_marquee_segment: if self.window_marquee_active {
                self.window_marquee_segment
            } else {
                0.0
            },
            window_title_slide: match self.window_title_slide_started {
                Some(at) => {
                    let t = (at.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
                    if t >= 1.0 {
                        0.0
                    } else {
                        let inv = 1.0 - t;
                        inv * inv * inv
                    }
                }
                None => 0.0,
            },
            window_icon_slide: match self.window_icon_slide_started {
                Some(at) => {
                    let t = (at.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
                    if t >= 1.0 {
                        0.0
                    } else {
                        let inv = 1.0 - t;
                        inv * inv * inv
                    }
                }
                None => 0.0,
            },
            battery_icon_fill: self.battery_icon_fill.value.clamp(0.0, 1.0),
            notifications: self.notifications.snapshot(),
            notification_badge: self.badge_progress.is_animating().then_some((
                self.badge_previous.0,
                self.badge_previous.1,
                self.badge_progress.value,
            )),
            system: self.system.snapshot(),
            tray: self.tray.snapshot(),
            workspaces: self
                .workspaces
                .iter()
                .map(|(id, springs)| WorkspaceAnim {
                    id: *id,
                    focus: springs.focus.value / PROGRESS_SPRING_SCALE,
                    color: springs.color.value,
                    layer: springs.layer.value,
                    run: springs.run.value,
                    shape_from: springs.shape_from,
                    shape_to: springs.shape_to,
                    shape_progress: if springs.shape_settled {
                        1.0
                    } else {
                        springs.shape_progress
                    },
                    shape_morphing: !springs.shape_settled,
                    shape_radial_from: if springs.shape_settled {
                        None
                    } else {
                        springs.shape_radial_from
                    },
                    mark_scale: springs.current_mark_scale(),
                    ink: springs.ink.value,
                })
                .collect(),
            row_hover: self.row_hover.value,
            grow_slot: self.grow_slot,
            lit_slot: self.lit_slot,
            slot_growth: self.slot_growth.iter().map(|tween| tween.value).collect(),
            pill,
        }
    }
}

#[cfg(test)]
mod marquee_tests {
    use super::*;

    #[test]
    fn marquee_holds_then_scrolls_at_constant_speed_and_wraps() {
        let seg = 280.0;
        let speed = 1000.0 / 35.0; // 1dp per 35ms
        assert_eq!(marquee_offset(0.0, seg, speed, 0.9), 0.0);
        assert_eq!(marquee_offset(0.9, seg, speed, 0.9), 0.0);
        let one_sec = marquee_offset(1.9, seg, speed, 0.9);
        assert!((one_sec - speed).abs() < 1e-3, "{one_sec}");
        // Same elapsed scroll time ⇒ same offset regardless of segment.
        let a = marquee_offset(3.0, 200.0, speed, 0.9);
        let b = marquee_offset(3.0, 500.0, speed, 0.9);
        assert!((a - b).abs() < 1e-3);
        // Wraps into [0, segment).
        let looped = marquee_offset(100.0, seg, speed, 0.9);
        assert!(looped >= 0.0 && looped < seg);
        assert_eq!(marquee_offset(100.0, 0.0, speed, 0.9), 0.0);
    }

    #[test]
    fn marquee_activates_only_for_playing_overflowing_titles() {
        let look = LookConfig::default();
        let mut motion = BarMotion::default();
        let long = BarMedia {
            player: "test".into(),
            status: PlaybackState::Playing,
            title: "A very long track title that overflows the slot".into(),
            artist: String::new(),
        };
        motion.sync_media(Some(&long), &look);
        assert!(motion.media_marquee_active);
        assert!(motion.media_marquee_segment > 0.0);
        let snap = motion.snapshot();
        assert!(snap.media_marquee_segment > 0.0);

        let mut paused = long.clone();
        paused.status = PlaybackState::Paused;
        motion.sync_media(Some(&paused), &look);
        assert!(!motion.media_marquee_active);

        let short = BarMedia {
            player: "test".into(),
            status: PlaybackState::Playing,
            title: "Short".into(),
            artist: String::new(),
        };
        motion.sync_media(Some(&short), &look);
        assert!(!motion.media_marquee_active);
    }
}
