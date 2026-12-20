// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher entrance/morph animations and scene composition.

use super::*;

/// Animated values consumed by the launcher painter.
#[derive(Clone, Debug, PartialEq)]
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
        }
    }

    pub fn layer(&self, entry: usize) -> Option<f32> {
        self.layers
            .iter()
            .find(|(candidate, _)| *candidate == entry)
            .map(|(_, alpha)| *alpha)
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
}

impl Default for LauncherMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl LauncherMotion {
    pub fn new() -> Self {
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
        }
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
            return if self.morph_elapsed >= self.morph_delay { 1.0 } else { 0.0 };
        }
        lucid_out_cubic(((self.morph_elapsed - self.morph_delay) / self.content_fade).clamp(0.0, 1.0))
    }

    pub fn start_open(&mut self) {
        // Reversing a close mid-flight keeps the morph position and spring
        // momentum; only a fresh open starts from zero.
        let reversing = self.closing;
        self.closing = false;
        if reversing {
            self.morph_active = self.morph_duration > 0.0 && self.morph_elapsed < self.morph_duration;
            self.open.retarget(PROGRESS_SPRING_SCALE);
            self.content.retarget(1.0);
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
    }

    pub fn sync(&mut self, model: &LauncherModel, look: &LookConfig) {
        let layout = launcher_layout_for_model(model, look);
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
    }

    pub fn is_animating(&self) -> bool {
        self.morph_active
            || !self.open.is_settled()
            || !self.content.is_settled()
            || !self.selection_y.is_settled()
            || !self.selection_alpha.is_settled()
            || self.layers.iter().any(|(_, spring)| !spring.is_settled())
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
                    self.morph_elapsed = (self.morph_elapsed + dt.max(0.0)).min(self.morph_duration);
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
    let panel = launcher_layout_look(
        model.width,
        model.height,
        &model.rows,
        look,
        model.mode,
        model.query.is_empty(),
    )
    .panel;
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
        let mut content = Scene::new([0.0; 4]);
        paint_launcher_content(&mut content, &palette, model, &layout, anim, look);
        let dx = end_panel.x - layout.panel.x;
        let dy = end_panel.y - layout.panel.y;
        let content_offset = (dx, dy);
        if content_alpha < 0.98 {
            let mut foreground = Scene::new([0.; 4]);
            foreground.append_transformed(
                &content,
                (
                    dx,
                    dy + (1.0 - content_alpha) * look.dp(12.0),
                ),
                content_alpha,
            );
            scene.blur_foreground(
                foreground,
                (1.0 - content_alpha) * look.dp(LAUNCHER_MORPH_BLUR),
            );
        } else {
            scene.append_transformed(&content, content_offset, content_alpha);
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
    let panel = Rect {
        x: layout.panel.cx() - layout.panel.w * scale * 0.5,
        y: layout.panel.cy() - layout.panel.h * scale * 0.5 + rise,
        w: layout.panel.w * scale,
        h: layout.panel.h * scale,
    };
    let panel_radius = (launcher_panel_radius(look) * scale)
        .clamp(0.0, panel.w.min(panel.h) * 0.5);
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

    let mut content = Scene::new(hex(0x000000, 0.0));
    paint_launcher_content(&mut content, palette, model, &layout, anim, look);
    let offset = (0.0, rise);
    if content_alpha > 0. && content_alpha < 0.98 {
        let mut foreground = Scene::new([0.; 4]);
        foreground.append_transformed(&content, offset, content_alpha);
        scene.blur_foreground(
            foreground,
            (1. - content_alpha) * look.dp(LAUNCHER_MORPH_BLUR),
        );
    } else {
        scene.append_transformed(&content, offset, content_alpha);
    }
    scene
}
