// SPDX-License-Identifier: LicenseRef-Unknown
//! Control Centre spring animation state.

use super::*;

#[derive(Clone, Copy, Debug)]
pub struct CcSliderAnim {
    pub hot: f32,
    pub drag: f32,
    pub value: f32,
}

/// Persistent animation state for Control Centre sliders and toggle tiles.
#[derive(Clone, Debug)]
pub struct ControlCentreAnim {
    pub sliders: [CcSliderAnim; 2],
    /// Checked blend `0..=1` for Wifi, Bluetooth, Dnd, Mic, Sound.
    pub tiles: [f32; 5],
    /// View currently painted (target view while the slide/fade settles).
    pub view_shown: ControlCentreView,
    /// View the current slide is coming from.
    pub view_from: ControlCentreView,
    /// 0..=1 progress of the subview slide/fade.
    pub view_progress: f32,
    /// Flowing phase for the media wave seek (radians, wraps at 2π).
    pub wave_phase: f32,
    /// Loading-indicator phase in shape steps (650ms per step).
    pub loading_t: f32,
    /// 0..=1 blend for the subview header switch (Wifi/BT/NightLight).
    pub subview_switch: f32,
}

impl ControlCentreAnim {
    pub fn snap(model: &ControlCentreModel) -> Self {
        let brightness_hot = if model.dragging == Some(SliderKind::Brightness)
            || model.hover == Some(ControlCentreHit::Slider(SliderKind::Brightness))
        {
            1.0
        } else {
            0.0
        };
        let vol_hot = if model.dragging == Some(SliderKind::Volume)
            || model.hover == Some(ControlCentreHit::Slider(SliderKind::Volume))
        {
            1.0
        } else {
            0.0
        };
        Self {
            sliders: [
                CcSliderAnim {
                    hot: brightness_hot,
                    drag: if model.dragging == Some(SliderKind::Brightness) { 1.0 } else { 0.0 },
                    value: f32::from(model.brightness_percent.min(100)),
                },
                CcSliderAnim {
                    hot: vol_hot,
                    drag: if model.dragging == Some(SliderKind::Volume) { 1.0 } else { 0.0 },
                    value: f32::from(model.volume_percent.min(100)),
                },
            ],
            tiles: [
                if model.wifi_checked() { 1.0 } else { 0.0 },
                if model.bluetooth_checked() { 1.0 } else { 0.0 },
                if model.dnd { 1.0 } else { 0.0 },
                if !model.mic_muted { 1.0 } else { 0.0 },
                if !model.volume_muted { 1.0 } else { 0.0 },
            ],
            view_shown: model.view,
            view_from: model.view,
            view_progress: 1.0,
            wave_phase: 0.0,
            loading_t: 0.0,
            subview_switch: subview_switch_target(model),
        }
    }

    pub fn view_progress(&self) -> f32 {
        self.view_progress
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

    pub fn is_settled(&self) -> bool {
        self.view_progress >= 0.999
    }

    pub fn slider_index(kind: SliderKind) -> usize {
        match kind {
            SliderKind::Brightness => 0,
            SliderKind::Volume => 1,
        }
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

    pub fn advance(&mut self, model: &ControlCentreModel, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        if reduced {
            let next = Self::snap(model);
            let changed = self.sliders.iter().zip(next.sliders.iter()).any(|(a, b)| {
                (a.hot - b.hot).abs() > 0.001
                    || (a.drag - b.drag).abs() > 0.001
                    || (a.value - b.value).abs() > 0.05
            }) || self.tiles.iter().zip(next.tiles.iter()).any(|(a, b)| (a - b).abs() > 0.001)
                || self.view_shown != next.view_shown
                || (self.view_progress - next.view_progress).abs() > 0.001
                || (self.subview_switch - next.subview_switch).abs() > 0.001;
            *self = next;
            return changed;
        }
        let mut active = false;
        let hot_dur = (look.ms(160.0) / 1000.0).max(0.0);
        let drag_dur = (look.ms(140.0) / 1000.0).max(0.0);
        let value_dur = (look.ms(120.0) / 1000.0).max(0.0);
        let tile_dur = (look.ms(240.0) / 1000.0).max(0.0);
        let view_dur = (look.bar_ms(320.0) / 1000.0).max(0.01);
        if self.view_shown != model.view {
            self.view_from = self.view_shown;
            self.view_shown = model.view;
            self.view_progress = 0.0;
            active = true;
        }
        active |= cc_step(&mut self.view_progress, 1.0, dt, view_dur);
        if model.media.as_ref().is_some_and(|media| media.status == PlaybackState::Playing) {
            self.wave_phase = (self.wave_phase + dt.max(0.0) * PI) % TAU;
            active = true;
        }
        if model.wifi_scanning || model.bluetooth_discovering {
            self.loading_t = (self.loading_t + dt.max(0.0) / 0.65) % 7.0;
            active = true;
        }
        active |= cc_step(&mut self.subview_switch, subview_switch_target(model), dt, tile_dur);

        for (kind, percent) in [
            (SliderKind::Brightness, model.brightness_percent),
            (SliderKind::Volume, model.volume_percent),
        ] {
            let dragging = model.dragging == Some(kind);
            let hot = dragging || model.hover == Some(ControlCentreHit::Slider(kind));
            let s = &mut self.sliders[Self::slider_index(kind)];
            active |= cc_step(&mut s.hot, if hot { 1.0 } else { 0.0 }, dt, hot_dur);
            active |= cc_step(&mut s.drag, if dragging { 1.0 } else { 0.0 }, dt, drag_dur);
            let target_val = f32::from(percent.min(100));
            if dragging {
                s.value = target_val;
            } else {
                active |= cc_step(&mut s.value, target_val, dt, value_dur);
            }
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
        active
    }
}

pub fn subview_switch_target(model: &ControlCentreModel) -> f32 {
    let on = match model.view {
        ControlCentreView::Wifi => model.wifi_checked(),
        ControlCentreView::Bluetooth => model.bluetooth_checked(),
        ControlCentreView::NightLight => model.night_light_active,
        _ => false,
    };
    if on { 1.0 } else { 0.0 }
}
