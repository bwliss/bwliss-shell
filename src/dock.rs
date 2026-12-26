// SPDX-License-Identifier: MPL-2.0
//! Dock data and worker foundation for Bwliss.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::kit::{GenieDone, GenieTarget, Kit, KitClient};

use crate::workspaces::DispatchOutcome;

/// How often the dock worker polls `get all-clients`.
pub const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Upper bound for retry backoff after Kit IPC errors.
pub const MAX_RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Maximum pinned configuration file size accepted.
pub const PINNED_FILE_MAX_BYTES: usize = 256 * 1024;

const MAX_PINNED_APPS: usize = 512;
const MAX_ID_BYTES: usize = 256;
const MAX_NAME_BYTES: usize = 512;
const MAX_ICON_BYTES: usize = 256;
const MAX_COMMAND_BYTES: usize = 8 * 1024;
const MAX_ARG_BYTES: usize = 4 * 1024;
const MAX_COMMAND_ARGS: usize = 128;

/// One pinned application loaded from Lucid-compatible `pinned.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedApp {
    /// Stable pinned key (`appKey` in the config, falling back to `appId`).
    pub id: String,
    /// Wayland application id (`appId` in the config, falling back to `appKey`).
    pub app_id: String,
    /// Display name (`name`, falling back to `app_id`).
    pub name: String,
    /// Icon name from `iconName`; may be empty.
    pub icon: String,
    /// Tokenized argv for the launch command. Never executed through a shell.
    pub command: Vec<String>,
}

/// One merged dock entry: a pinned app and/or a group of running windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockItem {
    /// Stable key used by `DockService::action_for` (app key for pinned apps,
    /// normalized app id for running-only apps, `client:<id>` when no app id).
    pub key: String,
    /// Display name.
    pub name: String,
    /// Icon name/hint, if one can be derived (pinned icon or app id).
    pub icon: Option<String>,
    /// Whether this entry comes from the pinned list.
    pub pinned: bool,
    /// Whether at least one live Kit client belongs to this entry.
    pub running: bool,
    /// Whether any live window in this entry is focused.
    pub focused: bool,
    /// Live Kit clients in this entry, in Kit server order.
    pub windows: Vec<KitClient>,
}

/// What activating a dock item should do. The UI owns spawning/focusing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockAction {
    /// Focus an existing window (preferring a focused window, else the first).
    Focus(u64),
    /// Launch this already-tokenized argv without a shell.
    Launch(Vec<String>),
}

/// Updates published by the dock worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockUpdate {
    /// Latest merged dock items.
    Snapshot(Vec<DockItem>),
    /// Kit/pinned configuration error, deduplicated while it persists.
    Error(String),
    /// A genie flight landed in KitWM (`watch genie` done event).
    GenieDone(GenieDone),
}

/// Result of one asynchronous focus request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusOutcome {
    /// Client id that was targeted.
    pub id: u64,
    /// Whether Kit accepted the focus dispatch.
    pub result: Result<(), String>,
}

/// Result of one asynchronous genie restore request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreOutcome {
    /// Client id that was targeted.
    pub id: u64,
    /// Whether an explicit icon rect was sent with the restore.
    pub targeted: bool,
    /// Whether Kit accepted the restore request.
    pub result: Result<(), String>,
}

/// Returns `$HOME/.config/quickshell/luciddocks/pinned.json` when `HOME` is set.
pub fn default_pinned_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".config/quickshell/luciddocks/pinned.json"))
}

/// Loads the default pinned config. Missing file or missing `HOME` yields an
/// empty list; invalid JSON or an unreadable/oversized file returns an error.
pub fn load_pinned_default() -> io::Result<Vec<PinnedApp>> {
    match default_pinned_path() {
        Some(path) => load_pinned_from(&path),
        None => Ok(Vec::new()),
    }
}

/// Loads pinned apps from a Lucid-compatible `pinned.json`.
///
/// The file is read-only, bounded to [`PINNED_FILE_MAX_BYTES`], and never
/// executed. A missing file returns `Ok(Vec::new())`. Invalid JSON or a wrong
/// top-level shape returns `InvalidData`. Individual malformed entries
/// (missing ids/command, non-string fields, unparseable command, overlong
/// values) are skipped; duplicates by `appKey`/`appId` (case-insensitive) are
/// dropped in favor of the first entry.
pub fn load_pinned_from(path: &Path) -> io::Result<Vec<PinnedApp>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut bytes = Vec::new();
    file.take((PINNED_FILE_MAX_BYTES as u64) + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > PINNED_FILE_MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("pinned config exceeds {PINNED_FILE_MAX_BYTES} bytes"),
        ));
    }
    parse_pinned_bytes(&bytes)
}

fn parse_pinned_bytes(bytes: &[u8]) -> io::Result<Vec<PinnedApp>> {
    let value: Value = serde_json::from_slice(bytes).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid pinned config JSON: {err}"),
        )
    })?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid_pinned("pinned config must be a JSON object"))?;
    let entries = object
        .get("pinnedApps")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_pinned("pinned config is missing a pinnedApps array"))?;
    if entries.len() > MAX_PINNED_APPS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("pinned config has more than {MAX_PINNED_APPS} entries"),
        ));
    }
    let mut pinned = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for entry in entries {
        let Some(app) = parse_pinned_entry(entry) else {
            continue;
        };
        let key_norm = app.id.to_lowercase();
        let app_norm = app.app_id.to_lowercase();
        if seen.contains(&key_norm) || seen.contains(&app_norm) {
            continue;
        }
        seen.insert(key_norm);
        seen.insert(app_norm);
        pinned.push(app);
    }
    Ok(pinned)
}

fn parse_pinned_entry(entry: &Value) -> Option<PinnedApp> {
    let object = entry.as_object()?;
    let app_id_raw = entry_string(object, "appId", MAX_ID_BYTES, true).ok()?;
    let app_key_raw = entry_string(object, "appKey", MAX_ID_BYTES, true).ok()?;
    let app_id = app_id_raw.clone().or_else(|| app_key_raw.clone())?;
    let key = app_key_raw.unwrap_or_else(|| app_id.clone());

    let command_raw = entry_string(object, "command", MAX_COMMAND_BYTES, false).ok()??;
    let command = tokenize_command(&command_raw).ok()?;

    let name = match entry_string(object, "name", MAX_NAME_BYTES, true) {
        Ok(Some(name)) => name,
        Ok(None) => app_id.clone(),
        Err(()) => return None,
    };
    let icon = match entry_string(object, "iconName", MAX_ICON_BYTES, true) {
        Ok(icon) => icon.unwrap_or_default(),
        Err(()) => return None,
    };

    Some(PinnedApp {
        id: key,
        app_id,
        name,
        icon,
        command,
    })
}

