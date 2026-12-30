// SPDX-License-Identifier: MPL-2.0
//! zbus freedesktop notification daemon service and shell handle.

use super::*;

#[derive(Clone, Debug)]
pub enum NotifyEvent {

    StoreChanged(Arc<NotificationStoreSnapshot>),

    ActionInvoked {

        id: u32,

        key: String,
    },

    Closed {

        id: u32,

        reason: u32,
    },

    Error(String),
}

pub enum ControlMessage {
    Shutdown,
}

pub struct NotificationHandle {
    state: Arc<Mutex<NotificationStore>>,
    events: Sender<NotifyEvent>,
    conn: Arc<Mutex<Option<zbus::blocking::Connection>>>,
    shutdown: Sender<ControlMessage>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl NotificationHandle {

    pub fn snapshot(&self) -> NotificationStoreSnapshot {
        let store = lock_state(&self.state);
        store.snapshot()
    }

    pub fn notify(&self, input: NotificationInput, now: u64) -> NotifyOutcome {
        let (outcome, snapshot) = {
            let mut store = lock_state(&self.state);
            let outcome = store.notify(input, now);
            (outcome, Arc::new(store.snapshot()))
        };
        self.publish_store_changed(snapshot);
        outcome
    }

    pub fn close(&self, id: u32) -> bool {
        self.close_with_reason(id, NotificationCloseReason::DISMISSED)
    }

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

    pub fn set_popup_expiry_paused(&self, paused: bool, now: u64) {
        let mut store = lock_state(&self.state);
        store.set_popup_expiry_paused(paused, now);
    }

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

        let _ = self.shutdown.send(ControlMessage::Shutdown);
    }
}

pub struct NotificationService;

impl NotificationService {

    pub fn spawn() -> (NotificationHandle, Receiver<NotifyEvent>) {
        Self::spawn_with_store(NotificationStore::new())
    }

    pub fn spawn_with_prefs(
        prefs: impl std::borrow::Borrow<NotificationPrefs>,
    ) -> (NotificationHandle, Receiver<NotifyEvent>) {
        Self::spawn_with_store(NotificationStore::with_prefs(prefs.borrow()))
    }

    /// A handle without the D-Bus service, for processes that do not own it.
    pub fn idle(prefs: &NotificationPrefs) -> (NotificationHandle, Receiver<NotifyEvent>) {
        let (events, events_rx) = mpsc::channel();
        let (shutdown, _) = mpsc::channel();
        let handle = NotificationHandle {
            state: Arc::new(Mutex::new(NotificationStore::with_prefs(prefs))),
            events,
            conn: Arc::new(Mutex::new(None)),
            shutdown,
            last_error: Arc::new(Mutex::new(None)),
        };
        (handle, events_rx)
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
        let spawn_result = atomical::spawn_named("bwliss-notifications".to_string(), move || {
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

    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "actions".to_string(),
            "body".to_string(),
            "inline-reply".to_string(),
            "persistence".to_string(),
        ]
    }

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

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "Bwliss".to_string(),
            "Bwliss".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
            "1.2".to_string(),
        )
    }

    #[zbus(signal)]
    async fn notification_closed(
        signal_emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        signal_emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        action_key: String,
    ) -> zbus::Result<()>;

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

        while events_rx.try_recv().is_ok() {}
        assert_eq!(handle.tick_expired(1_749), Vec::new());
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
