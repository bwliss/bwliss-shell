// SPDX-License-Identifier: MPL-2.0
//! Native Lucid-style on-screen display matching `Osd.qml` and `OsdFace.qml`.

use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::status::{AudioStatus, BluetoothStatus, NetworkKind, NetworkStatus};
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::cubic_bezier_ease;
use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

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
    KeyboardLayout,
    Bluetooth,
    Wifi,
    #[allow(dead_code)]
    KbdBacklight,
}

impl OsdKind {
    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::Microphone
                | Self::CapsLock
                | Self::NumLock
                | Self::KeyboardLayout
                | Self::Bluetooth
                | Self::Wifi
        )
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
            Self::KeyboardLayout | Self::KbdBacklight => "keyboard",
            Self::Bluetooth => "bluetooth",
            Self::Wifi => {
                if muted && value <= 0.0 {
                    "wifi_off"
                } else {
                    "wifi"
                }
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Microphone => "Microphone",
            Self::Brightness => "Brightness",
            Self::CapsLock => "Caps Lock",
            Self::NumLock => "Num Lock",
            Self::KeyboardLayout => "Keyboard",
            Self::KbdBacklight => "Keyboard light",
            Self::Bluetooth => "Bluetooth",
            Self::Wifi => "Wi-Fi",
        }
    }

    /// `(off_text, on_text)` for toggle-style OSD faces.
    pub fn toggle_texts(self) -> (&'static str, &'static str) {
        match self {
            Self::Microphone => ("Muted", "Unmuted"),
            Self::CapsLock => ("abc", "ABC"),
            Self::NumLock => ("Arrows", "123"),
            Self::KeyboardLayout => ("", ""),
            Self::KbdBacklight => ("Off", "On"),
            Self::Bluetooth | Self::Wifi => ("Disconnected", "Connected"),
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
    /// Inline UTF-8 label for layout OSDs, kept fixed-size so `OsdModel` stays `Copy`.
    pub label_buf: [u8; 32],
    pub label_len: u8,
    /// Optional per-model icon override (e.g. Bluetooth device glyphs).
    pub icon_buf: [u8; 24],
    pub icon_len: u8,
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
            label_buf: [0; 32],
            label_len: 0,
            icon_buf: [0; 24],
            icon_len: 0,
        }
    }

    /// Sets the big state-line text (device/network name), truncated to
    /// the fixed buffer on a char boundary.
    pub fn with_custom_label(mut self, label: &str) -> Self {
        let bytes = label.trim().as_bytes();
        let len = bytes.len().min(self.label_buf.len());
        let mut valid_len = len;
        while valid_len > 0 && std::str::from_utf8(&bytes[..valid_len]).is_err() {
            valid_len -= 1;
        }
        self.label_buf[..valid_len].copy_from_slice(&bytes[..valid_len]);
        self.label_len = valid_len as u8;
        self
    }

    /// Overrides the badge glyph (Material Symbols name).
    pub fn with_icon(mut self, icon: &str) -> Self {
        let bytes = icon.trim().as_bytes();
        let len = bytes.len().min(self.icon_buf.len());
        self.icon_buf[..len].copy_from_slice(&bytes[..len]);
        self.icon_len = len as u8;
        self
    }

    /// Per-model icon when set, otherwise the kind's default glyph.
    pub fn icon_name(&self) -> &str {
        let len = usize::from(self.icon_len).min(self.icon_buf.len());
        if len == 0 {
            return self.kind.icon(self.value, self.muted);
        }
        match std::str::from_utf8(&self.icon_buf[..len]) {
            Ok(name) if !name.is_empty() => name,
            _ => self.kind.icon(self.value, self.muted),
        }
    }

    pub fn keyboard_layout(label: &str) -> Self {
        let mut model = Self::new(OsdKind::KeyboardLayout, 100.0, false);
        let bytes = label.trim().as_bytes();
        let len = bytes.len().min(model.label_buf.len());
        let mut valid_len = len;
        while valid_len > 0 && std::str::from_utf8(&bytes[..valid_len]).is_err() {
            valid_len -= 1;
        }
        model.label_buf[..valid_len].copy_from_slice(&bytes[..valid_len]);
        model.label_len = valid_len as u8;
        model
    }

    pub fn custom_label(&self) -> Option<&str> {
        let len = usize::from(self.label_len).min(self.label_buf.len());
        if len == 0 {
            return None;
        }
        std::str::from_utf8(&self.label_buf[..len]).ok()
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
            OsdKind::CapsLock | OsdKind::NumLock | OsdKind::KeyboardLayout => {
                !self.muted && self.value > 0.0
            }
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
        let top = look.osd_position.starts_with("top_");
        let dir = if top { -1.0 } else { 1.0 };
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
                rise: (1.0 - eased) * travel * dir,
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
            rise: eased * travel * dir,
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
    toggle_card_width_for(kind, None, look)
}

