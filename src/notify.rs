// SPDX-License-Identifier: LicenseRef-Unknown
//! Native freedesktop notification center model and D-Bus daemon.

use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map as JsonMap, Value as JsonValue};
use zbus::zvariant::{OwnedValue, Value};

/// Default maximum number of notifications retained in history.
pub const DEFAULT_HISTORY_LIMIT: usize = 50;
/// Default maximum number of notifications visible as popups at once.
pub const DEFAULT_MAX_VISIBLE_POPUPS: usize = 3;
/// Default timeout (ms) used when a client passes `expire_timeout = -1`.
pub const DEFAULT_TIMEOUT_MS: u32 = 5_000;
/// Upper bound for an explicit positive notification timeout (24 hours).
pub const MAX_TIMEOUT_MS: u32 = 24 * 60 * 60 * 1_000;

/// Lucid `Prefs.qml` defaults for the notification preferences Bwliss reads.
pub const DEFAULT_TOAST_TIMEOUT_SECS: u32 = 5;
pub const DEFAULT_TOAST_MAX_VISIBLE: usize = 3;
pub const DEFAULT_TOAST_BODY_LINES: usize = 4;
pub const DEFAULT_NOTIF_MAX_HISTORY: usize = 50;
pub const DEFAULT_NOTIF_SHOW_ICONS: bool = true;
pub const DEFAULT_NOTIF_TIMESTAMPS: bool = true;
pub const DEFAULT_NOTIF_PROGRESS: bool = true;

/// Bounds matching Lucid's Configure System controls for notification settings.
pub const TOAST_MAX_VISIBLE_MIN: usize = 1;
pub const TOAST_MAX_VISIBLE_MAX: usize = 6;
pub const TOAST_TIMEOUT_MIN_SECS: u32 = 1;
pub const TOAST_TIMEOUT_MAX_SECS: u32 = 30;
pub const TOAST_BODY_LINES_MIN: usize = 1;
pub const TOAST_BODY_LINES_MAX: usize = 10;
pub const NOTIF_MAX_HISTORY_MIN: usize = 10;
pub const NOTIF_MAX_HISTORY_MAX: usize = 200;

/// Canonical Lucid preference keys for the notification settings Bwliss owns.
pub const KEY_TOAST_ENABLED: &str = "toastEnabled";
pub const KEY_TOAST_MAX_VISIBLE: &str = "toastMaxVisible";
pub const KEY_TOAST_TIMEOUT: &str = "toastTimeout";
pub const KEY_TOAST_USE_APP_TIMEOUT: &str = "toastUseAppTimeout";
pub const KEY_TOAST_CRITICAL_STICKY: &str = "toastCriticalSticky";
pub const KEY_TOAST_SHOW_BODY: &str = "toastShowBody";
pub const KEY_TOAST_BODY_LINES: &str = "toastBodyLines";
pub const KEY_TOAST_SHOW_ACTIONS: &str = "toastShowActions";
pub const KEY_DO_NOT_DISTURB: &str = "doNotDisturb";
pub const KEY_DND_ALLOW_CRITICAL: &str = "dndAllowCritical";
pub const KEY_DND_FULLSCREEN: &str = "dndFullscreen";
pub const KEY_QUIET_HOURS: &str = "quietHours";
pub const KEY_QUIET_FROM: &str = "quietFrom";
pub const KEY_QUIET_TO: &str = "quietTo";
pub const KEY_NOTIF_SOUND: &str = "notifSound";
pub const KEY_NOTIF_SOUND_NAME: &str = "notifSoundName";
pub const KEY_NOTIF_SOUND_VOLUME: &str = "notifSoundVolume";
pub const KEY_NOTIF_SOUND_URGENT_ONLY: &str = "notifSoundUrgentOnly";
pub const KEY_NOTIF_MUTED_APPS: &str = "notifMutedApps";
pub const KEY_NOTIF_SEEN_APPS: &str = "notifSeenApps";
pub const KEY_NOTIF_GROUPING: &str = "notifGrouping";
pub const KEY_NOTIF_MAX_HISTORY: &str = "notifMaxHistory";
pub const KEY_NOTIF_SHOW_ICONS: &str = "notifShowIcons";
pub const KEY_NOTIF_TIMESTAMPS: &str = "notifTimestamps";
pub const KEY_NOTIF_PROGRESS: &str = "notifProgress";
pub const KEY_NOTIF_INLINE_REPLY: &str = "notifInlineReply";
pub const NOTIFICATION_PREF_KEYS: [&str; 26] = [
    KEY_TOAST_ENABLED,
    KEY_TOAST_MAX_VISIBLE,
    KEY_TOAST_TIMEOUT,
    KEY_TOAST_USE_APP_TIMEOUT,
    KEY_TOAST_CRITICAL_STICKY,
    KEY_TOAST_SHOW_BODY,
    KEY_TOAST_BODY_LINES,
    KEY_TOAST_SHOW_ACTIONS,
    KEY_DO_NOT_DISTURB,
    KEY_DND_ALLOW_CRITICAL,
    KEY_DND_FULLSCREEN,
    KEY_QUIET_HOURS,
    KEY_QUIET_FROM,
    KEY_QUIET_TO,
    KEY_NOTIF_SOUND,
    KEY_NOTIF_SOUND_NAME,
    KEY_NOTIF_SOUND_VOLUME,
    KEY_NOTIF_SOUND_URGENT_ONLY,
    KEY_NOTIF_MUTED_APPS,
    KEY_NOTIF_SEEN_APPS,
    KEY_NOTIF_GROUPING,
    KEY_NOTIF_MAX_HISTORY,
    KEY_NOTIF_SHOW_ICONS,
    KEY_NOTIF_TIMESTAMPS,
    KEY_NOTIF_PROGRESS,
    KEY_NOTIF_INLINE_REPLY,
];

