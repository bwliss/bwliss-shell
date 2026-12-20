// SPDX-License-Identifier: LicenseRef-Unknown

//! Model, animation and action types for the media dialog.

use super::*;

/// Actions that can be hit in the dialog. `Outside` is the modal barrier that
/// dismisses the dialog; `Noop` is the panel background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaDialogAction {
    Seek,
    Previous,
    PlayPause,
    Next,
    Close,
    Outside,
    Noop,
}

impl MediaDialogAction {
    pub fn is_control(self) -> bool {
        matches!(
            self,
            Self::Previous | Self::PlayPause | Self::Next | Self::Close | Self::Seek
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub enum DialogCurve {
    OutCubic,
    OutBack,
    FastSpatial,
    DefaultSpatial,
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
        }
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

/// Animated slider wave, thumb height, and play-pill morph matching `Mpris.qml`.
#[derive(Clone, Copy, Debug)]
pub struct MediaDialogAnim {
    pub wave_amp: f32,
    pub handle_h: f32,
    pub play_scale: f32,
    pub play_radius_t: f32,
    wave_tween: DialogTween,
    handle_tween: DialogTween,
    scale_tween: DialogTween,
    radius_tween: DialogTween,
}

impl MediaDialogAnim {
    pub fn new(playing: bool) -> Self {
        let amp = if playing { 3.5 } else { 0.0 };
        Self {
            wave_amp: amp,
            handle_h: 14.0,
            play_scale: 1.0,
            play_radius_t: 0.0,
            wave_tween: DialogTween::new(amp),
            handle_tween: DialogTween::new(14.0),
            scale_tween: DialogTween::new(1.0),
            radius_tween: DialogTween::new(0.0),
        }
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

    pub fn advance(&mut self, dt: f32) -> bool {
        let changed = self.wave_tween.advance(dt)
            | self.handle_tween.advance(dt)
            | self.scale_tween.advance(dt)
            | self.radius_tween.advance(dt);
        self.sync_values();
        changed
    }

    pub fn is_animating(&self) -> bool {
        self.wave_tween.active
            || self.handle_tween.active
            || self.scale_tween.active
            || self.radius_tween.active
    }

    fn sync_values(&mut self) {
        self.wave_amp = self.wave_tween.value.max(0.0);
        self.handle_h = self.handle_tween.value.max(8.0);
        self.play_scale = self.scale_tween.value.max(0.5);
        self.play_radius_t = self.radius_tween.value;
    }
}

/// State painted by one media dialog frame. The Wayland shell owns the live
/// interaction fields; everything else comes from the existing status/cover
/// pipeline.
#[derive(Clone, Debug)]
pub struct MediaDialogModel {
    pub wave_phase: f32,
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
            wave_phase: 0.0,
            wave_amp: if playing { 3.5 } else { 0.0 },
            handle_h: 14.0,
            play_scale: 1.0,
            play_radius_t: 0.0,
            screen_w,
            screen_h,
            anchor,
            media,
            art,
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
}

impl MediaDialogPage {
    pub const ALL: [Self; 3] = [Self::Player, Self::Lyrics, Self::Queue];

    pub const fn index(self) -> usize {
        match self {
            Self::Player => 0,
            Self::Lyrics => 1,
            Self::Queue => 2,
        }
    }
}

/// Additive dialog state (lyrics page, player switcher + queue, live
/// visualiser, wheel feedback). `MediaDialogModel` stays source-compatible
/// for existing struct-literal callers in wayland.rs.
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct MediaDialogExtras {
    pub page: MediaDialogPage,
    pub lyrics: Option<LyricsState>,
    /// Manual scroll offset for unsynced/plain lyrics (in lines).
    pub lyrics_scroll_lines: usize,
    pub players: Vec<PlayerSummary>,
    /// Pinned player instance/name; `None` follows the active player.
    pub active_player: Option<String>,
    pub queue: Option<QueueModel>,
    pub visualizer: Option<Arc<VisualizerFrame>>,
    /// Transient wheel feedback shown on the player page (0..=100).
    pub volume_percent: Option<u8>,
    pub seek_preview_ms: Option<u64>,
}

#[allow(dead_code)]
impl MediaDialogExtras {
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
    SeekLyricMs(u64),
    SelectPlayer(usize),
    SelectQueueEntry(usize),
    CyclePlayer,
}
