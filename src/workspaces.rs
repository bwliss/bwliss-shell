// SPDX-License-Identifier: MPL-2.0
//! Live KitWM workspaces for the Bwliss bar.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::kit::{Kit, MonitorWorkspaces, Workspace};

/// How often the workspace worker polls `get all-tags`.
pub const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Upper bound for retry backoff after Kit IPC errors.
pub const MAX_RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Maximum workspace chips the bar can show at once (Lucid `workspacesShown`
/// caps at ten by default, and the bar also grows for higher active ids).
pub const MAX_VISIBLE_WORKSPACES: usize = 10;
/// Timeout for the one-shot keyboard-layout queries on the Kit socket.
const KEYBOARD_QUERY_TIMEOUT: Duration = Duration::from_millis(500);
const KEYBOARD_MAX_RESPONSE: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BarWorkspace {
    pub id: u32,
    pub focused: bool,
    pub occupied: bool,
}

impl From<Workspace> for BarWorkspace {
    fn from(workspace: Workspace) -> Self {
        Self {
            id: workspace.id,
            focused: workspace.focused,
            occupied: workspace.occupied,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceBar {
    pub workspaces: Vec<BarWorkspace>,
    pub hidden: usize,
}

impl WorkspaceBar {
    /// Only visible chips are material to the bar redraw; `hidden` is
    /// diagnostic overflow state.
    pub fn visually_same(&self, other: &Self) -> bool {
        self.workspaces == other.workspaces
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSelection {
    pub bar: WorkspaceBar,
    pub monitor: Option<String>,
    pub total: usize,
    pub multi_output: bool,
}

/// Select the tags for this single bar. Per-output bars are not implemented:
/// render one output deterministically, preferring the first monitor in server
/// order with a focused tag, then the first with tags, then the first monitor.
/// Overflow keeps the first [`MAX_VISIBLE_WORKSPACES`] tags and replaces the
/// last non-focused slots with any focused tags beyond the cap so the active
/// tag stays visible. A standard ten-workspace Kit setup is shown in full.
pub fn select_workspaces(monitors: &[MonitorWorkspaces]) -> WorkspaceSelection {
    let multi_output = monitors.len() > 1;
    let Some(selected) = monitors
        .iter()
        .find(|monitor| monitor.workspaces.iter().any(|workspace| workspace.focused))
        .or_else(|| {
            monitors
                .iter()
                .find(|monitor| !monitor.workspaces.is_empty())
        })
        .or_else(|| monitors.first())
    else {
        return WorkspaceSelection::default();
    };
    let total = selected.workspaces.len();
    let mut visible: Vec<BarWorkspace> = selected
        .workspaces
        .iter()
        .take(MAX_VISIBLE_WORKSPACES)
        .copied()
        .map(BarWorkspace::from)
        .collect();
    for workspace in selected.workspaces.iter().skip(MAX_VISIBLE_WORKSPACES) {
        if !workspace.focused {
            continue;
        }
        let Some(slot) = visible.iter().rposition(|item| !item.focused) else {
            break;
        };
        visible[slot] = BarWorkspace::from(*workspace);
    }
    let hidden = total.saturating_sub(visible.len());
    WorkspaceSelection {
        bar: WorkspaceBar {
            workspaces: visible,
            hidden,
        },
        monitor: Some(selected.monitor.clone()),
        total,
        multi_output,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceUpdate {
    Snapshot(Vec<MonitorWorkspaces>),
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewOutcome {
    pub id: u32,
    pub result: Result<(), String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchOutcome {
    Queued,
    AlreadyPending,
    Unavailable,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkerSignal {
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitOutcome {
    TimedOut,
    Refresh,
    Stop,
}

/// Owns the pinned Kit client plus the polling and view-dispatch workers.
pub struct WorkspaceService {
    kit: Option<Kit>,
    updates: Receiver<WorkspaceUpdate>,
    view_results: Receiver<ViewOutcome>,
    view_results_tx: Sender<ViewOutcome>,
    pending_views: HashSet<u32>,
    paused: Arc<AtomicBool>,
    stop: Option<Sender<WorkerSignal>>,
}

impl WorkspaceService {
    pub fn from_env() -> Self {
        let kit = Kit::from_env().map_err(|err| err.to_string());
        Self::start(kit, POLL_INTERVAL, MAX_RETRY_INTERVAL)
    }

    fn start(kit: Result<Kit, String>, poll_interval: Duration, max_retry: Duration) -> Self {
        let (updates_tx, updates) = mpsc::channel();
        let (view_results_tx, view_results) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let paused = Arc::new(AtomicBool::new(false));
        let mut service = Self {
            kit: None,
            updates,
            view_results,
            view_results_tx,
            pending_views: HashSet::new(),
            paused: Arc::clone(&paused),
            stop: None,
        };
        match kit {
            Ok(kit) => {
                let poller_kit = kit.clone();
                let poller_updates = updates_tx.clone();
                let poller_paused = Arc::clone(&paused);
                let spawned = atomical::spawn_named("bwliss-kit-workspaces".to_owned(), move || {
                        poll_loop(
                            poller_kit,
                            poller_updates,
                            stop_rx,
                            poller_paused,
                            poll_interval,
                            max_retry,
                        );
                    });
                match spawned {
                    Ok(_) => {
                        service.kit = Some(kit);
                        service.stop = Some(stop_tx);
                    }
                    Err(err) => {
                        let _ = updates_tx.send(WorkspaceUpdate::Unavailable(format!(
                            "could not start workspace worker: {err}"
                        )));
                    }
                }
            }
            Err(err) => {
                let _ = updates_tx.send(WorkspaceUpdate::Unavailable(err));
            }
        }
        service
    }

    /// Pauses or resumes legacy Unix-socket polling when shared memory is live.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn try_next_update(&self) -> Option<WorkspaceUpdate> {
        match self.updates.try_recv() {
            Ok(update) => Some(update),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    pub fn poll_view_results(&mut self) -> Vec<ViewOutcome> {
        let mut results = Vec::new();
        loop {
            match self.view_results.try_recv() {
                Ok(outcome) => {
                    self.pending_views.remove(&outcome.id);
                    if outcome.result.is_ok() {
                        self.request_refresh();
                    }
                    results.push(outcome);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        results
    }

    /// Wakes the workspace worker so a completed view dispatch is reflected
    /// without waiting for the fallback poll interval.
    pub fn request_refresh(&self) {
        if let Some(stop) = &self.stop {
            let _ = stop.send(WorkerSignal::Refresh);
        }
    }

    /// Starts `Kit::view` on a per-request worker thread. Repeated clicks on an
    /// id that is still pending are ignored rather than queued.
    pub fn dispatch_view(&mut self, id: u32) -> DispatchOutcome {
        let Some(kit) = self.kit.clone() else {
            return DispatchOutcome::Unavailable;
        };
        if !self.pending_views.insert(id) {
            return DispatchOutcome::AlreadyPending;
        }
        let results = self.view_results_tx.clone();
        let spawned = atomical::spawn_named(format!("bwliss-kit-view-{id}"), move || {
                let result = kit.view(id).map_err(|err| err.to_string());
                let _ = results.send(ViewOutcome { id, result });
            });
        match spawned {
            Ok(_) => DispatchOutcome::Queued,
            Err(_) => {
                self.pending_views.remove(&id);
                DispatchOutcome::Failed
            }
        }
    }
}

impl Drop for WorkspaceService {
    fn drop(&mut self) {
        drop(self.stop.take());
    }
}

/// Normalizes the xkb layout name the way Lucid's bar does: the parenthesised
/// short name when present, otherwise the name itself, upper-cased and capped
/// at three characters.
pub fn format_keyboard_layout_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let short = match (trimmed.find('('), trimmed.find(')')) {
        (Some(start), Some(end)) if end > start + 1 => &trimmed[start + 1..end],
        _ => trimmed,
    };
    let label: String = short
        .trim()
        .chars()
        .take(3)
        .flat_map(char::to_uppercase)
        .collect();
    (!label.is_empty()).then_some(label)
}

/// Parses `{"layout":"..."}` from Kit's `get keyboardlayout` response.
pub fn parse_keyboard_layout_response(response: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(response.trim()).ok()?;
    let layout = value.get("layout")?.as_str()?;
    format_keyboard_layout_name(layout)
}

fn kit_request_line(kit_path: &std::path::Path, request: &str) -> Option<String> {
    let mut stream = UnixStream::connect(kit_path).ok()?;
    let _ = stream.set_write_timeout(Some(KEYBOARD_QUERY_TIMEOUT));
    let _ = stream.set_read_timeout(Some(KEYBOARD_QUERY_TIMEOUT));
    stream.write_all(request.as_bytes()).ok()?;
    stream.write_all(b"\n").ok()?;
    stream.flush().ok()?;
    let deadline = Instant::now() + KEYBOARD_QUERY_TIMEOUT;
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 256];
    while bytes.len() < KEYBOARD_MAX_RESPONSE {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return None;
        };
        if remaining.is_zero() {
            return None;
        }
        let _ = stream.set_read_timeout(Some(remaining));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                bytes.extend_from_slice(&chunk[..read]);
                if bytes.contains(&b'\n') {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let newline = bytes
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap_or(bytes.len());
    String::from_utf8(bytes[..newline].to_vec()).ok()
}

/// Queries the active xkb layout from the pinned Kit socket. Blocking up to
/// [`KEYBOARD_QUERY_TIMEOUT`]; call from a worker thread.
pub fn query_keyboard_layout() -> Option<String> {
    let kit = Kit::from_env().ok()?;
    let response = kit_request_line(kit.path(), "get keyboardlayout")?;
    parse_keyboard_layout_response(&response)
}

/// Asks Kit to switch to the next keyboard layout. Blocking up to the query
/// timeout; call from a worker thread.
pub fn switch_keyboard_layout() -> bool {
    let Ok(kit) = Kit::from_env() else {
        return false;
    };
    let Some(response) = kit_request_line(kit.path(), "dispatch switch_keyboard_layout") else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(response.trim())
        .ok()
        .and_then(|value| value.get("success").and_then(serde_json::Value::as_bool))
        == Some(true)
}

fn emit_snapshot(
    updates: &Sender<WorkspaceUpdate>,
    snapshot: Vec<MonitorWorkspaces>,
    last_sent_snapshot: &mut Option<Vec<MonitorWorkspaces>>,
) -> bool {
    if last_sent_snapshot.as_ref() == Some(&snapshot) {
        return true;
    }
    if updates
        .send(WorkspaceUpdate::Snapshot(snapshot.clone()))
        .is_err()
    {
        return false;
    }
    *last_sent_snapshot = Some(snapshot);
    true
}

fn stop_requested(stop: &Receiver<WorkerSignal>) -> bool {
    loop {
        match stop.try_recv() {
            Ok(WorkerSignal::Refresh) => continue,
            Err(TryRecvError::Disconnected) => return true,
            Err(TryRecvError::Empty) => return false,
        }
    }
}

fn wait_or_stop(stop: &Receiver<WorkerSignal>, duration: Duration) -> WaitOutcome {
    match stop.recv_timeout(duration) {
        Err(RecvTimeoutError::Timeout) => WaitOutcome::TimedOut,
        Ok(WorkerSignal::Refresh) => WaitOutcome::Refresh,
        Err(RecvTimeoutError::Disconnected) => WaitOutcome::Stop,
    }
}

fn poll_loop(
    kit: Kit,
    updates: Sender<WorkspaceUpdate>,
    stop: Receiver<WorkerSignal>,
    paused: Arc<AtomicBool>,
    poll_interval: Duration,
    max_retry: Duration,
) {
    let min_delay = Duration::from_millis(1);
    let poll_interval = poll_interval.max(min_delay);
    let max_retry = max_retry.max(min_delay);
    let mut retry = poll_interval.min(max_retry);
    let mut last_sent_snapshot: Option<Vec<MonitorWorkspaces>> = None;
    let mut last_error: Option<String> = None;
    let mut initialized = false;
    let mut watch_disabled = false;
    let mut initial_poll_error: Option<String> = None;

    // Seed the bar with one `get all-tags` snapshot unless SHM already owns updates.
    if !paused.load(Ordering::Relaxed) {
        match kit.workspaces() {
            Ok(snapshot) => {
                initialized = true;
                retry = poll_interval;
                last_error = None;
                if !emit_snapshot(&updates, snapshot, &mut last_sent_snapshot) {
                    return;
                }
            }
            Err(err) => {
                initial_poll_error = Some(format!("Kit IPC {}: {err}", kit.path().display()));
            }
        }
    }

    loop {
        if stop_requested(&stop) {
            break;
        }
        if paused.load(Ordering::Relaxed) {
            match wait_or_stop(&stop, Duration::from_millis(250)) {
                WaitOutcome::Stop => break,
                WaitOutcome::TimedOut | WaitOutcome::Refresh => continue,
            }
        }

        let mut watch_failure: Option<String> = None;
        if !watch_disabled {
            match kit.watch_workspaces() {
                Ok(mut watch) => {
                    let mut streamed = false;
                    let failure = loop {
                        if stop_requested(&stop) {
                            return;
                        }
                        if paused.load(Ordering::Relaxed) {
                            break None;
                        }
                        match watch.next_snapshot() {
                            Ok(Some(snapshot)) => {
                                initialized = true;
                                retry = poll_interval;
                                last_error = None;
                                initial_poll_error = None;
                                streamed = true;
                                if !emit_snapshot(&updates, snapshot, &mut last_sent_snapshot) {
                                    return;
                                }
                            }
                            Ok(None) => {}
                            Err(err) => {
                                break Some(format!("Kit IPC {}: {err}", kit.path().display()));
                            }
                        }
                    };
                    if streamed || initialized {
                        // A closed watch is not an unavailable compositor: keep
                        // showing the last snapshot and fall back to polling so
                        // updates still arrive on the next interval.
                        watch_disabled = true;
                    } else {
                        watch_failure = failure;
                    }
                }
                Err(err) => {
                    if initialized {
                        watch_disabled = true;
                    } else {
                        watch_failure = Some(format!("Kit IPC {}: {err}", kit.path().display()));
                    }
                }
            }
        }

        if watch_disabled {
            match kit.workspaces() {
                Ok(snapshot) => {
                    retry = poll_interval;
                    last_error = None;
                    initialized = true;
                    if !emit_snapshot(&updates, snapshot, &mut last_sent_snapshot) {
                        break;
                    }
                }
                Err(err) => {
                    let reason = format!("Kit IPC {}: {err}", kit.path().display());
                    last_sent_snapshot = None;
                    if last_error.as_deref() != Some(reason.as_str()) {
                        if updates
                            .send(WorkspaceUpdate::Unavailable(reason.clone()))
                            .is_err()
                        {
                            break;
                        }
                        last_error = Some(reason);
                    }
                    if wait_or_stop(&stop, retry) == WaitOutcome::Stop {
                        break;
                    }
                    retry = retry.saturating_mul(2).min(max_retry).max(min_delay);
                    continue;
                }
            }
            if wait_or_stop(&stop, poll_interval) == WaitOutcome::Stop {
                break;
            }
            continue;
        }

        // Watch failed before its first snapshot (or connected with no data yet
        // after the startup poll failed). Report unavailability and retry with
        // bounded backoff on the same pinned socket.
        if !initialized {
            let reason = watch_failure
                .or_else(|| initial_poll_error.take())
                .unwrap_or_else(|| {
                    format!("Kit IPC {}: workspace watch closed", kit.path().display())
                });
            last_sent_snapshot = None;
            if last_error.as_deref() != Some(reason.as_str()) {
                if updates
                    .send(WorkspaceUpdate::Unavailable(reason.clone()))
                    .is_err()
                {
                    break;
                }
                last_error = Some(reason);
            }
            if wait_or_stop(&stop, retry) == WaitOutcome::Stop {
                break;
            }
            retry = retry.saturating_mul(2).min(max_retry).max(min_delay);
            continue;
        }

        // Already had a snapshot and the watch failed before delivering one;
        // silently switch to polling.
        watch_disabled = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    static SOCKET_SEQ: AtomicU64 = AtomicU64::new(0);

    fn socket_path() -> PathBuf {
        let seq = SOCKET_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "bwliss-workspaces-fixture-{}-{}.sock",
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    struct FixtureServer {
        path: PathBuf,
        stop: Arc<AtomicBool>,
        join: Option<JoinHandle<()>>,
    }

    impl FixtureServer {
        fn spawn<F>(mut handler: F) -> Self
        where
            F: FnMut(UnixStream) + Send + 'static,
        {
            let path = socket_path();
            let listener = UnixListener::bind(&path).unwrap();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_thread = Arc::clone(&stop);
            let join = thread::spawn(move || {
                while !stop_thread.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            handler(stream);
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                path,
                stop,
                join: Some(join),
            }
        }

        fn path(&self) -> PathBuf {
            self.path.clone()
        }

        fn finish(mut self) {
            self.shutdown();
        }

        fn shutdown(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(join) = self.join.take() {
                if thread::panicking() {
                    let _ = join.join();
                } else {
                    join.join().expect("fixture server handler panicked");
                }
            }
            let _ = std::fs::remove_file(&self.path);
        }
    }

    impl Drop for FixtureServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn read_request_line(stream: &mut UnixStream) -> String {
        let mut buffer = Vec::new();
        let mut byte = [0_u8; 1];
        loop {
            match stream.read(&mut byte) {
                Ok(0) => panic!("client closed before terminating request with newline"),
                Ok(_) => {
                    if byte[0] == b'\n' {
                        break;
                    }
                    buffer.push(byte[0]);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => panic!("fixture read failed: {err}"),
            }
        }
        String::from_utf8(buffer).unwrap()
    }

    fn write_response_line(stream: &mut UnixStream, body: &str) {
        stream.write_all(body.as_bytes()).unwrap();
        stream.write_all(b"\n").unwrap();
        stream.flush().unwrap();
    }

    const ONE_TAG_FOCUSED_1: &str = r#"{"all_tags":[{"monitor":"eDP-1","tags":[{"index":1,"is_active":true,"is_urgent":false,"client_count":2,"layout":"dwindle"},{"index":2,"is_active":false,"is_urgent":false,"client_count":0,"layout":"dwindle"}]}]}"#;
    const ONE_TAG_FOCUSED_2: &str = r#"{"all_tags":[{"monitor":"eDP-1","tags":[{"index":1,"is_active":false,"is_urgent":false,"client_count":2,"layout":"dwindle"},{"index":2,"is_active":true,"is_urgent":false,"client_count":0,"layout":"dwindle"}]}]}"#;

    fn monitor(name: &str, workspaces: &[(u32, bool, bool)]) -> MonitorWorkspaces {
        MonitorWorkspaces {
            monitor: name.to_owned(),
            workspaces: workspaces
                .iter()
                .map(|&(id, focused, occupied)| Workspace {
                    id,
                    focused,
                    occupied,
                })
                .collect(),
        }
    }

    fn wait_for_update<F>(
        service: &WorkspaceService,
        timeout: Duration,
        mut done: F,
    ) -> Vec<WorkspaceUpdate>
    where
        F: FnMut(&WorkspaceUpdate) -> bool,
    {
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            while let Some(update) = service.try_next_update() {
                let matched = done(&update);
                seen.push(update);
                if matched {
                    return seen;
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for workspace update; saw {seen:?}");
    }

    #[test]
    fn selection_reports_empty_snapshot_honestly() {
        let empty = select_workspaces(&[]);
        assert_eq!(empty.monitor, None);
        assert!(empty.bar.workspaces.is_empty());
        assert_eq!(empty.total, 0);
        assert_eq!(empty.bar.hidden, 0);
        assert!(!empty.multi_output);

        let one_empty = select_workspaces(&[monitor("eDP-1", &[])]);
        assert_eq!(one_empty.monitor.as_deref(), Some("eDP-1"));
        assert!(one_empty.bar.workspaces.is_empty());
        assert_eq!(one_empty.total, 0);
    }

    #[test]
    fn selection_keeps_state_and_preserves_server_order() {
        let selection = select_workspaces(&[monitor(
            "eDP-1",
            &[(3, false, true), (1, true, false), (2, false, false)],
        )]);
        assert_eq!(selection.monitor.as_deref(), Some("eDP-1"));
        assert_eq!(selection.total, 3);
        assert_eq!(selection.bar.hidden, 0);
        assert_eq!(
            selection.bar.workspaces,
            vec![
                BarWorkspace {
                    id: 3,
                    focused: false,
                    occupied: true,
                },
                BarWorkspace {
                    id: 1,
                    focused: true,
                    occupied: false,
                },
                BarWorkspace {
                    id: 2,
                    focused: false,
                    occupied: false,
                },
            ]
        );
    }

    #[test]
    fn selection_shows_all_ten_standard_workspaces() {
        let tags: Vec<(u32, bool, bool)> = (1..=10).map(|id| (id, id == 5, id % 2 == 0)).collect();
        let selection = select_workspaces(&[monitor("eDP-1", &tags)]);
        let ids: Vec<u32> = selection.bar.workspaces.iter().map(|w| w.id).collect();
        assert_eq!(ids, (1..=10).collect::<Vec<_>>());
        assert_eq!(selection.total, 10);
        assert_eq!(selection.bar.hidden, 0);
        assert!(selection.bar.workspaces[4].focused);
    }

    #[test]
    fn selection_overflow_prefers_first_tags_and_keeps_active_visible() {
        let twelve: Vec<(u32, bool, bool)> =
            (1..=12).map(|id| (id, id == 12, id % 2 == 0)).collect();
        let selection = select_workspaces(&[monitor("eDP-1", &twelve)]);
        let ids: Vec<u32> = selection.bar.workspaces.iter().map(|w| w.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 12]);
        assert_eq!(selection.total, 12);
        assert_eq!(selection.bar.hidden, 2);
        assert!(selection.bar.workspaces.last().unwrap().focused);

        let active_inside: Vec<(u32, bool, bool)> =
            (1..=14).map(|id| (id, id == 4, false)).collect();
        let selection = select_workspaces(&[monitor("eDP-1", &active_inside)]);
        let ids: Vec<u32> = selection.bar.workspaces.iter().map(|w| w.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(selection.bar.hidden, 4);
    }

    #[test]
    fn keyboard_layout_names_follow_lucid_shortening() {
        assert_eq!(format_keyboard_layout_name("us").as_deref(), Some("US"));
        assert_eq!(
            format_keyboard_layout_name("English (US)").as_deref(),
            Some("US")
        );
        assert_eq!(
            format_keyboard_layout_name("German (de)").as_deref(),
            Some("DE")
        );
        assert_eq!(
            parse_keyboard_layout_response(r#"{"layout":"us","caps_lock":false}"#).as_deref(),
            Some("US")
        );
        assert_eq!(parse_keyboard_layout_response(r#"{"error":"x"}"#), None);
        assert_eq!(format_keyboard_layout_name("  "), None);
    }

    #[test]
    fn selection_picks_first_non_empty_monitor_deterministically() {
        let selection = select_workspaces(&[
            monitor("eDP-1", &[]),
            monitor("HDMI-A-1", &[(1, true, true)]),
            monitor("DP-1", &[(2, true, false)]),
        ]);
        assert_eq!(selection.monitor.as_deref(), Some("HDMI-A-1"));
        assert!(selection.multi_output);
        assert_eq!(selection.bar.workspaces.len(), 1);
        assert_eq!(selection.bar.workspaces[0].id, 1);

        let prefers_focused = select_workspaces(&[
            monitor("eDP-1", &[(1, false, false)]),
            monitor("HDMI-A-1", &[(2, true, true)]),
        ]);
        assert_eq!(prefers_focused.monitor.as_deref(), Some("HDMI-A-1"));
        assert_eq!(prefers_focused.bar.workspaces[0].id, 2);

        let no_focus = select_workspaces(&[
            monitor("eDP-1", &[(1, false, true)]),
            monitor("HDMI-A-1", &[(2, false, false)]),
        ]);
        assert_eq!(no_focus.monitor.as_deref(), Some("eDP-1"));
        assert_eq!(no_focus.bar.workspaces[0].id, 1);
    }

    #[test]
    fn poll_worker_delivers_changed_snapshots_without_duplicate_updates() {
        let (request_tx, requests) = mpsc::channel();
        let replies = Arc::new(AtomicUsize::new(0));
        let replies_thread = Arc::clone(&replies);
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            let _ = request_tx.send(request);
            let reply = replies_thread.fetch_add(1, Ordering::SeqCst);
            let body = if reply == 0 {
                ONE_TAG_FOCUSED_1
            } else {
                ONE_TAG_FOCUSED_2
            };
            write_response_line(&mut stream, body);
        });
        let kit = Kit::at(server.path()).unwrap();
        let service = WorkspaceService::start(
            Ok(kit),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );

        let seen = wait_for_update(&service, Duration::from_secs(2), |update| {
            matches!(
                update,
                WorkspaceUpdate::Snapshot(monitors)
                    if monitors[0].workspaces[1].focused
            )
        });
        assert!(seen.len() >= 2, "expected both snapshots, saw {seen:?}");
        match &seen[0] {
            WorkspaceUpdate::Snapshot(monitors) => {
                assert_eq!(monitors[0].workspaces.len(), 2);
                assert!(monitors[0].workspaces[0].focused);
                assert!(monitors[0].workspaces[0].occupied);
            }
            other => panic!("unexpected first update: {other:?}"),
        }
        match seen.last().unwrap() {
            WorkspaceUpdate::Snapshot(monitors) => {
                assert!(monitors[0].workspaces[1].focused);
                assert!(!monitors[0].workspaces[1].occupied);
            }
            other => panic!("unexpected last update: {other:?}"),
        }
        assert_eq!(
            requests.recv_timeout(Duration::from_secs(2)).unwrap(),
            "get all-tags"
        );

        thread::sleep(Duration::from_millis(90));
        assert!(
            service.try_next_update().is_none(),
            "unchanged polls must not send duplicate updates"
        );
        drop(service);
        server.finish();
    }

    #[test]
    fn poll_worker_streams_watch_updates_without_waiting_for_the_poll_interval() {
        let (push_tx, push_rx) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            if request.starts_with("watch ") {
                write_response_line(&mut stream, ONE_TAG_FOCUSED_1);
                if push_rx.recv_timeout(Duration::from_secs(2)).is_ok() {
                    write_response_line(&mut stream, ONE_TAG_FOCUSED_2);
                }
            } else {
                write_response_line(&mut stream, ONE_TAG_FOCUSED_1);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let service =
            WorkspaceService::start(Ok(kit), Duration::from_secs(10), Duration::from_millis(80));

        wait_for_update(&service, Duration::from_secs(2), |update| {
            matches!(
                update,
                WorkspaceUpdate::Snapshot(monitors)
                    if monitors[0].workspaces[0].focused
            )
        });
        let started = Instant::now();
        push_tx.send(()).unwrap();
        let seen = wait_for_update(&service, Duration::from_secs(2), |update| {
            matches!(
                update,
                WorkspaceUpdate::Snapshot(monitors)
                    if monitors[0].workspaces[1].focused
            )
        });
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "watch push took {:?}; saw {seen:?}",
            started.elapsed()
        );
        drop(service);
        server.finish();
    }

    #[test]
    fn poll_worker_retries_after_disconnect_and_recovers() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_thread = Arc::clone(&attempts);
        let server = FixtureServer::spawn(move |mut stream| {
            let _ = read_request_line(&mut stream);
            let attempt = attempts_thread.fetch_add(1, Ordering::SeqCst);
            if attempt < 2 {
                let _ = stream.shutdown(Shutdown::Both);
            } else {
                write_response_line(&mut stream, ONE_TAG_FOCUSED_1);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let service = WorkspaceService::start(
            Ok(kit),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );

        let seen = wait_for_update(&service, Duration::from_secs(2), |update| {
            matches!(update, WorkspaceUpdate::Snapshot(_))
        });
        assert!(seen
            .iter()
            .any(|update| matches!(update, WorkspaceUpdate::Unavailable(reason) if reason.contains("closed"))));
        assert!(attempts.load(Ordering::SeqCst) >= 3);
        match seen.last().unwrap() {
            WorkspaceUpdate::Snapshot(monitors) => assert_eq!(monitors[0].workspaces.len(), 2),
            other => panic!("unexpected update: {other:?}"),
        }
        drop(service);
        server.finish();
    }

    #[test]
    fn poll_worker_retry_pacing_stays_bounded_while_unavailable() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_thread = Arc::clone(&attempts);
        let server = FixtureServer::spawn(move |mut stream| {
            let _ = read_request_line(&mut stream);
            attempts_thread.fetch_add(1, Ordering::SeqCst);
            let _ = stream.shutdown(Shutdown::Both);
        });
        let kit = Kit::at(server.path()).unwrap();
        let service = WorkspaceService::start(
            Ok(kit),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        let seen = wait_for_update(&service, Duration::from_secs(2), |update| {
            matches!(update, WorkspaceUpdate::Unavailable(_))
        });
        assert_eq!(seen.len(), 1);
        thread::sleep(Duration::from_millis(300));
        let count = attempts.load(Ordering::SeqCst);
        assert!(count >= 2, "worker did not retry after error: {count}");
        assert!(
            count <= 8,
            "retry pacing was not bounded; {count} attempts in 300 ms"
        );
        drop(service);
        server.finish();
    }

    #[test]
    fn hidden_only_changes_are_not_material_to_redraw() {
        let visible = select_workspaces(&[monitor("eDP-1", &[(1, true, true)])]).bar;
        let mut same_visual = visible.clone();
        same_visual.hidden = 3;
        assert!(visible.visually_same(&same_visual));
        let mut occupied_changed = visible.clone();
        occupied_changed.workspaces[0].occupied = false;
        assert!(!visible.visually_same(&occupied_changed));
        assert!(!visible.visually_same(&WorkspaceBar::default()));
    }

    #[test]
    fn startup_error_is_reported_and_views_are_unavailable() {
        let mut service = WorkspaceService::start(
            Err("KIT_INSTANCE_SIGNATURE is not set".to_owned()),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        match service.try_next_update() {
            Some(WorkspaceUpdate::Unavailable(reason)) => {
                assert!(reason.contains("KIT_INSTANCE_SIGNATURE"), "{reason}");
            }
            other => panic!("expected unavailable update, got {other:?}"),
        }
        assert_eq!(service.dispatch_view(1), DispatchOutcome::Unavailable);
    }

    #[test]
    fn view_dispatch_uses_worker_and_deduplicates_pending_id() {
        let (request_tx, requests) = mpsc::channel();
        let (gate_tx, gate_rx) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            let dispatch = request.starts_with("dispatch view,");
            let _ = request_tx.send(request);
            if dispatch {
                gate_rx
                    .recv_timeout(Duration::from_secs(3))
                    .expect("test should release view gate");
                write_response_line(&mut stream, r#"{"success":true}"#);
            } else {
                write_response_line(&mut stream, ONE_TAG_FOCUSED_1);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let mut service =
            WorkspaceService::start(Ok(kit), Duration::from_secs(10), Duration::from_secs(10));
        assert_eq!(service.dispatch_view(7), DispatchOutcome::Queued);
        assert_eq!(service.dispatch_view(7), DispatchOutcome::AlreadyPending);

        let mut dispatch_requests = 0;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && dispatch_requests == 0 {
            if let Ok(request) = requests.try_recv() {
                if request == "dispatch view,7" {
                    dispatch_requests += 1;
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(dispatch_requests, 1);
        gate_tx.send(()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut outcomes = Vec::new();
        while Instant::now() < deadline && outcomes.is_empty() {
            outcomes.extend(service.poll_view_results());
            if outcomes.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].id, 7);
        assert_eq!(outcomes[0].result, Ok(()));

        while let Ok(request) = requests.try_recv() {
            assert_ne!(request, "dispatch view,7", "duplicate view dispatch leaked");
        }
        drop(service);
        server.finish();
    }
}
