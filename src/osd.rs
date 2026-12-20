// SPDX-License-Identifier: LicenseRef-Unknown
//! Native Lucid-style on-screen display matching `Osd.qml` and `OsdFace.qml`.

use std::fs;
use std::path::Path;

use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::status::AudioStatus;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::cubic_bezier_ease;
use crate::render::{text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

pub const OSD_HOLD_SECS: f32 = 1.6;
pub const OSD_ENTER_MS: f32 = 320.0;
pub const OSD_EXIT_MS: f32 = 190.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    Microphone,
    Brightness,
    CapsLock,
    NumLock,
    #[allow(dead_code)]
    KbdBacklight,
}

impl OsdKind {
    pub fn is_toggle(self) -> bool {
        matches!(self, Self::Microphone | Self::CapsLock | Self::NumLock)
    }

    pub fn is_settable(self) -> bool {
        matches!(self, Self::Volume | Self::Brightness | Self::KbdBacklight)
    }

    pub fn icon(self, value: f32, muted: bool) -> &'static str {
        match self {
            Self::Volume => {
                if muted || value <= 0.0 {
                    "volume_off"
                } else if value < 34.0 {
                    "volume_mute"
                } else if value < 67.0 {
                    "volume_down"
                } else {
                    "volume_up"
                }
            }
            Self::Microphone => {
                if muted {
                    "mic_off"
                } else {
                    "mic"
                }
            }
            Self::Brightness => {
                if value < 34.0 {
                    "brightness_low"
                } else if value < 67.0 {
                    "brightness_medium"
                } else {
                    "brightness_high"
                }
            }
            Self::CapsLock => "keyboard_capslock",
            Self::NumLock => "dialpad",
            Self::KbdBacklight => "keyboard",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Microphone => "Microphone",
            Self::Brightness => "Brightness",
            Self::CapsLock => "Caps Lock",
            Self::NumLock => "Num Lock",
            Self::KbdBacklight => "Keyboard light",
        }
    }

    /// `(off_text, on_text)` for toggle-style OSD faces.
    pub fn toggle_texts(self) -> (&'static str, &'static str) {
        match self {
            Self::Microphone => ("Muted", "Unmuted"),
            Self::CapsLock => ("abc", "ABC"),
            Self::NumLock => ("Arrows", "123"),
            Self::KbdBacklight => ("Off", "On"),
            Self::Volume | Self::Brightness => ("Off", "On"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OsdModel {
    pub kind: OsdKind,
    pub value: f32,
    pub muted: bool,
    /// Keyboard backlight steps for the segmented face (`0` = level slider).
    pub kbd_max: u8,
}

impl OsdModel {
    pub fn new(kind: OsdKind, value: f32, muted: bool) -> Self {
        Self {
            kind,
            value: if value.is_finite() {
                value.clamp(0.0, 100.0)
            } else {
                0.0
            },
            muted,
            kbd_max: 0,
        }
    }

    pub fn with_kbd_max(mut self, max: u8) -> Self {
        self.kbd_max = max;
        self
    }

    pub fn toggle_face(self) -> bool {
        self.kind.is_toggle() || (self.kind == OsdKind::KbdBacklight && self.kbd_max == 1)
    }

    pub fn segment_face(self) -> bool {
        self.kind == OsdKind::KbdBacklight && self.kbd_max > 1
    }

    /// Active state for toggle OSDs (`true` = unmuted mic / lock active).
    pub fn toggle_active(self) -> bool {
        match self.kind {
            OsdKind::Microphone => !self.muted,
            OsdKind::CapsLock | OsdKind::NumLock => !self.muted && self.value > 0.0,
            _ => !self.muted && self.value > 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KbdBacklight {
    pub path: std::path::PathBuf,
    pub max: u8,
    pub level: u8,
}

/// Reads the first `*kbd_backlight` LED under `/sys/class/leds`.
pub fn read_kbd_backlight() -> Option<KbdBacklight> {
    read_kbd_backlight_from(Path::new("/sys/class/leds"))
}

pub fn read_kbd_backlight_from(leds_dir: &Path) -> Option<KbdBacklight> {
    let entries = fs::read_dir(leds_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.ends_with("kbd_backlight") {
            continue;
        }
        let dir = entry.path();
        let Some(level) = fs::read_to_string(dir.join("brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
        else {
            continue;
        };
        let max = fs::read_to_string(dir.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(1)
            .max(1)
            .min(255);
        return Some(KbdBacklight {
            path: dir.join("brightness"),
            max: max as u8,
            level: level.min(u32::from(max as u8)) as u8,
        });
    }
    None
}

/// Writes an integer brightness level to a `kbd_backlight` file.
pub fn write_kbd_backlight(path: &Path, level: u8) -> bool {
    fs::write(path, format!("{level}\n")).is_ok()
}

/// Maps a pointer percent onto keyboard backlight integer steps.
pub fn kbd_level_for_percent(percent: u8, max: u8) -> u8 {
    if max == 0 {
        return 0;
    }
    ((f32::from(percent.min(100)) / 100.0) * f32::from(max))
        .round()
        .clamp(0.0, f32::from(max)) as u8
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OsdTiming {
    pub enter: f32,
    pub hold: f32,
    pub exit: f32,
}

impl OsdTiming {
    pub fn for_look(look: &LookConfig) -> Self {
        Self {
            enter: (look.ms(OSD_ENTER_MS) / 1000.0).max(0.0),
            hold: OSD_HOLD_SECS,
            exit: (look.ms(OSD_EXIT_MS) / 1000.0).max(0.0),
        }
    }

    pub fn total(self) -> f32 {
        self.enter + self.hold + self.exit
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OsdFrame {
    pub opacity: f32,
    pub scale: f32,
    pub rise: f32,
}

impl OsdFrame {
    #[allow(dead_code)]
    pub fn at(elapsed: f32, look: &LookConfig) -> Option<Self> {
        Self::at_for_height(elapsed, look, look.dp(50.0))
    }

    pub fn at_for_height(elapsed: f32, look: &LookConfig, card_h: f32) -> Option<Self> {
        let timing = OsdTiming::for_look(look);
        if elapsed < 0.0 || elapsed >= timing.total() {
            return None;
        }
        let notch = look.osd_style == "notch";
        let travel = if notch { card_h } else { look.dp(16.0) };
        if elapsed < timing.enter {
            let t = if timing.enter > 0.0 {
                (elapsed / timing.enter).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let eased = cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0);
            let scale = if notch {
                1.0
            } else {
                0.9 + 0.1 * back_out(t, 0.7)
            };
            return Some(Self {
                opacity: eased,
                scale,
                rise: (1.0 - eased) * travel,
            });
        }
        if elapsed < timing.enter + timing.hold {
            return Some(Self {
                opacity: 1.0,
                scale: 1.0,
                rise: 0.0,
            });
        }
        let leaving = elapsed - timing.enter - timing.hold;
        let t = if timing.exit > 0.0 {
            (leaving / timing.exit).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let eased = cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15);
        Some(Self {
            opacity: (1.0 - eased).clamp(0.0, 1.0),
            scale: if notch { 1.0 } else { 1.0 - 0.1 * eased },
            rise: eased * travel,
        })
    }
}

/// Live animated visual state driven by the Wayland loop at 60 fps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OsdVisualState {
    pub hover_t: f32,
    pub drag_t: f32,
    pub pulse_scale: f32,
    pub badge_active_t: f32,
}

impl Default for OsdVisualState {
    fn default() -> Self {
        Self {
            hover_t: 0.0,
            drag_t: 0.0,
            pulse_scale: 1.0,
            badge_active_t: 0.0,
        }
    }
}

fn back_out(t: f32, overshoot: f32) -> f32 {
    let c1 = overshoot;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

fn toggle_card_width(kind: OsdKind, look: &LookConfig) -> f32 {
    if kind == OsdKind::KbdBacklight {
        return look.dp(260.0);
    }
    let (off_label, on_label) = kind.toggle_texts();
    let label_chars = kind.label().chars().count() as f32;
    let state_chars = off_label.chars().count().max(on_label.chars().count()) as f32;
    let text_w = (label_chars * look.fs(11.0) * 0.58)
        .max(state_chars * look.fs(16.0) * 0.62)
        .ceil();
    (look.dp(76.0) + text_w).max(look.dp(172.0))
}

/// Card geometry for a specific OSD kind, screen size and look.
pub fn osd_card_rect_for(
    kind: OsdKind,
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
) -> crate::render::paint::Rect {
    let (width, height) = if kind.is_toggle() {
        (toggle_card_width(kind, look), look.dp(56.0))
    } else if kind == OsdKind::KbdBacklight {
        (look.dp(260.0), look.dp(50.0))
    } else {
        (look.dp(260.0), look.dp(50.0))
    };
    let notch = look.osd_style == "notch";
    let y = if notch {
        (screen_h - height).max(0.0)
    } else {
        let center_y = screen_h - look.dp(96.0) - height * 0.5;
        (center_y - height * 0.5).max(look.dp(16.0))
    };
    crate::render::paint::Rect {
        x: ((screen_w - width) * 0.5).round(),
        y: y.round(),
        w: width.round(),
        h: height.round(),
    }
}

/// Card geometry for the default level OSD card.
#[allow(dead_code)]
pub fn osd_card_rect(screen_w: f32, screen_h: f32, look: &LookConfig) -> crate::render::paint::Rect {
    osd_card_rect_for(OsdKind::Volume, screen_w, screen_h, look)
}

/// Slider track geometry inside the OSD card.
fn osd_track_rect(
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
    swell: f32,
) -> crate::render::paint::Rect {
    let card = osd_card_rect_for(OsdKind::Volume, screen_w, screen_h, look);
    let track_h = look.dp(30.0 + 2.0 * swell.clamp(0.0, 1.0));
    crate::render::paint::Rect {
        x: card.x + look.dp(10.0),
        y: card.cy() - track_h * 0.5,
        w: (card.w - look.dp(20.0)).max(1.0),
        h: track_h,
    }
}

/// Maps a pointer x coordinate on the OSD card to an integer percentage.
pub fn osd_track_value_at(
    x: f32,
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
) -> u8 {
    let track = osd_track_rect(screen_w, screen_h, look, 0.0);
    let raw = crate::render::slider::fraction_at(track, look.dp(4.0), x);
    if !raw.is_finite() {
        return 0;
    }
    (raw.clamp(0.0, 1.0) * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Reads Caps Lock and Num Lock LED states from `/sys/class/leds`.
pub fn read_lock_leds() -> (Option<bool>, Option<bool>) {
    read_lock_leds_from(Path::new("/sys/class/leds"))
}

pub fn read_lock_leds_from(leds_dir: &Path) -> (Option<bool>, Option<bool>) {
    let Ok(entries) = fs::read_dir(leds_dir) else {
        return (None, None);
    };
    let mut caps = None;
    let mut num = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_caps = name.ends_with("::capslock");
        let is_num = name.ends_with("::numlock");
        if !is_caps && !is_num {
            continue;
        }
        let Ok(raw) = fs::read_to_string(entry.path().join("brightness")) else {
            continue;
        };
        let on = raw.trim().parse::<u32>().is_ok_and(|value| value > 0);
        if is_caps {
            caps = Some(caps.unwrap_or(false) || on);
        } else if is_num {
            num = Some(num.unwrap_or(false) || on);
        }
    }
    (caps, num)
}

/// Writes display brightness through Systematics' replaceable async
/// brightness service (backed by `brightnessctl` without invoking a shell).
pub fn send_brightness_percent(percent: u8) -> bool {
    use systematics::{BrightnessService, SysfsBrightness};
    let clamped = percent.clamp(1, 100);
    pollster::block_on(SysfsBrightness::default().set_display(clamped)).is_ok()
}

/// Tracks status transitions so only real changes after the initial snapshot
/// trigger the OSD.
#[derive(Clone, Debug, Default)]
pub struct OsdStatusTracker {
    audio_seen: bool,
    audio: Option<(u8, bool)>,
    mic: Option<(u8, bool)>,
    brightness_seen: bool,
    brightness: Option<u8>,
    locks_seen: bool,
    capslock: Option<bool>,
    numlock: Option<bool>,
}

impl OsdStatusTracker {
    pub fn observe_status(
        &mut self,
        audio: Option<&AudioStatus>,
        mic: Option<&AudioStatus>,
    ) -> Option<OsdModel> {
        let audio = audio.map(|status| (status.volume_percent.min(100), status.muted));
        let mic = mic.map(|status| (status.volume_percent.min(100), status.muted));
        if !self.audio_seen {
            self.audio_seen = true;
            self.audio = audio;
            self.mic = mic;
            return None;
        }
        let mut trigger = None;
        if audio != self.audio {
            if let Some((percent, muted)) = audio {
                trigger = Some(OsdModel::new(OsdKind::Volume, f32::from(percent), muted));
            }
        }
        if trigger.is_none() && mic != self.mic {
            if let Some((percent, muted)) = mic {
                trigger = Some(OsdModel::new(
                    OsdKind::Microphone,
                    f32::from(percent),
                    muted,
                ));
            }
        }
        self.audio = audio;
        self.mic = mic;
        trigger
    }

    pub fn observe_brightness(&mut self, brightness: Option<u8>) -> Option<OsdModel> {
        let previous = self.brightness;
        let seen = self.brightness_seen;
        self.brightness_seen = true;
        self.brightness = brightness;
        if !seen || brightness == previous {
            return None;
        }
        brightness.map(|percent| {
            OsdModel::new(OsdKind::Brightness, f32::from(percent.min(100)), false)
        })
    }

    pub fn observe_locks(&mut self, capslock: Option<bool>, numlock: Option<bool>) -> Option<OsdModel> {
        if !self.locks_seen {
            self.locks_seen = true;
            self.capslock = capslock;
            self.numlock = numlock;
            return None;
        }
        let mut trigger = None;
        if capslock != self.capslock {
            if let Some(on) = capslock {
                trigger = Some(OsdModel::new(
                    OsdKind::CapsLock,
                    if on { 100.0 } else { 0.0 },
                    !on,
                ));
            }
        }
        if trigger.is_none() && numlock != self.numlock {
            if let Some(on) = numlock {
                trigger = Some(OsdModel::new(
                    OsdKind::NumLock,
                    if on { 100.0 } else { 0.0 },
                    !on,
                ));
            }
        }
        self.capslock = capslock;
        self.numlock = numlock;
        trigger
    }

    /// Records an optimistic audio value we just sent to wpctl so the next
    /// status snapshot does not trigger a duplicate OSD.
    pub fn record_audio(&mut self, kind: OsdKind, percent: u8, muted: bool) {
        let entry = Some((percent.min(100), muted));
        match kind {
            OsdKind::Volume => self.audio = entry,
            OsdKind::Microphone => self.mic = entry,
            OsdKind::Brightness => self.brightness = Some(percent.min(100)),
            OsdKind::CapsLock | OsdKind::NumLock | OsdKind::KbdBacklight => {}
        }
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Builds the animated OSD overlay scene, or `None` once the timeline finishes.
#[allow(dead_code)]
pub fn osd_scene(
    model: &OsdModel,
    theme: &ThemePalette,
    look: &LookConfig,
    elapsed: f32,
    screen_w: f32,
    screen_h: f32,
) -> Option<Scene> {
    let visual = OsdVisualState {
        badge_active_t: if model.toggle_active() { 1.0 } else { 0.0 },
        ..OsdVisualState::default()
    };
    osd_scene_with_state(model, theme, look, elapsed, screen_w, screen_h, &visual)
}

/// Builds the animated OSD overlay scene using live interactive visual state.
pub fn osd_scene_with_state(
    model: &OsdModel,
    theme: &ThemePalette,
    look: &LookConfig,
    elapsed: f32,
    screen_w: f32,
    screen_h: f32,
    visual: &OsdVisualState,
) -> Option<Scene> {
    let card = osd_card_rect_for(model.kind, screen_w, screen_h, look);
    let frame = OsdFrame::at_for_height(elapsed, look, card.h)?;
    // Never return None during the enter phase even at elapsed == 0; callers
    // rely on None to detect end-of-lifecycle and dismiss the OSD.
    if frame.opacity <= 0.0005 {
        return Some(Scene::new([0.0; 4]));
    }
    let mut local = Scene::new([0.0; 4]);
    let glass = look.glass_alpha.clamp(0.84, 0.98);
    let notch = look.osd_style == "notch";
    let radius = look.pill(card.h);
    let card_radii = if notch {
        [radius, radius, 0.0, 0.0]
    } else {
        [radius; 4]
    };
    local.round_rect_radii(
        card.x,
        card.y,
        card.w,
        card.h,
        card_radii,
        rgba(theme.surface_container, glass),
    );
    if look.bar.outline_width > 0.0 {
        let stroke = rgba(theme.outline_variant, look.bar.outline_opacity.clamp(0.15, 0.6));
        if !notch {
            local.outlined_round_rect(
                card.x,
                card.y,
                card.w,
                card.h,
                radius,
                look.dp(look.bar.outline_width).max(1.0),
                [0.0; 4],
                stroke,
            );
        }
    }

    if model.segment_face() {
        paint_segment_face(&mut local, card, model, theme, look, visual);
    } else if model.toggle_face() {
        paint_toggle_face(&mut local, card, model, theme, look, visual);
    } else {
        paint_level_face(&mut local, card, model, theme, look, visual, screen_w, screen_h);
    }

    let mut scene = Scene::new([0.0; 4]);
    let pivot = if notch {
        (card.cx(), card.bottom())
    } else {
        (card.cx(), card.cy())
    };
    scene.append_scaled_transformed(
        &local,
        pivot,
        frame.scale,
        (0.0, frame.rise),
        frame.opacity,
    );
    Some(scene)
}

#[allow(clippy::too_many_arguments)]
fn paint_level_face(
    scene: &mut Scene,
    _card: crate::render::paint::Rect,
    model: &OsdModel,
    theme: &ThemePalette,
    look: &LookConfig,
    visual: &OsdVisualState,
    screen_w: f32,
    screen_h: f32,
) {
    let hot = visual.hover_t.max(visual.drag_t).clamp(0.0, 1.0);
    let track = osd_track_rect(screen_w, screen_h, look, hot);
    let value = if model.muted { 0.0 } else { model.value };
    let t = (value / 100.0).clamp(0.0, 1.0);
    let active = if model.muted {
        rgba(theme.outline, 1.0)
    } else {
        rgba(theme.primary, 1.0)
    };
    let inactive = rgba(theme.surface_container_highest, look.glass_alpha.clamp(0.84, 0.96));
    let handle_w = look.dp(4.0 + 2.0 * visual.hover_t - 4.0 * visual.drag_t).max(look.dp(2.0));
    let handle_h = look.dp(38.0 + 4.0 * hot);
    let gap = look.dp(5.0);
    let slider = crate::render::slider::Slider {
        track,
        handle_w,
        handle_h,
        gap,
        active,
        inactive,
    };
    let thumb_cx = slider.center(t);
    slider.paint(scene, t, None);
    let active_right = (thumb_cx - handle_w * 0.5 - gap).max(track.x);
    let active_w = (active_right - track.x).max(0.0);
    let inactive_left = (thumb_cx + handle_w * 0.5 + gap).min(track.right());
    let inactive_w = (track.right() - inactive_left).max(0.0);

    // Right end stop dot on the inactive track (Slider.qml).
    if inactive_w > look.dp(14.0) {
        let dot_r = look.dp(2.0).max(1.5);
        scene.circle(
            track.right() - look.dp(7.0),
            track.cy(),
            dot_r,
            active,
        );
    }

    // Hover state layer on the inactive track.
    if visual.hover_t > 0.01 && inactive_w > 2.0 {
        let r_out = look.pill(track.h);
        scene.round_rect_radii(
            inactive_left,
            track.y,
            inactive_w,
            track.h,
            [look.dp(2.0), r_out, r_out, look.dp(2.0)],
            with_alpha(rgba(theme.on_surface, 1.0), 0.08 * visual.hover_t),
        );
    }

    // Inset icon: sits inside active fill when wide enough, else steps onto inactive side.
    let icon_size = look.dp(18.0).max(12.0);
    let icon_in_active = !model.muted && active_w >= track.h + look.dp(8.0);
    let (icon_x, icon_ink) = if icon_in_active {
        (track.x + track.h * 0.5, rgba(theme.on_primary, 1.0))
    } else if inactive_w >= icon_size + look.dp(14.0) {
        (
            inactive_left + look.dp(8.0) + icon_size * 0.5,
            rgba(theme.on_secondary_container, 1.0),
        )
    } else {
        (
            track.x + look.dp(12.0) + icon_size * 0.5,
            rgba(theme.on_surface_variant, 1.0),
        )
    };
    scene.text_anchored(
        icon_x,
        text_vcenter(track.cy(), icon_size * 1.18),
        model.kind.icon(model.value, model.muted),
        icon_size,
        400,
        icon_ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = true;
    }

    // Inline percentage readout: rides right edge of active track if it fits, else inactive side.
    let label = if model.muted {
        "Off".to_owned()
    } else {
        format!("{}%", model.value.round() as i32)
    };
    let pulse = visual.pulse_scale.clamp(0.9, 1.18);
    let label_size = (look.fs(15.0) * pulse).max(10.0);
    let label_w = label.chars().count() as f32 * label_size * 0.60;
    let pad = look.dp(8.0).max(track.h * 0.25);
    let label_in_active = icon_in_active && active_w >= track.h + label_w + pad * 2.0;
    let (label_x, label_ink) = if label_in_active {
        (active_right - pad, rgba(theme.on_primary, 1.0))
    } else {
        let ink = if model.muted {
            rgba(theme.on_surface_variant, 1.0)
        } else {
            rgba(theme.on_surface, 1.0)
        };
        (track.right() - look.dp(14.0), ink)
    };
    scene.text_anchored(
        label_x,
        text_vcenter(track.cy(), label_size * 1.16),
        label,
        label_size,
        640,
        label_ink,
        FontFamily::Mono,
        TextAnchor::End,
    );
}

fn paint_segment_face(
    scene: &mut Scene,
    card: crate::render::paint::Rect,
    model: &OsdModel,
    theme: &ThemePalette,
    look: &LookConfig,
    visual: &OsdVisualState,
) {
    let max = model.kbd_max.max(1);
    let level = kbd_level_for_percent(model.value.round().clamp(0.0, 100.0) as u8, max);
    let lit = level > 0;
    let ink = if lit {
        rgba(theme.primary, 1.0)
    } else {
        rgba(theme.on_surface_variant, 0.72)
    };
    let icon_size = look.dp(18.0).max(12.0);
    let icon_x = card.x + look.dp(16.0) + icon_size * 0.5;
    let cy = card.cy();
    scene.text_anchored(
        icon_x,
        text_vcenter(cy, icon_size * 1.16),
        "keyboard",
        icon_size,
        400,
        if lit {
            rgba(theme.primary, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.72)
        },
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = lit;
    }
    let readout = if lit {
        format!("{level}/{max}")
    } else {
        "Off".to_owned()
    };
    let readout_size = look.fs(15.0).max(11.0);
    let readout_x = card.right() - look.dp(16.0);
    let readout_w = look.dp(30.0).max(readout.chars().count() as f32 * readout_size * 0.62);
    scene.text_anchored(
        readout_x,
        text_vcenter(cy, readout_size * 1.16),
        &readout,
        readout_size,
        640,
        if lit {
            rgba(theme.on_surface, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.72)
        },
        FontFamily::Mono,
        TextAnchor::End,
    );
    let blocks_left = card.x + look.dp(16.0) + icon_size + look.dp(12.0);
    let blocks_right = readout_x - readout_w - look.dp(12.0);
    let blocks_w = (blocks_right - blocks_left).max(12.0);
    let gap = look.dp(4.0);
    let count = max as usize;
    let block_w = ((blocks_w - gap * (count.saturating_sub(1) as f32)) / count as f32).max(1.0);
    let full_h = look.dp(15.0).max(6.0);
    let rail_h = look.dp(4.0).max(2.0);
    let active_h = if lit {
        full_h
    } else {
        rail_h
    };
    for index in 0..count {
        let x = blocks_left + index as f32 * (block_w + gap);
        if index < level as usize {
            scene.round_rect(
                x,
                cy - full_h * 0.5,
                block_w,
                full_h,
                full_h * 0.5,
                rgba(theme.primary, 1.0),
            );
        } else {
            scene.round_rect(
                x,
                cy - rail_h * 0.5,
                block_w,
                rail_h,
                rail_h * 0.5,
                rgba(theme.surface_container_highest, look.glass_alpha.clamp(0.84, 0.96)),
            );
        }
    }
    let _ = (ink, active_h, visual);
}

fn paint_toggle_face(
    scene: &mut Scene,
    card: crate::render::paint::Rect,
    model: &OsdModel,
    theme: &ThemePalette,
    look: &LookConfig,
    visual: &OsdVisualState,
) {
    let active_t = visual.badge_active_t.clamp(0.0, 1.0);
    let active = model.toggle_active();
    let badge_size = look.dp(36.0);
    let badge_x = card.x + look.dp(12.0);
    let badge_y = card.cy() - badge_size * 0.5;
    let badge_off = rgba(theme.surface_container_highest, look.glass_alpha.clamp(0.84, 0.96));
    let badge_on = rgba(theme.primary, 1.0);
    let badge_fill = mix_rgba(badge_off, badge_on, active_t);
    let badge_scale = visual.pulse_scale.clamp(0.9, 1.18);
    let draw_badge = badge_size * badge_scale;
    scene.material_shape_rotated(
        badge_x + (badge_size - draw_badge) * 0.5,
        badge_y + (badge_size - draw_badge) * 0.5,
        draw_badge,
        draw_badge,
        MaterialShape::Cookie9Sided,
        20.0 * active_t,
        badge_fill,
    );
    let icon_size = look.dp(20.0).max(14.0);
    let icon_ink = mix_rgba(rgba(theme.on_surface, 1.0), rgba(theme.on_primary, 1.0), active_t);
    scene.text_anchored(
        badge_x + badge_size * 0.5,
        text_vcenter(card.cy(), icon_size * 1.14),
        model.kind.icon(model.value, model.muted),
        icon_size,
        400,
        icon_ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.symbol_filled = active;
    }

    let text_x = badge_x + badge_size + look.dp(10.0);
    let label_size = look.fs(11.0).max(9.0);
    let state_size = look.fs(15.5).max(12.0);
    let label_y = card.cy() - look.dp(10.0);
    let state_y = card.cy() + look.dp(8.0);
    scene.text(
        text_x,
        text_vcenter(label_y, label_size),
        model.kind.label(),
        label_size,
        560,
        rgba(theme.on_surface_variant, 1.0),
        FontFamily::Sans,
    );
    let (off_text, on_text) = model.kind.toggle_texts();
    let state_text = if active { on_text } else { off_text };
    let state_color = if active {
        rgba(theme.primary, 1.0)
    } else if model.kind == OsdKind::Microphone {
        rgba(theme.error, 1.0)
    } else {
        rgba(theme.on_surface_variant, 0.72)
    };
    let shift = (active_t - if active { 1.0 } else { 0.0 }) * look.dp(8.0);
    scene.text(
        text_x,
        text_vcenter(state_y + shift, state_size),
        state_text,
        state_size,
        640,
        state_color,
        FontFamily::Display,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_follows_look_motion_and_emits_enter_hold_exit() {
        let look = LookConfig::default();
        let timing = OsdTiming::for_look(&look);
        assert_eq!(timing.enter, look.ms(OSD_ENTER_MS) / 1000.0);
        assert_eq!(timing.exit, look.ms(OSD_EXIT_MS) / 1000.0);
        assert_eq!(timing.hold, OSD_HOLD_SECS);
        assert!(timing.enter > 0.3 && timing.exit > 0.18);

        let mut slower = look.clone();
        slower.motion_scale *= 2.0;
        let slow_timing = OsdTiming::for_look(&slower);
        assert_eq!(slow_timing.enter, slower.ms(OSD_ENTER_MS) / 1000.0);
        assert_eq!(slow_timing.exit, slower.ms(OSD_EXIT_MS) / 1000.0);
        assert!(slow_timing.enter > timing.enter);
        assert_eq!(slow_timing.hold, timing.hold);
    }

    #[test]
    fn frame_lifecycle_enters_holds_exits_and_never_kills_frame_zero() {
        let look = LookConfig::default();
        let timing = OsdTiming::for_look(&look);
        assert!(OsdFrame::at(-0.01, &look).is_none());
        assert_eq!(OsdFrame::at(timing.total(), &look), None);

        let entered = OsdFrame::at(timing.enter * 0.5, &look).unwrap();
        assert!(entered.opacity > 0.0 && entered.opacity < 1.0);
        assert!(entered.rise > 0.0);
        let held_start = OsdFrame::at(timing.enter, &look).unwrap();
        assert_eq!(
            (held_start.opacity, held_start.scale, held_start.rise),
            (1.0, 1.0, 0.0)
        );
        let leaving = OsdFrame::at(timing.enter + timing.hold + timing.exit * 0.5, &look).unwrap();
        assert!(leaving.opacity < 1.0 && leaving.rise > 0.0 && leaving.scale < 1.0);
        assert!(OsdFrame::at(timing.total() - 0.001, &look).is_some());

        let theme = ThemePalette::default();
        let model = OsdModel::new(OsdKind::Volume, 50.0, false);
        // Frame 0 returns Some(empty scene) rather than None so render_osd never
        // prematurely tears down the OSD on its first configure tick.
        assert!(osd_scene(&model, &theme, &look, 0.0, 960.0, 600.0).is_some());
        assert!(osd_scene(&model, &theme, &look, timing.enter * 0.5, 960.0, 600.0).is_some());
        assert!(osd_scene(&model, &theme, &look, timing.total(), 960.0, 600.0).is_none());
    }

    #[test]
    fn status_tracker_triggers_on_changes_and_lock_leds() {
        let mut tracker = OsdStatusTracker::default();
        let audio = AudioStatus {
            volume_percent: 40,
            muted: false,
        };
        let mic = AudioStatus {
            volume_percent: 60,
            muted: false,
        };
        assert!(tracker.observe_status(Some(&audio), Some(&mic)).is_none());
        let louder = AudioStatus {
            volume_percent: 55,
            ..audio.clone()
        };
        let model = tracker.observe_status(Some(&louder), Some(&mic)).unwrap();
        assert_eq!(model.kind, OsdKind::Volume);
        assert_eq!(model.value, 55.0);

        assert!(tracker.observe_locks(Some(false), Some(false)).is_none());
        let caps = tracker.observe_locks(Some(true), Some(false)).unwrap();
        assert_eq!(caps.kind, OsdKind::CapsLock);
        assert!(caps.toggle_active());
        let num = tracker.observe_locks(Some(true), Some(true)).unwrap();
        assert_eq!(num.kind, OsdKind::NumLock);
        assert!(num.toggle_active());
    }

    #[test]
    fn card_pointer_maps_across_the_track_bounds() {
        let look = LookConfig::default();
        let card = osd_card_rect(960.0, 600.0, &look);
        let track = osd_track_rect(960.0, 600.0, &look, 0.0);
        let left = track.x + look.dp(4.0) / 2.0;
        let right = track.right() - look.dp(4.0) / 2.0;
        assert_eq!(osd_track_value_at(left, 960.0, 600.0, &look), 0);
        assert_eq!(osd_track_value_at(right, 960.0, 600.0, &look), 100);
        assert_eq!(osd_track_value_at(track.cx(), 960.0, 600.0, &look), 50);
        assert!(card.contains(track.cx(), track.cy()));
    }

    #[test]
    fn scene_paints_level_and_toggle_faces() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let timing = OsdTiming::for_look(&look);

        let vol = OsdModel::new(OsdKind::Volume, 64.0, false);
        let scene = osd_scene(&vol, &theme, &look, timing.enter + 0.1, 960.0, 600.0).unwrap();
        assert!(scene.texts.iter().any(|text| text.text == "64%"));
        assert!(scene.texts.iter().any(|text| text.text == "volume_down"));

        let mic = OsdModel::new(OsdKind::Microphone, 50.0, true);
        let scene = osd_scene(&mic, &theme, &look, timing.enter + 0.1, 960.0, 600.0).unwrap();
        assert!(scene.texts.iter().any(|text| text.text == "Microphone"));
        assert!(scene.texts.iter().any(|text| text.text == "Muted"));
        assert!(!scene.shapes.is_empty());

        let caps = OsdModel::new(OsdKind::CapsLock, 100.0, false);
        let scene = osd_scene(&caps, &theme, &look, timing.enter + 0.1, 960.0, 600.0).unwrap();
        assert!(scene.texts.iter().any(|text| text.text == "Caps Lock"));
        assert!(scene.texts.iter().any(|text| text.text == "ABC"));
    }
}
