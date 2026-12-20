// SPDX-License-Identifier: LicenseRef-Unknown
//! Bounded background command helpers for Control Centre panels.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::{
    AudioVolumeTarget, ControlCentreCommand, NightLightSchedule, PowerActionKind, PowerProfile,
};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(6);
const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_CAPTURE_BYTES: u64 = 64 * 1024;

const NIGHTLIGHT_SCRIPT: &str = r#"M="${XDG_RUNTIME_DIR:-/tmp}/bwliss-nightlight"
if [ "$1" = identity ]; then
  [ -f "$M" ] || exit 0
  pkill -x hyprsunset 2>/dev/null
  rm -f "$M"
  exit 0
fi
command -v hyprsunset >/dev/null 2>&1 || exit 127
if pgrep -x hyprsunset >/dev/null; then
  pkill -x hyprsunset
  sleep 0.2
fi
setsid -f hyprsunset "$@" >/dev/null 2>&1
for i in 1 2 3 4 5 6 7 8 9 10; do
  sleep 0.2
  pgrep -x hyprsunset >/dev/null && { touch "$M"; exit 0; }
done
exit 1"#;

impl ControlCentreCommand {
    /// Returns an allowlisted argv for the command, or `None` when the action
    /// is model-only (for example the night-light schedule, which is stored).
    pub fn argv(&self) -> Option<Vec<String>> {
        let own = |parts: &[&str]| -> Vec<String> {
            parts.iter().map(|s| (*s).to_owned()).collect()
        };
        let argv = match self {
            Self::WifiRadio(true) => own(&["nmcli", "radio", "wifi", "on"]),
            Self::WifiRadio(false) => own(&["nmcli", "radio", "wifi", "off"]),
            Self::BluetoothPowered(true) => own(&["bluetoothctl", "power", "on"]),
            Self::BluetoothPowered(false) => own(&["bluetoothctl", "power", "off"]),
            Self::WifiScan => own(&["nmcli", "device", "wifi", "rescan"]),
            Self::WifiConnect {
                ssid,
                password,
                hidden,
            } => {
                let mut argv = own(&["nmcli", "device", "wifi", "connect"]);
                argv.push(ssid.clone());
                if let Some(password) = password {
                    if !password.is_empty() {
                        argv.push("password".to_owned());
                        argv.push(password.clone());
                    }
                }
                if *hidden {
                    argv.push("hidden".to_owned());
                    argv.push("yes".to_owned());
                }
                argv
            }
            Self::WifiDisconnect { ssid } => {
                let mut argv = own(&["nmcli", "connection", "down", "id"]);
                argv.push(ssid.clone());
                argv
            }
            Self::WifiForget { ssid } => {
                let mut argv = own(&["nmcli", "connection", "delete", "id"]);
                argv.push(ssid.clone());
                argv
            }
            Self::WifiSetAutoconnect { ssid, enabled } => {
                let mut argv = own(&["nmcli", "connection", "modify", "id"]);
                argv.push(ssid.clone());
                argv.push("connection.autoconnect".to_owned());
                argv.push(if *enabled { "yes" } else { "no" }.to_owned());
                argv
            }
            Self::BluetoothScan(true) => own(&["bluetoothctl", "--timeout", "5", "scan", "on"]),
            Self::BluetoothScan(false) => own(&["bluetoothctl", "scan", "off"]),
            Self::BluetoothPair { address } => {
                let mut argv = own(&["bluetoothctl", "pair"]);
                argv.push(address.clone());
                argv
            }
            Self::BluetoothConnect { address } => {
                let mut argv = own(&["bluetoothctl", "connect"]);
                argv.push(address.clone());
                argv
            }
            Self::BluetoothDisconnect { address } => {
                let mut argv = own(&["bluetoothctl", "disconnect"]);
                argv.push(address.clone());
                argv
            }
            Self::BluetoothForget { address } => {
                let mut argv = own(&["bluetoothctl", "remove"]);
                argv.push(address.clone());
                argv
            }
            Self::AudioSetDefaultSink { id, name } => {
                if !name.trim().is_empty() {
                    let mut argv = own(&["pactl", "set-default-sink"]);
                    argv.push(name.clone());
                    argv
                } else {
                    let mut argv = own(&["wpctl", "set-default"]);
                    argv.push(id.clone());
                    argv
                }
            }
            Self::VolumeSet { target, percent } => {
                let mut argv = own(&["wpctl", "set-volume"]);
                argv.push(target.node().to_owned());
                argv.push(format!("{:.2}", f32::from((*percent).min(100)) / 100.0));
                argv
            }
            Self::VolumeMute { target, muted } => {
                let mut argv = own(&["wpctl", "set-mute"]);
                argv.push(target.node().to_owned());
                argv.push(if *muted { "1" } else { "0" }.to_owned());
                argv
            }
            Self::PowerAction(action) => match action {
                PowerActionKind::Lock => own(&["loginctl", "lock-session"]),
                PowerActionKind::Suspend => own(&["systemctl", "suspend"]),
                PowerActionKind::Logout => own(&[
                    "sh",
                    "-c",
                    "uwsm stop 2>/dev/null || loginctl terminate-session \"$XDG_SESSION_ID\"",
                ]),
                PowerActionKind::Reboot => own(&["systemctl", "reboot", "--no-wall"]),
                PowerActionKind::Shutdown => own(&["systemctl", "poweroff", "--no-wall"]),
            },
            Self::SetPowerProfile(profile) => {
                let mut argv = own(&["powerprofilesctl", "set"]);
                argv.push(profile.daemon_name().to_owned());
                argv
            }
            Self::SetBrightness(percent) => {
                let mut argv = own(&["brightnessctl", "set"]);
                argv.push(format!("{}%", (*percent).min(100)));
                argv
            }
            Self::SetNightLight {
                active,
                temperature_k,
            } => {
                let mut argv = vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    NIGHTLIGHT_SCRIPT.to_owned(),
                    "sh".to_owned(),
                ];
                if *active {
                    let kelvin = (*temperature_k).clamp(1000, 6500);
                    argv.push("temperature".to_owned());
                    argv.push(kelvin.to_string());
                } else {
                    argv.push("identity".to_owned());
                }
                argv
            }
            Self::SetNightLightSchedule(_schedule) => return None,
            Self::SetAirplane(_) => return None,
            Self::RunCustomTile { command } => {
                if command.trim().is_empty() {
                    return None;
                }
                vec!["sh".to_owned(), "-c".to_owned(), command.clone()]
            }
        };
        Some(argv)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlCentreQuery {
    WifiList,
    WifiKnown,
    BluetoothPaired,
    BluetoothDevices,
    AudioSinks,
    AudioDefaultSink,
    AudioStreams,
    PowerProfile,
}

impl ControlCentreQuery {
    pub fn argv(self) -> Vec<String> {
        match self {
            Self::WifiList => vec![
                "nmcli".to_owned(),
                "-t".to_owned(),
                "-f".to_owned(),
                "IN-USE,SSID,SIGNAL,SECURITY".to_owned(),
                "device".to_owned(),
                "wifi".to_owned(),
                "list".to_owned(),
            ],
            Self::WifiKnown => vec![
                "nmcli".to_owned(),
                "-t".to_owned(),
                "-f".to_owned(),
                "NAME".to_owned(),
                "connection".to_owned(),
                "show".to_owned(),
            ],
            Self::BluetoothPaired => vec![
                "bluetoothctl".to_owned(),
                "devices".to_owned(),
                "Paired".to_owned(),
            ],
            Self::BluetoothDevices => vec![
                "bluetoothctl".to_owned(),
                "devices".to_owned(),
            ],
            Self::AudioSinks => vec![
                "pactl".to_owned(),
                "list".to_owned(),
                "short".to_owned(),
                "sinks".to_owned(),
            ],
            Self::AudioDefaultSink => vec![
                "pactl".to_owned(),
                "get-default-sink".to_owned(),
            ],
            Self::AudioStreams => vec![
                "pactl".to_owned(),
                "list".to_owned(),
                "short".to_owned(),
                "sink-inputs".to_owned(),
            ],
            Self::PowerProfile => {
                vec!["powerprofilesctl".to_owned(), "list".to_owned()]
            }
        }
    }
}

/// Spawns a Control Centre command detached; a helper thread waits with a
/// hard timeout and kills the child so the UI never blocks and nothing leaks.
/// Returns false if the program is missing or the command is model-only.
pub fn spawn_control_centre_command(command: &ControlCentreCommand) -> bool {
    let Some(argv) = command.argv() else {
        return false;
    };
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let mut process = Command::new(program);
    process
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(_) => return false,
    };
    let timeout = match command {
        ControlCentreCommand::BluetoothScan(true) => Duration::from_secs(8),
        _ => COMMAND_TIMEOUT,
    };
    let spawned = thread::Builder::new()
        .name("bwliss-cc-command".to_owned())
        .spawn(move || {
            let deadline = Instant::now() + timeout;
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => break,
                }
            }
        });
    spawned.is_ok()
}