const LUCID_PREFS_MAX_BYTES: usize = 1024 * 1024;
// O_NONBLOCK keeps a FIFO from blocking open(2) in the read-only loader.
const O_NONBLOCK: i32 = 0o4000;

mod daemon;
mod model;
mod prefs;

pub use daemon::*;
pub use model::*;
pub use prefs::*;

/// Maximum number of characters kept from the application name.
pub const MAX_APP_NAME_LEN: usize = 128;
/// Maximum number of characters kept from the summary.
pub const MAX_SUMMARY_LEN: usize = 512;
/// Maximum number of characters kept from the body.
pub const MAX_BODY_LEN: usize = 4096;
/// Maximum number of characters kept from the application icon string.
pub const MAX_APP_ICON_LEN: usize = 512;
/// Maximum number of character pairs kept from the actions list.
pub const MAX_ACTIONS: usize = 16;
/// Maximum number of characters kept from an action key.
pub const MAX_ACTION_KEY_LEN: usize = 64;
/// Maximum number of characters kept from an action label.
pub const MAX_ACTION_LABEL_LEN: usize = 128;
/// Maximum number of characters kept from a hint string (category, desktop-entry).
pub const MAX_HINT_STRING_LEN: usize = 128;
/// Maximum number of characters kept from `image-path`.
pub const MAX_IMAGE_PATH_LEN: usize = 1024;
/// Largest accepted image width or height.
pub const MAX_IMAGE_DIMENSION: u32 = 1024;
/// Largest accepted decoded image byte payload (8 MiB).
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// D-Bus service name owned by [`NotificationService::spawn`].
pub const NOTIFICATIONS_BUS_NAME: &str = "org.freedesktop.Notifications";
/// Object path exported by the notifications interface.
pub const NOTIFICATIONS_OBJECT_PATH: &str = "/org/freedesktop/Notifications";
/// Interface name exported by the notifications interface.
pub const NOTIFICATIONS_INTERFACE: &str = "org.freedesktop.Notifications";

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::StructureBuilder;

    fn input(app: &str, summary: &str, body: &str, timeout: i32) -> NotificationInput {
        NotificationInput::new(
            app,
            0,
            "",
            summary,
            body,
            Vec::new(),
            NotificationHints::default(),
            timeout,
        )
    }

    fn hint_map(pairs: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect()
    }

    fn owned_str(text: &str) -> OwnedValue {
        Value::from(text).try_into_owned().unwrap()
    }

    fn owned_image_structure(
        width: i32,
        height: i32,
        stride: i32,
        has_alpha: bool,
        bits: i32,
        channels: i32,
        data: Vec<u8>,
    ) -> OwnedValue {
        let structure = StructureBuilder::new()
            .add_field(width)
            .add_field(height)
            .add_field(stride)
            .add_field(has_alpha)
            .add_field(bits)
            .add_field(channels)
            .append_field(Value::from(data))
            .build()
            .unwrap();
        Value::from(structure).try_into_owned().unwrap()
    }

    #[test]
    fn new_notification_sanitizes_fields() {
        let mut store = NotificationStore::new();
        let long_summary = "s".repeat(MAX_SUMMARY_LEN + 20);
        let long_body = "b".repeat(MAX_BODY_LEN + 20);
        let long_app = "a".repeat(MAX_APP_NAME_LEN + 10);
        let input = NotificationInput::new(
            format!("{long_app}\0ignored"),
            0,
            "icon\0name",
            format!("\0{long_summary}"),
            format!("{long_body}\0tail"),
            Vec::new(),
            NotificationHints::default(),
            -1,
        );
        let outcome = store.notify(input, 100);
        assert_eq!(outcome.id, 1);
        assert!(!outcome.replaced);
        assert!(outcome.popup);
        let history = store.history();
        assert_eq!(history.len(), 1);
        let n = &history[0];
        assert_eq!(n.app_name.chars().count(), MAX_APP_NAME_LEN);
        assert_eq!(n.summary.chars().count(), MAX_SUMMARY_LEN);
        assert_eq!(n.body.chars().count(), MAX_BODY_LEN);
        assert!(!n.app_name.contains('\0'));
        assert!(!n.summary.contains('\0'));
        assert!(!n.body.contains('\0'));
        assert_eq!(n.app_icon.as_deref(), Some("iconname"));
        assert_eq!(n.urgency, Urgency::Normal);
        assert_eq!(n.timeout_ms, DEFAULT_TIMEOUT_MS);
        assert_eq!(n.timestamp_ms, 100);
        assert_eq!(n.sequence, 1);
        assert_eq!(store.unread_count(), 1);
        assert!(n.popup);
    }

    #[test]
    fn replace_existing_preserves_id_and_unknown_allocates_new() {
        let mut store = NotificationStore::new();
        let first = store.notify(input("app", "first", "body", 0), 10);
        assert_eq!(first.id, 1);
        assert!(!first.replaced);

        let mut replacement = input("app2", "second", "body2", 0);
        replacement.replaces_id = 1;
        let second = store.notify(replacement, 20);
        assert_eq!(second.id, 1);
        assert!(second.replaced);
        assert!(second.popup);
        assert_eq!(store.history().len(), 1);
        let n = &store.history()[0];
        assert_eq!(n.summary, "second");
        assert_eq!(n.sequence, 2);
        assert_eq!(n.timestamp_ms, 20);
        assert_eq!(store.active_popups().len(), 1);

        let mut unknown_replace = input("app", "third", "body", 0);
        unknown_replace.replaces_id = 999;
        let third = store.notify(unknown_replace, 30);
        assert_eq!(third.id, 2);
        assert!(!third.replaced);
        assert_eq!(store.history().len(), 2);
        assert_eq!(store.history()[0].id, 2);
    }

    #[test]
    fn replace_closed_revives_same_id() {
        let mut store = NotificationStore::new();
        let outcome = store.notify(input("app", "first", "body", 0), 10);
        assert!(store.close(outcome.id, NotificationCloseReason::DISMISSED, 11));
        assert!(!store.is_active(outcome.id));
        let mut replacement = input("app", "again", "body", 0);
        replacement.replaces_id = outcome.id;
        let second = store.notify(replacement, 12);
        assert_eq!(second.id, outcome.id);
        assert!(second.replaced);
        assert!(store.is_active(outcome.id));
        assert_eq!(store.history().len(), 1);
    }

    #[test]
    fn close_and_duplicate_close_are_idempotent() {
        let mut store = NotificationStore::new();
        let outcome = store.notify(input("app", "hi", "body", 0), 10);
        assert!(store.close(outcome.id, NotificationCloseReason::DISMISSED, 11));
        assert_eq!(
            store.close_reason(outcome.id),
            Some(NotificationCloseReason::DISMISSED)
        );
        assert!(!store.is_active(outcome.id));
        assert!(store.active_popups().is_empty());
        assert_eq!(store.history().len(), 1);
        // Duplicate and unknown closes are no-ops.
        assert!(!store.close(outcome.id, NotificationCloseReason::CLOSED_BY_CALL, 12));
        assert_eq!(
            store.close_reason(outcome.id),
            Some(NotificationCloseReason::DISMISSED)
        );
        assert!(!store.close(4242, NotificationCloseReason::CLOSED_BY_CALL, 13));
    }

    #[test]
    fn actions_validate_pairs_and_invoke_only_active() {
        let mut store = NotificationStore::new();
        let actions = vec![
            "default".to_string(),
            "Open".to_string(),
            "reply".to_string(),
            "Reply".to_string(),
            "orphan".to_string(),
        ];
        let mut payload = input("app", "message", "body", 0);
        payload.actions = actions;
        let outcome = store.notify(payload, 10);
        let n = store.get(outcome.id).unwrap();
        assert_eq!(n.actions.len(), 2);
        assert_eq!(n.actions[0].key, "default");
        assert_eq!(n.actions[0].label, "Open");

        assert!(store.invoke_action(outcome.id, "default"));
        assert!(!store.invoke_action(outcome.id, "nope"));
        assert!(!store.invoke_action(999, "default"));
        assert!(store.close(outcome.id, NotificationCloseReason::DISMISSED, 11));
        assert!(!store.invoke_action(outcome.id, "default"));
    }

    #[test]
    fn actions_skip_empty_and_duplicate_keys_and_bound_length() {
        let mut store = NotificationStore::new();
        let mut flat = vec![
            String::new(),
            "unused".to_string(),
            "k".to_string(),
            "L".to_string(),
            "k".to_string(),
            "dup".to_string(),
        ];
        for i in 0..40 {
            flat.push(format!("key{i}"));
            flat.push(format!("label{i}"));
        }
        let mut payload = input("app", "actions", "body", 0);
        payload.actions = flat;
        let out = store.notify(payload, 1);
        let n = store.get(out.id).unwrap();
        assert!(n.actions.len() <= MAX_ACTIONS);
        assert!(n.actions.iter().all(|a| !a.key.is_empty()));
        assert_eq!(n.actions[0].key, "k");
        assert_eq!(n.actions.iter().filter(|a| a.key == "k").count(), 1);
        assert!(n
            .actions
            .iter()
            .all(|a| a.key.chars().count() <= MAX_ACTION_KEY_LEN));
    }

    #[test]
    fn timeout_resolution_and_expiry() {
        assert_eq!(resolve_timeout_ms(-1, Urgency::Low), DEFAULT_TIMEOUT_MS);
        assert_eq!(resolve_timeout_ms(-1, Urgency::Normal), DEFAULT_TIMEOUT_MS);
        assert_eq!(resolve_timeout_ms(-1, Urgency::Critical), 0);
        assert_eq!(resolve_timeout_ms(-7, Urgency::Normal), DEFAULT_TIMEOUT_MS);
        assert_eq!(resolve_timeout_ms(0, Urgency::Critical), 0);
        assert_eq!(resolve_timeout_ms(1234, Urgency::Normal), 1234);
        assert_eq!(
            resolve_timeout_ms(i32::MAX, Urgency::Normal),
            MAX_TIMEOUT_MS
        );
        assert_eq!(resolve_timeout_ms(100, Urgency::Critical), 100);

        let mut store = NotificationStore::new();
        let expiring = store.notify(input("app", "soon", "body", 1000), 100);
        let never = store.notify(input("app", "sticky", "body", 0), 100);
        let critical = {
            let mut payload = input("app", "critical", "body", -1);
            payload.hints.urgency = Some(Urgency::Critical);
            store.notify(payload, 100)
        };
        assert_eq!(store.get(expiring.id).unwrap().timeout_ms, 1000);
        assert_eq!(store.get(never.id).unwrap().timeout_ms, 0);
        assert_eq!(store.get(critical.id).unwrap().timeout_ms, 0);

        assert!(store.tick(1099).is_empty());
        assert_eq!(
            store.tick(1100),
            vec![(expiring.id, NotificationCloseReason::EXPIRED)]
        );
        // Expiry only pops the popup: the entry stays active in history and
        // unread, and the expiry marker makes the event one-shot.
        assert!(store.is_active(expiring.id));
        assert!(store.is_expired(expiring.id));
        assert_eq!(store.expired_at(expiring.id), Some(1100));
        assert_eq!(
            store.close_reason(expiring.id),
            Some(NotificationCloseReason::EXPIRED)
        );
        assert!(store.tick(1_000_000_000).is_empty());
        assert!(store.is_active(never.id));
        assert!(store.is_active(critical.id));
        assert_eq!(store.active_popups().len(), 2);
        assert_eq!(store.history().len(), 3);
        let snapshot = store.snapshot();
        assert_eq!(snapshot.history.len(), 3);
        assert_eq!(snapshot.unread_count, 3);
        assert_eq!(snapshot.popups.len(), 2);
        assert!(
            !snapshot
                .history
                .iter()
                .find(|n| n.id == expiring.id)
                .unwrap()
                .popup
        );
    }

    #[test]
    fn expiry_is_separate_from_dismissal_and_emits_once() {
        let mut store = NotificationStore::new();
        let expiring = store.notify(input("app", "expiring", "body", 250), 1_000);
        let sticky = store.notify(input("app", "sticky", "body", 0), 1_000);
        assert_eq!(store.tick(1_249).len(), 0);
        assert_eq!(
            store.tick(1_250),
            vec![(expiring.id, NotificationCloseReason::EXPIRED)]
        );
        // Repeated ticks must not re-emit or drop the expired item.
        assert!(store.tick(1_251).is_empty());
        assert!(store.tick(99_999).is_empty());
        let snapshot = store.snapshot();
        let ids: Vec<u32> = snapshot.history.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![sticky.id, expiring.id]);
        assert_eq!(snapshot.unread_count, 2);
        assert_eq!(snapshot.popups.len(), 1);
        assert_eq!(snapshot.popups[0].id, sticky.id);

        // Dismissing the expired history card removes it from the shade and
        // unread count, and records the dismissal reason instead of expiry.
        assert!(store.close(expiring.id, NotificationCloseReason::DISMISSED, 2_000));
        let snapshot = store.snapshot();
        assert_eq!(snapshot.history.len(), 1);
        assert_eq!(snapshot.history[0].id, sticky.id);
        assert_eq!(snapshot.unread_count, 1);
        assert_eq!(
            store.close_reason(expiring.id),
            Some(NotificationCloseReason::DISMISSED)
        );
        assert_eq!(store.closed_at(expiring.id), Some(2_000));
        assert!(store.tick(2_001).is_empty());
    }

    #[test]
    fn popup_pause_freezes_remaining_time_without_resetting_arrival_age() {
        let mut store = NotificationStore::new();
        let first = store.notify(input("app", "first", "body", 1_000), 10_000);
        assert_eq!(store.get(first.id).unwrap().timestamp_ms, 10_000);
        assert!(store.tick(10_500).is_empty());

        store.set_popup_expiry_paused(true, 10_500);
        // Idempotent pause must not recompute the frozen remaining time.
        store.set_popup_expiry_paused(true, 18_000);
        assert_eq!(store.get(first.id).unwrap().timestamp_ms, 10_000);
        assert!(store.tick(60_000).is_empty());
        // A notification arriving while paused gets its full timeout back.
        let second = store.notify(input("app", "second", "body", 1_000), 11_000);
        store.set_popup_expiry_paused(false, 20_000);
        assert_eq!(store.get(first.id).unwrap().timestamp_ms, 10_000);
        assert_eq!(store.get(second.id).unwrap().timestamp_ms, 11_000);

        // First had 500ms left at pause; second restarts from full 1000ms.
        assert!(store.tick(20_499).is_empty());
        assert_eq!(
            store.tick(20_500),
            vec![(first.id, NotificationCloseReason::EXPIRED)]
        );
        assert!(store.tick(20_999).is_empty());
        assert_eq!(
            store.tick(21_000),
            vec![(second.id, NotificationCloseReason::EXPIRED)]
        );
        let snapshot = store.snapshot();
        assert_eq!(snapshot.history.len(), 2);
        assert_eq!(snapshot.unread_count, 2);
        assert!(snapshot.popups.is_empty());
    }

    #[test]
    fn expired_entries_stay_invokable_until_dismissed() {
        let mut store = NotificationStore::new();
        let mut payload = input("app", "expiring", "body", 100);
        payload.actions = vec!["default".to_string(), "Open".to_string()];
        let expiring = store.notify(payload, 0);
        assert_eq!(
            store.tick(100),
            vec![(expiring.id, NotificationCloseReason::EXPIRED)]
        );
        // Expiry drops only the popup: the shade card keeps working actions.
        assert!(store.invoke_action(expiring.id, "default"));
        assert!(store.close(expiring.id, NotificationCloseReason::DISMISSED, 200));
        assert!(!store.invoke_action(expiring.id, "default"));
    }

    #[test]
    fn repeated_pause_cycles_preserve_remaining_time() {
        let mut store = NotificationStore::new();
        let note = store.notify(input("app", "paused twice", "body", 1_000), 0);
        // Run 300ms, pause 5s, run 300ms, pause again: 400ms must remain.
        store.set_popup_expiry_paused(true, 300);
        store.set_popup_expiry_paused(false, 5_300);
        assert!(store.tick(5_599).is_empty());
        store.set_popup_expiry_paused(true, 5_600);
        assert!(store.tick(99_999).is_empty());
        store.set_popup_expiry_paused(false, 100_000);
        assert!(store.tick(100_399).is_empty());
        assert_eq!(
            store.tick(100_400),
            vec![(note.id, NotificationCloseReason::EXPIRED)]
        );
        // Arrival age never moved through either pause.
        assert_eq!(store.get(note.id).unwrap().timestamp_ms, 0);
    }

    #[test]
    fn hidden_non_popup_notifications_do_not_expire() {
        let mut store = NotificationStore::new();
        store.set_dnd(true);
        let hidden = store.notify(input("app", "held", "body", 100), 0);
        assert!(!hidden.popup);
        assert!(store.tick(10_000).is_empty());
        assert!(!store.is_expired(hidden.id));
        assert_eq!(store.snapshot().history.len(), 1);

        store.set_dnd(false);
        let dropped = store.notify(input("app", "dropped", "body", 100), 0);
        assert!(store.drop_popup(dropped.id));
        assert!(store.tick(10_000).is_empty());
        assert!(!store.is_expired(dropped.id));
        assert_eq!(store.snapshot().history.len(), 2);
    }

    #[test]
    fn history_is_bounded_newest_first() {
        let mut store = NotificationStore::with_limits(5, 3);
        for i in 0..7u32 {
            let outcome = store.notify(input("app", &format!("n{i}"), "body", 0), i as u64);
            assert_eq!(outcome.id, i + 1);
        }
        let history = store.history();
        assert_eq!(history.len(), 5);
        let ids: Vec<u32> = history.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![7, 6, 5, 4, 3]);
        let popup_ids: Vec<u32> = store.active_popups().iter().map(|n| n.id).collect();
        assert_eq!(popup_ids, vec![5, 6, 7]);
        // Evicted notifications are no longer active/known.
        assert!(!store.is_active(1));
        assert!(!store.is_active(2));
    }

    #[test]
    fn popup_limit_evicts_oldest_but_keeps_history() {
        let mut store = NotificationStore::new();
        for i in 0..4u32 {
            let outcome = store.notify(input("app", &format!("n{i}"), "body", 0), i as u64);
            assert!(outcome.popup);
        }
        let popups = store.active_popups();
        assert_eq!(popups.len(), DEFAULT_MAX_VISIBLE_POPUPS);
        let ids: Vec<u32> = popups.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![2, 3, 4]);
        assert_eq!(store.history().len(), 4);
        let oldest = store.get(1).unwrap();
        assert!(!oldest.popup);
        assert!(store.is_active(1));
        assert!(popups.iter().all(|n| n.popup));
    }

    #[test]
    fn popups_now_expires_timed_out_popups() {
        let mut store = NotificationStore::new();
        let a = store.notify(input("app", "a", "body", 100), 0);
        let b = store.notify(input("app", "b", "body", 500), 50);
        assert_eq!(store.popups(99).len(), 2);
        let visible = store.popups(100);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, b.id);
        assert_eq!(
            store.close_reason(a.id),
            Some(NotificationCloseReason::EXPIRED)
        );
        assert_eq!(store.history().len(), 2);
        assert_eq!(store.snapshot().history.len(), 2);
        assert_eq!(store.snapshot().unread_count, 2);
        assert!(store.popups(1_000).iter().all(|n| n.id != a.id));
        assert_eq!(store.tick(1_001), Vec::new());
    }

    #[test]
    fn dnd_suppresses_popups_but_keeps_history_and_unread() {
        let mut store = NotificationStore::new();
        let before = store.notify(input("app", "before", "body", 0), 1);
        assert!(before.popup);
        assert_eq!(store.active_popups().len(), 1);

        store.set_dnd(true);
        assert!(store.dnd());
        assert!(store.active_popups().is_empty());
        assert_eq!(store.history().len(), 1);
        assert!(store.is_active(before.id));
        assert!(!store.get(before.id).unwrap().popup);

        let during = store.notify(input("app", "during", "body", 0), 2);
        assert!(!during.popup);
        assert!(store.active_popups().is_empty());
        assert_eq!(store.history().len(), 2);
        assert_eq!(store.unread_count(), 2);
        assert!(store.is_active(during.id));

        store.set_dnd(false);
        assert!(!store.dnd());
        assert!(store.active_popups().is_empty());
        let after = store.notify(input("app", "after", "body", 0), 3);
        assert!(after.popup);
        assert_eq!(store.active_popups().len(), 1);
    }

    #[test]
    fn unread_mark_seen_and_clear() {
        let mut store = NotificationStore::new();
        let a = store.notify(input("app", "a", "body", 0), 1);
        let b = store.notify(input("app", "b", "body", 0), 2);
        assert_eq!(store.unread_count(), 2);
        assert!(store.mark_seen_id(a.id));
        assert!(!store.mark_seen_id(a.id));
        assert_eq!(store.unread_count(), 1);
        assert!(store.mark_seen_id(999) == false);
        store.mark_seen();
        assert_eq!(store.unread_count(), 0);

        // Replacing marks the entry unread again.
        let mut replacement = input("app", "b2", "body", 0);
        replacement.replaces_id = b.id;
        store.notify(replacement, 3);
        assert_eq!(store.unread_count(), 1);

        store.set_dnd(true);
        store.clear();
        assert!(store.is_empty());
        assert!(store.history().is_empty());
        assert!(store.active_popups().is_empty());
        assert_eq!(store.unread_count(), 0);
        assert!(store.dnd());
    }

    #[test]
    fn ids_wrap_safely_and_skip_zero_and_collisions() {
        let mut store = NotificationStore::with_history_limit(10);
        store.next_id = u32::MAX;
        let a = store.notify(input("app", "a", "body", 0), 1);
        assert_eq!(a.id, u32::MAX);
        let b = store.notify(input("app", "b", "body", 0), 2);
        assert_eq!(b.id, 1);
        let c = store.notify(input("app", "c", "body", 0), 3);
        assert_eq!(c.id, 2);

        // Force a collision with an existing id: allocator must skip it.
        store.next_id = 1;
        let d = store.notify(input("app", "d", "body", 0), 4);
        assert_eq!(d.id, 3);

        // Zero is never allocated even if internal cursor is corrupted.
        store.next_id = 0;
        let e = store.notify(input("app", "e", "body", 0), 5);
        assert_ne!(e.id, 0);
        let ids: Vec<u32> = store.history().iter().map(|n| n.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
    }

    #[test]
    fn hints_parse_from_owned_map_and_image_data() {
        let mut data = vec![0u8; 4 * 2 * 2];
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = i as u8;
        }
        let image = owned_image_structure(2, 2, 8, true, 8, 4, data.clone());
        let map = hint_map(vec![
            ("urgency", OwnedValue::from(2u8)),
            ("category", owned_str("im.received")),
            ("desktop-entry", owned_str("app.desktop")),
            ("resident", OwnedValue::from(true)),
            ("transient", OwnedValue::from(true)),
            ("image-path", owned_str("/tmp/icon.png")),
            ("image-data", image),
            ("unknown", OwnedValue::from(42u32)),
        ]);
        let hints = hints_from_dbus(&map);
        assert_eq!(hints.urgency, Some(Urgency::Critical));
        assert_eq!(hints.category.as_deref(), Some("im.received"));
        assert_eq!(hints.desktop_entry.as_deref(), Some("app.desktop"));
        assert!(hints.resident);
        assert!(hints.transient);
        assert_eq!(hints.image_path.as_deref(), Some("/tmp/icon.png"));
        let img = hints.image.expect("valid image-data");
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        assert_eq!(img.stride, 8);
        assert!(img.has_alpha);
        assert_eq!(img.bits_per_sample, 8);
        assert_eq!(img.channels, 4);
        assert!(img.premultiplied_rgba);
        assert_eq!(img.data, data);
        assert!(img.is_valid());

        // Legacy image_data spelling and wrong hint types.
        let map = hint_map(vec![
            ("urgency", OwnedValue::from(9u8)),
            ("category", OwnedValue::from(3u32)),
            ("resident", owned_str("yes")),
            (
                "image_data",
                owned_image_structure(1, 1, 4, false, 8, 4, vec![1, 2, 3, 4]),
            ),
        ]);
        let hints = hints_from_dbus(&map);
        assert_eq!(hints.urgency, None);
        assert_eq!(hints.category, None);
        assert!(!hints.resident);
        assert!(hints.image.is_some());

        // A string where a byte is required must not parse either.
        let bad_urgency = hint_map(vec![("urgency", owned_str("high"))]);
        assert_eq!(hints_from_dbus(&bad_urgency).urgency, None);
    }

    #[test]
    fn image_data_rejects_invalid_or_oversized_payloads() {
        let valid = || vec![0u8; 4];
        // Non-structure and wrong arity.
        assert!(parse_image_data_value(&Value::from(42u32)).is_none());
        let short = StructureBuilder::new()
            .add_field(1i32)
            .add_field(1i32)
            .build()
            .unwrap();
        assert!(parse_image_data_value(&Value::from(short)).is_none());
        // Too large dimensions (even though bytes are small via bad stride,
        // dimension bound must reject first).
        let big_dim = owned_image_structure(1025, 1, 1025 * 4, false, 8, 4, vec![0u8; 1025 * 4]);
        assert!(parse_image_data_value(&big_dim).is_none());
        // Invalid samples/channels.
        assert!(
            parse_image_data_value(&owned_image_structure(1, 1, 4, false, 16, 4, valid()))
                .is_none()
        );
        assert!(
            parse_image_data_value(&owned_image_structure(1, 1, 4, false, 8, 0, valid())).is_none()
        );
        assert!(
            parse_image_data_value(&owned_image_structure(1, 1, 4, false, 8, 5, valid())).is_none()
        );
        // Stride smaller than width * channels, and mismatched data length.
        assert!(
            parse_image_data_value(&owned_image_structure(2, 1, 4, false, 8, 4, vec![0u8; 4]))
                .is_none()
        );
        assert!(
            parse_image_data_value(&owned_image_structure(1, 1, 4, false, 8, 4, vec![0u8; 3]))
                .is_none()
        );
        // Byte budget exceeded (1024 * 1024 * 4 channels > 8 MiB would be
        // rejected by dimension/stride budget; use dimensions within bounds
        // with a stride*height product beyond 8 MiB via 1024x1024x8+ bytes).
        // 1024x1024 with 8-bit 4 channels needs ~4 MiB, so exceeding 8 MiB
        // requires an inflated stride.
        let excessive_stride: usize = 1024 * 4 + 4097; // * 1024 > 8 MiB
        assert!(excessive_stride * 1024 > MAX_IMAGE_BYTES);
        // The budget check rejects before any large payload is considered.
        assert!(parse_image_data_value(&owned_image_structure(
            1024,
            1024,
            excessive_stride as i32,
            true,
            8,
            4,
            vec![0u8; 1],
        ))
        .is_none());
    }

    #[test]
    fn from_dbus_input_and_image_validation_in_store() {
        let map = hint_map(vec![
            ("urgency", OwnedValue::from(0u8)),
            (
                "image-data",
                owned_image_structure(1, 1, 4, true, 8, 4, vec![7; 4]),
            ),
        ]);
        let input = NotificationInput::from_dbus(
            "app".to_string(),
            0,
            String::new(),
            "summary".to_string(),
            "body".to_string(),
            vec!["a".to_string(), "b".to_string()],
            &map,
            250,
        );
        let mut store = NotificationStore::new();
        let out = store.notify(input, 0);
        let n = store.get(out.id).unwrap();
        assert_eq!(n.urgency, Urgency::Low);
        assert_eq!(n.timeout_ms, 250);
        assert_eq!(n.actions.len(), 1);
        assert!(n.image.is_some());
        assert_eq!(n.app_icon, None);
    }
}

