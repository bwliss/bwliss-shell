// SPDX-License-Identifier: LicenseRef-Unknown
//! Native idle daemon model (`ext-idle-notify-v1` / KitWM idle inhibitor
//! oriented) with Lucid's IdlePage sequence:
//! idle seconds → dim → lock → DPMS off → suspend.
//!
//! [`IdleState::tick`] is pure: it never spawns processes or reads the clock.
//! Wayland integration feeds user activity, inhibitor objects, fullscreen /
//! media / AC facts and executes the returned [`IdleAction`]s.

use std::env;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::Scene;

/// Coarse timeout ladder from `Idle.qml` (`Idle.steps`), in seconds.
pub const IDLE_STEPS: [u32; 13] = [
    30, 60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 5400, 7200,
];
pub const IDLE_STEP_LABELS: [&str; 13] = [
    "30 sec", "1 min", "2 min", "3 min", "5 min", "10 min", "15 min", "20 min", "30 min", "45 min",
    "1 hour", "90 min", "2 hours",
];

const MAX_LUCID_PREFS_BYTES: u64 = 1024 * 1024;
const MAX_INHIBITORS: usize = 64;
const DEFAULT_DIM_LEVEL: u8 = 10;
const DEFAULT_DIM_AFTER: u32 = 120;
const DEFAULT_LOCK_AFTER: u32 = 600;
const DEFAULT_SCREEN_OFF_AFTER: u32 = 900;
const DEFAULT_SUSPEND_AFTER: u32 = 1800;

/// Nearest ladder index for a timeout in seconds (`Idle.stepIndex`).
pub fn step_index(sec: u32) -> usize {
    let mut best = 0usize;
    let mut dist = IDLE_STEPS[0].abs_diff(sec);
    for (i, step) in IDLE_STEPS.iter().enumerate().skip(1) {
        let d = step.abs_diff(sec);
        if d < dist {
            dist = d;
            best = i;
        }
    }
    best
}

/// Ladder value at an index (`Idle.stepAt`), clamped.
pub fn step_at(index: usize) -> u32 {
    IDLE_STEPS[index.min(IDLE_STEPS.len() - 1)]
}

/// Snaps a timeout to the ladder and clamps it to the supported range.
pub fn snap_timeout(sec: u32) -> u32 {
    step_at(step_index(
        sec.clamp(IDLE_STEPS[0], IDLE_STEPS[IDLE_STEPS.len() - 1]),
    ))
}

/// Human label for a timeout, as `Idle.durationText` formats it.
pub fn duration_text(sec: u32) -> String {
    if sec < 60 {
        return format!("{sec} sec");
    }
    let minutes = ((sec as f32) / 60.0).round() as u32;
    if minutes < 60 {
        return format!("{minutes} min");
    }
    let hours = minutes as f32 / 60.0;
    let h = hours.round();
    if (hours - h).abs() < 1e-6 {
        format!("{h} {}", if h == 1.0 { "hour" } else { "hours" })
    } else {
        format!("{hours:.1} hours")
    }
}

/// Idle timings and switches from Lucid `Prefs.qml` / `IdlePage.qml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdleConfig {
    pub enabled: bool,
    pub autostart: bool,
    pub keep_awake: bool,
    pub dim: bool,
    pub dim_after_secs: u32,
    /// Backlight level during dim, `1..=50` percent (`idleDimLevel`).
    pub dim_level_percent: u8,
    pub dim_keyboard: bool,
    pub lock: bool,
    pub lock_after_secs: u32,
    pub screen_off: bool,
    pub screen_off_after_secs: u32,
    pub suspend: bool,
    pub suspend_after_secs: u32,
    pub suspend_on_ac: bool,
    pub lock_before_sleep: bool,
    pub wake_after_sleep: bool,
    pub respect_inhibitors: bool,
    pub while_media: bool,
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            autostart: true,
            keep_awake: false,
            dim: true,
            dim_after_secs: DEFAULT_DIM_AFTER,
            dim_level_percent: DEFAULT_DIM_LEVEL,
            dim_keyboard: true,
            lock: true,
            lock_after_secs: DEFAULT_LOCK_AFTER,
            screen_off: true,
            screen_off_after_secs: DEFAULT_SCREEN_OFF_AFTER,
            suspend: false,
            suspend_after_secs: DEFAULT_SUSPEND_AFTER,
            suspend_on_ac: false,
            lock_before_sleep: true,
            wake_after_sleep: true,
            respect_inhibitors: true,
            while_media: true,
        }
    }
}

impl IdleConfig {
    /// Read-only Lucid prefs beneath `$HOME`, overlaid with Bwliss
    /// `Preferences.extra`.
    pub fn load(extra: &Map<String, Value>) -> Self {
        let mut config = Self::from_lucid_config();
        config.apply_object(extra);
        config
    }

