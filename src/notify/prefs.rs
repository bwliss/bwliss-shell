// SPDX-License-Identifier: LicenseRef-Unknown
//! Notification preference keys, defaults, and Lucid prefs loading.

use super::*;

/// Effective Lucid notification preferences consumed by the store and UI.
///
/// Defaults match `Prefs.qml`. Values from the read-only Lucid preferences
/// file and `preferences.extra` are validated and clamped to the Lucid control
/// ranges; Bwliss `preferences.extra` overrides Lucid defaults/config.
#[derive(Clone, Debug, PartialEq)]
pub struct NotificationPrefs {
    pub toast_enabled: bool,
    pub toast_max_visible: usize,
    /// Default popup timeout in seconds.
    pub toast_timeout: u32,
    pub toast_use_app_timeout: bool,
    pub toast_critical_sticky: bool,
    pub toast_show_body: bool,
    pub toast_body_lines: usize,
    pub toast_show_actions: bool,
    pub do_not_disturb: bool,
    pub dnd_allow_critical: bool,
    pub dnd_fullscreen: bool,
    pub quiet_hours: bool,
    pub quiet_from: u16,
    pub quiet_to: u16,
    pub notif_sound: bool,
    pub notif_sound_name: String,
    pub notif_sound_volume: f32,
    pub notif_sound_urgent_only: bool,
    pub notif_muted_apps: String,
    pub notif_seen_apps: String,
    pub notif_grouping: bool,
    pub notif_max_history: usize,
    pub notif_show_icons: bool,
    pub notif_timestamps: bool,
    pub notif_progress: bool,
    pub notif_inline_reply: bool,
}

impl Default for NotificationPrefs {
    fn default() -> Self {
        Self {
            toast_enabled: true,
            toast_max_visible: DEFAULT_TOAST_MAX_VISIBLE,
            toast_timeout: DEFAULT_TOAST_TIMEOUT_SECS,
            toast_use_app_timeout: true,
            toast_critical_sticky: true,
            toast_show_body: true,
            toast_body_lines: DEFAULT_TOAST_BODY_LINES,
            toast_show_actions: true,
            do_not_disturb: false,
            dnd_allow_critical: true,
            dnd_fullscreen: false,
            quiet_hours: false,
            quiet_from: 22 * 60,
            quiet_to: 7 * 60,
            notif_sound: false,
            notif_sound_name: "glint".to_owned(),
            notif_sound_volume: 0.6,
            notif_sound_urgent_only: false,
            notif_muted_apps: String::new(),
            notif_seen_apps: String::new(),
            notif_grouping: true,
            notif_max_history: DEFAULT_NOTIF_MAX_HISTORY,
            notif_show_icons: DEFAULT_NOTIF_SHOW_ICONS,
            notif_timestamps: DEFAULT_NOTIF_TIMESTAMPS,
            notif_progress: DEFAULT_NOTIF_PROGRESS,
            notif_inline_reply: true,
        }
    }
}