fn toggle_card_width_for(kind: OsdKind, custom_label: Option<&str>, look: &LookConfig) -> f32 {
    if kind == OsdKind::KbdBacklight {
        return look.dp(260.0);
    }
    let (off_label, on_label) = kind.toggle_texts();
    let label_chars = kind.label().chars().count() as f32;
    let mut state_chars = off_label.chars().count().max(on_label.chars().count()) as f32;
    if let Some(custom) = custom_label {
        state_chars = state_chars.max(custom.chars().count() as f32);
    }
    let text_w = (label_chars * look.fs(11.0) * 0.58)
        .max(state_chars * look.fs(16.0) * 0.62)
        .ceil();
    (look.dp(76.0) + text_w).max(look.dp(172.0))
}

fn osd_card_origin(
    width: f32,
    height: f32,
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
) -> (f32, f32) {
    let notch = look.osd_style == "notch";
    let margin_x = if notch { 0.0 } else { look.dp(24.0) };
    let pos = look.osd_position.as_str();
    let x = if pos.ends_with("_left") {
        margin_x
    } else if pos.ends_with("_right") {
        (screen_w - width - margin_x).max(0.0)
    } else {
        (screen_w - width) * 0.5
    };
    let top = pos.starts_with("top_");
    let y = if notch {
        if top { 0.0 } else { (screen_h - height).max(0.0) }
    } else if top {
        look.dp(56.0)
    } else {
        let center_y = screen_h - look.dp(96.0) - height * 0.5;
        (center_y - height * 0.5).max(look.dp(16.0))
    };
    (x.round(), y.round())
}

/// Card geometry for a full model (toggle width follows its custom label).
pub fn osd_card_rect_for_model(
    model: &OsdModel,
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
) -> crate::render::paint::Rect {
    if !model.kind.is_toggle() {
        return osd_card_rect_for(model.kind, screen_w, screen_h, look);
    }
    let width = toggle_card_width_for(model.kind, model.custom_label(), look);
    let height = look.dp(56.0);
    let (x, y) = osd_card_origin(width, height, screen_w, screen_h, look);
    crate::render::paint::Rect {
        x,
        y,
        w: width.round(),
        h: height.round(),
    }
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
    let (x, y) = osd_card_origin(width, height, screen_w, screen_h, look);
    crate::render::paint::Rect {
        x,
        y,
        w: width.round(),
        h: height.round(),
    }
}

/// Card geometry for the default level OSD card.
#[allow(dead_code)]
pub fn osd_card_rect(
    screen_w: f32,
    screen_h: f32,
    look: &LookConfig,
) -> crate::render::paint::Rect {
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
pub fn osd_track_value_at(x: f32, screen_w: f32, screen_h: f32, look: &LookConfig) -> u8 {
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

struct BrightnessBus {
    pool: atomical::WorkerPool,
    coalescer: atomical::KeyedCoalescer<&'static str, u8>,
}

static BRIGHTNESS_BUS: OnceLock<BrightnessBus> = OnceLock::new();

fn brightness_bus() -> &'static BrightnessBus {
    BRIGHTNESS_BUS.get_or_init(|| BrightnessBus {
        pool: atomical::WorkerPool::new(atomical::WorkerPoolConfig {
            name: "bwliss-io".to_owned(),
            threads: 2,
            max_queue: 64,
        }),
        coalescer: atomical::KeyedCoalescer::new(),
    })
}

/// Queues a display-brightness write through `atomical::KeyedCoalescer` so the
/// render thread never blocks in `brightnessctl`; rapid changes coalesce to the
/// latest percentage. 0 is a real level, not clamped to 1.
pub fn send_brightness_percent(percent: u8) -> bool {
    let clamped = percent.clamp(0, 100);
    let bus = brightness_bus();
    bus.coalescer
        .push(&bus.pool, "brightness", clamped, |_, value| {
            use systematics::{BrightnessService, SysfsBrightness};
            if let Err(err) = pollster::block_on(SysfsBrightness::default().set_display(value)) {
                atomical::log_prod!("Bwliss: brightness: {err}");
            }
        });
    true
}

/// Settled Wi-Fi state worth announcing (Lucid `ToastEvents`).
#[derive(Clone, Debug, PartialEq, Eq)]
enum WifiAnnounced {
    Connected(String),
    Disconnected,
    Off,
}

/// Bluetooth device identity kept for disconnect announcements.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BtDeviceSnap {
    mac: String,
    name: String,
    icon: String,
}

