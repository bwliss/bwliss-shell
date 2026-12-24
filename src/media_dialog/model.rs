// SPDX-License-Identifier: LicenseRef-Unknown

//! Model, animation and action types for the media dialog.

use super::*;

/// Actions that can be hit in the dialog. `Outside` is the modal barrier that
/// dismisses the dialog; `Noop` is the panel background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaDialogAction {
    Cover,
    Shuffle,
    Previous,
    PlayPause,
    Next,
    Repeat,
    VolumeMute,
    VolumeSlider,
    Seek,
    ToggleRemaining,
    Close,
    Outside,
    Noop,
}

/// Identity of the element carrying a press ripple: a transport/header
/// action or an extra-page button. Painted into the element's own rect
/// (Configure System pattern), never as a free-floating overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaRippleHit {
    Action(MediaDialogAction),
    Extra(MediaDialogExtraAction),
}

impl MediaRippleHit {
    /// Builds a fresh ripple descriptor for a press at `local` (relative
    /// to the parent rect); reduced motion yields `None`.
    pub fn start(
        self,
        local: (f32, f32),
        reduced: bool,
        scale: f32,
    ) -> Option<(Self, (f32, f32), glint::widgets::RippleTween)> {
        if reduced {
            return None;
        }
        let mut tween = glint::widgets::RippleTween::new();
        tween.duration_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        tween.start();
        Some((self, local, tween))
    }
}

impl MediaDialogAction {
    pub fn is_control(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::Shuffle
                | Self::Previous
                | Self::PlayPause
                | Self::Next
                | Self::Repeat
                | Self::VolumeMute
                | Self::VolumeSlider
                | Self::Seek
                | Self::ToggleRemaining
                | Self::Close
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub enum DialogCurve {
    OutCubic,
    OutBack,
    FastSpatial,
    DefaultSpatial,
    Effects,
    EmphasizedDecel,
}

impl DialogCurve {
    fn ease(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::OutCubic => lucid_out_cubic(t),
            Self::OutBack => {
                let s = 1.70158_f32;
                let u = t - 1.0;
                1.0 + (s + 1.0) * u * u * u + s * u * u
            }
            Self::FastSpatial => cubic_bezier_ease(t, 0.42, 1.67, 0.21, 0.9),
            Self::DefaultSpatial => lucid_default_spatial_curve(t),
            Self::Effects => cubic_bezier_ease(t, 0.31, 0.94, 0.34, 1.0),
            Self::EmphasizedDecel => cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0),
        }
    }
}

/// Damped squash-and-stretch spring matching Lucid `Jelly.qml` on `IconButton`.
#[derive(Clone, Copy, Debug)]
pub struct JellySpring {
    pub stretch: f32,
    velocity: f32,
    frequency: f32,
    damping: f32,
    active: bool,
}

impl Default for JellySpring {
    fn default() -> Self {
        Self::new(6.5, 0.22)
    }
}

impl JellySpring {
    pub fn new(frequency: f32, damping: f32) -> Self {
        Self {
            stretch: 0.0,
            velocity: 0.0,
            frequency,
            damping,
            active: false,
        }
    }

    pub fn kick(&mut self, amp: f32, gain: f32, time_scale: f32) {
        let a = (amp * gain).clamp(-0.25, 0.25);
        if a.abs() < 1e-6 || time_scale <= 0.0 {
            return;
        }
        let w = std::f32::consts::TAU * self.frequency;
        let x = self.stretch;
        let before = (x * x + (self.velocity / w) * (self.velocity / w)).sqrt();
        let mut v = self.velocity + a * w;
        let most = before.max(a.abs());
        let after = (x * x + (v / w) * (v / w)).sqrt();
        if after > most {
            let keep = (most * most - x * x).max(0.0).sqrt() * w;
            v = if v >= 0.0 { keep } else { -keep };
        }
        self.velocity = v;
        self.active = true;
    }

    pub fn rest(&mut self) {
        self.stretch = 0.0;
        self.velocity = 0.0;
        self.active = false;
    }