impl NotificationPrefs {
    /// Overlay valid fields from a Lucid/Bwliss JSON object onto `self`.
    /// Missing or wrong-typed fields keep the current value.
    pub fn apply_object(&mut self, object: &JsonMap<String, JsonValue>) -> bool {
        let before = self.clone();
        if let Some(value) = pref_bool(object, KEY_TOAST_ENABLED) {
            self.toast_enabled = value;
        }
        if let Some(value) = pref_uint(
            object,
            KEY_TOAST_MAX_VISIBLE,
            TOAST_MAX_VISIBLE_MIN as u32,
            TOAST_MAX_VISIBLE_MAX as u32,
        ) {
            self.toast_max_visible = value as usize;
        }
        if let Some(value) = pref_uint(
            object,
            KEY_TOAST_TIMEOUT,
            TOAST_TIMEOUT_MIN_SECS,
            TOAST_TIMEOUT_MAX_SECS,
        ) {
            self.toast_timeout = value;
        }
        if let Some(value) = pref_bool(object, KEY_TOAST_USE_APP_TIMEOUT) {
            self.toast_use_app_timeout = value;
        }
        if let Some(value) = pref_bool(object, KEY_TOAST_CRITICAL_STICKY) {
            self.toast_critical_sticky = value;
        }
        if let Some(value) = pref_bool(object, KEY_TOAST_SHOW_BODY) {
            self.toast_show_body = value;
        }
        if let Some(value) = pref_uint(
            object,
            KEY_TOAST_BODY_LINES,
            TOAST_BODY_LINES_MIN as u32,
            TOAST_BODY_LINES_MAX as u32,
        ) {
            self.toast_body_lines = value as usize;
        }
        if let Some(value) = pref_bool(object, KEY_TOAST_SHOW_ACTIONS) {
            self.toast_show_actions = value;
        }
        if let Some(value) = pref_bool(object, KEY_DO_NOT_DISTURB) {
            self.do_not_disturb = value;
        }
        if let Some(value) = pref_bool(object, KEY_DND_ALLOW_CRITICAL) {
            self.dnd_allow_critical = value;
        }
        if let Some(value) = pref_bool(object, KEY_DND_FULLSCREEN) {
            self.dnd_fullscreen = value;
        }
        if let Some(value) = pref_bool(object, KEY_QUIET_HOURS) {
            self.quiet_hours = value;
        }
        if let Some(value) = pref_uint(object, KEY_QUIET_FROM, 0, 24 * 60 - 1) {
            self.quiet_from = value as u16;
        }
        if let Some(value) = pref_uint(object, KEY_QUIET_TO, 0, 24 * 60 - 1) {
            self.quiet_to = value as u16;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_SOUND) {
            self.notif_sound = value;
        }
        if let Some(value) = object.get(KEY_NOTIF_SOUND_NAME).and_then(JsonValue::as_str) {
            let name = value.trim();
            if !name.is_empty() && name.len() <= 64 {
                self.notif_sound_name = name.to_owned();
            }
        }
        if let Some(value) = object
            .get(KEY_NOTIF_SOUND_VOLUME)
            .and_then(JsonValue::as_f64)
        {
            if value.is_finite() {
                self.notif_sound_volume = value.clamp(0.0, 1.0) as f32;
            }
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_SOUND_URGENT_ONLY) {
            self.notif_sound_urgent_only = value;
        }
        if let Some(value) = object.get(KEY_NOTIF_MUTED_APPS).and_then(JsonValue::as_str) {
            let mut value: String = value.chars().take(4096).collect();
            value.retain(|ch| !ch.is_control());
            self.notif_muted_apps = value;
        }
        if let Some(value) = object.get(KEY_NOTIF_SEEN_APPS).and_then(JsonValue::as_str) {
            let mut value: String = value.chars().take(8192).collect();
            value.retain(|ch| !ch.is_control());
            self.notif_seen_apps = value;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_GROUPING) {
            self.notif_grouping = value;
        }
        if let Some(value) = pref_uint(
            object,
            KEY_NOTIF_MAX_HISTORY,
            NOTIF_MAX_HISTORY_MIN as u32,
            NOTIF_MAX_HISTORY_MAX as u32,
        ) {
            self.notif_max_history = value as usize;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_SHOW_ICONS) {
            self.notif_show_icons = value;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_TIMESTAMPS) {
            self.notif_timestamps = value;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_PROGRESS) {
            self.notif_progress = value;
        }
        if let Some(value) = pref_bool(object, KEY_NOTIF_INLINE_REPLY) {
            self.notif_inline_reply = value;
        }
        *self != before
    }

    /// Whether quiet hours are active at the given local minute-of-day.
    pub fn quiet_window_active(&self, minute_of_day: u16) -> bool {
        if !self.quiet_hours || self.quiet_from == self.quiet_to {
            return false;
        }
        let m = minute_of_day % (24 * 60);
        if self.quiet_from < self.quiet_to {
            m >= self.quiet_from && m < self.quiet_to
        } else {
            m >= self.quiet_from || m < self.quiet_to
        }
    }

