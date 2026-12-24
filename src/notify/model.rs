// SPDX-License-Identifier: LicenseRef-Unknown
//! Bounded notification data types, store, and parsing helpers.

use super::*;

/// freedesktop notification urgency (`urgency` hint byte 0/1/2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Urgency {
    /// Urgency byte `0`.
    Low,
    /// Urgency byte `1`; the default when no valid hint is supplied.
    #[default]
    Normal,
    /// Urgency byte `2`. A default (`-1`) timeout is treated as sticky.
    Critical,
}

impl Urgency {
    /// Parse the freedesktop urgency byte. Bytes outside `0..=2` return `None`.
    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Low),
            1 => Some(Self::Normal),
            2 => Some(Self::Critical),
            _ => None,
        }
    }

    /// Like [`Self::from_byte`], falling back to [`Urgency::Normal`] for
    /// unknown values.
    pub fn from_hint_byte(byte: u8) -> Self {
        Self::from_byte(byte).unwrap_or(Self::Normal)
    }

    /// Urgency as the freedesktop hint byte (`0`, `1`, or `2`).
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Normal => 1,
            Self::Critical => 2,
        }
    }
}

/// A freedesktop notification action: an opaque key sent back on activation
/// and a human-readable label for the UI.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NotificationAction {
    /// Identifier returned in `ActionInvoked` when invoked.
    pub key: String,
    /// Text shown to the user.
    pub label: String,
}

/// Bounded, validated `image-data` hint payload.
///
/// Only 8 bits per sample, 1..=4 channels, at most 1024x1024 pixels, and at
/// most 8 MiB of pixel bytes are accepted. `data` is the validated pixel
/// buffer (length `stride * height`). `premultiplied_rgba` is true when the
/// payload is 8-bit 4-channel with alpha; per the freedesktop image-data
/// convention those bytes are treated as premultiplied RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationImage {
    /// Image width in pixels (`1..=1024`).
    pub width: u32,
    /// Image height in pixels (`1..=1024`).
    pub height: u32,
    /// Bytes between the start of consecutive rows.
    pub stride: u32,
    /// Whether an alpha channel is meaningful.
    pub has_alpha: bool,
    /// Bits per sample; validated as `8`.
    pub bits_per_sample: u32,
    /// Number of channels; validated as `1..=4`.
    pub channels: u32,
    /// Convenience flag for 8-bit, 4-channel alpha payloads (RGBA8).
    pub premultiplied_rgba: bool,
    /// Raw pixel bytes, exactly `stride * height` bytes (bounded to 8 MiB).
    pub data: Vec<u8>,
}

impl NotificationImage {
    /// Validate that this image stays within the module's strict bounds and
    /// that `data` matches `stride * height`.
    pub fn is_valid(&self) -> bool {
        if self.width == 0
            || self.width > MAX_IMAGE_DIMENSION
            || self.height == 0
            || self.height > MAX_IMAGE_DIMENSION
            || self.stride == 0
            || self.bits_per_sample != 8
            || self.channels == 0
            || self.channels > 4
        {
            return false;
        }
        let min_stride = match self.width.checked_mul(self.channels) {
            Some(v) => v,
            None => return false,
        };
        if self.stride < min_stride {
            return false;
        }
        let expected = match (self.stride as usize).checked_mul(self.height as usize) {
            Some(v) => v,
            None => return false,
        };
        expected > 0 && expected <= MAX_IMAGE_BYTES && self.data.len() == expected
    }
}

/// Simplified hints structure accepted by [`NotificationInput`] and exposed
/// to the shell. Use [`hints_from_dbus`] to convert the raw
/// `HashMap<String, OwnedValue>` delivered by zbus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationHints {
    /// `urgency` byte 0/1/2.
    pub urgency: Option<Urgency>,
    /// `category` string (e.g. `im.received`).
    pub category: Option<String>,
    /// `desktop-entry` string.
    pub desktop_entry: Option<String>,
    /// `resident` boolean.
    pub resident: bool,
    /// `transient` boolean.
    pub transient: bool,
    /// Parsed `image-data` / `image_data` payload, if valid.
    pub image: Option<NotificationImage>,
    /// `image-path` string (path or URI), if supplied.
    pub image_path: Option<String>,
    /// Validated freedesktop progress percent (`value` / `x-kde-value`),
    /// clamped to `0..=100`.
    pub progress: Option<u8>,
}

/// A notification stored in the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Server-assigned identifier. Never `0`.
    pub id: u32,
    /// Sanitized application name.
    pub app_name: String,
    /// Sanitized application icon name/path, if non-empty.
    pub app_icon: Option<String>,
    /// Sanitized single-line summary.
    pub summary: String,
    /// Sanitized body text.
    pub body: String,
    /// Validated, bounded action pairs.
    pub actions: Vec<NotificationAction>,
    /// Resolved urgency (defaults to [`Urgency::Normal`]).
    pub urgency: Urgency,
    /// Resolved timeout in milliseconds: `0` means never expire, positive
    /// values are relative to `timestamp_ms`.
    pub timeout_ms: u32,
    /// Caller-supplied timestamp (milliseconds) when this notification was
    /// created or last replaced.
    pub timestamp_ms: u64,
    /// Monotonic creation/replacement sequence number assigned by the store.
    pub sequence: u64,
    /// Whether this notification is currently in the visible popup list.
    pub popup: bool,
    /// Sanitized `desktop-entry` hint, if any.
    pub desktop_entry: Option<String>,
    /// Sanitized `category` hint, if any.
    pub category: Option<String>,
    /// `transient` hint.
    pub transient: bool,
    /// `resident` hint.
    pub resident: bool,
    /// Validated bounded `image-data` payload, if any.
    pub image: Option<NotificationImage>,
    /// Sanitized `image-path` hint, if any.
    pub image_path: Option<String>,
    /// Validated progress percent (`0..=100`) from the `value` hint.
    pub progress: Option<u8>,
}

