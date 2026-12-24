// SPDX-License-Identifier: LicenseRef-Unknown
//! EasyEffects 10-band equalizer integration with auto-launch and live preset reload.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const EQ_BANDS: usize = 10;
pub const EQ_MIN_DB: f32 = -12.0;
pub const EQ_MAX_DB: f32 = 12.0;
pub const PRESET_NAME: &str = "bwliss-eq";

pub const BAND_FREQS: [f32; EQ_BANDS] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const BAND_LABELS: [&str; EQ_BANDS] = [
    "31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqPreset {
    pub name: &'static str,
    pub bands: [f32; EQ_BANDS],
    pub preamp: f32,
}

/// Built-in 10-band presets matching Serpantinum's 2×4 grid.
pub const BUILTIN_PRESETS: [EqPreset; 8] = [
    EqPreset {
        name: "Flat",
        bands: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        preamp: 0.0,
    },
    EqPreset {
        name: "Bass",
        bands: [6.0, 5.5, 4.0, 2.0, 0.0, -0.5, 0.0, 0.5, 1.0, 1.0],
        preamp: -2.0,
    },
    EqPreset {
        name: "Treble",
        bands: [-1.5, -1.0, -0.5, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5, 6.0],
        preamp: -1.5,
    },
    EqPreset {
        name: "Vocal",
        bands: [-2.0, -1.5, -1.0, 1.0, 3.5, 4.5, 3.5, 1.5, 0.0, -1.0],
        preamp: -1.0,
    },
    EqPreset {
        name: "Pop",
        bands: [-1.0, 1.5, 3.5, 4.0, 2.0, -0.5, -1.0, 1.0, 2.5, 3.0],
        preamp: -1.5,
    },
    EqPreset {
        name: "Rock",
        bands: [4.5, 3.5, 1.5, -1.5, -2.5, -1.0, 1.5, 3.5, 4.5, 4.5],
        preamp: -2.0,
    },
    EqPreset {
        name: "Jazz",
        bands: [3.0, 2.5, 1.5, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.5],
        preamp: -1.0,
    },
    EqPreset {
        name: "Classic",
        bands: [3.5, 3.0, 2.0, 1.0, -1.0, -1.0, 0.0, 1.5, 2.5, 3.5],
        preamp: -1.0,
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EqStatus {
    Unknown,
    Starting,
    Active,
    Unavailable,
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EqState {
    pub bands: [f32; EQ_BANDS],
    pub preamp_db: f32,
    pub enabled: bool,
    pub preset: String,
    pub status: EqStatus,
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            bands: [0.0; EQ_BANDS],
            preamp_db: 0.0,
            enabled: true,
            preset: "Flat".to_owned(),
            status: EqStatus::Unknown,
        }
    }
}

impl EqState {
    pub fn clamp_all(&mut self) {
        for b in &mut self.bands {
            *b = if b.is_finite() {
                b.clamp(EQ_MIN_DB, EQ_MAX_DB)
            } else {
                0.0
            };
        }
        self.preamp_db = if self.preamp_db.is_finite() {
            self.preamp_db.clamp(EQ_MIN_DB, EQ_MAX_DB)
        } else {
            0.0
        };
    }

    /// Returns the name of a matching built-in preset if every band is within
    /// `0.15 dB`, otherwise `"Custom"`.
    pub fn matched_preset_name(&self) -> &'static str {
        for preset in &BUILTIN_PRESETS {
            if self
                .bands
                .iter()
                .zip(preset.bands.iter())
                .all(|(a, b)| (a - b).abs() <= 0.15)
            {
                return preset.name;
            }
        }
        "Custom"
    }

    pub fn apply_preset(&mut self, preset: &EqPreset) {
        self.bands = preset.bands;
        self.preamp_db = preset.preamp;
        self.preset = preset.name.to_owned();
        self.clamp_all();
    }
}

pub enum EqCommand {
    EnsureRunning,
    ApplyNow(EqState),
    ApplyDebounced(EqState),
    OpenEasyEffectsUi,
}

#[derive(Clone, Debug)]
pub enum EqEvent {
    Status(EqStatus),
    LoadedState(EqState),
}

pub struct EqWorker {
    tx: Sender<EqCommand>,
    rx: Receiver<EqEvent>,
    _handle: Option<JoinHandle<()>>,
}

