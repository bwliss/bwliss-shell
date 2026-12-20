// SPDX-License-Identifier: LicenseRef-Unknown
//! Configure System animation and scene painting.

use super::*;

/// Animated values consumed by the Configure System painter.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsAnim {
    pub switch_pos: f32,
    pub switch_color: f32,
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
            switch_pos: model.switch_t,
            switch_color: model.switch_t,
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
        }
    }

    pub fn layer(&self, hit: &SettingsHit) -> Option<f32> {
        self.layers
            .iter()
            .find(|(candidate, _)| candidate == hit)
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
    PAGES.iter().position(|(entry, _, _)| *entry == page).unwrap_or(0)
}

pub fn uses_press_shape(hit: &SettingsHit) -> bool {
    matches!(
        hit,
        SettingsHit::Close
            | SettingsHit::ToggleRail
            | SettingsHit::WallpaperPrev
            | SettingsHit::WallpaperNext
    )
}

/// Persistent Configure System motion: switch, nav indicator, page transition,
/// state layers, press shape morph and logo-chip selection radius.
#[derive(Clone, Debug)]
pub struct SettingsMotion {
    pub switch_pos: Spring,
    pub switch_color: Spring,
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
    pub nav_initialized: bool,
    /// Rail fold tween (Lucid `Behavior on rail.width`, durLong OutCubic).
    pub rail: EaseTween,
    pub rail_initialized: bool,
}

impl SettingsMotion {
    pub fn new(compact: bool) -> Self {
        let initial = if compact { 1.0 } else { 0.0 };
        Self {
            switch_pos: spatial(initial * PROGRESS_SPRING_SCALE, MotionRole::FastSpatial),
            switch_color: effects(initial, MotionRole::FastEffects),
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
            nav_initialized: false,
            rail: EaseTween::new(1.0),
            rail_initialized: false,
        }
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

    pub fn switch_position(&self) -> f32 {
        self.switch_pos.value / PROGRESS_SPRING_SCALE
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        width: f32,
        height: f32,
        page: SettingsPage,
        hover: Option<&SettingsHit>,
        pressed: Option<&SettingsHit>,
        compact: bool,
        logo_color: LogoColor,
    ) {
        let target = if compact { 1.0 } else { 0.0 };
        self.switch_pos.retarget(target * PROGRESS_SPRING_SCALE);
        self.switch_color.retarget(target);

        // The pill targets the row as drawn at the current fold progress, so
        // it rides the rail while headings shrink and rows reflow.
        let layout = settings_layout_with_rail_t(width, height, page, self.rail_t());
        let rect = layout
            .nav
            .iter()
            .find(|(candidate, ..)| *candidate == page)
            .map(|(.., rect)| *rect)
            .unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            });
        if self.nav_initialized {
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

        for (hit, spring) in &mut self.layers {
            let hovered = hover == Some(hit);
            let is_pressed = pressed == Some(hit);
            spring.retarget(state_layer_target(hovered, is_pressed));
        }
        for hit in [hover, pressed].into_iter().flatten() {
            if self.layers.iter().any(|(candidate, _)| candidate == hit) {
                continue;
            }
            let hovered = hover == Some(hit);
            let is_pressed = pressed == Some(hit);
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
            let mut spring = spatial(0.0, MotionRole::FastSpatial);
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
            spring.retarget(if drag_key == Some(key.as_str()) { 1.0 } else { 0.0 });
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
                self.chip_radius
                    .push((choice, spatial(target_radius, MotionRole::FastSpatial)));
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
            self.toggle_pos.push((key.to_owned(), spatial(target, MotionRole::FastSpatial)));
        }
    }

    pub fn sync_choice(&mut self, key: &str, value: &str, selected: bool) {
        let id = format!("{key}={value}");
        let target = if selected { 1.0 } else { 0.0 };
        if let Some((_, spring)) = self.choice_sel.iter_mut().find(|(k, _)| k == &id) {
            spring.retarget(target);
        } else {
            self.choice_sel.push((id, spatial(target, MotionRole::FastSpatial)));
        }
    }

