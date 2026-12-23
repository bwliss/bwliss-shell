// SPDX-License-Identifier: LicenseRef-Unknown
//! zbus freedesktop notification daemon service and shell handle.

use super::*;

/// Events published by the D-Bus notification service.
#[derive(Clone, Debug)]
pub enum NotifyEvent {
    /// The shared store changed; re-render popups/center from this snapshot.
    StoreChanged(Arc<NotificationStoreSnapshot>),
    /// The shell invoked a notification action. The D-Bus `ActionInvoked`
    /// signal has already been emitted.
    ActionInvoked {
        /// Notification id.
        id: u32,
        /// Action key that was invoked.
        key: String,
    },
    /// A notification closed (expired, dismissed, or closed by a D-Bus call).
    /// The D-Bus `NotificationClosed` signal has already been emitted.
    Closed {
        /// Notification id.
        id: u32,
        /// freedesktop close reason (see [`NotificationCloseReason`]).
        reason: u32,
    },
    /// A deduplicated service error (for example the session bus was
    /// unavailable when the service thread started).
    Error(String),
}

pub enum ControlMessage {
    Shutdown,
}

/// Shell-side handle to the shared notification store and D-Bus service.
///
/// Clamp/expiry operations mutate the model immediately and publish events;
/// call [`NotificationHandle::tick_expired`] periodically (or on a timer) to
/// expire timeouts.
pub struct NotificationHandle {
    state: Arc<Mutex<NotificationStore>>,
    events: Sender<NotifyEvent>,
    conn: Arc<Mutex<Option<zbus::blocking::Connection>>>,
    shutdown: Sender<ControlMessage>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl NotificationHandle {
    /// Return the current store snapshot.
    pub fn snapshot(&self) -> NotificationStoreSnapshot {
        let store = lock_state(&self.state);
        store.snapshot()
    }

    /// Submit a notification directly to the shared model (normally D-Bus
    /// `Notify` drives this; exposed for local integrations/tests). Emits
    /// `StoreChanged`.
    pub fn notify(&self, input: NotificationInput, now: u64) -> NotifyOutcome {
        let (outcome, snapshot) = {
            let mut store = lock_state(&self.state);
            let outcome = store.notify(input, now);
            (outcome, Arc::new(store.snapshot()))
        };
        self.publish_store_changed(snapshot);
        outcome
    }

    /// Close notification `id` as dismissed by the user (reason `2`). Returns
    /// `true` when an active notification was closed. Duplicate/unknown closes
    /// are no-ops.
    pub fn close(&self, id: u32) -> bool {
        self.close_with_reason(id, NotificationCloseReason::DISMISSED)
    }

    /// Hide a single popup without closing the notification (Lucid popupDrop).
    pub fn drop_popup(&self, id: u32) -> bool {
        let snapshot = {
            let mut store = lock_state(&self.state);
            if !store.drop_popup(id) {
                return false;
            }
            Arc::new(store.snapshot())
        };
        self.publish_store_changed(snapshot);
        true
    }

    /// Hide every visible popup while keeping notifications in history.
    pub fn hide_popups(&self) {
        let snapshot = {
            let mut store = lock_state(&self.state);
            if store.active_popups().is_empty() {
                return;
            }
            store.hide_popups();
            Arc::new(store.snapshot())
        };
        self.publish_store_changed(snapshot);
    }

    /// Close notification `id` with an explicit freedesktop close reason.
    /// Emits `NotificationClosed` on the bus plus `Closed` and `StoreChanged`
    /// events on success. An entry whose popup already expired already
    /// emitted `NotificationClosed(EXPIRED)`, so removing it from history
    /// does not emit a second close signal/event.
    pub fn close_with_reason(&self, id: u32, reason: u32) -> bool {
        let now = now_ms();
        let (snapshot, emit_closed) = {
            let mut store = lock_state(&self.state);
            let already_expired = store.expired_at(id).is_some();
            if !store.close(id, reason, now) {
                return false;
            }
            (Arc::new(store.snapshot()), !already_expired)
        };
        if emit_closed {
            self.emit_closed_signal(id, reason);
            let _ = self.events.send(NotifyEvent::Closed { id, reason });
        }
        self.publish_store_changed(snapshot);
        true
    }

    /// Invoke action `key` on notification `id`.
    ///
    /// Only active notifications carrying that action key are accepted.
    /// On success emits `ActionInvoked` on the bus and an `ActionInvoked`
    /// event. Returns `false` for unknown/closed ids, unknown keys, or
    /// duplicate invocations after the notification was closed.
    pub fn invoke_action(&self, id: u32, key: &str) -> bool {
        {
            let store = lock_state(&self.state);
            if !store.invoke_action(id, key) {
                return false;
            }
        }
        self.emit_action_signal(id, key);
        let _ = self.events.send(NotifyEvent::ActionInvoked {
            id,
            key: key.to_string(),
        });
        true
    }

    /// Enable or disable do-not-disturb. Emits `StoreChanged` when the flag
    /// changes.
    pub fn set_dnd(&self, enabled: bool) {
        let snapshot = {
            let mut store = lock_state(&self.state);
            if store.dnd() == enabled {
                return;
            }
            store.set_dnd(enabled);
            Arc::new(store.snapshot())
        };
        self.publish_store_changed(snapshot);
    }

    /// Apply shell-computed silencing from quiet hours or fullscreen DND.
    pub fn set_silenced(&self, silenced: bool) {
        let snapshot = {
            let mut store = lock_state(&self.state);
            let before = store.snapshot();
            store.set_silenced(silenced);
            let after = store.snapshot();
            (before != after).then_some(Arc::new(after))
        };
        if let Some(snapshot) = snapshot {
            self.publish_store_changed(snapshot);
        }
    }

    /// Send an inline reply for notification `id`: invokes an available reply
    /// action, emits the freedesktop-compatible `NotificationReplied` signal
    /// and closes the notification's popup.
    pub fn reply(&self, id: u32, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let key = {
            let store = lock_state(&self.state);
            let Some(notification) = store.get(id) else {
                return false;
            };
            if !store.is_active(id) {
                return false;
            }
            notification
                .actions
                .iter()
                .find(|action| {
                    let k = action.key.to_ascii_lowercase();
                    k == "inline-reply" || k == "reply"
                })
                .map(|action| action.key.clone())
        };
        if let Some(key) = key {
            let _ = self.invoke_action(id, &key);
        }
        let connection = { lock_state(&self.conn).clone() };
        if let Some(connection) = connection {
            let _ = connection.emit_signal(
                None::<()>,
                NOTIFICATIONS_OBJECT_PATH,
                NOTIFICATIONS_INTERFACE,
                "NotificationReplied",
                &(id, text),
            );
        }
        let _ = self.events.send(NotifyEvent::ActionInvoked {
            id,
            key: "inline-reply".to_owned(),
        });
        let _ = self.close_with_reason(id, NotificationCloseReason::DISMISSED);
        true
    }

    /// Close every active notification from `app` (case-insensitive).
    pub fn close_app(&self, app: &str) -> usize {
        let app = app.trim().to_lowercase();
        if app.is_empty() {
            return 0;
        }
        let ids: Vec<u32> = {
            let store = lock_state(&self.state);
            store
                .history()
                .into_iter()
                .filter(|notification| {
                    store.is_active(notification.id)
                        && notification.app_name.trim().to_lowercase() == app
                })
                .map(|notification| notification.id)
                .collect()
        };
        let mut closed = 0;
        for id in ids {
            if self.close_with_reason(id, NotificationCloseReason::DISMISSED) {
                closed += 1;
            }
        }
        closed
    }

    /// Apply updated notification preferences to the shared store. Emits
    /// `StoreChanged` when the resulting snapshot differs.
    pub fn apply_prefs(&self, prefs: &NotificationPrefs) {
        let (changed, snapshot) = {
            let mut store = lock_state(&self.state);
            let before = store.snapshot();
            store.apply_prefs(prefs);
            let after = store.snapshot();
            (before != after, after)
        };
        if changed {
            self.publish_store_changed(Arc::new(snapshot));
        }
    }

    /// Mark all notifications as read and emit `StoreChanged` if anything
    /// changed.
    pub fn mark_seen(&self) {
        let snapshot = {
            let mut store = lock_state(&self.state);
            if store.unread_count() == 0 {
                return;
            }
            store.mark_seen();
            Arc::new(store.snapshot())
        };
        self.publish_store_changed(snapshot);
    }

    /// Clear notification history and popups, emitting `StoreChanged` when
    /// anything was removed.
    pub fn clear(&self) {
        let snapshot = {
            let mut store = lock_state(&self.state);
            if store.is_empty() && store.active_popups().is_empty() {
                return;
            }
            store.clear();
            Arc::new(store.snapshot())
        };
        self.publish_store_changed(snapshot);
    }

    /// Freeze or resume active popup expiry clocks at `now`. Preserves the
    /// remaining timeout for each popup and emits no snapshot change.
    pub fn set_popup_expiry_paused(&self, paused: bool, now: u64) {
        let mut store = lock_state(&self.state);
        store.set_popup_expiry_paused(paused, now);
    }

    /// Expire timed-out popups at `now`. Each newly expired notification
    /// emits D-Bus `NotificationClosed` plus `Closed { id, reason: 1 }` once,
    /// then one `StoreChanged`; the entry stays in history and unread.
    /// Returns the expired `(id, reason)` pairs oldest first.
    pub fn tick_expired(&self, now: u64) -> Vec<(u32, u32)> {
        let (expired, snapshot) = {
            let mut store = lock_state(&self.state);
            let expired = store.tick(now);
            let snapshot = if expired.is_empty() {
                None
            } else {
                Some(Arc::new(store.snapshot()))
            };
            (expired, snapshot)
        };
        if let Some(snapshot) = snapshot {
            for &(id, reason) in &expired {
                self.emit_closed_signal(id, reason);
                let _ = self.events.send(NotifyEvent::Closed { id, reason });
            }
            self.publish_store_changed(snapshot);
        }
        expired
    }

    fn publish_store_changed(&self, snapshot: Arc<NotificationStoreSnapshot>) {
        let _ = self.events.send(NotifyEvent::StoreChanged(snapshot));
    }

    fn emit_closed_signal(&self, id: u32, reason: u32) {
        let connection = {
            let slot = lock_state(&self.conn);
            slot.clone()
        };
        if let Some(connection) = connection {
            if let Err(error) = connection.emit_signal(
                None::<()>,
                NOTIFICATIONS_OBJECT_PATH,
                NOTIFICATIONS_INTERFACE,
                "NotificationClosed",
                &(id, reason),
            ) {
                send_error_once(
                    &self.events,
                    &self.last_error,
                    format!("failed to emit NotificationClosed: {error}"),
                );
            }
        }
    }

    fn emit_action_signal(&self, id: u32, key: &str) {
        let connection = {
            let slot = lock_state(&self.conn);
            slot.clone()
        };
        if let Some(connection) = connection {
            if let Err(error) = connection.emit_signal(
                None::<()>,
                NOTIFICATIONS_OBJECT_PATH,
                NOTIFICATIONS_INTERFACE,
                "ActionInvoked",
                &(id, key),
            ) {
                send_error_once(
                    &self.events,
                    &self.last_error,
                    format!("failed to emit ActionInvoked: {error}"),
                );
            }
        }
    }
}

impl Drop for NotificationHandle {
    fn drop(&mut self) {
        // Best effort: never join the thread here. The service thread wakes
        // from recv_timeout, closes its connection, and exits on its own.
        let _ = self.shutdown.send(ControlMessage::Shutdown);
    }
}

/// Entry point for spawning the native freedesktop notification daemon.
pub struct NotificationService;

impl NotificationService {
    /// Spawn the background D-Bus service thread and return a shell handle
    /// plus an event receiver.
    ///
    /// The thread owns the blocking zbus connection and requests the
    /// `org.freedesktop.Notifications` name. If the session bus is
    /// unavailable (or the name cannot be acquired), the thread emits a
    /// single deduplicated [`NotifyEvent::Error`] and exits quietly without
    /// panicking; the returned handle still drives the local model.
    ///
    /// Dropping the handle requests shutdown via the control channel without
    /// joining/blocking.
    pub fn spawn() -> (NotificationHandle, Receiver<NotifyEvent>) {
        Self::spawn_with_store(NotificationStore::new())
    }