/// Raw notification payload accepted from D-Bus (or constructed directly by
/// the shell/tests). The store sanitizes and bounds every field in
/// [`NotificationStore::notify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationInput {
    /// Application name.
    pub app_name: String,
    /// `0` for a new notification, otherwise the id to replace.
    pub replaces_id: u32,
    /// Application icon name or path.
    pub app_icon: String,
    /// Notification summary/title.
    pub summary: String,
    /// Notification body.
    pub body: String,
    /// Flat action key/label pairs. Odd trailing entries are ignored and the
    /// pair count is bounded.
    pub actions: Vec<String>,
    /// Simplified hint set (see [`hints_from_dbus`]).
    pub hints: NotificationHints,
    /// freedesktop `expire_timeout` in milliseconds (`-1` = default, `0` =
    /// never, positive = explicit bounded timeout).
    pub expire_timeout: i32,
}

impl NotificationInput {
    /// Construct an input from the parts of a freedesktop `Notify` call.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app_name: impl Into<String>,
        replaces_id: u32,
        app_icon: impl Into<String>,
        summary: impl Into<String>,
        body: impl Into<String>,
        actions: Vec<String>,
        hints: NotificationHints,
        expire_timeout: i32,
    ) -> Self {
        Self {
            app_name: app_name.into(),
            replaces_id,
            app_icon: app_icon.into(),
            summary: summary.into(),
            body: body.into(),
            actions,
            hints,
            expire_timeout,
        }
    }

    /// Construct an input directly from D-Bus argument types, parsing `hints`
    /// without panicking on unexpected variant types.
    #[allow(clippy::too_many_arguments)]
    pub fn from_dbus(
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: &HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> Self {
        Self {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints: hints_from_dbus(hints),
            expire_timeout,
        }
    }
}

/// Result of a successful [`NotificationStore::notify`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyOutcome {
    /// Notification id (existing id when replaced, freshly allocated otherwise).
    pub id: u32,
    /// True when `replaces_id` matched an existing store entry.
    pub replaced: bool,
    /// True when the notification is now displayed in the popup list.
    pub popup: bool,
}

/// freedesktop `NotificationClosed` reason constants.
pub struct NotificationCloseReason;

impl NotificationCloseReason {
    /// The notification expired (reason `1`).
    pub const EXPIRED: u32 = 1;
    /// The notification was dismissed by the user (reason `2`).
    pub const DISMISSED: u32 = 2;
    /// The notification was closed by a `CloseNotification` call (reason `3`).
    pub const CLOSED_BY_CALL: u32 = 3;
    /// Undefined/unknown reason (reason `4`).
    pub const UNDEFINED: u32 = 4;
    /// Alias for [`Self::UNDEFINED`].
    pub const UNKNOWN: u32 = 4;
}

/// Immutable view of the store sent to the shell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationStoreSnapshot {
    /// Currently visible popups, oldest first (at most the store's popup limit).
    pub popups: Vec<Notification>,
    /// History, newest first, bounded by the store's history limit.
    pub history: Vec<Notification>,
    /// Number of unread entries (all unread entries currently in history).
    pub unread_count: u32,
    /// Whether do-not-disturb is enabled.
    pub dnd: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ClosedInfo {
    pub reason: u32,
    pub at_ms: u64,
}

pub struct Entry {
    pub notification: Notification,
    /// Explicit dismissal / D-Bus close state. Expiry deliberately does not
    /// set this: timed-out popups remain in history and stay unread.
    pub closed: Option<ClosedInfo>,
    /// Wall-clock deadline (ms) while this active popup's timeout is running.
    pub popup_deadline_ms: Option<u64>,
    /// Frozen remaining timeout (ms) while popup expiry is paused.
    pub popup_remaining_ms: Option<u32>,
    /// One-shot marker set when the popup timeout fired, so repeated ticks
    /// never emit the same expiry twice.
    pub expired_at_ms: Option<u64>,
    pub unread: bool,
}

/// Pure, bounded notification model.
///
/// All time-dependent operations take `now` in milliseconds. `timeout_ms == 0`
/// never expires; positive timeouts expire when `now >= timestamp_ms +
/// timeout_ms`.
pub struct NotificationStore {
    pub entries: VecDeque<Entry>,
    pub popup_ids: Vec<u32>,
    pub next_id: u32,
    pub next_sequence: u64,
    pub history_limit: usize,
    pub max_visible_popups: usize,
    pub dnd: bool,
    pub dnd_allow_critical: bool,
    /// Additional shell-computed silencing (quiet hours / fullscreen DND).
    pub silenced: bool,
    pub muted_apps: Vec<String>,
    pub toast_enabled: bool,
    pub toast_timeout_ms: u32,
    pub toast_use_app_timeout: bool,
    pub toast_critical_sticky: bool,
    /// Whether active popup expiry clocks are frozen (hover / inline reply).
    pub popup_expiry_paused: bool,
}

