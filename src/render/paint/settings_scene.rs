// SPDX-License-Identifier: MPL-2.0
//! Configure System animation and scene painting.

use super::*;
use crate::render::icon_vcenter;

/// Animated values consumed by the Configure System painter.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsAnim {
    /// Sliding active-navigation indicator in window coordinates.
    pub nav: Rect,
    /// Horizontal slide offset of incoming page content (px).
    pub page_offset: f32,
    /// Fade opacity of incoming page content 0..1.
    pub page_alpha: f32,
    /// Navigation rail fold progress: 0 folded .. 1 unfolded (Lucid `railT`).
    pub rail_t: f32,
    pub layers: Vec<(SettingsHit, f32)>,
    pub presses: Vec<(SettingsHit, f32)>,
    pub chip_radius: Vec<(LogoColor, f32)>,
    pub slider_hot: Vec<(String, f32)>,
    pub slider_drag: Vec<(String, f32)>,
    pub toggle_pos: Vec<(String, f32)>,
    pub choice_sel: Vec<(String, f32)>,
    pub section_fold: Vec<(String, f32)>,
    /// Animated scrollbar hover/press progress (pane, rail, font list).
    pub pane_sb_hot: f32,
    pub pane_sb_press: f32,
    pub rail_sb_hot: f32,
    pub rail_sb_press: f32,
    pub font_sb_hot: f32,
    pub font_sb_press: f32,
    /// Animated wallpaper strip scroll offset + bottom scrollbar progress.
    pub wallpaper_scroll: f32,
    pub wallpaper_sb_hot: f32,
    pub wallpaper_sb_press: f32,
    /// Text-menu enter transform (alpha, scale about its anchor).
    pub menu_alpha: f32,
    pub menu_scale: f32,
    /// In-flight press ripple, clipped to its parent button at paint time.
    pub ripple: Option<SettingsRippleAnim>,
    /// Easing-editor preview loop phase `0..=1` (1 = rested end state
    /// when no easing row is hovered/dragged).
    pub easing_preview_t: f32,
}

/// Which coordinate space a ripple's local press point belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RippleSurface {
    /// Window coordinates (rail, header chrome painted in the base layer).
    Window,
    /// Unscrolled content coordinates (pane pages, transformed later).
    Content,
}

/// One press ripple snapshot: the hit it belongs to, the press point
/// relative to that hit's rect, and Lucid StateLayer grow/fade progress.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsRippleAnim {
    pub hit: SettingsHit,
    pub surface: RippleSurface,
    pub local: (f32, f32),
    pub grow: f32,
    pub fade: f32,
}

impl SettingsAnim {
    pub fn snap(model: &SettingsModel) -> Self {
        let layout = settings_layout_for(model, model.height, model.page);
        let nav = layout
            .nav
            .iter()
            .find(|(page, ..)| *page == model.page)
            .map(|(.., rect)| *rect)
            .unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            });
        Self {
            nav,
            page_offset: 0.0,
            page_alpha: 1.0,
            rail_t: layout.rail_t,
            layers: Vec::new(),
            presses: Vec::new(),
            chip_radius: Vec::new(),
            slider_hot: Vec::new(),
            slider_drag: Vec::new(),
            toggle_pos: Vec::new(),
            choice_sel: Vec::new(),
            section_fold: Vec::new(),
            pane_sb_hot: if model.hover == Some(SettingsHit::PaneScrollbar)
                || model.pressed == Some(SettingsHit::PaneScrollbar)
            {
                1.0
            } else {
                0.0
            },
            pane_sb_press: if model.pressed == Some(SettingsHit::PaneScrollbar) {
                1.0
            } else {
                0.0
            },
            rail_sb_hot: if model.hover == Some(SettingsHit::RailScrollbar)
                || model.pressed == Some(SettingsHit::RailScrollbar)
            {
                1.0
            } else {
                0.0
            },
            rail_sb_press: if model.pressed == Some(SettingsHit::RailScrollbar) {
                1.0
            } else {
                0.0
            },
            font_sb_hot: 0.0,
            font_sb_press: 0.0,
            wallpaper_scroll: 0.0,
            wallpaper_sb_hot: if model.hover == Some(SettingsHit::WallpaperScrollbar)
                || model.pressed == Some(SettingsHit::WallpaperScrollbar)
            {
                1.0
            } else {
                0.0
            },
            wallpaper_sb_press: if model.pressed == Some(SettingsHit::WallpaperScrollbar) {
                1.0
            } else {
                0.0
            },
            menu_alpha: 1.0,
            menu_scale: 1.0,
            ripple: None,
            easing_preview_t: 1.0,
        }
    }

    pub fn layer(&self, hit: &SettingsHit) -> Option<f32> {
        let key = layer_hit_key(hit);
        self.layers
            .iter()
            .find(|(candidate, _)| candidate == &key)
            .map(|(_, alpha)| *alpha)
    }

    pub fn press(&self, hit: &SettingsHit) -> Option<f32> {
        self.presses
            .iter()
            .find(|(candidate, _)| candidate == hit)
            .map(|(_, press)| *press)
    }

    pub fn chip_radius(&self, choice: LogoColor) -> Option<f32> {
        self.chip_radius
            .iter()
            .find(|(candidate, _)| *candidate == choice)
            .map(|(_, radius)| *radius)
    }

    pub fn slider_hot(&self, key: &str) -> Option<f32> {
        self.slider_hot
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, v)| *v)
    }

    pub fn slider_drag(&self, key: &str) -> Option<f32> {
        self.slider_drag
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, v)| *v)
    }

    pub fn toggle_pos(&self, key: &str) -> Option<f32> {
        self.toggle_pos
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, v)| *v)
    }

    pub fn choice_sel(&self, key: &str, value: &str) -> Option<f32> {
        let needle = format!("{key}={value}");
        self.choice_sel
            .iter()
            .find(|(candidate, _)| candidate == &needle)
            .map(|(_, v)| *v)
    }
}

pub fn snap_spring(spring: &mut Spring, value: f32) {
    spring.value = value;
    spring.velocity = 0.0;
    spring.retarget(value);
}

pub fn settings_page_index(page: SettingsPage) -> usize {
    // Rail order drives the page-transition direction. Hidden pages
    // (Users/Search) have no rail row, so they fall back to the top.
    NAV_PAGES
        .iter()
        .position(|(entry, _, _)| *entry == page)
        .unwrap_or(0)
}

pub fn uses_press_shape(hit: &SettingsHit) -> bool {
    matches!(
        hit,
        SettingsHit::Close
            | SettingsHit::ToggleRail
            | SettingsHit::WallpaperPrev
            | SettingsHit::WallpaperNext
            | SettingsHit::ReopenOnboarding
    )
}

/// Persistent Configure System motion: switch, nav indicator, page transition,
/// state layers, press shape morph and logo-chip selection radius.
#[derive(Clone, Debug)]
pub struct SettingsMotion {
    pub nav_x: Spring,
    pub nav_y: Spring,
    pub nav_w: Spring,
    pub nav_h: Spring,
    pub page_slide: Spring,
    pub page_fade: Spring,
    pub layers: Vec<(SettingsHit, Spring)>,
    pub presses: Vec<(SettingsHit, Spring)>,
    pub chip_radius: Vec<(LogoColor, Spring)>,
    pub slider_hot: Vec<(String, Spring)>,
    pub slider_drag: Vec<(String, Spring)>,
    pub toggle_pos: Vec<(String, Spring)>,
    pub choice_sel: Vec<(String, Spring)>,
    pub section_fold: Vec<(String, Spring)>,
    pub nav_initialized: bool,
    /// Rail fold tween (Lucid `Behavior on rail.width`, durLong OutCubic).
    pub rail: EaseTween,
    pub rail_initialized: bool,
    /// Animated scrollbar hover/press (Lucid durQuick width+color tweens).
    pub pane_sb: glint::widgets::ScrollbarMotion,
    pub rail_sb: glint::widgets::ScrollbarMotion,
    pub font_sb: glint::widgets::ScrollbarMotion,
    /// Wallpaper picker strip horizontal scroll (drag/wheel/scrollbar).
    pub wallpaper_scroll: Spring,
    pub wallpaper_sb: glint::widgets::ScrollbarMotion,
    /// Text context-menu enter tween (emphasized decel, origin-aware).
    pub text_menu: glint::widgets::MenuEnterTween,
    /// Easing-editor preview loop phase, advanced while an easing
    /// row is hovered or dragged (see `easing_active`).
    pub easing_phase: f32,
    /// Whether an easing row is currently hovered/dragged; keeps the
    /// settings surface animating so previews loop live.
    pub easing_active: bool,
    /// In-flight press ripple (hit, surface, local point, tween).
    pub ripple: Option<(
        SettingsHit,
        RippleSurface,
        (f32, f32),
        glint::widgets::RippleTween,
    )>,
}

impl SettingsMotion {
    pub fn new() -> Self {
        Self {
            nav_x: spatial(0.0, MotionRole::FastSpatial),
            nav_y: spatial(0.0, MotionRole::FastSpatial),
            nav_w: spatial(0.0, MotionRole::FastSpatial),
            nav_h: spatial(0.0, MotionRole::FastSpatial),
            page_slide: spatial(0.0, MotionRole::DefaultSpatial),
            page_fade: effects(1.0, MotionRole::FastEffects),
            layers: Vec::new(),
            presses: Vec::new(),
            chip_radius: Vec::new(),
            slider_hot: Vec::new(),
            slider_drag: Vec::new(),
            toggle_pos: Vec::new(),
            choice_sel: Vec::new(),
            section_fold: Vec::new(),
            nav_initialized: false,
            rail: EaseTween::new(1.0),
            rail_initialized: false,
            pane_sb: glint::widgets::ScrollbarMotion::new(),
            rail_sb: glint::widgets::ScrollbarMotion::new(),
            font_sb: glint::widgets::ScrollbarMotion::new(),
            wallpaper_scroll: spatial(0.0, MotionRole::DefaultSpatial),
            wallpaper_sb: glint::widgets::ScrollbarMotion::new(),
            text_menu: glint::widgets::MenuEnterTween::new(),
            easing_phase: 0.0,
            easing_active: false,
            ripple: None,
        }
    }

    /// Starts (or restarts) the text-menu enter animation.
    pub fn open_text_menu(&mut self) {
        self.text_menu.open();
    }

    pub fn text_menu_animating(&self) -> bool {
        self.text_menu.is_animating()
    }

    /// Starts a press ripple for `hit` at `local` (press point relative to
    /// the hit rect, in `surface` coordinates) — Lucid `StateLayer`.
    pub fn start_ripple(&mut self, hit: SettingsHit, surface: RippleSurface, local: (f32, f32)) {
        let mut tween = glint::widgets::RippleTween::new();
        tween.start();
        self.ripple = Some((hit, surface, local, tween));
    }

    pub fn ripple_animating(&self) -> bool {
        self.ripple
            .as_ref()
            .is_some_and(|(_, _, _, tween)| tween.is_active())
    }

    /// Current rail fold progress (0 folded .. 1 unfolded).
    pub fn rail_t(&self) -> f32 {
        self.rail.value.clamp(0.0, 1.0)
    }

    pub fn rail_animating(&self) -> bool {
        self.rail.is_animating()
    }

    /// Drives the rail fold toward `target` (0 or 1) over `duration` seconds
    /// with Lucid's durLong OutCubic. The first call snaps: opening Configure
    /// System starts at the saved fold state, with no fold animation of its
    /// own. Retargeting mid-fold continues from the current progress over a
    /// fresh duration, exactly like the QML `Behavior on width`.
    pub fn sync_rail(&mut self, target: f32, duration: f32) {
        let target = target.clamp(0.0, 1.0);
        if !self.rail_initialized {
            self.rail.set_value(target);
            self.rail_initialized = true;
            return;
        }
        self.rail.retarget(target, duration);
    }

