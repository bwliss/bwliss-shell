// SPDX-License-Identifier: LicenseRef-Unknown
//! Native live status polling for Bwliss.
//!
//! Additive media/parity APIs for wayland integration:
//! - `lyrics` module: LRC/enhanced-LRC parser, embedded/sidecar loader and
//!   `LyricsState` sync cursor.
//! - `MediaWheelAccumulator` + `wheel_volume_step`/`wheel_seek_step` +
//!   `WheelCommand`/`send_wheel_command`: smooth wheel volume/seek.
//! - `collect_players`/`PlayerSwitcher`/`select_active_player`,
//!   `StatusService::select_player`, `query_mpris_queue`/`QueueModel`: player
//!   switcher and MPRIS queue listing.
//! - `visualizer::shared_visualizer()`: one shared cava → parec fallback
//!   sampler publishing smoothed `Arc<VisualizerFrame>` snapshots.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

mod commands;
mod parsers;
mod types;
mod wheel;

pub mod lyrics;
pub mod visualizer;

#[allow(unused_imports)]
pub use commands::*;
#[allow(unused_imports)]
pub use parsers::*;
#[allow(unused_imports)]
pub use types::*;
#[allow(unused_imports)]
pub use wheel::*;

/// Collects one snapshot from the real system commands.
pub fn collect_status(runner: &dyn CommandRunner) -> SystemStatus {
    collect_status_with_battery_root(runner, Path::new(POWER_SUPPLY_ROOT))
}

/// Same as [`collect_status`] with an injected sysfs root for tests.
pub fn collect_status_with_battery_root(
    runner: &dyn CommandRunner,
    battery_root: &Path,
) -> SystemStatus {
    collect_status_inner(runner, battery_root, None)
}

fn collect_status_inner(
    runner: &dyn CommandRunner,
    battery_root: &Path,
    pinned_player: Option<&str>,
) -> SystemStatus {
    let audio = runner
        .run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .and_then(|output| parse_wpctl(&output));

    let mic = runner
        .run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
        .and_then(|output| parse_wpctl(&output));

    let wifi_enabled = runner
        .run("nmcli", &["radio", "wifi"])
        .and_then(|output| parse_nmcli_radio(&output));

    let network = runner
        .run(
            "nmcli",
            &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"],
        )
        .and_then(|output| parse_nmcli_devices(&output, None))
        .map(|mut status| {
            if status.connected && status.kind == NetworkKind::Wifi {
                status.signal = runner
                    .run(
                        "nmcli",
                        &[
                            "-t",
                            "-f",
                            "IN-USE,SIGNAL",
                            "device",
                            "wifi",
                            "list",
                            "--rescan",
                            "no",
                        ],
                    )
                    .and_then(|output| parse_wifi_signal(&output))
                    .unwrap_or(0);
            }
            status
        });

    let bluetooth = runner
        .run("bluetoothctl", &["show"])
        .and_then(|output| parse_bluetooth_show(&output))
        .map(|powered| BluetoothStatus {
            powered,
            connected: if powered {
                runner
                    .run("bluetoothctl", &["devices", "Connected"])
                    .map_or(0, |output| parse_connected_devices(&output))
            } else {
                0
            },
        });

    let media = collect_media_for_player(runner, pinned_player);

    SystemStatus {
        audio,
        mic,
        network,
        wifi_enabled,
        bluetooth,
        battery: read_battery(battery_root),
        media,
    }
}

fn collect_media_for_player(
    runner: &dyn CommandRunner,
    pinned_player: Option<&str>,
) -> Option<MediaStatus> {
    match pinned_player.and_then(sanitize_player_instance) {
        Some(instance) => {
            let player_arg = format!("--player={instance}");
            runner
                .run(
                    "playerctl",
                    &[
                        &player_arg,
                        "metadata",
                        "--format",
                        PLAYERCTL_METADATA_FORMAT,
                    ],
                )
                .and_then(|output| parse_playerctl_metadata(&output))
        }
        None => runner
            .run(
                "playerctl",
                &["metadata", "--format", PLAYERCTL_METADATA_FORMAT],
            )
            .and_then(|output| parse_playerctl_metadata(&output)),
    }
}

// ---------------------------------------------------------------------------
// Multi-player switcher and queue models
// ---------------------------------------------------------------------------

pub const MAX_PLAYER_LIST: usize = 32;
pub const MAX_QUEUE_ENTRIES: usize = 256;
pub const PLAYERCTL_SUMMARY_FORMAT: &str =
    "{{playerInstance}}\t{{playerName}}\t{{status}}\t{{title}}\t{{artist}}";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerSummary {
    pub instance: String,
    pub name: String,
    pub status: Option<PlaybackState>,
    pub title: String,
    pub artist: String,
}

/// Parses `playerctl -l` output. Filters the synthetic `playerctld` entry and
/// deduplicates while preserving order.
pub fn parse_playerctl_players(output: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() || line.eq_ignore_ascii_case("No players found") {
            continue;
        }
        if line.to_ascii_lowercase().contains("playerctld") {
            continue;
        }
        let clean: String = line
            .chars()
            .filter(|ch| !ch.is_control())
            .take(128)
            .collect();
        if clean.is_empty() || out.iter().any(|item| item == &clean) {
            continue;
        }
        out.push(clean);
        if out.len() >= MAX_PLAYER_LIST {
            break;
        }
    }
    out
}