fn entry_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
    max_bytes: usize,
    reject_controls: bool,
) -> Result<Option<String>, ()> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.len() > max_bytes {
                return Err(());
            }
            if trimmed
                .chars()
                .any(|ch| ch == '\0' || (reject_controls && ch.is_control()))
            {
                return Err(());
            }
            Ok(Some(trimmed.to_owned()))
        }
        Some(_) => Err(()),
    }
}

fn invalid_pinned(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Tokenizes a command string into an argv vector without shell execution.
///
/// Supports shlex-style whitespace splitting, single quotes (literal),
/// double quotes, and backslash escapes. There is no variable expansion,
/// command substitution, globbing, or operator handling: every resulting
/// token is passed literally to the process. Empty/whitespace-only commands,
/// unterminated quotes, trailing backslashes, empty exec names, and
/// oversized inputs are rejected with `InvalidInput`.
pub fn tokenize_command(input: &str) -> io::Result<Vec<String>> {
    if input.len() > MAX_COMMAND_BYTES {
        return Err(invalid_command(format!(
            "command exceeds {MAX_COMMAND_BYTES} bytes"
        )));
    }
    if input
        .chars()
        .any(|ch| ch.is_control() && !ch.is_whitespace())
    {
        return Err(invalid_command("command contains a control character"));
    }

    let mut args: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            in_token = true;
            escaped = false;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            Some('"') => {
                if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    quote = None;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            Some(_) => unreachable!(),
            None => match ch {
                '\\' => {
                    escaped = true;
                    in_token = true;
                }
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                _ if ch.is_whitespace() => {
                    if in_token {
                        args.push(std::mem::take(&mut current));
                        in_token = false;
                        if args.len() > MAX_COMMAND_ARGS {
                            return Err(invalid_command("command has too many arguments"));
                        }
                    }
                }
                _ => {
                    current.push(ch);
                    in_token = true;
                }
            },
        }
    }

    if escaped {
        return Err(invalid_command("command ends with a backslash"));
    }
    if quote.is_some() {
        return Err(invalid_command("command has an unterminated quote"));
    }
    if in_token {
        args.push(current);
        if args.len() > MAX_COMMAND_ARGS {
            return Err(invalid_command("command has too many arguments"));
        }
    }
    if args.is_empty() {
        return Err(invalid_command("command is empty"));
    }
    if args[0].is_empty() {
        return Err(invalid_command("command executable is empty"));
    }
    if args.iter().any(|arg| arg.len() > MAX_ARG_BYTES) {
        return Err(invalid_command(format!(
            "command argument exceeds {MAX_ARG_BYTES} bytes"
        )));
    }
    Ok(args)
}

fn invalid_command(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn normalized_app_id(client: &KitClient) -> Option<String> {
    let app_id = client.app_id.as_deref()?.trim();
    if app_id.is_empty() {
        None
    } else {
        Some(app_id.to_lowercase())
    }
}

/// Merges pinned apps with live Kit clients into dock items.
///
/// Running clients are matched to pinned entries by normalized `app_id`
/// against the pinned `app_id` or `appKey`/`id` (case-insensitive). Pinned
/// entries stay in config order even with no windows. Remaining clients are
/// grouped by normalized `app_id` (or `client:<id>` when none) and appended
/// sorted by display name and key. Display names use the pinned name for
/// pinned entries and `app_id` (falling back to title/key) for running-only
/// entries.
pub fn build_dock_items(pinned: &[PinnedApp], clients: &[KitClient]) -> Vec<DockItem> {
    let mut used = vec![false; clients.len()];
    let mut items = Vec::new();

    for pin in pinned {
        let pin_app = pin.app_id.trim().to_lowercase();
        let pin_key = pin.id.trim().to_lowercase();
        let mut windows = Vec::new();
        for (index, client) in clients.iter().enumerate() {
            if used[index] {
                continue;
            }
            let Some(client_app) = normalized_app_id(client) else {
                continue;
            };
            if (!pin_app.is_empty() && client_app == pin_app)
                || (!pin_key.is_empty() && client_app == pin_key)
            {
                used[index] = true;
                windows.push(client.clone());
            }
        }
        let running = !windows.is_empty();
        let focused = windows.iter().any(|client| client.focused);
        let icon_raw = if pin.icon.trim().is_empty() {
            pin.app_id.trim()
        } else {
            pin.icon.trim()
        };
        let icon = (!icon_raw.is_empty()).then(|| icon_raw.to_owned());
        items.push(DockItem {
            key: pin.id.clone(),
            name: pin.name.clone(),
            icon,
            pinned: true,
            running,
            focused,
            windows,
        });
    }

    struct Group {
        key: String,
        display_app_id: Option<String>,
        fallback_name: String,
        windows: Vec<KitClient>,
    }

    let mut groups: Vec<Group> = Vec::new();
    let mut group_index: HashMap<String, usize> = HashMap::new();
    for (index, client) in clients.iter().enumerate() {
        if used[index] {
            continue;
        }
        match normalized_app_id(client) {
            Some(normalized) => {
                let display = client
                    .app_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned);
                if let Some(&group_idx) = group_index.get(&normalized) {
                    groups[group_idx].windows.push(client.clone());
                } else {
                    let group_idx = groups.len();
                    group_index.insert(normalized.clone(), group_idx);
                    groups.push(Group {
                        key: normalized,
                        fallback_name: display.clone().unwrap_or_default(),
                        display_app_id: display,
                        windows: vec![client.clone()],
                    });
                }
            }
            None => {
                let key = format!("client:{}", client.id);
                let name = client
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .map_or_else(|| key.clone(), str::to_owned);
                groups.push(Group {
                    key,
                    display_app_id: None,
                    fallback_name: name,
                    windows: vec![client.clone()],
                });
            }
        }
    }

    let mut running_items: Vec<DockItem> = groups
        .into_iter()
        .map(|group| {
            let name = group
                .display_app_id
                .clone()
                .unwrap_or_else(|| group.fallback_name.clone());
            let icon = group.display_app_id.clone();
            let focused = group.windows.iter().any(|client| client.focused);
            DockItem {
                key: group.key,
                name,
                icon,
                pinned: false,
                running: true,
                focused,
                windows: group.windows,
            }
        })
        .collect();
    running_items.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.key.cmp(&b.key))
    });
    items.extend(running_items);
    items
}