impl Default for NotificationStore {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationStore {
    /// Create a store with 50 history entries and at most 3 visible popups.
    pub fn new() -> Self {
        Self::with_limits(DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_VISIBLE_POPUPS)
    }

    /// Create a store with a custom history bound (clamped to at least 1).
    pub fn with_history_limit(history_limit: usize) -> Self {
        Self::with_limits(history_limit, DEFAULT_MAX_VISIBLE_POPUPS)
    }

    /// Create a store with custom history and visible-popup bounds. Both are
    /// clamped to at least 1.
    pub fn with_limits(history_limit: usize, max_visible_popups: usize) -> Self {
        let mut store = Self::with_prefs(&NotificationPrefs::default());
        store.history_limit = history_limit.max(1);
        store.max_visible_popups = max_visible_popups.max(1);
        store
    }

    /// Create a store configured from effective notification preferences.
    pub fn with_prefs(prefs: &NotificationPrefs) -> Self {
        Self {
            entries: VecDeque::new(),
            popup_ids: Vec::new(),
            next_id: 1,
            next_sequence: 1,
            history_limit: prefs.history_limit(),
            max_visible_popups: prefs.popup_limit(),
            dnd: prefs.do_not_disturb,
            dnd_allow_critical: prefs.dnd_allow_critical,
            silenced: false,
            muted_apps: prefs.muted_app_names(),
            toast_enabled: prefs.toast_enabled,
            toast_timeout_ms: prefs.timeout_ms(),
            toast_use_app_timeout: prefs.toast_use_app_timeout,
            toast_critical_sticky: prefs.toast_critical_sticky,
            popup_expiry_paused: false,
        }
    }

    /// Apply updated notification preferences to an existing store. Lower
    /// history/popup limits trim immediately, disabling popups or enabling
    /// DND clears visible popups, and DND mirrors `do_not_disturb`.
    pub fn apply_prefs(&mut self, prefs: &NotificationPrefs) {
        self.toast_enabled = prefs.toast_enabled;
        self.toast_timeout_ms = prefs.timeout_ms();
        self.toast_use_app_timeout = prefs.toast_use_app_timeout;
        self.toast_critical_sticky = prefs.toast_critical_sticky;
        self.history_limit = prefs.history_limit();
        self.max_visible_popups = prefs.popup_limit();
        self.dnd_allow_critical = prefs.dnd_allow_critical;
        self.muted_apps = prefs.muted_app_names();
        self.set_dnd(prefs.do_not_disturb);
        if !self.toast_enabled {
            let ids: Vec<u32> = self.popup_ids.drain(..).collect();
            for id in ids {
                self.mark_popup_false(id);
            }
        }
        self.trim_popups();
        self.trim_history();
    }

