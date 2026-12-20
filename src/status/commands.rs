// SPDX-License-Identifier: LicenseRef-Unknown
//! Command runners and allowlisted media, audio, radio and power actions.

use super::*;

/// Runs one external command and returns its stdout, or `None` on any failure.
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> Option<String>;
}

impl<F> CommandRunner for F
where
    F: Fn(&str, &[&str]) -> Option<String> + Send + Sync,
{
    fn run(&self, program: &str, args: &[&str]) -> Option<String> {
        self(program, args)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessRunner;

impl CommandRunner for ProcessRunner {
    fn run(&self, program: &str, args: &[&str]) -> Option<String> {
        run_process(program, args)
    }
}

/// Best-effort Linux parent-death signal so children do not outlive the shell
/// when systemd stops it with `KillMode=process` (no SIGTERM to the cgroup).
#[cfg(target_os = "linux")]
pub fn apply_pdeathsig(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let parent_pid = std::process::id() as i32;
    // SAFETY: only async-signal-safe libc calls (prctl/getppid/_exit) run in
    // the forked child before exec.
    unsafe {
        command.pre_exec(move || {
            extern "C" {
                fn prctl(option: i32, ...) -> i32;
                fn getppid() -> i32;
                fn _exit(code: i32) -> !;
            }
            const PR_SET_PDEATHSIG: i32 = 1;
            const SIGTERM: i32 = 15;
            if prctl(PR_SET_PDEATHSIG, SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            if getppid() != parent_pid {
                _exit(0);
            }
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply_pdeathsig(_command: &mut Command) {}

#[cfg(unix)]
pub fn signal_process(pid: u32, signal: i32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    unsafe {
        let _ = kill(pid as i32, signal);
    }
}

#[cfg(not(unix))]
pub fn signal_process(_pid: u32, _signal: i32) {}

/// Politely asks a child to exit, then reaps it (and escalates to SIGKILL).
pub fn terminate_child(child: &mut Child) {
    #[cfg(unix)]
    signal_process(child.id(), 15);
    let deadline = Instant::now() + Duration::from_millis(300);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn run_process(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    apply_pdeathsig(&mut command);
    let mut child = command.spawn().ok()?;

    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let reader = thread::spawn(move || read_bounded(stdout, MAX_COMMAND_OUTPUT));
    let completed = wait_with_timeout(&mut child, Instant::now() + COMMAND_TIMEOUT);
    let bytes = reader.join().ok()??;
    if !completed {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub fn read_bounded<R: Read>(reader: R, limit: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let read = reader.take(limit as u64 + 1).read_to_end(&mut buf).ok()?;
    if read > limit {
        return None;
    }
    Some(buf)
}

pub fn wait_with_timeout(child: &mut Child, deadline: Instant) -> bool {
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => thread::sleep(COMMAND_WAIT_SLICE),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
/// Allowed `playerctl` media actions. Commands are matched against this
/// closed list so no caller-provided text can reach the process arguments.
pub fn media_command_args(command: &str) -> Option<&'static [&'static str]> {
    match command {
        "play-pause" => Some(&["play-pause"]),
        "play" => Some(&["play"]),
        "pause" => Some(&["pause"]),
        "next" => Some(&["next"]),
        "previous" => Some(&["previous"]),
        _ => None,
    }
}

/// Asks the active media player to toggle playback without waiting for it.
pub fn media_play_pause() -> bool {
    send_media_command("play-pause")
}

/// Closed audio targets accepted by the control centre's `wpctl` helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioTarget {
    Sink,
    Source,
}

impl AudioTarget {
    pub const fn node(self) -> &'static str {
        match self {
            Self::Sink => "@DEFAULT_AUDIO_SINK@",
            Self::Source => "@DEFAULT_AUDIO_SOURCE@",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sink => "output",
            Self::Source => "microphone",
        }
    }
}

/// Allowlisted `wpctl` audio mutation; no caller-provided text reaches argv.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCommand {
    SetVolume { target: AudioTarget, percent: u8 },
    SetMute { target: AudioTarget, muted: bool },
}

impl AudioCommand {
    pub const fn program(self) -> &'static str {
        "wpctl"
    }

    pub fn args(self) -> Vec<String> {
        match self {
            Self::SetVolume { target, percent } => {
                let percent = percent.min(100);
                vec![
                    "set-volume".to_owned(),
                    target.node().to_owned(),
                    format!("{:.2}", f32::from(percent) / 100.0),
                ]
            }
            Self::SetMute { target, muted } => vec![
                "set-mute".to_owned(),
                target.node().to_owned(),
                if muted { "1" } else { "0" }.to_owned(),
            ],
        }
    }
}

/// Allowlisted radio power toggle (`nmcli radio wifi`, `bluetoothctl power`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioCommand {
    Wifi(bool),
    Bluetooth(bool),
}

impl RadioCommand {
    pub const fn program(self) -> &'static str {
        match self {
            Self::Wifi(_) => "nmcli",
            Self::Bluetooth(_) => "bluetoothctl",
        }
    }

    pub const fn args(self) -> &'static [&'static str] {
        match self {
            Self::Wifi(true) => &["radio", "wifi", "on"],
            Self::Wifi(false) => &["radio", "wifi", "off"],
            Self::Bluetooth(true) => &["power", "on"],
            Self::Bluetooth(false) => &["power", "off"],
        }
    }
}

/// Session power actions reachable from the control centre's quick links.
/// Only these fixed program/argument pairs can be spawned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemPowerAction {
    Lock,
    Suspend,
    PowerOff,
}

impl SystemPowerAction {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::PowerOff => "poweroff",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Suspend => "Suspend",
            Self::PowerOff => "Power off",
        }
    }

    pub const fn program(self) -> &'static str {
        match self {
            Self::Lock => "loginctl",
            Self::Suspend | Self::PowerOff => "systemctl",
        }
    }

    pub const fn args(self) -> &'static [&'static str] {
        match self {
            Self::Lock => &["lock-session"],
            Self::Suspend => &["suspend"],
            Self::PowerOff => &["poweroff", "--no-wall"],
        }
    }
}

