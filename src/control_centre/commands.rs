// SPDX-License-Identifier: MPL-2.0
//! Bounded background command helpers for Control Centre panels.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use bwliss_shell::status::apply_pdeathsig;
use bwliss_shell::widgets::{SystemInfo, SystemSampler};

use super::{
    AudioVolumeTarget, ControlCentreCommand, NightLightSchedule, PowerActionKind, PowerProfile,
};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(6);
const QUERY_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_CAPTURE_BYTES: u64 = 64 * 1024;

/// Per-command upper bound. Radio toggles, pairing and Wi-Fi connects are
/// slow BlueZ/NetworkManager transitions; killing them part-way leaves the
/// adapter half-switched and the UI showing stale state.
fn command_timeout(command: &ControlCentreCommand) -> Duration {
    match command {
        ControlCentreCommand::BluetoothScan(true) => Duration::from_secs(10),
        ControlCentreCommand::BluetoothPair { .. }
        | ControlCentreCommand::BluetoothConnect { .. } => Duration::from_secs(30),
        ControlCentreCommand::BluetoothDisconnect { .. }
        | ControlCentreCommand::BluetoothForget { .. }
        | ControlCentreCommand::BluetoothScan(false) => Duration::from_secs(12),
        ControlCentreCommand::WifiConnect { .. } => Duration::from_secs(30),
        ControlCentreCommand::WifiDisconnect { .. }
        | ControlCentreCommand::WifiForget { .. }
        | ControlCentreCommand::WifiSetAutoconnect { .. } => Duration::from_secs(15),
        ControlCentreCommand::WifiRadio(_)
        | ControlCentreCommand::BluetoothPowered(_)
        | ControlCentreCommand::WifiScan => Duration::from_secs(10),
        _ => COMMAND_TIMEOUT,
    }
}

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
        let own =
            |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| (*s).to_owned()).collect() };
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
                PowerActionKind::Suspend => own(&["systemctl", "suspend", "--no-wall"]),
                PowerActionKind::Logout => own(&[
                    "sh",
                    "-c",
                    "talkit dispatch quit 2>/dev/null || uwsm stop 2>/dev/null || loginctl terminate-session \"$XDG_SESSION_ID\"",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlCentreQuery {
    WifiList,
    WifiKnown,
    BluetoothPaired,
    BluetoothConnected,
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
            Self::BluetoothConnected => vec![
                "bluetoothctl".to_owned(),
                "devices".to_owned(),
                "Connected".to_owned(),
            ],
            Self::BluetoothDevices => vec!["bluetoothctl".to_owned(), "devices".to_owned()],
            Self::AudioSinks => vec![
                "pactl".to_owned(),
                "-f".to_owned(),
                "json".to_owned(),
                "list".to_owned(),
                "sinks".to_owned(),
            ],
            Self::AudioDefaultSink => vec!["pactl".to_owned(), "get-default-sink".to_owned()],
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

/// Spawns a Control Centre command detached; the program is spawned *inside*
/// the helper thread so even fork/exec never runs on the UI thread. The waiter
/// enforces a hard timeout and kills the child so nothing leaks.
/// Returns false when the command is model-only or the thread cannot start.
pub fn spawn_control_centre_command(command: &ControlCentreCommand) -> bool {
    let Some(argv) = command.argv() else {
        return false;
    };
    if argv.is_empty() {
        return false;
    }
    let timeout = command_timeout(command);
    match command {
        ControlCentreCommand::VolumeSet { target, percent } => {
            queue_slider_command(format!("volume:{}", target.node()), argv);
            if *target == AudioVolumeTarget::MasterSink {
                queue_slider_command(
                    "effects-volume".into(),
                    vec![
                        "pactl".into(),
                        "set-sink-volume".into(),
                        "easyeffects_sink".into(),
                        format!("{}%", (*percent).min(100)),
                    ],
                );
            }
        }
        ControlCentreCommand::SetBrightness(_) => queue_slider_command("brightness".into(), argv),
        _ => atomical::io_pool().submit(move || run_command(&argv, timeout)),
    }
    true
}

// One writer per device. Slow helpers may skip intermediate positions,
// but a stale process can never overwrite the final drag value.
fn queue_slider_command(key: String, argv: Vec<String>) {
    static WRITES: OnceLock<atomical::KeyedCoalescer<String, Vec<String>>> = OnceLock::new();
    WRITES
        .get_or_init(Default::default)
        .push(atomical::io_pool(), key, argv, |_, args| {
            run_command(&args, COMMAND_TIMEOUT);
        });
}

fn run_command(argv: &[String], timeout: Duration) {
    let Some((program, args)) = argv.split_first() else {
        return;
    };
    let mut process = Command::new(program);
    process
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_pdeathsig(&mut process);
    let Ok(mut child) = process.spawn() else {
        return;
    };
    let deadline = atomical::Deadline::after(timeout);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if deadline.expired() {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(8));
            }
            Err(_) => break,
        }
    }
}