    /// Enable or disable shell-computed silencing (quiet hours or fullscreen
    /// do-not-disturb). Enabling clears visible popups unless critical popups
    /// are allowed to punch through.
    pub fn set_silenced(&mut self, silenced: bool) {
        if self.silenced == silenced {
            return;
        }
        self.silenced = silenced;
        if silenced {
            let keep: Vec<u32> = if self.dnd_allow_critical {
                self.popup_ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.entries.iter().any(|entry| {
                            entry.notification.id == *id
                                && entry.notification.urgency == Urgency::Critical
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let clear: Vec<u32> = self
                .popup_ids
                .iter()
                .copied()
                .filter(|id| !keep.contains(id))
                .collect();
            self.popup_ids = keep;
            for id in clear {
                self.mark_popup_false(id);
            }
        }
    }

    /// Whether the given app is muted.
    pub fn is_app_muted(&self, app: &str) -> bool {
        let app = app.trim();
        !app.is_empty() && self.muted_apps.iter().any(|name| name == app)
    }

    fn popup_delivery_allowed(&self, urgency: Urgency) -> bool {
        if !self.toast_enabled {
            return false;
        }
        let critical_ok = self.dnd_allow_critical && urgency == Urgency::Critical;
        (!self.dnd || critical_ok) && (!self.silenced || critical_ok)
    }

    fn resolve_timeout_ms(&self, expire_timeout: i32, urgency: Urgency) -> u32 {
        if self.toast_critical_sticky && urgency == Urgency::Critical {
            return 0;
        }
        if expire_timeout == 0 {
            return 0;
        }
        if self.toast_use_app_timeout && expire_timeout > 0 {
            return (expire_timeout as u32).min(MAX_TIMEOUT_MS);
        }
        self.toast_timeout_ms.min(MAX_TIMEOUT_MS)
    }

    fn lockable_allocate_id(&mut self) -> u32 {
        let mut candidate = if self.next_id == 0 { 1 } else { self.next_id };
        let start = candidate;
        loop {
            let occupied = self
                .entries
                .iter()
                .any(|entry| entry.notification.id == candidate);
            if candidate != 0 && !occupied {
                self.next_id = if candidate == u32::MAX {
                    1
                } else {
                    candidate.wrapping_add(1)
                };
                return candidate;
            }
            candidate = if candidate == u32::MAX {
                1
            } else {
                candidate.wrapping_add(1)
            };
            if candidate == start {
                // Unreachable with bounded history, but keep the wrap safe.
                return candidate;
            }
        }
    }

    fn mark_popup_false(&mut self, id: u32) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.notification.id == id)
        {
            entry.notification.popup = false;
            entry.popup_deadline_ms = None;
            entry.popup_remaining_ms = None;
        }
    }

    fn trim_popups(&mut self) {
        while self.popup_ids.len() > self.max_visible_popups {
            let evicted = self.popup_ids.remove(0);
            self.mark_popup_false(evicted);
        }
    }

    fn trim_history(&mut self) {
        while self.entries.len() > self.history_limit {
            if let Some(oldest) = self.entries.pop_back() {
                let id = oldest.notification.id;
                self.popup_ids.retain(|&popup_id| popup_id != id);
            }
        }
    }

    /// Accept a notification at time `now` (milliseconds).
    ///
    /// If `replaces_id` refers to a notification still in the store, that
    /// notification is replaced in place with the same id; otherwise a fresh
    /// id is allocated (never `0`) and the result reports `replaced = false`.
    /// Strings and actions are sanitized/bounded. The notification becomes a
    /// popup unless DND is enabled; if more than the popup limit would be
    /// visible, the oldest popup leaves the popup list but stays in history.
    pub fn notify(&mut self, input: NotificationInput, now: u64) -> NotifyOutcome {
        let urgency = input.hints.urgency.unwrap_or_default();
        let timeout_ms = self.resolve_timeout_ms(input.expire_timeout, urgency);
        let actions = normalize_actions(input.actions);
        let app_name = sanitize_string(&input.app_name, MAX_APP_NAME_LEN);
        if self.is_app_muted(&app_name) {
            let id = self.lockable_allocate_id();
            return NotifyOutcome {
                id,
                replaced: false,
                popup: false,
            };
        }
        let summary = sanitize_string(&strip_notification_markup(&input.summary), MAX_SUMMARY_LEN);
        let body = sanitize_string(&strip_notification_markup(&input.body), MAX_BODY_LEN);
        let app_icon = optional_sanitized(&input.app_icon, MAX_APP_ICON_LEN);
        let category = input
            .hints
            .category
            .as_deref()
            .and_then(|value| optional_sanitized(value, MAX_HINT_STRING_LEN));
        let desktop_entry = input
            .hints
            .desktop_entry
            .as_deref()
            .and_then(|value| optional_sanitized(value, MAX_HINT_STRING_LEN));
        let image_path = input
            .hints
            .image_path
            .as_deref()
            .and_then(|value| optional_sanitized(value, MAX_IMAGE_PATH_LEN));
        let image = input.hints.image.filter(NotificationImage::is_valid);
        let progress = input.hints.progress.map(|value| value.min(100));
        let transient = input.hints.transient;
        let resident = input.hints.resident;

        let replace_id = if input.replaces_id != 0
            && self
                .entries
                .iter()
                .any(|entry| entry.notification.id == input.replaces_id)
        {
            Some(input.replaces_id)
        } else {
            None
        };

        let (id, replaced) = match replace_id {
            Some(id) => {
                self.entries.retain(|entry| entry.notification.id != id);
                self.popup_ids.retain(|&popup_id| popup_id != id);
                (id, true)
            }
            None => (self.lockable_allocate_id(), false),
        };

        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);

        let visible_popup = self.popup_delivery_allowed(urgency);
        let (popup_deadline_ms, popup_remaining_ms) =
            if visible_popup && timeout_ms > 0 && !self.popup_expiry_paused {
                (Some(now.saturating_add(u64::from(timeout_ms))), None)
            } else if visible_popup && timeout_ms > 0 {
                (None, Some(timeout_ms))
            } else {
                (None, None)
            };
        let notification = Notification {
            id,
            app_name,
            app_icon,
            summary,
            body,
            actions,
            urgency,
            timeout_ms,
            timestamp_ms: now,
            sequence,
            popup: visible_popup,
            desktop_entry,
            category,
            transient,
            resident,
            image,
            image_path,
            progress,
        };

        self.entries.push_front(Entry {
            notification,
            closed: None,
            popup_deadline_ms,
            popup_remaining_ms,
            expired_at_ms: None,
            unread: true,
        });
        if visible_popup {
            self.popup_ids.push(id);
        }
        self.trim_popups();
        self.trim_history();

        NotifyOutcome {
            id,
            replaced,
            popup: self.popup_ids.contains(&id),
        }
    }

    /// Close an active notification with freedesktop reason `reason`
    /// (see [`NotificationCloseReason`]). Closing an unknown id or an already
    /// closed notification is a no-op returning `false`. The notification
    /// remains in history.
    pub fn close(&mut self, id: u32, reason: u32, now: u64) -> bool {
        let mut changed = false;
        for entry in &mut self.entries {
            if entry.notification.id == id && entry.closed.is_none() {
                entry.closed = Some(ClosedInfo { reason, at_ms: now });
                entry.notification.popup = false;
                entry.popup_deadline_ms = None;
                entry.popup_remaining_ms = None;
                changed = true;
                break;
            }
        }
        if changed {
            self.popup_ids.retain(|&popup_id| popup_id != id);
        }
        changed
    }