/// Owns the pinned snapshot, polling worker, and focus dispatch threads.
pub struct DockService {
    kit: Option<Kit>,
    pinned: Vec<PinnedApp>,
    items: Vec<DockItem>,
    updates: Receiver<DockUpdate>,
    focus_results: Receiver<FocusOutcome>,
    focus_results_tx: Sender<FocusOutcome>,
    pending_focus: HashSet<u64>,
    restore_results: Receiver<RestoreOutcome>,
    restore_results_tx: Sender<RestoreOutcome>,
    pending_restore: HashSet<u64>,
    /// Latest visible dock-icon rects, handed to the poll worker which
    /// publishes changes to KitWM over IPC off the UI thread.
    genie_targets: Arc<Mutex<Vec<GenieTarget>>>,
    watch_stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    stop: Option<Sender<()>>,
}

impl DockService {
    /// Loads the pinned config and Kit socket from the environment and starts
    /// polling. Pinned load errors are reported as a [`DockUpdate::Error`]
    /// while the dock continues with no pinned apps.
    pub fn from_env() -> Self {
        let kit = Kit::from_env().map_err(|err| err.to_string());
        let (mut pinned, pinned_error) = match load_pinned_default() {
            Ok(pinned) => (pinned, None),
            Err(err) => (Vec::new(), Some(format!("pinned config: {err}"))),
        };
        for pin in &mut pinned {
            if pin.id.eq_ignore_ascii_case("lucid.lumen")
                || pin.app_id.eq_ignore_ascii_case("lucid.lumen")
            {
                pin.app_id = "net.buwryy.Bwliss.Files".into();
                pin.id = pin.app_id.clone();
                pin.name = "Files".into();
                pin.icon = "folder".into();
                pin.command = vec!["bwliss-files".into()];
            }
        }
        Self::start_inner(kit, pinned, pinned_error, POLL_INTERVAL, MAX_RETRY_INTERVAL)
    }

    /// Starts a service with explicit Kit/pinned inputs and intervals
    /// (primarily useful for fixtures and tests).
    pub fn start_with(
        kit: Result<Kit, String>,
        pinned: Vec<PinnedApp>,
        poll_interval: Duration,
        max_retry: Duration,
    ) -> Self {
        Self::start_inner(kit, pinned, None, poll_interval, max_retry)
    }

    fn start_inner(
        kit: Result<Kit, String>,
        pinned: Vec<PinnedApp>,
        initial_error: Option<String>,
        poll_interval: Duration,
        max_retry: Duration,
    ) -> Self {
        let (updates_tx, updates) = mpsc::channel();
        let (focus_results_tx, focus_results) = mpsc::channel();
        let (restore_results_tx, restore_results) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let genie_targets = Arc::new(Mutex::new(Vec::new()));
        let watch_stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let mut service = Self {
            kit: None,
            pinned: pinned.clone(),
            items: Vec::new(),
            updates,
            focus_results,
            focus_results_tx,
            pending_focus: HashSet::new(),
            restore_results,
            restore_results_tx,
            pending_restore: HashSet::new(),
            genie_targets: Arc::clone(&genie_targets),
            watch_stop: Arc::clone(&watch_stop),
            paused: Arc::clone(&paused),
            stop: None,
        };
        if let Some(err) = initial_error {
            let _ = updates_tx.send(DockUpdate::Error(err));
        }
        match kit {
            Ok(kit) => {
                let poller_kit = kit.clone();
                let poller_updates = updates_tx.clone();
                let poller_pinned = pinned;
                let poller_paused = Arc::clone(&paused);
                let spawned = atomical::spawn_named("bwliss-kit-dock".to_owned(), move || {
                        poll_loop(
                            poller_kit,
                            poller_pinned,
                            poller_updates,
                            stop_rx,
                            poller_paused,
                            poll_interval,
                            max_retry,
                            genie_targets,
                        );
                    });
                match spawned {
                    Ok(_) => {
                        let watch_kit = kit.clone();
                        service.kit = Some(kit);
                        service.stop = Some(stop_tx);
                        let watch_updates = updates_tx.clone();
                        let watch_paused = Arc::clone(&paused);
                        let _ = atomical::spawn_named("bwliss-kit-genie-watch".to_owned(), move || {
                                genie_watch_loop(watch_kit, watch_updates, watch_stop, watch_paused);
                            });
                    }
                    Err(err) => {
                        let _ = updates_tx.send(DockUpdate::Error(format!(
                            "could not start dock worker: {err}"
                        )));
                    }
                }
            }
            Err(err) => {
                let _ = updates_tx.send(DockUpdate::Error(err));
            }
        }
        service
    }

