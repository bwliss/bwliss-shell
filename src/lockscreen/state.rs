// SPDX-License-Identifier: LicenseRef-Unknown
//! Lock screen state models and actions.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockPhase {
    Idle,
    Checking,
    Prompting,
    Failed,
    Error,
    Granted,
}

impl LockPhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::Prompting => "prompting",
            Self::Failed => "failed",
            Self::Error => "error",
            Self::Granted => "granted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockStatusKind {
    None,
    Info,
    Error,
    Good,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockUser {
    pub username: String,
    pub display_name: String,
    pub initials: String,
    /// Avatar file/URL; the scene falls back to initials when unset/unloaded.
    pub avatar: Option<String>,
}

pub fn initials_for(display_name: &str, username: &str) -> String {
    let mut letters: Vec<char> = display_name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect();
    if letters.len() < 2 {
        if display_name.trim().chars().count() >= 2 {
            letters = display_name
                .trim()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .collect();
        } else {
            letters = username
                .trim()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .collect();
        }
    }
    let text: String = letters.into_iter().collect();
    if text.is_empty() {
        "?".into()
    } else {
        text.to_uppercase()
    }
}

impl LockUser {
    pub fn new(username: impl Into<String>, display_name: impl Into<String>) -> Self {
        let username = username.into();
        let display_name = display_name.into();
        let initials = initials_for(&display_name, &username);
        Self {
            username,
            display_name,
            initials,
            avatar: None,
        }
    }

    pub fn from_username(username: impl Into<String>) -> Self {
        let username = username.into();
        let display = if username.is_empty() {
            String::new()
        } else {
            username.clone()
        };
        Self::new(username, display)
    }

    pub fn first_name(&self) -> &str {
        self.display_name
            .split_whitespace()
            .next()
            .unwrap_or(&self.display_name)
    }
}

impl Default for LockUser {
    fn default() -> Self {
        Self::from_username("")
    }
}

#[derive(Clone, Debug)]
pub struct LockMedia {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_secs: f32,
    pub length_secs: f32,
    pub can_previous: bool,
    pub can_next: bool,
    pub art: Option<std::sync::Arc<glint::icons::IconAsset>>,
}

impl PartialEq for LockMedia {
    fn eq(&self, other: &Self) -> bool {
        self.title == other.title
            && self.artist == other.artist
            && self.playing == other.playing
            && self.position_secs == other.position_secs
            && self.length_secs == other.length_secs
            && self.can_previous == other.can_previous
            && self.can_next == other.can_next
            && self.art.as_ref().map(|asset| &asset.key)
                == other.art.as_ref().map(|asset| &asset.key)
    }
}