    /// Freeze or resume popup expiry clocks at `now`, preserving each
    /// popup's remaining lifetime. Freezing does not restart timeouts and
    /// never modifies `Notification::timestamp_ms` (the card's arrival age).
    pub fn set_popup_expiry_paused(&mut self, paused: bool, now: u64) {
        if self.popup_expiry_paused == paused {
            return;
        }
        self.popup_expiry_paused = paused;
        for entry in self.entries.iter_mut() {
            if entry.closed.is_some()
                || entry.expired_at_ms.is_some()
                || !entry.notification.popup
                || entry.notification.timeout_ms == 0
            {
                continue;
            }
            if paused {
                let remaining = entry
                    .popup_deadline_ms
                    .take()
                    .map(|deadline| {
                        deadline
                            .saturating_sub(now)
                            .min(u64::from(entry.notification.timeout_ms))
                            as u32
                    })
                    .or(entry.popup_remaining_ms)
                    .unwrap_or(entry.notification.timeout_ms);
                entry.popup_remaining_ms = Some(remaining);
            } else {
                let remaining = entry
                    .popup_remaining_ms
                    .take()
                    .unwrap_or(entry.notification.timeout_ms);
                entry.popup_deadline_ms = Some(now.saturating_add(u64::from(remaining)));
            }
        }
    }

    /// Expire active popups whose nonzero timeout elapsed at `now`.
    ///
    /// Expiry is separate from dismissal: it removes the entry from the
    /// popup list and returns `(id, EXPIRED)` once, but the notification
    /// stays active in history and keeps its unread state. A one-shot
    /// marker prevents repeated emissions; dismissed/closed entries,
    /// never-expiring notifications, hidden non-popups and paused timers
    /// are ignored.
    pub fn tick(&mut self, now: u64) -> Vec<(u32, u32)> {
        if self.popup_expiry_paused {
            return Vec::new();
        }
        let mut expired = Vec::new();
        // Collect first to avoid holding mutable iteration while touching
        // popup bookkeeping.
        let mut expired_ids = Vec::new();
        for entry in self.entries.iter().rev() {
            if entry.closed.is_none()
                && entry.expired_at_ms.is_none()
                && entry.notification.popup
                && entry.notification.timeout_ms > 0
                && entry
                    .popup_deadline_ms
                    .is_some_and(|deadline| now >= deadline)
            {
                expired_ids.push(entry.notification.id);
            }
        }
        for id in expired_ids {
            if let Some(entry) = self.entries.iter_mut().find(|entry| {
                entry.notification.id == id
                    && entry.closed.is_none()
                    && entry.expired_at_ms.is_none()
            }) {
                entry.expired_at_ms = Some(now);
                entry.notification.popup = false;
                entry.popup_deadline_ms = None;
                entry.popup_remaining_ms = None;
                expired.push((id, NotificationCloseReason::EXPIRED));
            }
        }
        if !expired.is_empty() {
            for (id, _) in &expired {
                self.popup_ids.retain(|&popup_id| popup_id != *id);
            }
        }
        expired
    }

    /// Validate action key `key` for notification `id`.
    ///
    /// Returns `true` only when `id` refers to an active (not closed)
    /// notification carrying an action with that exact key. Unknown ids,
    /// closed notifications, and unknown keys are no-ops returning `false`.
    pub fn invoke_action(&self, id: u32, key: &str) -> bool {
        if key.is_empty() {
            return false;
        }
        self.entries.iter().any(|entry| {
            entry.closed.is_none()
                && entry.notification.id == id
                && entry
                    .notification
                    .actions
                    .iter()
                    .any(|action| action.key == key)
        })
    }

    /// Return the currently visible popup notifications, expiring any whose
    /// timeout elapsed at `now`. The returned list is oldest first.
    pub fn popups(&mut self, now: u64) -> Vec<Notification> {
        let _ = self.tick(now);
        self.active_popups()
    }

    /// Return the currently visible popup notifications without expiring,
    /// oldest first (at most the popup limit).
    pub fn active_popups(&self) -> Vec<Notification> {
        self.popup_ids
            .iter()
            .filter_map(|id| {
                self.entries
                    .iter()
                    .find(|entry| {
                        entry.notification.id == *id
                            && entry.closed.is_none()
                            && entry.notification.popup
                    })
                    .map(|entry| entry.notification.clone())
            })
            .collect()
    }

    /// Return bounded history sorted newest first.
    pub fn history(&self) -> Vec<Notification> {
        self.entries
            .iter()
            .map(|entry| entry.notification.clone())
            .collect()
    }

    /// Number of history entries currently retained.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the store has no history entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of unread notifications currently retained in history.
    pub fn unread_count(&self) -> u32 {
        self.entries.iter().filter(|entry| entry.unread).count() as u32
    }

    /// Mark every notification in history as read.
    pub fn mark_seen(&mut self) {
        for entry in &mut self.entries {
            entry.unread = false;
        }
    }