#[cfg(test)]
mod pref_tests {
    use super::*;
    use serde_json::json;

    fn object(value: serde_json::Value) -> JsonMap<String, JsonValue> {
        value.as_object().cloned().unwrap()
    }

    fn input(summary: &str, urgency: Option<Urgency>, timeout: i32) -> NotificationInput {
        let mut hints = NotificationHints::default();
        hints.urgency = urgency;
        NotificationInput::new("app", 0, "", summary, "body", Vec::new(), hints, timeout)
    }

    fn hint_map(pairs: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect()
    }

    fn owned_str(text: &str) -> OwnedValue {
        Value::from(text).try_into_owned().unwrap()
    }

    #[test]
    fn defaults_match_lucid_prefs() {
        let p = NotificationPrefs::default();
        assert!(p.toast_enabled);
        assert_eq!(p.toast_max_visible, 3);
        assert_eq!(p.toast_timeout, 5);
        assert!(p.toast_use_app_timeout);
        assert!(p.toast_critical_sticky);
        assert!(p.toast_show_body);
        assert_eq!(p.toast_body_lines, 4);
        assert!(p.toast_show_actions);
        assert!(!p.do_not_disturb);
        assert_eq!(p.notif_max_history, 50);
        assert!(p.notif_show_icons);
        assert!(p.notif_timestamps);
        assert!(p.notif_progress);
        assert!(NOTIFICATION_PREF_KEYS.contains(&KEY_NOTIF_SHOW_ICONS));
        assert!(NOTIFICATION_PREF_KEYS.contains(&KEY_NOTIF_TIMESTAMPS));
        assert!(NOTIFICATION_PREF_KEYS.contains(&KEY_NOTIF_PROGRESS));
    }