impl LockMedia {
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            artist: artist.into(),
            playing: false,
            position_secs: 0.0,
            length_secs: 0.0,
            can_previous: true,
            can_next: true,
            art: None,
        }
    }

    pub fn progress(&self) -> f32 {
        if self.length_secs.is_finite() && self.length_secs > 0.0 {
            (self.position_secs / self.length_secs).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn format_time(secs: f32) -> String {
        let s = if secs.is_finite() && secs > 0.0 {
            secs.floor() as u64
        } else {
            0
        };
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockNotification {
    pub app: String,
    pub title: String,
    pub body: String,
    pub time: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockBluetooth {
    pub enabled: bool,
    pub connected_names: Vec<String>,
}

impl LockBluetooth {
    pub fn label(&self) -> String {
        if !self.enabled {
            return "Bluetooth off".into();
        }
        match self.connected_names.len() {
            0 => "Bluetooth on".into(),
            1 => self.connected_names[0].clone(),
            n => format!("{n} devices"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockStatusChips {
    pub battery_percent: Option<u8>,
    pub charging: bool,
    /// `"offline"`, `"wifi"`, `"ethernet"` or a custom label with `network_up`.
    pub network_label: String,
    pub network_up: bool,
    pub ethernet: bool,
    pub bluetooth: Option<LockBluetooth>,
    pub dnd: bool,
}

impl Default for LockStatusChips {
    fn default() -> Self {
        Self {
            battery_percent: None,
            charging: false,
            network_label: "Offline".into(),
            network_up: false,
            ethernet: false,
            bluetooth: None,
            dnd: false,
        }
    }
}

impl LockStatusChips {
    pub fn battery_low(&self) -> bool {
        self.battery_percent
            .is_some_and(|percent| !self.charging && percent <= 15)
    }

    pub fn battery_glyph(&self) -> &'static str {
        if self.charging {
            return "battery_charging_full";
        }
        let percent = self.battery_percent.unwrap_or(0).min(100);
        let steps = [
            "battery_0_bar",
            "battery_1_bar",
            "battery_2_bar",
            "battery_3_bar",
            "battery_4_bar",
            "battery_5_bar",
            "battery_6_bar",
            "battery_full",
        ];
        let index = ((f32::from(percent) / 100.0 * 8.0).floor() as usize).min(7);
        steps[index]
    }

    pub fn network_glyph(&self) -> &'static str {
        if self.ethernet {
            "lan"
        } else if self.network_up {
            "wifi"
        } else {
            "wifi_off"
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockWeather {
    pub temp_text: String,
    pub description: String,
    pub detail: String,
    /// `clear`, `partly`, `cloud`, `rain`, `snow`, `fog`, `storm`.
    pub kind: String,
    pub night: bool,
}

impl LockWeather {
    pub fn glyph(&self) -> &'static str {
        match self.kind.as_str() {
            "clear" => {
                if self.night {
                    "bedtime"
                } else {
                    "wb_sunny"
                }
            }
            "partly" => {
                if self.night {
                    "partly_cloudy_night"
                } else {
                    "partly_cloudy_day"
                }
            }
            "rain" => "rainy",
            "snow" => "weather_snowy",
            "fog" => "foggy",
            "storm" => "thunderstorm",
            _ => "cloud",
        }
    }
}

// ---------------------------------------------------------------------------
// Password field and key events
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockKey {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    LeftShift,
    RightShift,
    HomeShift,
    EndShift,
    WordLeft,
    WordRight,
    WordLeftShift,
    WordRightShift,
    WordBackspace,
    WordDelete,
    SelectAll,
    Enter,
    Escape,
}

// ---------------------------------------------------------------------------
// Lock screen state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockMediaAction {
    Previous,
    PlayPause,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockAction {
    None,
    Changed,
    Submit,
    Media(LockMediaAction),
    Power(SessionAction),
    Disengaged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockscreenTarget {
    Backdrop,
    Card,
    Field,
    Submit,
    ToggleReveal,
    MediaPrevious,
    MediaToggle,
    MediaNext,
    Power(SessionAction),
    PowerConfirm,
    PowerCancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockscreenState {
    // Session / lock surface
    pub locked: bool,
    pub leaving: bool,
    pub focused: bool,
    pub primary: bool,
    pub lock_started_ms: u64,
    pub leave_started_ms: Option<u64>,
    // Auth
    pub phase: LockPhase,
    pub prompt: String,
    pub secret: bool,
    pub pam_text: String,
    pub attempts: u32,
    pub deny_after: u32,
    pub unlock_after_secs: u32,
    pub lockout_until_ms: Option<u64>,
    pub pam_service: String,
    pub field: LockField,
    // Keyboard
    pub caps_lock: bool,
    pub layout: String,
    /// Caret blink phase for the focused password field.
    pub caret_visible: bool,
    // Display content
    pub user: LockUser,
    pub media: Option<LockMedia>,
    pub notifications: Vec<LockNotification>,
    pub show_notifications: bool,
    pub status_chips: LockStatusChips,
    pub weather: Option<LockWeather>,
    pub clock_24h: bool,
    pub utc_offset_secs: i32,
    pub wallpaper: Option<String>,
    // Internal timing
    pub granted_at_ms: Option<u64>,
    pub checking_since_ms: Option<u64>,
    pub last_engage_ms: u64,
    pub last_disengage_ms: Option<u64>,
    pub shake_started_ms: Option<u64>,
    pub pending_request: Option<AuthRequest>,
    pub power_pending: Option<SessionAction>,
    pub power_pending_since_ms: u64,
    /// Reverse-animation source after a confirm pill is recanted
    /// (action, recant time): the pill shrinks back into the bar.
    pub power_dead: Option<(SessionAction, u64)>,
    /// Pointer hover target for highlight fades.
    pub hover: Option<LockscreenTarget>,
    pub hover_since_ms: u64,
    /// `lockBlur` preference: blur the wallpaper behind the card.
    pub blur_enabled: bool,
}

impl Default for LockscreenState {
    fn default() -> Self {
        Self {
            locked: false,
            leaving: false,
            focused: false,
            primary: true,
            lock_started_ms: 0,
            leave_started_ms: None,
            phase: LockPhase::Idle,
            prompt: String::new(),
            secret: true,
            pam_text: String::new(),
            attempts: 0,
            deny_after: 3,
            unlock_after_secs: 600,
            lockout_until_ms: None,
            pam_service: PAM_SERVICE_DEFAULT.into(),
            field: LockField::default(),
            caps_lock: false,
            layout: String::new(),
            caret_visible: true,
            user: LockUser::default(),
            media: None,
            notifications: Vec::new(),
            show_notifications: true,
            status_chips: LockStatusChips::default(),
            weather: None,
            clock_24h: true,
            utc_offset_secs: 0,
            wallpaper: None,
            granted_at_ms: None,
            checking_since_ms: None,
            last_engage_ms: 0,
            last_disengage_ms: None,
            shake_started_ms: None,
            pending_request: None,
            power_pending: None,
            power_pending_since_ms: 0,
            power_dead: None,
            hover: None,
            hover_since_ms: 0,
            blur_enabled: true,
        }
    }
}

impl LockscreenState {
    pub fn new(user: LockUser) -> Self {
        Self {
            user,
            ..Self::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.phase == LockPhase::Checking
    }

    pub fn granted(&self) -> bool {
        self.phase == LockPhase::Granted
    }

    pub fn locked_out(&self, now_ms: u64) -> bool {
        self.lockout_until_ms.is_some_and(|until| until > now_ms)
    }

    pub fn lockout_left(&self, now_ms: u64) -> u32 {
        self.lockout_until_ms
            .map(|until| until.saturating_sub(now_ms).div_ceil(1_000) as u32)
            .unwrap_or(0)
    }

    pub fn tries_left(&self) -> u32 {
        self.deny_after.saturating_sub(self.attempts)
    }

    /// Nothing may be typed while PAM owns the turn, the account is barred,
    /// the lock is granting/leaving, or it is not locked.
    pub fn accepts_input(&self, now_ms: u64) -> bool {
        self.locked && !self.busy() && !self.granted() && !self.leaving && !self.locked_out(now_ms)
    }

    pub fn has_status(&self, now_ms: u64) -> bool {
        !self.status_text(now_ms).is_empty()
            || !self.layout_short().is_empty() && self.focused
            || self.caps_lock
    }

    pub fn layout_short(&self) -> String {
        let layout = self.layout.trim();
        if layout.is_empty() {
            return String::new();
        }
        if let Some(start) = layout.find('(') {
            if let Some(end) = layout[start + 1..].find(')') {
                let inner = layout[start + 1..start + 1 + end].trim();
                return inner.chars().take(6).collect::<String>().to_uppercase();
            }
        }
        layout
            .split(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or("")
            .chars()
            .take(6)
            .collect::<String>()
            .to_uppercase()
    }

    pub fn status_kind(&self, now_ms: u64) -> LockStatusKind {
        if self.granted() {
            return LockStatusKind::Good;
        }
        if self.locked_out(now_ms) || matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
            return LockStatusKind::Error;
        }
        if matches!(self.phase, LockPhase::Checking | LockPhase::Prompting) {
            return LockStatusKind::Info;
        }
        LockStatusKind::None
    }

    pub fn status_text(&self, now_ms: u64) -> String {
        if self.granted() {
            return "Welcome back".into();
        }
        if self.locked_out(now_ms) {
            return format!(
                "Too many attempts — try again in {}",
                human_secs(self.lockout_left(now_ms))
            );
        }
        match self.phase {
            LockPhase::Checking => "Checking…".into(),
            LockPhase::Error => {
                if self.pam_text.is_empty() {
                    "Authentication is unavailable right now".into()
                } else {
                    self.pam_text.clone()
                }
            }
            LockPhase::Failed => {
                if !self.pam_text.is_empty() {
                    return self.pam_text.clone();
                }
                match self.tries_left() {
                    1 => "Incorrect password — one try left".into(),
                    n if n > 1 => format!("Incorrect password — {n} tries left"),
                    _ => "Incorrect password".into(),
                }
            }
            LockPhase::Prompting if !self.prompt.is_empty() => self.prompt.clone(),
            _ => String::new(),
        }
    }

    pub fn engage(&mut self, now_ms: u64) {
        if !self.focused {
            self.focused = true;
            self.last_engage_ms = now_ms;
        }
        self.field.reset_caret_blink(now_ms);
        self.caret_visible = true;
    }

    pub fn reset_caret_blink(&mut self, now_ms: u64) {
        self.field.reset_caret_blink(now_ms);
        self.caret_visible = true;
    }

    pub fn disengage(&mut self, now_ms: u64) {
        if self.focused {
            self.focused = false;
            self.last_disengage_ms = Some(now_ms);
        }
        if matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
            self.phase = LockPhase::Idle;
        }
    }

    pub fn reset_auth(&mut self) {
        self.phase = LockPhase::Idle;
        self.prompt.clear();
        self.secret = true;
        self.pam_text.clear();
        self.attempts = 0;
        self.lockout_until_ms = None;
        self.granted_at_ms = None;
        self.checking_since_ms = None;
        self.shake_started_ms = None;
        self.pending_request = None;
        self.field.clear();
        self.field.reveal = false;
        self.field.selection_anchor = None;
        self.field.cursor = 0;
        self.field.secret = true;
    }

    /// Begins a lock at `now_ms` (equivalent to `Lockscreen.lockNow`).
    pub fn lock(&mut self, now_ms: u64) {
        if self.locked {
            return;
        }
        self.reset_auth();
        self.locked = true;
        self.leaving = false;
        self.focused = false;
        self.last_disengage_ms = None;
        self.lock_started_ms = now_ms;
        self.leave_started_ms = None;
        self.last_engage_ms = now_ms;
        self.power_pending = None;
        self.power_dead = None;
        self.power_pending_since_ms = 0;
    }

    pub fn lock_now(&mut self, now_ms: u64) {
        self.lock(now_ms);
    }

    /// External unlock request (logind `Unlock`, IPC). Plays the exit and
    /// releases; valid even when nothing was granted.
    pub fn request_unlock(&mut self, now_ms: u64) {
        if !self.locked || self.leaving {
            return;
        }
        self.leaving = true;
        self.leave_started_ms = Some(now_ms);
        self.pending_request = None;
        self.checking_since_ms = None;
        self.power_dead = None;
        self.power_pending = None;
        if self.phase == LockPhase::Checking {
            self.phase = LockPhase::Idle;
        }
    }

    pub fn release(&mut self) {
        self.locked = false;
        self.leaving = false;
        self.focused = false;
        self.last_disengage_ms = None;
        self.leave_started_ms = None;
        self.power_dead = None;
        self.granted_at_ms = None;
        self.power_pending = None;
        self.reset_auth();
    }

    /// Accepts the password as granted (`Lockscreen.grant`), starting the
    /// grace beat before the exit animation.
    pub fn grant(&mut self, now_ms: u64) {
        self.phase = LockPhase::Granted;
        self.attempts = 0;
        self.lockout_until_ms = None;
        self.pending_request = None;
        self.checking_since_ms = None;
        self.prompt.clear();
        self.pam_text.clear();
        self.shake_started_ms = None;
        self.field.clear();
        self.field.reveal = false;
        self.granted_at_ms = Some(now_ms);
    }

    /// Starts a PAM submission. Stores the request for the integration layer
    /// to hand to [`PamAuth::submit`] via [`Self::take_auth_request`].
    pub fn submit(&mut self, now_ms: u64) -> bool {
        if !self.accepts_input(now_ms) || self.field.is_empty() {
            return false;
        }
        self.engage(now_ms);
        self.pam_text.clear();
        self.prompt.clear();
        self.phase = LockPhase::Checking;
        self.checking_since_ms = Some(now_ms);
        self.pending_request = Some(AuthRequest::new(
            self.pam_service.clone(),
            self.user.username.clone(),
            self.field.text(),
        ));
        true
    }

    pub fn take_auth_request(&mut self) -> Option<AuthRequest> {
        self.pending_request.take()
    }

    /// PAM asked a follow-up question (or the first prompt with visible echo).
    pub fn apply_prompt(&mut self, prompt: impl Into<String>, secret: bool, now_ms: u64) {
        if self.leaving || self.granted() {
            return;
        }
        let prompt = prompt.into();
        let trimmed = prompt.trim_end().trim_end_matches(':').trim_end();
        self.prompt = trimmed.to_owned();
        self.secret = secret;
        self.field.secret = secret;
        self.phase = LockPhase::Prompting;
        self.checking_since_ms = None;
        if !self.focused {
            self.focused = true;
            self.last_engage_ms = now_ms;
        }
    }

    /// Applies the background worker's result.
    pub fn apply_auth_result(&mut self, result: AuthResult, now_ms: u64) {
        if self.phase != LockPhase::Checking {
            return;
        }
        self.pending_request = None;
        self.checking_since_ms = None;
        match result {
            AuthResult::Success => self.grant(now_ms),
            AuthResult::Failed(message) => self.fail(message, now_ms),
            AuthResult::Error(message) => self.error(message, now_ms),
        }
    }

    /// Records a refused password: increments attempts, clears the field,
    /// starts the shake and focuses the field.
    pub fn fail(&mut self, text: impl Into<String>, now_ms: u64) {
        self.attempts = self.attempts.saturating_add(1);
        let text = text.into();
        self.pam_text = text;
        self.phase = LockPhase::Failed;
        self.checking_since_ms = None;
        if !self.focused {
            self.focused = true;
            self.last_engage_ms = now_ms;
        }
        self.field.clear();
        self.field.reveal = false;
        self.field.cursor = 0;
        self.field.selection_anchor = None;
        self.shake_started_ms = Some(now_ms);
        self.granted_at_ms = None;
    }

    /// Records an authentication error (helper missing, timeout, PAM error).
    pub fn error(&mut self, text: impl Into<String>, now_ms: u64) {
        self.pam_text = text.into();
        self.phase = LockPhase::Error;
        self.checking_since_ms = None;
        if !self.focused {
            self.focused = true;
            self.last_engage_ms = now_ms;
        }
        self.field.clear();
        self.field.reveal = false;
        self.field.cursor = 0;
        self.field.selection_anchor = None;
        self.shake_started_ms = Some(now_ms);
    }

    /// Applies a faillock-style lockout in seconds.
    pub fn set_lockout(&mut self, seconds: u32, now_ms: u64) {
        if seconds > 0 {
            self.lockout_until_ms = Some(now_ms.saturating_add(u64::from(seconds) * 1_000));
        }
    }

    /// Tick for timers that are independent of PAM: grant grace beat, exit
    /// animation completion, lockout expiry, glance idle-back and power bar
    /// confirmation recant.
    pub fn tick(&mut self, now_ms: u64, look: &LookConfig) -> LockTick {
        let mut out = LockTick::default();
        if !self.locked {
            return out;
        }
        self.field.sync_beads(now_ms);
        if self.phase == LockPhase::Checking {
            if let Some(started) = self.checking_since_ms {
                let timeout = look.ms(PAM_TIMEOUT_MS as f32).max(1.0) as u64;
                if now_ms.saturating_sub(started) >= timeout {
                    self.error("The check timed out", now_ms);
                    out.changed = true;
                }
            }
        }
        if self.phase == LockPhase::Granted && !self.leaving {
            let grace = look.ms(GRACE_OUT_MS).max(1.0) as u64;
            if let Some(granted) = self.granted_at_ms {
                if now_ms.saturating_sub(granted) >= grace {
                    self.leaving = true;
                    self.leave_started_ms = Some(now_ms);
                    out.changed = true;
                }
            }
        }
        if self.leaving {
            let exit = look.ms(LOCK_EXIT_MS).max(1.0) as u64;
            if let Some(started) = self.leave_started_ms {
                if now_ms.saturating_sub(started) >= exit {
                    self.release();
                    out.changed = true;
                    out.released = true;
                    return out;
                }
            }
        }
        if let Some(until) = self.lockout_until_ms {
            if now_ms >= until {
                self.lockout_until_ms = None;
                if self.phase == LockPhase::Failed {
                    self.phase = LockPhase::Idle;
                }
                out.changed = true;
            }
        }
        if self.focused && !self.busy() && self.phase != LockPhase::Prompting && !self.leaving {
            let idle_back = look.ms(GLANCE_BACK_MS).max(1.0) as u64;
            if now_ms.saturating_sub(self.last_engage_ms) >= idle_back {
                self.focused = false;
                self.last_disengage_ms = Some(now_ms);
                out.changed = true;
            }
        }
        if let Some(_action) = self.power_pending {
            if now_ms.saturating_sub(self.power_pending_since_ms) >= POWER_RECANT_MS {
                self.recant_power(now_ms);
                out.changed = true;
            }
        }
        if self
            .power_dead
            .is_some_and(|(_, since)| now_ms.saturating_sub(since) >= look.ms(300.0) as u64)
        {
            self.power_dead = None;
            out.changed = true;
        }
        let caret_active = self.focused && !self.busy() && !self.leaving;
        if caret_active {
            if self.field.tick_caret(now_ms) {
                out.changed = true;
            }
            self.caret_visible = self.field.caret_blink.visible();
        } else {
            self.caret_visible = true;
        }
        out
    }

    /// Horizontal offset of the wrong-password shake at `now_ms`.
    pub fn shake_offset(&self, now_ms: u64, look: &LookConfig) -> f32 {
        let Some(started) = self.shake_started_ms else {
            return 0.0;
        };
        let targets = [-9.0_f32, 9.0, -5.0, 5.0, 0.0];
        let bases = [45.0_f32, 90.0, 90.0, 90.0, 60.0];
        let mut elapsed = now_ms.saturating_sub(started) as f32;
        let mut previous = 0.0_f32;
        for (i, (target, base)) in targets.iter().zip(bases.iter()).enumerate() {
            let dur = look.ms(*base).max(1.0);
            if elapsed < dur {
                let t = (elapsed / dur).clamp(0.0, 1.0);
                let eased = if i == 0 || i == targets.len() - 1 {
                    1.0 - (1.0 - t).powi(3)
                } else {
                    t * t * (3.0 - 2.0 * t)
                };
                return previous + (target - previous) * eased;
            }
            elapsed -= dur;
            previous = *target;
        }
        0.0
    }

    pub fn shake_active(&self, now_ms: u64, look: &LookConfig) -> bool {
        self.shake_started_ms.is_some() && self.shake_offset(now_ms, look) != 0.0
    }

    /// True while the focus ramp (520ms) is still in flight.
    pub fn focus_animating(&self, now_ms: u64, look: &LookConfig) -> bool {
        let dur = look.ms(520.0) as u64;
        if self.focused {
            now_ms.saturating_sub(self.last_engage_ms) < dur
        } else if let Some(since) = self.last_disengage_ms {
            now_ms.saturating_sub(since) < dur
        } else {
            false
        }
    }

    /// True while any bead is popping, holding its shape, melting,
    /// dying, or the reveal/pick crossfades are running.
    pub fn beads_animating(&self, now_ms: u64, look: &LookConfig) -> bool {
        self.field.animating(now_ms, &auth_field_metrics(look))
    }

    pub fn clear_shake(&mut self) {
        self.shake_started_ms = None;
    }

    /// Handles a key. Enter stores an [`AuthRequest`] retrievable with
    /// [`Self::take_auth_request`]; Escape clears the field/reveal.
    pub fn handle_key(&mut self, key: LockKey, now_ms: u64) -> LockAction {
        if !self.locked || self.leaving {
            return LockAction::None;
        }
        if key == LockKey::Escape {
            let changed = !self.field.is_empty() || self.field.reveal;
            self.field.clear();
            self.field.reveal = false;
            self.reset_caret_blink(now_ms);
            return if changed {
                LockAction::Changed
            } else {
                LockAction::None
            };
        }
        if !self.accepts_input(now_ms) {
            return LockAction::None;
        }
        self.reset_caret_blink(now_ms);
        match key {
            LockKey::Escape => LockAction::None,
            LockKey::Enter => {
                if self.field.is_empty() {
                    return LockAction::None;
                }
                if self.submit(now_ms) {
                    LockAction::Submit
                } else {
                    LockAction::None
                }
            }
            LockKey::Char(ch) => {
                if ch.is_control() {
                    return LockAction::None;
                }
                let was_focused = self.focused;
                self.engage(now_ms);
                let inserted = self.field.insert_char(ch);
                if inserted && matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
                    self.phase = LockPhase::Idle;
                    self.clear_shake();
                }
                if inserted || !was_focused {
                    LockAction::Changed
                } else {
                    LockAction::None
                }
            }
            LockKey::Backspace => {
                self.engage(now_ms);
                if self.field.backspace() {
                    if matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
                        self.phase = LockPhase::Idle;
                        self.clear_shake();
                    }
                }
                LockAction::Changed
            }
            LockKey::Delete => {
                self.engage(now_ms);
                if self.field.delete() {
                    if matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
                        self.phase = LockPhase::Idle;
                        self.clear_shake();
                    }
                }
                LockAction::Changed
            }
            LockKey::Left => {
                self.engage(now_ms);
                self.field.move_left(false);
                LockAction::Changed
            }
            LockKey::Right => {
                self.engage(now_ms);
                self.field.move_right(false);
                LockAction::Changed
            }
            LockKey::Home => {
                self.engage(now_ms);
                self.field.move_home(false);
                LockAction::Changed
            }
            LockKey::End => {
                self.engage(now_ms);
                self.field.move_end(false);
                LockAction::Changed
            }
            LockKey::LeftShift => {
                self.engage(now_ms);
                self.field.move_left(true);
                LockAction::Changed
            }
            LockKey::RightShift => {
                self.engage(now_ms);
                self.field.move_right(true);
                LockAction::Changed
            }
            LockKey::HomeShift => {
                self.engage(now_ms);
                self.field.move_home(true);
                LockAction::Changed
            }
            LockKey::EndShift => {
                self.engage(now_ms);
                self.field.move_end(true);
                LockAction::Changed
            }
            LockKey::WordLeft => {
                self.engage(now_ms);
                self.field.move_word_left(false);
                LockAction::Changed
            }
            LockKey::WordRight => {
                self.engage(now_ms);
                self.field.move_word_right(false);
                LockAction::Changed
            }
            LockKey::WordLeftShift => {
                self.engage(now_ms);
                self.field.move_word_left(true);
                LockAction::Changed
            }
            LockKey::WordRightShift => {
                self.engage(now_ms);
                self.field.move_word_right(true);
                LockAction::Changed
            }
            LockKey::WordBackspace => {
                self.engage(now_ms);
                if self.field.delete_word_left() {
                    if matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
                        self.phase = LockPhase::Idle;
                        self.clear_shake();
                    }
                }
                LockAction::Changed
            }
            LockKey::WordDelete => {
                self.engage(now_ms);
                if self.field.delete_word_right() {
                    if matches!(self.phase, LockPhase::Failed | LockPhase::Error) {
                        self.phase = LockPhase::Idle;
                        self.clear_shake();
                    }
                }
                LockAction::Changed
            }
            LockKey::SelectAll => {
                self.engage(now_ms);
                self.field.select_all();
                LockAction::Changed
            }
        }
    }

    pub fn choose_power(&mut self, action: SessionAction, now_ms: u64) -> Option<SessionAction> {
        if !LOCK_POWER_ACTIONS.contains(&action) {
            return None;
        }
        // Every power action confirms first: the first press arms the
        // expanding Confirm? pill, a second press on it executes.
        if self.power_pending == Some(action) {
            self.power_pending = None;
            self.power_pending_since_ms = 0;
            self.power_dead = None;
            return Some(action);
        }
        self.power_pending = Some(action);
        self.power_pending_since_ms = now_ms;
        self.power_dead = None;
        None
    }

    /// Records a recanted confirm pill so it can shrink back animated.
    fn recant_power(&mut self, now_ms: u64) {
        if let Some(action) = self.power_pending.take() {
            self.power_dead = Some((action, now_ms));
        }
        self.power_pending_since_ms = 0;
    }

    pub fn set_hover(&mut self, target: Option<LockscreenTarget>, now_ms: u64) -> bool {
        if self.hover == target {
            return false;
        }
        self.hover = target;
        self.hover_since_ms = now_ms;
        true
    }

    /// Eased 0..1 hover fade for `target` (180ms emphasized decel).
    pub fn hover_t(&self, target: LockscreenTarget, now_ms: u64, look: &LookConfig) -> f32 {
        if self.hover != Some(target) {
            return 0.0;
        }
        let u =
            clamp01(now_ms.saturating_sub(self.hover_since_ms) as f32 / look.ms(180.0).max(1.0));
        bezier(EASE_EMPHASIZED_DECEL, u)
    }

    pub fn hover_animating(&self, now_ms: u64, look: &LookConfig) -> bool {
        self.hover.is_some()
            && now_ms.saturating_sub(self.hover_since_ms) < look.ms(180.0) as u64 + 16
    }

    /// Confirm-pill expansion (or recant shrink) still in flight.
    pub fn power_animating(&self, now_ms: u64, look: &LookConfig) -> bool {
        if self.power_pending.is_some_and(|_| {
            now_ms.saturating_sub(self.power_pending_since_ms) < look.ms(380.0) as u64
        }) {
            return true;
        }
        self.power_dead
            .is_some_and(|(_, since)| now_ms.saturating_sub(since) < look.ms(300.0) as u64)
    }

    /// Handles a pointer click on a lock-screen hit target.
    pub fn click(&mut self, target: LockscreenTarget, now_ms: u64) -> LockAction {
        if !self.locked || self.leaving {
            return LockAction::None;
        }
        // A click anywhere but the Confirm? pill recants it (animated
        // shrink-back) and then falls through to its normal handling.
        if self.power_pending.is_some() && target != LockscreenTarget::PowerConfirm {
            self.recant_power(now_ms);
            if target == LockscreenTarget::PowerCancel {
                return LockAction::Changed;
            }
        }
        match target {
            LockscreenTarget::Backdrop => {
                if !self.focused && self.power_dead.is_none() {
                    return LockAction::None;
                }
                self.field.reveal = false;
                self.field.clear();
                self.disengage(now_ms);
                LockAction::Disengaged
            }
            LockscreenTarget::Card | LockscreenTarget::Field => {
                self.engage(now_ms);
                LockAction::Changed
            }
            LockscreenTarget::Submit => {
                if self.accepts_input(now_ms) && !self.field.is_empty() && self.submit(now_ms) {
                    LockAction::Submit
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::ToggleReveal => {
                if !self.busy()
                    && self.field.secret
                    && !self.field.is_empty()
                    && self.accepts_input(now_ms)
                {
                    self.field.reveal = !self.field.reveal;
                    self.engage(now_ms);
                    LockAction::Changed
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::MediaPrevious => {
                if self.media.as_ref().is_some_and(|m| m.can_previous) {
                    LockAction::Media(LockMediaAction::Previous)
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::MediaToggle => {
                if self.media.is_some() {
                    LockAction::Media(LockMediaAction::PlayPause)
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::MediaNext => {
                if self.media.as_ref().is_some_and(|m| m.can_next) {
                    LockAction::Media(LockMediaAction::Next)
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::Power(action) => {
                if let Some(ready) = self.choose_power(action, now_ms) {
                    LockAction::Power(ready)
                } else {
                    LockAction::Changed
                }
            }
            LockscreenTarget::PowerConfirm => {
                if let Some(action) = self.power_pending.take() {
                    self.power_pending_since_ms = 0;
                    self.power_dead = None;
                    LockAction::Power(action)
                } else {
                    LockAction::None
                }
            }
            LockscreenTarget::PowerCancel => LockAction::None,
        }
    }
}