    /// Snaps the rail to `target` without animating (window (re)open).
    pub fn snap_rail_to(&mut self, target: f32) {
        self.rail.set_value(target.clamp(0.0, 1.0));
        self.rail_initialized = true;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        width: f32,
        height: f32,
        page: SettingsPage,
        hover: Option<&SettingsHit>,
        pressed: Option<&SettingsHit>,
        logo_color: LogoColor,
    ) {
        self.sync_with_rail_scroll(width, height, page, hover, pressed, logo_color, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_with_rail_scroll(
        &mut self,
        width: f32,
        height: f32,
        page: SettingsPage,
        hover: Option<&SettingsHit>,
        pressed: Option<&SettingsHit>,
        logo_color: LogoColor,
        rail_scroll: Option<f32>,
    ) {
        self.pane_sb.sync(
            hover == Some(&SettingsHit::PaneScrollbar),
            pressed == Some(&SettingsHit::PaneScrollbar),
        );
        self.rail_sb.sync(
            hover == Some(&SettingsHit::RailScrollbar),
            pressed == Some(&SettingsHit::RailScrollbar),
        );
        self.font_sb.sync(
            matches!(hover, Some(SettingsHit::PrefFontScrollbar(_)))
                || matches!(pressed, Some(SettingsHit::PrefFontScrollbar(_))),
            matches!(pressed, Some(SettingsHit::PrefFontScrollbar(_))),
        );
        self.wallpaper_sb.sync(
            hover == Some(&SettingsHit::WallpaperScrollbar),
            pressed == Some(&SettingsHit::WallpaperScrollbar),
        );

        // The pill targets the row as drawn at the current fold progress, so
        // it rides the rail while headings shrink and rows reflow. A scrolled
        // rail lays its rows out at the scroll offset, and so must the pill.
        let mut layout = settings_layout_with_rail_t(width, height, page, self.rail_t());
        if rail_scroll.is_some() {
            layout.layout_navigation(height, page, rail_scroll);
        }
        if let Some((_, _, _, rect)) = layout.nav.iter().find(|(candidate, ..)| *candidate == page)
        {
            let rect = *rect;
            if self.nav_initialized && self.rail.is_animating() {
                // Mid-fold the target row itself is moving every frame;
                // springing after it only lags and overshoots (the pill
                // then needs clamping at the rail edge). Glue the pill
                // to the row while the fold runs; springs resume once
                // the rail settles.
                snap_spring(&mut self.nav_x, rect.x);
                snap_spring(&mut self.nav_y, rect.y);
                snap_spring(&mut self.nav_w, rect.w);
                snap_spring(&mut self.nav_h, rect.h);
            } else if self.nav_initialized {
                self.nav_x.retarget(rect.x);
                self.nav_y.retarget(rect.y);
                self.nav_w.retarget(rect.w);
                self.nav_h.retarget(rect.h);
            } else {
                snap_spring(&mut self.nav_x, rect.x);
                snap_spring(&mut self.nav_y, rect.y);
                snap_spring(&mut self.nav_w, rect.w);
                snap_spring(&mut self.nav_h, rect.h);
                self.nav_initialized = true;
            }
        }

        let hover_key = hover.map(layer_hit_key);
        let pressed_key = pressed.map(layer_hit_key);
        for (hit, spring) in &mut self.layers {
            let hovered = hover_key.as_ref() == Some(hit);
            let is_pressed = pressed_key.as_ref() == Some(hit);
            spring.retarget(state_layer_target(hovered, is_pressed));
        }
        for hit in [hover_key.as_ref(), pressed_key.as_ref()]
            .into_iter()
            .flatten()
        {
            if self.layers.iter().any(|(candidate, _)| candidate == hit) {
                continue;
            }
            let hovered = hover_key.as_ref() == Some(hit);
            let is_pressed = pressed_key.as_ref() == Some(hit);
            let mut spring = effects(0.0, MotionRole::FastEffects);
            spring.retarget(state_layer_target(hovered, is_pressed));
            self.layers.push((hit.clone(), spring));
        }
        self.layers
            .retain(|(_, spring)| !spring.is_settled() || spring.value.abs() > 1e-6);

        for (hit, spring) in &mut self.presses {
            spring.retarget(if pressed == Some(hit) { 1.0 } else { 0.0 });
        }
        for hit in [hover, pressed].into_iter().flatten() {
            if !uses_press_shape(hit) || self.presses.iter().any(|(candidate, _)| candidate == hit)
            {
                continue;
            }
            // Size-aware press spring: small buttons snap, large ones
            // settle calmer (see `glint::motion::press_morph_spring`).
            let min_side = match hit {
                SettingsHit::Close => layout.close.w.min(layout.close.h),
                SettingsHit::ToggleRail => layout.rail_toggle.w.min(layout.rail_toggle.h),
                SettingsHit::WallpaperPrev => layout
                    .wallpaper
                    .as_ref()
                    .map_or(36.0, |w| w.prev.w.min(w.prev.h)),
                SettingsHit::WallpaperNext => layout
                    .wallpaper
                    .as_ref()
                    .map_or(36.0, |w| w.next.w.min(w.next.h)),
                _ => 36.0,
            };
            let mut spring = glint::motion::press_morph_spring(0.0, min_side);
            spring.retarget(if pressed == Some(hit) { 1.0 } else { 0.0 });
            self.presses.push((hit.clone(), spring));
        }
        self.presses
            .retain(|(_, spring)| !spring.is_settled() || spring.value.abs() > 1e-6);

        let hover_key = hover.and_then(settings_slider_key);
        let drag_key = pressed.and_then(settings_slider_key);
        for (key, spring) in &mut self.slider_hot {
            let hot = hover_key == Some(key.as_str()) || drag_key == Some(key.as_str());
            spring.retarget(if hot { 1.0 } else { 0.0 });
        }
        for key in [hover_key, drag_key].into_iter().flatten() {
            if !self.slider_hot.iter().any(|(k, _)| k == key) {
                let mut spring = spatial(0.0, MotionRole::FastSpatial);
                spring.retarget(1.0);
                self.slider_hot.push((key.to_owned(), spring));
            }
        }
        self.slider_hot
            .retain(|(_, spring)| !spring.is_settled() || spring.value.abs() > 1e-6);

        for (key, spring) in &mut self.slider_drag {
            spring.retarget(if drag_key == Some(key.as_str()) {
                1.0
            } else {
                0.0
            });
        }
        if let Some(key) = drag_key {
            if !self.slider_drag.iter().any(|(k, _)| k == key) {
                let mut spring = effects(0.0, MotionRole::FastEffects);
                spring.retarget(1.0);
                self.slider_drag.push((key.to_owned(), spring));
            }
        }
        for (key, value) in &[] as &[(&str, f32)] {
            let _ = (key, value);
        }
        self.slider_drag
            .retain(|(_, spring)| !spring.is_settled() || spring.value.abs() > 1e-6);

        for choice in LogoColor::ALL {
            let hit = SettingsHit::Logo(choice);
            let target_radius = if pressed == Some(&hit) {
                SHAPE_S
            } else if logo_color == choice {
                LOGO_CHIP_H * 0.5
            } else {
                SHAPE_S
            };
            if let Some((_, spring)) = self
                .chip_radius
                .iter_mut()
                .find(|(candidate, _)| *candidate == choice)
            {
                spring.retarget(target_radius);
            } else {
                self.chip_radius.push((
                    choice,
                    glint::motion::press_morph_spring(target_radius, LOGO_CHIP_H),
                ));
            }
        }
    }

    pub fn change_page(&mut self, from: SettingsPage, to: SettingsPage) {
        if from == to {
            return;
        }
        let direction = if settings_page_index(to) > settings_page_index(from) {
            1.0
        } else {
            -1.0
        };
        self.start_page_enter(direction);
    }

    /// Starts the incoming page transition from `direction` (+1 = from the
    /// right, -1 = from the left). Also used for the first window open.
    pub fn start_page_enter(&mut self, direction: f32) {
        let direction = if direction < 0.0 { -1.0 } else { 1.0 };
        self.page_slide.value = direction * PAGE_SLIDE_DISTANCE;
        self.page_slide.velocity = -direction * PAGE_ENTER_VELOCITY;
        self.page_slide.retarget(0.0);
        self.page_fade.value = 0.0;
        self.page_fade.velocity = 0.0;
        self.page_fade.retarget(1.0);
    }

    pub fn sync_toggle(&mut self, key: &str, on: bool) {
        let target = if on { 1.0 } else { 0.0 };
        if let Some((_, spring)) = self.toggle_pos.iter_mut().find(|(k, _)| k == key) {
            spring.retarget(target);
        } else {
            self.toggle_pos
                .push((key.to_owned(), spatial(target, MotionRole::FastSpatial)));
        }
    }

    pub fn sync_choice(&mut self, key: &str, value: &str, selected: bool) {
        let id = format!("{key}={value}");
        let target = if selected { 1.0 } else { 0.0 };
        if let Some((_, spring)) = self.choice_sel.iter_mut().find(|(k, _)| k == &id) {
            spring.retarget(target);
        } else {
            self.choice_sel
                .push((id, spatial(target, MotionRole::FastSpatial)));
        }
    }

    pub fn sync_section_fold(&mut self, page_slug: &str, index: usize, open: bool) {
        let id = format!("{page_slug}:{index}");
        let target = if open { 1.0 } else { 0.0 };
        if let Some((_, spring)) = self.section_fold.iter_mut().find(|(k, _)| k == &id) {
            spring.retarget(target);
        } else {
            self.section_fold
                .push((id, spatial(target, MotionRole::DefaultSpatial)));
        }
    }

    pub fn is_animating(&self) -> bool {
        !self.nav_x.is_settled()
            || !self.nav_y.is_settled()
            || !self.nav_w.is_settled()
            || !self.nav_h.is_settled()
            || !self.page_slide.is_settled()
            || !self.page_fade.is_settled()
            || self.layers.iter().any(|(_, spring)| !spring.is_settled())
            || self.presses.iter().any(|(_, spring)| !spring.is_settled())
            || self
                .chip_radius
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .slider_hot
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .slider_drag
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .toggle_pos
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .choice_sel
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self
                .section_fold
                .iter()
                .any(|(_, spring)| !spring.is_settled())
            || self.rail.is_animating()
            || self.pane_sb.is_animating()
            || self.rail_sb.is_animating()
            || self.font_sb.is_animating()
            || !self.wallpaper_scroll.is_settled()
            || self.wallpaper_sb.is_animating()
            || self.text_menu.is_animating()
            || self.ripple_animating()
            || self.easing_active
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        if self.easing_active && dt.is_finite() && dt > 0.0 {
            self.easing_phase = (self.easing_phase + dt / 1.6).rem_euclid(1.0);
        }
        let was_animating = self.is_animating();
        if was_animating {
            self.nav_x.step(dt);
            self.nav_y.step(dt);
            self.nav_w.step(dt);
            self.nav_h.step(dt);
            self.page_slide.step(dt);
            self.page_fade.step(dt);
            self.rail.advance(dt);
            for (_, spring) in &mut self.layers {
                spring.step(dt);
            }
            for (_, spring) in &mut self.presses {
                spring.step(dt);
            }
            for (_, spring) in &mut self.chip_radius {
                spring.step(dt);
            }
            for (_, spring) in &mut self.slider_hot {
                spring.step(dt);
            }
            for (_, spring) in &mut self.slider_drag {
                spring.step(dt);
            }
            for (_, spring) in &mut self.toggle_pos {
                spring.step(dt);
            }
            for (_, spring) in &mut self.choice_sel {
                spring.step(dt);
            }
            for (_, spring) in &mut self.section_fold {
                spring.step(dt);
            }
            self.pane_sb.advance(dt);
            self.rail_sb.advance(dt);
            self.font_sb.advance(dt);
            self.wallpaper_scroll.step(dt);
            self.wallpaper_sb.advance(dt);
            self.text_menu.advance(dt);
            if let Some((_, _, _, tween)) = &mut self.ripple {
                tween.advance(dt);
            }
            if self.ripple_animating() == false {
                self.ripple = None;
            }
        }
        was_animating || self.is_animating()
    }

    pub fn snap(&mut self) {
        self.nav_x.snap();
        self.nav_y.snap();
        self.nav_w.snap();
        self.nav_h.snap();
        self.page_slide.snap();
        self.page_fade.snap();
        self.rail.snap();
        for (_, spring) in &mut self.layers {
            spring.snap();
        }
        for (_, spring) in &mut self.presses {
            spring.snap();
        }
        for (_, spring) in &mut self.chip_radius {
            spring.snap();
        }
        for (_, spring) in &mut self.slider_hot {
            spring.snap();
        }
        for (_, spring) in &mut self.slider_drag {
            spring.snap();
        }
        for (_, spring) in &mut self.toggle_pos {
            spring.snap();
        }
        for (_, spring) in &mut self.choice_sel {
            spring.snap();
        }
        self.pane_sb.snap();
        self.rail_sb.snap();
        self.font_sb.snap();
        self.wallpaper_scroll.snap();
        self.wallpaper_sb.snap();
        self.text_menu.snap();
        self.ripple = None;
    }

    pub fn snapshot(&self) -> SettingsAnim {
        SettingsAnim {
            nav: Rect {
                x: self.nav_x.value,
                y: self.nav_y.value,
                w: self.nav_w.value,
                h: self.nav_h.value,
            },
            page_offset: self.page_slide.value,
            page_alpha: self.page_fade.value,
            rail_t: self.rail_t(),
            layers: self
                .layers
                .iter()
                .map(|(hit, spring)| (hit.clone(), spring.value))
                .collect(),
            presses: self
                .presses
                .iter()
                .map(|(hit, spring)| (hit.clone(), spring.value))
                .collect(),
            chip_radius: self
                .chip_radius
                .iter()
                .map(|(choice, spring)| (*choice, spring.value))
                .collect(),
            slider_hot: self
                .slider_hot
                .iter()
                .map(|(key, spring)| (key.clone(), spring.value))
                .collect(),
            slider_drag: self
                .slider_drag
                .iter()
                .map(|(key, spring)| (key.clone(), spring.value))
                .collect(),
            toggle_pos: self
                .toggle_pos
                .iter()
                .map(|(key, spring)| (key.clone(), spring.value))
                .collect(),
            choice_sel: self
                .choice_sel
                .iter()
                .map(|(key, spring)| (key.clone(), spring.value))
                .collect(),
            section_fold: self
                .section_fold
                .iter()
                .map(|(key, spring)| (key.clone(), spring.value))
                .collect(),
            pane_sb_hot: self.pane_sb.progress().0,
            pane_sb_press: self.pane_sb.progress().1,
            rail_sb_hot: self.rail_sb.progress().0,
            rail_sb_press: self.rail_sb.progress().1,
            font_sb_hot: self.font_sb.progress().0,
            font_sb_press: self.font_sb.progress().1,
            wallpaper_scroll: self.wallpaper_scroll.value,
            wallpaper_sb_hot: self.wallpaper_sb.progress().0,
            wallpaper_sb_press: self.wallpaper_sb.progress().1,
            menu_alpha: self.text_menu.transform().0,
            menu_scale: self.text_menu.transform().1,
            easing_preview_t: if self.easing_active {
                self.easing_phase
            } else {
                1.0
            },
            ripple: self
                .ripple
                .as_ref()
                .and_then(|(hit, surface, local, tween)| {
                    if tween.is_active() {
                        let (grow, fade) = tween.progress();
                        Some(SettingsRippleAnim {
                            hit: hit.clone(),
                            surface: *surface,
                            local: *local,
                            grow,
                            fade,
                        })
                    } else {
                        None
                    }
                }),
        }
    }
}

#[allow(dead_code)]
pub fn settings_scene(model: &SettingsModel) -> Scene {
    settings_scene_with_palette(model, &ThemePalette::default())
}

pub fn settings_scene_with_palette(model: &SettingsModel, palette: &ThemePalette) -> Scene {
    settings_scene_animated_with_look(
        model,
        palette,
        &SettingsAnim::snap(model),
        &LookConfig::default(),
    )
}

#[allow(dead_code)]
pub fn settings_scene_animated(
    model: &SettingsModel,
    palette: &ThemePalette,
    anim: &SettingsAnim,
) -> Scene {
    settings_scene_animated_with_look(model, palette, anim, &LookConfig::default())
}

pub fn settings_scene_animated_with_look(
    model: &SettingsModel,
    palette: &ThemePalette,
    anim: &SettingsAnim,
    look: &LookConfig,
) -> Scene {
    settings_scene_scrolled(model, palette, anim, look, false, 0.0).0
}

pub fn settings_scene_scrolled(
    model: &SettingsModel,
    palette: &ThemePalette,
    anim: &SettingsAnim,
    look: &LookConfig,
    allow_scroll: bool,
    scroll: f32,
) -> (Scene, f32, f32) {
    let (mut base, content, overlay, content_height, scroll_limit) =
        settings_scene_layers(model, palette, anim, look, allow_scroll, scroll);
    base.append_transformed(&content, (0.0, 0.0), 1.0);
    base.append_transformed(&overlay, (0.0, 0.0), 1.0);
    (base, content_height, scroll_limit)
}

pub fn settings_scene_layers(
    model: &SettingsModel,
    palette: &ThemePalette,
    anim: &SettingsAnim,
    look: &LookConfig,
    allow_scroll: bool,
    scroll: f32,
) -> (Scene, Scene, Scene, f32, f32) {
    let palette = Palette::from_theme_with_look(palette, look);
    // Transparent clear: the pane below paints at glass alpha, so the
    // compositor can frost the desktop behind Configure System. An
    // opaque clear made the whole window opaque at every glass level.
    let mut scene = Scene::new([0.0; 4]);
    let layout = settings_layout_for(model, model.height, model.page);

    let glass = with_alpha(palette.container_low, 0.76 + 0.18 * palette.glass_alpha);
    scene.round_rect(0.0, 0.0, model.width, model.height, 0.0, glass);
    scene.round_rect(
        layout.pane.x,
        layout.pane.y,
        1.0,
        layout.pane.h,
        0.0,
        with_alpha(palette.on_surface, 0.09),
    );

    paint_rail(&mut scene, &palette, model, &layout, anim);

    // Page title and body share one slide + fade transition while the
    // rail and close control stay fixed.
    let mut content = Scene::new(hex(0x000000, 0.0));
    let content_height = if allow_scroll {
        model.height.max(900.0)
    } else {
        model.height
    };
    // The dropdown flip test needs the live scroll offset, which arrives as
    // a parameter rather than on the model.
    let mut content_model = model.clone();
    content_model.content_scroll = scroll;
    let content_layout = with_pref_layout(
        settings_layout_for(&content_model, content_height, model.page),
        &content_model,
    );
    let layout = &content_layout;
    paint_header_text(&mut content, &palette, model, &layout);
    match model.page {
        SettingsPage::General => {
            paint_general_page(&mut content, &palette, model, &layout, anim);
            paint_section_chips(&mut content, &palette, model, &layout, anim, scroll);
            if allow_scroll {
                pref_page::paint_body(&mut content, &palette, model, layout, anim);
            } else {
                pref_page::paint(&mut content, &palette, model, layout, anim);
            }
        }
        SettingsPage::Appearance => {
            paint_appearance_hero(&mut content, &palette, model, &layout, anim);
            paint_section_chips(&mut content, &palette, model, &layout, anim, scroll);
            if allow_scroll {
                pref_page::paint_body(&mut content, &palette, model, layout, anim);
            } else {
                pref_page::paint(&mut content, &palette, model, layout, anim);
            }
        }
        SettingsPage::Bar | SettingsPage::Dock => {
            paint_settings_preview(&mut content, &palette, model, &layout, anim);
            if model.page == SettingsPage::Bar {
                let slide = model.bar_widget_slide.clamp(0.0, 1.0);
                let slide_dx = 44.0_f32;
                let show_detail = model.bar_widget.is_some() && slide > 0.001;
                let show_overview = slide < 0.999;
                if show_overview && !show_detail {
                    let overview_scroll = if model.bar_widget.is_some() {
                        model.bar_overview_scroll
                    } else {
                        scroll
                    };
                    let mut overview_model = model.clone();
                    overview_model.bar_widget = None;
                    overview_model.content_scroll = overview_scroll;
                    let overview_layout = with_pref_layout(
                        settings_layout_for(&overview_model, model.height, SettingsPage::Bar),
                        &overview_model,
                    );
                    paint_section_chips(
                        &mut content,
                        &palette,
                        &overview_model,
                        &overview_layout,
                        anim,
                        overview_scroll,
                    );
                    if allow_scroll {
                        pref_page::paint_body(
                            &mut content,
                            &palette,
                            &overview_model,
                            &overview_layout,
                            anim,
                        );
                    } else {
                        pref_page::paint(
                            &mut content,
                            &palette,
                            &overview_model,
                            &overview_layout,
                            anim,
                        );
                    }
                } else {
                    if show_overview {
                        let overview_alpha = (1.0 - slide * 1.8).clamp(0.0, 1.0);
                        if overview_alpha > 0.005 {
                            let mut overview_model = model.clone();
                            overview_model.bar_widget = None;
                            overview_model.content_scroll = model.bar_overview_scroll;
                            let overview_layout = with_pref_layout(
                                settings_layout_for(
                                    &overview_model,
                                    model.height,
                                    SettingsPage::Bar,
                                ),
                                &overview_model,
                            );
                            let mut overview_scene = Scene::new([0.0; 4]);
                            paint_section_chips(
                                &mut overview_scene,
                                &palette,
                                &overview_model,
                                &overview_layout,
                                anim,
                                model.bar_overview_scroll,
                            );
                            if allow_scroll {
                                pref_page::paint_body(
                                    &mut overview_scene,
                                    &palette,
                                    &overview_model,
                                    &overview_layout,
                                    anim,
                                );
                            } else {
                                pref_page::paint(
                                    &mut overview_scene,
                                    &palette,
                                    &overview_model,
                                    &overview_layout,
                                    anim,
                                );
                            }
                            content.append_transformed(
                                &overview_scene,
                                (-slide * slide_dx, scroll - model.bar_overview_scroll),
                                overview_alpha,
                            );
                        }
                    }
                    if show_detail {
                        let detail_alpha = ((slide - 0.12) / 0.88).clamp(0.0, 1.0);
                        if detail_alpha > 0.005 {
                            let mut detail_scene = Scene::new([0.0; 4]);
                            paint_bar_breadcrumb(&mut detail_scene, &palette, model, &layout, anim);
                            if allow_scroll {
                                pref_page::paint_body(
                                    &mut detail_scene,
                                    &palette,
                                    model,
                                    layout,
                                    anim,
                                );
                            } else {
                                pref_page::paint(&mut detail_scene, &palette, model, layout, anim);
                            }
                            content.append_transformed(
                                &detail_scene,
                                ((1.0 - slide) * slide_dx, 0.0),
                                detail_alpha,
                            );
                        }
                    }
                }
            } else {
                paint_section_chips(&mut content, &palette, model, &layout, anim, scroll);
                if allow_scroll {
                    pref_page::paint_body(&mut content, &palette, model, layout, anim);
                } else {
                    pref_page::paint(&mut content, &palette, model, layout, anim);
                }
            }
        }
        SettingsPage::Compositor => {
            compositor_settings::paint(&mut content, &palette, model, &layout, anim);
            if !model.hyprland_tab {
                if allow_scroll {
                    pref_page::paint_body(&mut content, &palette, model, layout, anim);
                } else {
                    pref_page::paint(&mut content, &palette, model, layout, anim);
                }
            }
        }
        SettingsPage::Notifications => {
            notification_settings::paint(&mut content, &palette, model, layout, anim)
        }
        SettingsPage::Matugen => {
            matugen_settings::paint(&mut content, &palette, model, layout, anim)
        }
        SettingsPage::Health => {
            health_settings::paint(&mut content, &palette, model, layout, anim)
        }
        SettingsPage::Search => paint_search_page(&mut content, &palette, model, layout, anim),
        SettingsPage::About => paint_about_page(&mut content, &palette, model, &layout, anim),
        _ => {
            paint_status_strip(&mut content, &palette, model, &layout);
            paint_section_chips(&mut content, &palette, model, &layout, anim, scroll);
            if allow_scroll {
                pref_page::paint_body(&mut content, &palette, model, layout, anim);
            } else {
                pref_page::paint(&mut content, &palette, model, layout, anim);
            }
            if model.page == SettingsPage::Input {
                keybinds_ui::paint(&mut content, &palette, model, layout, anim);
            }
        }
    }
    let viewport = settings_layout_for(model, model.height, model.page).pane;
    let content_bottom = content
        .rects
        .iter()
        .map(|rect| rect.y + rect.h)
        .chain(layout.pref_rows.iter().map(|row| row.rect.bottom()))
        .fold(viewport.y, f32::max);
    let scroll_limit = (content_bottom + 20.0 - viewport.bottom()).max(0.0);
    let scroll = scroll.clamp(0.0, scroll_limit);

    // Scrolling page content as its own layer, hardware-scissored to the
    // pane (inset a hair so rows cannot square over the pane outline).
    let mut clipped = Scene::new(hex(0x000000, 0.0));
    clipped.append_transformed(
        &content,
        (anim.page_offset, -scroll),
        anim.page_alpha.clamp(0.0, 1.0),
    );
    clipped.clip = Some([
        viewport.x + 1.0,
        viewport.y + 1.0,
        (viewport.w - 2.0).max(1.0),
        (viewport.h - 2.0).max(1.0),
    ]);

    // Overlay above the content: smooth top & bottom scroll-edge gradient fades
    // (matching Open With's item list) so rows dissolve instead of hard-clipping,
    // then the collapsed sticky title bar, then the pane/rail scrollbars.
    let mut overlay = Scene::new(hex(0x000000, 0.0));
    let smooth01 = |v: f32| {
        let t = v.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let fade_x = layout.content_x - 8.0;
    let fade_w = (layout.pane.right() - 8.0 - fade_x).max(1.0);
    let top_fade_strength = smooth01(scroll / 28.0);
    let collapse = settings_header_collapse(scroll);
    if top_fade_strength > 0.01 {
        let fade_h = SETTINGS_STICKY_HEADER_H * collapse + 28.0;
        overlay.vertical_fade_rect(
            fade_x,
            layout.pane.y,
            fade_w,
            fade_h,
            [0.0; 4],
            palette.container_low,
            top_fade_strength,
            top_fade_strength * 0.55,
            0.0,
        );
    }
    let bottom_fade_strength = smooth01((scroll_limit - scroll) / 36.0);
    if bottom_fade_strength > 0.01 {
        let bottom_fade_h = 38.0;
        overlay.vertical_fade_rect(
            fade_x,
            layout.pane.bottom() - bottom_fade_h,
            fade_w,
            bottom_fade_h,
            [0.0; 4],
            palette.container_low,
            0.0,
            bottom_fade_strength * 0.55,
            bottom_fade_strength,
        );
    }
    if collapse > 0.01 {
        let bar_x = layout.content_x - 8.0;
        let bar_w = (layout.pane.right() - 10.0 - bar_x).max(40.0);
        let opaque_header = [
            palette.container_low[0],
            palette.container_low[1],
            palette.container_low[2],
            collapse.clamp(0.0, 1.0),
        ];
        overlay.rect(bar_x, layout.pane.y + 1.0, bar_w, 56.0, opaque_header);
    }
    // Keep section jump-chip shortcuts pinned right below the sticky header
    // bar once scrolled past their natural position so they are always at hand.
    if allow_scroll && !layout.section_chips.is_empty() {
        let pinned_y = layout.pane.y + 62.0;
        let chips_top = layout
            .section_chips
            .iter()
            .map(|(_, _, r)| r.y)
            .fold(f32::INFINITY, f32::min);
        let chips_bottom = layout
            .section_chips
            .iter()
            .map(|(_, _, r)| r.bottom())
            .fold(f32::NEG_INFINITY, f32::max);
        if chips_top - scroll < pinned_y {
            let shift_y = pinned_y - chips_top;
            let bar_h = (chips_bottom - chips_top) + 12.0;
            let opaque_bg = [
                palette.container_low[0],
                palette.container_low[1],
                palette.container_low[2],
                1.0,
            ];
            overlay.rect(
                fade_x,
                pinned_y - 6.0,
                fade_w,
                bar_h,
                opaque_bg,
            );
            overlay.vertical_fade_rect(
                fade_x,
                pinned_y - 6.0 + bar_h,
                fade_w,
                18.0,
                [0.0; 4],
                opaque_bg,
                1.0,
                0.45,
                0.0,
            );
            let anchor_y = layout.pane.y + scroll + 160.0;
            let active_idx = layout
                .pref_sections
                .iter()
                .rev()
                .find(|(_, rect)| rect.y <= anchor_y)
                .map(|(index, _)| *index)
                .unwrap_or(0);
            for &(index, label, orig_rect) in &layout.section_chips {
                let rect = Rect::new(orig_rect.x, orig_rect.y + shift_y, orig_rect.w, orig_rect.h);
                let hit = SettingsHit::SectionJump(index);
                let active = index == active_idx;
                let radius = rect.h * 0.5;
                if active {
                    overlay.round_rect(
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        radius,
                        palette.secondary_container,
                    );
                } else {
                    overlay.outlined_round_rect(
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        radius,
                        1.0,
                        palette.with_blur(palette.container_high),
                        with_alpha(palette.outline_variant, 0.55),
                    );
                }
                if let Some(hl) = overlay_for(model, anim, &hit, &palette) {
                    overlay.round_rect(rect.x, rect.y, rect.w, rect.h, radius, hl);
                }
                let ink = if active {
                    palette.on_secondary_container
                } else if is_hot(model, &hit) {
                    palette.on_surface
                } else {
                    palette.on_surface_variant
                };
                overlay.text_anchored(
                    rect.cx(),
                    text_vcenter(rect.cy(), 12.0),
                    label,
                    12.0,
                    if active { 600 } else { 500 },
                    ink,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }
    if collapse > 0.01 {
        let sticky_size = palette.role_size(TypeRole::HeadlineSmall);
        let bar_cy = layout.pane.y + 32.0;
        let icon_size = 22.0;
        let icon_cx = layout.content_x - 8.0 + 26.0;
        overlay.text_anchored(
            icon_cx,
            icon_vcenter(bar_cy, icon_size),
            model.page.icon(),
            icon_size,
            400,
            with_alpha(palette.on_surface, collapse),
            FontFamily::Icons,
            TextAnchor::Center,
        );
        overlay.text(
            icon_cx + icon_size * 0.5 + 12.0,
            text_vcenter(bar_cy, sticky_size),
            model.page.title(),
            sticky_size,
            700,
            with_alpha(palette.on_surface, collapse),
            FontFamily::Sans,
        );
    }
    // The tooltip-theme conversion drops `primary` back to the default
    // palette (a peachy red) — restore the live accent so a held scrollbar
    // turns accent-coloured, never red.
    let mut tip_theme = palette.to_tooltip_theme();
    tip_theme.primary = palette.primary_rgb;
    if let Some(metrics) = settings_pane_scrollbar_metrics(&content_model, scroll, scroll_limit) {
        glint::widgets::scrollbar_animated(
            &mut overlay,
            metrics,
            &tip_theme,
            anim.pane_sb_hot,
            anim.pane_sb_press,
            5.0,
            8.0,
        );
    }
    let base_layout = settings_layout_for(model, model.height, model.page);
    if let Some(metrics) = settings_rail_scrollbar_metrics(&base_layout, model.height) {
        glint::widgets::scrollbar_animated(
            &mut overlay,
            metrics,
            &tip_theme,
            anim.rail_sb_hot,
            anim.rail_sb_press,
            5.0,
            8.0,
        );
    }
    // Header action buttons live in the overlay layer so scrolled page
    // cards/text can never cover them; they stay fixed over the sticky bar.
    paint_header_close(&mut overlay, &palette, model, &base_layout, anim);
    if model.keyboard_focus {
        if let Some((mut rect, fixed)) = model
            .focused_control
            .as_ref()
            .and_then(|hit| settings_hit_rect(model, hit, content_height, 0.0))
        {
            if !fixed {
                rect.y -= scroll;
            }
            if rect.y >= viewport.y && rect.bottom() <= viewport.bottom() {
                overlay.outlined_round_rect(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    (rect.w - 2.0).max(1.0),
                    (rect.h - 2.0).max(1.0),
                    12.0,
                    1.5,
                    [0.0; 4],
                    palette.primary,
                );
            }
        }
    }
    paint_text_menu(&mut overlay, &palette, model, anim, &tip_theme);

    (scene, clipped, overlay, content_height, scroll_limit)
}

/// The right-click text menu (Cut/Copy/Paste/Select all), entering with
/// the shared Lucid emphasized-decel tween about its anchor point.
pub fn paint_text_menu(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    theme: &ThemePalette,
) {
    let Some(menu) = &model.text_menu else {
        return;
    };
    // Painted by the shared libglint menu core (the same ContextMenu
    // every other popup uses): glass card + icons + state layers,
    // entering with the shared tween about the anchor.
    let rect = settings_text_menu_rect(model.width, model.height, menu.x, menu.y);
    let labels = [
        ("cut", "Cut", "Ctrl+X", "content_cut"),
        ("copy", "Copy", "Ctrl+C", "content_copy"),
        ("paste", "Paste", "Ctrl+V", "content_paste"),
        ("select_all", "Select all", "Ctrl+A", "select_all"),
    ];
    let entries: Vec<glint::menu::MenuEntry> = labels
        .iter()
        .enumerate()
        .map(|(index, (id, label, hint, icon))| {
            glint::menu::MenuEntry::item_icon(*id, *label, icon)
                .hint(*hint)
                .disabled(!crate::render::paint::settings_text_menu_item_enabled(
                    index,
                    menu.has_selection,
                    menu.can_paste,
                ))
        })
        .collect();
    let mut core = glint::menu::Menu::new(entries);
    if let Some(hover) = menu.hover {
        core.set_focus(hover);
    }
    let metrics = glint::menu::MenuMetrics {
        pad: SETTINGS_TEXT_MENU_PAD,
        row_h: SETTINGS_TEXT_MENU_ROW_H,
        font_size: 13.5,
        hint_size: 11.5,
        ..glint::menu::MenuMetrics::default()
    };
    core.paint_at(
        scene,
        rect,
        (menu.x, menu.y),
        anim.menu_scale,
        anim.menu_alpha,
        1.0,
        &metrics,
        theme,
        palette.glass_alpha,
    );
}

pub fn paint_search_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let field_size = palette.role_size(TypeRole::BodyLarge);
    let field = settings_search_field_rect(layout);
    scene.round_rect(
        field.x,
        field.y,
        field.w,
        field.h,
        field.h * 0.5,
        palette.container_high,
    );
    let hit = SettingsHit::SearchFocus;
    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
        scene.round_rect(field.x, field.y, field.w, field.h, field.h * 0.5, overlay);
    }
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &hit,
        RippleSurface::Content,
        field,
        [field.h * 0.5; 4],
    );
    scene.text_anchored(
        field.x + 22.0,
        icon_vcenter(field.cy(), 19.0),
        "search",
        19.0,
        400,
        palette.on_surface_variant,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let query = model.search_query.trim();
    let raw_query = model.search_query.clone();
    let text_x = field.x + 42.0;
    let max_w = (field.w - 56.0).max(30.0);
    let spec = glint::field::TextFieldSpec {
        text: &raw_query,
        cursor: model.search_cursor,
        anchor: model.search_anchor,
        placeholder: "Search settings",
        caret_visible: model.search_focus && model.caret_visible,
    };
    let colors = glint::field::TextFieldColors {
        text: palette.on_surface,
        placeholder: palette.on_surface_variant,
        selection: with_alpha(palette.primary, 0.35),
        caret: palette.on_surface,
        leading: palette.on_surface_variant,
        trailing: palette.on_surface_variant,
    };
    glint::field::paint_inline_edit(
        scene,
        text_x,
        field.cy(),
        field_size,
        TypeRole::BodyLarge.weight(),
        max_w,
        &spec,
        &colors,
    );
    if query.is_empty() {
        // No instructional subtitle: the field's own placeholder says
        // what to type, and results appear as soon as there is a query.
        return;
    }
    let rows = search_result_layouts(model, layout, model.height);
    if rows.is_empty() {
        scene.paragraph(
            layout.content_x + 4.0,
            field.bottom() + 22.0,
            &format!("Nothing matches “{query}”."),
            palette.role_size(TypeRole::BodyMedium),
            TypeRole::BodyMedium.weight(),
            palette.on_surface_variant,
            (layout.content_w - 8.0).max(40.0),
        );
        return;
    }
    for row in rows {
        let hit = SettingsHit::SearchResult(row.page, row.key);
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            SHAPE_L_INC,
            palette.with_blur(palette.container_high),
        );
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect(
                row.rect.x,
                row.rect.y,
                row.rect.w,
                row.rect.h,
                SHAPE_L_INC,
                overlay,
            );
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &hit,
            RippleSurface::Content,
            row.rect,
            [SHAPE_L_INC; 4],
        );
        let title_size = palette.role_size(TypeRole::TitleSmall);
        let has_description = !row.description.trim().is_empty();
        let title_y = if has_description {
            row.rect.y + 12.0
        } else {
            text_vcenter(row.rect.cy(), title_size)
        };
        if row.key.is_empty() {
            scene.text(
                row.rect.x + 20.0,
                title_y,
                &row.title,
                title_size,
                TypeRole::TitleSmall.weight(),
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text_anchored(
                row.rect.right() - 18.0,
                text_vcenter(row.rect.cy(), palette.role_size(TypeRole::LabelSmall)),
                "PAGE",
                palette.role_size(TypeRole::LabelSmall),
                TypeRole::LabelSmall.weight(),
                palette.primary,
                FontFamily::Sans,
                TextAnchor::End,
            );
        } else {
            scene.text(
                row.rect.x + 20.0,
                title_y,
                &capped_text(&row.title, (row.rect.w - 128.0).max(40.0), title_size),
                title_size,
                TypeRole::TitleSmall.weight(),
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text_anchored(
                row.rect.right() - 18.0,
                text_vcenter(
                    if has_description {
                        row.rect.y + 20.0
                    } else {
                        row.rect.cy()
                    },
                    palette.role_size(TypeRole::LabelSmall),
                ),
                row.page.title(),
                palette.role_size(TypeRole::LabelSmall),
                TypeRole::LabelSmall.weight(),
                palette.primary,
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
        if has_description {
            scene.text(
                row.rect.x + 20.0,
                row.rect.y + 36.0,
                &capped_text(
                    &row.description,
                    (row.rect.w - 40.0).max(40.0),
                    palette.role_size(TypeRole::BodySmall),
                ),
                palette.role_size(TypeRole::BodySmall),
                TypeRole::BodySmall.weight(),
                palette.on_surface_variant,
                FontFamily::Sans,
            );
        }
    }
}

/// Keyboard focus order for the current layout: header actions, search, rail,
/// then page controls in reading order.
pub fn settings_focus_order(model: &SettingsModel, layout: &SettingsLayout) -> Vec<SettingsHit> {
    let mut order = Vec::new();
    order.push(SettingsHit::ToggleRail);
    order.push(SettingsHit::SearchFocus);
    if layout.reset.w > 0.0 {
        order.push(SettingsHit::ResetPage(model.page));
    }
    if layout.close.w > 0.0 {
        order.push(SettingsHit::Close);
    }
    // The account card is the way into Users (no rail row for it), so it
    // keeps its tab stop here ahead of the rail destinations.
    order.push(SettingsHit::Nav(SettingsPage::Users));
    for (page, .., _) in &layout.nav {
        order.push(SettingsHit::Nav(*page));
    }
    for (choice, _) in &layout.logo_chips {
        order.push(SettingsHit::Logo(*choice));
    }
    if let Some(_wallpaper) = &layout.wallpaper {
        order.push(SettingsHit::WallpaperPrev);
        order.push(SettingsHit::WallpaperNext);
    }
    for &(index, _, _) in &layout.section_chips {
        order.push(SettingsHit::SectionJump(index));
    }
    for (hyprland, _) in &layout.compositor_segments {
        order.push(SettingsHit::CompositorKind(*hyprland));
    }
    let pref_rows_hidden = model.page == SettingsPage::Compositor && model.hyprland_tab;
    if let Some(page) = layout.pref_page {
        for &(index, _) in &layout.pref_sections {
            if pref_page::section_is_collapsible(&page.sections[index], page, model) {
                order.push(SettingsHit::SectionToggle(index));
            }
        }
    }
    for row in &layout.pref_rows {
        if !row.enabled || pref_rows_hidden {
            continue;
        }
        match row.control {
            PrefControl::Toggle { key } => order.push(SettingsHit::PrefToggle(key)),
            PrefControl::Choice { .. } => {
                for (choice, _) in &row.choices {
                    order.push(SettingsHit::PrefChoice(row.key, choice.value));
                }
            }
            PrefControl::Dropdown { key, .. } | PrefControl::FontChoice { key } => {
                order.push(SettingsHit::PrefFontTrigger(key));
            }
            PrefControl::Number { key, .. } => {
                order.push(SettingsHit::PrefValue(key, 0.0));
            }
            PrefControl::Action { key, .. } => {
                order.push(SettingsHit::PrefAction(key));
            }
            PrefControl::Easing {
                key,
                default_curve,
                ..
            } => {
                order.push(SettingsHit::PrefEasing(
                    key,
                    bwliss_shell::prefs_schema::EasingValue::Curve(default_curve),
                ));
            }
        }
    }
    order
}

/// Scroll offset that reveals a settings control on `page`, for search
/// result navigation and keyboard focus scrolling.
pub fn settings_reveal_scroll(model: &SettingsModel, page: SettingsPage, key: &str) -> Option<f32> {
    if key.is_empty() {
        return Some(0.0);
    }
    let mut probe = model.clone();
    probe.page = page;
    if let Some(pref_page) = pref_page_for(page) {
        if let Some(idx) = pref_page
            .sections
            .iter()
            .position(|s| s.rows.iter().any(|r| r.control.key() == key))
        {
            if !probe.expanded_sections.contains(&idx) {
                probe.expanded_sections.push(idx);
            }
        }
    }
    let layout = with_pref_layout(
        settings_layout_with_rail(
            model.width,
            4000.0,
            page,
            model.sidebar_collapsed,
            !model.search_query.trim().is_empty(),
        ),
        &probe,
    );
    let row = layout.pref_rows.iter().find(|row| row.key == key)?;
    Some((row.rect.y - layout.pane.y - 150.0).max(0.0))
}

pub fn focus_neighbor(
    order: &[SettingsHit],
    current: Option<&SettingsHit>,
    direction: i32,
) -> Option<SettingsHit> {
    if order.is_empty() {
        return None;
    }
    let step = if direction < 0 { -1 } else { 1 };
    let index = current
        .and_then(|hit| order.iter().position(|candidate| candidate == hit))
        .map(|index| index as i32)
        .unwrap_or(if step < 0 { 0 } else { -1 });
    let len = order.len() as i32;
    let next = (index + step).rem_euclid(len) as usize;
    order.get(next).cloned()
}

pub fn is_hot(model: &SettingsModel, hit: &SettingsHit) -> bool {
    model.hover.as_ref() == Some(hit)
}

fn layer_hit_key(hit: &SettingsHit) -> SettingsHit {
    match hit {
        SettingsHit::PrefValue(key, _) => SettingsHit::PrefValue(key, 0.0),
        other => other.clone(),
    }
}

pub fn state_layer_alpha(anim: &SettingsAnim, model: &SettingsModel, hit: &SettingsHit) -> f32 {
    anim.layer(hit).unwrap_or_else(|| {
        if model.pressed.as_ref() == Some(hit) {
            STATE_PRESSED
        } else if model.hover.as_ref() == Some(hit) {
            STATE_HOVER
        } else {
            0.0
        }
    })
}

pub fn press_progress(anim: &SettingsAnim, model: &SettingsModel, hit: &SettingsHit) -> f32 {
    anim.press(hit)
        .unwrap_or(if model.pressed.as_ref() == Some(hit) {
            1.0
        } else {
            0.0
        })
}

pub fn overlay_for(
    model: &SettingsModel,
    anim: &SettingsAnim,
    hit: &SettingsHit,
    palette: &Palette,
) -> Option<Rgba> {
    let alpha = state_layer_alpha(anim, model, hit).clamp(0.0, STATE_PRESSED * 1.5);
    if alpha <= 0.0005 {
        return None;
    }
    let content = match hit {
        SettingsHit::WallpaperNext => palette.on_primary,
        SettingsHit::Nav(page) if model.page == *page => palette.on_secondary_container,
        SettingsHit::Logo(choice) if model.logo_color == *choice => palette.on_secondary_container,
        _ => palette.on_surface,
    };
    Some(with_alpha(content, alpha))
}

/// Paints the in-flight press ripple for `hit` clipped to `rect`'s exact
/// rounded rect `radii` (Lucid `StateLayer`): the wave grows from the
/// press point recorded at press time (`local`, in the same coordinate
/// space as `rect`) and can never spill or drift from its parent button.
/// Call right after the button's state-layer wash.
pub fn paint_hit_ripple(
    scene: &mut Scene,
    anim: &SettingsAnim,
    palette: &Palette,
    hit: &SettingsHit,
    surface: RippleSurface,
    rect: Rect,
    radii: [f32; 4],
) {
    let Some(ripple) = &anim.ripple else {
        return;
    };
    if ripple.hit != *hit || ripple.surface != surface {
        return;
    }
    let tint = match hit {
        SettingsHit::WallpaperNext => palette.on_primary,
        SettingsHit::ReopenOnboarding => palette.primary,
        SettingsHit::Nav(page) if ripple.surface == RippleSurface::Window => palette.on_surface,
        _ => palette.on_surface,
    };
    glint::widgets::press_ripple(
        scene,
        rect,
        radii,
        ripple.local,
        ripple.grow,
        ripple.fade,
        0.12,
        tint,
    );
}

pub fn paint_rail(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    // Everything inside the rail interpolates with the fold progress
    // (Lucid `railT`): labels and headings fade on their own thresholds,
    // icons slide between their folded and unfolded anchors.
    let rail_t = layout.rail_t;
    let label_fade = settings_rail_label_fade(rail_t);
    let heading_fade = settings_rail_heading_fade(rail_t);
    let faded = |color: Rgba, fade: f32| with_alpha(color, color[3] * fade);

    let toggle_hit = SettingsHit::ToggleRail;
    let toggle_rect = layout.rail_toggle;
    // Lucid disables the button below 880 wide (opacity 0.38, no hover).
    let toggle_enabled = settings_expanded(model.width);
    if heading_fade > 0.01 {
        let mark_x = toggle_rect.right() + 12.0;
        scene.mark(mark_x, 27.0, 24.0, model.mark_tint, heading_fade);
        scene.text(
            mark_x + 35.0,
            text_vcenter(39.0, 19.0),
            "Bwliss",
            palette.role_size(TypeRole::TitleLarge),
            TypeRole::TitleLarge.weight(),
            faded(palette.on_surface, heading_fade),
            FontFamily::Sans,
        );
    }

    let toggle_radius = pressed_radius(
        toggle_rect.h * 0.5,
        press_progress(anim, model, &toggle_hit),
    );
    if let Some(overlay) = overlay_for(model, anim, &toggle_hit, palette) {
        scene.round_rect(
            toggle_rect.x,
            toggle_rect.y,
            toggle_rect.w,
            toggle_rect.h,
            toggle_radius,
            overlay,
        );
    }
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &toggle_hit,
        RippleSurface::Window,
        toggle_rect,
        [toggle_radius; 4],
    );
    let toggle_icon = "menu";
    let toggle_size = 22.0;
    let toggle_fg = if toggle_enabled && is_hot(model, &toggle_hit) {
        palette.on_surface
    } else {
        palette.on_surface_variant
    };
    scene.text_anchored(
        toggle_rect.cx(),
        icon_vcenter(toggle_rect.cy(), toggle_size),
        toggle_icon,
        toggle_size,
        400,
        if toggle_enabled {
            toggle_fg
        } else {
            faded(toggle_fg, STATE_DISABLED)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );

    // Account card (Lucid UserCard): avatar, name and the way into Users.
    {
        let card = layout.user_card;
        let selected = model.page == SettingsPage::Users;
        let card_fill = if selected {
            palette.secondary_container
        } else {
            palette.container_high
        };
        scene.round_rect(card.x, card.y, card.w, card.h, card.h * 0.5, card_fill);
        let user_hit = SettingsHit::Nav(SettingsPage::Users);
        if let Some(overlay) = overlay_for(model, anim, &user_hit, palette) {
            scene.round_rect(card.x, card.y, card.w, card.h, card.h * 0.5, overlay);
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &user_hit,
            RippleSurface::Window,
            card,
            [card.h * 0.5; 4],
        );
        let hot = is_hot(model, &user_hit);
        let fg = if selected {
            palette.on_secondary_container
        } else if hot {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        let avatar_size = 40.0;
        // Lucid UserCard.avatarX: 20 per expanded rail, centred when folded.
        let avatar_x = card.x + 20.0 * rail_t + ((card.w - avatar_size) * 0.5) * (1.0 - rail_t);
        let avatar_rect = Rect {
            x: avatar_x,
            y: card.cy() - avatar_size * 0.5,
            w: avatar_size,
            h: avatar_size,
        };
        glint::feedback::paint_avatar(
            scene,
            &glint::feedback::AvatarSpec {
                rect: avatar_rect,
                initials: &model.user_initials,
                image: model.user_avatar.as_ref().map(std::sync::Arc::clone),
                background: palette.secondary_container,
                ink: palette.on_secondary_container,
                font_size: palette.role_size(TypeRole::LabelLarge),
            },
        );
        if label_fade > 0.01 {
            let text_x = avatar_x + 52.0;
            let text_w = (card.right() - 34.0 - text_x).max(20.0);
            let name_size = palette.role_size(TypeRole::BodyLarge);
            let sub_size = palette.role_size(TypeRole::BodySmall);
            let name = if model.user_display.is_empty() {
                "Account".to_owned()
            } else {
                capped_text(&model.user_display, text_w, name_size)
            };
            scene.text(
                text_x,
                text_vcenter(card.cy() - 8.0, name_size),
                name,
                name_size,
                TypeRole::BodyLarge.weight(),
                faded(fg, label_fade),
                FontFamily::Sans,
            );
            let sub = if model.user_subtitle.is_empty() {
                "Users and accounts".to_owned()
            } else {
                capped_text(&model.user_subtitle, text_w, sub_size)
            };
            scene.text(
                text_x,
                text_vcenter(card.cy() + 11.0, sub_size),
                sub,
                sub_size,
                TypeRole::BodySmall.weight(),
                faded(
                    if selected {
                        with_alpha(palette.on_secondary_container, 0.75)
                    } else {
                        palette.on_surface_variant
                    },
                    label_fade,
                ),
                FontFamily::Sans,
            );
            scene.text_anchored(
                card.right() - 16.0,
                icon_vcenter(card.cy(), 18.0),
                "chevron_right",
                18.0,
                400,
                faded(fg, label_fade * 0.7),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
    }

    let search_hit = SettingsHit::SearchFocus;
    {
        let rect = layout.search;
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.h * 0.5,
            palette.container_high,
        );
        if let Some(overlay) = overlay_for(model, anim, &search_hit, palette) {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &search_hit,
            RippleSurface::Window,
            rect,
            [rect.h * 0.5; 4],
        );
        // The magnifier slides from the field's left edge (unfolded) to its
        // centre (folded); the text rides the label fade.
        let icon_cx = rect.cx() + (rect.x + 20.0 - rect.cx()) * rail_t;
        let icon_size = 19.0 - rail_t;
        scene.text_anchored(
            icon_cx,
            icon_vcenter(rect.cy(), icon_size),
            "search",
            icon_size,
            400,
            if model.search_query.trim().is_empty() {
                palette.on_surface_variant
            } else {
                palette.primary
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if label_fade > 0.01 {
            let raw = &model.search_query;
            let rail_field_size = palette.role_size(TypeRole::BodyMedium);
            let max_w = (rect.w - 48.0).max(20.0);
            let spec = glint::field::TextFieldSpec {
                text: raw,
                cursor: model.search_cursor,
                anchor: model.search_anchor,
                placeholder: "Search settings",
                // Only the focused surface draws a caret: on the Search page
                // the large field owns it.
                caret_visible: model.search_focus
                    && model.page != SettingsPage::Search
                    && model.caret_visible,
            };
            let fade = |c: Rgba| with_alpha(c, c[3] * label_fade);
            let colors = glint::field::TextFieldColors {
                text: fade(if raw.trim().is_empty() {
                    palette.on_surface_variant
                } else {
                    palette.on_surface
                }),
                placeholder: fade(palette.on_surface_variant),
                selection: fade(with_alpha(palette.primary, 0.35)),
                caret: fade(palette.on_surface),
                leading: fade(palette.on_surface_variant),
                trailing: fade(palette.on_surface_variant),
            };
            glint::field::paint_inline_edit(
                scene,
                rect.x + 38.0,
                rect.cy(),
                rail_field_size,
                TypeRole::BodyMedium.weight(),
                max_w,
                &spec,
                &colors,
            );
        }
    }

    let nav_view_top = layout.search.bottom() + 8.0;
    let nav_view_bottom = (model.height - 8.0).max(nav_view_top);
    let nav_row_h = layout
        .nav
        .first()
        .map_or(38.0, |(_, _, _, rect)| rect.h.max(1.0));
    let rail_fade_at = |y: f32| {
        settings_rail_scroll_fade(
            y,
            nav_view_top,
            nav_view_bottom,
            layout.rail_scroll,
            layout.rail_scroll_limit,
            nav_row_h,
        )
    };

    if let Some((_, _, _, rect)) = layout.nav.iter().find(|(page, ..)| *page == model.page) {
        let mut nav = if anim.nav.w > 0.0 && anim.nav.h > 0.0 {
            anim.nav
        } else {
            *rect
        };
        // Mid-fold the pill springs lag the rail width; never let it spill
        // past the rail's right edge into the pane, nor past the rail
        // viewport while the rail scrolls.
        nav.w = nav.w.min((layout.rail_w - nav.x).max(0.0));
        let pill_y = nav.y.max(nav_view_top);
        let pill_bottom = nav.bottom().min(nav_view_bottom);
        if nav.w > 0.0 && pill_bottom > pill_y {
            let pill_h = pill_bottom - pill_y;
            let pill_radius = (nav.h * 0.5).min(pill_h * 0.5);
            let top_a = rail_fade_at(pill_y);
            let mid_a = rail_fade_at(pill_y + pill_h * 0.45);
            let bottom_a = rail_fade_at(pill_bottom);
            if top_a < 0.999 || mid_a < 0.999 || bottom_a < 0.999 {
                scene.vertical_fade_rect(
                    nav.x,
                    pill_y,
                    nav.w,
                    pill_h,
                    [pill_radius; 4],
                    palette.secondary_container,
                    top_a,
                    mid_a,
                    bottom_a,
                );
            } else {
                scene.round_rect(
                    nav.x,
                    pill_y,
                    nav.w,
                    pill_h,
                    pill_radius,
                    palette.secondary_container,
                );
            }
        }
    }

    for (page, group, icon, rect) in &layout.nav {
        let hit = SettingsHit::Nav(*page);
        let active = model.page == *page;
        let radius = rect.h * 0.5;
        // Rows slide continuously through the rail viewport. Their visible
        // slice is gradient-faded at the top and bottom edges (the OpenWith
        // list treatment), and glyphs fade with the same gradient so nothing
        // pops in or out at a hard clip line.
        let vis_y = rect.y.max(nav_view_top);
        let vis_bottom = rect.bottom().min(nav_view_bottom);
        if vis_bottom <= vis_y {
            continue;
        }
        let vis_h = vis_bottom - vis_y;
        let vis_radius = radius.min(vis_h * 0.5);
        let top_a = rail_fade_at(vis_y);
        let mid_a = rail_fade_at(vis_y + vis_h * 0.45);
        let bottom_a = rail_fade_at(vis_bottom);
        let fade_slice = top_a < 0.999 || mid_a < 0.999 || bottom_a < 0.999;
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            if fade_slice {
                scene.vertical_fade_rect(
                    rect.x,
                    vis_y,
                    rect.w,
                    vis_h,
                    [vis_radius; 4],
                    overlay,
                    top_a,
                    mid_a,
                    bottom_a,
                );
            } else {
                scene.round_rect(rect.x, vis_y, rect.w, vis_h, vis_radius, overlay);
            }
        }
        let content_a = rail_fade_at(rect.cy());
        let fully_visible =
            rect.y >= nav_view_top - 0.01 && rect.bottom() <= nav_view_bottom + 0.01;
        if fully_visible && content_a >= 0.999 {
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Window,
                *rect,
                [radius; 4],
            );
        }

        let hot = is_hot(model, &hit);
        let icon_ink = if active {
            palette.on_secondary_container
        } else if hot {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        let label_ink = if active { palette.secondary } else { icon_ink };

        // Group heading: printed while unfolded, a short rule once folded
        // (Lucid's heading item shrinks to the rule).
        let page_index = NAV_PAGES
            .iter()
            .position(|(candidate, ..)| candidate == page)
            .unwrap_or(0);
        let group_start = page_index == 0 || NAV_PAGES[page_index - 1].1 != *group;
        if group_start {
            let heading_vis = rail_fade_at(rect.y - 9.0);
            let heading_alpha = heading_fade * heading_vis;
            if heading_alpha > 0.01 {
                scene.text(
                    rect.x + 8.0,
                    text_vcenter(rect.y - 9.0, palette.role_size(TypeRole::LabelSmall)),
                    *group,
                    palette.role_size(TypeRole::LabelSmall),
                    TypeRole::LabelSmall.weight(),
                    faded(palette.primary, heading_alpha),
                    FontFamily::Sans,
                );
            }
            let rule_alpha = settings_rail_rule_fade(rail_t) * rail_fade_at(rect.y - 8.0);
            if rule_alpha > 0.01 {
                scene.round_rect(
                    (layout.rail_w - 22.0) * 0.5,
                    rect.y - 8.5,
                    22.0,
                    1.5,
                    0.75,
                    faded(palette.outline, rule_alpha),
                );
            }
        }
        if content_a <= 0.02 || rect.cy() < nav_view_top || rect.cy() > nav_view_bottom {
            continue;
        }
        // Icon + label painted by the shared navigation-rail row widget;
        // the animated selection pill above supplies the active fill.
        let tight = rect.w < 100.0;
        let open_size = if tight { 17.0 } else { 20.0 };
        let folded_size = (rect.h * 0.56).clamp(14.0, 22.0);
        let icon_size = folded_size + (open_size - folded_size) * rail_t;
        let fade_ink = |ink: Rgba| with_alpha(ink, ink[3] * content_a);
        let style = glint::navigation::NavRailStyle {
            row_h: rect.h,
            radius,
            icon_size,
            font_size: palette.role_size(TypeRole::BodyLarge),
            weight: TypeRole::BodyLarge.weight() as f32,
            selected_weight: 600.0,
            selected_fill: [0.0; 4],
            selected_ink: fade_ink(label_ink),
            idle_ink: fade_ink(icon_ink),
            state_tint: palette.on_surface,
            icon_inset: if tight { 14.0 } else { 22.0 } - icon_size * 0.5,
            icon_gap: 5.0,
        };
        let item = glint::navigation::NavItem {
            label: page.rail_label(),
            icon,
            badge: None,
            selected: active,
            filled: false,
        };
        // The animated state layer above already paints hover/press for this
        // row; hand the widget zero progress so it only draws the shared
        // icon/label geometry and never snaps a duplicate hover fill on top.
        glint::navigation::paint_nav_item_progress(
            scene, *rect, &item, label_fade, 0.0, 0.0, &style,
        );
    }
}

pub fn paint_header_text(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
) {
    let title_size = palette.role_size(TypeRole::HeadlineMedium);
    let max_title_w = (layout.content_w - 144.0).max(80.0);
    scene.text(
        layout.content_x,
        text_vcenter(layout.pane.y + 56.0, title_size),
        &capped_text(model.page.title(), max_title_w, title_size),
        title_size,
        TypeRole::HeadlineMedium.weight(),
        palette.on_surface,
        FontFamily::Sans,
    );
}

pub fn paint_header_close(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    if layout.reset.w > 0.0 {
        let reset_hit = SettingsHit::ResetPage(model.page);
        let reset_full = layout.reset.h * 0.5;
        let reset_radius = pressed_radius(reset_full, press_progress(anim, model, &reset_hit));
        let armed = model.reset_armed;
        if armed {
            scene.round_rect(
                layout.reset.x,
                layout.reset.y,
                layout.reset.w,
                layout.reset.h,
                reset_radius,
                palette.error,
            );
        } else {
            scene.outlined_round_rect(
                layout.reset.x,
                layout.reset.y,
                layout.reset.w,
                layout.reset.h,
                reset_radius,
                1.0,
                palette.with_blur(palette.container_high),
                with_alpha(palette.outline_variant, 0.7),
            );
        }
        if let Some(overlay) = overlay_for(model, anim, &reset_hit, palette) {
            scene.round_rect(
                layout.reset.x,
                layout.reset.y,
                layout.reset.w,
                layout.reset.h,
                reset_radius,
                overlay,
            );
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &reset_hit,
            RippleSurface::Window,
            layout.reset,
            [reset_radius; 4],
        );
        let fg = if armed {
            rgba(palette.on_error_rgb, 1.0)
        } else if is_hot(model, &reset_hit) {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        let label = if armed { "Reset?" } else { "Reset" };
        let icon_w = 16.0;
        let gap = 5.0;
        let text_w = label.chars().count() as f32 * 6.8;
        let group_x = layout.reset.cx() - (icon_w + gap + text_w) * 0.5;
        let icon_x = group_x + icon_w * 0.5;
        scene.text_anchored(
            icon_x,
            icon_vcenter(layout.reset.cy(), icon_w),
            "restart_alt",
            icon_w,
            500,
            fg,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        scene.text(
            group_x + icon_w + gap,
            text_vcenter(layout.reset.cy(), 12.5),
            label,
            12.5,
            if armed { 600 } else { 500 },
            fg,
            FontFamily::Sans,
        );
    }

    if !model.show_close || layout.close.w <= 0.0 {
        return;
    }
    let hit = SettingsHit::Close;
    let full = layout.close.h * 0.5;
    let radius = pressed_radius(full, press_progress(anim, model, &hit));
    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
        scene.round_rect(
            layout.close.x,
            layout.close.y,
            layout.close.w,
            layout.close.h,
            radius,
            overlay,
        );
    }
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &hit,
        RippleSurface::Window,
        layout.close,
        [radius; 4],
    );
    scene.text_anchored(
        layout.close.cx(),
        icon_vcenter(layout.close.cy(), 20.0),
        "close",
        20.0,
        400,
        palette.on_surface,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

/// Large top app bar collapse progress (`0` tall, `1` compact) on scroll.
pub fn settings_header_collapse(scroll: f32) -> f32 {
    (scroll.max(0.0) / 72.0).clamp(0.0, 1.0)
}

/// Frame-rate independent smooth scroll easing toward a target.
pub fn smooth_scroll_step(current: f32, target: f32, dt: f32) -> f32 {
    glint::views::smooth_scroll_step(current, target, dt)
}

pub fn paint_switch(scene: &mut Scene, palette: &Palette, switch: Rect, pos: f32, color: f32) {
    let to_rgb = |c: Rgba| -> [u8; 3] {
        [
            (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    };
    let theme = bwliss_shell::theme::ThemePalette {
        primary: palette.primary_rgb,
        on_primary: to_rgb(palette.on_primary),
        surface_container_highest: to_rgb(palette.container_highest),
        on_surface: palette.on_surface_rgb,
        outline: to_rgb(palette.outline),
        ..Default::default()
    };
    glint::widgets::switch_styled(
        scene,
        switch,
        color >= 0.5,
        pos,
        &theme,
        glint::widgets::ControlState::default(),
        &glint::widgets::SwitchStyle::default(),
    );
}

fn apply_preview_number(look: &mut LookConfig, key: &str, value: f32) {
    match key {
        "barHeight" => look.bar.height = value,
        "barContentScale" => look.bar.content_scale = value,
        "barTopMargin" => look.bar.top_margin = value,
        "barSideMargin" => look.bar.side_margin = value,
        "barSpacing" => look.bar.spacing = value,
        "barHoverGrow" => look.bar.hover_grow = value,
        "barZoneGap" => look.bar.zone_gap = value,
        "barPopupGap" => look.bar.popup_gap = value,
        "barOutlineWidth" => look.bar.outline_width = value,
        "barOutlineOpacity" => look.bar.outline_opacity = value,
        "barNotchFlare" => look.bar.notch_flare = value,
        "barFullCorner" => look.bar.full_corner = value,
        "barMotionScale" => look.bar_motion_scale = value,
        "workspacesShown" => look.bar.workspaces_shown = value.round().clamp(1.0, 32.0) as usize,
        "mediaTitleWidth" => look.bar.media_title_width = value,
        "dockIconSize" => look.dock.icon_size = value,
        "dockIconPadding" => look.dock.icon_padding = value,
        "dockSpacing" => look.dock.spacing = value,
        "dockRadius" => look.dock.radius = value,
        "dockBottomMargin" => look.dock.bottom_margin = value,
        "dockHoverEffect" => look.dock.hover_effect = value,
        "dockMagnifyScale" => look.dock.magnify_scale = value,
        "dockMagnifyWidth" => look.dock.magnify_width = value,
        "dockNotchFlare" => look.dock.notch_flare = value,
        "dockSplitGap" => look.dock.split_gap = value,
        "dockIconTintAmount" => look.dock.icon_tint_amount = value,
        "dockVisualiserHeight" => look.dock.visualiser.height = value,
        _ => {}
    }
}

/// Look used by the live preview: the saved look, overridden by the
/// slider value under an active drag so the preview tracks the pointer
/// frame by frame before the release commits the preference.
fn preview_look(model: &SettingsModel) -> LookConfig {
    let mut look = model.pref_look.clone();
    if let (
        Some(SettingsHit::PrefValue(pressed_key, _)),
        Some(SettingsHit::PrefValue(hover_key, value)),
    ) = (&model.pressed, &model.hover)
    {
        if pressed_key == hover_key {
            apply_preview_number(&mut look, pressed_key, *value);
        }
    }
    look
}

fn preview_workspaces(shown: usize) -> WorkspaceBar {
    let count = shown.clamp(1, 32) as u32;
    let workspaces = (1..=count)
        .map(|id| BarWorkspace {
            id,
            focused: id == 1,
            occupied: matches!(id, 1 | 2 | 4 | 6),
        })
        .collect();
    WorkspaceBar {
        workspaces,
        hidden: 0,
    }
}

fn preview_clock(look: &LookConfig) -> BarClock {
    let (hour, ampm) = if look.bar.clock_24h {
        ("14", "")
    } else {
        ("2", "PM")
    };
    let (day, date) = match look.bar.clock_date_format.as_str() {
        "short" => ("Fri", "18"),
        "long" => ("Fri", "18 Dec"),
        "numeric" => ("", "12/18/26"),
        _ => ("Fri", "18/12"),
    };
    BarClock {
        hour: hour.to_owned(),
        minute: "30".to_owned(),
        second: "45".to_owned(),
        ampm: ampm.to_owned(),
        day: day.to_owned(),
        date: date.to_owned(),
        second_odd: false,
    }
}

fn preview_weather() -> WeatherInfo {
    WeatherInfo {
        code: 0,
        temp_c: 18,
        temp_f: 64,
        is_day: true,
        sunrise_minute: None,
        sunset_minute: None,
        pop: 0,
        feels_c: 18,
        feels_f: 64,
        humidity: 55,
        wind_kmph: 8.0,
        wind_mph: 5.0,
        wind_dir: "N".to_owned(),
        uv: 2,
        precip: 0.0,
        pressure: 1013,
        place: "Preview".to_owned(),
        days: Vec::new(),
        hours: Vec::new(),
    }
}

fn preview_bar_model(look: &LookConfig, mark_tint: Option<[u8; 3]>) -> BarModel {
    let mut model = BarModel::new(1000.0);
    model.mark_tint = mark_tint;
    model.workspaces = preview_workspaces(look.bar.workspaces_shown);
    model.clock = Some(preview_clock(look));
    model.weather = look.bar.clock_show_weather.then(preview_weather);
    model.time = "2:30".to_owned();
    model.date = "Fri 18 Dec".to_owned();
    model.status = BarStatus {
        network_connected: Some(true),
        network_signal: Some(84),
        bluetooth: Some(BarBluetooth::Connected),
        audio: Some(BarAudio::Normal),
        audio_percent: Some(62),
        mic_percent: Some(48),
        mic_muted: false,
        battery: Some(BarBattery::High),
        battery_percent: Some(78),
    };
    model.media = look.bar.show_media.then(|| BarMedia {
        player: "preview".to_owned(),
        status: PlaybackState::Playing,
        title: "Mine".to_owned(),
        artist: "Slayyyter".to_owned(),
    });
    model.media_art = look.bar.show_media.then(preview_media_cover).flatten();
    model.media_progress = 0.58;
    model.media_can_previous = true;
    model.media_can_next = true;
    if look.bar.show_tray {
        model.tray = [
            (
                "discord",
                "Discord",
                &["discord", "chat", "internet-chat"][..],
            ),
            (
                "steam",
                "Steam",
                &["steam", "applications-games", "input-gaming"][..],
            ),
            (
                "network",
                "Network",
                &["network-wireless", "nm-device-wireless", "preferences-system-network"][..],
            ),
        ]
        .into_iter()
        .map(|(key, title, icons)| BarTrayItem {
            key: key.to_owned(),
            title: title.to_owned(),
            detail: String::new(),
            asset: preview_dock_icon(icons),
            attention: false,
            has_menu: true,
            menu_open: false,
        })
        .collect();
    }
    model.notif_unread = 3;
    model.keyboard_layout = look.bar.show_kb_layout.then(|| "US".to_owned());
    model.active_window = look.bar.show_window.then(|| "Files — Documents".to_owned());
    model.privacy_active = look.bar.show_privacy;
    model
}

fn bar_preview_caption(look: &LookConfig) -> String {
    let style = match look.bar.style.as_str() {
        "notch" => "Notches",
        "full" => "Full bar",
        _ => "Islands",
    };
    let mut caption = format!(
        "{style} · {}",
        if look.bar.position == "bottom" {
            "Bottom"
        } else {
            "Top"
        }
    );
    if look.bar.auto_hide {
        caption.push_str(" · Auto-hide");
    }
    if !look.bar.enabled {
        caption.push_str(" · Off");
    }
    caption
}

thread_local! {
    static PREVIEW_ICON_CACHE: std::cell::RefCell<Option<crate::icons::IconCache>> =
        const { std::cell::RefCell::new(None) };
}

fn preview_media_cover() -> Option<std::sync::Arc<crate::icons::IconAsset>> {
    static COVER: std::sync::OnceLock<Option<std::sync::Arc<crate::icons::IconAsset>>> =
        std::sync::OnceLock::new();
    COVER
        .get_or_init(|| {
            const BYTES: &[u8] =
                include_bytes!("../../../assets/branding/preview-cover-mine.jpg");
            let img = image::load_from_memory(BYTES).ok()?.to_rgba8();
            let (w, h) = img.dimensions();
            let mut pixels = img.into_raw();
            for chunk in pixels.chunks_exact_mut(4) {
                let a = u16::from(chunk[3]);
                chunk[0] = ((u16::from(chunk[0]) * a + 127) / 255) as u8;
                chunk[1] = ((u16::from(chunk[1]) * a + 127) / 255) as u8;
                chunk[2] = ((u16::from(chunk[2]) * a + 127) / 255) as u8;
            }
            crate::icons::IconAsset::from_premultiplied_rgba(w, h, pixels)
                .ok()
                .map(std::sync::Arc::new)
        })
        .clone()
}

fn preview_dock_icon(names: &[&str]) -> Option<std::sync::Arc<crate::icons::IconAsset>> {
    PREVIEW_ICON_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let cache = guard.get_or_insert_with(|| {
            crate::icons::IconCache::new(vec![
                "MacTahoe-dark".to_owned(),
                "MacTahoe".to_owned(),
                "hicolor".to_owned(),
                "Adwaita".to_owned(),
            ])
        });
        names.iter().find_map(|name| cache.load(name, 96))
    })
}

fn preview_dock_entries(look: &LookConfig) -> Vec<DockEntry> {
    let mut entries = Vec::new();
    if !look.dock.hide_launcher {
        entries.push(DockEntry {
            key: "launcher".to_owned(),
            name: "Launcher".to_owned(),
            pinned: true,
            running: false,
            focused: false,
            window_count: 0,
            icon: preview_dock_icon(&["view-app-grid-symbolic", "view-app-grid", "start-here"]),
        });
    }
    for (key, name, running, focused, count, icons) in [
        (
            "files",
            "Files",
            true,
            true,
            1,
            &["system-file-manager", "folder", "org.gnome.Nautilus"][..],
        ),
        (
            "web",
            "Web",
            true,
            false,
            2,
            &["web-browser", "internet-web-browser", "org.mozilla.firefox"][..],
        ),
        (
            "music",
            "Music",
            false,
            false,
            0,
            &["audio-x-generic", "multimedia-player", "rhythmbox"][..],
        ),
        (
            "terminal",
            "Terminal",
            true,
            false,
            1,
            &["utilities-terminal", "org.gnome.Console"][..],
        ),
    ] {
        entries.push(DockEntry {
            key: key.to_owned(),
            name: name.to_owned(),
            pinned: true,
            running,
            focused,
            window_count: count,
            icon: preview_dock_icon(icons),
        });
    }
    if look.dock.show_running {
        entries.push(DockEntry {
            key: "notes".to_owned(),
            name: "Notes".to_owned(),
            pinned: false,
            running: true,
            focused: false,
            window_count: 1,
            icon: preview_dock_icon(&[
                "accessories-text-editor",
                "org.gnome.TextEditor",
                "text-editor",
            ]),
        });
    }
    entries
}

fn dock_preview_caption(look: &LookConfig) -> String {
    let style = match look.dock.style.as_str() {
        "notch" => "Notch",
        "split" => "Split",
        _ => "Island",
    };
    let mut caption = style.to_owned();
    if look.dock.magnify {
        caption.push_str(" · Magnify");
    }
    if look.dock.auto_hide {
        caption.push_str(if look.dock.dynamic_hide {
            " · Smart hide"
        } else {
            " · Auto-hide"
        });
    }
    if !look.dock.enabled {
        caption.push_str(" · Off");
    }
    caption
}

struct PreviewFrame {
    card: Rect,
    viewport: Rect,
}

fn paint_preview_frame(
    scene: &mut Scene,
    palette: &Palette,
    preview: Rect,
    caption: &str,
) -> PreviewFrame {
    scene.round_rect(
        preview.x,
        preview.y,
        preview.w,
        preview.h,
        SHAPE_L_INC,
        palette.with_blur(palette.container_high),
    );
    let label_size = 11.5;
    scene.text(
        preview.x + 22.0,
        text_vcenter(preview.y + 24.0, label_size),
        "PREVIEW",
        label_size,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    let caption_size = palette.role_size(TypeRole::LabelMedium);
    let caption = capped_text(caption, (preview.w - 44.0 - 110.0).max(60.0), caption_size);
    scene.text_anchored(
        preview.right() - 22.0,
        text_vcenter(preview.y + 24.0, caption_size),
        &caption,
        caption_size,
        TypeRole::LabelMedium.weight(),
        palette.on_surface_variant,
        FontFamily::Sans,
        TextAnchor::End,
    );
    let viewport = Rect {
        x: preview.x + 22.0,
        y: preview.y + 42.0,
        w: (preview.w - 44.0).max(1.0),
        h: (preview.h - 42.0 - 16.0).max(1.0),
    };
    let radius = 14.0;
    scene.round_rect(
        viewport.x,
        viewport.y,
        viewport.w,
        viewport.h,
        radius,
        palette.container_lowest,
    );
    scene.vertical_fade_rect(
        viewport.x,
        viewport.y,
        viewport.w,
        viewport.h,
        [radius; 4],
        palette.primary,
        0.15,
        0.06,
        0.02,
    );
    PreviewFrame {
        card: preview,
        viewport,
    }
}

fn paint_preview_outline(scene: &mut Scene, palette: &Palette, frame: &PreviewFrame) {
    let _ = frame.card;
    scene.outlined_round_rect(
        frame.viewport.x,
        frame.viewport.y,
        frame.viewport.w,
        frame.viewport.h,
        14.0,
        1.0,
        [0.0; 4],
        with_alpha(palette.outline_variant, 0.5),
    );
}

fn paint_preview_off(scene: &mut Scene, palette: &Palette, viewport: Rect, label: &str) {
    let size = palette.role_size(TypeRole::TitleSmall);
    scene.text_anchored(
        viewport.cx(),
        text_vcenter(viewport.cy(), size),
        label,
        size,
        TypeRole::TitleSmall.weight(),
        palette.on_surface_variant,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

fn paint_bar_preview(scene: &mut Scene, palette: &Palette, model: &SettingsModel, preview: Rect) {
    let look = preview_look(model);
    let frame = paint_preview_frame(scene, palette, preview, &bar_preview_caption(&look));
    let area = frame.viewport;
    if !look.bar.enabled || !look.bar.any_module_enabled() {
        paint_preview_outline(scene, palette, &frame);
        paint_preview_off(
            scene,
            palette,
            area,
            if look.bar.enabled {
                "No bar modules shown"
            } else {
                "Bar is off"
            },
        );
        return;
    }

    let metrics = bar_surface_metrics(&look);
    let margin = if look.bar.style == "island" {
        look.bar_top_margin_px()
    } else {
        0.0
    };
    let logical_w = 1320.0;
    let logical_h = metrics.layer_height.max(1.0);
    let needed_h = logical_h + margin * 2.0;
    let inset = 4.0;
    let scale = (area.w / logical_w)
        .min(((area.h - inset * 2.0).max(1.0)) / needed_h.max(1.0))
        .max(0.01);
    let draw_w = logical_w * scale;
    let draw_h = logical_h * scale;
    let x = area.cx() - draw_w * 0.5;
    let y = if look.bar.position == "bottom" {
        area.bottom() - inset - margin * scale - draw_h
    } else {
        area.y + inset + margin * scale
    };

    let mut bar_model = preview_bar_model(&look, model.mark_tint);
    bar_model.width = logical_w;
    let anim = BarAnim::snap_with_look(&bar_model, &look);
    let mut bar_scene = Scene::new([0.0; 4]);
    paint_full_bar(&mut bar_scene, palette, &bar_model, &anim, &look);
    if look.bar.position == "bottom" {
        bar_scene = bar_scene.mirrored_y(metrics.layer_height);
    }
    scene.append_scaled_transformed(&bar_scene, (0.0, 0.0), scale, (x, y), 1.0);
    paint_preview_outline(scene, palette, &frame);
}

fn paint_dock_preview(scene: &mut Scene, palette: &Palette, model: &SettingsModel, preview: Rect) {
    let look = preview_look(model);
    let frame = paint_preview_frame(scene, palette, preview, &dock_preview_caption(&look));
    let area = frame.viewport;
    if !look.dock.enabled {
        paint_preview_outline(scene, palette, &frame);
        paint_preview_off(scene, palette, area, "Dock is off");
        return;
    }

    let entries = preview_dock_entries(&look);
    let needed_h = dock_surface_height(&look).max(look.dock_shell_height() + look.dp(28.0));
    let inset = 4.0;
    let content = Rect {
        x: area.x + inset,
        y: area.y + inset,
        w: (area.w - inset * 2.0).max(1.0),
        h: (area.h - inset * 2.0).max(1.0),
    };
    let scale = (content.w / 720.0)
        .min(content.h / needed_h.max(1.0))
        .max(0.01);
    let mock_w = content.w / scale;
    let mock_h = content.h / scale;
    let pointer_x = look.dock.magnify.then_some(mock_w * 0.5);
    let hover = pointer_x.map(|_| {
        let pinned_center = entries.len().saturating_sub(1) / 2;
        pinned_center.min(entries.len().saturating_sub(1))
    });
    let dock_model = DockModel {
        width: mock_w,
        height: mock_h,
        entries,
        hover,
        pressed: None,
        tip: None,
        pointer_x,
    };
    let anim = DockAnim::snap_with_look(&dock_model, &look);
    let rows = dock_legacy_row_energies(&dock_model, &look, anim.energy);
    let dock_scene = dock_scene_in(&dock_model, palette, &anim, &look, rows);
    scene.append_scaled_transformed(&dock_scene, (0.0, 0.0), scale, (content.x, content.y), 1.0);
    paint_preview_outline(scene, palette, &frame);
}

pub fn paint_settings_preview(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    _anim: &SettingsAnim,
) {
    let Some(preview) = layout.preview else {
        return;
    };
    match model.page {
        SettingsPage::Bar => paint_bar_preview(scene, palette, model, preview),
        SettingsPage::Dock => paint_dock_preview(scene, palette, model, preview),
        _ => {}
    }
}

pub fn paint_card_rows(
    scene: &mut Scene,
    palette: &Palette,
    x: f32,
    y: f32,
    width: f32,
    rows: &[(String, String)],
) -> f32 {
    let count = rows.len();
    if count == 0 {
        return y;
    }
    let text_width = (width - 44.0).max(40.0);
    let mut cursor_y = y;
    for (index, (title, description)) in rows.iter().enumerate() {
        let height = row_height_for(description, text_width);
        let radii = if count == 1 {
            [SHAPE_L_INC; 4]
        } else if index == 0 {
            [SHAPE_L_INC, SHAPE_L_INC, SHAPE_S, SHAPE_S]
        } else if index + 1 == count {
            [SHAPE_S, SHAPE_S, SHAPE_L_INC, SHAPE_L_INC]
        } else {
            [SHAPE_S; 4]
        };
        scene.round_rect_radii(
            x,
            cursor_y,
            width,
            height,
            radii,
            palette.with_blur(palette.container_high),
        );
        scene.text(
            x + 22.0,
            cursor_y + 16.0,
            title.clone(),
            15.0,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );
        scene.paragraph(
            x + 22.0,
            cursor_y + 38.0,
            description.clone(),
            13.5,
            400,
            palette.on_surface_variant,
            text_width,
        );
        cursor_y += height + 3.0;
    }
    cursor_y - 3.0
}

pub fn paint_section(
    scene: &mut Scene,
    palette: &Palette,
    x: f32,
    y: f32,
    width: f32,
    heading: &str,
    rows: &[(String, String)],
) -> f32 {
    let heading_size = palette.role_size(TypeRole::LabelLarge);
    scene.text(
        x + 22.0,
        y,
        heading,
        heading_size,
        TypeRole::LabelLarge.weight(),
        palette.primary,
        FontFamily::Sans,
    );
    let rows_top = y + 20.0 + 12.0;
    paint_card_rows(scene, palette, x, rows_top, width, rows)
}

#[allow(clippy::too_many_arguments)]
pub fn paint_wallpaper_button(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    rect: Rect,
    hit: SettingsHit,
    label: &str,
    filled: bool,
) {
    let full = rect.h * 0.5;
    let radius = pressed_radius(full, press_progress(anim, model, &hit));
    if filled {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, palette.primary);
    } else {
        scene.outlined_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            1.0,
            palette.container_lowest,
            with_alpha(palette.outline_variant, 0.9),
        );
    }
    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
        scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, overlay);
    }
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &hit,
        RippleSurface::Content,
        rect,
        [radius; 4],
    );
    if model.keyboard_focus && hit == SettingsHit::WallpaperNext {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            palette.state_focus(palette.on_primary),
        );
        scene.outlined_round_rect(
            rect.x - 2.0,
            rect.y - 2.0,
            rect.w + 4.0,
            rect.h + 4.0,
            radius + 2.0,
            2.0,
            [0.0; 4],
            palette.secondary,
        );
    }
    let fg = if filled {
        palette.on_primary
    } else {
        palette.on_surface
    };
    scene.text_anchored(
        rect.cx(),
        text_vcenter(rect.cy(), 13.0),
        label,
        13.0,
        if filled { 600 } else { 500 },
        fg,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}

pub fn paint_wallpaper_section(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    wallpaper: &WallpaperLayout,
) {
    let card = wallpaper.card;
    let inner_w = (card.w - WALLPAPER_CARD_PAD_X * 2.0).max(40.0);
    scene.text(
        card.x + WALLPAPER_CARD_PAD_X,
        wallpaper.heading_y,
        "WALLPAPER",
        13.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    scene.round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        SHAPE_L_INC,
        palette.with_blur(palette.container_high),
    );

    let label = model.wallpaper_label.trim();
    let label = if label.is_empty() {
        WALLPAPER_EMPTY
    } else {
        label
    };
    scene.text(
        card.x + WALLPAPER_CARD_PAD_X,
        card.y + 14.0,
        capped_text(label, inner_w, 15.0),
        15.0,
        600,
        palette.on_surface,
        FontFamily::Sans,
    );
    scene.paragraph(
        card.x + WALLPAPER_CARD_PAD_X,
        card.y + 36.0,
        WALLPAPER_DESC,
        13.0,
        400,
        palette.on_surface_variant,
        inner_w,
    );
    // Picker strip: cover-cropped thumbnails in a horizontally scrolling
    // row (drag / wheel / bottom scrollbar), geometry-clipped to the
    // strip rect (inset by the card padding on both sides, like the
    // LOGO COLOUR chips above). A tile click applies that wallpaper; the
    // selected tile wears the accent ring (Lucid `WallpaperTile`).
    {
        let strip = wallpaper.strip;
        let mut tiles = Scene::new([0.0; 4]);
        // Subtle theatrical viewport backing so the 3D gallery pops cleanly.
        tiles.outlined_round_rect(
            strip.x,
            strip.y,
            strip.w,
            strip.h,
            SHAPE_M.min(strip.h * 0.2),
            1.0,
            with_alpha([0.03, 0.03, 0.04, 1.0], 0.34),
            with_alpha(palette.outline_variant, 0.32),
        );
        if model.wallpaper_candidates.is_empty() {
            tiles.text_anchored(
                strip.cx(),
                strip.cy(),
                "No wallpapers yet — add pictures or videos to the wallpaper folder",
                12.5,
                450,
                palette.on_surface_variant,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        let vertical_mode = wallpaper_is_vertical(model);
        let strip_center_x = strip.cx();
        let strip_center_y = strip.cy();
        let tile_w_v = VERTICAL_TILE_W_SETTINGS.min((strip.w - 48.0).max(120.0));
        let step_v = wallpaper_vertical_step();
        let scroll_y = wallpaper_scroll_to_vertical(anim.wallpaper_scroll);
        let base_h_h = WALLPAPER_TILE_H.min((strip.h - 28.0).max(48.0));

        // Collect visible cards first and sort back-to-front (outermost first,
        // centered hero last) so perspective wings sit naturally behind the hero.
        struct CardEntry {
            index: usize,
            norm_signed: f32,
            rect3d: Rect,
            base_rect: Rect,
            selected: bool,
            hovered: bool,
            is_video: bool,
            overlay: Rgba,
            asset: Option<std::sync::Arc<bwliss_shell::icons::IconAsset>>,
        }
        let mut cards = Vec::new();
        for (index, path) in model.wallpaper_candidates.iter().enumerate() {
            let base_rect = if vertical_mode {
                let r = wallpaper_vertical_tile_rect(
                    strip,
                    index,
                    tile_w_v,
                    VERTICAL_TILE_H_SETTINGS,
                    step_v,
                    scroll_y,
                );
                if r.bottom() <= strip.y - 32.0 || r.y >= strip.bottom() + 32.0 {
                    continue;
                }
                r
            } else {
                let tile = wallpaper_tile_rect(strip, index, anim.wallpaper_scroll);
                if tile.right() <= strip.x - 48.0 || tile.x >= strip.right() + 48.0 {
                    continue;
                }
                Rect::new(
                    tile.x,
                    strip_center_y - base_h_h * 0.5,
                    tile.w,
                    base_h_h,
                )
            };
            let norm_signed = if vertical_mode {
                ((base_rect.cy() - strip_center_y) / (strip.h * 0.44).max(1.0)).clamp(-1.5, 1.5)
            } else {
                ((base_rect.cx() - strip_center_x) / (strip.w * 0.42).max(1.0)).clamp(-1.5, 1.5)
            };
            let scale = cover_card_scale(norm_signed.abs(), vertical_mode);
            let scaled_w = base_rect.w * scale;
            let scaled_h = base_rect.h * scale;
            let rect3d = Rect::new(
                base_rect.cx() - scaled_w * 0.5,
                base_rect.cy() - scaled_h * 0.5,
                scaled_w,
                scaled_h,
            );
            if rect3d.right() <= strip.x
                || rect3d.x >= strip.right()
                || rect3d.bottom() <= strip.y
                || rect3d.y >= strip.bottom()
            {
                continue;
            }
            let hit = SettingsHit::WallpaperTile(index);
            let selected = model.wallpaper_current.as_deref() == Some(path.as_path());
            let hovered = model.hover.as_ref() == Some(&hit);
            let overlay = overlay_for(model, anim, &hit, &palette).unwrap_or([0.0; 4]);
            let asset = model.wallpaper_thumbs.get(index).and_then(|t| t.clone());
            cards.push(CardEntry {
                index,
                norm_signed,
                rect3d,
                base_rect,
                selected,
                hovered,
                is_video: crate::wallpaper::is_video_wallpaper(path),
                overlay,
                asset,
            });
        }
        cards.sort_by(|a, b| {
            b.norm_signed
                .abs()
                .partial_cmp(&a.norm_signed.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.index.cmp(&b.index))
        });

        let camera = [strip_center_x, strip_center_y];
        let rim_color = [
            palette.primary[0] * 0.35 + 0.65,
            palette.primary[1] * 0.35 + 0.65,
            palette.primary[2] * 0.35 + 0.65,
        ];
        for entry in cards {
            let norm_dist = entry.norm_signed.abs();
            let base_dim = if entry.selected {
                0.0
            } else {
                (norm_dist * 0.14).clamp(0.0, 0.24)
            };
            let (border_width, border_color) = if entry.selected {
                (2.6, palette.primary)
            } else if entry.hovered {
                (1.6, with_alpha(palette.on_surface, 0.62))
            } else if norm_dist < 0.18 {
                (1.0, with_alpha([1.0, 1.0, 1.0, 1.0], 0.20))
            } else {
                (0.0, [0.0; 4])
            };
            match entry.asset {
                Some(asset) => {
                    paint_3d_cover_card_ex(
                        &mut tiles,
                        entry.rect3d,
                        WALLPAPER_TILE_RADIUS,
                        asset,
                        entry.norm_signed,
                        vertical_mode,
                        1.0,
                        base_dim,
                        Some(strip),
                        CoverCardStyle {
                            camera: Some(camera),
                            border_width,
                            border_color,
                            overlay: entry.overlay,
                            rim_color,
                            blur_override: None,
                        },
                    );
                }
                None => {
                    let vx0 = entry.rect3d.x.max(strip.x);
                    let vx1 = entry.rect3d.right().min(strip.right());
                    let vy0 = entry.rect3d.y.max(strip.y);
                    let vy1 = entry.rect3d.bottom().min(strip.bottom());
                    if vx1 > vx0 && vy1 > vy0 {
                        let vis = Rect::new(vx0, vy0, vx1 - vx0, vy1 - vy0);
                        let r = WALLPAPER_TILE_RADIUS;
                        let radii = [
                            if entry.rect3d.x < strip.x || entry.rect3d.y < strip.y { 0.0 } else { r },
                            if entry.rect3d.right() > strip.right() || entry.rect3d.y < strip.y { 0.0 } else { r },
                            if entry.rect3d.right() > strip.right() || entry.rect3d.bottom() > strip.bottom() { 0.0 } else { r },
                            if entry.rect3d.x < strip.x || entry.rect3d.bottom() > strip.bottom() { 0.0 } else { r },
                        ];
                        tiles.round_rect_radii(
                            vis.x,
                            vis.y,
                            vis.w,
                            vis.h,
                            radii,
                            palette.container_highest,
                        );
                        tiles.text_anchored(
                            vis.cx(),
                            icon_vcenter(vis.cy(), 26.0),
                            if entry.is_video { "movie" } else { "image" },
                            26.0,
                            400,
                            palette.on_surface_variant,
                            FontFamily::Icons,
                            TextAnchor::Center,
                        );
                        if entry.selected || entry.hovered {
                            tiles.outlined_round_rect(
                                vis.x,
                                vis.y,
                                vis.w,
                                vis.h,
                                r,
                                border_width,
                                [0.0; 4],
                                border_color,
                            );
                        }
                    }
                }
            }
            if entry.is_video {
                let bx = (entry.rect3d.x + 16.0).max(strip.x + 12.0);
                let by = (entry.rect3d.bottom() - 16.0).min(strip.bottom() - 12.0);
                if bx < strip.right() - 8.0 && by > strip.y + 8.0 {
                    tiles.text_anchored(
                        bx,
                        icon_vcenter(by, 15.0),
                        "movie",
                        15.0,
                        400,
                        with_alpha([1.0, 1.0, 1.0, 1.0], 0.90),
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                    let _ = entry.base_rect;
                }
            }
        }
        scene.append_transformed(&tiles, (0.0, 0.0), 1.0);
        // Scrollbar matches the active scroll axis (vertical beside the column,
        // horizontal underneath the strip).
        let mut tip_theme = palette.to_tooltip_theme();
        tip_theme.primary = palette.primary_rgb;
        if vertical_mode {
            let content_h = wallpaper_scrollbar_content_height(
                model.wallpaper_candidates.len(),
                strip.h,
            );
            if content_h > strip.h {
                if let Some(metrics) = glint::widgets::scrollbar_metrics(
                    wallpaper.scrollbar,
                    strip.h,
                    content_h,
                    scroll_y,
                    VERTICAL_SCROLLBAR_MIN_THUMB,
                ) {
                    glint::widgets::scrollbar_animated(
                        scene,
                        metrics,
                        &tip_theme,
                        anim.wallpaper_sb_hot,
                        anim.wallpaper_sb_press,
                        4.0,
                        8.0,
                    );
                }
            }
        } else if model.wallpaper_candidates.len() > 1 {
            let content_w = wallpaper_scrollbar_content_width(
                model.wallpaper_candidates.len(),
                strip.w,
            );
            if let Some(metrics) = glint::widgets::scrollbar_metrics_h(
                wallpaper.scrollbar,
                strip.w,
                content_w,
                anim.wallpaper_scroll,
                28.0,
            ) {
                glint::widgets::scrollbar_animated_h(
                    scene,
                    metrics,
                    &tip_theme,
                    anim.wallpaper_sb_hot,
                    anim.wallpaper_sb_press,
                    4.0,
                    8.0,
                );
            }
        }
    }
    paint_wallpaper_button(
        scene,
        palette,
        model,
        anim,
        wallpaper.prev,
        SettingsHit::WallpaperPrev,
        "Previous",
        false,
    );
    paint_wallpaper_button(
        scene,
        palette,
        model,
        anim,
        wallpaper.next,
        SettingsHit::WallpaperNext,
        "Next",
        true,
    );
    if let Some(error) = &model.wallpaper_error {
        let max_lines = wallpaper.error_max_lines.max(1);
        let fitted = fit_text_lines(error, inner_w, 11.0, max_lines);
        if max_lines == 1 {
            scene.text(
                card.x + WALLPAPER_CARD_PAD_X,
                wallpaper.error_y,
                fitted,
                11.0,
                450,
                palette.error,
                FontFamily::Sans,
            );
        } else {
            scene.paragraph(
                card.x + WALLPAPER_CARD_PAD_X,
                wallpaper.error_y,
                fitted,
                11.0,
                450,
                palette.error,
                inner_w,
            );
        }
    }
}

pub fn paint_bar_breadcrumb(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let Some(widget_idx) = model.bar_widget else {
        return;
    };
    let Some(back) = bar_breadcrumb_back_rect(layout) else {
        return;
    };
    let (title, subtitle) = bwliss_shell::prefs_schema::BAR_MODULE_PAGES
        .get(widget_idx)
        .map_or(("Module", "Bar module"), |p| (p.title, p.blurb));
    let hit = SettingsHit::BarWidgetBack;
    let press_t = anim.press(&hit).unwrap_or(0.0).clamp(0.0, 1.0);
    // Exact match to Edit Mode's 46×46 back badge (`r = 17` -> `12` on press).
    let radius = (17.0 + (12.0 - 17.0) * press_t).max(8.0);
    scene.outlined_round_rect(
        back.x,
        back.y,
        back.w,
        back.h,
        radius,
        1.0,
        palette.with_blur(palette.container_high),
        with_alpha(palette.outline_variant, 0.55),
    );
    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
        scene.round_rect(back.x, back.y, back.w, back.h, radius, overlay);
    }
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &hit,
        RippleSurface::Content,
        back,
        [radius; 4],
    );
    let ink = if is_hot(model, &hit) {
        palette.on_surface
    } else {
        palette.on_surface_variant
    };
    scene.text_anchored(
        back.cx(),
        icon_vcenter(back.cy(), 20.0),
        "arrow_back",
        20.0,
        400,
        ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let text_x = back.right() + 14.0;
    scene.text_anchored(
        text_x,
        text_vcenter(back.y + 15.0, 18.0),
        title,
        18.0,
        650,
        palette.on_surface,
        FontFamily::Sans,
        TextAnchor::Start,
    );
    scene.text_anchored(
        text_x,
        text_vcenter(back.y + 34.0, 12.5),
        subtitle,
        12.5,
        450,
        palette.on_surface_variant,
        FontFamily::Sans,
        TextAnchor::Start,
    );
}

pub fn paint_section_chips(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
    scroll: f32,
) {
    if layout.section_chips.is_empty() {
        return;
    }
    let anchor_y = layout.pane.y + scroll + 160.0;
    let active_idx = layout
        .pref_sections
        .iter()
        .rev()
        .find(|(_, rect)| rect.y <= anchor_y)
        .map(|(index, _)| *index)
        .unwrap_or(0);
    for &(index, label, rect) in &layout.section_chips {
        let hit = SettingsHit::SectionJump(index);
        let active = index == active_idx;
        let radius = rect.h * 0.5;
        if active {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                palette.secondary_container,
            );
        } else {
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                radius,
                1.0,
                palette.with_blur(palette.container_high),
                with_alpha(palette.outline_variant, 0.55),
            );
        }
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, overlay);
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &hit,
            RippleSurface::Content,
            rect,
            [radius; 4],
        );
        let ink = if active {
            palette.on_secondary_container
        } else if is_hot(model, &hit) {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), 12.0),
            label,
            12.0,
            if active { 600 } else { 500 },
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

fn status_card_icon(title: &str, fallback: &'static str) -> &'static str {
    let lower = title.to_ascii_lowercase();
    if lower.contains("battery") {
        "battery_full"
    } else if lower.contains("power") {
        "bolt"
    } else if lower.contains("memory") {
        "memory"
    } else if lower.contains("sound") || lower.contains("audio") || lower.contains("pcm") {
        "volume_up"
    } else if lower.contains("bluetooth") || lower.contains("adapter") {
        "bluetooth"
    } else if lower.contains("host") {
        "dns"
    } else if lower.contains("shell") || lower.contains("environment") {
        "terminal"
    } else if lower.contains("login") {
        "rocket_launch"
    } else if lower.contains("mount") || lower.starts_with("/dev/") {
        "hard_drive"
    } else {
        fallback
    }
}

fn clean_status_value<'a>(title: &str, value: &'a str) -> &'a str {
    if let Some(rest) = value.strip_prefix(title) {
        let rest = rest.trim_start();
        if !rest.is_empty() {
            return rest;
        }
    }
    value
}

pub fn paint_status_strip(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
) {
    let Some(strip) = layout.status_strip else {
        return;
    };
    let count = model.status_cards.len().min(4);
    if count == 0 {
        return;
    }
    let cols = if strip.w >= 460.0 && count > 1 { 2 } else { 1 };
    let gap = 8.0;
    let tile_w = (strip.w - gap * (cols - 1) as f32) / cols as f32;
    let tile_h = 56.0;
    let fallback_icon = model.page.icon();
    for (i, (title, value)) in model.status_cards.iter().take(4).enumerate() {
        let row = i / cols;
        let col = i % cols;
        let span_full = cols == 2 && i + 1 == count && count % 2 == 1;
        let x = if span_full {
            strip.x
        } else {
            strip.x + col as f32 * (tile_w + gap)
        };
        let w = if span_full { strip.w } else { tile_w };
        let y = strip.y + row as f32 * (tile_h + gap);
        scene.outlined_round_rect(
            x,
            y,
            w,
            tile_h,
            16.0,
            1.0,
            palette.with_blur(palette.container_high),
            with_alpha(palette.outline_variant, 0.45),
        );
        let icon_cx = x + 26.0;
        scene.circle(
            icon_cx,
            y + tile_h * 0.5,
            14.0,
            with_alpha(palette.secondary_container, 0.85),
        );
        scene.text_anchored(
            icon_cx,
            icon_vcenter(y + tile_h * 0.5, 16.0),
            status_card_icon(title, fallback_icon),
            16.0,
            400,
            palette.on_secondary_container,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let text_x = x + 48.0;
        let max_w = (w - 64.0).max(40.0);
        let value = clean_status_value(title, value);
        scene.text(
            text_x,
            text_vcenter(y + 19.0, 11.5),
            &capped_text(title, max_w, 11.5),
            11.5,
            600,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
        scene.text(
            text_x,
            text_vcenter(y + 38.0, 13.5),
            &capped_text(value, max_w, 13.5),
            13.5,
            500,
            palette.on_surface,
            FontFamily::Sans,
        );
    }
}

pub fn paint_appearance_hero(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    if let Some(hero) = layout.appearance_preview {
        scene.round_rect(
            hero.x,
            hero.y,
            hero.w,
            hero.h,
            SHAPE_L_INC,
            palette.with_blur(palette.container_high),
        );
        scene.text(
            hero.x + 22.0,
            text_vcenter(hero.y + 22.0, 11.5),
            "LIVE PALETTE",
            11.5,
            600,
            palette.primary,
            FontFamily::Sans,
        );
        let mode_label = if palette.is_light { "Light" } else { "Dark" };
        let glass_label =
            bwliss_shell::prefs_schema::glass::level_label(model.pref_look.blur);
        scene.text_anchored(
            hero.right() - 22.0,
            text_vcenter(hero.y + 22.0, 11.5),
            format!("{mode_label} · Glass {glass_label}"),
            11.5,
            500,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::End,
        );

        let swatches: [(&str, Rgba, Rgba); 5] = [
            ("Accent", palette.primary, palette.on_primary),
            ("Tonal", palette.secondary_container, palette.on_secondary_container),
            ("Surface", palette.container_lowest, palette.on_surface),
            ("Card", palette.container_highest, palette.on_surface),
            ("Outline", palette.outline, palette.container_lowest),
        ];
        let gap = 8.0;
        let inner_w = (hero.w - 44.0).max(40.0);
        let sw_w = ((inner_w - gap * (swatches.len() - 1) as f32) / swatches.len() as f32).max(36.0);
        let sw_h = 44.0;
        let sw_y = hero.y + 38.0;
        let sw_r = (12.0 * model.pref_look.corner_scale.clamp(0.0, 1.5)).clamp(2.0, 20.0);
        for (i, (name, fill, ink)) in swatches.iter().enumerate() {
            let sx = hero.x + 22.0 + i as f32 * (sw_w + gap);
            scene.outlined_round_rect(
                sx,
                sw_y,
                sw_w,
                sw_h,
                sw_r,
                1.0,
                *fill,
                with_alpha(palette.outline_variant, 0.45),
            );
            scene.text_anchored(
                sx + sw_w * 0.5,
                text_vcenter(sw_y + sw_h * 0.5, 12.0),
                *name,
                12.0,
                600,
                *ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }

    if let Some(card) = layout.logo_card {
        scene.round_rect(
            card.x,
            card.y,
            card.w,
            card.h,
            SHAPE_L_INC,
            palette.with_blur(palette.container_high),
        );
        scene.mark(
            card.right() - 22.0 - 26.0,
            card.y + 12.0,
            26.0,
            model.mark_tint,
            1.0,
        );
        scene.text(
            card.x + 22.0,
            card.y + 15.0,
            "Bwliss mark",
            15.0,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );
        let desc_w = (card.w - 80.0).max(40.0);
        scene.paragraph(
            card.x + 22.0,
            card.y + 37.0,
            LOGO_DESC,
            13.0,
            400,
            palette.on_surface_variant,
            desc_w,
        );

        for (choice, rect) in &layout.logo_chips {
            let hit = SettingsHit::Logo(*choice);
            let selected = model.logo_color == *choice;
            let pressed = model.pressed.as_ref() == Some(&hit);
            let radius = anim.chip_radius(*choice).unwrap_or_else(|| {
                if selected && !pressed {
                    rect.h * 0.5
                } else {
                    SHAPE_S
                }
            });
            let radius = radius.clamp(SHAPE_S, rect.h * 0.5);
            if selected {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    radius,
                    palette.secondary_container,
                );
            } else {
                scene.outlined_round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    radius,
                    1.0,
                    [0.0; 4],
                    with_alpha(palette.outline_variant, 0.9),
                );
            }
            if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, overlay);
            }
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Content,
                *rect,
                [radius; 4],
            );
            if selected && model.keyboard_focus {
                scene.round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    radius,
                    palette.state_focus(palette.on_secondary_container),
                );
                scene.outlined_round_rect(
                    rect.x - 2.0,
                    rect.y - 2.0,
                    rect.w + 4.0,
                    rect.h + 4.0,
                    radius + 2.0,
                    2.0,
                    [0.0; 4],
                    palette.secondary,
                );
            }
            let fg = if selected {
                palette.on_secondary_container
            } else if is_hot(model, &hit) {
                palette.on_surface
            } else {
                palette.on_surface_variant
            };
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), 13.0),
                choice.label(),
                13.0,
                if selected { 600 } else { 500 },
                fg,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

pub fn paint_general_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    if let Some(wallpaper) = &layout.wallpaper {
        paint_wallpaper_section(scene, palette, model, anim, wallpaper);
    }
}

struct HostSpecs {
    cpu: String,
    memory: String,
    os: String,
    kernel: String,
}

fn host_specs() -> &'static HostSpecs {
    static SPECS: std::sync::OnceLock<HostSpecs> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| {
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("model name"))
                    .and_then(|rest| rest.split_once(':'))
                    .map(|(_, val)| {
                        val.trim()
                            .replace("(R)", "")
                            .replace("(TM)", "")
                            .replace("  ", " ")
                    })
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown processor".to_owned());

        let memory = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("MemTotal:"))
                    .and_then(|rest| rest.split_whitespace().next())
                    .and_then(|kb| kb.parse::<f64>().ok())
                    .map(|kb| format!("{:.1} GiB RAM", kb / (1024.0 * 1024.0)))
            })
            .unwrap_or_else(|| "Unknown memory".to_owned());

        let os = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("PRETTY_NAME="))
                    .map(|val| val.trim().trim_matches('"').to_owned())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Linux".to_owned());

        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_owned());

        HostSpecs {
            cpu,
            memory,
            os,
            kernel,
        }
    })
}