/// Runs a query with a hard timeout and bounded stdout capture. Intended for
/// a background thread; returns None when the tool is missing or fails.
pub fn run_control_centre_query(query: ControlCentreQuery) -> Option<String> {
    run_bounded_capture(&query.argv(), QUERY_TIMEOUT)
}

/// Runs an explicit argv with a hard timeout and bounded stdout capture.
pub fn run_bounded_capture(argv: &[String], timeout: Duration) -> Option<String> {
    let (program, args) = argv.split_first()?;
    let mut process = Command::new(program);
    process
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = process.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_CAPTURE_BYTES).read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    if status.is_some_and(|s| s.success()) || !bytes.is_empty() {
        Some(String::from_utf8_lossy(&bytes).to_string())
    } else {
        None
    }
}

/// Convenience description for a command, used in status/error messages.
pub fn describe_command(command: &ControlCentreCommand) -> &'static str {
    match command {
        ControlCentreCommand::WifiRadio(_) => "Wi-Fi radio",
        ControlCentreCommand::BluetoothPowered(_) => "Bluetooth power",
        ControlCentreCommand::WifiScan => "Wi-Fi scan",
        ControlCentreCommand::WifiConnect { .. } => "Wi-Fi connect",
        ControlCentreCommand::WifiDisconnect { .. } => "Wi-Fi disconnect",
        ControlCentreCommand::WifiForget { .. } => "Wi-Fi forget",
        ControlCentreCommand::WifiSetAutoconnect { .. } => "Wi-Fi auto-connect",
        ControlCentreCommand::BluetoothScan(_) => "Bluetooth scan",
        ControlCentreCommand::BluetoothPair { .. } => "Bluetooth pair",
        ControlCentreCommand::BluetoothConnect { .. } => "Bluetooth connect",
        ControlCentreCommand::BluetoothDisconnect { .. } => "Bluetooth disconnect",
        ControlCentreCommand::BluetoothForget { .. } => "Bluetooth forget",
        ControlCentreCommand::AudioSetDefaultSink { .. } => "audio output",
        ControlCentreCommand::VolumeSet { .. } => "volume",
        ControlCentreCommand::VolumeMute { .. } => "mute",
        ControlCentreCommand::PowerAction(_) => "power action",
        ControlCentreCommand::SetPowerProfile(_) => "power profile",
        ControlCentreCommand::SetBrightness(_) => "brightness",
        ControlCentreCommand::SetNightLight { .. } => "night light",
        ControlCentreCommand::SetNightLightSchedule(_) => "night light schedule",
        ControlCentreCommand::SetAirplane(_) => "airplane mode",
        ControlCentreCommand::RunCustomTile { .. } => "custom tile",
    }
}

