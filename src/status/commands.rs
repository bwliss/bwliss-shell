// SPDX-License-Identifier: LicenseRef-Unknown
//! Command runners and allowlisted audio, radio and power actions.

use super::*;

pub use systematics::media::{
    media_command_args, media_play_pause, media_play_pause_for, send_media_command,
    send_media_command_for,
};
pub use systematics::runner::{apply_pdeathsig, signal_process, spawn_detached, terminate_child};

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessRunner;

impl CommandRunner for ProcessRunner {
    fn run(&self, program: &str, args: &[&str]) -> Option<String> {
        run_process(program, args)
    }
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