const SVG_NVIDIA: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M8.948 8.798v-1.43a6.7 6.7 0 0 1 .424-.018c3.922-.124 6.493 3.374 6.493 3.374s-2.774 3.851-5.75 3.851c-.398 0-.787-.062-1.167-.185v-4.346c1.528.185 1.837.857 2.747 2.385l2.04-1.714s-1.492-1.952-4-1.952a6.016 6.016 0 0 0-.787.035m0-4.735v2.138l.424-.027c5.45-.185 9.01 4.47 9.01 4.47s-4.08 4.964-8.33 4.964c-.37 0-.733-.035-1.104-.097v1.325c.3.035.61.062.91.062 3.957 0 6.82-2.023 9.593-4.408.459.371 2.34 1.263 2.73 1.652-2.633 2.208-8.772 3.984-12.253 3.984-.335 0-.653-.018-.971-.053v1.864H24V4.063zm0 10.326v1.131c-3.657-.654-4.673-4.46-4.673-4.46s1.758-1.944 4.673-2.262v1.237H8.94c-1.528-.186-2.73 1.245-2.73 1.245s.68 2.412 2.739 3.11M2.456 10.9s2.164-3.197 6.5-3.533V6.201C4.153 6.59 0 10.653 0 10.653s2.35 6.802 8.948 7.42v-1.237c-4.84-.6-6.492-5.936-6.492-5.936z"/></svg>"##;
const SVG_AMD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M18.324 9.137l1.559 1.56h2.556v2.557L24 14.814V9.137zM2 9.52l-2 4.96h1.309l.37-.982H3.9l.408.982h1.338L3.432 9.52zm4.209 0v4.955h1.238v-3.092l1.338 1.562h.188l1.338-1.556v3.091h1.238V9.52H10.47l-1.592 1.845L7.287 9.52zm6.283 0v4.96h2.057c1.979 0 2.88-1.046 2.88-2.472 0-1.36-.937-2.488-2.747-2.488zm1.237.91h.792c1.17 0 1.63.711 1.63 1.57 0 .728-.372 1.572-1.616 1.572h-.806zm-10.985.273l.791 1.932H2.008zm17.137.307l-1.604 1.603v2.25h2.246l1.604-1.607h-2.246z"/></svg>"##;
const SVG_INTEL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M20.42 7.345v9.18h1.651v-9.18zM0 7.475v1.737h1.737V7.474zm9.78.352v6.053c0 .513.044.945.13 1.292.087.34.235.618.44.828.203.21.475.359.803.451.334.093.754.136 1.255.136h.216v-1.533c-.24 0-.445-.012-.593-.037a.672.672 0 0 1-.39-.173.693.693 0 0 1-.173-.377 4.002 4.002 0 0 1-.037-.606v-2.182h1.193v-1.416h-1.193V7.827zm-3.505 2.312c-.396 0-.76.08-1.082.241-.327.161-.6.384-.822.668l-.087.117v-.902H2.658v6.256h1.639v-3.214c.018-.588.16-1.02.433-1.299.29-.297.642-.445 1.044-.445.476 0 .841.149 1.082.433.235.284.359.686.359 1.2v3.324h1.663V12.97c.006-.89-.229-1.595-.686-2.09-.458-.495-1.1-.742-1.917-.742zm10.065.006a3.252 3.252 0 0 0-2.306.946c-.29.29-.525.637-.692 1.033a3.145 3.145 0 0 0-.254 1.273c0 .452.08.878.241 1.274.161.395.39.742.674 1.032.284.29.637.526 1.045.693.408.173.86.26 1.342.26 1.397 0 2.262-.637 2.782-1.23l-1.187-.904c-.248.297-.841.699-1.583.699-.464 0-.847-.105-1.138-.321a1.588 1.588 0 0 1-.593-.872l-.019-.056h4.915v-.587c0-.451-.08-.872-.235-1.267a3.393 3.393 0 0 0-.661-1.033 3.013 3.013 0 0 0-1.02-.692 3.345 3.345 0 0 0-1.311-.248zm-16.297.118v6.256h1.651v-6.256zm16.278 1.286c1.132 0 1.664.797 1.664 1.255l-3.32.006c0-.458.525-1.261 1.656-1.261z"/></svg>"##;
const SVG_VULKAN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M12.002 5.346C5.676 5.346.506 7.428.04 10.088a12.3 12.3 0 0 0-.04.96c0 3.047 5.373 5.518 12.002 5.518 6.628 0 11.998-2.47 11.998-5.518 0-.325-.013-.646-.04-.96-.466-2.66-5.636-4.742-11.958-4.742zm-3.28 2.668l1.646 4.716 1.61-4.716h1.452l-2.37 6.32h-1.37L7.28 8.014zm7.47 0v3.025l2.536-3.025h1.694l-2.708 3.08 2.86 3.24h-1.76l-2.622-3.09v3.09h-1.34V8.014z"/></svg>"##;
const SVG_ARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M12 .013C10.93 2.633 10.285 4.353 9.097 6.89c.73.773 1.624 1.673 3.08 2.692-1.564-.643-2.632-1.287-3.428-1.958C7.226 10.802 4.84 15.324 0 23.987c3.803-2.194 6.748-3.547 9.495-4.063-.118-.508-.183-1.057-.178-1.63l.004-.12c.06-2.418 1.318-4.277 2.808-4.15 1.49.126 2.648 2.19 2.589 4.607-.011.455-.063.892-.152 1.298 2.718.532 5.63 1.881 9.38 4.058-.74-1.363-1.401-2.593-2.032-3.762-.994-.77-2.032-1.773-4.148-2.858 1.455.378 2.496.814 3.307 1.3-6.418-11.95-6.935-13.538-9.073-18.654z"/></svg>"##;

