// SPDX-License-Identifier: MPL-2.0
//! Bounded notification data types, store, and parsing helpers.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Urgency {

    Low,

    #[default]
    Normal,

    Critical,
}

impl Urgency {

    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Low),
            1 => Some(Self::Normal),
            2 => Some(Self::Critical),
            _ => None,
        }
    }

    pub fn from_hint_byte(byte: u8) -> Self {
        Self::from_byte(byte).unwrap_or(Self::Normal)
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Normal => 1,
            Self::Critical => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NotificationAction {

    pub key: String,

    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationImage {

    pub width: u32,

    pub height: u32,

    pub stride: u32,

    pub has_alpha: bool,

    pub bits_per_sample: u32,

    pub channels: u32,

    pub premultiplied_rgba: bool,

    pub data: Vec<u8>,
}

impl NotificationImage {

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationHints {

    pub urgency: Option<Urgency>,

    pub category: Option<String>,

    pub desktop_entry: Option<String>,

    pub resident: bool,

    pub transient: bool,

    pub image: Option<NotificationImage>,

    pub image_path: Option<String>,

    pub progress: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {

    pub id: u32,

    pub app_name: String,

    pub app_icon: Option<String>,

    pub summary: String,

    pub body: String,

    pub actions: Vec<NotificationAction>,

    pub urgency: Urgency,

    pub timeout_ms: u32,

    pub timestamp_ms: u64,

    pub sequence: u64,

    pub popup: bool,

    pub desktop_entry: Option<String>,

    pub category: Option<String>,

    pub transient: bool,

    pub resident: bool,

    pub image: Option<NotificationImage>,

    pub image_path: Option<String>,

    pub progress: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationInput {

    pub app_name: String,

    pub replaces_id: u32,

    pub app_icon: String,

    pub summary: String,

    pub body: String,

    pub actions: Vec<String>,

    pub hints: NotificationHints,

    pub expire_timeout: i32,
}

impl NotificationInput {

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyOutcome {

    pub id: u32,

    pub replaced: bool,

    pub popup: bool,
}

pub struct NotificationCloseReason;

impl NotificationCloseReason {

    pub const EXPIRED: u32 = 1;

    pub const DISMISSED: u32 = 2;

    pub const CLOSED_BY_CALL: u32 = 3;

    pub const UNDEFINED: u32 = 4;

    pub const UNKNOWN: u32 = 4;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationStoreSnapshot {

    pub popups: Vec<Notification>,

    pub history: Vec<Notification>,

    pub unread_count: u32,

    pub dnd: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ClosedInfo {
    pub reason: u32,
    pub at_ms: u64,
}

pub struct Entry {
    pub notification: Notification,

    pub closed: Option<ClosedInfo>,

    pub popup_deadline_ms: Option<u64>,

    pub popup_remaining_ms: Option<u32>,

    pub expired_at_ms: Option<u64>,
    pub unread: bool,
}

pub struct NotificationStore {
    pub entries: VecDeque<Entry>,
    pub popup_ids: Vec<u32>,
    pub next_id: u32,
    pub next_sequence: u64,
    pub history_limit: usize,
    pub max_visible_popups: usize,
    pub dnd: bool,
    pub dnd_allow_critical: bool,

    pub silenced: bool,
    pub muted_apps: Vec<String>,
    pub toast_enabled: bool,
    pub toast_timeout_ms: u32,
    pub toast_use_app_timeout: bool,
    pub toast_critical_sticky: bool,

    pub popup_expiry_paused: bool,
}

impl Default for NotificationStore {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationStore {

    pub fn new() -> Self {
        Self::with_limits(DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_VISIBLE_POPUPS)
    }

    pub fn with_history_limit(history_limit: usize) -> Self {
        Self::with_limits(history_limit, DEFAULT_MAX_VISIBLE_POPUPS)
    }

    pub fn with_limits(history_limit: usize, max_visible_popups: usize) -> Self {
        let mut store = Self::with_prefs(&NotificationPrefs::default());
        store.history_limit = history_limit.max(1);
        store.max_visible_popups = max_visible_popups.max(1);
        store
    }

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

    pub fn tick(&mut self, now: u64) -> Vec<(u32, u32)> {
        if self.popup_expiry_paused {
            return Vec::new();
        }
        let mut expired = Vec::new();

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

    pub fn popups(&mut self, now: u64) -> Vec<Notification> {
        let _ = self.tick(now);
        self.active_popups()
    }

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

    pub fn history(&self) -> Vec<Notification> {
        self.entries
            .iter()
            .map(|entry| entry.notification.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn unread_count(&self) -> u32 {
        self.entries.iter().filter(|entry| entry.unread).count() as u32
    }

    pub fn mark_seen(&mut self) {
        for entry in &mut self.entries {
            entry.unread = false;
        }
    }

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

    pub fn clear(&mut self) {
        self.entries.clear();
        self.popup_ids.clear();
    }

    pub fn dnd(&self) -> bool {
        self.dnd
    }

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

    pub fn is_expired(&self, id: u32) -> bool {
        self.expired_at(id).is_some()
    }

    pub fn expired_at(&self, id: u32) -> Option<u64> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .and_then(|entry| entry.expired_at_ms)
    }

    pub fn is_active(&self, id: u32) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.notification.id == id && entry.closed.is_none())
    }

    pub fn get(&self, id: u32) -> Option<Notification> {
        self.entries
            .iter()
            .find(|entry| entry.notification.id == id)
            .map(|entry| entry.notification.clone())
    }

    pub fn drop_popup(&mut self, id: u32) -> bool {
        if let Some(position) = self.popup_ids.iter().position(|&popup_id| popup_id == id) {
            self.popup_ids.remove(position);
            self.mark_popup_false(id);
            return true;
        }
        false
    }

    pub fn hide_popups(&mut self) {
        let ids: Vec<u32> = self.popup_ids.drain(..).collect();
        for id in ids {
            self.mark_popup_false(id);
        }
    }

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

                if !hints.contains_key("value") {
                    out.progress = parse_progress_value(value);
                }
            }
            _ => {}
        }
    }
    out
}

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