pub fn spawn_detached(program: &str, args: &[&str]) -> bool {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_pdeathsig(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return false,
    };
    let _ = thread::Builder::new()
        .name("bwliss-command".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    true
}

/// Spawns `playerctl <command>` detached with null stdio and reaps it on a
/// short-lived helper thread so a click never leaves a zombie or blocks the UI.
pub fn send_media_command(command: &str) -> bool {
    let Some(args) = media_command_args(command) else {
        return false;
    };
    spawn_detached("playerctl", args)
}

/// Like [`send_media_command`], but aimed at one player's instance
/// (`playerctl --player=<instance> <command>`), so transport follows the
/// player the user switched to instead of playerctl's default.
pub fn send_media_command_for(player: &str, command: &str) -> bool {
    let Some(args) = media_command_args(command) else {
        return false;
    };
    let Some(instance) = sanitize_player_instance(player) else {
        return send_media_command(command);
    };
    let player_arg = format!("--player={instance}");
    let mut full: Vec<&str> = vec![&player_arg];
    full.extend_from_slice(args);
    spawn_detached("playerctl", &full)
}

/// Asks one specific player to toggle playback.
pub fn media_play_pause_for(player: &str) -> bool {
    send_media_command_for(player, "play-pause")
}
/// Applies an allowlisted `wpctl` volume/mute change without blocking the UI.
pub fn send_audio_command(command: AudioCommand) -> bool {
    let args = command.args();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    spawn_detached(command.program(), &refs)
}

/// Applies an allowlisted Wi-Fi or Bluetooth radio toggle.
pub fn send_radio_command(command: RadioCommand) -> bool {
    spawn_detached(command.program(), command.args())
}

/// Runs an allowlisted session power action.
pub fn send_system_power_action(action: SystemPowerAction) -> bool {
    spawn_detached(action.program(), action.args())
}