const SVG_INTEL_REAL: &[u8] = include_bytes!("../../../assets/logos/intel.svg");
const SVG_VULKAN_REAL: &[u8] = include_bytes!("../../../assets/logos/vulkan.svg");

fn vendor_svg_asset(key: &str) -> Option<std::sync::Arc<glint::icons::IconAsset>> {
    use std::sync::{Arc, OnceLock};
    static NV: OnceLock<Option<Arc<glint::icons::IconAsset>>> = OnceLock::new();
    static AMD: OnceLock<Option<Arc<glint::icons::IconAsset>>> = OnceLock::new();
    static INTEL: OnceLock<Option<Arc<glint::icons::IconAsset>>> = OnceLock::new();
    static VK: OnceLock<Option<Arc<glint::icons::IconAsset>>> = OnceLock::new();
    static ARCH: OnceLock<Option<Arc<glint::icons::IconAsset>>> = OnceLock::new();

    match key {
        "nvidia" => NV
            .get_or_init(|| glint::icons::decode_svg_asset(SVG_NVIDIA, 64).map(Arc::new))
            .clone(),
        "amd" => AMD
            .get_or_init(|| glint::icons::decode_svg_asset(SVG_AMD, 64).map(Arc::new))
            .clone(),
        "intel" => INTEL
            .get_or_init(|| glint::icons::decode_svg_asset(SVG_INTEL_REAL, 96).map(Arc::new))
            .clone(),
        "vulkan" => VK
            .get_or_init(|| glint::icons::decode_svg_asset(SVG_VULKAN_REAL, 96).map(Arc::new))
            .clone(),
        "arch" => ARCH
            .get_or_init(|| {
                let disk = std::fs::read("/usr/share/pixmaps/archlinux-logo.svg").ok();
                let bytes = disk.as_deref().unwrap_or(SVG_ARCH);
                glint::icons::decode_svg_asset(bytes, 64).map(Arc::new)
            })
            .clone(),
        _ => None,
    }
}