/// Parses one record per line from [`PLAYERCTL_SUMMARY_FORMAT`] (5 fields) or
/// the shorter 4-field `instance/status/title/artist` form.
pub fn parse_player_summaries(output: &str) -> Vec<PlayerSummary> {
    let mut out: Vec<PlayerSummary> = Vec::new();
    for raw in output.lines() {
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() || line.trim().eq_ignore_ascii_case("No players found") {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let parsed = if fields.len() >= 5 {
            let instance = clean_field(fields[0]);
            if instance.is_empty() {
                continue;
            }
            let name = clean_field(fields[1]);
            let status = parse_playback_state(fields[2]);
            let title = clean_field(fields[3]);
            let artist = clean_field(fields[4]);
            PlayerSummary {
                name: if name.is_empty() {
                    instance.clone()
                } else {
                    name
                },
                instance,
                status,
                title,
                artist,
            }
        } else if fields.len() == 4 && parse_playback_state(fields[1]).is_some() {
            let instance = clean_field(fields[0]);
            if instance.is_empty() {
                continue;
            }
            PlayerSummary {
                name: instance.clone(),
                instance,
                status: parse_playback_state(fields[1]),
                title: clean_field(fields[2]),
                artist: clean_field(fields[3]),
            }
        } else {
            continue;
        };
        if let Some(existing) = out.iter_mut().find(|item| item.instance == parsed.instance) {
            *existing = parsed;
        } else {
            if out.len() >= MAX_PLAYER_LIST {
                break;
            }
            out.push(parsed);
        }
    }
    out
}

/// Collects all MPRIS players known to playerctl using a command runner.
pub fn collect_players(runner: &dyn CommandRunner) -> Vec<PlayerSummary> {
    if let Some(output) = runner.run(
        "playerctl",
        &["-a", "metadata", "--format", PLAYERCTL_SUMMARY_FORMAT],
    ) {
        let summaries = parse_player_summaries(&output);
        if !summaries.is_empty() {
            return summaries;
        }
    }
    runner
        .run("playerctl", &["-l"])
        .map(|output| {
            parse_playerctl_players(&output)
                .into_iter()
                .map(|instance| PlayerSummary {
                    name: instance.clone(),
                    instance,
                    ..PlayerSummary::default()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Index of the preferred player, mirroring Lucid Mpris.qml: pinned name,
/// then a playing player, then Spotify, then the first entry.
pub fn select_active_player(players: &[PlayerSummary], pinned: Option<&str>) -> Option<usize> {
    if players.is_empty() {
        return None;
    }
    let pinned = pinned.map(str::trim).filter(|name| !name.is_empty());
    if let Some(pinned) = pinned {
        if let Some(index) = players.iter().position(|player| {
            player.instance.eq_ignore_ascii_case(pinned) || player.name.eq_ignore_ascii_case(pinned)
        }) {
            return Some(index);
        }
    }
    if let Some(index) = players
        .iter()
        .position(|player| player.status == Some(PlaybackState::Playing))
    {
        return Some(index);
    }
    if let Some(index) = players.iter().position(|player| {
        player.instance.to_ascii_lowercase().contains("spotify")
            || player.name.to_ascii_lowercase().contains("spotify")
    }) {
        return Some(index);
    }
    Some(0)
}

/// Pure multi-player switcher state.
#[derive(Clone, Debug, Default)]
pub struct PlayerSwitcher {
    pub players: Vec<PlayerSummary>,
    pub pinned: Option<String>,
    pub active: Option<usize>,
}

impl PlayerSwitcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, players: Vec<PlayerSummary>) -> bool {
        let changed = players.len() != self.players.len()
            || players
                .iter()
                .zip(&self.players)
                .any(|(left, right)| left != right);
        self.players = players;
        self.recompute();
        changed
    }

    pub fn recompute(&mut self) {
        self.active = select_active_player(&self.players, self.pinned.as_deref());
    }

    pub fn active(&self) -> Option<&PlayerSummary> {
        self.active.and_then(|index| self.players.get(index))
    }

    pub fn active_instance(&self) -> Option<&str> {
        self.active().map(|player| player.instance.as_str())
    }

    /// Pins a specific player by instance/name. Returns false if unknown.
    pub fn select(&mut self, instance: &str) -> bool {
        let Some(index) = self.players.iter().position(|player| {
            player.instance.eq_ignore_ascii_case(instance)
                || player.name.eq_ignore_ascii_case(instance)
        }) else {
            return false;
        };
        self.active = Some(index);
        self.pinned = Some(self.players[index].instance.clone());
        true
    }

    /// Moves to the next player and returns its instance name.
    pub fn cycle(&mut self) -> Option<String> {
        if self.players.is_empty() {
            return None;
        }
        let current = self.active.unwrap_or(0);
        let next = (current + 1) % self.players.len();
        self.active = Some(next);
        self.pinned = Some(self.players[next].instance.clone());
        Some(self.players[next].instance.clone())
    }

    pub fn cycle_request(&mut self, direction: i32) -> Option<String> {
        if self.players.is_empty() || direction == 0 {
            return None;
        }
        let len = self.players.len() as i32;
        let current = self.active.unwrap_or(0) as i32;
        let next = ((current + direction.signum()) % len + len) % len;
        let index = next as usize;
        self.active = Some(index);
        self.pinned = Some(self.players[index].instance.clone());
        Some(self.players[index].instance.clone())
    }
}

fn sanitize_player_instance(instance: &str) -> Option<String> {
    let trimmed = instance.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return None;
    }
    let valid = trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    valid.then(|| trimmed.to_owned())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueueEntry {
    pub title: String,
    pub artist: String,
    pub art_url: Option<String>,
    pub length_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueueModel {
    pub entries: Vec<QueueEntry>,
    pub current: Option<usize>,
}

impl QueueModel {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn current_entry(&self) -> Option<&QueueEntry> {
        self.current.and_then(|index| self.entries.get(index))
    }

    pub fn set_entries(&mut self, entries: Vec<QueueEntry>) {
        self.entries = entries;
        if self
            .current
            .is_some_and(|index| index >= self.entries.len())
        {
            self.current = None;
        }
    }

    pub fn sync_current(&mut self, title: &str, artist: &str) {
        let title = title.trim();
        let artist = artist.trim();
        if title.is_empty() {
            self.current = None;
            return;
        }
        self.current = self.entries.iter().position(|entry| {
            entry.title.trim().eq_ignore_ascii_case(title)
                && (artist.is_empty()
                    || entry.artist.trim().is_empty()
                    || entry.artist.trim().eq_ignore_ascii_case(artist))
        });
    }
}

/// Parses line-oriented queue output:
/// `title\tartist\tart=<url>\tlen=<ms>` (also accepts plain `title — artist`).
pub fn parse_queue_output(output: &str) -> Vec<QueueEntry> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let entry = if fields.len() >= 2 {
            let title = clean_field(fields[0]);
            if title.is_empty() {
                continue;
            }
            let artist = clean_field(fields[1]);
            let mut art_url = None;
            let mut length_ms = None;
            for token in fields.iter().skip(2) {
                if let Some(value) = token.strip_prefix("art=") {
                    art_url = clean_art_url(value);
                } else if let Some(value) = token.strip_prefix("len=") {
                    length_ms = value.trim().parse::<u64>().ok().map(|ms| ms / 1000);
                }
            }
            QueueEntry {
                title,
                artist,
                art_url,
                length_ms,
            }
        } else {
            QueueEntry {
                title: clean_field(line),
                ..QueueEntry::default()
            }
        };
        out.push(entry);
        if out.len() >= MAX_QUEUE_ENTRIES {
            break;
        }
    }
    out
}

/// Converts MPRIS TrackList metadata dictionaries (`aa{sv}`) into queue entries.
pub fn queue_from_mpris_metadata(
    metadata: &[HashMap<String, zbus::zvariant::OwnedValue>],
) -> Vec<QueueEntry> {
    let mut out = Vec::new();
    for map in metadata {
        let title = map
            .get("xesam:title")
            .map(owned_value_string)
            .unwrap_or_default()
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(MAX_TEXT_FIELD)
            .collect::<String>();
        if title.is_empty() && map.is_empty() {
            continue;
        }
        let artist = map
            .get("xesam:artist")
            .map(owned_value_artist)
            .unwrap_or_default();
        let art_url = map
            .get("mpris:artUrl")
            .map(owned_value_string)
            .map(|value| clean_art_url(&value))
            .unwrap_or(None);
        let length_ms = map.get("mpris:length").and_then(|value| {
            i64::try_from(value)
                .ok()
                .filter(|micros| *micros >= 0)
                .map(|micros| micros as u64 / 1000)
                .or_else(|| u64::try_from(value).ok().map(|micros| micros / 1000))
        });
        out.push(QueueEntry {
            title,
            artist,
            art_url,
            length_ms,
        });
        if out.len() >= MAX_QUEUE_ENTRIES {
            break;
        }
    }
    out
}

fn owned_value_string(value: &zbus::zvariant::OwnedValue) -> String {
    value
        .try_clone()
        .ok()
        .and_then(|owned| String::try_from(owned).ok())
        .unwrap_or_default()
}

fn owned_value_artist(value: &zbus::zvariant::OwnedValue) -> String {
    if let Ok(artists) = value.try_clone().and_then(Vec::<String>::try_from) {
        return artists
            .into_iter()
            .map(|artist| clean_field(&artist))
            .filter(|artist| !artist.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
    }
    clean_field(&owned_value_string(value))
}

/// Best-effort MPRIS `org.mpris.MediaPlayer2.TrackList` query. This is a
/// blocking D-Bus call: invoke it from a worker thread, not the render loop.
pub fn query_mpris_queue(instance: &str) -> Vec<QueueEntry> {
    let Some(instance) = sanitize_player_instance(instance) else {
        return Vec::new();
    };
    let destination = format!("org.mpris.MediaPlayer2.{instance}");
    let Ok(connection) = zbus::blocking::Connection::session() else {
        return Vec::new();
    };
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &connection,
        destination.as_str(),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.TrackList",
    ) else {
        return Vec::new();
    };
    let Ok(tracks) = proxy.get_property::<Vec<zbus::zvariant::OwnedObjectPath>>("Tracks") else {
        return Vec::new();
    };
    if tracks.is_empty() {
        return Vec::new();
    }
    let Ok(metadata) = proxy.call::<_, _, Vec<HashMap<String, zbus::zvariant::OwnedValue>>>(
        "GetTracksMetadata",
        &(tracks,),
    ) else {
        return Vec::new();
    };
    queue_from_mpris_metadata(&metadata)
}

/// Convenience helper for callers switching players: runs a one-shot query.
pub fn list_players() -> Vec<PlayerSummary> {
    collect_players(&ProcessRunner)
}


/// Owns a worker thread that polls system status without blocking the UI.
pub struct StatusService {
    rx: Mutex<Receiver<SystemStatus>>,
    requests: mpsc::SyncSender<StatusRequest>,
    player_watcher: Option<Watcher>,
    audio_watcher: Option<Watcher>,
    worker: Option<JoinHandle<()>>,
}

enum StatusRequest {
    RefreshMedia,
    RefreshAudio,
    Seek(f64),
    Raise,
    SelectPlayer(Option<String>),
    Stop,
}

#[derive(Clone, Copy)]
enum WatcherKind {
    PlayerFollow,
    AudioSubscribe,
}

impl WatcherKind {
    fn program(self) -> &'static str {
        match self {
            Self::PlayerFollow => "playerctl",
            Self::AudioSubscribe => "pactl",
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            Self::PlayerFollow => &[
                "--follow",
                "metadata",
                "--format",
                "{{playerInstance}}\t{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}\t{{mpris:trackid}}",
            ],
            Self::AudioSubscribe => &["subscribe"],
        }
    }
}

/// Supervised long-running wakeup process that restarts after unexpected exits
/// with bounded backoff and is always terminated and reaped on drop.
struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    fn spawn(kind: WatcherKind, tx: SyncSender<StatusRequest>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name(match kind {
                WatcherKind::PlayerFollow => "bwliss-playerctl-follow".to_owned(),
                WatcherKind::AudioSubscribe => "bwliss-pactl-subscribe".to_owned(),
            })
            .spawn(move || watcher_loop(kind, tx, thread_stop))
            .ok();
        Self { stop, thread }
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn watcher_loop(kind: WatcherKind, tx: SyncSender<StatusRequest>, stop: Arc<AtomicBool>) {
    let mut backoff = Duration::from_millis(250);
    while !stop.load(Ordering::Acquire) {
        let mut command = Command::new(kind.program());
        command
            .args(kind.args())
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_pdeathsig(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => {
                if wait_watcher_backoff(&stop, backoff) {
                    break;
                }
                backoff = (backoff * 2).min(Duration::from_secs(8));
                continue;
            }
        };
        let started = Instant::now();
        let reader = child.stdout.take().map(|stdout| {
            let tx = tx.clone();
            thread::Builder::new()
                .name("bwliss-watcher-reader".to_owned())
                .spawn(move || read_watcher_output(kind, stdout, tx))
        });
        loop {
            if stop.load(Ordering::Acquire) {
                terminate_child(&mut child);
                break;
            }
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(_) => {
                    terminate_child(&mut child);
                    break;
                }
            }
        }
        if let Some(Ok(reader)) = reader {
            let _ = reader.join();
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        if started.elapsed() >= Duration::from_secs(5) {
            backoff = Duration::from_millis(250);
        }
        if wait_watcher_backoff(&stop, backoff) {
            break;
        }
        backoff = (backoff * 2).min(Duration::from_secs(8));
    }
}

fn wait_watcher_backoff(stop: &AtomicBool, duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(25)));
    }
    stop.load(Ordering::Acquire)
}