#[allow(dead_code)]
fn _type_checks() {
    let _ = AudioVolumeTarget::MasterSink;
    let _ = NightLightSchedule::Off;
    let _ = PowerProfile::Balanced;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_centre::AudioVolumeTarget;

    #[test]
    fn command_argv_uses_expected_tools_without_shell_injection() {
        let cmd = ControlCentreCommand::WifiConnect {
            ssid: "Cafe; rm -rf /".to_owned(),
            password: Some("secret".to_owned()),
            hidden: false,
        };
        let argv = cmd.argv().unwrap();
        assert_eq!(argv[0], "nmcli");
        assert_eq!(argv[4], "Cafe; rm -rf /");
        assert_eq!(argv[5], "password");
        assert_eq!(argv[6], "secret");
        assert_eq!(
            ControlCentreCommand::BluetoothDisconnect {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            }
            .argv()
            .unwrap(),
            vec!["bluetoothctl", "disconnect", "AA:BB:CC:DD:EE:FF"]
        );
        assert_eq!(
            ControlCentreCommand::VolumeSet {
                target: AudioVolumeTarget::MasterSink,
                percent: 35
            }
            .argv()
            .unwrap(),
            vec!["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "0.35"]
        );
        assert_eq!(
            ControlCentreCommand::VolumeMute {
                target: AudioVolumeTarget::Stream("42".to_owned()),
                muted: true
            }
            .argv()
            .unwrap(),
            vec!["wpctl", "set-mute", "42", "1"]
        );
        assert_eq!(
            ControlCentreCommand::SetPowerProfile(PowerProfile::PowerSaver)
                .argv()
                .unwrap(),
            vec!["powerprofilesctl", "set", "power-saver"]
        );
        assert_eq!(
            ControlCentreCommand::SetBrightness(140).argv().unwrap(),
            vec!["brightnessctl", "set", "100%"]
        );
        assert!(ControlCentreCommand::SetNightLightSchedule(NightLightSchedule::Sun)
            .argv()
            .is_none());
        let night = ControlCentreCommand::SetNightLight {
            active: true,
            temperature_k: 4000,
        }
        .argv()
        .unwrap();
        assert_eq!(night[0], "sh");
        assert!(night.contains(&"4000".to_owned()));
    }

    #[test]
    fn missing_binary_is_graceful_and_bounded() {
        let argv = vec![
            "bwliss-definitely-not-a-command-xyz".to_owned(),
            "arg".to_owned(),
        ];
        assert!(run_bounded_capture(&argv, Duration::from_millis(100)).is_none());
        let cmd = ControlCentreCommand::RunCustomTile {
            command: "   ".to_owned(),
        };
        assert!(!spawn_control_centre_command(&cmd));
    }
}