/// Tracks status transitions so only real changes after the initial snapshot
/// trigger the OSD.
#[derive(Clone, Debug)]
pub struct OsdStatusTracker {
    audio_seen: bool,
    audio: Option<(u8, bool)>,
    mic: Option<(u8, bool)>,
    brightness_seen: bool,
    brightness: Option<u8>,
    /// Idle dim/undim writes brightness itself; observations matching
    /// the expected percent (within 1%, sysfs quantisation) are its
    /// echo and must not pop the brightness OSD. `(expected, polls left)`
    /// bounds the suppression so a failed apply can't mute real changes.
    brightness_suppress: Option<(u8, u8)>,
    brightness_delta_at: Option<std::time::Instant>,
    locks_seen: bool,
    capslock: Option<bool>,
    numlock: Option<bool>,
    /// Preference gates (Lucid `toastOnBluetooth` / `toastOnWifi`).
    pub toast_bluetooth: bool,
    pub toast_wifi: bool,
    bt_seeded_at_ms: Option<u64>,
    bt_announced: Vec<BtDeviceSnap>,
    bt_pending: Option<(Vec<BtDeviceSnap>, u64)>,
    bt_info: std::collections::HashMap<String, (String, String)>,
    wifi_seeded_at_ms: Option<u64>,
    wifi_announced: Option<WifiAnnounced>,
    wifi_pending: Option<(WifiAnnounced, u64)>,
}

impl Default for OsdStatusTracker {
    fn default() -> Self {
        Self {
            audio_seen: false,
            audio: None,
            mic: None,
            brightness_seen: false,
            brightness: None,
            brightness_suppress: None,
            brightness_delta_at: None,
            locks_seen: false,
            capslock: None,
            numlock: None,
            toast_bluetooth: true,
            toast_wifi: true,
            bt_seeded_at_ms: None,
            bt_announced: Vec::new(),
            bt_pending: None,
            bt_info: std::collections::HashMap::new(),
            wifi_seeded_at_ms: None,
            wifi_announced: None,
            wifi_pending: None,
        }
    }
}

impl OsdStatusTracker {
    /// Returns the last observed `(percent, muted)` pair for `kind`.
    pub fn current_audio(&self, kind: OsdKind) -> Option<(u8, bool)> {
        match kind {
            OsdKind::Volume => self.audio,
            OsdKind::Microphone => self.mic,
            OsdKind::Brightness => self.brightness.map(|p| (p, false)),
            _ => None,
        }
    }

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

    /// Swallow brightness observations until `percent` (within 1%) is
    /// seen: the idle dimmer/undimmer announcing its own writes.
    pub fn suppress_brightness(&mut self, percent: u8) {
        // ~8 changed observations max (~2s at the 250ms poll cadence),
        // so a failed apply cannot suppress real changes for long.
        self.brightness_suppress = Some((percent.min(100), 8));
    }

    pub fn note_brightness_delta(&mut self) {
        self.brightness_delta_at = Some(std::time::Instant::now());
    }

    pub fn brightness_delta_recent(&self, window: std::time::Duration) -> bool {
        self.brightness_delta_at
            .is_some_and(|at| at.elapsed() < window)
    }

    pub fn observe_brightness(&mut self, brightness: Option<u8>) -> Option<OsdModel> {
        let previous = self.brightness;
        let seen = self.brightness_seen;
        self.brightness_seen = true;
        if !seen {
            self.brightness = brightness;
            return None;
        }
        if self.brightness_delta_recent(std::time::Duration::from_millis(500)) {
            return None;
        }
        if let Some((expected, polls_left)) = self.brightness_suppress {
            if brightness.is_some_and(|value| value.min(100).abs_diff(expected) <= 1) {
                self.brightness_suppress = None;
                self.brightness = brightness;
                return None;
            }
            if polls_left <= 1 {
                self.brightness_suppress = None;
                self.brightness = brightness;
                // Expired without seeing our echo: fall through and
                // report this as the real change it likely is.
            } else {
                // Keep the optimistic `self.brightness` intact while suppressed
                // so a lagging sysfs poll cannot yank the next keybind delta backwards.
                self.brightness_suppress = Some((expected, polls_left - 1));
                return None;
            }
        } else {
            self.brightness = brightness;
        }
        if brightness == previous {
            return None;
        }
        brightness
            .map(|percent| OsdModel::new(OsdKind::Brightness, f32::from(percent.min(100)), false))
    }