    /// Nonblocking poll for the next worker update. Snapshots also refresh
    /// the cached items used by [`DockService::action_for`].
    pub fn try_next_update(&mut self) -> Option<DockUpdate> {
        match self.updates.try_recv() {
            Ok(update) => {
                if let DockUpdate::Snapshot(items) = &update {
                    self.items = items.clone();
                }
                Some(update)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    /// Most recent snapshot received through `try_next_update`.
    #[must_use]
    pub fn items(&self) -> &[DockItem] {
        &self.items
    }

    /// Pauses or resumes legacy Unix-socket polling when shared memory is live.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Synchronizes the service's cached items with a shared-memory snapshot
    /// so [`Self::action_for`] resolves windows without Unix-socket polling.
    pub fn sync_items(&mut self, items: Vec<DockItem>) {
        self.items = items;
    }

    /// Pinned apps loaded for this service.
    #[must_use]
    pub fn pinned(&self) -> &[PinnedApp] {
        &self.pinned
    }

    /// Resolves the current action for a dock item key.
    ///
    /// Running windows focus the focused window if any, otherwise the first
    /// window. Pinned entries with no windows launch their tokenized command.
    #[must_use]
    pub fn action_for(&self, key: &str) -> Option<DockAction> {
        let item = self.items.iter().find(|item| item.key == key)?;
        if let Some(client) = item
            .windows
            .iter()
            .find(|client| client.focused)
            .or_else(|| item.windows.first())
        {
            return Some(DockAction::Focus(client.id));
        }
        if item.pinned {
            if let Some(pin) = self.pinned.iter().find(|pin| pin.id == key) {
                if !pin.command.is_empty() {
                    return Some(DockAction::Launch(pin.command.clone()));
                }
            }
        }
        None
    }

    /// Starts `Kit::focus_client` on a per-request worker thread. Repeated
    /// requests for the same id while pending are ignored.
    pub fn focus_client(&mut self, id: u64) -> DispatchOutcome {
        if id == 0 {
            return DispatchOutcome::Failed;
        }
        let Some(kit) = self.kit.clone() else {
            return DispatchOutcome::Unavailable;
        };
        if !self.pending_focus.insert(id) {
            return DispatchOutcome::AlreadyPending;
        }
        let results = self.focus_results_tx.clone();
        let spawned = atomical::spawn_named(format!("bwliss-kit-focus-{id}"), move || {
                let result = kit.focus_client(id).map_err(|err| err.to_string());
                let _ = results.send(FocusOutcome { id, result });
            });
        match spawned {
            Ok(_) => DispatchOutcome::Queued,
            Err(_) => {
                self.pending_focus.remove(&id);
                DispatchOutcome::Failed
            }
        }
    }

    /// Hands the poll worker a fresh set of visible dock-icon rects to
    /// publish to KitWM as genie targets. The worker sends only changes,
    /// off the UI thread; an empty set means the dock is not visible and
    /// nothing is sent (KitWM targets only upsert, they cannot be cleared).
    pub fn set_genie_targets(&self, targets: Vec<GenieTarget>) {
        if let Ok(mut shared) = self.genie_targets.lock() {
            *shared = targets;
        }
    }

    /// Starts `Kit::genie_restore` on a per-request worker thread. Repeated
    /// requests for the same id while pending are ignored. A `None` target
    /// (or a zero-size one) sends the bare restore, so KitWM unfolds the
    /// window from the icon captured when it minimized.
    pub fn restore_client(&mut self, id: u64, target: Option<GenieTarget>) -> DispatchOutcome {
        if id == 0 {
            return DispatchOutcome::Failed;
        }
        let Some(kit) = self.kit.clone() else {
            return DispatchOutcome::Unavailable;
        };
        if !self.pending_restore.insert(id) {
            return DispatchOutcome::AlreadyPending;
        }
        let targeted = target
            .as_ref()
            .is_some_and(|target| target.width > 0 && target.height > 0);
        let results = self.restore_results_tx.clone();
        let spawned = atomical::spawn_named(format!("bwliss-kit-genie-restore-{id}"), move || {
                let result = kit
                    .genie_restore(id, target.as_ref())
                    .map_err(|err| err.to_string());
                let _ = results.send(RestoreOutcome {
                    id,
                    targeted,
                    result,
                });
            });
        match spawned {
            Ok(_) => DispatchOutcome::Queued,
            Err(_) => {
                self.pending_restore.remove(&id);
                DispatchOutcome::Failed
            }
        }
    }

    /// Drains completed restore requests.
    pub fn poll_restore_results(&mut self) -> Vec<RestoreOutcome> {
        let mut results = Vec::new();
        loop {
            match self.restore_results.try_recv() {
                Ok(outcome) => {
                    self.pending_restore.remove(&outcome.id);
                    results.push(outcome);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        results
    }

    /// Drains completed focus requests.
    pub fn poll_focus_results(&mut self) -> Vec<FocusOutcome> {
        let mut results = Vec::new();
        loop {
            match self.focus_results.try_recv() {
                Ok(outcome) => {
                    self.pending_focus.remove(&outcome.id);
                    results.push(outcome);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        results
    }
}

impl Drop for DockService {
    fn drop(&mut self) {
        self.watch_stop.store(true, Ordering::Relaxed);
        drop(self.stop.take());
    }
}

fn poll_loop(
    kit: Kit,
    pinned: Vec<PinnedApp>,
    updates: Sender<DockUpdate>,
    stop: Receiver<()>,
    paused: Arc<AtomicBool>,
    poll_interval: Duration,
    max_retry: Duration,
    genie_targets: Arc<Mutex<Vec<GenieTarget>>>,
) {
    let min_delay = Duration::from_millis(1);
    let poll_interval = poll_interval.max(min_delay);
    let max_retry = max_retry.max(min_delay);
    let mut retry = poll_interval.min(max_retry);
    let mut last_sent_snapshot: Option<Vec<DockItem>> = None;
    let mut last_error: Option<String> = None;
    let mut last_genie_targets: Vec<GenieTarget> = Vec::new();
    let mut last_genie_error: Option<String> = None;

    loop {
        if paused.load(Ordering::Relaxed) {
            if !wait_or_stop(&stop, Duration::from_millis(250)) {
                break;
            }
            continue;
        }
        match kit.clients() {
            Ok(clients) => {
                retry = poll_interval;
                last_error = None;
                let items = build_dock_items(&pinned, &clients);
                if last_sent_snapshot.as_ref() != Some(&items) {
                    if updates.send(DockUpdate::Snapshot(items.clone())).is_err() {
                        break;
                    }
                    last_sent_snapshot = Some(items);
                }
                // Publish dock-icon rects KitWM genie animations fly to.
                // Announcements only fire when the visible batch changed,
                // and an empty batch (dock hidden) sends nothing: targets
                // upsert over IPC and there is no clear, so the last
                // visible rects stay in KitWM until the dock reappears.
                let current_genie = genie_targets
                    .lock()
                    .map(|targets| targets.clone())
                    .unwrap_or_default();
                if current_genie != last_genie_targets {
                    if current_genie.is_empty() {
                        last_genie_targets = current_genie;
                        last_genie_error = None;
                    } else {
                        match kit.genie_targets(&current_genie) {
                            Ok(()) => {
                                last_genie_targets = current_genie;
                                last_genie_error = None;
                            }
                            Err(err) => {
                                let reason =
                                    format!("Kit genie targets {}: {err}", kit.path().display());
                                if last_genie_error.as_deref() != Some(reason.as_str()) {
                                    let _ = updates.send(DockUpdate::Error(reason.clone()));
                                    last_genie_error = Some(reason);
                                }
                            }
                        }
                    }
                }
                if !wait_or_stop(&stop, poll_interval) {
                    break;
                }
            }
            Err(err) => {
                let reason = format!("Kit IPC {}: {err}", kit.path().display());
                last_sent_snapshot = None;
                if last_error.as_deref() != Some(reason.as_str()) {
                    if updates.send(DockUpdate::Error(reason.clone())).is_err() {
                        break;
                    }
                    last_error = Some(reason);
                }
                if !wait_or_stop(&stop, retry) {
                    break;
                }
                retry = retry.saturating_mul(2).min(max_retry).max(min_delay);
            }
        }
    }
}

/// Forwards `watch genie` completions to the dock updates channel,
/// reconnecting with backoff after drops until the service is dropped.
fn genie_watch_loop(
    kit: Kit,
    updates: Sender<DockUpdate>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
) {
    let mut backoff = Duration::from_millis(250);
    while !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
            continue;
        }
        match kit.watch_genie() {
            Ok(mut watch) => {
                backoff = Duration::from_millis(250);
                while !stop.load(Ordering::Relaxed) && !paused.load(Ordering::Relaxed) {
                    match watch.next_done() {
                        Ok(Some(done)) => {
                            if updates.send(DockUpdate::GenieDone(done)).is_err() {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            }
            Err(_) => {}
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        thread::sleep(backoff);
        backoff = backoff.saturating_mul(2).min(Duration::from_secs(2));
    }
}

fn wait_or_stop(stop: &Receiver<()>, duration: Duration) -> bool {
    match stop.recv_timeout(duration) {
        Err(RecvTimeoutError::Timeout) => true,
        Ok(()) | Err(RecvTimeoutError::Disconnected) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::Instant;

    static PATH_SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_path(prefix: &str, extension: &str) -> PathBuf {
        let seq = PATH_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "bwliss-dock-{prefix}-{}-{seq}.{extension}",
            std::process::id()
        ))
    }

    struct TempFixture {
        path: PathBuf,
    }

    impl TempFixture {
        fn new(contents: &[u8]) -> Self {
            let path = unique_path("pinned", "json");
            let _ = std::fs::remove_file(&path);
            std::fs::write(&path, contents).unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn client(id: u64, app_id: Option<&str>, title: Option<&str>, focused: bool) -> KitClient {
        KitClient {
            id,
            app_id: app_id.map(str::to_owned),
            title: title.map(str::to_owned),
            pid: None,
            minimized: false,
            focused,
            floating: false,
            fullscreen: false,
            monitor: None,
            tags: Vec::new(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            z_order: None,
        }
    }

    fn pinned(key: &str, app_id: &str, name: &str, icon: &str, command: &[&str]) -> PinnedApp {
        PinnedApp {
            id: key.to_owned(),
            app_id: app_id.to_owned(),
            name: name.to_owned(),
            icon: icon.to_owned(),
            command: command.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    fn socket_path() -> PathBuf {
        let path = unique_path("sock", "sock");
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

    fn wait_for_update<F>(
        service: &mut DockService,
        timeout: Duration,
        mut done: F,
    ) -> Vec<DockUpdate>
    where
        F: FnMut(&DockUpdate) -> bool,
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
        panic!("timed out waiting for dock update; saw {seen:?}");
    }

    #[test]
    fn tokenize_handles_quotes_escapes_and_literal_metacharacters() {
        assert_eq!(
            tokenize_command("\"/home/me/My App/bin\" --flag 'FL Studio v2025.3.1'").unwrap(),
            vec!["/home/me/My App/bin", "--flag", "FL Studio v2025.3.1"]
        );
        assert_eq!(
            tokenize_command(r#"env FOO=1 cmd --x=a\ b "say \"hi\"" 'a\b'"#).unwrap(),
            vec!["env", "FOO=1", "cmd", "--x=a b", "say \"hi\"", "a\\b"]
        );
        // No shell execution/expansion: operators and variables stay literal.
        assert_eq!(
            tokenize_command("foo ; bar && $HOME `id`").unwrap(),
            vec!["foo", ";", "bar", "&&", "$HOME", "`id`"]
        );
        assert_eq!(
            tokenize_command("flatpak run --command=bottles-cli 'com.usebottles.bottles' run -p 'FL Studio v2025.3.1' -b Productivity").unwrap(),
            vec![
                "flatpak",
                "run",
                "--command=bottles-cli",
                "com.usebottles.bottles",
                "run",
                "-p",
                "FL Studio v2025.3.1",
                "-b",
                "Productivity",
            ]
        );
        assert_eq!(tokenize_command("cmd ''").unwrap(), vec!["cmd", ""]);
    }

    #[test]
    fn tokenize_rejects_empty_and_malformed_commands() {
        for bad in [
            "",
            "   \t",
            "\"unterminated",
            "'unterminated",
            "trailing\\",
            "\"\"",
            "foo\0bar",
            "foo\u{0007}bar",
        ] {
            let err = tokenize_command(bad).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}: {err}");
        }
        let many = (0..=MAX_COMMAND_ARGS)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            tokenize_command(&many).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let long = "x".repeat(MAX_ARG_BYTES + 1);
        assert_eq!(
            tokenize_command(&long).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn pinned_loader_reads_fixture_and_skips_bad_entries() {
        let json = r#"{
            "pinnedApps": [
                {"appId":"zen","appKey":"zen","command":"\"/opt/zen/zen-bin\" --flag \"two words\"","iconName":"zen-browser","name":"Zen Browser"},
                {"appId":"dev.zed.Zed","appKey":"pinned-zed","command":"env FOO=1 '/opt/zed app/zed'","iconName":"dev.zed.Zed","name":"Zed"},
                {"appId":"zen","appKey":"zen-duplicate","command":"zen","iconName":"x","name":"Duplicate"},
                {"appId":"other","appKey":"zen","command":"other","iconName":"x","name":"Duplicate Key"},
                {"appId":"broken","appKey":"broken","command":"\"unterminated","iconName":"x","name":"Broken"},
                {"appId":"empty","appKey":"empty","command":"   ","iconName":"x","name":"Empty"},
                {"appId":"nocmd","appKey":"nocmd","iconName":"x","name":"No Command"},
                {"appId":"wrongtype","appKey":"wrongtype","command":42,"iconName":"x","name":"Wrong"},
                {"appId":"missingicon","appKey":"pinned-min","command":"mini","name":""},
                42
            ]
        }"#;
        let fixture = TempFixture::new(json.as_bytes());
        let apps = load_pinned_from(fixture.path()).unwrap();
        assert_eq!(
            apps,
            vec![
                PinnedApp {
                    id: "zen".into(),
                    app_id: "zen".into(),
                    name: "Zen Browser".into(),
                    icon: "zen-browser".into(),
                    command: vec!["/opt/zen/zen-bin", "--flag", "two words"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                },
                PinnedApp {
                    id: "pinned-zed".into(),
                    app_id: "dev.zed.Zed".into(),
                    name: "Zed".into(),
                    icon: "dev.zed.Zed".into(),
                    command: vec!["env", "FOO=1", "/opt/zed app/zed"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                },
                PinnedApp {
                    id: "pinned-min".into(),
                    app_id: "missingicon".into(),
                    name: "missingicon".into(),
                    icon: String::new(),
                    command: vec!["mini".into()],
                },
            ]
        );
    }

    #[test]
    fn pinned_loader_handles_missing_invalid_and_oversized_files() {
        let missing = unique_path("missing", "json");
        let _ = std::fs::remove_file(&missing);
        assert_eq!(load_pinned_from(&missing).unwrap(), Vec::new());

        let invalid = TempFixture::new(b"{not json");
        assert_eq!(
            load_pinned_from(invalid.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let wrong_shape = TempFixture::new(br#"{"pinnedApps":{}}"#);
        assert_eq!(
            load_pinned_from(wrong_shape.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let empty_file = TempFixture::new(b"");
        assert_eq!(
            load_pinned_from(empty_file.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let oversized = vec![b' '; PINNED_FILE_MAX_BYTES + 1];
        let huge = TempFixture::new(&oversized);
        let err = load_pinned_from(huge.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("exceeds"), "{err}");
    }

    #[test]
    fn build_merges_pinned_running_focused_and_multiple_windows() {
        let pinned_apps = vec![
            pinned("zen", "zen", "Zen Browser", "zen-browser", &["zen-bin"]),
            pinned(
                "pinned-ghostty",
                "com.mitchellh.ghostty",
                "Ghostty",
                "",
                &["ghostty"],
            ),
            pinned(
                "pinned-fl",
                "fl64.exe",
                "FL Studio",
                "FLStudio",
                &["run-fl"],
            ),
        ];
        let clients = vec![
            client(1, Some("Zen"), Some("First"), false),
            client(2, Some("zen"), Some("Second"), true),
            client(3, Some("FL64.EXE"), Some("FL"), false),
            client(4, Some("zeta"), Some("Zeta"), false),
            client(5, Some("Alpha"), Some("Alpha"), false),
            client(6, None, Some("Mystery"), false),
            client(7, None, None, false),
            client(8, Some("ZETA"), Some("Zeta 2"), true),
        ];
        let items = build_dock_items(&pinned_apps, &clients);
        let keys: Vec<&str> = items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "zen",
                "pinned-ghostty",
                "pinned-fl",
                "alpha",
                "client:7",
                "client:6",
                "zeta",
            ]
        );

        let zen = &items[0];
        assert!(zen.pinned && zen.running && zen.focused);
        assert_eq!(zen.name, "Zen Browser");
        assert_eq!(zen.icon.as_deref(), Some("zen-browser"));
        assert_eq!(zen.windows.len(), 2);
        assert_eq!(zen.windows[0].id, 1);
        assert_eq!(zen.windows[1].id, 2);

        let ghostty = &items[1];
        assert!(ghostty.pinned && !ghostty.running && !ghostty.focused);
        assert_eq!(ghostty.name, "Ghostty");
        assert_eq!(ghostty.icon.as_deref(), Some("com.mitchellh.ghostty"));
        assert!(ghostty.windows.is_empty());

        let fl = &items[2];
        assert!(fl.pinned && fl.running && !fl.focused);
        assert_eq!(fl.windows.len(), 1);

        let alpha = &items[3];
        assert!(!alpha.pinned && alpha.running && !alpha.focused);
        assert_eq!(alpha.name, "Alpha");
        assert_eq!(alpha.icon.as_deref(), Some("Alpha"));

        let anonymous = &items[4];
        assert_eq!(anonymous.key, "client:7");
        assert_eq!(anonymous.name, "client:7");
        assert_eq!(anonymous.icon, None);

        let mystery = &items[5];
        assert_eq!(mystery.key, "client:6");
        assert_eq!(mystery.name, "Mystery");
        assert_eq!(mystery.icon, None);

        let zeta = &items[6];
        assert!(zeta.running && zeta.focused);
        assert_eq!(zeta.key, "zeta");
        assert_eq!(zeta.name, "zeta");
        assert_eq!(zeta.windows.len(), 2);
        assert_eq!(zeta.windows[1].id, 8);
    }

    #[test]
    fn dock_actions_prefer_focused_then_first_and_launch_pins() {
        let pinned_apps = vec![
            pinned("zen", "zen", "Zen", "zen", &["zen-bin", "--flag"]),
            pinned(
                "ghostty",
                "com.mitchellh.ghostty",
                "Ghostty",
                "",
                &["ghostty"],
            ),
        ];
        let clients = vec![
            client(1, Some("zen"), None, false),
            client(2, Some("zen"), None, true),
        ];
        let items = build_dock_items(&pinned_apps, &clients);
        assert_eq!(items[0].windows.len(), 2);

        // Build a service-like resolution check through the pure state.
        let mut service = DockService {
            kit: None,
            pinned: pinned_apps,
            items,
            updates: mpsc::channel().1,
            focus_results: mpsc::channel().1,
            focus_results_tx: mpsc::channel().0,
            pending_focus: HashSet::new(),
            restore_results: mpsc::channel().1,
            restore_results_tx: mpsc::channel().0,
            pending_restore: HashSet::new(),
            genie_targets: Arc::new(Mutex::new(Vec::new())),
            watch_stop: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            stop: None,
        };
        assert_eq!(service.action_for("zen"), Some(DockAction::Focus(2)));
        service.items[0].windows[1].focused = false;
        assert_eq!(service.action_for("zen"), Some(DockAction::Focus(1)));
        assert_eq!(
            service.action_for("ghostty"),
            Some(DockAction::Launch(vec!["ghostty".to_owned(),]))
        );
        assert_eq!(service.action_for("missing"), None);
    }

    #[test]
    fn worker_publishes_merged_snapshots_and_deduplicates_unchanged_polls() {
        let clients_json = r#"{"clients":[{"id":1,"appid":"zen","title":"A","focused":true},{"id":3,"appid":"org.other","title":"Other"},{"id":4,"appid":null,"title":"Mystery"}]}"#;
        let (request_tx, requests) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            if request == "watch genie" {
                thread::sleep(Duration::from_millis(50));
                return;
            }
            let _ = request_tx.send(request);
            write_response_line(&mut stream, clients_json);
        });
        let kit = Kit::at(server.path()).unwrap();
        let pinned_apps = vec![
            pinned("zen", "zen", "Zen", "zen-browser", &["zen-bin"]),
            pinned(
                "ghostty",
                "com.mitchellh.ghostty",
                "Ghostty",
                "",
                &["ghostty"],
            ),
        ];
        let mut service = DockService::start_with(
            Ok(kit),
            pinned_apps,
            Duration::from_millis(20),
            Duration::from_millis(80),
        );

        let seen = wait_for_update(
            &mut service,
            Duration::from_secs(2),
            |update| matches!(update, DockUpdate::Snapshot(items) if items.len() == 4),
        );
        assert!(seen.iter().all(|u| matches!(u, DockUpdate::Snapshot(_))));
        match seen.last().unwrap() {
            DockUpdate::Snapshot(items) => {
                let keys: Vec<&str> = items.iter().map(|item| item.key.as_str()).collect();
                assert_eq!(keys, vec!["zen", "ghostty", "client:4", "org.other"]);
                assert!(items[0].running && items[0].focused);
                assert!(!items[1].running);
                assert_eq!(items[2].name, "Mystery");
                assert_eq!(items[3].icon.as_deref(), Some("org.other"));
            }
            other => panic!("unexpected update: {other:?}"),
        }
        assert_eq!(service.action_for("zen"), Some(DockAction::Focus(1)));
        assert_eq!(
            service.action_for("ghostty"),
            Some(DockAction::Launch(vec!["ghostty".to_owned()]))
        );
        assert_eq!(
            requests.recv_timeout(Duration::from_secs(2)).unwrap(),
            "get all-clients"
        );

        thread::sleep(Duration::from_millis(90));
        assert!(
            service.try_next_update().is_none(),
            "unchanged polls must not emit duplicate snapshots"
        );
        drop(service);
        server.finish();
    }

    #[test]
    fn worker_emits_changed_snapshot_after_poll() {
        let replies = Arc::new(AtomicUsize::new(0));
        let replies_thread = Arc::clone(&replies);
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            if request == "watch genie" {
                // The service's genie watch is not a poll reply; hold it
                // briefly without consuming a scripted response.
                thread::sleep(Duration::from_millis(50));
                return;
            }
            let reply = replies_thread.fetch_add(1, Ordering::SeqCst);
            let body = if reply == 0 {
                r#"{"clients":[]}"#
            } else {
                r#"{"clients":[{"id":5,"app_id":"zen","focused":true,"is_floating":true}]}"#
            };
            write_response_line(&mut stream, body);
        });
        let kit = Kit::at(server.path()).unwrap();
        let pinned_apps = vec![pinned("zen", "zen", "Zen", "zen", &["zen-bin"])];
        let mut service = DockService::start_with(
            Ok(kit),
            pinned_apps,
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        let seen = wait_for_update(&mut service, Duration::from_secs(2), |update| {
            matches!(
                update,
                DockUpdate::Snapshot(items)
                    if items.len() == 1 && items[0].running && items[0].focused
            )
        });
        assert!(
            seen.len() >= 2,
            "expected initial and updated snapshots: {seen:?}"
        );
        match &seen[0] {
            DockUpdate::Snapshot(items) => {
                assert!(!items[0].running);
                assert!(items[0].windows.is_empty());
            }
            other => panic!("unexpected first update: {other:?}"),
        }
        assert_eq!(service.action_for("zen"), Some(DockAction::Focus(5)));
        drop(service);
        server.finish();
    }

    #[test]
    fn worker_retries_after_disconnect_and_recovers() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_thread = Arc::clone(&attempts);
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            if request == "watch genie" {
                thread::sleep(Duration::from_millis(50));
                return;
            }
            let attempt = attempts_thread.fetch_add(1, Ordering::SeqCst);
            if attempt < 2 {
                let _ = stream.shutdown(Shutdown::Both);
            } else {
                write_response_line(
                    &mut stream,
                    r#"{"clients":[{"id":9,"appid":"zen","focused":true}]}"#,
                );
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let pinned_apps = vec![pinned("zen", "zen", "Zen", "zen", &["zen-bin"])];
        let mut service = DockService::start_with(
            Ok(kit),
            pinned_apps,
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        let seen = wait_for_update(&mut service, Duration::from_secs(2), |update| {
            matches!(update, DockUpdate::Snapshot(_))
        });
        assert!(seen.iter().any(|update| {
            matches!(
                update,
                DockUpdate::Error(reason) if reason.contains("closed")
            )
        }));
        assert!(attempts.load(Ordering::SeqCst) >= 3);
        match seen.last().unwrap() {
            DockUpdate::Snapshot(items) => {
                assert!(items[0].running);
                assert_eq!(items[0].windows[0].id, 9);
            }
            other => panic!("unexpected update: {other:?}"),
        }
        drop(service);
        server.finish();
    }

    #[test]
    fn focus_client_dispatches_on_worker_and_reports_result() {
        let (request_tx, requests) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            let _ = request_tx.send(request.clone());
            if request.starts_with("dispatch focusid ") {
                write_response_line(&mut stream, r#"{"success":true}"#);
            } else {
                write_response_line(&mut stream, r#"{"clients":[]}"#);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let pinned_apps = vec![pinned("zen", "zen", "Zen", "zen", &["zen-bin"])];
        let mut service = DockService::start_with(
            Ok(kit),
            pinned_apps,
            Duration::from_secs(10),
            Duration::from_secs(10),
        );
        wait_for_update(&mut service, Duration::from_secs(2), |update| {
            matches!(update, DockUpdate::Snapshot(_))
        });

        assert_eq!(service.focus_client(0), DispatchOutcome::Failed);
        assert_eq!(service.focus_client(5), DispatchOutcome::Queued);
        assert_eq!(service.focus_client(5), DispatchOutcome::AlreadyPending);

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut outcomes = Vec::new();
        while Instant::now() < deadline && outcomes.is_empty() {
            outcomes.extend(service.poll_focus_results());
            if outcomes.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(
            outcomes,
            vec![FocusOutcome {
                id: 5,
                result: Ok(()),
            }]
        );

        let mut saw_focus = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && !saw_focus {
            if let Ok(request) = requests.try_recv() {
                if request == "dispatch focusid client,5" {
                    saw_focus = true;
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(saw_focus);
        drop(service);
        server.finish();
    }

    #[test]
    fn unavailable_service_reports_error_and_rejects_focus() {
        let mut service = DockService::start_with(
            Err("KIT_INSTANCE_SIGNATURE is not set".to_owned()),
            Vec::new(),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        match service.try_next_update() {
            Some(DockUpdate::Error(reason)) => {
                assert!(reason.contains("KIT_INSTANCE_SIGNATURE"), "{reason}");
            }
            other => panic!("expected error update, got {other:?}"),
        }
        assert_eq!(service.focus_client(1), DispatchOutcome::Unavailable);
        assert_eq!(
            service.restore_client(1, None),
            DispatchOutcome::Unavailable
        );
    }

    fn genie_target(app_id: &str, x: i32, y: i32, width: u32, height: u32) -> GenieTarget {
        GenieTarget {
            app_id: app_id.to_owned(),
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn restore_client_dispatches_targeted_then_bare_on_worker() {
        let (request_tx, requests) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            let _ = request_tx.send(request.clone());
            if request.starts_with("genie restore") {
                write_response_line(&mut stream, r#"{"success":true}"#);
            } else {
                write_response_line(&mut stream, r#"{"clients":[]}"#);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let mut service = DockService::start_with(
            Ok(kit),
            Vec::new(),
            Duration::from_secs(10),
            Duration::from_secs(10),
        );
        wait_for_update(&mut service, Duration::from_secs(2), |update| {
            matches!(update, DockUpdate::Snapshot(_))
        });

        assert_eq!(service.restore_client(0, None), DispatchOutcome::Failed);
        let target = genie_target("zen", 100, 700, 46, 46);
        assert_eq!(
            service.restore_client(5, Some(target)),
            DispatchOutcome::Queued
        );
        assert_eq!(
            service.restore_client(5, None),
            DispatchOutcome::AlreadyPending
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut outcomes = Vec::new();
        while Instant::now() < deadline && outcomes.is_empty() {
            outcomes.extend(service.poll_restore_results());
            if outcomes.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(
            outcomes,
            vec![RestoreOutcome {
                id: 5,
                targeted: true,
                result: Ok(()),
            }]
        );

        assert_eq!(service.restore_client(6, None), DispatchOutcome::Queued);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut outcomes = Vec::new();
        while Instant::now() < deadline && outcomes.is_empty() {
            outcomes.extend(service.poll_restore_results());
            if outcomes.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(
            outcomes,
            vec![RestoreOutcome {
                id: 6,
                targeted: false,
                result: Ok(()),
            }]
        );

        let mut saw: Vec<String> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && saw.len() < 2 {
            if let Ok(request) = requests.try_recv() {
                if request.starts_with("genie restore") {
                    saw.push(request);
                }
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(
            saw,
            vec![
                "genie restore 5 100 700 46 46".to_owned(),
                "genie restore 6".to_owned(),
            ]
        );
        drop(service);
        server.finish();
    }

    #[test]
    fn genie_targets_publish_through_poll_worker_once_per_change() {
        let (request_tx, requests) = mpsc::channel();
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            let _ = request_tx.send(request.clone());
            if request.starts_with("genie targets") {
                write_response_line(&mut stream, r#"{"success":true}"#);
            } else if request == "watch genie" {
                // Hold the watch open briefly so the accept loop can move
                // on to poll connections queued behind it.
                thread::sleep(Duration::from_millis(50));
            } else {
                write_response_line(&mut stream, r#"{"clients":[]}"#);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let mut service = DockService::start_with(
            Ok(kit),
            Vec::new(),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        wait_for_update(&mut service, Duration::from_secs(2), |update| {
            matches!(update, DockUpdate::Snapshot(_))
        });

        let targets = vec![
            genie_target("zen", 100, 700, 46, 46),
            genie_target("org.other", 160, 700, 46, 46),
        ];
        service.set_genie_targets(targets.clone());

        let expected = "genie targets zen 100 700 46 46;org.other 160 700 46 46";
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut saw_published = false;
        while Instant::now() < deadline && !saw_published {
            if let Ok(request) = requests.try_recv() {
                saw_published |= request == expected;
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(saw_published, "poll worker never published genie targets");

        // Re-setting the identical batch must not republish.
        service.set_genie_targets(targets);
        thread::sleep(Duration::from_millis(160));
        let mut republished = false;
        while let Ok(request) = requests.try_recv() {
            republished |= request == expected;
        }
        assert!(!republished, "unchanged targets were republished");
        drop(service);
        server.finish();
    }

    #[test]
    fn genie_watch_forwards_done_events() {
        let server = FixtureServer::spawn(move |mut stream| {
            let request = read_request_line(&mut stream);
            if request == "watch genie" {
                write_response_line(
                    &mut stream,
                    r#"{"event":"done","id":7,"appid":"zen","restore":true}"#,
                );
                thread::sleep(Duration::from_millis(100));
            } else {
                write_response_line(&mut stream, r#"{"clients":[]}"#);
            }
        });
        let kit = Kit::at(server.path()).unwrap();
        let mut service = DockService::start_with(
            Ok(kit),
            Vec::new(),
            Duration::from_millis(20),
            Duration::from_millis(80),
        );
        let seen = wait_for_update(
            &mut service,
            Duration::from_secs(3),
            |update| matches!(update, DockUpdate::GenieDone(done) if done.id == 7),
        );
        assert!(seen.iter().any(|update| matches!(
            update,
            DockUpdate::GenieDone(done)
                if done.app_id == "zen" && done.restore
        )));
        drop(service);
        server.finish();
    }
}