impl EqWorker {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EqCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<EqEvent>();
        let handle = thread::Builder::new()
            .name("bwliss-eq".to_owned())
            .spawn(move || worker_loop(cmd_rx, evt_tx))
            .ok();
        Self {
            tx: cmd_tx,
            rx: evt_rx,
            _handle: handle,
        }
    }

    pub fn send(&self, cmd: EqCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn poll(&self) -> Option<EqEvent> {
        self.rx.try_recv().ok()
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn easyeffects_output_preset_dir() -> Option<PathBuf> {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        Some(PathBuf::from(data).join("easyeffects/output"))
    } else {
        home_dir().map(|h| h.join(".local/share/easyeffects/output"))
    }
}

pub fn easyeffects_db_dir() -> Option<PathBuf> {
    if let Some(cfg) = std::env::var_os("XDG_CONFIG_HOME") {
        Some(PathBuf::from(cfg).join("easyeffects/db"))
    } else {
        home_dir().map(|h| h.join(".config/easyeffects/db"))
    }
}

fn easyeffects_preset_path() -> Option<PathBuf> {
    easyeffects_output_preset_dir().map(|dir| dir.join(format!("{PRESET_NAME}.json")))
}

fn easyeffects_available() -> bool {
    Command::new("which")
        .arg("easyeffects")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn easyeffects_running() -> bool {
    Command::new("pgrep")
        .args(["-x", "easyeffects"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn launch_easyeffects_service() -> bool {
    Command::new("easyeffects")
        .args(["--hide-window", "--service-mode"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

fn ensure_easyeffects_running(evt_tx: &Sender<EqEvent>) -> EqStatus {
    if !easyeffects_available() {
        let status = EqStatus::Unavailable;
        let _ = evt_tx.send(EqEvent::Status(status.clone()));
        return status;
    }
    if easyeffects_running() {
        let status = EqStatus::Active;
        let _ = evt_tx.send(EqEvent::Status(status.clone()));
        return status;
    }
    let _ = evt_tx.send(EqEvent::Status(EqStatus::Starting));
    if !launch_easyeffects_service() {
        let status = EqStatus::Error("Failed to start EasyEffects".to_owned());
        let _ = evt_tx.send(EqEvent::Status(status.clone()));
        return status;
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if easyeffects_running() {
            // Give the Qt/PipeWire service a brief moment to register its socket.
            thread::sleep(Duration::from_millis(350));
            let status = EqStatus::Active;
            let _ = evt_tx.send(EqEvent::Status(status.clone()));
            return status;
        }
        thread::sleep(Duration::from_millis(120));
    }
    let status = EqStatus::Error("EasyEffects startup timed out".to_owned());
    let _ = evt_tx.send(EqEvent::Status(status.clone()));
    status
}

/// Reads the user's existing `StreamOutputs.blocklist` from `easyeffectsrc` so
/// applying an EQ preset never wipes apps they excluded from EasyEffects.
pub fn parse_blocklist_from_rc(content: &str) -> Vec<String> {
    let mut in_outputs = false;
    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_outputs = line == "[StreamOutputs]";
            continue;
        }
        if in_outputs {
            if let Some(rest) = line.strip_prefix("blocklist=") {
                return rest
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
        }
    }
    Vec::new()
}

/// Parses EasyEffects 8.x `equalizerrc` INI values into an `EqState`.
pub fn parse_equalizerrc(content: &str) -> Option<EqState> {
    let mut section = String::new();
    let mut state = EqState::default();
    let mut saw_band = false;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line.to_owned();
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if section == "[soe][Equalizer#0]" {
            if key == "outputGain" {
                if let Ok(v) = val.parse::<f32>() {
                    state.preamp_db = v;
                }
            }
        } else if section == "[soe][Equalizer#0#left]" {
            for i in 0..EQ_BANDS {
                if key == format!("band{i}Gain") {
                    if let Ok(v) = val.parse::<f32>() {
                        state.bands[i] = v;
                        saw_band = true;
                    }
                }
            }
        }
    }
    if saw_band {
        state.clamp_all();
        state.preset = state.matched_preset_name().to_owned();
        Some(state)
    } else {
        None
    }
}

/// Parses an EasyEffects JSON preset file into an `EqState`.
pub fn parse_preset_json(content: &str) -> Option<EqState> {
    let v: Value = serde_json::from_str(content).ok()?;
    let eq = v.get("output")?.as_object()?.get("equalizer#0")?;
    let mut state = EqState::default();
    if let Some(bypass) = eq.get("bypass").and_then(Value::as_bool) {
        state.enabled = !bypass;
    }
    if let Some(gain) = eq.get("output-gain").and_then(Value::as_f64) {
        state.preamp_db = gain as f32;
    }
    let left = eq.get("left")?;
    let mut saw_band = false;
    for i in 0..EQ_BANDS {
        if let Some(g) = left
            .get(format!("band{i}"))
            .and_then(|b| b.get("gain"))
            .and_then(Value::as_f64)
        {
            state.bands[i] = g as f32;
            saw_band = true;
        }
    }
    if saw_band {
        state.clamp_all();
        state.preset = state.matched_preset_name().to_owned();
        Some(state)
    } else {
        None
    }
}

/// Serializes an `EqState` into an EasyEffects 8.x output preset JSON document.
pub fn build_preset_json(state: &EqState, blocklist: &[String]) -> Value {
    let mut left = serde_json::Map::new();
    let mut right = serde_json::Map::new();
    for (i, &freq) in BAND_FREQS.iter().enumerate() {
        let gain = state.bands[i].clamp(EQ_MIN_DB, EQ_MAX_DB);
        let band_type = if i == 0 {
            "Lo-shelf"
        } else if i == EQ_BANDS - 1 {
            "Hi-shelf"
        } else {
            "Bell"
        };
        let band = json!({
            "frequency": freq,
            "gain": (gain * 100.0).round() / 100.0,
            "mode": "RLC (BT)",
            "mute": false,
            "q": 1.5,
            "slope": "x1",
            "solo": false,
            "type": band_type,
            "width": 4.0
        });
        let key = format!("band{i}");
        left.insert(key.clone(), band.clone());
        right.insert(key, band);
    }
    let output_gain = (state.preamp_db.clamp(EQ_MIN_DB, EQ_MAX_DB) * 100.0).round() / 100.0;
    let mut output = serde_json::Map::new();
    if !blocklist.is_empty() {
        output.insert("blocklist".to_owned(), json!(blocklist));
    }
    output.insert("plugins_order".to_owned(), json!(["equalizer#0"]));
    output.insert(
        "equalizer#0".to_owned(),
        json!({
            "balance": 0.0,
            "bypass": !state.enabled,
            "input-gain": 0.0,
            "left": left,
            "mode": "IIR",
            "num-bands": EQ_BANDS,
            "output-gain": output_gain,
            "pitch-left": 0.0,
            "pitch-right": 0.0,
            "right": right,
            "split-channels": false
        }),
    );
    json!({ "output": output })
}

fn load_initial_state() -> EqState {
    if let Some(preset_path) = easyeffects_preset_path() {
        if let Ok(content) = fs::read_to_string(&preset_path) {
            if let Some(state) = parse_preset_json(&content) {
                return state;
            }
        }
    }
    if let Some(db_dir) = easyeffects_db_dir() {
        if let Ok(content) = fs::read_to_string(db_dir.join("equalizerrc")) {
            if let Some(state) = parse_equalizerrc(&content) {
                return state;
            }
        }
    }
    EqState::default()
}

fn load_blocklist() -> Vec<String> {
    let Some(db_dir) = easyeffects_db_dir() else {
        return Vec::new();
    };
    fs::read_to_string(db_dir.join("easyeffectsrc"))
        .map(|content| parse_blocklist_from_rc(&content))
        .unwrap_or_default()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn apply_state_to_easyeffects(state: &EqState, evt_tx: &Sender<EqEvent>) {
    let status = ensure_easyeffects_running(evt_tx);
    if status != EqStatus::Active {
        return;
    }
    let Some(path) = easyeffects_preset_path() else {
        let _ = evt_tx.send(EqEvent::Status(EqStatus::Error(
            "No XDG data directory".to_owned(),
        )));
        return;
    };
    let blocklist = load_blocklist();
    let payload = build_preset_json(state, &blocklist);
    let Ok(bytes) = serde_json::to_vec_pretty(&payload) else {
        return;
    };
    if let Err(err) = write_atomic(&path, &bytes) {
        let _ = evt_tx.send(EqEvent::Status(EqStatus::Error(err.to_string())));
        return;
    }
    let _ = load_saved_preset(evt_tx);
}

fn load_saved_preset(evt_tx: &Sender<EqEvent>) -> bool {
    let ok = Command::new("easyeffects")
        .args(["-l", PRESET_NAME])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        let _ = evt_tx.send(EqEvent::Status(EqStatus::Active));
    } else {
        let _ = evt_tx.send(EqEvent::Status(EqStatus::Error(
            "Failed to load EQ preset".to_owned(),
        )));
    }
    ok
}

fn worker_loop(cmd_rx: Receiver<EqCommand>, evt_tx: Sender<EqEvent>) {
    let mut initial = load_initial_state();
    initial.status = if !easyeffects_available() {
        EqStatus::Unavailable
    } else if easyeffects_running() {
        EqStatus::Active
    } else {
        EqStatus::Unknown
    };
    let _ = evt_tx.send(EqEvent::LoadedState(initial));

    let mut pending: Option<(EqState, Instant)> = None;
    let mut playback_poll = Instant::now();
    let mut was_playing = false;
    loop {
        let now = Instant::now();
        if now >= playback_poll {
            // The player selected by the bar can be paused while another plays.
            let playing = Command::new("playerctl")
                .args(["--all-players", "status"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .is_ok_and(|output| {
                    output.status.success()
                        && String::from_utf8_lossy(&output.stdout)
                            .lines()
                            .any(|line| line == "Playing")
                });
            if playing
                && !was_playing
                && ensure_easyeffects_running(&evt_tx) == EqStatus::Active
                && pending.is_none()
                && easyeffects_preset_path().is_some_and(|path| path.is_file())
                && load_saved_preset(&evt_tx)
            {
                eprintln!("Bwliss: EasyEffects preset restored for playback");
            }
            was_playing = playing;
            playback_poll = Instant::now() + Duration::from_secs(2);
        }
        let deadline = pending
            .as_ref()
            .map_or(playback_poll, |(_, due)| (*due).min(playback_poll));
        let timeout = deadline.saturating_duration_since(Instant::now());
        match cmd_rx.recv_timeout(timeout) {
            Ok(EqCommand::EnsureRunning) => {
                let _ = ensure_easyeffects_running(&evt_tx);
            }
            Ok(EqCommand::ApplyNow(state)) => {
                pending = None;
                apply_state_to_easyeffects(&state, &evt_tx);
            }
            Ok(EqCommand::ApplyDebounced(state)) => {
                pending = Some((state, Instant::now() + Duration::from_millis(65)));
            }
            Ok(EqCommand::OpenEasyEffectsUi) => {
                let _ = Command::new("easyeffects")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            Err(RecvTimeoutError::Timeout) => {
                if pending
                    .as_ref()
                    .is_some_and(|(_, due)| Instant::now() >= *due)
                {
                    if let Some((state, _)) = pending.take() {
                        apply_state_to_easyeffects(&state, &evt_tx);
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blocklist_from_stream_outputs() {
        let rc = "\
[StreamInputs]
blocklist=quickshell
[StreamOutputs]
blocklist=mpv, Chromium, Portal 2
outputDevice=alsa_output
";
        assert_eq!(
            parse_blocklist_from_rc(rc),
            vec!["mpv", "Chromium", "Portal 2"]
        );
    }

    #[test]
    fn parses_equalizerrc_bands_and_output_gain() {
        let rc = "\
[soe][Equalizer#0]
outputGain=3.5
[soe][Equalizer#0#left]
band0Gain=6.0
band1Gain=2.0
band2Gain=0.0
band3Gain=-1.5
band4Gain=-2.0
band5Gain=-1.0
band6Gain=0.5
band7Gain=3.0
band8Gain=5.0
band9Gain=4.0
";
        let state = parse_equalizerrc(rc).expect("parsed");
        assert!((state.preamp_db - 3.5).abs() < 0.01);
        assert!((state.bands[0] - 6.0).abs() < 0.01);
        assert!((state.bands[9] - 4.0).abs() < 0.01);
        assert_eq!(state.preset, "Custom");
    }

    #[test]
    fn preset_json_round_trips_and_clamps() {
        let mut state = EqState::default();
        state.apply_preset(&BUILTIN_PRESETS[5]); // Rock
        state.enabled = false;
        state.bands[0] = 99.0;
        let json = build_preset_json(&state, &["mpv".to_owned()]);
        let raw = serde_json::to_string(&json).unwrap();
        let parsed = parse_preset_json(&raw).expect("round-tripped");
        assert!(!parsed.enabled);
        assert!((parsed.bands[0] - EQ_MAX_DB).abs() < 0.01);
        assert!((parsed.bands[9] - 4.5).abs() < 0.01);
        assert!((parsed.preamp_db - (-2.0)).abs() < 0.01);
        assert_eq!(json["output"]["blocklist"][0], "mpv");
    }

    #[test]
    fn matched_preset_identifies_builtin_curves() {
        let mut state = EqState::default();
        for preset in &BUILTIN_PRESETS {
            state.apply_preset(preset);
            assert_eq!(state.matched_preset_name(), preset.name);
        }
        state.bands[4] = 8.0;
        assert_eq!(state.matched_preset_name(), "Custom");
    }
}