    pub fn is_animating(&self) -> bool {
        !self.switch_pos.is_settled()
            || !self.switch_color.is_settled()
            || !self.nav_x.is_settled()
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
            || self.rail.is_animating()
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        let was_animating = self.is_animating();
        if was_animating {
            self.switch_pos.step(dt);
            self.switch_color.step(dt);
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
        }
        was_animating || self.is_animating()
    }

    pub fn snap(&mut self) {
        self.switch_pos.snap();
        self.switch_color.snap();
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
    }

    pub fn snapshot(&self) -> SettingsAnim {
        SettingsAnim {
            switch_pos: self.switch_pos.value / PROGRESS_SPRING_SCALE,
            switch_color: self.switch_color.value,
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
    let palette = Palette::from_theme_with_glass(palette, look.glass_alpha);
    let mut scene = Scene::new(palette.container_opaque);
    let layout = settings_layout_for(model, model.height, model.page);

    scene.outlined_round_rect(
        layout.pane.x,
        layout.pane.y,
        layout.pane.w,
        layout.pane.h,
        PANE_RADIUS,
        1.0,
        palette.container_low,
        with_alpha(palette.on_surface, 0.05),
    );

    paint_rail(&mut scene, &palette, model, &layout, anim);
    paint_header_close(&mut scene, &palette, model, &layout, anim);

    // Page title, blurb and body share one slide + fade transition while the
    // rail and close control stay fixed.
    let mut content = Scene::new(hex(0x000000, 0.0));
    let content_height = if allow_scroll { model.height.max(900.0) } else { model.height };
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
        SettingsPage::General => paint_general_page(&mut content, &palette, model, &layout, anim),
        SettingsPage::Bar => {
            paint_bar_page(&mut content, &palette, model, &layout, anim);
            pref_page::paint(&mut content, &palette, model, layout, anim);
        }
        SettingsPage::Compositor => {
            compositor_settings::paint(&mut content, &palette, model, &layout, anim)
        }
        SettingsPage::Notifications => {
            notification_settings::paint(&mut content, &palette, model, layout, anim)
        }
        SettingsPage::Search => {
            paint_search_page(&mut content, &palette, model, layout, anim)
        }
        SettingsPage::About => paint_about_page(&mut content, &palette, model, &layout, anim),
        _ => pref_page::paint(&mut content, &palette, model, layout, anim),
    }
    let viewport = settings_layout_for(model, model.height, model.page).pane;
    let content_bottom = content.rects.iter().map(|rect| rect.y + rect.h)
        .fold(viewport.y, f32::max);
    let scroll_limit = (content_bottom + 20.0 - viewport.bottom()).max(0.0);
    let scroll = scroll.clamp(0.0, scroll_limit);
    scene.append_transformed(
        &content,
        (anim.page_offset, -scroll),
        anim.page_alpha.clamp(0.0, 1.0),
    );
    let collapse = settings_header_collapse(scroll);
    if collapse > 0.01 {
        let bar_w = (layout.reset.x - 12.0 - layout.content_x).max(40.0);
        scene.round_rect(
            layout.content_x - 8.0,
            layout.pane.y + 8.0,
            bar_w,
            48.0,
            SHAPE_L_INC,
            with_alpha(palette.container_low, 0.94 * collapse),
        );
        scene.text(
            layout.content_x,
            text_vcenter(layout.pane.y + 32.0, 18.0),
            model.page.title(),
            18.0,
            600,
            palette.on_surface,
            FontFamily::Display,
        );
    }

    (scene, content_height, scroll_limit)
}

pub fn paint_search_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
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
    scene.text_anchored(
        field.x + 22.0,
        text_vcenter(field.cy(), 19.0),
        "search",
        19.0,
        400,
        palette.on_surface_variant,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    let query = model.search_query.trim();
    let text = if query.is_empty() {
        "Search settings".to_owned()
    } else {
        query.to_owned()
    };
    scene.text(
        field.x + 42.0,
        text_vcenter(field.cy(), 15.0),
        &capped_text(&text, (field.w - 56.0).max(30.0), 15.0),
        15.0,
        400,
        if query.is_empty() {
            palette.on_surface_variant
        } else {
            palette.on_surface
        },
        FontFamily::Sans,
    );
    if query.is_empty() {
        scene.paragraph(
            layout.content_x + 4.0,
            field.bottom() + 22.0,
            "Type a setting, feature or application name. Results cover every page and open straight to the matching control.",
            14.0,
            400,
            palette.on_surface_variant,
            (layout.content_w - 8.0).max(40.0),
        );
        return;
    }
    let rows = search_result_layouts(model, layout, model.height);
    if rows.is_empty() {
        scene.paragraph(
            layout.content_x + 4.0,
            field.bottom() + 22.0,
            &format!("Nothing matches “{query}”."),
            14.0,
            400,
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
        if row.key.is_empty() {
            scene.text(
                row.rect.x + 20.0,
                row.rect.y + 12.0,
                &row.title,
                15.0,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text_anchored(
                row.rect.right() - 18.0,
                text_vcenter(row.rect.y + 24.0, 11.5),
                "PAGE",
                11.5,
                600,
                palette.primary,
                FontFamily::Sans,
                TextAnchor::End,
            );
        } else {
            scene.text(
                row.rect.x + 20.0,
                row.rect.y + 12.0,
                &capped_text(&row.title, (row.rect.w - 128.0).max(40.0), 15.0),
                15.0,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text_anchored(
                row.rect.right() - 18.0,
                text_vcenter(row.rect.y + 20.0, 11.5),
                row.page.title(),
                11.5,
                500,
                palette.primary,
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
        scene.text(
            row.rect.x + 20.0,
            row.rect.y + 36.0,
            &capped_text(&row.description, (row.rect.w - 40.0).max(40.0), 12.5),
            12.5,
            400,
            palette.on_surface_variant,
            FontFamily::Sans,
        );
    }
}

/// Keyboard focus order for the current layout: header actions, search, rail,
/// then page controls in reading order.
pub fn settings_focus_order(
    model: &SettingsModel,
    layout: &SettingsLayout,
) -> Vec<SettingsHit> {
    let mut order = Vec::new();
    order.push(SettingsHit::ToggleRail);
    order.push(SettingsHit::SearchFocus);
    order.push(SettingsHit::ResetPage(model.page));
    order.push(SettingsHit::Close);
    for (page, .., _) in &layout.nav {
        order.push(SettingsHit::Nav(*page));
    }
    if let Some(row) = layout.compact_row {
        let _ = row;
        order.push(SettingsHit::CompactBar);
    }
    for (choice, _) in &layout.logo_chips {
        order.push(SettingsHit::Logo(*choice));
    }
    if let Some(_wallpaper) = &layout.wallpaper {
        order.push(SettingsHit::WallpaperPrev);
        order.push(SettingsHit::WallpaperNext);
    }
    for (hyprland, _) in &layout.compositor_segments {
        order.push(SettingsHit::CompositorKind(*hyprland));
    }
    for row in &layout.pref_rows {
        if !row.enabled {
            continue;
        }
        match row.control {
            PrefControl::Toggle { key } => order.push(SettingsHit::PrefToggle(key)),
            PrefControl::Choice { .. } => {
                for (choice, _) in &row.choices {
                    order.push(SettingsHit::PrefChoice(row.key, choice.value));
                }
            }
            PrefControl::FontChoice { key } => {
                order.push(SettingsHit::PrefFontTrigger(key));
            }
            PrefControl::Number { key, .. } => {
                order.push(SettingsHit::PrefValue(key, 0.0));
            }
            PrefControl::Action { key, .. } => {
                order.push(SettingsHit::PrefAction(key));
            }
        }
    }
    order
}

/// Scroll offset that reveals a settings control on `page`, for search
/// result navigation and keyboard focus scrolling.
pub fn settings_reveal_scroll(
    model: &SettingsModel,
    page: SettingsPage,
    key: &str,
) -> Option<f32> {
    if key.is_empty() {
        return Some(0.0);
    }
    let mut probe = model.clone();
    probe.page = page;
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
            text_vcenter(33.0, 19.0),
            "Bwliss",
            19.0,
            600,
            faded(palette.on_surface, heading_fade),
            FontFamily::Sans,
        );
        scene.text(
            mark_x + 35.0,
            text_vcenter(54.0, 12.0),
            "Configure System",
            12.0,
            400,
            faded(palette.on_surface_variant, heading_fade),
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
    let toggle_icon = "menu";
    let toggle_size = 22.0;
    let toggle_fg = if toggle_enabled && is_hot(model, &toggle_hit) {
        palette.on_surface
    } else {
        palette.on_surface_variant
    };
    scene.text_anchored(
        toggle_rect.cx(),
        text_vcenter(toggle_rect.cy(), toggle_size),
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
        let avatar_x = card.x
            + 20.0 * rail_t
            + ((card.w - avatar_size) * 0.5) * (1.0 - rail_t);
        let avatar_rect = Rect {
            x: avatar_x,
            y: card.cy() - avatar_size * 0.5,
            w: avatar_size,
            h: avatar_size,
        };
        if let Some(avatar) = model.user_avatar.as_ref() {
            scene.image_rounded(
                avatar_rect.x,
                avatar_rect.y,
                avatar_rect.w,
                avatar_rect.h,
                avatar_size * 0.5,
                std::sync::Arc::clone(avatar),
                1.0,
            );
        } else {
            scene.circle(
                avatar_rect.cx(),
                avatar_rect.cy(),
                avatar_size * 0.5,
                palette.secondary_container,
            );
            if !model.user_initials.is_empty() {
                let initials_size = 14.0;
                scene.text_anchored(
                    avatar_rect.cx(),
                    text_vcenter(avatar_rect.cy(), initials_size),
                    model.user_initials.clone(),
                    initials_size,
                    600,
                    palette.on_secondary_container,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
        if label_fade > 0.01 {
            let text_x = avatar_x + 52.0;
            let text_w = (card.right() - 34.0 - text_x).max(20.0);
            let name_size = 15.0;
            let sub_size = 12.0;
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
                600,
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
                400,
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
                text_vcenter(card.cy(), 18.0),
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
        // The magnifier slides from the field's left edge (unfolded) to its
        // centre (folded); the text rides the label fade.
        let icon_cx = rect.cx() + (rect.x + 20.0 - rect.cx()) * rail_t;
        let icon_size = 19.0 - rail_t;
        scene.text_anchored(
            icon_cx,
            text_vcenter(rect.cy(), icon_size),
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
            let query = model.search_query.trim();
            let label = if query.is_empty() {
                "Search settings".to_owned()
            } else {
                capped_text(query, (rect.w - 48.0).max(20.0), 13.5)
            };
            scene.text(
                rect.x + 38.0,
                text_vcenter(rect.cy(), 13.5),
                &label,
                13.5,
                400,
                faded(
                    if query.is_empty() {
                        palette.on_surface_variant
                    } else {
                        palette.on_surface
                    },
                    label_fade,
                ),
                FontFamily::Sans,
            );
        }
    }

    if let Some((_, _, _, rect)) = layout.nav.iter().find(|(page, ..)| *page == model.page) {
        let mut nav = if model.rail_scroll.is_none()
            && anim.nav.w > 0.0
            && anim.nav.h > 0.0
            && anim.nav.y >= layout.search.bottom()
            && anim.nav.bottom() <= layout.pane.bottom() + 8.0
        {
            anim.nav
        } else {
            *rect
        };
        // Mid-fold the pill springs lag the rail width; never let it spill
        // past the rail's right edge into the pane.
        nav.w = nav.w.min((layout.rail_w - nav.x).max(0.0));
        if nav.w > 0.0 {
            scene.round_rect(
                nav.x,
                nav.y,
                nav.w,
                nav.h,
                nav.h * 0.5,
                palette.secondary_container,
            );
        }
    }

    for (page, group, icon, rect) in &layout.nav {
        let hit = SettingsHit::Nav(*page);
        let active = model.page == *page;
        let radius = rect.h * 0.5;
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, overlay);
        }

        let fg = if active {
            palette.on_secondary_container
        } else if is_hot(model, &hit) {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        let label_fg = if active { palette.secondary } else { fg };

        // Group heading: printed while unfolded, a short rule once folded
        // (Lucid's heading item shrinks to the rule).
        let page_index = PAGES.iter().position(|(candidate, ..)| candidate == page).unwrap_or(0);
        let group_start = page_index == 0 || PAGES[page_index - 1].1 != *group;
        if group_start {
            if heading_fade > 0.01 {
                scene.text(
                    rect.x + 8.0,
                    text_vcenter(rect.y - 9.0, 11.0),
                    *group,
                    11.0,
                    600,
                    faded(palette.primary, heading_fade),
                    FontFamily::Sans,
                );
            }
            let rule_fade = settings_rail_rule_fade(rail_t);
            if rule_fade > 0.01 {
                scene.round_rect(
                    (layout.rail_w - 22.0) * 0.5,
                    rect.y - 8.5,
                    22.0,
                    1.5,
                    0.75,
                    faded(palette.outline, rule_fade),
                );
            }
        }
        // Icon: centred in the folded row, at its unfolded offset once open
        // (Lucid `iconX` interpolates the same two anchors).
        let tight = rect.w < 100.0;
        let open_size = if tight { 17.0 } else { 20.0 };
        let open_cx = rect.x + if tight { 14.0 } else { 22.0 };
        let folded_size = (rect.h * 0.56).clamp(14.0, 22.0);
        let icon_cx = rect.cx() + (open_cx - rect.cx()) * rail_t;
        let icon_size = folded_size + (open_size - folded_size) * rail_t;
        scene.text_anchored(
            icon_cx,
            text_vcenter(rect.cy(), icon_size),
            *icon,
            icon_size,
            400,
            fg,
            FontFamily::Icons,
            TextAnchor::Center,
        );
        if label_fade > 0.01 {
            let label_x = open_cx + open_size * 0.5 + 5.0;
            let label_w = (rect.right() - 8.0 - label_x).max(12.0);
            let label = capped_text(page.title(), label_w, 14.0);
            scene.text(
                label_x,
                text_vcenter(rect.cy(), 14.0),
                &label,
                14.0,
                if active { 600 } else { 500 },
                faded(label_fg, label_fade),
                FontFamily::Sans,
            );
        }
    }
}

pub fn paint_header_text(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
) {
    scene.text(
        layout.content_x,
        text_vcenter(layout.pane.y + 36.0, 24.0),
        model.page.title(),
        24.0,
        600,
        palette.on_surface,
        FontFamily::Display,
    );
    scene.text(
        layout.content_x,
        text_vcenter(layout.pane.y + 68.0, 13.5),
        model.page.blurb(),
        13.5,
        400,
        palette.on_surface_variant,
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
    let reset_hit = SettingsHit::ResetPage(model.page);
    let reset_full = layout.reset.h * 0.5;
    let reset_radius = pressed_radius(reset_full, press_progress(anim, model, &reset_hit));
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
    scene.text_anchored(
        layout.reset.cx(),
        text_vcenter(layout.reset.cy(), 19.0),
        "restart_alt",
        19.0,
        400,
        if is_hot(model, &reset_hit) {
            palette.on_surface
        } else {
            palette.on_surface_variant
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );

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
    scene.text_anchored(
        layout.close.cx(),
        text_vcenter(layout.close.cy(), 20.0),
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
    let dt = dt.clamp(0.0, 0.25);
    let t = 1.0 - (-dt * 18.0).exp();
    current + (target - current) * t
}

pub fn paint_switch(scene: &mut Scene, palette: &Palette, switch: Rect, pos: f32, color: f32) {
    let pos = pos.clamp(0.0, 1.0);
    let color = color.clamp(0.0, 1.0);
    let track = mix_rgb(palette.container_highest, palette.primary, color);
    let border = mix_rgb(palette.outline, palette.primary, color);
    let border_w = 2.0 * (1.0 - color);
    scene.outlined_round_rect(
        switch.x,
        switch.y,
        switch.w,
        switch.h,
        switch.h * 0.5,
        border_w,
        track,
        border,
    );
    let cx = switch.x + 16.0 + 20.0 * pos;
    let radius = 8.0 + 4.0 * color;
    let thumb = mix_rgb(palette.outline, palette.on_primary, color);
    scene.circle(cx, switch.cy(), radius, thumb);
}

pub fn preview_workspaces() -> WorkspaceBar {
    WorkspaceBar {
        workspaces: vec![
            BarWorkspace {
                id: 1,
                focused: true,
                occupied: true,
            },
            BarWorkspace {
                id: 2,
                focused: false,
                occupied: true,
            },
            BarWorkspace {
                id: 3,
                focused: false,
                occupied: false,
            },
            BarWorkspace {
                id: 4,
                focused: false,
                occupied: true,
            },
        ],
        hidden: 0,
    }
}

pub fn paint_bar_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let (Some(preview), Some(row), Some(switch)) =
        (layout.preview, layout.compact_row, layout.compact_switch)
    else {
        return;
    };

    // Preview card.
    scene.round_rect(
        preview.x,
        preview.y,
        preview.w,
        preview.h,
        SHAPE_L_INC,
        palette.container_high,
    );
    scene.text(
        preview.x + 22.0,
        text_vcenter(preview.y + 24.0, 11.5),
        "PREVIEW",
        11.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    let area = Rect {
        x: preview.x + 22.0,
        y: preview.y + 42.0,
        w: (preview.w - 44.0).max(1.0),
        h: 74.0,
    };
    scene.outlined_round_rect(
        area.x,
        area.y,
        area.w,
        area.h,
        SHAPE_M,
        1.0,
        palette.container_lowest,
        with_alpha(palette.outline_variant, 0.45),
    );
    let mini_w = (area.w - 40.0).clamp(220.0, 480.0);
    let mini_h = bar_height(model.compact_bar);
    let mini_x = area.cx() - mini_w * 0.5;
    let mini_y = area.cy() - mini_h * 0.5;
    let preview_ws = preview_workspaces();
    let preview_anim = BarAnim::snap_parts(None, None, &preview_ws);
    paint_bar_pills(
        scene,
        palette,
        mini_x,
        mini_y,
        mini_w,
        model.compact_bar,
        "12:00",
        "Sat 18 Dec",
        &preview_ws,
        model.mark_tint,
        &BarStatus::default(),
        None,
        &preview_anim,
    );

    // Section heading.
    let heading_top = preview.bottom() + 24.0;
    scene.text(
        layout.content_x + 22.0,
        heading_top,
        "STYLE",
        13.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );

    // Compact bar row (Lucid SettingRow: withBlur(bgTile)).
    scene.round_rect(
        row.x,
        row.y,
        row.w,
        row.h,
        SHAPE_L_INC,
        palette.with_blur(palette.container_high),
    );
    let hit = SettingsHit::CompactBar;
    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
        scene.round_rect(row.x, row.y, row.w, row.h, SHAPE_L_INC, overlay);
    }

    scene.text(
        row.x + 22.0,
        row.y + 16.0,
        COMPACT_LABEL,
        15.0,
        600,
        palette.on_surface,
        FontFamily::Sans,
    );
    let desc_w = (row.w - 44.0 - 68.0).max(40.0);
    scene.paragraph(
        row.x + 22.0,
        row.y + 38.0,
        COMPACT_DESC,
        13.5,
        400,
        palette.on_surface_variant,
        desc_w,
    );
    paint_switch(scene, palette, switch, anim.switch_pos, anim.switch_color);
    if model.keyboard_focus {
        scene.outlined_round_rect(
            switch.x - 3.0,
            switch.y - 3.0,
            switch.w + 6.0,
            switch.h + 6.0,
            switch.h * 0.5 + 3.0,
            2.0,
            [0.0; 4],
            palette.secondary,
        );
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
    scene.text(
        x + 22.0,
        y,
        heading,
        13.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    let rows_top = y + 20.0 + 12.0;
    paint_card_rows(scene, palette, x, rows_top, width, rows)
}

pub fn shell_rows_for(model: &SettingsModel, compact: bool) -> Vec<(String, String)> {
    let renderer = if compact {
        let line = format!("Vulkan — {} · wgpu", model.adapter);
        fit_text_lines(&line, COMPACT_SHELL_TEXT_WIDTH, 13.5, 2)
    } else {
        let line = format!("Hardware Vulkan — {} · wgpu", model.adapter);
        fit_text_lines(&line, STACKED_SHELL_TEXT_WIDTH, 13.5, 3)
    };
    vec![
        ("Renderer".to_owned(), renderer),
        (
            "Session".to_owned(),
            "KitWM · native Wayland · Bwliss 0.1.0 pilot".to_owned(),
        ),
    ]
}

pub fn paint_general_shell(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    shell: &GeneralShellLayout,
) {
    let rows = shell_rows_for(model, shell.compact);
    if !shell.compact {
        paint_section(
            scene,
            palette,
            shell.x,
            shell.heading_y,
            shell.width,
            "SHELL",
            &rows,
        );
        return;
    }

    scene.text(
        shell.x + 22.0,
        shell.heading_y,
        "SHELL",
        13.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    let text_width = (shell.width - 44.0).max(40.0);
    let count = rows.len();
    let mut cursor_y = shell.rows_top;
    for (index, (title, description)) in rows.iter().enumerate() {
        let height = compact_row_height_for(description, text_width);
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
            shell.x,
            cursor_y,
            shell.width,
            height,
            radii,
            palette.with_blur(palette.container_high),
        );
        scene.text(
            shell.x + 22.0,
            cursor_y + 12.0,
            title.clone(),
            15.0,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );
        scene.paragraph(
            shell.x + 22.0,
            cursor_y + 32.0,
            description.clone(),
            13.5,
            400,
            palette.on_surface_variant,
            text_width,
        );
        cursor_y += height + 3.0;
    }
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

pub fn paint_general_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let top = layout.pane.y + 108.0;
    if let Some(card) = layout.logo_card {
        scene.text(
            layout.content_x + 22.0,
            top,
            "LOGO COLOUR",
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
        scene.mark(
            card.right() - 22.0 - 26.0,
            card.y + 12.0,
            26.0,
            model.mark_tint,
            1.0,
        );
        scene.text(
            card.x + 22.0,
            card.y + 16.0,
            "Bwliss mark",
            15.0,
            600,
            palette.on_surface,
            FontFamily::Sans,
        );
        let desc_w = (card.w - 44.0).max(40.0);
        scene.paragraph(
            card.x + 22.0,
            card.y + 38.0,
            LOGO_DESC,
            13.5,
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

    if let Some(wallpaper) = &layout.wallpaper {
        paint_wallpaper_section(scene, palette, model, anim, wallpaper);
    }
    if let Some(shell) = &layout.shell {
        paint_general_shell(scene, palette, model, shell);
    }
}

pub fn paint_about_page(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    _anim: &SettingsAnim,
) {
    let top = layout.pane.y + 108.0;
    let hero_h = 272.0;
    let x = layout.content_x;
    let w = layout.content_w;
    scene.round_rect(x, top, w, hero_h, SHAPE_L_INC, palette.container_high);
    scene.mark(
        x + w - 26.0 - 108.0,
        top + 48.0,
        108.0,
        model.mark_tint,
        1.0,
    );

    scene.text(
        x + 26.0,
        top + 24.0,
        "ABOUT",
        11.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    scene.text(
        x + 26.0,
        top + 52.0,
        "Bwliss",
        48.0,
        700,
        palette.on_surface,
        FontFamily::Sans,
    );
    scene.text(
        x + 26.0,
        top + 126.0,
        "a native Wayland shell for KitWM",
        18.0,
        400,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    scene.round_rect(x + 26.0, top + 166.0, 56.0, 4.0, 2.0, palette.primary);
    scene.text(
        x + 26.0,
        top + 186.0,
        "Bwliss takes much of its inspiration from Lucid.",
        14.5,
        400,
        palette.on_surface_variant,
        FontFamily::Sans,
    );
    scene.text_anchored(
        x + w - 26.0,
        top + 226.0,
        "Pilot · version 0.1.0",
        12.0,
        500,
        with_alpha(palette.on_surface_variant, 0.85),
        FontFamily::Sans,
        TextAnchor::End,
    );

    paint_section(
        scene,
        palette,
        x,
        top + hero_h + 26.0,
        w,
        "RENDERER",
        &[
            (
                "wgpu on Vulkan".to_owned(),
                format!(
                    "{} · Smithay Client Toolkit on Wayland. CPU and software adapters are rejected.",
                    model.adapter
                ),
            ),
            (
                "Configure System".to_owned(),
                "Material 3 Expressive layout after Lucid's Settings: navigation rail, floating pane, grouped setting rows.".to_owned(),
            ),
        ],
    );
}