    pub fn observe_locks(
        &mut self,
        capslock: Option<bool>,
        numlock: Option<bool>,
    ) -> Option<OsdModel> {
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

    /// Bluetooth connect/disconnect announcements, Lucid-style: changes
    /// settle for 1500ms (a connection's battery/profile lands in that
    /// window), then each joined/left device announces once. Nothing is
    /// announced until 4s after the first observation (startup state is
    /// the baseline, not news), and turning the radio off drops every
    /// device at once — one action, not news.
    pub fn observe_bluetooth(
        &mut self,
        status: Option<&BluetoothStatus>,
        now_ms: u64,
    ) -> Vec<OsdModel> {
        const ARM_MS: u64 = 4_000;
        const SETTLE_MS: u64 = 1_500;
        if !self.toast_bluetooth {
            self.bt_seeded_at_ms = Some(now_ms);
            self.bt_announced = bt_connected_snaps(status);
            self.bt_pending = None;
            return Vec::new();
        }
        let Some(seeded_at) = self.bt_seeded_at_ms else {
            self.bt_seeded_at_ms = Some(now_ms);
            self.bt_announced = bt_connected_snaps(status);
            return Vec::new();
        };
        let current = bt_connected_snaps(status);
        for device in &current {
            self.bt_info.insert(
                device.mac.clone(),
                (device.name.clone(), device.icon.clone()),
            );
        }
        if now_ms.saturating_sub(seeded_at) < ARM_MS {
            self.bt_announced = current;
            self.bt_pending = None;
            return Vec::new();
        }
        let powered = status.is_some_and(|s| s.powered);
        let same_macs = |a: &[BtDeviceSnap], b: &[BtDeviceSnap]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|(left, right)| left.mac == right.mac)
        };
        // The tracker is polled every UI tick so a settled event can mature
        // without waiting for an unrelated status snapshot. Once announced,
        // an unchanged device set must not schedule a fresh settle every tick.
        if self.bt_pending.is_none() && same_macs(&self.bt_announced, &current) {
            return Vec::new();
        }
        if self
            .bt_pending
            .as_ref()
            .is_none_or(|(pending, _)| !same_macs(pending, &current))
        {
            self.bt_pending = Some((current.clone(), now_ms + SETTLE_MS));
            return Vec::new();
        }
        let Some((pending, due)) = self.bt_pending.clone() else {
            return Vec::new();
        };
        if now_ms < due {
            return Vec::new();
        }
        self.bt_pending = None;
        let before = std::mem::replace(&mut self.bt_announced, pending.clone());
        let mut models = Vec::new();
        for device in &pending {
            if !before.iter().any(|old| old.mac == device.mac) {
                models.push(bt_osd_model(device, true));
            }
        }
        if powered {
            for device in &before {
                if !pending.iter().any(|now| now.mac == device.mac) {
                    let named = self
                        .bt_info
                        .get(&device.mac)
                        .map(|(name, icon)| BtDeviceSnap {
                            mac: device.mac.clone(),
                            name: name.clone(),
                            icon: icon.clone(),
                        })
                        .unwrap_or_else(|| device.clone());
                    models.push(bt_osd_model(&named, false));
                }
            }
        }
        models
    }

    /// Wi-Fi connect/disconnect announcements: waking from sleep or
    /// roaming drops and rejoins within seconds, so only the network
    /// settled on after 4000ms counts (Lucid `wifiSettle`).
    pub fn observe_wifi(
        &mut self,
        network: Option<&NetworkStatus>,
        wifi_enabled: Option<bool>,
        now_ms: u64,
    ) -> Vec<OsdModel> {
        const ARM_MS: u64 = 4_000;
        const SETTLE_MS: u64 = 4_000;
        let live = wifi_live_state(network, wifi_enabled);
        if !self.toast_wifi {
            self.wifi_seeded_at_ms = Some(now_ms);
            self.wifi_announced = Some(live);
            self.wifi_pending = None;
            return Vec::new();
        }
        let Some(seeded_at) = self.wifi_seeded_at_ms else {
            self.wifi_seeded_at_ms = Some(now_ms);
            self.wifi_announced = Some(live);
            return Vec::new();
        };
        if now_ms.saturating_sub(seeded_at) < ARM_MS {
            self.wifi_announced = Some(live);
            self.wifi_pending = None;
            return Vec::new();
        }
        if self.wifi_pending.is_none() && self.wifi_announced.as_ref() == Some(&live) {
            return Vec::new();
        }
        if self
            .wifi_pending
            .as_ref()
            .is_none_or(|(pending, _)| pending != &live)
        {
            self.wifi_pending = Some((live, now_ms + SETTLE_MS));
            return Vec::new();
        }
        let Some((pending, due)) = self.wifi_pending.clone() else {
            return Vec::new();
        };
        if now_ms < due {
            return Vec::new();
        }
        self.wifi_pending = None;
        if self.wifi_announced.as_ref() == Some(&pending) {
            return Vec::new();
        }
        self.wifi_announced = Some(pending.clone());
        let model = match &pending {
            WifiAnnounced::Connected(name) => {
                OsdModel::new(OsdKind::Wifi, 100.0, false).with_custom_label(name)
            }
            WifiAnnounced::Disconnected => {
                OsdModel::new(OsdKind::Wifi, 100.0, true).with_custom_label("Disconnected")
            }
            WifiAnnounced::Off => {
                OsdModel::new(OsdKind::Wifi, 0.0, true).with_custom_label("Wi-Fi off")
            }
        };
        vec![model]
    }

    /// Records an optimistic audio value we just sent to wpctl so the next
    /// status snapshot does not trigger a duplicate OSD.
    pub fn record_audio(&mut self, kind: OsdKind, percent: u8, muted: bool) {
        let entry = Some((percent.min(100), muted));
        match kind {
            OsdKind::Volume => self.audio = entry,
            OsdKind::Microphone => self.mic = entry,
            OsdKind::Brightness => self.brightness = Some(percent.min(100)),
            OsdKind::CapsLock
            | OsdKind::NumLock
            | OsdKind::KeyboardLayout
            | OsdKind::KbdBacklight
            | OsdKind::Bluetooth
            | OsdKind::Wifi => {}
        }
    }
}