    /// Spawn the daemon with effective notification preferences applied before
    /// the D-Bus name is requested.
    pub fn spawn_with_prefs(
        prefs: impl std::borrow::Borrow<NotificationPrefs>,
    ) -> (NotificationHandle, Receiver<NotifyEvent>) {
        Self::spawn_with_store(NotificationStore::with_prefs(prefs.borrow()))
    }

    fn spawn_with_store(store: NotificationStore) -> (NotificationHandle, Receiver<NotifyEvent>) {
        let state = Arc::new(Mutex::new(store));
        let conn = Arc::new(Mutex::new(None));
        let last_error = Arc::new(Mutex::new(None));
        let (events_tx, events_rx) = mpsc::channel();
        let (control_tx, control_rx) = mpsc::channel();

        let handle = NotificationHandle {
            state: state.clone(),
            events: events_tx.clone(),
            conn: conn.clone(),
            shutdown: control_tx,
            last_error: last_error.clone(),
        };

        let thread_state = state;
        let thread_events = events_tx.clone();
        let thread_conn = conn;
        let thread_error = last_error;
        let thread_handle_events = events_tx;
        let spawn_result = thread::Builder::new()
            .name("bwliss-notifications".to_string())
            .spawn(move || {
                run_service_thread(
                    thread_state,
                    thread_events,
                    thread_conn,
                    thread_error,
                    control_rx,
                );
            });
        if let Err(error) = spawn_result {
            send_error_once(
                &thread_handle_events,
                &handle.last_error,
                format!("failed to spawn notification service thread: {error}"),
            );
        }

        (handle, events_rx)
    }
}

pub fn run_service_thread(
    state: Arc<Mutex<NotificationStore>>,
    events: Sender<NotifyEvent>,
    conn_slot: Arc<Mutex<Option<zbus::blocking::Connection>>>,
    last_error: Arc<Mutex<Option<String>>>,
    control_rx: Receiver<ControlMessage>,
) {
    let interface = NotificationsInterface {
        state,
        events: events.clone(),
        last_error: last_error.clone(),
    };
    let build_result = zbus::blocking::connection::Builder::session()
        .and_then(|builder| builder.name(NOTIFICATIONS_BUS_NAME))
        .and_then(|builder| builder.serve_at(NOTIFICATIONS_OBJECT_PATH, interface))
        .and_then(|builder| builder.build());

    let connection = match build_result {
        Ok(connection) => connection,
        Err(error) => {
            send_error_once(
                &events,
                &last_error,
                format!("notification service unavailable: {error}"),
            );
            // Keep the thread parked until shutdown/disconnect so no sender
            // or receiver state is left dangling; waking is prompt.
            match control_rx.recv() {
                Ok(ControlMessage::Shutdown) | Err(_) => return,
            }
        }
    };

    {
        let mut slot = lock_state(&conn_slot);
        *slot = Some(connection.clone());
    }

    loop {
        match control_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(ControlMessage::Shutdown) => break,
            Err(RecvTimeoutError::Timeout) => {
                if connection.is_closed() {
                    send_error_once(
                        &events,
                        &last_error,
                        "notification service connection closed".to_string(),
                    );
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    {
        let mut slot = lock_state(&conn_slot);
        *slot = None;
    }
    let _ = connection.close();
}

pub fn lock_state<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

pub fn send_error_once(
    events: &Sender<NotifyEvent>,
    last_error: &Arc<Mutex<Option<String>>>,
    message: String,
) {
    let mut guard = lock_state(last_error);
    if guard.as_deref() == Some(message.as_str()) {
        return;
    }
    *guard = Some(message.clone());
    drop(guard);
    let _ = events.send(NotifyEvent::Error(message));
}

pub struct NotificationsInterface {
    state: Arc<Mutex<NotificationStore>>,
    events: Sender<NotifyEvent>,
    last_error: Arc<Mutex<Option<String>>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl NotificationsInterface {
    /// Return the capabilities honestly implemented by this server.
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "actions".to_string(),
            "body".to_string(),
            "inline-reply".to_string(),
            "persistence".to_string(),
        ]
    }

    /// freedesktop `Notify` method.
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let input = NotificationInput::from_dbus(
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            &hints,
            expire_timeout,
        );
        let now = now_ms();
        let (outcome, snapshot) = {
            let mut store = lock_state(&self.state);
            let outcome = store.notify(input, now);
            (outcome, Arc::new(store.snapshot()))
        };
        let _ = self.events.send(NotifyEvent::StoreChanged(snapshot));
        outcome.id
    }

    /// freedesktop `CloseNotification` method. Emits `NotificationClosed`
    /// with reason 3 when an active notification was closed. An already
    /// expired entry already emitted `NotificationClosed(EXPIRED)`, so it
    /// is removed from history without a duplicate signal.
    async fn close_notification(&self, id: u32, #[zbus(connection)] connection: &zbus::Connection) {
        let now = now_ms();
        let (snapshot, emit_closed) = {
            let mut store = lock_state(&self.state);
            let already_expired = store.expired_at(id).is_some();
            if !store.close(id, NotificationCloseReason::CLOSED_BY_CALL, now) {
                return;
            }
            (Arc::new(store.snapshot()), !already_expired)
        };
        if emit_closed {
            if let Err(error) = connection
                .emit_signal(
                    None::<()>,
                    NOTIFICATIONS_OBJECT_PATH,
                    NOTIFICATIONS_INTERFACE,
                    "NotificationClosed",
                    &(id, NotificationCloseReason::CLOSED_BY_CALL),
                )
                .await
            {
                send_error_once(
                    &self.events,
                    &self.last_error,
                    format!("failed to emit NotificationClosed: {error}"),
                );
            }
            let _ = self.events.send(NotifyEvent::Closed {
                id,
                reason: NotificationCloseReason::CLOSED_BY_CALL,
            });
        }
        let _ = self.events.send(NotifyEvent::StoreChanged(snapshot));
    }

    /// freedesktop `GetServerInformation` method:
    /// `(name, vendor, version, spec_version)`.
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "Bwliss".to_string(),
            "Bwliss".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
            "1.2".to_string(),
        )
    }