    /// Parsed list of applications muted from notifications.
    pub fn muted_app_names(&self) -> Vec<String> {
        self.notif_muted_apps
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Whether notifications from `app` are currently muted.
    pub fn is_app_muted(&self, app: &str) -> bool {
        let app = app.trim();
        !app.is_empty() && self.muted_app_names().iter().any(|name| name == app)
    }

    /// Return a copy with `app` muted or unmuted, matching `Prefs.setMuted`.
    pub fn with_app_muted(&self, app: &str, muted: bool) -> Self {
        let app = app.replace(',', " ").trim().to_owned();
        if app.is_empty() {
            return self.clone();
        }
        let mut names = self.muted_app_names();
        names.retain(|name| name != &app);
        if muted {
            names.push(app);
        }
        let mut next = self.clone();
        next.notif_muted_apps = names.join(",");
        next
    }

    /// Return a copy with `app` recorded in the seen applications list.
    pub fn with_app_seen(&self, app: &str) -> Self {
        let name = app.replace(',', " ").trim().to_owned();
        if name.is_empty() {
            return self.clone();
        }
        let mut names: Vec<String> = self
            .notif_seen_apps
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect();
        if names.iter().any(|item| item == &name) {
            return self.clone();
        }
        names.push(name);
        names.sort_by_key(|item| item.to_lowercase());
        names.truncate(60);
        let mut next = self.clone();
        next.notif_seen_apps = names.join(",");
        next
    }

    /// Overlay Bwliss `preferences.extra` overrides onto `self`.
    pub fn apply_extra(&mut self, extra: &JsonMap<String, JsonValue>) -> bool {
        self.apply_object(extra)
    }

    /// Resolve effective preferences from the read-only Lucid config file and
    /// Bwliss `preferences.extra` overrides.
    pub fn load(extra: &JsonMap<String, JsonValue>) -> Self {
        let mut prefs = Self::from_lucid_config();
        prefs.apply_extra(extra);
        prefs
    }

    /// Resolve effective preferences for a loaded Bwliss `Preferences` value.
    pub fn from_preferences(prefs: &crate::preferences::Preferences) -> Self {
        Self::load(&prefs.extra)
    }

    /// Built-in Lucid defaults overlaid with Bwliss extra overrides only.
    pub fn from_extra(extra: &JsonMap<String, JsonValue>) -> Self {
        let mut prefs = Self::default();
        prefs.apply_extra(extra);
        prefs
    }

    /// Read read-only Lucid `lucidprefs/prefs.json` beneath `$HOME` and apply
    /// its recognized notification fields over the built-in defaults.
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

    /// Testable variant of [`Self::from_lucid_config`] for an explicit path.
    pub fn from_lucid_path(path: &Path) -> Self {
        match read_lucid_prefs_bounded(path) {
            Some(bytes) => Self::from_lucid_bytes(&bytes),
            None => Self::default(),
        }
    }

    /// Parse Lucid prefs JSON bytes over built-in defaults. Malformed or
    /// non-object input yields defaults.
    pub fn from_lucid_bytes(bytes: &[u8]) -> Self {
        let mut prefs = Self::default();
        if let Ok(JsonValue::Object(object)) = serde_json::from_slice::<JsonValue>(bytes) {
            prefs.apply_object(&object);
        }
        prefs
    }

    /// Default popup timeout in milliseconds from `toastTimeout`.
    pub fn timeout_ms(&self) -> u32 {
        self.toast_timeout.saturating_mul(1_000).min(MAX_TIMEOUT_MS)
    }

    /// Effective visible popup limit (`toastMaxVisible`, clamped 1..=6).
    pub fn popup_limit(&self) -> usize {
        self.toast_max_visible
            .clamp(TOAST_MAX_VISIBLE_MIN, TOAST_MAX_VISIBLE_MAX)
    }

    /// Effective popup body line limit (`toastBodyLines`, clamped 1..=10).
    pub fn body_lines(&self) -> usize {
        self.toast_body_lines
            .clamp(TOAST_BODY_LINES_MIN, TOAST_BODY_LINES_MAX)
    }

    /// Effective history bound (`notifMaxHistory`, at least 1 for the store).
    pub fn history_limit(&self) -> usize {
        self.notif_max_history.max(1)
    }

    /// Resolve a notification's popup timeout with Lucid's `toastMsFor` rules:
    ///
    /// * `toastCriticalSticky` makes critical notifications sticky.
    /// * An application timeout of `0` is always sticky.
    /// * Positive app timeouts are used only when `toastUseAppTimeout` is on.
    /// * Otherwise `toastTimeout` seconds applies.
    pub fn timeout_ms_for(&self, expire_timeout: i32, urgency: Urgency) -> u32 {
        if self.toast_critical_sticky && urgency == Urgency::Critical {
            return 0;
        }
        if expire_timeout == 0 {
            return 0;
        }
        if self.toast_use_app_timeout && expire_timeout > 0 {
            return (expire_timeout as u32).min(MAX_TIMEOUT_MS);
        }
        self.timeout_ms()
    }
}

pub fn pref_bool(object: &JsonMap<String, JsonValue>, key: &str) -> Option<bool> {
    object.get(key).and_then(JsonValue::as_bool)
}

pub fn pref_uint(
    object: &JsonMap<String, JsonValue>,
    key: &str,
    min: u32,
    max: u32,
) -> Option<u32> {
    let value = object.get(key)?.as_f64()?;
    if !value.is_finite() {
        return None;
    }
    Some(value.round().clamp(f64::from(min), f64::from(max)) as u32)
}

pub fn read_lucid_prefs_bounded(path: &Path) -> Option<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(O_NONBLOCK);
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > LUCID_PREFS_MAX_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(LUCID_PREFS_MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > LUCID_PREFS_MAX_BYTES {
        return None;
    }
    Some(bytes)
}
