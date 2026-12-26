// SPDX-License-Identifier: MPL-2.0
//! Non-blocking MPRIS capability, shuffle, loop and volume worker for the media dialog.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use systematics::media::{
    select_active_player, LoopStatus, MediaControls, MprisClient, PlayerSummary,
};

const POLL_INTERVAL: Duration = Duration::from_millis(400);

#[derive(Clone, Debug)]
pub enum MediaControlCommand {
    SetTarget {
        pinned: Option<String>,
        fallback_name: Option<String>,
    },
    SetShuffle(bool),
    SetLoop(LoopStatus),
    SetVolume(f64),
    PlayPause,
    Previous,
    Next,
    SeekMs(u64),
    Raise,
    Refresh,
    Stop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaControlsSnapshot {
    pub instance: Option<String>,
    pub players: Vec<PlayerSummary>,
    pub controls: MediaControls,
}

pub struct MediaControlsWorker {
    tx: Sender<MediaControlCommand>,
    rx: Receiver<MediaControlsSnapshot>,
    thread: Option<JoinHandle<()>>,
}

impl MediaControlsWorker {
    pub fn spawn(pinned: Option<String>, fallback_name: Option<String>) -> Self {
        let (tx, req_rx) = mpsc::channel();
        let (snap_tx, rx) = mpsc::channel();
        let thread = atomical::spawn_named("bwliss-mpris-controls".to_owned(), move || worker_loop(pinned, fallback_name, req_rx, snap_tx))
            .ok();
        Self { tx, rx, thread }
    }

    pub fn send(&self, command: MediaControlCommand) -> bool {
        self.tx.send(command).is_ok()
    }

    pub fn try_recv(&self) -> Option<MediaControlsSnapshot> {
        let mut latest = None;
        while let Ok(snapshot) = self.rx.try_recv() {
            latest = Some(snapshot);
        }
        latest
    }
}

impl Drop for MediaControlsWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(MediaControlCommand::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn resolve_target(
    client: &MprisClient,
    pinned: Option<&str>,
    fallback_name: Option<&str>,
) -> (Option<String>, Vec<PlayerSummary>) {
    let players = client
        .players()
        .map(|list| {
            list.into_iter()
                .filter(|player| !player.instance.to_ascii_lowercase().contains("playerctld"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if players.is_empty() {
        return (None, players);
    }
    if let Some(index) = select_active_player(&players, pinned) {
        if pinned.is_some() {
            return (Some(players[index].instance.clone()), players);
        }
        if let Some(fallback) = fallback_name.map(str::trim).filter(|name| !name.is_empty()) {
            if let Some(matched) = players.iter().find(|player| {
                player.name.eq_ignore_ascii_case(fallback)
                    || player.instance.eq_ignore_ascii_case(fallback)
            }) {
                return (Some(matched.instance.clone()), players);
            }
        }
        return (Some(players[index].instance.clone()), players);
    }
    (None, players)
}

fn read_snapshot(
    client: &MprisClient,
    pinned: Option<&str>,
    fallback_name: Option<&str>,
) -> MediaControlsSnapshot {
    let (instance, players) = resolve_target(client, pinned, fallback_name);
    let controls = instance
        .as_deref()
        .and_then(|name| client.controls(name).ok())
        .unwrap_or_default();
    MediaControlsSnapshot {
        instance,
        players,
        controls,
    }
}

fn worker_loop(
    mut pinned: Option<String>,
    mut fallback_name: Option<String>,
    rx: Receiver<MediaControlCommand>,
    tx: Sender<MediaControlsSnapshot>,
) {
    let mut client = MprisClient::session().ok();
    let mut last_snapshot: Option<MediaControlsSnapshot> = None;

    let mut push_snapshot =
        |client: &MprisClient, pinned: Option<&str>, fallback: Option<&str>, force: bool| {
            let snapshot = read_snapshot(client, pinned, fallback);
            if force || last_snapshot.as_ref() != Some(&snapshot) {
                last_snapshot = Some(snapshot.clone());
                let _ = tx.send(snapshot);
            }
        };

    if let Some(ref c) = client {
        push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
    }

    loop {
        let cmd = match rx.recv_timeout(POLL_INTERVAL) {
            Ok(cmd) => cmd,
            Err(RecvTimeoutError::Timeout) => {
                if client.is_none() {
                    client = MprisClient::session().ok();
                }
                if let Some(ref c) = client {
                    push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), false);
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };

        if matches!(cmd, MediaControlCommand::Stop) {
            break;
        }
        if client.is_none() {
            client = MprisClient::session().ok();
        }
        let Some(ref c) = client else {
            continue;
        };

        match cmd {
            MediaControlCommand::SetTarget {
                pinned: next_pinned,
                fallback_name: next_fallback,
            } => {
                pinned = next_pinned;
                fallback_name = next_fallback;
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::Refresh => {
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::SetShuffle(enabled) => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.set_shuffle(instance, enabled) {
                        atomical::log_error!("Bwliss: media shuffle failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::SetLoop(status) => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.set_loop_status(instance, status) {
                        atomical::log_error!("Bwliss: media loop failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::SetVolume(volume) => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.set_volume(instance, volume.clamp(0.0, 1.0)) {
                        atomical::log_error!("Bwliss: media volume failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::PlayPause => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.play_pause(instance) {
                        atomical::log_error!("Bwliss: media play/pause failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::Previous => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.previous(instance) {
                        atomical::log_error!("Bwliss: media previous failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::Next => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.next(instance) {
                        atomical::log_error!("Bwliss: media next failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::SeekMs(ms) => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.seek(instance, ms) {
                        atomical::log_error!("Bwliss: media seek failed on {instance}: {err}");
                    }
                }
                push_snapshot(c, pinned.as_deref(), fallback_name.as_deref(), true);
            }
            MediaControlCommand::Raise => {
                if let (Some(ref instance), _) =
                    resolve_target(c, pinned.as_deref(), fallback_name.as_deref())
                {
                    if let Err(err) = c.raise(instance) {
                        atomical::log_error!("Bwliss: media raise failed on {instance}: {err}");
                    }
                }
            }
            MediaControlCommand::Stop => break,
        }
    }
}