fn read_watcher_output(kind: WatcherKind, stdout: impl Read, tx: SyncSender<StatusRequest>) {
    match kind {
        WatcherKind::PlayerFollow => {
            let mut stream = stdout;
            let mut buf = [0u8; 4096];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let _ = tx.try_send(StatusRequest::RefreshMedia);
                    }
                }
            }
        }
        WatcherKind::AudioSubscribe => {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let text = String::from_utf8_lossy(&line);
                        if text.contains("on sink")
                            || text.contains("on source")
                            || text.contains("on server")
                        {
                            let _ = tx.try_send(StatusRequest::RefreshAudio);
                        }
                    }
                }
            }
        }
    }
}

impl StatusService {
    /// Builds a service backed by real system commands at the default interval.
    pub fn from_env() -> Self {
        let mut service = Self::start(DEFAULT_POLL_INTERVAL, Arc::new(ProcessRunner));
        // Use follow only as a wakeup. The regular query remains authoritative
        // when several players compete or metadata contains line breaks.
        service.player_watcher = Some(Watcher::spawn(
            WatcherKind::PlayerFollow,
            service.requests.clone(),
        ));
        // Wake immediately on PulseAudio/PipeWire sink/source/server events so
        // volume/mute changes pop the OSD right away instead of waiting for the
        // 2s fallback poll.
        service.audio_watcher = Some(Watcher::spawn(
            WatcherKind::AudioSubscribe,
            service.requests.clone(),
        ));
        service
    }

    pub fn start(interval: Duration, runner: Arc<dyn CommandRunner>) -> Self {
        let (tx, rx) = mpsc::channel();
        let (requests, request_rx) = mpsc::sync_channel(16);
        let worker = thread::Builder::new()
            .name("bwliss-status".to_owned())
            .spawn(move || worker_loop(interval, runner, tx, request_rx))
            .expect("spawn bwliss status worker");
        Self {
            rx: Mutex::new(rx),
            requests,
            player_watcher: None,
            audio_watcher: None,
            worker: Some(worker),
        }
    }

    pub fn seek(&self, seconds: f64) -> bool {
        seconds.is_finite()
            && seconds >= 0.0
            && self.requests.try_send(StatusRequest::Seek(seconds)).is_ok()
    }

    pub fn raise_player(&self) -> bool {
        self.requests.try_send(StatusRequest::Raise).is_ok()
    }

    /// Pins the active player instance used by subsequent metadata polls
    /// (`None` returns to playerctl's default active player).
    pub fn select_player(&self, instance: Option<&str>) -> bool {
        let value = match instance {
            None => None,
            Some(instance) => match sanitize_player_instance(instance) {
                Some(instance) => Some(instance),
                None => return false,
            },
        };
        self.requests
            .try_send(StatusRequest::SelectPlayer(value))
            .is_ok()
    }

    /// Returns the next queued snapshot without waiting.
    pub fn try_next_snapshot(&self) -> Option<SystemStatus> {
        self.rx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .try_recv()
            .ok()
    }
}