/// Runs a query with a hard timeout and bounded stdout capture. Intended for
/// a background thread; returns None when the tool is missing or fails.
pub fn run_control_centre_query(query: ControlCentreQuery) -> Option<String> {
    run_bounded_capture(&query.argv(), QUERY_TIMEOUT)
}

/// Runs an explicit argv with a hard timeout and bounded stdout capture.
pub fn run_bounded_capture(argv: &[String], timeout: Duration) -> Option<String> {
    run_bounded_capture_cancel(argv, timeout, None)
}

fn run_bounded_capture_cancel(
    argv: &[String],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Option<String> {
    let canceled = || cancel.is_some_and(|flag| flag.load(Ordering::Acquire));
    if canceled() {
        return None;
    }
    let (program, args) = argv.split_first()?;
    let mut process = Command::new(program);
    process
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    apply_pdeathsig(&mut process);
    let mut child = process.spawn().ok()?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let reader = atomical::io_pool().submit_result(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_CAPTURE_BYTES).read_to_end(&mut buf);
        buf
    });
    let deadline = atomical::Deadline::after(timeout);
    let mut aborted = false;
    let status = loop {
        if canceled() {
            aborted = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if deadline.expired() {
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
    let bytes = reader.recv().unwrap_or_default();
    if aborted || canceled() {
        return None;
    }
    if status.is_some_and(|s| s.success()) || !bytes.is_empty() {
        Some(String::from_utf8_lossy(&bytes).to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Background device-query worker
// ---------------------------------------------------------------------------

type QueryReply = Sender<(ControlCentreQuery, Option<String>)>;

struct QueryJob {
    query: ControlCentreQuery,
    argv: Vec<String>,
    reply: QueryReply,
    cancel: Arc<AtomicBool>,
    timeout: Duration,
}

struct QueryWorker {
    tx: Option<Sender<QueryJob>>,
    current: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    join: Option<thread::JoinHandle<()>>,
}

static QUERY_WORKER: OnceLock<Option<QueryWorker>> = OnceLock::new();

impl QueryWorker {
    fn spawn() -> Option<Self> {
        let (tx, rx) = mpsc::channel::<QueryJob>();
        let current: Arc<Mutex<Option<Arc<AtomicBool>>>> = Arc::new(Mutex::new(None));
        let thread_current = Arc::clone(&current);
        let join = atomical::spawn_named("bwliss-cc-queries", move || {
            query_worker_loop(rx, thread_current);
        })
        .ok()?;
        Some(Self {
            tx: Some(tx),
            current,
            join: Some(join),
        })
    }

    fn submit_argv(
        &self,
        query: ControlCentreQuery,
        argv: Vec<String>,
        reply: QueryReply,
        timeout: Duration,
    ) -> bool {
        let Some(tx) = self.tx.as_ref() else {
            return false;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut guard = self
                .current
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(previous) = guard.take() {
                previous.store(true, Ordering::Release);
            }
            *guard = Some(Arc::clone(&cancel));
        }
        let sent = tx
            .send(QueryJob {
                query,
                argv,
                reply,
                cancel,
                timeout,
            })
            .is_ok();
        if !sent {
            self.cancel();
        }
        sent
    }

    fn cancel(&self) {
        let mut guard = self
            .current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(token) = guard.take() {
            token.store(true, Ordering::Release);
        }
    }
}

impl Drop for QueryWorker {
    fn drop(&mut self) {
        // Stop an in-flight query, close the queue so the worker loop exits,
        // then reap the worker thread. The child itself is killed by the
        // worker's cancellation poll and/or its parent-death signal.
        self.cancel();
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn query_worker() -> Option<&'static QueryWorker> {
    QUERY_WORKER.get_or_init(QueryWorker::spawn).as_ref()
}

fn query_worker_loop(rx: Receiver<QueryJob>, current: Arc<Mutex<Option<Arc<AtomicBool>>>>) {
    while let Ok(mut job) = rx.recv() {
        // Only the newest request matters: cancel and drop anything queued
        // behind a slow bluetoothctl/nmcli call.
        while let Ok(next) = rx.try_recv() {
            job.cancel.store(true, Ordering::Release);
            job = next;
        }
        if !job.cancel.load(Ordering::Acquire) {
            let output =
                run_bounded_capture_cancel(&job.argv, job.timeout, Some(job.cancel.as_ref()));
            if !job.cancel.load(Ordering::Acquire) {
                let _ = job.reply.send((job.query, output));
            }
        }
        let mut guard = current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard
            .as_ref()
            .is_some_and(|token| Arc::ptr_eq(token, &job.cancel))
        {
            *guard = None;
        }
    }
}

/// Queues a Control Centre device query on the persistent background worker.
/// Any previous in-flight query is cancelled so a slow bluetoothctl call
/// cannot hold up a newer view's request. Never blocks the caller.
pub fn submit_control_centre_query(query: ControlCentreQuery, reply: QueryReply) -> bool {
    let Some(worker) = query_worker() else {
        return false;
    };
    worker.submit_argv(query, query.argv(), reply, QUERY_TIMEOUT)
}

/// Cancels the in-flight background query (e.g. when switching views).
pub fn cancel_control_centre_queries() {
    if let Some(Some(worker)) = QUERY_WORKER.get() {
        worker.cancel();
    }
}

// ---------------------------------------------------------------------------
// Background system-info sampler (off the UI thread)
// ---------------------------------------------------------------------------

struct SystemWorker {
    tx: SyncSender<()>,
    latest: Arc<Mutex<Option<SystemInfo>>>,
}

static SYSTEM_WORKER: OnceLock<Option<SystemWorker>> = OnceLock::new();

fn system_worker() -> Option<&'static SystemWorker> {
    SYSTEM_WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let latest: Arc<Mutex<Option<SystemInfo>>> = Arc::new(Mutex::new(None));
            let thread_latest = Arc::clone(&latest);
            let thread = atomical::spawn_named("bwliss-cc-system".to_owned(), move || {
                let mut sampler = SystemSampler::new();
                while rx.recv().is_ok() {
                    let info = sampler.sample();
                    let mut guard = thread_latest
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *guard = Some(info);
                }
            });
            match thread {
                Ok(_) => Some(SystemWorker { tx, latest }),
                Err(_) => None,
            }
        })
        .as_ref()
}

/// Asks the background sampler for a fresh `/proc` + `df` reading.
/// `try_send` coalesces requests; the caller never blocks.
pub fn request_control_centre_system_sample() -> bool {
    system_worker().is_some_and(|worker| worker.tx.try_send(()).is_ok())
}

/// Last completed system sample, if the worker has produced one.
pub fn latest_control_centre_system_sample() -> Option<SystemInfo> {
    let worker = SYSTEM_WORKER.get()?.as_ref()?;
    worker
        .latest
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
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
    use std::time::Instant;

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
        assert!(
            ControlCentreCommand::SetNightLightSchedule(NightLightSchedule::Sun)
                .argv()
                .is_none()
        );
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
    fn bluetooth_queries_and_slow_command_timeouts_cover_transitions() {
        assert_eq!(
            ControlCentreQuery::BluetoothConnected.argv(),
            vec!["bluetoothctl", "devices", "Connected"]
        );
        assert!(
            command_timeout(&ControlCentreCommand::BluetoothPair {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            }) >= Duration::from_secs(25)
        );
        assert!(
            command_timeout(&ControlCentreCommand::BluetoothConnect {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            }) >= Duration::from_secs(25)
        );
        assert!(
            command_timeout(&ControlCentreCommand::WifiConnect {
                ssid: "Home".to_owned(),
                password: None,
                hidden: false,
            }) >= Duration::from_secs(25)
        );
        assert!(
            command_timeout(&ControlCentreCommand::BluetoothPowered(false))
                >= Duration::from_secs(8)
        );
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

    #[test]
    fn slow_control_centre_command_spawns_off_caller_thread() {
        let dir = worker_temp_dir("spawn");
        let marker = dir.join("done");
        let command = ControlCentreCommand::RunCustomTile {
            command: format!("sleep 0.2; printf done > '{}'", marker.display()),
        };
        let started = Instant::now();
        assert!(spawn_control_centre_command(&command));
        assert!(
            started.elapsed() < Duration::from_millis(150),
            "spawning a slow radio/custom command must not run fork/exec on the UI thread"
        );
        assert!(wait_for_path(&marker, Duration::from_secs(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    static NEXT_WORKER_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn worker_temp_dir(name: &str) -> std::path::PathBuf {
        let n = NEXT_WORKER_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "bwliss-cc-worker-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait_for_path(path: &std::path::Path, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if path.exists() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        path.exists()
    }

    fn wait_for_gone(path: &std::path::Path, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !path.exists() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        !path.exists()
    }

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn slow_query_worker_does_not_block_and_newer_query_cancels_old_child() {
        let dir = worker_temp_dir("cancel");
        let pid_file = dir.join("child.pid");
        let started_file = dir.join("started");
        let worker = QueryWorker::spawn().expect("spawn query worker");

        let (old_tx, old_rx) = mpsc::channel();
        let slow = argv(&[
            "sh",
            "-c",
            "printf '%s' \"$$\" > \"$1\"; printf started > \"$2\"; exec sleep 5",
            "sh",
            pid_file.to_str().unwrap(),
            started_file.to_str().unwrap(),
        ]);
        let submitted = Instant::now();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothPaired,
            slow,
            old_tx,
            Duration::from_secs(5),
        ));
        assert!(
            submitted.elapsed() < Duration::from_millis(150),
            "submitting a slow query must not block the UI thread"
        );
        assert!(wait_for_path(&started_file, Duration::from_secs(2)));
        let child_pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        let (new_tx, new_rx) = mpsc::channel();
        let submitted = Instant::now();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothDevices,
            argv(&["sh", "-c", "printf fast"]),
            new_tx,
            Duration::from_secs(2),
        ));
        assert!(submitted.elapsed() < Duration::from_millis(150));
        let (query, output) = new_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("newer query should complete after cancelling older one");
        assert_eq!(query, ControlCentreQuery::BluetoothDevices);
        assert_eq!(output.as_deref(), Some("fast"));
        assert!(
            old_rx.recv_timeout(Duration::from_secs(1)).is_err(),
            "cancelled query must not deliver a stale result"
        );
        assert!(
            wait_for_gone(
                std::path::Path::new(&format!("/proc/{child_pid}")),
                Duration::from_secs(2),
            ),
            "cancelling must kill the slow child process"
        );
        drop(worker);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_or_dropping_worker_stops_inflight_child_and_thread() {
        let dir = worker_temp_dir("shutdown");
        let pid_file = dir.join("child.pid");
        let started_file = dir.join("started");
        let worker = QueryWorker::spawn().expect("spawn query worker");
        let (tx, rx) = mpsc::channel();
        let slow = argv(&[
            "sh",
            "-c",
            "printf '%s' \"$$\" > \"$1\"; printf started > \"$2\"; exec sleep 5",
            "sh",
            pid_file.to_str().unwrap(),
            started_file.to_str().unwrap(),
        ]);
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothPaired,
            slow,
            tx,
            Duration::from_secs(5),
        ));
        assert!(wait_for_path(&started_file, Duration::from_secs(2)));
        let child_pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        worker.cancel();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());
        assert!(wait_for_gone(
            std::path::Path::new(&format!("/proc/{child_pid}")),
            Duration::from_secs(2),
        ));
        let dropped = Instant::now();
        drop(worker);
        assert!(
            dropped.elapsed() < Duration::from_secs(1),
            "worker drop must join promptly after cancellation"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn query_worker_maps_missing_tools_and_timeouts_to_none() {
        let worker = QueryWorker::spawn().expect("spawn query worker");
        let (tx, rx) = mpsc::channel();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothPaired,
            argv(&["bwliss-definitely-not-a-command-xyz"]),
            tx,
            Duration::from_millis(200),
        ));
        let (query, output) = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("missing binary should still yield a completion");
        assert_eq!(query, ControlCentreQuery::BluetoothPaired);
        assert!(output.is_none());

        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothConnected,
            argv(&["sh", "-c", "exec sleep 5"]),
            tx,
            Duration::from_millis(80),
        ));
        let (query, output) = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("timed out query should still yield a completion");
        assert_eq!(query, ControlCentreQuery::BluetoothConnected);
        assert!(output.is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn dropping_a_reply_does_not_wedge_the_worker_and_precancel_skips_spawn() {
        let dir = worker_temp_dir("dropped");
        let marker = dir.join("first-done");
        let worker = QueryWorker::spawn().expect("spawn query worker");
        let (tx, rx) = mpsc::channel();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothPaired,
            argv(&[
                "sh",
                "-c",
                "printf first; printf done > \"$1\"",
                "sh",
                marker.to_str().unwrap(),
            ]),
            tx,
            Duration::from_secs(1),
        ));
        drop(rx);
        assert!(wait_for_path(&marker, Duration::from_secs(1)));
        thread::sleep(Duration::from_millis(50));
        let (tx, rx) = mpsc::channel();
        assert!(worker.submit_argv(
            ControlCentreQuery::BluetoothDevices,
            argv(&["sh", "-c", "printf second"]),
            tx,
            Duration::from_secs(1),
        ));
        let (_, output) = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(output.as_deref(), Some("second"));

        let cancelled = AtomicBool::new(true);
        let never = run_bounded_capture_cancel(
            &argv(&["sh", "-c", "printf should-not-run"]),
            Duration::from_secs(1),
            Some(&cancelled),
        );
        assert!(never.is_none());
        drop(worker);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