fn bt_connected_snaps(status: Option<&BluetoothStatus>) -> Vec<BtDeviceSnap> {
    let Some(status) = status else {
        return Vec::new();
    };
    if !status.powered {
        return Vec::new();
    }
    let mut snaps: Vec<BtDeviceSnap> = status
        .devices
        .iter()
        .map(|device| BtDeviceSnap {
            mac: device.mac.clone(),
            name: {
                let name = device.name.trim();
                if name.is_empty() {
                    device.mac.clone()
                } else {
                    name.to_owned()
                }
            },
            icon: bt_glyph_for(&device.name).to_owned(),
        })
        .collect();
    snaps.sort_by(|a, b| a.mac.cmp(&b.mac));
    snaps
}

fn bt_osd_model(device: &BtDeviceSnap, connected: bool) -> OsdModel {
    let model = OsdModel::new(
        OsdKind::Bluetooth,
        if connected { 100.0 } else { 0.0 },
        !connected,
    )
    .with_custom_label(&device.name);
    if device.icon.is_empty() {
        model
    } else {
        model.with_icon(&device.icon)
    }
}

/// Device glyph from its name, mirroring Lucid's `DeviceGlyph` kinds.
fn bt_glyph_for(name: &str) -> &'static str {
    let haystack = name.to_ascii_lowercase();
    if haystack.contains("headphone") || haystack.contains("headset") || haystack.contains("earbud")
    {
        "headphones"
    } else if haystack.contains("phone") || haystack.contains("tablet") {
        "smartphone"
    } else if haystack.contains("laptop") || haystack.contains("computer") {
        "laptop_chromebook"
    } else if haystack.contains("keyboard") {
        "keyboard"
    } else if haystack.contains("mouse") {
        "mouse"
    } else if haystack.contains("watch") {
        "watch"
    } else if haystack.contains("gamepad")
        || haystack.contains("controller")
        || haystack.contains("dualsense")
    {
        "sports_esports"
    } else if haystack.contains("speaker") {
        "speaker"
    } else {
        "bluetooth"
    }
}