    pub fn advance(&mut self, dt: f32, time_scale: f32) -> bool {
        if !self.active || !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let w = std::f32::consts::TAU * self.frequency;
        let c = 2.0 * self.damping * w;
        let scaled_dt = dt.min(0.05) / time_scale.max(0.05);
        let steps = (scaled_dt / 0.004).ceil().max(1.0) as usize;
        let h = scaled_dt / steps as f32;
        let mut x = self.stretch;
        let mut v = self.velocity;
        for _ in 0..steps {
            v += (-w * w * x - c * v) * h;
            x += v * h;
        }
        if x.abs() < 0.0003 && v.abs() < 0.006 * w {
            self.rest();
        } else {
            self.stretch = x;
            self.velocity = v;
        }
        true
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

fn jelly_gain(look: &LookConfig, reduced: bool) -> f32 {
    if reduced || !look.jelly_motion || look.motion_scale <= 0.0 {
        0.0
    } else {
        look.jelly_amount.clamp(0.0, 2.0)
    }
}

/// Per-button animation matching Lucid `IconButton.qml` + `StateLayer.qml` + `Jelly.qml`.
#[derive(Clone, Copy, Debug)]
pub struct IconButtonAnim {
    pub fill: f32,
    pub tint_t: f32,
    pub hover_t: f32,
    pub press_t: f32,
    pub radius_t: f32,
    pub icon_scale: f32,
    pub jelly_stretch: f32,
    fill_tween: DialogTween,
    tint_tween: DialogTween,
    hover_tween: DialogTween,
    press_tween: DialogTween,
    radius_tween: DialogTween,
    scale_tween: DialogTween,
    jelly: JellySpring,
    was_pressed: bool,
}

impl IconButtonAnim {
    pub fn new(fill: f32, active: bool) -> Self {
        let tint = if active { 1.0 } else { 0.0 };
        Self {
            fill,
            tint_t: tint,
            hover_t: 0.0,
            press_t: 0.0,
            radius_t: 0.0,
            icon_scale: 1.0,
            jelly_stretch: 0.0,
            fill_tween: DialogTween::new(fill),
            tint_tween: DialogTween::new(tint),
            hover_tween: DialogTween::new(0.0),
            press_tween: DialogTween::new(0.0),
            radius_tween: DialogTween::new(0.0),
            scale_tween: DialogTween::new(1.0),
            jelly: JellySpring::default(),
            was_pressed: false,
        }
    }

    pub fn sync(
        &mut self,
        active: bool,
        target_fill: f32,
        hovered: bool,
        pressed: bool,
        look: &LookConfig,
        reduced: bool,
    ) {
        let dur_fast_fx = if reduced {
            0.0
        } else {
            look.ms(150.0) / 1000.0
        };
        let dur_fx = if reduced {
            0.0
        } else {
            look.ms(200.0) / 1000.0
        };
        let dur_spatial = if reduced {
            0.0
        } else {
            look.ms(350.0) / 1000.0
        };
        let gain = jelly_gain(look, reduced);
        let time_scale = (look.motion_scale * bwliss_shell::look::MOTION_BASELINE).max(0.0);
        if pressed != self.was_pressed {
            if gain > 0.0 {
                self.jelly
                    .kick(if pressed { -0.12 } else { 0.09 }, gain, time_scale);
            } else {
                self.jelly.rest();
            }
            self.was_pressed = pressed;
        } else if gain <= 0.0 {
            self.jelly.rest();
        }
        self.fill_tween
            .retarget(target_fill.clamp(0.0, 1.0), dur_fx, DialogCurve::Effects);
        self.tint_tween.retarget(
            if active { 1.0 } else { 0.0 },
            dur_fast_fx,
            DialogCurve::Effects,
        );
        self.hover_tween.retarget(
            if hovered { 1.0 } else { 0.0 },
            dur_fast_fx,
            DialogCurve::Effects,
        );
        self.press_tween.retarget(
            if pressed { 1.0 } else { 0.0 },
            dur_fast_fx,
            DialogCurve::Effects,
        );
        self.radius_tween.retarget(
            if pressed { 1.0 } else { 0.0 },
            dur_spatial,
            DialogCurve::DefaultSpatial,
        );
        self.scale_tween.retarget(
            if pressed { 0.92 } else { 1.0 },
            dur_spatial,
            DialogCurve::FastSpatial,
        );
        self.sync_values();
    }

    pub fn advance(&mut self, dt: f32, time_scale: f32) -> bool {
        let changed = self.fill_tween.advance(dt)
            | self.tint_tween.advance(dt)
            | self.hover_tween.advance(dt)
            | self.press_tween.advance(dt)
            | self.radius_tween.advance(dt)
            | self.scale_tween.advance(dt)
            | self.jelly.advance(dt, time_scale);
        self.sync_values();
        changed
    }

    pub fn is_animating(&self) -> bool {
        self.fill_tween.active
            || self.tint_tween.active
            || self.hover_tween.active
            || self.press_tween.active
            || self.radius_tween.active
            || self.scale_tween.active
            || self.jelly.is_active()
    }

    fn sync_values(&mut self) {
        self.fill = self.fill_tween.value.clamp(0.0, 1.0);
        self.tint_t = self.tint_tween.value.clamp(0.0, 1.0);
        self.hover_t = self.hover_tween.value.clamp(0.0, 1.0);
        self.press_t = self.press_tween.value.clamp(0.0, 1.0);
        self.radius_t = self.radius_tween.value;
        self.icon_scale = self.scale_tween.value.max(0.5);
        self.jelly_stretch = self.jelly.stretch;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DialogTween {
    value: f32,
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
    curve: DialogCurve,
    active: bool,
}

impl DialogTween {
    fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            elapsed: 0.0,
            duration: 0.0,
            curve: DialogCurve::OutCubic,
            active: false,
        }
    }

    fn retarget(&mut self, to: f32, duration: f32, curve: DialogCurve) {
        if (self.to - to).abs() < 1e-5 && (self.active || (self.value - to).abs() < 1e-5) {
            return;
        }
        self.curve = curve;
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = duration.max(0.0);
        if self.duration <= 1e-5 {
            self.value = to;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    fn advance(&mut self, dt: f32) -> bool {
        if !self.active || !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        self.elapsed += dt;
        if self.elapsed >= self.duration {
            self.value = self.to;
            self.active = false;
            return true;
        }
        let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
        self.value = self.from + (self.to - self.from) * self.curve.ease(t);
        true
    }
}

/// Paint-relevant snapshot of one settled track, captured so a track or
/// player change can animate out of it (cover crossfade, text slide/fade,
/// palette wash, progress travel) instead of snapping to the new state.
#[derive(Clone, Debug)]
pub struct TrackSnapshot {
    pub title: String,
    pub artist: String,
    pub player: String,
    pub art: Option<Arc<IconAsset>>,
    /// Cover-derived palette in effect for this track (`None` = shell theme).
    pub palette: Option<ThemePalette>,
    pub seed: Option<[u8; 3]>,
    pub playing: bool,
    pub fraction: f32,
    pub position_ms: u64,
    pub length_ms: u64,
}

/// One in-flight track-change transition as paint sees it: eased progress
/// `t` (0 = outgoing track, 1 = incoming track) plus the outgoing snapshot.
#[derive(Clone, Debug)]
pub struct TrackTransitionView {
    pub t: f32,
    pub from: TrackSnapshot,
}

/// Animated slider wave, thumb height, play-pill morph, icon buttons and slider hover matching `Mpris.qml`.
#[derive(Clone, Debug)]
pub struct MediaDialogAnim {
    pub wave_amp: f32,
    pub handle_h: f32,
    pub play_scale: f32,
    pub play_radius_t: f32,
    pub shuffle: IconButtonAnim,
    pub repeat: IconButtonAnim,
    pub previous: IconButtonAnim,
    pub next: IconButtonAnim,
    pub close: IconButtonAnim,
    pub back: IconButtonAnim,
    pub lyrics: IconButtonAnim,
    pub queue: IconButtonAnim,
    pub volume_mute: IconButtonAnim,
    pub cover_hover_t: f32,
    pub volume_hot_t: f32,
    pub volume_press_t: f32,
    pub volume_display: f32,
    pub volume_display_ready: bool,
    pub len_hover_t: f32,
    pub wave_hover_t: f32,
    pub wave_drag_t: f32,
    pub seek_progress: f32,
    pub seek_progress_ready: bool,
    /// In-flight track/player change transition, if any.
    pub track: Option<TrackTransitionView>,
    pub lyrics_scroll: f32,
    lyrics_scroll_spring: glint::motion::Spring,
    lyrics_scroll_initialized: bool,
    wave_tween: DialogTween,
    handle_tween: DialogTween,
    scale_tween: DialogTween,
    radius_tween: DialogTween,
    cover_hover_tween: DialogTween,
    volume_hot_tween: DialogTween,
    volume_press_tween: DialogTween,
    volume_tween: DialogTween,
    len_hover_tween: DialogTween,
    wave_hover_tween: DialogTween,
    wave_drag_tween: DialogTween,
    seek_tween: DialogTween,
    track_tween: DialogTween,
    motion_time_scale: f32,
}

fn lyrics_scroll_spring(target: f32) -> glint::motion::Spring {
    glint::motion::Spring::new(
        target,
        glint::motion::SpringSpec {
            damping: 1.0,
            stiffness: 320.0,
        },
    )
}

impl MediaDialogAnim {
    pub fn new(playing: bool) -> Self {
        let amp = if playing { 3.5 } else { 0.0 };
        Self {
            wave_amp: amp,
            handle_h: 14.0,
            play_scale: 1.0,
            play_radius_t: 0.0,
            shuffle: IconButtonAnim::new(0.0, false),
            repeat: IconButtonAnim::new(0.0, false),
            previous: IconButtonAnim::new(1.0, false),
            next: IconButtonAnim::new(1.0, false),
            close: IconButtonAnim::new(0.0, false),
            back: IconButtonAnim::new(0.0, false),
            lyrics: IconButtonAnim::new(0.0, false),
            queue: IconButtonAnim::new(0.0, false),
            volume_mute: IconButtonAnim::new(0.0, false),
            cover_hover_t: 0.0,
            volume_hot_t: 0.0,
            volume_press_t: 0.0,
            volume_display: 0.0,
            volume_display_ready: false,
            len_hover_t: 0.0,
            wave_hover_t: 0.0,
            wave_drag_t: 0.0,
            seek_progress: 0.0,
            seek_progress_ready: false,
            track: None,
            lyrics_scroll: 0.0,
            lyrics_scroll_spring: lyrics_scroll_spring(0.0),
            lyrics_scroll_initialized: false,
            wave_tween: DialogTween::new(amp),
            handle_tween: DialogTween::new(14.0),
            scale_tween: DialogTween::new(1.0),
            radius_tween: DialogTween::new(0.0),
            cover_hover_tween: DialogTween::new(0.0),
            volume_hot_tween: DialogTween::new(0.0),
            volume_press_tween: DialogTween::new(0.0),
            volume_tween: DialogTween::new(0.0),
            len_hover_tween: DialogTween::new(0.0),
            wave_hover_tween: DialogTween::new(0.0),
            wave_drag_tween: DialogTween::new(0.0),
            seek_tween: DialogTween::new(0.0),
            track_tween: DialogTween::new(0.0),
            motion_time_scale: bwliss_shell::look::MOTION_BASELINE,
        }
    }

    pub fn is_seeking(&self) -> bool {
        self.seek_tween.active
    }

    /// Starts the crossfade/slide/wash into a new track or player from the
    /// outgoing settled snapshot. Reduced motion (or a missing snapshot)
    /// snaps instantly, matching every other dialog tween.
    pub fn begin_track_transition(
        &mut self,
        from: TrackSnapshot,
        look: &LookConfig,
        reduced: bool,
    ) {
        if reduced {
            self.track = None;
            self.track_tween = DialogTween::new(1.0);
            return;
        }
        self.track_tween = DialogTween::new(0.0);
        self.track_tween.retarget(
            1.0,
            (look.ms(420.0) / 1000.0).max(0.05),
            DialogCurve::EmphasizedDecel,
        );
        self.track = Some(TrackTransitionView { t: 0.0, from });
    }

    pub fn track_transition_active(&self) -> bool {
        self.track.is_some()
    }

    pub fn sync(
        &mut self,
        playing: bool,
        seek_hot: bool,
        play_hover: bool,
        play_pressed: bool,
        look: &LookConfig,
        reduced: bool,
    ) {
        self.motion_time_scale = (look.motion_scale * bwliss_shell::look::MOTION_BASELINE).max(0.0);
        let dur_amp = if reduced {
            0.0
        } else {
            look.bar_ms(280.0) / 1000.0
        };
        let dur_handle = if reduced {
            0.0
        } else {
            look.bar_ms(180.0) / 1000.0
        };
        let dur_play = if reduced {
            0.0
        } else {
            look.ms(350.0) / 1000.0
        };
        let target_amp = if !playing {
            0.0
        } else if seek_hot {
            4.5
        } else {
            3.5
        };
        let target_handle = if seek_hot { 18.0 } else { 14.0 };
        let target_scale = if play_pressed {
            0.96
        } else if play_hover {
            1.05
        } else {
            1.0
        };
        let target_radius = if play_pressed { 1.0 } else { 0.0 };
        self.wave_tween
            .retarget(target_amp, dur_amp, DialogCurve::OutCubic);
        self.handle_tween
            .retarget(target_handle, dur_handle, DialogCurve::OutBack);
        self.scale_tween
            .retarget(target_scale, dur_play, DialogCurve::FastSpatial);
        self.radius_tween
            .retarget(target_radius, dur_play, DialogCurve::DefaultSpatial);
        self.sync_values();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_controls(
        &mut self,
        controls: &MediaControls,
        hover: Option<MediaDialogAction>,
        pressed: Option<MediaDialogAction>,
        hover_extra: Option<MediaDialogExtraAction>,
        pressed_extra: Option<MediaDialogExtraAction>,
        scrubbing: bool,
        target_progress: Option<(f32, bool)>,
        look: &LookConfig,
        reduced: bool,
    ) {
        self.motion_time_scale = (look.motion_scale * bwliss_shell::look::MOTION_BASELINE).max(0.0);
        let shuffle_on = controls.shuffle == Some(true);
        let shuffle_able = controls.can_set_shuffle();
        self.shuffle.sync(
            shuffle_on,
            if shuffle_on { 1.0 } else { 0.0 },
            shuffle_able && hover == Some(MediaDialogAction::Shuffle),
            shuffle_able && pressed == Some(MediaDialogAction::Shuffle),
            look,
            reduced,
        );
        let repeat_on = controls.loop_status.is_some_and(|s| s != LoopStatus::None);
        let repeat_able = controls.can_set_loop();
        self.repeat.sync(
            repeat_on,
            if repeat_on { 1.0 } else { 0.0 },
            repeat_able && hover == Some(MediaDialogAction::Repeat),
            repeat_able && pressed == Some(MediaDialogAction::Repeat),
            look,
            reduced,
        );
        let prev_able = controls.can_go_previous_now();
        self.previous.sync(
            false,
            1.0,
            prev_able && hover == Some(MediaDialogAction::Previous),
            prev_able && pressed == Some(MediaDialogAction::Previous),
            look,
            reduced,
        );
        let next_able = controls.can_go_next_now();
        self.next.sync(
            false,
            1.0,
            next_able && hover == Some(MediaDialogAction::Next),
            next_able && pressed == Some(MediaDialogAction::Next),
            look,
            reduced,
        );
        self.close.sync(
            false,
            0.0,
            hover == Some(MediaDialogAction::Close),
            pressed == Some(MediaDialogAction::Close),
            look,
            reduced,
        );
        self.back.sync(
            false,
            0.0,
            hover_extra == Some(MediaDialogExtraAction::Back),
            pressed_extra == Some(MediaDialogExtraAction::Back),
            look,
            reduced,
        );
        self.lyrics.sync(
            false,
            0.0,
            hover_extra == Some(MediaDialogExtraAction::OpenLyrics),
            pressed_extra == Some(MediaDialogExtraAction::OpenLyrics),
            look,
            reduced,
        );
        self.queue.sync(
            false,
            0.0,
            hover_extra == Some(MediaDialogExtraAction::OpenQueue),
            pressed_extra == Some(MediaDialogExtraAction::OpenQueue),
            look,
            reduced,
        );
        let vol_able = controls.can_set_volume();
        let vol_hot = vol_able
            && (hover == Some(MediaDialogAction::VolumeSlider)
                || pressed == Some(MediaDialogAction::VolumeSlider));
        let vol_press = vol_able && pressed == Some(MediaDialogAction::VolumeSlider);
        let mute_hot = vol_able && hover == Some(MediaDialogAction::VolumeMute);
        let mute_press = vol_able && pressed == Some(MediaDialogAction::VolumeMute);
        self.volume_mute.sync(
            vol_hot || mute_hot,
            0.0,
            mute_hot,
            mute_press,
            look,
            reduced,
        );
        let dur_quick = if reduced {
            0.0
        } else {
            look.ms(120.0) / 1000.0
        };
        let dur_fast_fx = if reduced {
            0.0
        } else {
            look.ms(150.0) / 1000.0
        };
        let dur_cover = if reduced {
            0.0
        } else {
            look.bar_ms(150.0) / 1000.0
        };
        self.cover_hover_tween.retarget(
            if hover == Some(MediaDialogAction::Cover) {
                1.0
            } else {
                0.0
            },
            dur_cover,
            DialogCurve::OutCubic,
        );
        self.volume_hot_tween.retarget(
            if vol_hot { 1.0 } else { 0.0 },
            dur_quick,
            DialogCurve::FastSpatial,
        );
        self.volume_press_tween.retarget(
            if vol_press { 1.0 } else { 0.0 },
            dur_fast_fx,
            DialogCurve::Effects,
        );
        if let Some(vol) = controls.volume {
            let target = vol.clamp(0.0, 1.0) as f32;
            if !self.volume_display_ready || vol_press || reduced {
                self.volume_tween = DialogTween::new(target);
                self.volume_display_ready = true;
            } else {
                self.volume_tween
                    .retarget(target, look.ms(200.0) / 1000.0, DialogCurve::OutCubic);
            }
        } else {
            self.volume_display_ready = false;
        }
        self.len_hover_tween.retarget(
            if hover == Some(MediaDialogAction::ToggleRemaining) {
                1.0
            } else {
                0.0
            },
            dur_fast_fx,
            DialogCurve::Effects,
        );
        self.wave_hover_tween.retarget(
            if hover == Some(MediaDialogAction::Seek) || scrubbing {
                1.0
            } else {
                0.0
            },
            dur_quick,
            DialogCurve::OutCubic,
        );
        self.wave_drag_tween.retarget(
            if scrubbing { 1.0 } else { 0.0 },
            if reduced {
                0.0
            } else {
                look.ms(110.0) / 1000.0
            },
            DialogCurve::OutCubic,
        );
        if let Some((fraction, glide)) = target_progress {
            let clamped = fraction.clamp(0.0, 1.0);
            if !self.seek_progress_ready || scrubbing || reduced || !glide {
                self.seek_tween = DialogTween::new(clamped);
                self.seek_progress_ready = true;
            } else {
                self.seek_tween.retarget(
                    clamped,
                    look.bar_ms(280.0) / 1000.0,
                    DialogCurve::EmphasizedDecel,
                );
            }
        } else {
            self.seek_progress_ready = false;
        }
        self.sync_values();
    }

    pub fn sync_lyrics_scroll(&mut self, target: f32, reduced: bool, look: &LookConfig) {
        if !target.is_finite() {
            return;
        }
        if !self.lyrics_scroll_initialized {
            self.lyrics_scroll_spring = lyrics_scroll_spring(target);
            self.lyrics_scroll_initialized = true;
            self.lyrics_scroll = target;
            return;
        }
        if reduced || look.motion_scale <= 0.0 {
            self.lyrics_scroll_spring.retarget(target);
            self.lyrics_scroll_spring.snap();
            self.lyrics_scroll = target;
            return;
        }
        self.lyrics_scroll_spring.retarget(target);
        self.lyrics_scroll = self.lyrics_scroll_spring.value;
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        let ts = self.motion_time_scale;
        let scroll_active =
            self.lyrics_scroll_initialized && !self.lyrics_scroll_spring.is_settled();
        let mut scroll_changed = false;
        if scroll_active {
            let scaled = dt * ts.max(0.0);
            if scaled > 0.0 {
                self.lyrics_scroll_spring.step(scaled);
                scroll_changed = true;
            }
        }
        let changed = self.wave_tween.advance(dt)
            | self.handle_tween.advance(dt)
            | self.scale_tween.advance(dt)
            | self.radius_tween.advance(dt)
            | self.shuffle.advance(dt, ts)
            | self.repeat.advance(dt, ts)
            | self.previous.advance(dt, ts)
            | self.next.advance(dt, ts)
            | self.close.advance(dt, ts)
            | self.back.advance(dt, ts)
            | self.lyrics.advance(dt, ts)
            | self.queue.advance(dt, ts)
            | self.volume_mute.advance(dt, ts)
            | self.cover_hover_tween.advance(dt)
            | self.volume_hot_tween.advance(dt)
            | self.volume_press_tween.advance(dt)
            | self.volume_tween.advance(dt)
            | self.len_hover_tween.advance(dt)
            | self.wave_hover_tween.advance(dt)
            | self.wave_drag_tween.advance(dt)
            | self.seek_tween.advance(dt)
            | self.track_tween.advance(dt)
            | scroll_changed;
        self.sync_values();
        if self.track.is_some() && !self.track_tween.active {
            self.track = None;
        }
        changed
    }

    pub fn is_animating(&self) -> bool {
        self.wave_tween.active
            || self.handle_tween.active
            || self.scale_tween.active
            || self.radius_tween.active
            || self.shuffle.is_animating()
            || self.repeat.is_animating()
            || self.previous.is_animating()
            || self.next.is_animating()
            || self.close.is_animating()
            || self.back.is_animating()
            || self.lyrics.is_animating()
            || self.queue.is_animating()
            || self.volume_mute.is_animating()
            || self.cover_hover_tween.active
            || self.volume_hot_tween.active
            || self.volume_press_tween.active
            || self.volume_tween.active
            || self.len_hover_tween.active
            || self.wave_hover_tween.active
            || self.wave_drag_tween.active
            || self.seek_tween.active
            || self.track_tween.active
            || (self.lyrics_scroll_initialized && !self.lyrics_scroll_spring.is_settled())
    }

    fn sync_values(&mut self) {
        self.wave_amp = self.wave_tween.value.max(0.0);
        self.handle_h = self.handle_tween.value.max(8.0);
        self.play_scale = self.scale_tween.value.max(0.5);
        self.play_radius_t = self.radius_tween.value;
        self.cover_hover_t = self.cover_hover_tween.value.clamp(0.0, 1.0);
        self.volume_hot_t = self.volume_hot_tween.value.clamp(0.0, 1.0);
        self.volume_press_t = self.volume_press_tween.value.clamp(0.0, 1.0);
        self.volume_display = self.volume_tween.value.clamp(0.0, 1.0);
        self.len_hover_t = self.len_hover_tween.value.clamp(0.0, 1.0);
        self.wave_hover_t = self.wave_hover_tween.value.clamp(0.0, 1.0);
        self.wave_drag_t = self.wave_drag_tween.value.clamp(0.0, 1.0);
        self.seek_progress = self.seek_tween.value.clamp(0.0, 1.0);
        if self.lyrics_scroll_initialized {
            self.lyrics_scroll = self.lyrics_scroll_spring.value;
        }
        if let Some(track) = self.track.as_mut() {
            track.t = self.track_tween.value.clamp(0.0, 1.0);
        }
    }
}

/// State painted by one media dialog frame. The Wayland shell owns the live
/// interaction fields; everything else comes from the existing status/cover
/// pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPanelStyle {
    Side,
    Backdrop,
    Cover,
    Vinyl,
    Mini,
}

impl MediaPanelStyle {
    pub fn from_preference(value: &str) -> Self {
        match value {
            "backdrop" => Self::Backdrop,
            "cover" => Self::Cover,
            "vinyl" => Self::Vinyl,
            "mini" => Self::Mini,
            _ => Self::Side,
        }
    }
    pub fn hero(self) -> bool {
        matches!(self, Self::Cover | Self::Vinyl)
    }
}

#[derive(Clone, Debug)]
pub struct MediaDialogModel {
    pub wave_phase: f32,
    pub record_angle: f32,
    pub wave_amp: f32,
    pub handle_h: f32,
    pub play_scale: f32,
    pub play_radius_t: f32,
    pub screen_w: f32,
    pub screen_h: f32,
    /// Screen-space rect of the media pill in the bar, when visible.
    pub anchor: Option<Rect>,
    pub media: Option<MediaStatus>,
    pub art: Option<Arc<IconAsset>>,
    pub art_palette: Option<ThemePalette>,
    /// In-flight track/player change transition (cover/text/palette/
    /// progress crossfade), when the shell is animating into `media`.
    pub track_transition: Option<TrackTransitionView>,
    /// `mediaPanelStyle == "backdrop"`: blurred cover behind the panel.
    pub panel_style_backdrop: bool,
    pub panel_style: MediaPanelStyle,
    /// Show the Lucid viz strip between header and progress.
    pub show_viz_strip: bool,
    pub hover: Option<MediaDialogAction>,
    pub pressed: Option<MediaDialogAction>,
}

impl MediaDialogModel {
    pub fn new(
        screen_w: f32,
        screen_h: f32,
        anchor: Option<Rect>,
        media: Option<MediaStatus>,
        art: Option<Arc<IconAsset>>,
    ) -> Self {
        let playing = media
            .as_ref()
            .is_some_and(|item| item.status == PlaybackState::Playing);
        Self {
            panel_style_backdrop: false,
            panel_style: MediaPanelStyle::Side,
            show_viz_strip: false,
            wave_phase: 0.0,
            record_angle: 0.0,
            wave_amp: if playing { 3.5 } else { 0.0 },
            handle_h: 14.0,
            play_scale: 1.0,
            play_radius_t: 0.0,
            screen_w,
            screen_h,
            anchor,
            media,
            art,
            art_palette: None,
            track_transition: None,
            hover: None,
            pressed: None,
        }
    }
}

/// Extra pages offered by the dialog. Existing callers stay on the player page.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaDialogPage {
    #[default]
    Player,
    Lyrics,
    Queue,
    Equalizer,
}

impl MediaDialogPage {
    pub const ALL: [Self; 4] = [Self::Player, Self::Lyrics, Self::Queue, Self::Equalizer];

    pub const fn index(self) -> usize {
        match self {
            Self::Player => 0,
            Self::Lyrics => 1,
            Self::Queue => 2,
            Self::Equalizer => 3,
        }
    }
}

/// Additive dialog state (lyrics page, player switcher + queue, live
/// visualiser, wheel feedback, MPRIS controls and motion state).
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct MediaDialogExtras {
    pub page: MediaDialogPage,
    pub lyrics: Option<LyricsState>,
    /// True while lyrics are being fetched off-thread for the current track.
    pub lyrics_loading: bool,
    /// Elapsed loading-indicator time in `glint::loading::STEP_MS` steps.
    pub lyrics_loading_t: f32,
    /// Auto-hiding lyrics scrollbar opacity `0..=1`.
    pub lyrics_scrollbar_alpha: f32,
    /// Hover grow blend `0..=1` for the lyrics scrollbar.
    pub lyrics_scrollbar_hover_t: f32,
    /// Drag blend `0..=1` (eases thumb from accent to white).
    pub lyrics_scrollbar_drag_t: f32,
    /// Manual scroll offset for unsynced/plain lyrics (in lines).
    pub lyrics_scroll_lines: usize,
    pub lyrics_scroll_px: Option<f32>,
    pub players: Vec<PlayerSummary>,
    /// Pinned player instance/name; `None` follows the active player.
    pub active_player: Option<String>,
    pub queue: Option<QueueModel>,
    pub visualizer: Option<Arc<VisualizerFrame>>,
    /// Transient wheel feedback shown on the player page (0..=100).
    pub volume_percent: Option<u8>,
    pub seek_preview_ms: Option<u64>,
    /// Pointer x while hovering the waveform slider (for hover timestamp pill).
    pub wave_hover_x: Option<f32>,
    /// Hover highlight progress `0..=1` for the cava visualiser strip.
    pub viz_hover_t: f32,
    /// Per-line eased active weight `0..=1` so dismissed lyrics fade smoothly
    /// from bright white to dimmed instead of snapping.
    pub lyrics_line_active_t: std::collections::HashMap<usize, f32>,
    /// Equalizer bottom-sheet slide progress `0..=1` (`0` hidden, `1` open).
    pub eq_sheet_t: f32,
    pub hover_extra: Option<MediaDialogExtraAction>,
    pub pressed_extra: Option<MediaDialogExtraAction>,
    /// Current 10-band equalizer state (synced with EasyEffects).
    pub eq: status::equalizer::EqState,
    /// Animated display values for the 10 EQ bands (`-12..=+12 dB`).
    pub eq_display_bands: [f32; status::equalizer::EQ_BANDS],
    /// Animated display value for the EQ preamp/output gain.
    pub eq_display_preamp: f32,
    /// Animated hover/drag glow blends for each EQ band (`0..=1`).
    pub eq_band_hover_t: [f32; status::equalizer::EQ_BANDS],
    pub eq_band_drag_t: [f32; status::equalizer::EQ_BANDS],
    /// Animated preamp hover/drag glow blends (`0..=1`).
    pub eq_preamp_hover_t: f32,
    pub eq_preamp_drag_t: f32,
    /// Animated enabled-switch blend (`0..=1`).
    pub eq_enabled_t: f32,
    /// Index of the band currently being dragged, if any.
    pub eq_dragging_band: Option<usize>,
    /// Whether the preamp slider is currently being dragged.
    pub eq_dragging_preamp: bool,
    /// Animated intro reveal progress for the EQ page (`0..=1`).
    pub eq_intro_t: f32,
    /// In-flight press ripple (hit, press point relative to the parent
    /// rect, tween), baked into paint at the parent element.
    pub ripple: Option<(MediaRippleHit, (f32, f32), glint::widgets::RippleTween)>,
    pub controls: MediaControls,
    pub show_remaining: bool,
    pub title_marquee_segment: f32,
    pub title_marquee_offset: f32,
    pub artist_marquee_segment: f32,
    pub artist_marquee_offset: f32,
    pub live_dot_alpha: f32,
    pub anim: Option<MediaDialogAnim>,
}

impl Default for MediaDialogExtras {
    fn default() -> Self {
        Self {
            page: MediaDialogPage::Player,
            lyrics: None,
            lyrics_loading: false,
            lyrics_loading_t: 0.0,
            lyrics_scrollbar_alpha: 0.0,
            lyrics_scrollbar_hover_t: 0.0,
            lyrics_scrollbar_drag_t: 0.0,
            lyrics_scroll_lines: 0,
            lyrics_scroll_px: None,
            players: Vec::new(),
            active_player: None,
            queue: None,
            visualizer: None,
            volume_percent: None,
            seek_preview_ms: None,
            wave_hover_x: None,
            viz_hover_t: 0.0,
            lyrics_line_active_t: std::collections::HashMap::new(),
            eq_sheet_t: 0.0,
            hover_extra: None,
            pressed_extra: None,
            eq: status::equalizer::EqState::default(),
            eq_display_bands: [0.0; status::equalizer::EQ_BANDS],
            eq_display_preamp: 0.0,
            eq_band_hover_t: [0.0; status::equalizer::EQ_BANDS],
            eq_band_drag_t: [0.0; status::equalizer::EQ_BANDS],
            eq_preamp_hover_t: 0.0,
            eq_preamp_drag_t: 0.0,
            eq_enabled_t: 1.0,
            eq_dragging_band: None,
            eq_dragging_preamp: false,
            eq_intro_t: 1.0,
            ripple: None,
            controls: MediaControls::pending(),
            show_remaining: false,
            title_marquee_segment: 0.0,
            title_marquee_offset: 0.0,
            artist_marquee_segment: 0.0,
            artist_marquee_offset: 0.0,
            live_dot_alpha: 1.0,
            anim: None,
        }
    }
}

#[allow(dead_code)]
impl MediaDialogExtras {
    /// Starts (or restarts) a press ripple for `hit` at `local` (press
    /// point relative to the parent rect). Reduced motion suppresses it.
    pub fn start_ripple(
        &mut self,
        hit: MediaRippleHit,
        local: (f32, f32),
        reduced: bool,
        scale: f32,
    ) {
        self.ripple = hit.start(local, reduced, scale);
    }

    pub fn ripple_active(&self) -> bool {
        self.ripple
            .as_ref()
            .is_some_and(|(_, _, tween)| tween.is_active())
    }

    /// Advances the ripple tween by a wall-clock delta (the media dialog
    /// has no frame tick; the render loop drives this). Returns true while
    /// the ripple is (or was) active so the caller keeps repainting.
    pub fn advance_ripple(&mut self, dt: f32, reduced: bool) -> bool {
        let mut finished = false;
        let mut active = false;
        if let Some((_, _, tween)) = &mut self.ripple {
            if reduced {
                tween.snap();
            } else {
                active = tween.advance(dt);
            }
            finished = !tween.is_active();
        }
        if finished {
            self.ripple = None;
        }
        active
    }

    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_page(mut self, page: MediaDialogPage) -> Self {
        self.page = page;
        self
    }

    pub fn with_lyrics(mut self, lyrics: LyricsState) -> Self {
        self.lyrics = Some(lyrics);
        self
    }

    pub fn with_players(mut self, players: Vec<PlayerSummary>) -> Self {
        self.players = players;
        self
    }

    pub fn with_queue(mut self, queue: QueueModel) -> Self {
        self.queue = Some(queue);
        self
    }

    pub fn with_controls(mut self, controls: MediaControls) -> Self {
        self.controls = controls;
        self
    }

    pub fn with_show_remaining(mut self, show_remaining: bool) -> Self {
        self.show_remaining = show_remaining;
        self
    }

    /// Captures the current shared visualiser frame (consumer handle stays
    /// owned by status::shared_visualizer()).
    #[allow(dead_code)]
    pub fn with_shared_visualizer(mut self, shared: &SharedVisualizer) -> Self {
        self.visualizer = Some(shared.snapshot());
        self
    }

    pub fn active_player_index(&self) -> Option<usize> {
        status::select_active_player(&self.players, self.active_player.as_deref())
    }

    #[allow(dead_code)]
    pub fn update_lyrics_position(&mut self, position_ms: u64) -> bool {
        match self.lyrics.as_mut() {
            Some(state) => state.update(position_ms),
            None => false,
        }
    }
}

impl MediaDialogModel {
    /// Scene hook equivalent to [`media_dialog_scene_with_extras`], kept on
    /// the model without changing its existing struct fields.
    #[allow(dead_code)]
    pub fn scene_with_extras(
        &self,
        theme: &ThemePalette,
        look: &LookConfig,
        extras: &MediaDialogExtras,
    ) -> Scene {
        media_dialog_scene_with_extras(self, theme, look, extras)
    }
}

/// Extra hit targets for the additive pages; `MediaDialogAction` is kept
/// unchanged so existing wayland matches stay exhaustive.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaDialogExtraAction {
    None,
    Back,
    OpenLyrics,
    OpenQueue,
    OpenEqualizer,
    SeekLyricMs(u64),
    SelectPlayer(usize),
    SelectQueueEntry(usize),
    CyclePlayer,
    EqToggleEnabled,
    EqReset,
    EqOpenEasyEffects,
    EqBand(usize),
    EqPreset(usize),
    EqPreamp,
}