    pub fn from_preferences(prefs: &bwliss_shell::preferences::Preferences) -> Self {
        Self::load(&prefs.extra)
    }

    /// Built-in defaults overlaid with extra keys only (no filesystem I/O).
    pub fn from_extra(extra: &Map<String, Value>) -> Self {
        let mut config = Self::default();
        config.apply_object(extra);
        config
    }

    /// Reads `~/.config/quickshell/lucidprefs/prefs.json` read-only, bounded.
    /// Never writes or creates Lucid files.
    pub fn from_lucid_config() -> Self {
        let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) else {
            return Self::default();
        };
        let home = PathBuf::from(home);
        if !home.is_absolute() {
            return Self::default();
        }
        Self::from_lucid_path(&home.join(".config/quickshell/lucidprefs/prefs.json"))
    }

    pub fn from_lucid_path(path: &Path) -> Self {
        match read_bounded(path) {
            Some(bytes) => Self::from_lucid_bytes(&bytes),
            None => Self::default(),
        }
    }

    pub fn from_lucid_bytes(bytes: &[u8]) -> Self {
        let mut config = Self::default();
        if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(bytes) {
            config.apply_object(&object);
        }
        config
    }

    /// Overlays Lucid preference keys from an object. Returns whether any
    /// recognized key changed.
    pub fn apply_object(&mut self, object: &Map<String, Value>) -> bool {
        let before = self.clone();
        let bool_key = |key: &str, out: &mut bool| {
            if let Some(value) = object.get(key).and_then(Value::as_bool) {
                *out = value;
            }
        };
        bool_key("idleEnabled", &mut self.enabled);
        bool_key("idleAutostart", &mut self.autostart);
        bool_key("idleKeepAwake", &mut self.keep_awake);
        bool_key("idleDim", &mut self.dim);
        bool_key("idleDimKeyboard", &mut self.dim_keyboard);
        bool_key("idleLock", &mut self.lock);
        bool_key("idleScreenOff", &mut self.screen_off);
        bool_key("idleSuspend", &mut self.suspend);
        bool_key("idleSuspendOnAc", &mut self.suspend_on_ac);
        bool_key("idleLockBeforeSleep", &mut self.lock_before_sleep);
        bool_key("idleWakeAfterSleep", &mut self.wake_after_sleep);
        bool_key("idleRespectInhibitors", &mut self.respect_inhibitors);
        bool_key("idleWhileMedia", &mut self.while_media);

        let number_key = |key: &str, out: &mut u32| {
            if let Some(value) = object.get(key).and_then(Value::as_f64) {
                if value.is_finite() {
                    let snapped = snap_timeout(value.clamp(0.0, 86_400.0) as u32);
                    *out = snapped;
                }
            }
        };
        number_key("idleDimAfter", &mut self.dim_after_secs);
        number_key("idleLockAfter", &mut self.lock_after_secs);
        number_key("idleScreenOffAfter", &mut self.screen_off_after_secs);
        number_key("idleSuspendAfter", &mut self.suspend_after_secs);
        if let Some(level) = object.get("idleDimLevel").and_then(Value::as_f64) {
            if level.is_finite() {
                self.dim_level_percent = (level.round() as i64).clamp(1, 50) as u8;
            }
        }
        *self != before
    }

    /// Enabled stages in `Idle.qml` ladder order.
    pub fn stages(&self, caps: &IdleCapabilities) -> Vec<IdleStage> {
        let mut stages = Vec::with_capacity(4);
        if self.dim && caps.has_backlight {
            stages.push(IdleStage {
                kind: IdleStageKind::Dim,
                name: "Dim",
                after_secs: self.dim_after_secs,
            });
        }
        if self.lock {
            stages.push(IdleStage {
                kind: IdleStageKind::Lock,
                name: "Lock",
                after_secs: self.lock_after_secs,
            });
        }
        if self.screen_off {
            stages.push(IdleStage {
                kind: IdleStageKind::ScreenOff,
                name: "Screen off",
                after_secs: self.screen_off_after_secs,
            });
        }
        if self.suspend {
            stages.push(IdleStage {
                kind: IdleStageKind::Suspend,
                name: "Suspend",
                after_secs: self.suspend_after_secs,
            });
        }
        stages
    }

    /// True when a later stage is set to fire at or before an earlier one.
    pub fn out_of_order(&self, caps: &IdleCapabilities) -> bool {
        let stages = self.stages(caps);
        stages
            .windows(2)
            .any(|pair| pair[1].after_secs <= pair[0].after_secs)
    }

    /// Summary line matching `Idle.qml`'s `summary`.
    pub fn summary(&self, caps: &IdleCapabilities) -> String {
        if !self.enabled {
            return "Turned off — this machine never goes idle on its own".into();
        }
        if self.keep_awake {
            return "Paused — keep awake is on".into();
        }
        let stages = self.stages(caps);
        if stages.is_empty() {
            return "Watching, but nothing is set to happen".into();
        }
        format!(
            "Watching — {} {}",
            stages.len(),
            if stages.len() == 1 { "step" } else { "steps" }
        )
    }
}

fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_LUCID_PREFS_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LUCID_PREFS_BYTES {
        return None;
    }
    Some(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleStageKind {
    Dim,
    Lock,
    ScreenOff,
    Suspend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleStage {
    pub kind: IdleStageKind,
    pub name: &'static str,
    pub after_secs: u32,
}

/// Hardware facts probed once by the integration (backlight devices, battery,
/// AC online file). Defaults assume a backlight and no battery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdleCapabilities {
    pub has_backlight: bool,
    pub has_kbd_backlight: bool,
    pub has_battery: bool,
    /// `Some(true)` when mains power is online; `None` when unknown or absent.
    pub ac_online: Option<bool>,
}

impl Default for IdleCapabilities {
    fn default() -> Self {
        Self {
            has_backlight: true,
            has_kbd_backlight: false,
            has_battery: false,
            ac_online: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InhibitScope {
    Idle,
    Lock,
    Suspend,
    All,
}

impl InhibitScope {
    /// Parses a logind `what` list such as `"idle:sleep"` or `"handle-lid-switch"`.
    pub fn from_logind_what(what: &str) -> Self {
        let has = |token: &str| what.split(':').any(|part| part.trim() == token);
        if has("idle") {
            Self::Idle
        } else if has("sleep") || has("suspend") {
            Self::Suspend
        } else if has("lock") {
            Self::Lock
        } else {
            Self::All
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inhibitor {
    pub id: String,
    pub scope: InhibitScope,
    /// Optional expiry (Wayland `ext-idle-notify-v1` one-shot inhibitors).
    pub expires_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleAction {
    Dim,
    Undim,
    Lock,
    DpmsOff,
    DpmsOn,
    Suspend,
    Notify,
}

/// Pure idle daemon state: timers, latches, inhibitors and exclusions.
#[derive(Clone, Debug, PartialEq)]
pub struct IdleState {
    pub config: IdleConfig,
    pub caps: IdleCapabilities,
    pub last_activity_ms: u64,
    pub dimmed: bool,
    pub screen_locked: bool,
    pub dpms_off: bool,
    pub suspended: bool,
    pub media_playing: bool,
    pub fullscreen: bool,
    pub inhibitors: Vec<Inhibitor>,
    fired_dim: bool,
    fired_lock: bool,
    fired_dpms: bool,
    fired_suspend: bool,
    pub last_notice: Option<String>,
    last_notice_ms: Option<u64>,
}

impl Default for IdleState {
    fn default() -> Self {
        Self::new(IdleConfig::default(), IdleCapabilities::default(), 0)
    }
}

impl IdleState {
    pub fn new(config: IdleConfig, caps: IdleCapabilities, now_ms: u64) -> Self {
        Self {
            config,
            caps,
            last_activity_ms: now_ms,
            dimmed: false,
            screen_locked: false,
            dpms_off: false,
            suspended: false,
            media_playing: false,
            fullscreen: false,
            inhibitors: Vec::new(),
            fired_dim: false,
            fired_lock: false,
            fired_dpms: false,
            fired_suspend: false,
            last_notice: None,
            last_notice_ms: None,
        }
    }

    /// The backlight percent currently in force while dimmed.
    pub fn dim_level_percent(&self) -> u8 {
        if self.dimmed {
            self.config.dim_level_percent.clamp(1, 50)
        } else {
            100
        }
    }

    pub fn add_inhibitor(&mut self, inhibitor: Inhibitor) {
        self.inhibitors
            .retain(|existing| existing.id != inhibitor.id);
        if self.inhibitors.len() >= MAX_INHIBITORS {
            // Drop the oldest entry; the set stays bounded no matter how many
            // clients create idle inhibitors.
            self.inhibitors.remove(0);
        }
        self.inhibitors.push(inhibitor);
    }

    pub fn remove_inhibitor(&mut self, id: &str) -> bool {
        let before = self.inhibitors.len();
        self.inhibitors.retain(|inhibitor| inhibitor.id != id);
        self.inhibitors.len() != before
    }

    fn prune_inhibitors(&mut self, now_ms: u64) {
        self.inhibitors
            .retain(|inhibitor| inhibitor.expires_at_ms.is_none_or(|end| end > now_ms));
    }

    fn active_inhibitor(&self, scope: InhibitScope) -> bool {
        self.inhibitors.iter().any(|inhibitor| {
            matches!(inhibitor.scope, InhibitScope::All) || inhibitor.scope == scope
        })
    }

    fn idle_paused(&self) -> bool {
        !self.config.enabled || self.config.keep_awake
    }

    /// `idleRespectInhibitors`: an active idle inhibitor or a fullscreen window
    /// keeps the machine awake and restarts the countdown.
    fn idle_held(&self) -> bool {
        self.config.respect_inhibitors
            && (self.fullscreen || self.active_inhibitor(InhibitScope::Idle))
    }

    fn reset_stage_latches(&mut self) {
        self.fired_dim = false;
        self.fired_lock = false;
        self.fired_dpms = false;
        self.fired_suspend = false;
    }

    fn note(&mut self, now_ms: u64, look: &LookConfig, text: impl Into<String>) -> Vec<IdleAction> {
        let cooldown = if look.motion_scale.is_finite() {
            look.ms(8_000.0).max(1_000.0) as u64
        } else {
            8_000
        };
        if self
            .last_notice_ms
            .is_some_and(|last| now_ms.saturating_sub(last) < cooldown)
        {
            return Vec::new();
        }
        self.last_notice = Some(text.into());
        self.last_notice_ms = Some(now_ms);
        vec![IdleAction::Notify]
    }

    /// True while any inhibitor or fullscreen exclusion currently holds idle.
    pub fn is_held(&self) -> bool {
        self.idle_held()
    }

    pub fn set_locked(&mut self, locked: bool) {
        self.screen_locked = locked;
        if locked {
            self.fired_lock = true;
        }
    }

    pub fn set_media_playing(&mut self, playing: bool) {
        self.media_playing = playing;
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool, now_ms: u64) {
        if self.fullscreen != fullscreen {
            self.fullscreen = fullscreen;
            if fullscreen {
                // reset after the tick handles the held state; harmless here.
                let _ = now_ms;
            }
        }
    }

    pub fn set_ac_online(&mut self, ac_online: Option<bool>) {
        self.caps.ac_online = ac_online;
    }

    /// Keep-awake toggle (caffeine). Either way the idle countdown restarts.
    pub fn set_keep_awake(
        &mut self,
        keep_awake: bool,
        now_ms: u64,
        look: &LookConfig,
    ) -> Vec<IdleAction> {
        if self.config.keep_awake == keep_awake {
            return Vec::new();
        }
        self.config.keep_awake = keep_awake;
        self.last_activity_ms = now_ms;
        self.reset_stage_latches();
        if keep_awake {
            let mut actions = Vec::new();
            if self.dimmed {
                self.dimmed = false;
                actions.push(IdleAction::Undim);
            }
            if self.dpms_off {
                self.dpms_off = false;
                actions.push(IdleAction::DpmsOn);
            }
            let _ = look;
            actions
        } else {
            Vec::new()
        }
    }

    /// User input at `now_ms`: wakes dim/DPMS and restarts the countdown.
    /// A manual lock stays engaged.
    pub fn activity(&mut self, now_ms: u64, _look: &LookConfig) -> Vec<IdleAction> {
        self.last_activity_ms = now_ms;
        self.reset_stage_latches();
        if self.screen_locked {
            self.fired_lock = true;
        }
        let mut actions = Vec::new();
        if self.dimmed {
            self.dimmed = false;
            actions.push(IdleAction::Undim);
        }
        if self.dpms_off {
            self.dpms_off = false;
            actions.push(IdleAction::DpmsOn);
        }
        actions
    }

    /// Resume from suspend: optionally wakes the panel (`idleWakeAfterSleep`)
    /// and restores brightness; the idle countdown restarts.
    pub fn wake_from_suspend(&mut self, now_ms: u64, _look: &LookConfig) -> Vec<IdleAction> {
        let was_suspended = self.suspended;
        self.suspended = false;
        self.last_activity_ms = now_ms;
        self.reset_stage_latches();
        if self.screen_locked {
            self.fired_lock = true;
        }
        let mut actions = Vec::new();
        if was_suspended && !self.config.wake_after_sleep {
            // Wait for a real key press instead of lighting the panel eagerly.
            return actions;
        }
        if self.dimmed {
            self.dimmed = false;
            actions.push(IdleAction::Undim);
        }
        if self.dpms_off {
            self.dpms_off = false;
            actions.push(IdleAction::DpmsOn);
        }
        actions
    }

    /// Pure timer evaluation. Returns ordered actions for the caller to run.
    pub fn tick(&mut self, now_ms: u64, look: &LookConfig) -> Vec<IdleAction> {
        self.prune_inhibitors(now_ms);
        if self.suspended || self.idle_paused() {
            return Vec::new();
        }
        if self.idle_held() {
            // Inhibited / fullscreen: acts as continuous activity.
            self.last_activity_ms = now_ms;
            self.reset_stage_latches();
            let mut actions = Vec::new();
            if self.dimmed {
                self.dimmed = false;
                actions.push(IdleAction::Undim);
            }
            if self.dpms_off {
                self.dpms_off = false;
                actions.push(IdleAction::DpmsOn);
            }
            return actions;
        }

        let idle_secs = now_ms.saturating_sub(self.last_activity_ms) / 1_000;
        let idle_secs_u32 = idle_secs.min(u64::from(u32::MAX)) as u32;
        let mut actions = Vec::new();
        let media_guard = self.config.while_media && self.media_playing;

        // Dim stage.
        if self.config.dim
            && self.caps.has_backlight
            && !self.fired_dim
            && self.config.dim_after_secs <= idle_secs_u32
        {
            self.fired_dim = true;
            if !media_guard && !self.dimmed {
                self.dimmed = true;
                actions.push(IdleAction::Dim);
            }
        }

        // Lock stage (deferred while a lock-scoped inhibitor is held).
        let lock_due = self.config.lock
            && !self.fired_lock
            && self.config.lock_after_secs <= idle_secs_u32
            && !(self.config.respect_inhibitors && self.active_inhibitor(InhibitScope::Lock));
        if lock_due {
            self.fired_lock = true;
            if !media_guard && !self.screen_locked {
                self.screen_locked = true;
                actions.push(IdleAction::Lock);
            }
        }

        // DPMS off stage.
        if self.config.screen_off
            && !self.fired_dpms
            && self.config.screen_off_after_secs <= idle_secs_u32
        {
            self.fired_dpms = true;
            if !media_guard && !self.dpms_off {
                self.dpms_off = true;
                actions.push(IdleAction::DpmsOff);
            }
        }

        // Suspend stage (last, with battery/AC exclusions and lock-before-sleep).
        if self.config.suspend
            && !self.fired_suspend
            && self.config.suspend_after_secs <= idle_secs_u32
        {
            let suspend_inhibited =
                self.config.respect_inhibitors && self.active_inhibitor(InhibitScope::Suspend);
            if !suspend_inhibited {
                self.fired_suspend = true;
                let on_ac_battery_only = self.caps.has_battery
                    && self.caps.ac_online == Some(true)
                    && !self.config.suspend_on_ac;
                if on_ac_battery_only {
                    actions.extend(self.note(
                        now_ms,
                        look,
                        "Suspend skipped — running on mains power",
                    ));
                } else if media_guard {
                    actions.extend(self.note(
                        now_ms,
                        look,
                        "Suspend skipped — something is still playing",
                    ));
                } else {
                    if self.config.lock_before_sleep && !self.screen_locked {
                        self.screen_locked = true;
                        self.fired_lock = true;
                        actions.push(IdleAction::Lock);
                    }
                    self.suspended = true;
                    actions.push(IdleAction::Suspend);
                }
            }
        }

        actions
    }
}

// ---------------------------------------------------------------------------
// Minimal status summary scene (optional overlay for idle / caffeine changes)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct IdleStatusUi {
    pub scene: Scene,
    pub rect: Rect,
}

/// Small pill showing the idle summary, used by settings/IPC previews.
pub fn build_idle_status_ui(
    config: &IdleConfig,
    caps: &IdleCapabilities,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
) -> IdleStatusUi {
    use crate::render::{icon_vcenter, text_vcenter, with_alpha, FontFamily, Rgba, TextAnchor};

    fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
        [
            f32::from(rgb[0]) / 255.0,
            f32::from(rgb[1]) / 255.0,
            f32::from(rgb[2]) / 255.0,
            alpha.clamp(0.0, 1.0),
        ]
    }

    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        1920.0
    };
    let height = if height.is_finite() && height > 0.0 {
        height
    } else {
        1080.0
    };
    let summary = config.summary(caps);
    let text_size = look.fs(13.0).max(10.0);
    let pad_x = look.dp(18.0);
    let pill_h = look.dp(48.0);
    let pill_w = (summary.chars().count() as f32 * text_size * 0.55 + pad_x * 2.0)
        .min(width - look.dp(32.0));
    let rect = Rect {
        x: ((width - pill_w) * 0.5).round(),
        y: height - look.dp(84.0) - pill_h,
        w: pill_w,
        h: pill_h,
    };
    let mut scene = Scene::new([0.0; 4]);
    scene.outlined_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        look.pill(rect.h),
        1.0,
        with_alpha(
            rgba(theme.surface_container, 1.0),
            look.glass_alpha.max(0.85),
        ),
        with_alpha(rgba(theme.outline_variant, 1.0), 0.45),
    );
    let icon = if config.enabled && !config.keep_awake {
        "bedtime"
    } else {
        "light_mode"
    };
    scene.text(
        rect.x + pad_x,
        icon_vcenter(rect.cy(), text_size),
        icon,
        look.dp(18.0),
        400,
        rgba(theme.primary, 1.0),
        FontFamily::Icons,
    );
    scene.text(
        rect.x + pad_x + look.dp(28.0),
        text_vcenter(rect.cy(), text_size),
        summary,
        text_size,
        500,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    let _ = TextAnchor::Start;
    IdleStatusUi { scene, rect }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg() -> IdleConfig {
        IdleConfig {
            enabled: true,
            ..IdleConfig::default()
        }
    }

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn defaults_match_lucid_prefs() {
        let c = IdleConfig::default();
        assert!(!c.enabled);
        assert!(c.autostart);
        assert!(!c.keep_awake);
        assert!(c.dim);
        assert_eq!(c.dim_after_secs, 120);
        assert_eq!(c.dim_level_percent, 10);
        assert!(c.dim_keyboard);
        assert!(c.lock);
        assert_eq!(c.lock_after_secs, 600);
        assert!(c.screen_off);
        assert_eq!(c.screen_off_after_secs, 900);
        assert!(!c.suspend);
        assert_eq!(c.suspend_after_secs, 1800);
        assert!(!c.suspend_on_ac);
        assert!(c.lock_before_sleep);
        assert!(c.wake_after_sleep);
        assert!(c.respect_inhibitors);
        assert!(c.while_media);
        assert_eq!(step_at(0), 30);
        assert_eq!(step_at(99), 7200);
        assert_eq!(IDLE_STEP_LABELS.len(), IDLE_STEPS.len());
        assert_eq!(step_index(119), 2);
        assert_eq!(snap_timeout(700), 600);
        assert_eq!(duration_text(30), "30 sec");
        assert_eq!(duration_text(600), "10 min");
        assert_eq!(duration_text(3600), "1 hour");
        assert_eq!(duration_text(5400), "1.5 hours");
    }

    #[test]
    fn config_loads_from_lucid_bytes_and_extra_overlay() {
        let lucid = json!({
            "idleEnabled": true,
            "idleDimAfter": 777,
            "idleDimLevel": 99,
            "idleLock": false,
            "idleSuspend": true,
            "idleSuspendAfter": 1200,
            "idleRespectInhibitors": false,
            "idleWhileMedia": false,
            "unknown": 5
        });
        let bytes = serde_json::to_vec(&lucid).unwrap();
        let mut c = IdleConfig::from_lucid_bytes(&bytes);
        assert!(c.enabled);
        assert_eq!(c.dim_after_secs, 900); // snapped 777 -> 900? nearest is 900? 777 vs 600/900 => 900 (123) vs 600 (177)
        assert_eq!(c.dim_level_percent, 50);
        assert!(!c.lock);
        assert!(c.suspend);
        assert_eq!(c.suspend_after_secs, 1200);
        assert!(!c.respect_inhibitors);
        assert!(!c.while_media);

        let extra = map(json!({
            "idleDimAfter": 100,
            "idleLock": true,
            "idleDimLevel": 0
        }));
        let c2 = IdleConfig::from_extra(&extra);
        assert_eq!(c2.dim_after_secs, 120);
        assert!(c2.lock);
        assert_eq!(c2.dim_level_percent, 1);
        assert!(!c2.enabled);
        assert!(IdleConfig::from_lucid_bytes(b"not json").enabled == false);
        let _ = c.apply_object(&map(json!({"idleEnabled": false})));
        assert!(!c.enabled);
    }

    #[test]
    fn sequence_fires_dim_lock_dpms_suspend_in_order() {
        let mut config = cfg();
        config.suspend = true;
        let caps = IdleCapabilities::default();
        let look = LookConfig::default();
        let mut state = IdleState::new(config, caps, 0);
        assert!(state.tick(119_000, &look).is_empty());
        assert_eq!(state.tick(120_000, &look), vec![IdleAction::Dim]);
        assert!(state.dimmed);
        assert_eq!(state.dim_level_percent(), 10);
        assert!(state.tick(120_001, &look).is_empty());
        assert_eq!(state.tick(600_000, &look), vec![IdleAction::Lock]);
        assert!(state.screen_locked);
        assert_eq!(state.tick(900_000, &look), vec![IdleAction::DpmsOff]);
        assert!(state.dpms_off);
        // Suspend stage: lock_before_sleep already satisfied.
        assert_eq!(state.tick(1_800_000, &look), vec![IdleAction::Suspend]);
        assert!(state.suspended);
        // While suspended nothing else fires.
        assert!(state.tick(5_000_000, &look).is_empty());
    }

    #[test]
    fn activity_wakes_and_restarts_cycle() {
        let mut config = cfg();
        config.suspend = false;
        let look = LookConfig::default();
        let mut state = IdleState::new(config, IdleCapabilities::default(), 0);
        state.tick(900_000, &look);
        assert!(state.dimmed && state.dpms_off && state.screen_locked);
        let wake = state.activity(1_000_000, &look);
        assert_eq!(wake, vec![IdleAction::Undim, IdleAction::DpmsOn]);
        assert!(!state.dimmed && !state.dpms_off);
        // Manual lock survives activity.
        assert!(state.screen_locked);
        assert!(state.tick(1_119_999, &look).is_empty());
        assert_eq!(state.tick(1_120_000, &look), vec![IdleAction::Dim]);
        // Lock stage does not re-fire because the screen is still locked.
        assert!(state.tick(1_600_000, &look).is_empty());
        // DPMS off fires at 900 s idle.
        let acts = state.tick(1_900_000, &look);
        assert_eq!(acts, vec![IdleAction::DpmsOff]);
    }

    #[test]
    fn inhibitors_and_fullscreen_pause_idle() {
        let mut config = cfg();
        config.suspend = true;
        let look = LookConfig::default();
        let mut state = IdleState::new(config, IdleCapabilities::default(), 0);
        state.tick(50_000, &look);
        state.add_inhibitor(Inhibitor {
            id: "video".into(),
            scope: InhibitScope::Idle,
            expires_at_ms: Some(300_000),
        });
        assert!(state.is_held());
        assert!(state.tick(250_000, &look).is_empty());
        assert!(state.tick(299_000, &look).is_empty());
        // Inhibitor expired at 300s; countdown restarted at 299s -> dim at 419s.
        assert!(state.tick(300_500, &look).is_empty());
        assert!(state.tick(418_000, &look).is_empty());
        assert_eq!(state.tick(419_000, &look), vec![IdleAction::Dim]);

        // Fullscreen behaves as an exclusion under respectInhibitors.
        state.activity(500_000, &look);
        state.set_fullscreen(true, 500_000);
        assert!(state.tick(5_000_000, &look).is_empty());
        state.set_fullscreen(false, 5_000_000);
        assert!(state.tick(5_119_000, &look).is_empty());
        assert_eq!(state.tick(5_120_000, &look), vec![IdleAction::Dim]);

        // respect_inhibitors = false ignores both.
        state.config.respect_inhibitors = false;
        state.activity(6_000_000, &look);
        state.add_inhibitor(Inhibitor {
            id: "other".into(),
            scope: InhibitScope::All,
            expires_at_ms: None,
        });
        state.set_fullscreen(true, 6_000_000);
        assert_eq!(state.tick(6_120_000, &look), vec![IdleAction::Dim]);
    }

    #[test]
    fn keep_awake_wakes_and_pauses() {
        let look = LookConfig::default();
        let mut state = IdleState::new(cfg(), IdleCapabilities::default(), 0);
        state.tick(130_000, &look);
        assert!(state.dimmed);
        let acts = state.set_keep_awake(true, 200_000, &look);
        assert_eq!(acts, vec![IdleAction::Undim]);
        assert!(state.tick(10_000_000, &look).is_empty());
        assert_eq!(
            state.config.summary(&state.caps),
            "Paused — keep awake is on"
        );
        state.set_keep_awake(false, 10_100_000, &look);
        assert!(state.tick(10_219_000, &look).is_empty());
        assert_eq!(state.tick(10_220_000, &look), vec![IdleAction::Dim]);
        state.config.enabled = false;
        state.activity(11_000_000, &look);
        assert!(state.tick(20_000_000, &look).is_empty());
    }

    #[test]
    fn media_guard_skips_each_stage_once() {
        let mut config = cfg();
        config.suspend = true;
        let look = LookConfig::default();
        let mut state = IdleState::new(config, IdleCapabilities::default(), 0);
        state.set_media_playing(true);
        // Each due stage is consumed without acting while media plays.
        assert!(state.tick(120_000, &look).is_empty());
        assert!(!state.dimmed);
        assert!(state.tick(600_000, &look).is_empty());
        assert!(!state.screen_locked);
        assert!(state.tick(900_000, &look).is_empty());
        assert!(!state.dpms_off);
        let notify = state.tick(1_800_000, &look);
        assert_eq!(notify, vec![IdleAction::Notify]);
        assert!(state.last_notice.as_deref().unwrap().contains("playing"));
        assert!(!state.suspended);
        // Stopping playback later does not replay consumed stages.
        state.set_media_playing(false);
        assert!(state.tick(1_900_000, &look).is_empty());
    }

    #[test]
    fn suspend_on_battery_only_and_lock_before_sleep() {
        let mut config = cfg();
        config.lock = false; // lock_before_sleep must still lock before suspend
        config.screen_off = false;
        config.dim = false;
        config.suspend = true;
        config.lock_before_sleep = true;
        let caps = IdleCapabilities {
            has_backlight: true,
            has_kbd_backlight: false,
            has_battery: true,
            ac_online: Some(true),
        };
        let look = LookConfig::default();
        let mut state = IdleState::new(config, caps, 0);
        let acts = state.tick(1_800_000, &look);
        assert_eq!(acts, vec![IdleAction::Notify]);
        assert!(!state.suspended);
        assert!(!state.screen_locked);
        // Once on battery, suspend runs and locks first.
        state.set_ac_online(Some(false));
        state.activity(2_000_000, &look);
        let acts = state.tick(3_800_000, &look);
        assert_eq!(acts, vec![IdleAction::Lock, IdleAction::Suspend]);
        assert!(state.screen_locked && state.suspended);
        // Wake with idleWakeAfterSleep turns panel back on.
        state.dpms_off = true;
        let wake = state.wake_from_suspend(4_000_000, &look);
        assert_eq!(wake, vec![IdleAction::DpmsOn]);
        assert!(!state.suspended && !state.dpms_off);
    }

    #[test]
    fn wake_without_wake_after_sleep_waits_for_input() {
        let mut config = cfg();
        config.suspend = true;
        config.wake_after_sleep = false;
        config.dim = false;
        let look = LookConfig::default();
        let mut state = IdleState::new(config, IdleCapabilities::default(), 0);
        state.tick(900_000, &look);
        assert!(state.dpms_off);
        assert_eq!(state.tick(1_800_000, &look), vec![IdleAction::Suspend]);
        let wake = state.wake_from_suspend(2_000_000, &look);
        assert!(wake.is_empty());
        assert!(state.dpms_off);
        assert_eq!(state.activity(2_000_100, &look), vec![IdleAction::DpmsOn]);
    }

    #[test]
    fn lock_and_suspend_scoped_inhibitors_defer_stages() {
        let mut config = cfg();
        config.suspend = true;
        config.dim = false;
        config.screen_off = false;
        let look = LookConfig::default();
        let mut state = IdleState::new(config, IdleCapabilities::default(), 0);
        state.add_inhibitor(Inhibitor {
            id: "sleep-block".into(),
            scope: InhibitScope::Suspend,
            expires_at_ms: None,
        });
        // Lock still fires at 600s; suspend at 1800s is deferred.
        assert_eq!(state.tick(600_000, &look), vec![IdleAction::Lock]);
        assert!(state.tick(1_800_000, &look).is_empty());
        assert!(!state.suspended);
        assert!(state.remove_inhibitor("sleep-block"));
        assert_eq!(state.tick(1_900_000, &look), vec![IdleAction::Suspend]);
    }

    #[test]
    fn inhibitor_set_is_bounded_and_expires() {
        let look = LookConfig::default();
        let mut state = IdleState::new(cfg(), IdleCapabilities::default(), 0);
        for i in 0..200 {
            state.add_inhibitor(Inhibitor {
                id: format!("client-{i}"),
                scope: InhibitScope::Idle,
                expires_at_ms: None,
            });
        }
        assert!(state.inhibitors.len() <= MAX_INHIBITORS);
        let _ = state.tick(50_000, &look);
        state.add_inhibitor(Inhibitor {
            id: "short".into(),
            scope: InhibitScope::Idle,
            expires_at_ms: Some(60_000),
        });
        assert!(state.inhibitors.iter().any(|i| i.id == "short"));
        state.tick(70_000, &look);
        assert!(!state.inhibitors.iter().any(|i| i.id == "short"));
        assert_eq!(InhibitScope::from_logind_what("idle"), InhibitScope::Idle);
        assert_eq!(
            InhibitScope::from_logind_what("sleep"),
            InhibitScope::Suspend
        );
        assert_eq!(InhibitScope::from_logind_what("lock"), InhibitScope::Lock);
    }

    #[test]
    fn stages_order_and_status_scene() {
        let mut config = cfg();
        config.lock_after_secs = 300;
        config.dim_after_secs = 600;
        let caps = IdleCapabilities::default();
        assert!(config.out_of_order(&caps));
        assert_eq!(config.stages(&caps).len(), 3);
        assert!(config.summary(&caps).starts_with("Watching — 3 steps"));
        config.lock_after_secs = 600;
        config.dim_after_secs = 120;
        assert!(!config.out_of_order(&caps));
        let no_backlight = IdleCapabilities {
            has_backlight: false,
            ..caps
        };
        assert_eq!(config.stages(&no_backlight).len(), 2);

        let ui = build_idle_status_ui(
            &config,
            &caps,
            &ThemePalette::default(),
            &LookConfig::default(),
            1280.0,
            720.0,
        );
        assert!(ui.rect.w > 0.0 && ui.rect.h > 0.0);
        assert!(!ui.scene.texts.is_empty());
    }
}