impl Drop for StatusService {
    fn drop(&mut self) {
        if let Some(mut watcher) = self.player_watcher.take() {
            watcher.stop();
        }
        if let Some(mut watcher) = self.audio_watcher.take() {
            watcher.stop();
        }
        let _ = self.requests.send(StatusRequest::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_loop(
    interval: Duration,
    runner: Arc<dyn CommandRunner>,
    tx: Sender<SystemStatus>,
    requests: Receiver<StatusRequest>,
) {
    let interval = interval.max(Duration::from_millis(1));
    let mut last = SystemStatus::default();
    let mut pinned_player: Option<String> = None;
    let mut deadline = Instant::now();
    loop {
        let mut confirm_seek = false;
        let mut refresh_audio = false;
        let snapshot = if Instant::now() >= deadline {
            let snapshot = collect_status_inner(
                runner.as_ref(),
                Path::new(POWER_SUPPLY_ROOT),
                pinned_player.as_deref(),
            );
            deadline = Instant::now() + interval;
            snapshot
        } else {
            match requests.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Err(RecvTimeoutError::Timeout) => continue,
                Ok(StatusRequest::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(StatusRequest::RefreshMedia) => (),
                Ok(StatusRequest::RefreshAudio) => {
                    refresh_audio = true;
                }
                Ok(StatusRequest::Seek(seconds)) => {
                    confirm_seek = true;
                    let position = format!("{seconds:.6}");
                    match pinned_player.as_deref().and_then(sanitize_player_instance) {
                        Some(instance) => {
                            let player_arg = format!("--player={instance}");
                            runner.run("playerctl", &[&player_arg, "position", &position]);
                        }
                        None => {
                            runner.run("playerctl", &["position", &position]);
                        }
                    }
                }
                Ok(StatusRequest::SelectPlayer(instance)) => {
                    pinned_player = instance;
                    let snapshot = SystemStatus {
                        media: collect_media_for_player(runner.as_ref(), pinned_player.as_deref()),
                        ..last.clone()
                    };
                    if tx.send(snapshot.clone()).is_err() {
                        break;
                    }
                    last = snapshot;
                    continue;
                }
                Ok(StatusRequest::Raise) => {
                    let pinned_instance =
                        pinned_player.as_deref().and_then(sanitize_player_instance);
                    let instance_output = match pinned_instance {
                        Some(ref instance) => Some(instance.clone()),
                        None => runner
                            .run("playerctl", &["metadata", "--format", "{{playerInstance}}"]),
                    };
                    if let Some(instance) = instance_output {
                        let instance = instance.trim();
                        if !instance.is_empty()
                            && instance
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                        {
                            runner.run(
                                "gdbus",
                                &[
                                    "call",
                                    "--session",
                                    "--dest",
                                    &format!("org.mpris.MediaPlayer2.{instance}"),
                                    "--object-path",
                                    "/org/mpris/MediaPlayer2",
                                    "--method",
                                    "org.mpris.MediaPlayer2.Raise",
                                ],
                            );
                        }
                    }
                    continue;
                }
            }
            if refresh_audio {
                let audio = runner
                    .run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
                    .and_then(|output| parse_wpctl(&output));
                let mic = runner
                    .run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
                    .and_then(|output| parse_wpctl(&output));
                SystemStatus {
                    audio,
                    mic,
                    ..last.clone()
                }
            } else {
                SystemStatus {
                    media: collect_media_for_player(runner.as_ref(), pinned_player.as_deref()),
                    ..last.clone()
                }
            }
        };
        if confirm_seek || snapshot != last {
            if tx.send(snapshot.clone()).is_err() {
                break;
            }
            last = snapshot;
        }
    }
}



pub use lyrics::{
    extract_embedded_lyrics, load_lyrics, lyrics_scroll_start, parse_lrc, LyricLine, LyricWord,
    Lyrics, LyricsState, MAX_EMBEDDED_SCAN_BYTES, MAX_LYRICS_FILE_BYTES, MAX_LYRICS_LINES,
};
pub use visualizer::{
    cava_config_text, compute_pcm_bands, parse_cava_frame, parse_default_sink, shared_visualizer,
    smooth_visualizer_levels, SharedVisualizer, VisualizerFrame, VisualizerSource,
    VISUALIZER_DEFAULT_BANDS, VISUALIZER_MAX_BANDS, VISUALIZER_MIN_BANDS, VISUALIZER_SAMPLE_RATE,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex as StdMutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct FixtureDir {
        path: PathBuf,
    }

    impl FixtureDir {
        fn new() -> Self {
            let nonce = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("bwliss-status-{nanos}-{nonce}"));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn battery(&self, name: &str, capacity: &str, status: Option<&str>, present: Option<&str>) {
            let dir = self.path.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("capacity"), capacity).unwrap();
            if let Some(status) = status {
                fs::write(dir.join("status"), status).unwrap();
            }
            if let Some(present) = present {
                fs::write(dir.join("present"), present).unwrap();
            }
        }
    }

    impl Drop for FixtureDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn battery_reads_capacity_and_charging_state() {
        let fixture = FixtureDir::new();
        fixture.battery("BAT0", "42\n", Some("Charging\n"), Some("1\n"));
        assert_eq!(
            read_battery(&fixture.path),
            Some(BatteryStatus {
                percent: 42,
                charging: true,
                present: true,
            })
        );
    }

    #[test]
    fn battery_treats_full_as_not_charging() {
        let fixture = FixtureDir::new();
        fixture.battery("BAT1", "100", Some("Full"), Some("1"));
        assert_eq!(
            read_battery(&fixture.path),
            Some(BatteryStatus {
                percent: 100,
                charging: false,
                present: true,
            })
        );
    }

    #[test]
    fn battery_returns_none_when_absent_or_malformed() {
        let fixture = FixtureDir::new();
        assert_eq!(read_battery(&fixture.path.join("missing")), None);
        fixture.battery("BAT0", "not-a-number", Some("Charging"), Some("1"));
        assert_eq!(read_battery(&fixture.path), None);
    }

    #[test]
    fn battery_clamps_capacity_and_tracks_present_flag() {
        let fixture = FixtureDir::new();
        fixture.battery("BAT0", "180", Some("Discharging"), Some("1"));
        assert_eq!(
            read_battery(&fixture.path),
            Some(BatteryStatus {
                percent: 100,
                charging: false,
                present: true,
            })
        );
        fixture.battery("BAT0", "0", Some("Unknown"), Some("0"));
        assert_eq!(
            read_battery(&fixture.path),
            Some(BatteryStatus {
                percent: 0,
                charging: false,
                present: false,
            })
        );
    }

    #[test]
    fn battery_follows_sysfs_style_symlinks() {
        use std::os::unix::fs::symlink;

        let fixture = FixtureDir::new();
        fixture.battery("real-battery", "55", Some("Charging"), Some("1"));
        symlink("real-battery", fixture.path.join("BAT0")).unwrap();
        assert_eq!(
            read_battery(&fixture.path),
            Some(BatteryStatus {
                percent: 55,
                charging: true,
                present: true,
            })
        );
    }

    #[test]
    fn brightness_reads_sysfs_percentage_and_survives_bad_devices() {
        let fixture = FixtureDir::new();
        let bad = fixture.path.join("bad");
        fs::create_dir_all(&bad).unwrap();
        fs::write(bad.join("brightness"), "50\n").unwrap();
        fs::write(bad.join("max_brightness"), "0\n").unwrap();

        let good = fixture.path.join("intel_backlight");
        fs::create_dir_all(&good).unwrap();
        fs::write(good.join("brightness"), "240\n").unwrap();
        fs::write(good.join("max_brightness"), "1000\n").unwrap();
        assert_eq!(read_brightness(&fixture.path), Some(24));
        assert_eq!(parse_backlight_dir(&bad), None);
    }

    #[test]
    fn brightness_clamps_and_rejects_malformed_sysfs() {
        let fixture = FixtureDir::new();
        let dir = fixture.path.join("acpi_video0");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("brightness"), "180\n").unwrap();
        fs::write(dir.join("max_brightness"), "100\n").unwrap();
        assert_eq!(parse_backlight_dir(&dir), Some(100));

        fs::write(dir.join("brightness"), "not-a-number\n").unwrap();
        assert_eq!(parse_backlight_dir(&dir), None);
        fs::write(dir.join("brightness"), "-5\n").unwrap();
        assert_eq!(parse_backlight_dir(&dir), None);
        fs::write(dir.join("brightness"), "50\n").unwrap();
        fs::write(dir.join("max_brightness"), "200\n").unwrap();
        assert_eq!(parse_backlight_dir(&dir), Some(25));

        let long = "1".repeat(100);
        fs::write(dir.join("brightness"), long).unwrap();
        assert_eq!(parse_backlight_dir(&dir), None);
        assert_eq!(read_brightness(&fixture.path.join("missing")), None);
    }

    #[test]
    fn wpctl_parses_volume_and_muted_flag() {
        assert_eq!(
            parse_wpctl("Volume: 0.42 [MUTED]"),
            Some(AudioStatus {
                volume_percent: 42,
                muted: true,
            })
        );
        assert_eq!(
            parse_wpctl("Volume: 0.42"),
            Some(AudioStatus {
                volume_percent: 42,
                muted: false,
            })
        );
    }

    #[test]
    fn wpctl_clamps_volume_and_rejects_invalid_output() {
        assert_eq!(
            parse_wpctl("Volume: 1.90"),
            Some(AudioStatus {
                volume_percent: 100,
                muted: false,
            })
        );
        assert_eq!(parse_wpctl("Volume: nope"), None);
        assert_eq!(parse_wpctl("no volume here"), None);
    }

    #[test]
    fn nmcli_parses_active_wifi_and_signal() {
        let devices = "lo:loopback:unconnected:--\nwlan0:wifi:connected:Home Network\n";
        assert_eq!(
            parse_nmcli_devices(devices, Some("*:72\n")),
            Some(NetworkStatus {
                connected: true,
                label: "Home Network".to_owned(),
                kind: NetworkKind::Wifi,
                signal: 72,
            })
        );
    }

    #[test]
    fn nmcli_parses_ethernet_without_signal_query() {
        let devices = "eth0:ethernet:connected:Wired connection 1\nwlan0:wifi:disconnected:--\n";
        assert_eq!(
            parse_nmcli_devices(devices, None),
            Some(NetworkStatus {
                connected: true,
                label: "Wired connection 1".to_owned(),
                kind: NetworkKind::Ethernet,
                signal: 0,
            })
        );
    }

    #[test]
    fn nmcli_reports_disconnected_and_escaped_colons() {
        assert_eq!(
            parse_nmcli_devices("lo:loopback:unconnected:--\n", None),
            Some(NetworkStatus {
                connected: false,
                label: String::new(),
                kind: NetworkKind::Other,
                signal: 0,
            })
        );
        assert_eq!(
            parse_nmcli_devices("wlan0:wifi:connected:Coffee\\: Shop\n", None),
            Some(NetworkStatus {
                connected: true,
                label: "Coffee: Shop".to_owned(),
                kind: NetworkKind::Wifi,
                signal: 0,
            })
        );
    }

    #[test]
    fn nmcli_prefers_wifi_over_ethernet_and_bounds_signal() {
        let devices = "eth0:ethernet:connected:Wired\nwlan0:wifi:connected:Hotspot\n";
        let status = parse_nmcli_devices(devices, Some("*:180\n")).unwrap();
        assert_eq!(status.kind, NetworkKind::Wifi);
        assert_eq!(status.label, "Hotspot");
        assert_eq!(status.signal, 100);
    }

    #[test]
    fn bluetooth_parses_powered_state_and_connected_count() {
        assert_eq!(
            parse_bluetooth_show("Controller AA:BB\n\tPowered: yes\n\tState: on\n"),
            Some(true)
        );
        assert_eq!(
            parse_connected_devices("Device AA:BB Headphones\nDevice CC:DD Speaker\n"),
            2
        );
    }

    #[test]
    fn bluetooth_handles_powered_off_and_missing_devices() {
        assert_eq!(parse_bluetooth_show("Powered: no\n"), Some(false));
        assert_eq!(parse_bluetooth_show("Controller unavailable\n"), None);
        assert_eq!(parse_connected_devices(""), 0);
    }

    #[test]
    fn playerctl_parses_playing_metadata() {
        assert_eq!(
            parse_playerctl("Playing\tSpotify\tSong\tArtist\n"),
            Some(MediaStatus {
                player: "Spotify".to_owned(),
                status: PlaybackState::Playing,
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                art_url: None,
                position_ms: None,
                length_ms: None,
            })
        );
    }

    #[test]
    fn playerctl_parses_art_url_position_and_length() {
        let output = "Playing\tLucid\tSong\tArtist\tart=file:///home/miles/.cache/muse/mpris/mpris_art_1.jpg\tpos=42567890\tlen=180000000\n";
        assert_eq!(
            parse_playerctl(output),
            Some(MediaStatus {
                player: "Lucid".to_owned(),
                status: PlaybackState::Playing,
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                art_url: Some("file:///home/miles/.cache/muse/mpris/mpris_art_1.jpg".to_owned()),
                position_ms: Some(42_567),
                length_ms: Some(180_000),
            })
        );
        assert_eq!(
            parse_playerctl_metadata(
                "Paused\tPlayer\tTitle\tArtist\tart=file:///tmp/a%20b.jpg\tpos=0\tlen=0"
            )
            .unwrap()
            .art_url
            .as_deref(),
            Some("file:///tmp/a%20b.jpg")
        );
    }

    #[test]
    fn playerctl_accepts_unmarked_and_key_value_outputs() {
        let unmarked = "Playing\tSpotify\tSong\tArtist\tfile:///tmp/art.png\t1500\t2500";
        let parsed = parse_media_metadata_line(unmarked).unwrap();
        assert_eq!(parsed.art_url.as_deref(), Some("file:///tmp/art.png"));
        assert_eq!(parsed.position_ms, Some(1));
        assert_eq!(parsed.length_ms, Some(2));

        let lines = "status=Playing\nplayerName=Spotify\nxesam:title=Song Name\nxesam:artist=Artist Name\nmpris:artUrl=file:///tmp/a%20b.jpg\nposition=5000\nmpris:length=9000\n";
        assert_eq!(
            parse_playerctl_metadata(lines),
            Some(MediaStatus {
                player: "Spotify".to_owned(),
                status: PlaybackState::Playing,
                title: "Song Name".to_owned(),
                artist: "Artist Name".to_owned(),
                art_url: Some("file:///tmp/a%20b.jpg".to_owned()),
                position_ms: Some(5),
                length_ms: Some(9),
            })
        );
    }

    #[test]
    fn playerctl_sanitizes_fields_and_bounds_length() {
        let long_title = "x".repeat(300);
        let output = format!("Paused\tPlay\ter\n{long_title}\tArtist\twith\ttabs\n");
        let status = parse_playerctl(&output).unwrap();
        assert_eq!(status.status, PlaybackState::Paused);
        assert_eq!(status.title.len(), MAX_TEXT_FIELD);
        assert_eq!(status.artist, "Artistwithtabs");
        assert_eq!(status.art_url, None);
        assert_eq!(status.position_ms, None);
        assert_eq!(status.length_ms, None);

        let long_art = format!("file:///tmp/{}.jpg", "a".repeat(2200));
        let marked =
            format!("Paused\tP\t\u{1}Title\tA\tart={long_art}\x02\tpos=not-a-number\tlen=\n");
        let status = parse_playerctl_metadata(&marked).unwrap();
        assert_eq!(status.title, "Title");
        assert_eq!(status.art_url.as_ref().unwrap().len(), MAX_ART_URL_FIELD);
        assert!(!status.art_url.as_ref().unwrap().contains('\u{2}'));
        assert_eq!(status.position_ms, None);
        assert_eq!(status.length_ms, None);
    }

    #[test]
    fn playerctl_returns_none_for_missing_or_unknown_player() {
        assert_eq!(parse_playerctl(""), None);
        assert_eq!(parse_playerctl("No players found\n"), None);
        assert_eq!(parse_playerctl("Stopped\tPlayer\tTitle\tArtist"), None);
        assert_eq!(parse_playerctl("Playing\t\tTitle\tArtist"), None);
        assert_eq!(
            parse_playerctl("Paused\tPlayer\tTitle\tArtist"),
            Some(MediaStatus {
                player: "Player".to_owned(),
                status: PlaybackState::Paused,
                title: "Title".to_owned(),
                artist: "Artist".to_owned(),
                art_url: None,
                position_ms: None,
                length_ms: None,
            })
        );
    }

    #[test]
    fn collect_status_wires_extended_playerctl_metadata() {
        let fixture = FixtureDir::new();
        let output =
            "Playing\tLucid\tSong\tArtist\tart=file:///tmp/art.jpg\tpos=2500000\tlen=180000000\n";
        let runner = |program: &str, args: &[&str]| -> Option<String> {
            if program == "playerctl" && args == ["metadata", "--format", PLAYERCTL_METADATA_FORMAT]
            {
                Some(output.to_owned())
            } else {
                None
            }
        };
        let snapshot = collect_status_with_battery_root(&runner, &fixture.path);
        let media = snapshot.media.unwrap();
        assert_eq!(media.player, "Lucid");
        assert_eq!(media.art_url.as_deref(), Some("file:///tmp/art.jpg"));
        assert_eq!(media.position_ms, Some(2500));
        assert_eq!(media.length_ms, Some(180_000));
    }

    type FakeOutputs = Arc<StdMutex<HashMap<String, Option<String>>>>;

    fn fake_outputs() -> FakeOutputs {
        Arc::new(StdMutex::new(HashMap::from([
            (
                "wpctl get-volume @DEFAULT_AUDIO_SINK@".to_owned(),
                Some("Volume: 0.50".to_owned()),
            ),
            (
                "nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device".to_owned(),
                Some("eth0:ethernet:connected:Wired".to_owned()),
            ),
            (
                "bluetoothctl show".to_owned(),
                Some("Powered: yes".to_owned()),
            ),
            (
                "bluetoothctl devices Connected".to_owned(),
                Some("Device AA:BB Headphones\n".to_owned()),
            ),
        ])))
    }

    fn fake_runner(
        outputs: &FakeOutputs,
    ) -> impl Fn(&str, &[&str]) -> Option<String> + Send + Sync {
        let outputs = Arc::clone(outputs);
        move |program, args| {
            let key = format!("{} {}", program, args.join(" "));
            outputs.lock().unwrap().get(&key).cloned().flatten()
        }
    }

    fn wait_for_snapshot(service: &StatusService) -> Option<SystemStatus> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = service.try_next_snapshot() {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn media_wakeup_refreshes_before_system_poll() {
        let outputs = fake_outputs();
        let service =
            StatusService::start(Duration::from_secs(60), Arc::new(fake_runner(&outputs)));
        assert!(wait_for_snapshot(&service).unwrap().media.is_none());
        outputs.lock().unwrap().insert(
            format!("playerctl metadata --format {PLAYERCTL_METADATA_FORMAT}"),
            Some("Playing\tPlayer\tNew track\tArtist".into()),
        );
        service.requests.send(StatusRequest::RefreshMedia).unwrap();
        assert_eq!(
            wait_for_snapshot(&service).unwrap().media.unwrap().title,
            "New track"
        );
        assert!(!service.seek(f64::NAN));
        assert!(!service.seek(-1.0));
    }

    #[test]
    fn service_emits_snapshot_only_on_change() {
        let outputs = fake_outputs();
        let service =
            StatusService::start(Duration::from_millis(20), Arc::new(fake_runner(&outputs)));

        let first = wait_for_snapshot(&service).expect("initial snapshot");
        assert_eq!(first.audio.map(|audio| audio.volume_percent), Some(50));
        thread::sleep(Duration::from_millis(80));
        assert!(service.try_next_snapshot().is_none());

        outputs.lock().unwrap().insert(
            "wpctl get-volume @DEFAULT_AUDIO_SINK@".to_owned(),
            Some("Volume: 0.80".to_owned()),
        );
        let second = wait_for_snapshot(&service).expect("updated snapshot");
        assert_eq!(second.audio.map(|audio| audio.volume_percent), Some(80));
    }

    #[test]
    fn media_commands_are_allowlisted_without_spawning_processes() {
        assert_eq!(media_command_args("play-pause"), Some(&["play-pause"][..]));
        assert_eq!(media_command_args("previous"), Some(&["previous"][..]));
        assert_eq!(media_command_args("play-pause; rm -rf /"), None);
        assert_eq!(media_command_args("--help"), None);
        assert_eq!(media_command_args(""), None);
    }

    #[test]
    fn nmcli_radio_parses_enabled_and_disabled() {
        assert_eq!(parse_nmcli_radio("enabled\n"), Some(true));
        assert_eq!(parse_nmcli_radio("disabled\n"), Some(false));
        assert_eq!(parse_nmcli_radio("\n Enabled \n"), Some(true));
        assert_eq!(parse_nmcli_radio(""), None);
        assert_eq!(parse_nmcli_radio("unknown"), None);
    }

    #[test]
    fn control_centre_commands_use_closed_allowlists() {
        assert_eq!(
            AudioCommand::SetVolume {
                target: AudioTarget::Sink,
                percent: 42,
            }
            .program(),
            "wpctl"
        );
        assert_eq!(
            AudioCommand::SetVolume {
                target: AudioTarget::Sink,
                percent: 42,
            }
            .args(),
            vec!["set-volume", "@DEFAULT_AUDIO_SINK@", "0.42"]
        );
        assert_eq!(
            AudioCommand::SetVolume {
                target: AudioTarget::Source,
                percent: 250,
            }
            .args(),
            vec!["set-volume", "@DEFAULT_AUDIO_SOURCE@", "1.00"]
        );
        assert_eq!(
            AudioCommand::SetMute {
                target: AudioTarget::Source,
                muted: true,
            }
            .args(),
            vec!["set-mute", "@DEFAULT_AUDIO_SOURCE@", "1"]
        );
        assert_eq!(
            AudioCommand::SetMute {
                target: AudioTarget::Sink,
                muted: false,
            }
            .args(),
            vec!["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]
        );

        assert_eq!(RadioCommand::Wifi(true).program(), "nmcli");
        assert_eq!(RadioCommand::Wifi(true).args(), &["radio", "wifi", "on"]);
        assert_eq!(RadioCommand::Wifi(false).args(), &["radio", "wifi", "off"]);
        assert_eq!(RadioCommand::Bluetooth(true).program(), "bluetoothctl");
        assert_eq!(RadioCommand::Bluetooth(true).args(), &["power", "on"]);
        assert_eq!(RadioCommand::Bluetooth(false).args(), &["power", "off"]);

        assert_eq!(SystemPowerAction::Lock.program(), "loginctl");
        assert_eq!(SystemPowerAction::Lock.args(), &["lock-session"]);
        assert_eq!(SystemPowerAction::Suspend.program(), "systemctl");
        assert_eq!(SystemPowerAction::Suspend.args(), &["suspend"]);
        assert_eq!(SystemPowerAction::PowerOff.program(), "systemctl");
        assert_eq!(
            SystemPowerAction::PowerOff.args(),
            &["poweroff", "--no-wall"]
        );
    }

    #[test]
    fn collect_status_reads_mic_and_wifi_radio_state() {
        let fixture = FixtureDir::new();
        let runner = |program: &str, args: &[&str]| -> Option<String> {
            match (program, args) {
                ("wpctl", ["get-volume", "@DEFAULT_AUDIO_SOURCE@"]) => {
                    Some("Volume: 0.35 [MUTED]".to_owned())
                }
                ("nmcli", ["radio", "wifi"]) => Some("disabled".to_owned()),
                _ => None,
            }
        };
        let snapshot = collect_status_with_battery_root(&runner, &fixture.path);
        assert_eq!(
            snapshot.mic,
            Some(AudioStatus {
                volume_percent: 35,
                muted: true,
            })
        );
        assert_eq!(snapshot.wifi_enabled, Some(false));
    }

    #[test]
    fn service_stops_polling_on_drop() {
        let outputs = fake_outputs();
        let inner = fake_runner(&outputs);
        let calls = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&calls);
        let runner = Arc::new(move |program: &str, args: &[&str]| {
            counted.fetch_add(1, Ordering::Relaxed);
            inner(program, args)
        });

        let service = StatusService::start(Duration::from_millis(20), runner);
        assert!(wait_for_snapshot(&service).is_some());
        thread::sleep(Duration::from_millis(100));
        drop(service);
        thread::sleep(Duration::from_millis(100));
        let after_drop = calls.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(calls.load(Ordering::Relaxed), after_drop);
    }

    #[test]
    fn wheel_accumulates_fractional_steps_and_clamps_targets() {
        let mut acc = MediaWheelAccumulator::new();
        assert_eq!(acc.push_volume(0.4), 0);
        assert_eq!(acc.push_volume(0.4), 0);
        assert_eq!(acc.push_volume(0.4), 1);
        assert!((acc.remainder(MediaWheelRegion::Volume) - 0.2).abs() < 1e-4);
        assert_eq!(acc.push_seek(-0.6), 0);
        assert_eq!(acc.push_seek(-0.6), -1);
        assert_eq!(acc.push(MediaWheelRegion::Volume, f32::NAN), 0);

        assert_eq!(wheel_volume_target(50, 2), 60);
        assert_eq!(wheel_volume_target(98, 3), 100);
        assert_eq!(wheel_volume_target(4, -2), 0);
        assert_eq!(wheel_seek_target(10_000, Some(120_000), 1), 15_000);
        assert_eq!(wheel_seek_target(3_000, Some(120_000), -2), 0);
        assert_eq!(wheel_seek_target(118_000, Some(120_000), 3), 120_000);
        assert_eq!(wheel_seek_target(10_000, None, 1), 15_000);

        assert_eq!(
            WheelCommand::PlayerVolume(42).program(),
            "playerctl"
        );
        assert_eq!(
            WheelCommand::PlayerVolume(42).args(),
            vec!["volume", "0.42"]
        );
        assert_eq!(
            WheelCommand::PlayerSeekMs(12_345).args(),
            vec!["position", "12.345"]
        );
        assert_eq!(
            WheelCommand::SinkVolume(150).args(),
            vec!["set-volume", "@DEFAULT_AUDIO_SINK@", "1.00"]
        );
        assert_eq!(WheelCommand::SinkVolume(50).program(), "wpctl");
        let mut stream_acc = MediaWheelAccumulator::new();
        assert_eq!(wheel_volume_step(&mut stream_acc, 0.5, 50), None);
        assert_eq!(
            wheel_volume_step(&mut stream_acc, 0.5, 50),
            Some(WheelCommand::PlayerVolume(55))
        );
        assert_eq!(
            wheel_seek_step(&mut stream_acc, 1.0, 10_000, Some(60_000)),
            Some((15_000, WheelCommand::PlayerSeekMs(15_000)))
        );
        acc.clear();
        assert_eq!(acc.remainder(MediaWheelRegion::Seek), 0.0);
    }

    #[test]
    fn player_list_selection_and_switcher_mirror_lucid() {
        let names = parse_playerctl_players(
            "spotify\nfirefox.instance123\nplayerctld\nspotify\n\n",
        );
        assert_eq!(names, vec!["spotify", "firefox.instance123"]);

        let summaries = parse_player_summaries(
            "spotify\tSpotify\tPlaying\tSong\tArtist\nfirefox.instance123\tFirefox\tPaused\tVideo\tChannel\n",
        );
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].status, Some(PlaybackState::Playing));
        assert_eq!(summaries[0].name, "Spotify");
        assert_eq!(summaries[1].instance, "firefox.instance123");

        let short = parse_player_summaries("mpv\tPaused\tClip\tChannel");
        assert_eq!(short[0].name, "mpv");
        assert_eq!(short[0].status, Some(PlaybackState::Paused));

        let mut switcher = PlayerSwitcher::new();
        switcher.update(summaries.clone());
        assert_eq!(switcher.active_instance(), Some("spotify"));
        assert_eq!(switcher.cycle().as_deref(), Some("firefox.instance123"));
        assert!(switcher.select("Spotify"));
        assert_eq!(switcher.active_instance(), Some("spotify"));
        assert!(!switcher.select("missing"));
        assert_eq!(
            switcher.cycle_request(-1).as_deref(),
            Some("firefox.instance123")
        );

        let paused = vec![PlayerSummary {
            instance: "firefox".to_owned(),
            name: "Firefox".to_owned(),
            status: Some(PlaybackState::Paused),
            ..PlayerSummary::default()
        }];
        assert_eq!(select_active_player(&paused, None), Some(0));
        let spotify = vec![
            PlayerSummary {
                instance: "vlc".to_owned(),
                name: "VLC".to_owned(),
                ..PlayerSummary::default()
            },
            PlayerSummary {
                instance: "spotify".to_owned(),
                name: "Spotify".to_owned(),
                ..PlayerSummary::default()
            },
        ];
        assert_eq!(select_active_player(&spotify, None), Some(1));
        assert_eq!(select_active_player(&spotify, Some("vlc")), Some(0));
        assert_eq!(select_active_player(&[], None), None);

        let collected = collect_players(&|program: &str, args: &[&str]| {
            if program == "playerctl" && args.contains(&"-l") {
                Some("mpv\nvlc\nplayerctld\n".to_owned())
            } else {
                None
            }
        });
        assert_eq!(
            collected
                .iter()
                .map(|player| player.instance.as_str())
                .collect::<Vec<_>>(),
            vec!["mpv", "vlc"]
        );
    }