    #[test]
    fn lucid_config_and_extra_overrides_layer_and_clamp() {
        let lucid = NotificationPrefs::from_lucid_bytes(
            br#"{"toastEnabled":false,"toastMaxVisible":99,"toastTimeout":12,
                "toastBodyLines":0,"notifMaxHistory":500,"doNotDisturb":true,
                "notifShowIcons":false,"notifTimestamps":false,"notifProgress":false,
                "unknown":1}"#,
        );
        assert!(!lucid.toast_enabled);
        assert_eq!(lucid.toast_max_visible, 6);
        assert_eq!(lucid.toast_timeout, 12);
        assert_eq!(lucid.toast_body_lines, 1);
        assert_eq!(lucid.notif_max_history, 200);
        assert!(lucid.do_not_disturb);
        assert!(!lucid.notif_show_icons);
        assert!(!lucid.notif_timestamps);
        assert!(!lucid.notif_progress);

        let mut effective = lucid.clone();
        effective.apply_extra(&object(json!({
            "toastEnabled": true,
            "toastTimeout": 9,
            "doNotDisturb": false,
            "toastBodyLines": "bad",
            "notifShowIcons": true,
            "notifTimestamps": "bad",
            "notifProgress": true
        })));
        assert!(effective.toast_enabled);
        assert_eq!(effective.toast_timeout, 9);
        assert!(!effective.do_not_disturb);
        assert_eq!(effective.toast_body_lines, 1);
        assert_eq!(effective.toast_max_visible, 6);
        assert!(effective.notif_show_icons);
        assert!(!effective.notif_timestamps);
        assert!(effective.notif_progress);