    /// Mark a single notification as read. Returns `true` if it existed and
    /// was unread, `false` otherwise.
    pub fn mark_seen_id(&mut self, id: u32) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.notification.id == id && entry.unread)
        {
            entry.unread = false;
            true
        } else {
            false
        }
    }

    /// Remove all history entries and popups. Unread count drops to zero; the
    /// DND flag is preserved.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.popup_ids.clear();
    }

    /// Whether do-not-disturb is enabled.
    pub fn dnd(&self) -> bool {
        self.dnd
    }

    /// Enable or disable do-not-disturb. Enabling DND clears currently
    /// visible popups (the notifications remain active in history); new
    /// notifications are stored and counted unread but do not pop up.
    pub fn set_dnd(&mut self, enabled: bool) {
        self.dnd = enabled;
        if enabled {
            let keep: Vec<u32> = if self.dnd_allow_critical {
                self.popup_ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.entries.iter().any(|entry| {
                            entry.notification.id == *id
                                && entry.notification.urgency == Urgency::Critical
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let clear: Vec<u32> = self
                .popup_ids
                .iter()
                .copied()
                .filter(|id| !keep.contains(id))
                .collect();
            self.popup_ids = keep;
            for id in clear {
                self.mark_popup_false(id);
            }
        }
    }

    /// Close reason for a closed or expired notification, if it is retained.
    /// Dismissal/close reasons take precedence over a prior popup expiry.
    pub fn close_reason(&self, id: u32) -> Option<u32> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .and_then(|entry| {
                entry.closed.map(|closed| closed.reason).or_else(|| {
                    entry
                        .expired_at_ms
                        .map(|_| NotificationCloseReason::EXPIRED)
                })
            })
    }

    /// Time (milliseconds passed to `close`/`tick`) at which notification
    /// `id` was closed or its popup expired, if retained.
    pub fn closed_at(&self, id: u32) -> Option<u64> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .and_then(|entry| {
                entry
                    .closed
                    .map(|closed| closed.at_ms)
                    .or(entry.expired_at_ms)
            })
    }

    /// Whether notification `id`'s popup has timed out. Expired entries
    /// remain active in history and unread.
    pub fn is_expired(&self, id: u32) -> bool {
        self.expired_at(id).is_some()
    }

    /// Time at which notification `id`'s popup expired, if it ever did.
    pub fn expired_at(&self, id: u32) -> Option<u64> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .and_then(|entry| entry.expired_at_ms)
    }

    /// Whether notification `id` is active (stored and not dismissed or
    /// closed by a D-Bus call). Expired notifications stay active in history.
    pub fn is_active(&self, id: u32) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.notification.id == id && entry.closed.is_none())
    }

    /// Fetch a notification clone by id.
    pub fn get(&self, id: u32) -> Option<Notification> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .map(|entry| entry.notification.clone())
    }

    /// Hide one popup without closing the underlying notification (the
    /// Lucid `popupDrop` action). Returns true when it was visible.
    pub fn drop_popup(&mut self, id: u32) -> bool {
        if let Some(position) = self.popup_ids.iter().position(|&popup_id| popup_id == id) {
            self.popup_ids.remove(position);
            self.mark_popup_false(id);
            return true;
        }
        false
    }

    /// Hide every visible popup while leaving the notifications active in
    /// history (used when the shade opens or DND engages).
    pub fn hide_popups(&mut self) {
        let ids: Vec<u32> = self.popup_ids.drain(..).collect();
        for id in ids {
            self.mark_popup_false(id);
        }
    }

    /// Build an immutable snapshot for the shell. Dismissed/closed entries
    /// stay in the model for D-Bus close-reason tracking, but the UI only
    /// sees active history entries so dismissed notifications disappear from
    /// the shade. Expired popups are not closed, so they stay in history and
    /// unread while leaving the popup stack.
    pub fn snapshot(&self) -> NotificationStoreSnapshot {
        let active: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.closed.is_none())
            .collect();
        NotificationStoreSnapshot {
            popups: self.active_popups(),
            history: active
                .iter()
                .map(|entry| entry.notification.clone())
                .collect(),
            unread_count: active.iter().filter(|entry| entry.unread).count() as u32,
            dnd: self.dnd,
        }
    }
}