fn paint_vendor_badge(
    scene: &mut Scene,
    rect: Rect,
    vendor_text: &str,
    palette: &Palette,
) {
    let lower = vendor_text.to_ascii_lowercase();
    let (bg, logo_key, fg, glyph) = if lower.contains("nvidia") {
        (hex(0x76B900, 1.0), Some("nvidia"), hex(0xFFFFFF, 1.0), None)
    } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("ryzen") {
        (hex(0xED1C24, 1.0), Some("amd"), hex(0xFFFFFF, 1.0), None)
    } else if lower.contains("intel") {
        (hex(0xFFFFFF, 1.0), Some("intel"), hex(0x0068B5, 1.0), None)
    } else if lower.contains("vulkan") {
        (hex(0xFFFFFF, 1.0), Some("vulkan"), hex(0xAC162C, 1.0), None)
    } else if lower.contains("arch") {
        (
            hex(0x1793D1, 0.16),
            Some("arch"),
            hex(0x1793D1, 1.0),
            None,
        )
    } else if lower.contains("ram") || lower.contains("gib") {
        (
            with_alpha(palette.primary, 0.16),
            None,
            palette.primary,
            Some("memory"),
        )
    } else if lower.contains("linux")
        || lower.contains("fedora")
        || lower.contains("nixos")
        || lower.contains("ubuntu")
    {
        (
            with_alpha(palette.secondary, 0.18),
            None,
            palette.secondary,
            Some("terminal"),
        )
    } else {
        (
            with_alpha(palette.primary, 0.14),
            None,
            palette.primary,
            Some("developer_board"),
        )
    };
    if lower == "kitwm" {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            12.0,
            palette.container_highest,
        );
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), 22.0),
            "K",
            22.0,
            700,
            palette.on_surface,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        return;
    }
    scene.round_rect(rect.x, rect.y, rect.w, rect.h, 12.0, bg);
    if let Some(key) = logo_key {
        if let Some(asset) = vendor_svg_asset(key) {
            let pad = if key == "intel" || key == "vulkan" {
                4.0
            } else {
                8.0
            };
            scene.image(
                rect.x + pad,
                rect.y + pad,
                (rect.w - pad * 2.0).max(1.0),
                (rect.h - pad * 2.0).max(1.0),
                asset,
                1.0,
            );
            return;
        }
    }
    if let Some(icon_name) = glyph {
        let size = (rect.h * 0.56).min(24.0);
        scene.text_anchored(
            rect.cx(),
            icon_vcenter(rect.cy(), size),
            icon_name,
            size,
            400,
            fg,
            FontFamily::Icons,
            TextAnchor::Center,
        );
    }
}

