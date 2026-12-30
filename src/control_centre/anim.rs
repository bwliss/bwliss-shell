// SPDX-License-Identifier: MPL-2.0
//! Control Centre animation state.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcCurve {

    Linear,

    Standard,

    FastSpatial,
}

impl CcCurve {
    pub fn ease(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let style = glint::motion::active_style();
        match self {
            Self::Linear => t,
            Self::Standard => style.standard_curve(t),
            Self::FastSpatial => style.fast_spatial_curve(t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CcScalar {
    pub from: f32,
    pub to: f32,

    pub t: f32,
    pub dur: f32,
    pub curve: CcCurve,
}

impl CcScalar {
    pub fn new(value: f32, curve: CcCurve) -> Self {
        Self {
            from: value,
            to: value,
            t: 1.0,
            dur: 0.0,
            curve,
        }
    }

    pub fn value(&self) -> f32 {
        if self.t >= 1.0 {
            self.to
        } else {
            let eased = self.curve.ease(self.t);
            self.from + (self.to - self.from) * eased
        }
    }

    pub fn is_animating(&self) -> bool {
        self.t < 1.0
    }

    pub fn set(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.t = 1.0;
        self.dur = 0.0;
    }

    pub fn retarget(&mut self, target: f32, dur: f32) -> bool {
        if self.t >= 1.0 && (self.to - target).abs() <= 1e-4 {
            self.to = target;
            self.from = target;
            return false;
        }
        if self.t < 1.0 && (self.to - target).abs() <= 1e-4 {
            return true;
        }
        let current = self.value();
        self.from = current;
        self.to = target;
        self.t = 0.0;
        self.dur = dur.max(0.0001);
        if (target - current).abs() <= 1e-4 {
            self.set(target);
            return false;
        }
        if dur <= 0.0 {
            self.set(target);
            return false;
        }
        true
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        if self.t >= 1.0 {
            return false;
        }
        self.t = (self.t + dt.max(0.0) / self.dur.max(0.0001)).min(1.0);
        if self.t >= 1.0 {
            self.from = self.to;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CcSliderAnim {

    pub value: CcScalar,

    pub grow: CcScalar,

    pub state: CcScalar,

    pub width: CcScalar,

    pub bubble_opacity: CcScalar,

    pub bubble_scale: CcScalar,
}

impl CcSliderAnim {
    pub fn from_state(value: f32, hot: bool, dragging: bool) -> Self {
        let grow = if hot { 1.0 } else { 0.0 };
        let width = if dragging {
            2.0
        } else if hot {
            6.0
        } else {
            4.0
        };
        Self {
            value: CcScalar::new(value, CcCurve::Standard),
            grow: CcScalar::new(grow, CcCurve::FastSpatial),
            state: CcScalar::new(if hot { 1.0 } else { 0.0 }, CcCurve::Linear),
            width: CcScalar::new(width, CcCurve::Linear),
            bubble_opacity: CcScalar::new(if dragging { 1.0 } else { 0.0 }, CcCurve::Linear),
            bubble_scale: CcScalar::new(if dragging { 1.0 } else { 0.6 }, CcCurve::FastSpatial),
        }
    }

    pub fn advance(
        &mut self,
        value: f32,
        hot: bool,
        dragging: bool,
        dt: f32,
        look: &LookConfig,
    ) -> bool {
        let quick = (look.ms(120.0) / 1000.0).max(0.001);
        let fast_effects = (look.ms(150.0) / 1000.0).max(0.001);
        let fast_spatial = (look.ms(350.0) / 1000.0).max(0.001);
        let mut active = false;
        if dragging {
            if (self.value.to - value).abs() > 0.0001 {
                self.value.set(value);
                active = true;
            }
        } else {
            active |= self.value.retarget(value, fast_spatial);
        }
        active |= self.grow.retarget(if hot { 1.0 } else { 0.0 }, quick);
        active |= self
            .state
            .retarget(if hot { 1.0 } else { 0.0 }, fast_effects);
        active |= self.width.retarget(
            if dragging {
                2.0
            } else if hot {
                6.0
            } else {
                4.0
            },
            fast_effects,
        );
        active |= self
            .bubble_opacity
            .retarget(if dragging { 1.0 } else { 0.0 }, fast_effects);
        active |= self
            .bubble_scale
            .retarget(if dragging { 1.0 } else { 0.6 }, fast_spatial);
        active |= self.value.advance(dt);
        active |= self.grow.advance(dt);
        active |= self.state.advance(dt);
        active |= self.width.advance(dt);
        active |= self.bubble_opacity.advance(dt);
        active |= self.bubble_scale.advance(dt);
        active
    }
}

fn slider_is_hot(model: &ControlCentreModel, slider: ControlCentreSlider) -> bool {
    if let Some(kind) = slider.as_kind() {
        if model.dragging == Some(kind) || model.hover == Some(ControlCentreHit::Slider(kind)) {
            return true;
        }
    }
    if model.dragging_ext == Some(slider) {
        return true;
    }
    match model.hover_target.as_ref() {
        Some(ControlCentreTarget::Slider(hovered))
        | Some(ControlCentreTarget::SliderIcon(hovered))
            if *hovered == slider =>
        {
            true
        }
        _ => false,
    }
}

fn slider_is_dragging(model: &ControlCentreModel, slider: ControlCentreSlider) -> bool {
    if let Some(kind) = slider.as_kind() {
        if model.dragging == Some(kind) {
            return true;
        }
    }
    model.dragging_ext == Some(slider)
}

fn slider_state(model: &ControlCentreModel, slider: ControlCentreSlider) -> (f32, bool, bool) {
    let value = model.slider_value(slider).unwrap_or(0) as f32;
    (
        value,
        slider_is_hot(model, slider),
        slider_is_dragging(model, slider),
    )
}

fn extra_slider_ids(model: &ControlCentreModel) -> Vec<ControlCentreSlider> {
    let mut ids = Vec::new();
    if model
        .panel
        .sliders
        .iter()
        .any(|role| matches!(role, SliderRole::Mic))
    {
        ids.push(ControlCentreSlider::Mic);
    }
    match model.view {
        ControlCentreView::Audio => {
            for index in 0..model.audio_streams.len() {
                ids.push(ControlCentreSlider::Stream(index));
            }
        }
        ControlCentreView::NightLight => {
            ids.push(ControlCentreSlider::NightLightTemperature);
        }
        _ => {}
    }
    ids
}

#[derive(Clone, Debug)]
pub struct ControlCentreAnim {
    pub sliders: [CcSliderAnim; 2],

    pub extras: Vec<(ControlCentreSlider, CcSliderAnim)>,

    pub tiles: [f32; 5],

    pub tile_toggles: Vec<(String, CcScalar)>,

    pub view_shown: ControlCentreView,

    pub view_from: ControlCentreView,

    pub view_progress: f32,

    pub wave_phase: f32,

    pub wave_amp: f32,

    pub loading_t: f32,

    pub subview_switch: f32,

    pub ripple: Option<(
        ControlCentreTarget,
        usize,
        (f32, f32),
        glint::widgets::RippleTween,
    )>,

    pub power_sel: Vec<(PowerProfile, f32)>,

    pub media_btn_press: [f32; 3],

    pub media_btn_scale: [f32; 3],
    media_btn_press_vel: [f32; 3],
    media_btn_scale_vel: [f32; 3],

    pub media_seek_hot: f32,

    pub media_scrub: Option<f32>,

    pub password_reveal: CcScalar,

    pub network_row_press: CcScalar,

    pub studio_board: glint::bento::BentoSpringBoard,

    pub studio_hover_badges: Vec<(ControlCentreBlockKind, f32)>,

    pub studio_ghost_alpha: f32,

    pub studio_ghost_rect: Option<[f32; 4]>,

    pub studio_context_alpha: f32,

    pub studio_scrollbar_hover_t: f32,
    pub studio_scrollbar_press_t: f32,

    pub last_active: bool,
}

impl ControlCentreAnim {
    pub fn snap(model: &ControlCentreModel) -> Self {
        let brightness = slider_state(model, ControlCentreSlider::Brightness);
        let volume = slider_state(model, ControlCentreSlider::Volume);
        let extras = extra_slider_ids(model)
            .into_iter()
            .map(|slider| {
                let (value, hot, dragging) = slider_state(model, slider);
                (slider, CcSliderAnim::from_state(value, hot, dragging))
            })
            .collect();
        Self {
            sliders: [
                CcSliderAnim::from_state(brightness.0, brightness.1, brightness.2),
                CcSliderAnim::from_state(volume.0, volume.1, volume.2),
            ],
            extras,
            tiles: [
                if model.wifi_checked() { 1.0 } else { 0.0 },
                if model.bluetooth_checked() { 1.0 } else { 0.0 },
                if model.dnd { 1.0 } else { 0.0 },
                if !model.mic_muted { 1.0 } else { 0.0 },
                if !model.volume_muted { 1.0 } else { 0.0 },
            ],
            tile_toggles: snapshot_tile_toggles(model),
            view_shown: model.view,
            view_from: model.view,
            view_progress: 1.0,
            wave_phase: 0.0,
            wave_amp: if model
                .media
                .as_ref()
                .is_some_and(|media| media.status == PlaybackState::Playing)
            {
                3.5
            } else {
                0.0
            },
            loading_t: 0.0,
            subview_switch: subview_switch_target(model),
            password_reveal: CcScalar::new(
                if model.wifi_password.is_some() {
                    1.0
                } else {
                    0.0
                },
                CcCurve::FastSpatial,
            ),
            network_row_press: CcScalar::new(0.0, CcCurve::FastSpatial),
            ripple: None,
            power_sel: model
                .active_power_profiles()
                .iter()
                .map(|profile| {
                    (
                        *profile,
                        if *profile == model.power_profile {
                            1.0
                        } else {
                            0.0
                        },
                    )
                })
                .collect(),
            media_btn_press: [0.0; 3],
            media_btn_scale: [1.0; 3],
            media_btn_press_vel: [0.0; 3],
            media_btn_scale_vel: [0.0; 3],
            media_seek_hot: 0.0,
            media_scrub: None,
            studio_board: glint::bento::BentoSpringBoard::new(),
            studio_hover_badges: Vec::new(),
            studio_ghost_alpha: 0.0,
            studio_ghost_rect: None,
            studio_context_alpha: 0.0,
            studio_scrollbar_hover_t: 0.0,
            studio_scrollbar_press_t: 0.0,
            last_active: false,
        }
    }

    pub fn tile_blend(&self, key: &str, checked: bool) -> f32 {
        self.tile_toggles
            .iter()
            .find(|(k, _)| k == key)
            .map_or(if checked { 1.0 } else { 0.0 }, |(_, s)| s.value().clamp(0.0, 1.0))
    }

    pub fn tile_radius_t(&self, key: &str, checked: bool) -> f32 {
        self.tile_toggles
            .iter()
            .find(|(k, _)| k == key)
            .map_or(if checked { 1.0 } else { 0.0 }, |(_, s)| s.value().clamp(-0.12, 1.15))
    }

    pub fn tile_pop(&self, key: &str) -> f32 {
        self.tile_toggles
            .iter()
            .find(|(k, _)| k == key)
            .filter(|(_, s)| s.is_animating())
            .map_or(0.0, |(_, s)| (s.t.clamp(0.0, 1.0) * PI).sin())
    }

    pub fn studio_hover_badge(&self, kind: ControlCentreBlockKind) -> f32 {
        self.studio_hover_badges
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(0.0, |(_, v)| v.clamp(0.0, 1.0))
    }

    pub fn power_sel_for(&self, profile: PowerProfile, selected: bool) -> f32 {
        self.power_sel
            .iter()
            .find(|(candidate, _)| *candidate == profile)
            .map_or(if selected { 1.0 } else { 0.0 }, |(_, value)| *value)
            .clamp(0.0, 1.0)
    }

    pub fn start_ripple(
        &mut self,
        target: ControlCentreTarget,
        index: usize,
        local: (f32, f32),
        look: &LookConfig,
    ) {
        let mut tween = glint::widgets::RippleTween::new();
        tween.duration_scale = (look.ms(1000.0) / 1000.0).clamp(0.05, 4.0);
        tween.start();
        self.ripple = Some((target, index, local, tween));
    }

    pub fn ripple_active(&self) -> bool {
        self.ripple
            .as_ref()
            .is_some_and(|(_, _, _, tween)| tween.is_active())
    }

    pub fn view_progress(&self) -> f32 {
        self.view_progress
    }

    pub fn view_eased(&self) -> f32 {
        glint::motion::active_style().emphasized_decel_curve(self.view_progress)
    }

    pub fn view_from(&self) -> ControlCentreView {
        self.view_from
    }

    pub fn wave_phase(&self) -> f32 {
        self.wave_phase
    }

    pub fn loading_t(&self) -> f32 {
        self.loading_t
    }

    pub fn subview_switch(&self) -> f32 {
        self.subview_switch
    }

    pub fn password_reveal(&self) -> f32 {
        self.password_reveal.value().clamp(0.0, 1.15)
    }

    pub fn network_row_press(&self) -> f32 {
        self.network_row_press.value().clamp(0.0, 1.2)
    }

    pub fn is_settled(&self) -> bool {
        !self.last_active
            && self.view_progress >= 0.999
            && !self.ripple_active()
            && !self.password_reveal.is_animating()
            && !self.network_row_press.is_animating()
            && !self.studio_board.is_animating()
            && !self.tile_toggles.iter().any(|(_, s)| s.is_animating())
            && self.studio_ghost_alpha <= 0.001
    }

    pub fn advance_studio_board(
        &mut self,
        model: &ControlCentreModel,
        layout: &ControlCentreLayout,
        dt: f32,
        reduced: bool,
    ) -> bool {
        let Some(studio) = layout.subview.studio.as_ref() else {
            return false;
        };
        let targets: Vec<(u64, [f32; 4])> = studio
            .painted_cells(&model.panel)
            .into_iter()
            .map(|(kind, rect)| (kind as u64, [rect.x, rect.y, rect.w, rect.h]))
            .collect();
        let selected = model
            .studio_selected
            .and_then(|i| model.panel.blocks.get(i))
            .map(|kind| *kind as u64);
        let dragging = model
            .studio_drag
            .as_ref()
            .filter(|drag| drag.activated && !drag.resizing)
            .and_then(|drag| model.panel.blocks.get(drag.index))
            .map(|kind| *kind as u64);
        self.studio_board
            .sync_targets(&targets, selected, dragging, reduced);
        self.studio_board.step(dt)
    }

    pub fn slider_index(kind: SliderKind) -> usize {
        match kind {
            SliderKind::Brightness => 0,
            SliderKind::Volume => 1,
        }
    }

    pub fn slider(&self, model: &ControlCentreModel, slider: ControlCentreSlider) -> CcSliderAnim {
        if let Some(kind) = slider.as_kind() {
            return self.sliders[Self::slider_index(kind)];
        }
        if let Some((_, state)) = self.extras.iter().find(|(id, _)| *id == slider) {
            return *state;
        }
        let (value, hot, dragging) = slider_state(model, slider);
        CcSliderAnim::from_state(value, hot, dragging)
    }

    pub fn tile_index(tile: ControlTile) -> usize {
        match tile {
            ControlTile::Wifi => 0,
            ControlTile::Bluetooth => 1,
            ControlTile::Dnd => 2,
            ControlTile::Mic => 3,
            ControlTile::Sound => 4,
        }
    }

    pub fn advance(
        &mut self,
        model: &ControlCentreModel,
        dt: f32,
        look: &LookConfig,
        reduced: bool,
    ) -> bool {
        if reduced {
            *self = Self::snap(model);
            return false;
        }
        let mut active = false;
        let tile_dur = (look.ms(240.0) / 1000.0).max(0.0);
        let view_dur = (look.bar_ms(320.0) / 1000.0).max(0.01);
        if self.view_shown != model.view {

            let mut progress = 0.0;
            if model.view == self.view_from && self.view_progress < 1.0 {
                let target = 1.0 - self.view_eased();
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..16 {
                    self.view_progress = (lo + hi) * 0.5;
                    if self.view_eased() < target {
                        lo = self.view_progress;
                    } else {
                        hi = self.view_progress;
                    }
                }
                progress = self.view_progress;
            }
            if self.view_shown == ControlCentreView::Studio {
                self.studio_board = glint::bento::BentoSpringBoard::new();
            }
            self.view_from = self.view_shown;
            self.view_shown = model.view;
            self.view_progress = progress;
            self.ripple = None;
            active = true;
        }
        if self.view_progress < 1.0 {
            self.view_progress = (self.view_progress + dt.max(0.0) / view_dur).min(1.0);
            active = true;
        }
        let playing = model
            .media
            .as_ref()
            .is_some_and(|media| media.status == PlaybackState::Playing);
        let wave_target = if playing { 3.5 } else { 0.0 };
        let wave_dur = (look.ms(280.0) / 1000.0).max(0.0);
        active |= cc_step(&mut self.wave_amp, wave_target, dt, wave_dur);
        if matches!(
            model.view,
            ControlCentreView::Main | ControlCentreView::Studio
        ) && (playing || self.wave_amp > 0.01)
        {
            self.wave_phase = (self.wave_phase + dt.max(0.0) * PI) % TAU;
            active = true;
        }
        let loading_visible = match model.view {
            ControlCentreView::Wifi => {
                model.wifi_scanning
                    || model.wifi_loading
                    || model.wifi_networks.iter().any(|n| n.connecting)
            }
            ControlCentreView::Bluetooth => {
                model.bluetooth_discovering
                    || model.bluetooth_loading
                    || model
                        .bluetooth_devices
                        .iter()
                        .any(|d| d.connecting || d.pairing)
            }
            ControlCentreView::Audio => model.audio_loading,
            _ => false,
        };
        if loading_visible {
            self.loading_t = (self.loading_t + dt.max(0.0) / 0.65) % 7.0;
            active = true;
        }
        let pw_target = if model.view == ControlCentreView::Wifi && model.wifi_password.is_some() {
            1.0
        } else {
            0.0
        };
        let pw_dur = (look.ms(260.0) / 1000.0).max(0.001);
        active |= self.password_reveal.retarget(pw_target, pw_dur);
        active |= self.password_reveal.advance(dt);
        let row_pressed = matches!(
            model.pressed_target,
            Some(ControlCentreTarget::WifiNetwork(_) | ControlCentreTarget::BluetoothDevice(_))
        );
        let row_dur = (look.ms(220.0) / 1000.0).max(0.001);
        active |= self
            .network_row_press
            .retarget(if row_pressed { 1.0 } else { 0.0 }, row_dur);
        active |= self.network_row_press.advance(dt);
        active |= cc_step(
            &mut self.subview_switch,
            subview_switch_target(model),
            dt,
            tile_dur,
        );

        for kind in [SliderKind::Brightness, SliderKind::Volume] {
            let slider = ControlCentreSlider::from_kind(kind);
            let (value, hot, dragging) = slider_state(model, slider);
            let s = &mut self.sliders[Self::slider_index(kind)];
            active |= s.advance(value, hot, dragging, dt, look);
        }

        for slider in extra_slider_ids(model) {
            let (value, hot, dragging) = slider_state(model, slider);
            let index = match self.extras.iter().position(|(id, _)| *id == slider) {
                Some(index) => index,
                None => {
                    self.extras
                        .push((slider, CcSliderAnim::from_state(value, hot, dragging)));
                    self.extras.len() - 1
                }
            };
            active |= self.extras[index].1.advance(value, hot, dragging, dt, look);
        }

        let tile_targets = [
            if model.wifi_checked() { 1.0 } else { 0.0 },
            if model.bluetooth_checked() { 1.0 } else { 0.0 },
            if model.dnd { 1.0 } else { 0.0 },
            if !model.mic_muted { 1.0 } else { 0.0 },
            if !model.volume_muted { 1.0 } else { 0.0 },
        ];
        for (cur, target) in self.tiles.iter_mut().zip(tile_targets) {
            active |= cc_step(cur, target, dt, tile_dur);
        }
        let toggle_dur = (look.ms(320.0) / 1000.0).max(0.01);
        for (index, tile) in model.panel.tiles.iter().enumerate() {
            let checked = tile_checked_state(model, index, tile);
            let goal = if checked { 1.0 } else { 0.0 };
            if let Some((_, scalar)) = self.tile_toggles.iter_mut().find(|(k, _)| k == &tile.key) {
                active |= scalar.retarget(goal, toggle_dur);
                active |= scalar.advance(dt);
            } else {
                self.tile_toggles
                    .push((tile.key.clone(), CcScalar::new(goal, CcCurve::FastSpatial)));
            }
        }
        self.tile_toggles
            .retain(|(k, _)| model.panel.tiles.iter().any(|t| &t.key == k));
        for profile in model.active_power_profiles() {
            let target = if profile == model.power_profile {
                1.0
            } else {
                0.0
            };
            let index = match self.power_sel.iter().position(|(p, _)| *p == profile) {
                Some(index) => index,
                None => {
                    self.power_sel.push((profile, target));
                    self.power_sel.len() - 1
                }
            };
            active |= cc_step(&mut self.power_sel[index].1, target, dt, tile_dur);
        }
        let seek_hot_target = if self.media_scrub.is_some()
            || matches!(
                model.hover_target,
                Some(ControlCentreTarget::Main(ControlCentreHit::MediaSeek))
            )
            || matches!(
                model.pressed_target,
                Some(ControlCentreTarget::Main(ControlCentreHit::MediaSeek))
            ) {
            1.0
        } else {
            0.0
        };
        let quick_dur = (look.ms(140.0) / 1000.0).max(0.0);
        active |= cc_step(&mut self.media_seek_hot, seek_hot_target, dt, quick_dur);
        let media_hits = [
            ControlCentreHit::MediaPrevious,
            ControlCentreHit::MediaPlayPause,
            ControlCentreHit::MediaNext,
        ];
        for (i, hit) in media_hits.into_iter().enumerate() {
            let pressed = model.pressed_target == Some(ControlCentreTarget::Main(hit))
                || model.pressed == Some(hit);
            let hovered = model.hover_target == Some(ControlCentreTarget::Main(hit))
                || model.hover == Some(hit);
            let press_target = if pressed { 1.0 } else { 0.0 };

            let dip = if i == 1 { 0.91 } else { 0.87 };
            let scale_target = if pressed {
                dip
            } else if hovered {
                if i == 1 {
                    1.04
                } else {
                    1.06
                }
            } else {
                1.0
            };
            let style = glint::motion::active_style();
            let (k_scale, zeta_override) = match style {
                glint::motion::AnimationStyle::Dynamic => (1.0, None),
                glint::motion::AnimationStyle::Regular => (2.2, Some(1.0)),
                glint::motion::AnimationStyle::Fluent => (1.05, Some(0.96)),
                glint::motion::AnimationStyle::Fluid => (0.9, Some(0.72)),
            };
            let step_spring =
                |val: &mut f32, vel: &mut f32, target: f32, k: f32, zeta: f32| -> bool {
                    let dt_s = dt.clamp(0.0, 0.05);
                    if dt_s <= 0.0 {
                        return false;
                    }
                    let k = k * k_scale;
                    let zeta = zeta_override.unwrap_or(zeta);
                    let disp = *val - target;
                    if disp.abs() < 0.001 && vel.abs() < 0.001 {
                        *val = target;
                        *vel = 0.0;
                        return false;
                    }
                    let c = 2.0 * zeta * k.sqrt();
                    let accel = -k * disp - c * *vel;
                    *vel += accel * dt_s;
                    *val += *vel * dt_s;
                    true
                };
            active |= step_spring(
                &mut self.media_btn_press[i],
                &mut self.media_btn_press_vel[i],
                press_target,
                380.0,
                0.72,
            );
            active |= step_spring(
                &mut self.media_btn_scale[i],
                &mut self.media_btn_scale_vel[i],
                scale_target,
                320.0,
                0.55,
            );
            self.media_btn_press[i] = self.media_btn_press[i].clamp(0.0, 1.2);
            self.media_btn_scale[i] = self.media_btn_scale[i].clamp(0.75, 1.2);
        }

        let mut ripple_finished = false;
        if let Some((_, _, _, tween)) = &mut self.ripple {
            active |= tween.advance(dt);
            ripple_finished = !tween.is_active();
        }
        if ripple_finished {
            self.ripple = None;
        }
        if model.view == ControlCentreView::Studio {
            let layout = super::control_centre_layout(model, look);
            active |= self.advance_studio_board(model, &layout, dt, reduced);
            let hovered_block = match (&model.hover_target, &model.studio_drag) {
                (_, Some(_)) => None,
                (Some(ControlCentreTarget::Studio(StudioAction::SelectBlock(i))), None)
                | (Some(ControlCentreTarget::Studio(StudioAction::RemoveBlock(i))), None)
                | (Some(ControlCentreTarget::Studio(StudioAction::OpenProperties(i))), None) => {
                    model.panel.blocks.get(*i).copied()
                }
                _ => None,
            };
            let badge_dur = (look.ms(160.0) / 1000.0).max(0.01);
            for &kind in &model.panel.blocks {
                let goal = if hovered_block == Some(kind)
                    && model.studio_library == false
                    && model.studio_properties.is_none()
                {
                    1.0
                } else {
                    0.0
                };
                if let Some((_, val)) = self.studio_hover_badges.iter_mut().find(|(k, _)| *k == kind) {
                    active |= cc_step(val, goal, dt, badge_dur);
                } else if goal > 0.0 {
                    self.studio_hover_badges.push((kind, 0.0));
                    if let Some((_, val)) = self.studio_hover_badges.last_mut() {
                        active |= cc_step(val, goal, dt, badge_dur);
                    }
                }
            }
            self.studio_hover_badges
                .retain(|(k, v)| *v > 0.001 || hovered_block == Some(*k));

            let target_ghost = model
                .studio_drag
                .as_ref()
                .filter(|d| d.activated && !d.resizing && d.has_drop())
                .and_then(|d| {
                    let kind = model.panel.blocks.get(d.index).copied()?;
                    let studio = layout.subview.studio.as_ref()?;
                    let (_, r) = studio
                        .painted_cells(&model.panel)
                        .into_iter()
                        .find(|(k, _)| *k == kind)?;
                    Some([r.x, r.y, r.w, r.h])
                });
            let ghost_dur = (look.ms(150.0) / 1000.0).max(0.01);
            if let Some(target_r) = target_ghost {
                active |= cc_step(&mut self.studio_ghost_alpha, 1.0, dt, ghost_dur);
                if let Some(cur) = self.studio_ghost_rect.as_mut() {
                    let move_dur = (look.ms(120.0) / 1000.0).max(0.01);
                    for i in 0..4 {
                        active |= cc_step(&mut cur[i], target_r[i], dt, move_dur);
                    }
                } else {
                    self.studio_ghost_rect = Some(target_r);
                }
            } else {
                active |= cc_step(&mut self.studio_ghost_alpha, 0.0, dt, ghost_dur);
                if self.studio_ghost_alpha <= 0.001 {
                    self.studio_ghost_rect = None;
                }
            }
            let ctx_goal = if model.studio_library || model.studio_properties.is_some() {
                1.0
            } else {
                0.0
            };
            let ctx_dur = (look.ms(160.0) / 1000.0).max(0.01);
            active |= cc_step(&mut self.studio_context_alpha, ctx_goal, dt, ctx_dur);
            let sb_dur = (look.ms(130.0) / 1000.0).max(0.01);
            active |= cc_step(
                &mut self.studio_scrollbar_hover_t,
                if model.studio_scrollbar_hover { 1.0 } else { 0.0 },
                dt,
                sb_dur,
            );
            active |= cc_step(
                &mut self.studio_scrollbar_press_t,
                if model.studio_scrollbar_press { 1.0 } else { 0.0 },
                dt,
                sb_dur,
            );
        } else {
            self.studio_hover_badges.clear();
            self.studio_ghost_alpha = 0.0;
            self.studio_ghost_rect = None;
            self.studio_context_alpha = 0.0;
            self.studio_scrollbar_hover_t = 0.0;
            self.studio_scrollbar_press_t = 0.0;
        }
        self.last_active = active;
        active
    }
}

fn tile_checked_state(model: &ControlCentreModel, index: usize, tile: &super::PanelTileConfig) -> bool {
    if tile.custom {
        return model.custom_tile_states.get(index).copied().unwrap_or(false);
    }
    match tile.key.as_str() {
        "wifi" => model.wifi_checked(),
        "bluetooth" => model.bluetooth_checked(),
        "dnd" => model.dnd,
        "awake" => model.keep_awake,
        "dark" => model.dark_mode,
        "airplane" => model.airplane_mode,
        "location" => model.gps_enabled,
        "mic" => !model.mic_muted,
        "sound" => !model.volume_muted,
        "record" => model.recording_active,
        "nightlight" => model.night_light_active,
        _ => false,
    }
}

fn snapshot_tile_toggles(model: &ControlCentreModel) -> Vec<(String, CcScalar)> {
    model
        .panel
        .tiles
        .iter()
        .enumerate()
        .map(|(i, tile)| {
            let v = if tile_checked_state(model, i, tile) {
                1.0
            } else {
                0.0
            };
            (tile.key.clone(), CcScalar::new(v, CcCurve::FastSpatial))
        })
        .collect()
}

pub fn subview_switch_target(model: &ControlCentreModel) -> f32 {
    let on = match model.view {
        ControlCentreView::Wifi => model.wifi_checked(),
        ControlCentreView::Bluetooth => model.bluetooth_checked(),
        ControlCentreView::NightLight => model.night_light_active,
        _ => false,
    };
    if on {
        1.0
    } else {
        0.0
    }
}