/// Strips the freedesktop notification markup subset (Pango-style
/// `<b>`/`<i>`/`<a …>` tags) from summary/body text and decodes the
/// standard XML entities. The card renderer draws single-style wrapped
/// lines, so inline styling cannot be honoured; without this pass a
/// body such as `Dear Bekarys, <b>Brother</b>` shows the tags literally
/// (KDE Connect WhatsApp notifications). `<br>` becomes a newline so
/// `wrap_text` keeps the author's paragraph break; a `<` that does not
/// open a plausible tag is kept literally.
pub fn strip_notification_markup(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '<' => {
                let mut j = i + 1;
                let closing = chars.get(j) == Some(&'/');
                if closing {
                    j += 1;
                }
                let name_start = j;
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '-') {
                    j += 1;
                }
                let name: String = chars[name_start..j].iter().collect();
                let is_tag = !name.is_empty()
                    && chars
                        .get(j)
                        .is_some_and(|c| *c == '>' || c.is_whitespace() || *c == '/');
                if is_tag {
                    while j < chars.len() && chars[j] != '>' {
                        j += 1;
                    }
                    if j < chars.len() {
                        if !closing && name.eq_ignore_ascii_case("br") {
                            out.push('\n');
                        }
                        i = j + 1;
                        continue;
                    }
                }
                out.push('<');
                i += 1;
            }
            '&' => {
                let mut j = i + 1;
                while j < chars.len() && j - i <= 10 && chars[j] != ';' {
                    if !(chars[j].is_ascii_alphanumeric() || chars[j] == '#') {
                        break;
                    }
                    j += 1;
                }
                if j < chars.len() && chars[j] == ';' && j > i + 1 {
                    let entity: String = chars[i + 1..j].iter().collect();
                    let decoded = match entity.as_str() {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => {
                            let code = entity
                                .strip_prefix("#x")
                                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                                .or_else(|| {
                                    entity
                                        .strip_prefix('#')
                                        .and_then(|dec| dec.parse::<u32>().ok())
                                });
                            code.and_then(char::from_u32)
                        }
                    };
                    if let Some(ch) = decoded {
                        out.push(ch);
                        i = j + 1;
                        continue;
                    }
                }
                out.push('&');
                i += 1;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

pub fn sanitize_string(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in input.chars() {
        if ch == '\0' {
            continue;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }
    out
}

pub fn optional_sanitized(input: &str, max_chars: usize) -> Option<String> {
    let sanitized = sanitize_string(input, max_chars);
    if sanitized.is_empty() {
        None
    } else {
        Some(sanitized)
    }
}

pub fn normalize_actions(actions: Vec<String>) -> Vec<NotificationAction> {
    let mut out: Vec<NotificationAction> = Vec::new();
    for pair in actions.chunks_exact(2).take(MAX_ACTIONS) {
        let key = sanitize_string(&pair[0], MAX_ACTION_KEY_LEN);
        if key.is_empty() {
            continue;
        }
        if out.iter().any(|existing| existing.key == key) {
            continue;
        }
        let label = sanitize_string(&pair[1], MAX_ACTION_LABEL_LEN);
        out.push(NotificationAction { key, label });
    }
    out
}

/// Resolve the freedesktop `expire_timeout` argument:
///
/// * `0` means never expire.
/// * Negative values (`-1`, or any other negative value) mean server default:
///   [`DEFAULT_TIMEOUT_MS`] for low/normal urgency, and `0` (sticky) for
///   critical urgency.
/// * Positive values are honored as milliseconds, clamped to [`MAX_TIMEOUT_MS`].
pub fn resolve_timeout_ms(expire_timeout: i32, urgency: Urgency) -> u32 {
    if expire_timeout == 0 {
        0
    } else if expire_timeout < 0 {
        match urgency {
            Urgency::Critical => 0,
            _ => DEFAULT_TIMEOUT_MS,
        }
    } else {
        (expire_timeout as u32).min(MAX_TIMEOUT_MS)
    }
}

/// Parse hints from the raw `a{sv}` map delivered by zbus.
///
/// Wrong types and invalid bounds are ignored without panicking. Recognized
/// hints: `urgency` (`y`), `category` (`s`), `desktop-entry` (`s`),
/// `resident` (`b`), `transient` (`b`), `image-path` (`s`), and
/// `image-data` / `image_data` (`(iiibiiay)`).
pub fn hints_from_dbus(hints: &HashMap<String, OwnedValue>) -> NotificationHints {
    let mut out = NotificationHints::default();
    for (key, owned) in hints {
        let raw: &Value<'_> = owned;
        let value = unwrap_variant(raw);
        match key.as_str() {
            "urgency" => {
                if let Value::U8(byte) = value {
                    if let Some(urgency) = Urgency::from_byte(*byte) {
                        out.urgency = Some(urgency);
                    }
                }
            }
            "category" => {
                if let Value::Str(text) = value {
                    out.category = Some(text.to_string());
                }
            }
            "desktop-entry" => {
                if let Value::Str(text) = value {
                    out.desktop_entry = Some(text.to_string());
                }
            }
            "resident" => {
                if let Value::Bool(flag) = value {
                    out.resident = *flag;
                }
            }
            "transient" => {
                if let Value::Bool(flag) = value {
                    out.transient = *flag;
                }
            }
            "image-path" => {
                if let Value::Str(text) = value {
                    out.image_path = Some(text.to_string());
                }
            }
            "image-data" | "image_data" => {
                if out.image.is_none() {
                    out.image = parse_image_data_value(value);
                }
            }
            "value" => {
                if out.progress.is_none() {
                    out.progress = parse_progress_value(value);
                }
            }
            "x-kde-value" => {
                // Only fall back when the standard hint was absent or invalid;
                // `value` wins regardless of map iteration order.
                if !hints.contains_key("value") {
                    out.progress = parse_progress_value(value);
                }
            }
            _ => {}
        }
    }
    out
}

/// Parse a freedesktop progress value (`value` or `x-kde-value` hint).
///
/// Accepts any finite numeric variant, matching Lucid's `progressOf` (which
/// coerces the hint with `Number`), and clamps it to `0..=100`. Non-numeric,
/// NaN and infinite values are ignored. The result is rounded to a whole
/// percent.
pub fn parse_progress_value(value: &Value<'_>) -> Option<u8> {
    let clamped = match unwrap_variant(value) {
        Value::U8(v) => f64::from(*v),
        Value::I16(v) => f64::from(*v),
        Value::U16(v) => f64::from(*v),
        Value::I32(v) => f64::from(*v),
        Value::U32(v) => f64::from(*v),
        Value::I64(v) => *v as f64,
        Value::U64(v) => *v as f64,
        Value::F64(v) => *v,
        _ => return None,
    };
    if !clamped.is_finite() {
        return None;
    }
    Some(clamped.round().clamp(0.0, 100.0) as u8)
}

/// Relative arrival age label in Lucid's `Notifs.relLabel` style:
/// `now`, `12m`, `3h`, `2d`, then a short date after a week.
pub fn relative_age_label(timestamp_ms: u64, now_ms: u64) -> String {
    let secs = now_ms.saturating_sub(timestamp_ms) / 1000;
    if secs < 45 {
        return "now".to_string();
    }
    if secs < 3_600 {
        return format!("{}m", ((secs + 30) / 60).max(1));
    }
    if secs < 86_400 {
        return format!("{}h", secs / 3_600);
    }
    if secs < 604_800 {
        return format!("{}d", secs / 86_400);
    }
    let days = (timestamp_ms / 86_400_000) as i64;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{month}/{day}/{year_short:02}",
        year_short = year.rem_euclid(100)
    )
}

/// Howard Hinnant's `civil_from_days` for a short-date fallback.
pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

pub fn unwrap_variant<'a>(mut value: &'a Value<'a>) -> &'a Value<'a> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

/// Parse a freedesktop `image-data` structure value (`(iiibiiay)`) with
/// strict bounds. Returns `None` for malformed or oversized payloads.
pub fn parse_image_data_value(value: &Value<'_>) -> Option<NotificationImage> {
    let value = unwrap_variant(value);
    let Value::Structure(structure) = value else {
        return None;
    };
    let fields = structure.fields();
    if fields.len() != 7 {
        return None;
    }
    let width_i = match fields[0] {
        Value::I32(v) => v,
        _ => return None,
    };
    let height_i = match fields[1] {
        Value::I32(v) => v,
        _ => return None,
    };
    let stride_i = match fields[2] {
        Value::I32(v) => v,
        _ => return None,
    };
    let has_alpha = match fields[3] {
        Value::Bool(v) => v,
        _ => return None,
    };
    let bits_i = match fields[4] {
        Value::I32(v) => v,
        _ => return None,
    };
    let channels_i = match fields[5] {
        Value::I32(v) => v,
        _ => return None,
    };
    let Value::Array(data_array) = &fields[6] else {
        return None;
    };

    if width_i <= 0
        || height_i <= 0
        || stride_i <= 0
        || bits_i != 8
        || !(1..=4).contains(&channels_i)
    {
        return None;
    }
    let width = width_i as u32;
    let height = height_i as u32;
    let stride = stride_i as u32;
    let channels = channels_i as u32;
    let bits_per_sample = bits_i as u32;
    if width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || stride as usize > MAX_IMAGE_BYTES
    {
        return None;
    }
    let min_stride = width.checked_mul(channels)?;
    if stride < min_stride {
        return None;
    }
    let expected = (stride as usize).checked_mul(height as usize)?;
    if expected == 0 || expected > MAX_IMAGE_BYTES {
        return None;
    }
    if data_array.len() != expected || data_array.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut data = Vec::with_capacity(expected);
    for item in data_array.inner() {
        match item {
            Value::U8(byte) => data.push(*byte),
            _ => return None,
        }
    }
    if data.len() != expected {
        return None;
    }
    Some(NotificationImage {
        width,
        height,
        stride,
        has_alpha,
        bits_per_sample,
        channels,
        premultiplied_rgba: has_alpha && bits_per_sample == 8 && channels == 4,
        data,
    })
}

#[cfg(test)]
mod markup_tests {
    use super::*;

    #[test]
    fn strips_pango_tags_and_decodes_entities() {
        // KDE Connect WhatsApp body from the field report.
        assert_eq!(
            strip_notification_markup("Family <b>Brother </b>\nDear <b>Bekarys,</b> &amp; welcome"),
            "Family Brother \nDear Bekarys, & welcome"
        );
        assert_eq!(
            strip_notification_markup(
                "<i>a</i> <a href=\"https://x\">link</a> &#128512; &#x1F600;"
            ),
            "a link \u{1F600} \u{1F600}"
        );
        assert_eq!(
            strip_notification_markup("one<br>two<br/>three"),
            "one\ntwo\nthree"
        );
    }

    #[test]
    fn keeps_literal_angle_brackets_and_ampersands() {
        assert_eq!(strip_notification_markup("1 < 2 & 3 > 2"), "1 < 2 & 3 > 2");
        assert_eq!(strip_notification_markup("a <b"), "a <b");
        assert_eq!(strip_notification_markup("AT&T real"), "AT&T real");
    }

    #[test]
    fn ingest_strips_markup_from_summary_and_body() {
        let mut store = NotificationStore::default();
        let outcome = store.notify(
            NotificationInput::new(
                "KDE Connect",
                0,
                "",
                "<b>WhatsApp</b>",
                "Dear <b>Bekarys,</b>",
                Vec::new(),
                NotificationHints::default(),
                -1,
            ),
            1_000,
        );
        let entry = store
            .entries
            .iter()
            .find(|entry| entry.notification.id == outcome.id)
            .expect("stored entry");
        assert_eq!(entry.notification.summary, "WhatsApp");
        assert_eq!(entry.notification.body, "Dear Bekarys,");
    }
}