fn paint_spec_card(
    scene: &mut Scene,
    palette: &Palette,
    rect: Rect,
    radii: [f32; 4],
    label: &str,
    value: &str,
    detail: &str,
    badge_hint: &str,
) {
    scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, radii, palette.container_high);
    let badge = Rect::new(rect.x + 18.0, rect.cy() - 22.0, 44.0, 44.0);
    paint_vendor_badge(scene, badge, badge_hint, palette);
    let tx = badge.right() + 14.0;
    let tw = (rect.right() - 18.0 - tx).max(40.0);
    let label_y = if detail.is_empty() {
        rect.y + 24.0
    } else {
        rect.y + 18.0
    };
    let value_y = if detail.is_empty() {
        rect.y + 42.0
    } else {
        rect.y + 36.0
    };
    scene.text(
        tx,
        label_y,
        capped_text(label, tw, 11.5),
        11.5,
        550,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    scene.text(
        tx,
        value_y,
        capped_text(value, tw, 14.0),
        14.0,
        650,
        palette.on_surface,
        FontFamily::Sans,
    );
    if !detail.is_empty() {
        scene.text(
            tx,
            rect.y + 57.0,
            capped_text(detail, tw, 11.5),
            11.5,
            450,
            with_alpha(palette.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
    }
}

fn paint_license_group(
    scene: &mut Scene,
    palette: &Palette,
    x: f32,
    y: f32,
    w: f32,
    heading: &str,
    items: &[(&str, &str, &str)],
) -> f32 {
    scene.text(
        x + 4.0,
        y,
        heading,
        13.0,
        650,
        palette.primary,
        FontFamily::Sans,
    );
    let mut cur_y = y + 24.0;
    let row_h = 54.0;
    let gap = 3.0;
    let last = items.len().saturating_sub(1);
    for (idx, (name, role, license)) in items.iter().enumerate() {
        let top_r = if idx == 0 { 16.0 } else { 6.0 };
        let bot_r = if idx == last { 16.0 } else { 6.0 };
        scene.round_rect_radii(
            x,
            cur_y,
            w,
            row_h,
            [top_r, top_r, bot_r, bot_r],
            palette.container_high,
        );
        let lic_w = glint::field::advance_width(license, 11.5) + 18.0;
        let text_w = (w - 44.0 - lic_w - 16.0).max(80.0);
        scene.text(
            x + 20.0,
            cur_y + 11.0,
            capped_text(name, text_w, 13.5),
            13.5,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );
        scene.text(
            x + 20.0,
            cur_y + 30.0,
            capped_text(role, text_w, 11.5),
            11.5,
            450,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
        scene.text_anchored(
            x + w - 20.0,
            text_vcenter(cur_y + row_h * 0.5, 11.5),
            *license,
            11.5,
            550,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::End,
        );
        cur_y += row_h + gap;
    }
    cur_y + 18.0
}

pub fn paint_about_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let specs = host_specs();
    let top = layout.pane.y + 104.0;
    let hero_h = 176.0;
    let x = layout.content_x;
    let w = layout.content_w;

    // Clean editorial hero card: no dark backing disk behind the mark, no "Pilot" tag.
    scene.round_rect(x, top, w, hero_h, 24.0, palette.container_high);
    scene.mark(
        x + w - 34.0 - 92.0,
        top + (hero_h - 92.0) * 0.5,
        92.0,
        model.mark_tint,
        1.0,
    );

    let hero_text_w = (w - 168.0).max(160.0);
    scene.text(
        x + 28.0,
        top + 28.0,
        "Bwliss",
        palette.role_size(TypeRole::DisplayMedium),
        TypeRole::DisplayMedium.weight(),
        palette.on_surface,
        FontFamily::Sans,
    );
    scene.text(
        x + 28.0 + glint::field::advance_width("Bwliss", palette.role_size(TypeRole::DisplayMedium)) + 14.0,
        top + 54.0,
        "0.1.0",
        14.0,
        550,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    scene.text(
        x + 28.0,
        top + 98.0,
        capped_text(
            "Wayland desktop shell for KitWM",
            hero_text_w,
            15.0,
        ),
        15.0,
        500,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    scene.text(
        x + 28.0,
        top + 132.0,
        capped_text(
            "Bwliss takes much of its inspiration from Lucid.",
            hero_text_w,
            12.0,
        ),
        12.0,
        450,
        with_alpha(palette.on_surface_variant, 0.72),
        FontFamily::Sans,
    );

    // System specifications grid.
    let mut y = top + hero_h + 28.0;
    scene.text(
        x + 4.0,
        y,
        "System",
        13.0,
        650,
        palette.primary,
        FontFamily::Sans,
    );
    y += 24.0;
    let gap = 6.0;
    let card_h = 84.0;
    let half_w = ((w - gap) * 0.5).max(160.0);
    let right_w = (w - half_w - gap).max(160.0);

    paint_spec_card(
        scene,
        palette,
        Rect::new(x, y, half_w, card_h),
        [16.0, 6.0, 6.0, 6.0],
        "Processor",
        &specs.cpu,
        "x86_64 host",
        &specs.cpu,
    );
    paint_spec_card(
        scene,
        palette,
        Rect::new(x + half_w + gap, y, right_w, card_h),
        [6.0, 16.0, 6.0, 6.0],
        "Graphics",
        &model.adapter,
        "",
        &model.adapter,
    );
    y += card_h + gap;

    paint_spec_card(
        scene,
        palette,
        Rect::new(x, y, half_w, card_h),
        [6.0, 6.0, 6.0, 16.0],
        "Memory",
        &specs.memory,
        "",
        "ram",
    );
    paint_spec_card(
        scene,
        palette,
        Rect::new(x + half_w + gap, y, right_w, card_h),
        [6.0, 6.0, 16.0, 6.0],
        "Operating system",
        &specs.os,
        &format!("Kernel {}", specs.kernel),
        &specs.os,
    );
    y += card_h + gap;

    let comp_x = x + (w - half_w) * 0.5;
    paint_spec_card(
        scene,
        palette,
        Rect::new(comp_x, y, half_w, card_h),
        [16.0, 16.0, 16.0, 16.0],
        "Compositor",
        "KitWM on Wayland",
        "",
        "kitwm",
    );
    y += card_h + 30.0;

    // Licenses & credits.
    y = paint_license_group(
        scene,
        palette,
        x,
        y,
        w,
        "Bwliss components",
        &[
            ("bwliss-shell", "Bar, dock, launcher, control centre, notifications & OSD", "MPL-2.0"),
            ("bwliss-files", "Standalone Vulkan file manager client", "MPL-2.0"),
            ("configure-system", "Preferences schema, live theme & KitWM integration", "MPL-2.0"),
            ("bwliss-screenshot", "Interactive capture overlay & annotation engine", "BSD-3-Clause"),
            ("libglint", "Vulkan 2D/3D scene renderer, shaders & widget library", "Apache-2.0"),
            ("libsystematics", "System services for audio, media, PAM & processes", "MIT"),
            ("libatomical", "Cross-process shared GPU & compositor state", "MIT"),
            ("KitWM", "Custom Wayland compositor", "GPL-3.0-or-later"),
        ],
    );

    y = paint_license_group(
        scene,
        palette,
        x,
        y,
        w,
        "Third-party libraries",
        &[
            ("wgpu", "Portable GPU API over Vulkan", "MIT OR Apache-2.0"),
            ("smithay-client-toolkit", "Wayland client protocols & layer-shell helpers", "MIT"),
            ("wayland-client", "Wayland wire protocol bindings", "MIT"),
            ("calloop", "Event loop & source multiplexing", "MIT"),
            ("swash", "Font shaping, metrics & glyph rasterisation", "MIT OR Apache-2.0"),
            ("resvg / usvg", "SVG icon & mark decoding", "MPL-2.0"),
            ("image", "Image decoding for wallpapers, thumbnails & album art", "MIT OR Apache-2.0"),
            ("serde / serde_json", "Configuration & IPC serialisation", "MIT OR Apache-2.0"),
            ("tracing", "Structured runtime diagnostics", "MIT"),
        ],
    );

    let end_y = paint_license_group(
        scene,
        palette,
        x,
        y,
        w,
        "Protocols & design assets",
        &[
            ("Wayland & xdg-shell", "Display server protocol & window management", "MIT"),
            ("wlr-layer-shell", "Panel, dock, overlay & desktop surface anchoring", "MIT"),
            ("ext-idle-notify-v1", "Compositor-driven idle dimming & lock signalling", "MIT"),
            ("Vulkan API", "Khronos Group low-overhead graphics API", "Apache-2.0"),
            ("Material Symbols Rounded", "Icon glyph family by Google", "Apache-2.0"),
            ("Material 3 Expressive", "Motion tokens & colour system reference", "Google spec"),
        ],
    );

    // Small pill-shaped "Reopen Onboarding" button, centered with accent outline,
    // size-based spring press morph, corner-radius morph, and click ripple.
    let base_rect = Rect::new(x + (w - 186.0_f32.min(w)) * 0.5, end_y + 14.0, 186.0_f32.min(w), 36.0);
    let hit = SettingsHit::ReopenOnboarding;
    let hov = anim.layer(&hit).unwrap_or(if model.hover == Some(hit.clone()) { 1.0 } else { 0.0 });
    let press = anim.press(&hit).unwrap_or(if model.pressed == Some(hit.clone()) { 1.0 } else { 0.0 });
    let scale_w = 1.0 + 0.025 * hov - 0.055 * press;
    let scale_h = 1.0 + 0.02 * hov - 0.07 * press;
    let bw = base_rect.w * scale_w;
    let bh = base_rect.h * scale_h;
    let bx = base_rect.cx() - bw * 0.5;
    let by = base_rect.cy() - bh * 0.5;
    // Pill morphs toward a softer rounded rect under spring press.
    let br = (bh * 0.5) * (1.0 - 0.42 * press) + 9.0 * press;
    let fill = if hov > 0.01 || press > 0.01 {
        with_alpha(palette.primary, (0.09 * hov + 0.14 * press).clamp(0.0, 0.24))
    } else {
        [0.0; 4]
    };
    scene.outlined_round_rect(
        bx,
        by,
        bw,
        bh,
        br,
        1.5 + 0.4 * hov,
        fill,
        with_alpha(palette.primary, (0.78 + 0.22 * hov).clamp(0.0, 1.0)),
    );
    paint_hit_ripple(
        scene,
        anim,
        palette,
        &hit,
        RippleSurface::Content,
        Rect::new(bx, by, bw, bh),
        [br; 4],
    );
    scene.text_anchored(
        base_rect.cx(),
        text_vcenter(base_rect.cy(), 12.5),
        "Reopen Onboarding",
        12.5,
        620,
        palette.primary,
        FontFamily::Sans,
        TextAnchor::Center,
    );
}