    /// Signal: a notification closed with a freedesktop reason.
    #[zbus(signal)]
    async fn notification_closed(
        signal_emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    /// Signal: a notification action was invoked.
    #[zbus(signal)]
    async fn action_invoked(
        signal_emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        action_key: String,
    ) -> zbus::Result<()>;

    /// Signal: an inline reply was sent for a notification.
    #[zbus(signal)]
    async fn notification_replied(
        signal_emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        text: String,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_handle() -> (
        NotificationHandle,
        Receiver<NotifyEvent>,
        Receiver<ControlMessage>,
    ) {
        let (events_tx, events_rx) = mpsc::channel();
        let (shutdown_tx, shutdown_rx) = mpsc::channel();
        let handle = NotificationHandle {
            state: Arc::new(Mutex::new(NotificationStore::new())),
            events: events_tx,
            conn: Arc::new(Mutex::new(None)),
            shutdown: shutdown_tx,
            last_error: Arc::new(Mutex::new(None)),
        };
        (handle, events_rx, shutdown_rx)
    }

    #[test]
    fn tick_expired_emits_closed_once_and_retains_history_unread() {
        let (handle, events_rx, _shutdown_rx) = test_handle();
        let outcome = handle.notify(
            NotificationInput::new(
                "app",
                0,
                "",
                "title",
                "body",
                Vec::new(),
                NotificationHints::default(),
                750,
            ),
            1_000,
        );
        // Drain the arrival StoreChanged.
        while events_rx.try_recv().is_ok() {}
        assert_eq!(
            handle.tick_expired(1_749),
            Vec::new()
        );
        assert_eq!(
            handle.tick_expired(1_750),
            vec![(outcome.id, NotificationCloseReason::EXPIRED)]
        );
        assert!(handle.tick_expired(1_751).is_empty());
        assert!(handle.tick_expired(99_999).is_empty());

        let mut closed_events = 0;
        let mut snapshots = 0;
        while let Ok(event) = events_rx.try_recv() {
            match event {
                NotifyEvent::Closed { id, reason } => {
                    assert_eq!(id, outcome.id);
                    assert_eq!(reason, NotificationCloseReason::EXPIRED);
                    closed_events += 1;
                }
                NotifyEvent::StoreChanged(snapshot) => {
                    assert!(snapshot.popups.is_empty());
                    assert_eq!(snapshot.history.len(), 1);
                    assert_eq!(snapshot.history[0].id, outcome.id);
                    assert_eq!(snapshot.unread_count, 1);
                    snapshots += 1;
                }
                _ => {}
            }
        }
        assert_eq!(closed_events, 1, "expiry emitted exactly once");
        assert_eq!(snapshots, 1, "one StoreChanged for the expiry tick");
        let snapshot = handle.snapshot();
        assert_eq!(snapshot.history.len(), 1);
        assert_eq!(snapshot.unread_count, 1);
        assert!(snapshot.popups.is_empty());
    }

    #[test]
    fn dismissing_expired_entry_removes_it_without_second_closed_event() {
        let (handle, events_rx, _shutdown_rx) = test_handle();
        let outcome = handle.notify(
            NotificationInput::new(
                "app",
                0,
                "",
                "title",
                "body",
                Vec::new(),
                NotificationHints::default(),
                500,
            ),
            1_000,
        );
        assert_eq!(
            handle.tick_expired(1_500),
            vec![(outcome.id, NotificationCloseReason::EXPIRED)]
        );
        while events_rx.try_recv().is_ok() {}
        assert!(handle.close_with_reason(outcome.id, NotificationCloseReason::DISMISSED));
        assert!(handle.snapshot().history.is_empty());
        let mut closed_events = 0;
        let mut snapshots = 0;
        while let Ok(event) = events_rx.try_recv() {
            match event {
                NotifyEvent::Closed { .. } => closed_events += 1,
                NotifyEvent::StoreChanged(_) => snapshots += 1,
                _ => {}
            }
        }
        assert_eq!(closed_events, 0, "no duplicate close after expiry");
        assert_eq!(snapshots, 1, "dismissal still publishes the removal");
        assert!(!handle.close_with_reason(outcome.id, NotificationCloseReason::DISMISSED));
    }

    #[test]
    fn handle_pause_preserves_remaining_popup_time() {
        let (handle, _events_rx, _shutdown_rx) = test_handle();
        let outcome = handle.notify(
            NotificationInput::new(
                "app",
                0,
                "",
                "title",
                "body",
                Vec::new(),
                NotificationHints::default(),
                600,
            ),
            2_000,
        );
        handle.set_popup_expiry_paused(true, 2_250);
        assert!(handle.tick_expired(50_000).is_empty());
        handle.set_popup_expiry_paused(false, 50_000);
        assert!(handle.tick_expired(50_349).is_empty());
        assert_eq!(
            handle.tick_expired(50_350),
            vec![(outcome.id, NotificationCloseReason::EXPIRED)]
        );
    }
}