fn wifi_live_state(network: Option<&NetworkStatus>, wifi_enabled: Option<bool>) -> WifiAnnounced {
    if wifi_enabled == Some(false) {
        return WifiAnnounced::Off;
    }
    if let Some(network) = network {
        if network.connected && network.kind == NetworkKind::Wifi {
            let name = network.label.trim();
            if !name.is_empty() {
                return WifiAnnounced::Connected(name.to_owned());
            }
        }
    }
    WifiAnnounced::Disconnected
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
    let card = osd_card_rect_for_model(model, screen_w, screen_h, look);
    let frame = OsdFrame::at_for_height(elapsed, look, card.h)?;
    // Never return None during the enter phase even at elapsed == 0; callers
    // rely on None to detect end-of-lifecycle and dismiss the OSD.
    if frame.opacity <= 0.0005 {
        return Some(Scene::new([0.0; 4]));
    }
    let mut local = Scene::new([0.0; 4]);
    let glass = look.glass_alpha.clamp(0.0, 1.0);
    let notch = look.osd_style == "notch";
    let top = look.osd_position.starts_with("top_");
    let radius = look.pill(card.h);
    let card_radii = if notch {
        match look.osd_position.as_str() {
            "top_left" => [0.0, 0.0, radius, 0.0],
            "top_right" => [0.0, 0.0, 0.0, radius],
            "bottom_left" => [0.0, radius, 0.0, 0.0],
            "bottom_right" => [radius, 0.0, 0.0, 0.0],
            _ if top => [0.0, 0.0, radius, radius],
            _ => [radius, radius, 0.0, 0.0],
        }
    } else {
        [radius; 4]
    };
    if look.bar.outline_width > 0.0 && !notch {
        let stroke = rgba(
            theme.outline_variant,
            look.bar.outline_opacity.clamp(0.15, 0.6),
        );
        // Draw the fill and border in one antialiased primitive so their
        // partially covered edge pixels aren't blended twice.
        local.outlined_round_rect_radii(
            card.x,
            card.y,
            card.w,
            card.h,
            card_radii,
            look.dp(look.bar.outline_width).max(1.0),
            rgba(theme.surface_container, glass),
            stroke,
        );
    } else {
        local.round_rect_radii(
            card.x,
            card.y,
            card.w,
            card.h,
            card_radii,
            rgba(theme.surface_container, glass),
        );
    }

    if model.segment_face() {
        paint_segment_face(&mut local, card, model, theme, look, visual);
    } else if model.toggle_face() {
        paint_toggle_face(&mut local, card, model, theme, look, visual);
    } else {
        paint_level_face(
            &mut local, card, model, theme, look, visual, screen_w, screen_h,
        );
    }

    let mut scene = Scene::new([0.0; 4]);
    let pivot = if notch {
        (card.cx(), card.bottom())
    } else {
        (card.cx(), card.cy())
    };
    scene.append_scaled_transformed(&local, pivot, frame.scale, (0.0, frame.rise), frame.opacity);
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
    let inactive = rgba(
        theme.surface_container_highest,
        look.glass_alpha.clamp(0.84, 0.94),
    );
    let handle_w = look
        .dp(4.0 + 2.0 * visual.hover_t - 4.0 * visual.drag_t)
        .max(look.dp(2.0));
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
        scene.circle(track.right() - look.dp(7.0), track.cy(), dot_r, active);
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
        icon_vcenter(track.cy(), icon_size * 1.18),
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
        FontFamily::Sans,
        TextAnchor::End,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.tabular = true;
    }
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
        icon_vcenter(cy, icon_size * 1.16),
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
    scene.icon_fill(visual.badge_active_t.clamp(0.0, 1.0));
    let readout = if lit {
        format!("{level}/{max}")
    } else {
        "Off".to_owned()
    };
    let readout_size = look.fs(15.0).max(11.0);
    let readout_x = card.right() - look.dp(16.0);
    let readout_w = look
        .dp(30.0)
        .max(readout.chars().count() as f32 * readout_size * 0.62);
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
        FontFamily::Sans,
        TextAnchor::End,
    );
    if let Some(last) = scene.texts.last_mut() {
        last.tabular = true;
    }
    let blocks_left = card.x + look.dp(16.0) + icon_size + look.dp(12.0);
    let blocks_right = readout_x - readout_w - look.dp(12.0);
    let blocks_w = (blocks_right - blocks_left).max(12.0);
    let gap = look.dp(4.0);
    let count = max as usize;
    let block_w = ((blocks_w - gap * (count.saturating_sub(1) as f32)) / count as f32).max(1.0);
    let full_h = look.dp(15.0).max(6.0);
    let rail_h = look.dp(4.0).max(2.0);
    let active_h = if lit { full_h } else { rail_h };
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
                rgba(
                    theme.surface_container_highest,
                    look.glass_alpha.clamp(0.84, 0.94),
                ),
            );
        }
    }
    let _ = (ink, active_h);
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
    let badge_off = rgba(
        theme.surface_container_highest,
        look.glass_alpha.clamp(0.84, 0.94),
    );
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
    let icon_ink = mix_rgba(
        rgba(theme.on_surface, 1.0),
        rgba(theme.on_primary, 1.0),
        active_t,
    );
    scene.text_anchored(
        badge_x + badge_size * 0.5,
        icon_vcenter(card.cy(), icon_size * 1.14),
        model.icon_name(),
        icon_size,
        400,
        icon_ink,
        FontFamily::Icons,
        TextAnchor::Center,
    );
    scene.icon_fill(active_t);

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
    let state_text = model
        .custom_label()
        .unwrap_or(if active { on_text } else { off_text });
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
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn osd_card_uses_glass_alpha_and_one_outlined_primitive() {
        let mut look = LookConfig::default();
        look.osd_style = "island".to_owned();
        look.glass_alpha = 0.32;
        look.bar.outline_width = 1.0;
        let timing = OsdTiming::for_look(&look);
        let model = OsdModel::new(OsdKind::Volume, 64.0, false);
        let scene = osd_scene(
            &model,
            &ThemePalette::default(),
            &look,
            timing.enter + 0.1,
            960.0,
            600.0,
        )
        .unwrap();
        assert!((scene.rects[0].fill[3] - 0.32).abs() < 0.001);
        assert!(scene.rects[0].border.is_some());
        look.glass_alpha = 1.0;
        let scene = osd_scene(
            &model,
            &ThemePalette::default(),
            &look,
            timing.enter + 0.1,
            960.0,
            600.0,
        )
        .unwrap();
        assert!((scene.rects[0].fill[3] - 1.0).abs() < 0.001);
    }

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
    fn idle_dim_and_undim_echoes_do_not_pop_brightness_osd() {
        let mut tracker = OsdStatusTracker::default();
        assert!(tracker.observe_brightness(Some(80)).is_none());
        // A real change still announces.
        let model = tracker.observe_brightness(Some(70)).unwrap();
        assert_eq!(model.kind, OsdKind::Brightness);
        assert_eq!(model.value, 70.0);

        // Idle dim to 10%: the poll seeing it must stay silent.
        tracker.suppress_brightness(10);
        assert!(tracker.observe_brightness(Some(10)).is_none());
        // Settled dim level: no change, no OSD.
        assert!(tracker.observe_brightness(Some(10)).is_none());

        // Undim restores 70 (sysfs may quantise to 69): also silent,
        // and suppression is consumed by the match.
        tracker.suppress_brightness(70);
        assert!(tracker.observe_brightness(Some(69)).is_none());

        // The next real change announces again.
        let model = tracker.observe_brightness(Some(75)).unwrap();
        assert_eq!(model.value, 75.0);
    }

    #[test]
    fn brightness_suppression_expires_without_its_echo() {
        let mut tracker = OsdStatusTracker::default();
        assert!(tracker.observe_brightness(Some(80)).is_none());
        tracker.suppress_brightness(10);
        // Values keep changing away from the expected echo; once the
        // bounded suppression lapses the change must surface.
        let mut announced = None;
        for value in [60u8, 55, 50, 45, 40, 35, 30, 25, 20] {
            announced = tracker.observe_brightness(Some(value));
        }
        assert_eq!(announced.map(|model| model.value), Some(20.0));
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
        // OSD read-outs use the interface font, never monospace.
        assert!(scene
            .texts
            .iter()
            .all(|text| text.family != FontFamily::Mono));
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

    #[test]
    fn active_osd_icons_morph_with_badge_transition() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let timing = OsdTiming::for_look(&look);

        // Toggle OSD: the existing badge_active_t tween drives the icon FILL axis.
        let mic = OsdModel::new(OsdKind::Microphone, 50.0, false);
        let mid = OsdVisualState {
            badge_active_t: 0.42,
            ..OsdVisualState::default()
        };
        let scene =
            osd_scene_with_state(&mic, &theme, &look, timing.enter + 0.1, 960.0, 600.0, &mid)
                .unwrap();
        let icon = scene.texts.iter().find(|text| text.text == "mic").unwrap();
        assert!((icon.icon_fill.unwrap() - 0.42).abs() < 1e-4);
        assert!(!icon.symbol_filled);

        // Static/settled toggle remains exactly filled, muted exactly outlined.
        let on = OsdVisualState {
            badge_active_t: 1.0,
            ..OsdVisualState::default()
        };
        let scene =
            osd_scene_with_state(&mic, &theme, &look, timing.enter + 0.1, 960.0, 600.0, &on)
                .unwrap();
        assert_eq!(
            scene
                .texts
                .iter()
                .find(|text| text.text == "mic")
                .unwrap()
                .icon_fill,
            Some(1.0)
        );
        let muted = OsdModel::new(OsdKind::Microphone, 0.0, true);
        let off = OsdVisualState::default();
        let scene = osd_scene_with_state(
            &muted,
            &theme,
            &look,
            timing.enter + 0.1,
            960.0,
            600.0,
            &off,
        )
        .unwrap();
        assert_eq!(
            scene
                .texts
                .iter()
                .find(|text| text.text == "mic_off")
                .unwrap()
                .icon_fill,
            Some(0.0)
        );

        // Keyboard-backlight segment face shares the same lit tween.
        let kbd = OsdModel::new(OsdKind::KbdBacklight, 50.0, false).with_kbd_max(3);
        let mid = OsdVisualState {
            badge_active_t: 0.5,
            ..OsdVisualState::default()
        };
        let scene =
            osd_scene_with_state(&kbd, &theme, &look, timing.enter + 0.1, 960.0, 600.0, &mid)
                .unwrap();
        let icon = scene
            .texts
            .iter()
            .find(|text| text.text == "keyboard")
            .unwrap();
        assert!((icon.icon_fill.unwrap() - 0.5).abs() < 1e-4);

        // The slider-face main icon stays a static filled icon (unchanged).
        let vol = OsdModel::new(OsdKind::Volume, 64.0, false);
        let scene = osd_scene(&vol, &theme, &look, timing.enter + 0.1, 960.0, 600.0).unwrap();
        let icon = scene
            .texts
            .iter()
            .find(|text| text.text == "volume_down")
            .unwrap();
        assert!(icon.symbol_filled);
        assert_eq!(icon.icon_fill, None);
    }

    #[test]
    fn brightness_worker_queues_without_blocking_and_coalesces_latest() {
        let (started_tx, started_rx) = mpsc::channel::<u8>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        struct ReleaseOnDrop(mpsc::Sender<()>);
        impl Drop for ReleaseOnDrop {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let release_guard = ReleaseOnDrop(release_tx.clone());
        let applied: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let thread_applied = Arc::clone(&applied);
        let pool = atomical::WorkerPool::new(atomical::WorkerPoolConfig {
            name: "test-brightness".to_owned(),
            threads: 1,
            max_queue: 16,
        });
        let coalescer: atomical::KeyedCoalescer<&'static str, u8> = atomical::KeyedCoalescer::new();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let send = |value: u8| {
            let started_tx = started_tx.clone();
            let release_rx = Arc::clone(&release_rx);
            let thread_applied = Arc::clone(&thread_applied);
            coalescer.push(&pool, "brightness", value, move |_, v| {
                let _ = started_tx.send(v);
                if v == 10 {
                    if let Ok(rx) = release_rx.lock() {
                        let _ = rx.recv();
                    }
                }
                thread_applied
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(v);
            });
            true
        };
        let queued = Instant::now();
        assert!(send(10));
        assert!(queued.elapsed() < Duration::from_millis(100));
        assert_eq!(
            started_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("worker should start applying first value"),
            10
        );
        let queued = Instant::now();
        for value in [20, 30, 40] {
            assert!(send(value));
        }
        assert!(
            queued.elapsed() < Duration::from_millis(100),
            "queueing brightness updates must not wait for the slow apply"
        );
        release_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let values = applied
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if values.last() == Some(&40) {
                assert_eq!(values.as_slice(), &[10u8, 40][..]);
                break;
            }
            drop(values);
            assert!(
                Instant::now() < deadline,
                "worker did not apply the coalesced latest brightness"
            );
            thread::sleep(Duration::from_millis(10));
        }
        drop(release_guard);
    }

    #[test]
    fn bluetooth_and_wifi_events_settle_then_announce_once() {
        use bwliss_shell::status::{BluetoothDevice, NetworkKind, NetworkStatus};
        let dev = |name: &str, mac: &str| BluetoothDevice {
            mac: mac.to_owned(),
            name: name.to_owned(),
            connected: true,
            paired: true,
        };
        let st = |devs: Vec<BluetoothDevice>| BluetoothStatus {
            powered: true,
            connected: devs.len(),
            devices: devs,
        };
        let mut tracker = OsdStatusTracker::default();
        // Seed at t=0: startup state is baseline, never announced.
        assert!(tracker.observe_bluetooth(Some(&st(vec![])), 0).is_empty());
        // Connect after arming: settles 1500ms, then announces once.
        assert!(tracker
            .observe_bluetooth(Some(&st(vec![dev("Headphones", "AA:BB")])), 5_000)
            .is_empty());
        assert!(tracker
            .observe_bluetooth(Some(&st(vec![dev("Headphones", "AA:BB")])), 6_000)
            .is_empty());
        let joined = tracker.observe_bluetooth(Some(&st(vec![dev("Headphones", "AA:BB")])), 6_600);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].kind, OsdKind::Bluetooth);
        assert_eq!(joined[0].custom_label(), Some("Headphones"));
        assert_eq!(joined[0].icon_name(), "headphones");
        assert!(joined[0].toggle_active());
        // Disconnect announces with the remembered name, inactive badge.
        assert!(tracker
            .observe_bluetooth(Some(&st(vec![])), 8_000)
            .is_empty());
        let left = tracker.observe_bluetooth(Some(&st(vec![])), 9_600);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].custom_label(), Some("Headphones"));
        assert!(!left[0].toggle_active());
        // Radio off drops everything at once: not news.
        tracker.observe_bluetooth(Some(&st(vec![dev("Mouse", "CC:DD")])), 11_000);
        assert_eq!(
            tracker
                .observe_bluetooth(Some(&st(vec![dev("Mouse", "CC:DD")])), 12_600)
                .len(),
            1
        );
        let off = BluetoothStatus {
            powered: false,
            connected: 0,
            devices: Vec::new(),
        };
        tracker.observe_bluetooth(Some(&off), 13_000);
        assert!(tracker.observe_bluetooth(Some(&off), 14_600).is_empty());

        // Wi-Fi: 4000ms settle on the network it ends up on.
        let net = |label: &str, connected: bool| NetworkStatus {
            connected,
            label: label.to_owned(),
            kind: NetworkKind::Wifi,
            signal: 80,
        };
        let mut tracker = OsdStatusTracker::default();
        assert!(tracker
            .observe_wifi(Some(&net("Home", true)), Some(true), 0)
            .is_empty());
        assert!(tracker
            .observe_wifi(Some(&net("Cafe", true)), Some(true), 5_000)
            .is_empty());
        assert!(tracker
            .observe_wifi(Some(&net("Cafe", true)), Some(true), 8_000)
            .is_empty());
        let joined = tracker.observe_wifi(Some(&net("Cafe", true)), Some(true), 9_100);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].kind, OsdKind::Wifi);
        assert_eq!(joined[0].custom_label(), Some("Cafe"));
        assert!(joined[0].toggle_active());
        assert!(tracker
            .observe_wifi(Some(&net("", false)), Some(true), 10_000)
            .is_empty());
        let disc = tracker.observe_wifi(Some(&net("", false)), Some(true), 14_100);
        assert_eq!(disc.len(), 1);
        assert_eq!(disc[0].custom_label(), Some("Disconnected"));
        assert!(!disc[0].toggle_active());
        tracker.observe_wifi(None, Some(false), 15_000);
        let off = tracker.observe_wifi(None, Some(false), 19_100);
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].custom_label(), Some("Wi-Fi off"));
        assert_eq!(off[0].value, 0.0);
    }
}