    #[test]
    fn pinned_player_selection_updates_media_snapshot() {
        let outputs = fake_outputs();
        let service =
            StatusService::start(Duration::from_secs(60), Arc::new(fake_runner(&outputs)));
        assert!(wait_for_snapshot(&service).unwrap().media.is_none());
        outputs.lock().unwrap().insert(
            format!("playerctl --player=spotify metadata --format {PLAYERCTL_METADATA_FORMAT}"),
            Some("Playing\tSpotify\tPinned song\tArtist".into()),
        );
        assert!(service.select_player(Some("spotify")));
        let snapshot = wait_for_snapshot(&service).expect("pinned snapshot");
        assert_eq!(snapshot.media.unwrap().title, "Pinned song");
        assert!(!service.select_player(Some("bad; rm")));
        assert!(service.select_player(None));
    }

    #[test]
    fn queue_model_parses_playerctl_and_mpris_metadata() {
        let entries = parse_queue_output(
            "First\tArtist\tart=file:///tmp/a.jpg\tlen=180000000\nSecond\t\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "First");
        assert_eq!(entries[0].artist, "Artist");
        assert_eq!(entries[0].art_url.as_deref(), Some("file:///tmp/a.jpg"));
        assert_eq!(entries[0].length_ms, Some(180_000));
        assert_eq!(entries[1].artist, "");

        let mut map = HashMap::new();
        map.insert(
            "xesam:title".to_owned(),
            zbus::zvariant::OwnedValue::try_from(zbus::zvariant::Value::from("Queued"))
                .unwrap(),
        );
        map.insert(
            "xesam:artist".to_owned(),
            zbus::zvariant::OwnedValue::try_from(zbus::zvariant::Value::from(vec![
                "A".to_owned(),
                "B".to_owned(),
            ]))
            .unwrap(),
        );
        map.insert("mpris:length".to_owned(), 42_000_000i64.into());
        let mpris = queue_from_mpris_metadata(&[map]);
        assert_eq!(mpris.len(), 1);
        assert_eq!(mpris[0].title, "Queued");
        assert_eq!(mpris[0].artist, "A, B");
        assert_eq!(mpris[0].length_ms, Some(42_000));

        let mut model = QueueModel::default();
        model.set_entries(entries);
        assert_eq!(model.len(), 2);
        assert_eq!(model.current, None);
        model.sync_current("first", "artist");
        assert_eq!(model.current, Some(0));
        model.sync_current("missing", "");
        assert_eq!(model.current, None);
        assert!(query_mpris_queue("bad instance!").is_empty());
    }

    #[test]
    fn lrc_parser_handles_enhanced_words_multiple_stamps_and_offset() {
        let source = "\
[ar:Tester]
[offset:500]
[00:01.00]<00:01.00>Hello <00:01.50>world
[00:03.20][00:05.20]Again
";
        let lyrics = parse_lrc(source);
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);
        assert_eq!(lyrics.lines[0].start_ms, 1_500);
        assert_eq!(lyrics.lines[0].end_ms, 3_700);
        assert_eq!(lyrics.lines[0].text, "Hello world");
        assert_eq!(lyrics.lines[0].words.len(), 2);
        assert_eq!(lyrics.lines[0].words[0].start_ms, 1_500);
        assert_eq!(lyrics.lines[0].words[1].start_ms, 2_000);
        assert_eq!(lyrics.lines[0].words[1].end_ms, 3_700);
        assert_eq!(lyrics.lines[1].start_ms, 3_700);
        assert_eq!(lyrics.lines[2].start_ms, 5_700);
        assert!(lyrics.lines[2].end_ms > lyrics.lines[2].start_ms);
        assert_eq!(lyrics.line_index_at(1_000), None);
        assert_eq!(lyrics.line_index_at(1_500), Some(0));
        assert_eq!(lyrics.line_index_at(3_700), Some(1));
        assert_eq!(lyrics.line_index_at(10_000), Some(2));

        let mut state = LyricsState::new(lyrics);
        assert_eq!(state.current_index, None);
        assert!(state.update(1_600));
        assert_eq!(state.current_index, Some(0));
        assert!((state.line_progress() - 0.045_45).abs() < 1e-3);
        assert!((state.word_progress(0) - 0.2).abs() < 1e-3);
        assert!(state.update(3_800));
        assert_eq!(state.current_index, Some(1));
        assert_eq!(lyrics_scroll_start(10, Some(4), 5, 1), 3);
        assert_eq!(lyrics_scroll_start(10, Some(9), 5, 1), 5);
        assert_eq!(state.scroll_start(1, 1), 1);

        let plain = parse_lrc("Line one\nLine two\n");
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 2);
        assert_eq!(plain.line_index_at(0), None);
    }

    #[test]
    fn embedded_id3_and_sidecar_lyrics_load_bounded() {
        let text = "[00:01.00]Embedded line\n[00:03.00]Second\n";
        let mut payload = vec![3u8];
        payload.extend_from_slice(b"eng");
        payload.push(0);
        payload.extend_from_slice(text.as_bytes());
        let mut frame = b"USLT".to_vec();
        frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        frame.extend_from_slice(&[0u8, 0u8]);
        frame.extend_from_slice(&payload);
        let mut tag = b"ID3".to_vec();
        tag.extend_from_slice(&[3u8, 0, 0]);
        let size = frame.len();
        tag.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        tag.extend_from_slice(&frame);
        let extracted = extract_embedded_lyrics(&tag).expect("embedded lyrics");
        assert!(extracted.contains("Embedded line"));
        let parsed = parse_lrc(&extracted);
        assert_eq!(parsed.lines.len(), 2);
        let flac = b"\x0b\x00\x00\x00LYRICS=[00:01.00]Vorbis line\n\x00rest";
        let embedded_vorbis = extract_embedded_lyrics(flac).expect("vorbis lyrics");
        assert_eq!(parse_lrc(&embedded_vorbis).lines[0].text, "Vorbis line");

        let fixture = FixtureDir::new();
        let audio = fixture.path.join("song.audio");
        fs::write(&audio, b"not really audio").unwrap();
        fs::write(fixture.path.join("song.lrc"), "[00:02.00]Sidecar\n").unwrap();
        let loaded = load_lyrics(&audio).expect("sidecar lyrics");
        assert_eq!(loaded.lines[0].text, "Sidecar");
        assert!(loaded.source.is_some());
        let embedded_file = fixture.path.join("embedded.mp3");
        fs::write(&embedded_file, &tag).unwrap();
        let loaded = load_lyrics(&embedded_file).expect("embedded lyrics load");
        assert_eq!(loaded.lines[0].text, "Embedded line");
    }

    #[test]
    fn visualizer_parsers_smoothing_and_config_are_bounded() {
        let parsed = parse_cava_frame("0 50 100 200 nope");
        assert_eq!(parsed, vec![0.0, 0.5, 1.0, 1.0, 0.0]);
        assert!(parse_cava_frame("").is_empty());
        let smoothed = smooth_visualizer_levels(&[0.8, 0.2], &[0.2, 0.6]);
        assert!((smoothed[0] - (0.8 * 0.78 + 0.2 * 0.22)).abs() < 1e-4);
        assert!((smoothed[1] - 0.6).abs() < 1e-4);

        let config = cava_config_text(48);
        assert!(config.contains("bars = 48"));
        assert!(config.contains("data_format = ascii"));
        assert!(config.contains("bar_delimiter = 32"));

        assert_eq!(
            parse_default_sink("Server Name: pipewire\nDefault Sink: alsa_output.pci-0000_00_1f.3.analog-stereo\n"),
            Some("alsa_output.pci-0000_00_1f.3.analog-stereo".to_owned())
        );
        assert_eq!(parse_default_sink("Default Sink: "), None);

        let silence = compute_pcm_bands(&vec![0i16; 1024], 22_050, 16);
        assert_eq!(silence.len(), 16);
        assert!(silence.iter().all(|value| *value < 0.05));
        let sine: Vec<i16> = (0..1024)
            .map(|index| {
                let phase =
                    2.0 * std::f64::consts::PI * 440.0 * index as f64 / 22_050.0;
                (phase.sin() * 30_000.0) as i16
            })
            .collect();
        let bands = compute_pcm_bands(&sine, 22_050, 32);
        assert_eq!(bands.len(), 32);
        assert!(bands.iter().any(|value| *value > 0.2));
        assert!(bands.iter().all(|value| (0.0..=1.0).contains(value)));

        let visualizer = SharedVisualizer::new(8);
        assert_eq!(visualizer.bands(), 8);
        assert!(!visualizer.is_active());
        assert_eq!(visualizer.snapshot().levels.len(), 8);
        visualizer.set_active(false);
        visualizer.stop();
        assert!(!visualizer.is_running());
        assert!(shared_visualizer().bands() >= VISUALIZER_MIN_BANDS);
    }
}