        assert_eq!(
            NotificationPrefs::from_extra(&object(json!({"toastTimeout": 30}))).toast_timeout,
            30
        );
        assert_eq!(
            NotificationPrefs::from_lucid_bytes(b"not json"),
            NotificationPrefs::default()
        );
    }

    #[test]
    fn timeout_rules_follow_lucid_toast_ms_for() {
        let p = NotificationPrefs::default();
        assert_eq!(p.timeout_ms_for(-1, Urgency::Normal), 5_000);
        assert_eq!(p.timeout_ms_for(1_200, Urgency::Normal), 1_200);
        assert_eq!(p.timeout_ms_for(0, Urgency::Normal), 0);
        assert_eq!(p.timeout_ms_for(1_200, Urgency::Critical), 0);
        assert_eq!(p.timeout_ms_for(-1, Urgency::Critical), 0);

        let mut custom = p.clone();
        custom.toast_timeout = 12;
        custom.toast_critical_sticky = false;
        custom.toast_use_app_timeout = false;
        assert_eq!(custom.timeout_ms_for(-1, Urgency::Normal), 12_000);
        assert_eq!(custom.timeout_ms_for(1_200, Urgency::Normal), 12_000);
        assert_eq!(custom.timeout_ms_for(1_200, Urgency::Critical), 12_000);
        assert_eq!(custom.timeout_ms_for(0, Urgency::Normal), 0);
    }

    #[test]
    fn store_honors_toast_enabled_dnd_limits_and_reconfigure() {
        let mut prefs = NotificationPrefs::default();
        prefs.toast_max_visible = 2;
        prefs.notif_max_history = 10;
        prefs.toast_enabled = false;
        let mut store = NotificationStore::with_prefs(&prefs);
        let first = store.notify(input("hidden", None, -1), 1);
        assert!(!first.popup);
        assert!(store.active_popups().is_empty());
        assert_eq!(store.history().len(), 1);

        prefs.toast_enabled = true;
        store.apply_prefs(&prefs);
        for i in 0..3 {
            let outcome = store.notify(input(&format!("n{i}"), None, -1), 10 + i);
            assert!(outcome.popup);
        }
        assert_eq!(store.active_popups().len(), 2);
        assert_eq!(store.history().len(), 4);

        prefs.do_not_disturb = true;
        store.apply_prefs(&prefs);
        assert!(store.active_popups().is_empty());
        assert!(store.dnd());
        let hidden = store.notify(input("dnd", None, -1), 20);
        assert!(!hidden.popup);

        prefs.do_not_disturb = false;
        prefs.notif_max_history = 10;
        store.apply_prefs(&prefs);
        for i in 0..20 {
            store.notify(input(&format!("h{i}"), None, -1), 30 + i);
        }
        assert_eq!(store.history().len(), 10);
    }

    #[test]
    fn progress_hint_parses_clamps_and_travels_to_notification() {
        let map = hint_map(vec![("value", OwnedValue::from(42u8))]);
        assert_eq!(hints_from_dbus(&map).progress, Some(42));

        let kde = hint_map(vec![("x-kde-value", OwnedValue::from(150i32))]);
        assert_eq!(hints_from_dbus(&kde).progress, Some(100));

        let negative = hint_map(vec![("value", OwnedValue::from(-5i32))]);
        assert_eq!(hints_from_dbus(&negative).progress, Some(0));

        let float = hint_map(vec![("value", OwnedValue::from(33.6f64))]);
        assert_eq!(hints_from_dbus(&float).progress, Some(34));

        let nan = hint_map(vec![("value", OwnedValue::from(f64::NAN))]);
        assert_eq!(hints_from_dbus(&nan).progress, None);
        let inf = hint_map(vec![("value", OwnedValue::from(f64::INFINITY))]);
        assert_eq!(hints_from_dbus(&inf).progress, None);
        let wrong = hint_map(vec![("value", owned_str("50"))]);
        assert_eq!(hints_from_dbus(&wrong).progress, None);
        let bool_value = hint_map(vec![("value", OwnedValue::from(true))]);
        assert_eq!(hints_from_dbus(&bool_value).progress, None);

        // Standard `value` wins over the legacy KDE spelling regardless of
        // map iteration order.
        let both = hint_map(vec![
            ("value", OwnedValue::from(70u8)),
            ("x-kde-value", OwnedValue::from(20i32)),
        ]);
        assert_eq!(hints_from_dbus(&both).progress, Some(70));

        let mut hints = NotificationHints::default();
        hints.progress = Some(255);
        let payload =
            NotificationInput::new("Progress", 0, "", "Copying", "42%", Vec::new(), hints, 0);
        let mut store = NotificationStore::new();
        let out = store.notify(payload, 0);
        assert_eq!(store.get(out.id).unwrap().progress, Some(100));

        let mut cleared = NotificationInput::new(
            "Progress",
            0,
            "",
            "Copying",
            "done",
            Vec::new(),
            NotificationHints::default(),
            0,
        );
        cleared.replaces_id = out.id;
        let replaced = store.notify(cleared, 1);
        assert_eq!(store.get(replaced.id).unwrap().progress, None);
    }

    #[test]
    fn relative_age_matches_lucid_labels() {
        assert_eq!(relative_age_label(1_000, 44_999), "now");
        assert_eq!(relative_age_label(0, 44_999), "now");
        assert_eq!(relative_age_label(0, 45_000), "1m");
        assert_eq!(relative_age_label(0, 60_000), "1m");
        assert_eq!(relative_age_label(0, 90_000), "2m");
        assert_eq!(relative_age_label(0, 3_600_000), "1h");
        assert_eq!(relative_age_label(0, 86_400_000), "1d");
        let date = relative_age_label(0, 604_800_000);
        assert!(
            date.contains('/'),
            "week-old label falls back to short date: {date}"
        );
        // Timestamps in the future clamp to now.
        assert_eq!(relative_age_label(10_000, 0), "now");
    }

    #[test]
    fn store_uses_configured_timeout() {
        let mut prefs = NotificationPrefs::default();
        prefs.toast_timeout = 9;
        prefs.toast_critical_sticky = false;
        prefs.toast_use_app_timeout = false;
        let mut store = NotificationStore::with_prefs(&prefs);
        let normal = store.notify(input("normal", Some(Urgency::Normal), 300), 0);
        let critical = store.notify(input("critical", Some(Urgency::Critical), -1), 0);
        assert_eq!(store.get(normal.id).unwrap().timeout_ms, 9_000);
        assert_eq!(store.get(critical.id).unwrap().timeout_ms, 9_000);
        assert!(store.tick(8_999).is_empty());
        assert_eq!(store.tick(9_000).len(), 2);
    }
}
