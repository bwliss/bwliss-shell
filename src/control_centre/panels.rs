// SPDX-License-Identifier: MPL-2.0
//! Pure model types and command construction for Control Centre subviews.

use serde::{Deserialize, Serialize};

use bwliss_shell::widgets::{weather_kind, WeatherInfo};

use super::studio::PanelConfig;
use super::{ControlCentreHit, ControlCentreModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ControlCentreView {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    Audio,
    Power,
    PowerProfile,
    NightLight,
    Weather,
    Network,
    Agenda,
    Studio,
}

impl ControlCentreView {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Main => "Control Centre",
            Self::Wifi => "Internet",
            Self::Bluetooth => "Bluetooth",
            Self::Audio => "Sound output",
            Self::Power => "Power",
            Self::PowerProfile => "Power profile",
            Self::NightLight => "Night light",
            Self::Weather => "Weather",
            Self::Network => "Network",
            Self::Agenda => "Up next",
            Self::Studio => "Edit Control Centre",
        }
    }

    pub const fn is_subview(self) -> bool {
        !matches!(self, Self::Main)
    }

    pub const fn has_toggle(self) -> bool {
        matches!(self, Self::Wifi | Self::Bluetooth | Self::NightLight)
    }

    /// The subview a main-view block opens, if any.
    pub const fn for_block(kind: ControlCentreBlockKind) -> Option<Self> {
        match kind {
            ControlCentreBlockKind::Weather => Some(Self::Weather),
            ControlCentreBlockKind::Network => Some(Self::Network),
            ControlCentreBlockKind::Power => Some(Self::PowerProfile),
            ControlCentreBlockKind::Agenda => Some(Self::Agenda),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlCentreBlockKind {
    #[serde(rename = "sliders")]
    Sliders,
    #[serde(rename = "bigtiles")]
    BigTiles,
    #[serde(rename = "tiles")]
    Tiles,
    #[serde(rename = "media")]
    Media,
    #[serde(rename = "gauges")]
    Gauges,
    #[serde(rename = "weather")]
    Weather,
    #[serde(rename = "network")]
    Network,
    #[serde(rename = "power")]
    Power,
    #[serde(rename = "agenda")]
    Agenda,
}

impl ControlCentreBlockKind {
    pub const ALL: [Self; 9] = [
        Self::Sliders,
        Self::BigTiles,
        Self::Tiles,
        Self::Media,
        Self::Gauges,
        Self::Weather,
        Self::Network,
        Self::Power,
        Self::Agenda,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Sliders => "sliders",
            Self::BigTiles => "bigtiles",
            Self::Tiles => "tiles",
            Self::Media => "media",
            Self::Gauges => "gauges",
            Self::Weather => "weather",
            Self::Network => "network",
            Self::Power => "power",
            Self::Agenda => "agenda",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "sliders" => Some(Self::Sliders),
            "bigtiles" => Some(Self::BigTiles),
            "tiles" => Some(Self::Tiles),
            "media" => Some(Self::Media),
            "gauges" => Some(Self::Gauges),
            "weather" => Some(Self::Weather),
            "network" => Some(Self::Network),
            "power" => Some(Self::Power),
            "agenda" => Some(Self::Agenda),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sliders => "Sliders",
            Self::BigTiles => "Big tiles",
            Self::Tiles => "Tiles",
            Self::Media => "Media",
            Self::Gauges => "Gauges",
            Self::Weather => "Weather",
            Self::Network => "Network",
            Self::Power => "Power",
            Self::Agenda => "Up next",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Sliders => "tune",
            Self::BigTiles => "dashboard",
            Self::Tiles => "apps",
            Self::Media => "music_note",
            Self::Gauges => "speed",
            Self::Weather => "partly_cloudy_day",
            Self::Network => "swap_vert",
            Self::Power => "eco",
            Self::Agenda => "event",
        }
    }

    /// Blocks that are a single piece (nothing to configure inside them).
    pub const fn whole(self) -> bool {
        matches!(
            self,
            Self::Media | Self::Weather | Self::Network | Self::Power | Self::Agenda
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlCentreSlider {
    Volume,
    Mic,
    Brightness,
    NightLightTemperature,
    Sink(usize),
    Stream(usize),
}

impl ControlCentreSlider {
    pub const fn from_kind(kind: super::SliderKind) -> Self {
        match kind {
            super::SliderKind::Brightness => Self::Brightness,
            super::SliderKind::Volume => Self::Volume,
        }
    }

    pub const fn as_kind(self) -> Option<super::SliderKind> {
        match self {
            Self::Brightness => Some(super::SliderKind::Brightness),
            Self::Volume => Some(super::SliderKind::Volume),
            _ => None,
        }
    }
}

/// Roles a slider block can hold (standing or lying).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SliderRole {
    Brightness,
    Volume,
    Mic,
}

impl SliderRole {
    pub const ALL: [Self; 3] = [Self::Brightness, Self::Volume, Self::Mic];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::Volume => "volume",
            Self::Mic => "mic",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "brightness" => Some(Self::Brightness),
            "volume" => Some(Self::Volume),
            "mic" => Some(Self::Mic),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Volume => "Volume",
            Self::Mic => "Microphone",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Brightness => "brightness_medium",
            Self::Volume => "volume_up",
            Self::Mic => "mic",
        }
    }

    pub const fn slider(self) -> ControlCentreSlider {
        match self {
            Self::Brightness => ControlCentreSlider::Brightness,
            Self::Volume => ControlCentreSlider::Volume,
            Self::Mic => ControlCentreSlider::Mic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GaugeRole {
    #[serde(rename = "cpu")]
    Cpu,
    #[serde(rename = "ram")]
    Ram,
    #[serde(rename = "disk")]
    Disk,
    #[serde(rename = "battery")]
    Battery,
}

impl GaugeRole {
    pub const ALL: [Self; 4] = [Self::Cpu, Self::Ram, Self::Disk, Self::Battery];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Ram => "ram",
            Self::Disk => "disk",
            Self::Battery => "battery",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "cpu" => Some(Self::Cpu),
            "ram" => Some(Self::Ram),
            "disk" => Some(Self::Disk),
            "battery" => Some(Self::Battery),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    #[serde(default)]
    pub ssid: String,
    #[serde(default)]
    pub signal: u8,
    #[serde(default)]
    pub secured: bool,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub known: bool,
    #[serde(default)]
    pub connecting: bool,
    #[serde(default)]
    pub auto_connect: bool,
    #[serde(default)]
    pub security: String,
}

impl WifiNetwork {
    pub fn new(ssid: impl Into<String>, signal: u8, secured: bool) -> Self {
        Self {
            ssid: ssid.into(),
            signal: signal.min(100),
            secured,
            connected: false,
            known: false,
            connecting: false,
            auto_connect: false,
            security: if secured {
                "WPA".to_owned()
            } else {
                String::new()
            },
        }
    }

    /// NetworkManager reports 0..1 in a few places and percentages in others,
    /// matching Lucid's `pct(s)`.
    pub fn signal_percent(&self) -> u8 {
        if self.signal <= 1 {
            (self.signal as u16 * 100).min(100) as u8
        } else {
            self.signal.min(100)
        }
    }

    pub fn strength_label(&self) -> &'static str {
        let s = self.signal_percent();
        if s >= 66 {
            "Strong"
        } else if s >= 33 {
            "Good"
        } else {
            "Weak"
        }
    }

    pub fn signal_glyph(&self) -> &'static str {
        let s = self.signal_percent();
        if s >= 80 {
            "signal_wifi_4_bar"
        } else if s >= 60 {
            "network_wifi_3_bar"
        } else if s >= 40 {
            "network_wifi_2_bar"
        } else if s >= 20 {
            "network_wifi_1_bar"
        } else {
            "signal_wifi_0_bar"
        }
    }

    /// Parse `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY device wifi list`.
    pub fn parse_nmcli_list(text: &str) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for line in text.lines() {
            let fields = split_terse_line(line);
            if fields.len() < 4 {
                continue;
            }
            let in_use = fields[0].contains('*');
            let ssid = fields[1].trim();
            if ssid.is_empty() {
                continue;
            }
            let signal = fields[2].trim().parse::<u8>().unwrap_or(0).min(100);
            let security = fields[3].trim().to_owned();
            let lowered = security.to_ascii_lowercase();
            let secured = !(security.is_empty()
                || lowered == "--"
                || lowered == "none"
                || lowered == "open"
                || lowered == "owe");
            let network = Self {
                ssid: ssid.to_owned(),
                signal,
                secured,
                connected: in_use,
                known: false,
                connecting: false,
                auto_connect: false,
                security,
            };
            if let Some(existing) = out.iter_mut().find(|n| n.ssid == network.ssid) {
                if network.connected || (!existing.connected && network.signal > existing.signal) {
                    *existing = network;
                }
            } else {
                out.push(network);
            }
        }
        out.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.signal.cmp(&a.signal))
                .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
        });
        out
    }
}

fn split_terse_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    current.push('\\');
                }
            }
            ':' => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiPasswordPrompt {
    pub ssid: String,
    pub input: String,
    pub error: Option<String>,
    pub reveal: bool,
    #[serde(default)]
    pub hidden: bool,
    /// Shared edit caret/anchor byte indices into `input` (ephemeral UI
    /// state, never serialized).
    #[serde(skip)]
    pub input_cursor: usize,
    #[serde(skip)]
    pub input_anchor: usize,
    #[serde(skip)]
    pub input_history: glint::text_input::TextEditHistory,
}

impl WifiPasswordPrompt {
    pub fn new(ssid: impl Into<String>) -> Self {
        Self {
            ssid: ssid.into(),
            input: String::new(),
            error: None,
            reveal: false,
            hidden: false,
            input_cursor: 0,
            input_anchor: 0,
            input_history: glint::text_input::TextEditHistory::default(),
        }
    }

    pub fn masked(&self) -> String {
        "•".repeat(self.input.chars().count().min(32))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDevice {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub paired: bool,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub connecting: bool,
    #[serde(default)]
    pub pairing: bool,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub battery: Option<u8>,
    #[serde(default)]
    pub rssi: Option<i16>,
}

impl BluetoothDevice {
    pub fn new(address: impl Into<String>, name: impl Into<String>, paired: bool) -> Self {
        Self {
            address: address.into(),
            name: name.into(),
            paired,
            connected: false,
            connecting: false,
            pairing: false,
            icon: String::new(),
            battery: None,
            rssi: None,
        }
    }

    pub fn display_name(&self) -> &str {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            if self.address.trim().is_empty() {
                "Unknown device"
            } else {
                self.address.as_str()
            }
        } else {
            trimmed
        }
    }

    pub fn battery_text(&self) -> String {
        match self.battery {
            Some(value) if value <= 100 => format!("{value}%"),
            _ => String::new(),
        }
    }

    pub fn glyph(&self) -> &'static str {
        let haystack = format!("{} {}", self.icon, self.name).to_ascii_lowercase();
        if haystack.contains("headphone") || haystack.contains("headset") {
            "headphones"
        } else if haystack.contains("phone") || haystack.contains("tablet") {
            "smartphone"
        } else if haystack.contains("laptop") || haystack.contains("computer") {
            "laptop"
        } else if haystack.contains("keyboard") {
            "keyboard"
        } else if haystack.contains("mouse") {
            "mouse"
        } else if haystack.contains("speaker") || haystack.contains("audio") {
            "speaker"
        } else if self.connected {
            "bluetooth_connected"
        } else {
            "bluetooth"
        }
    }

    pub fn status_text(&self) -> String {
        if self.connecting || self.pairing {
            if self.pairing {
                "Pairing…".to_owned()
            } else {
                "Connecting…".to_owned()
            }
        } else if self.connected {
            let battery = self.battery_text();
            if battery.is_empty() {
                "Connected".to_owned()
            } else {
                format!("Connected · {battery}")
            }
        } else if self.paired {
            "Paired".to_owned()
        } else {
            "Available".to_owned()
        }
    }

    /// Parse `bluetoothctl devices` lines (`Device AA:BB:CC:DD:EE:FF Name`).
    pub fn parse_bluetoothctl(text: &str, paired: bool) -> Vec<Self> {
        let mut out = Vec::new();
        for line in text.lines() {
            let mut parts = line.trim().splitn(3, ' ');
            let Some(tag) = parts.next() else { continue };
            if tag != "Device" {
                continue;
            }
            let Some(address) = parts.next() else {
                continue;
            };
            if !valid_bluetooth_address(address) {
                continue;
            }
            let name = parts.next().unwrap_or("").trim();
            if name.is_empty() || looks_like_bluetooth_address(name) {
                continue;
            }
            out.push(Self::new(address, name, paired));
        }
        out.sort_by(|a, b| {
            a.display_name()
                .to_lowercase()
                .cmp(&b.display_name().to_lowercase())
        });
        out
    }
}

fn valid_bluetooth_address(address: &str) -> bool {
    let parts: Vec<&str> = address.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.chars().all(|ch| ch.is_ascii_hexdigit()))
}

fn looks_like_bluetooth_address(name: &str) -> bool {
    valid_bluetooth_address(name.trim())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSink {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub volume: u8,
    #[serde(default)]
    pub muted: bool,
    #[serde(default = "default_true")]
    pub available: bool,
}

fn default_true() -> bool {
    true
}

impl AudioSink {
    pub fn display_label(&self) -> &str {
        let label = self.label.trim();
        if !label.is_empty() {
            label
        } else if !self.name.trim().is_empty() {
            self.name.trim()
        } else if !self.id.trim().is_empty() {
            self.id.trim()
        } else {
            "Output"
        }
    }

    pub fn glyph(&self) -> &'static str {
        let lower = self.display_label().to_ascii_lowercase();
        if lower.contains("head") || lower.contains("bluez") {
            "headphones"
        } else if lower.contains("hdmi") || lower.contains("display") {
            "tv"
        } else {
            "speaker"
        }
    }

    pub fn status_text(&self) -> &'static str {
        if !self.available {
            "Not connected"
        } else if self.is_default {
            "Playing here"
        } else {
            ""
        }
    }

    /// Parse `pactl -f json list sinks` (preferred, provides friendly
    /// descriptions) with automatic fallback to `pactl list short sinks`.
    pub fn parse_pactl_sinks(text: &str) -> Vec<Self> {
        let trimmed = text.trim_start();
        if trimmed.starts_with('[') {
            if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
                let mut out = Vec::new();
                for item in items {
                    let name = item
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if name.is_empty() {
                        continue;
                    }
                    let id = item
                        .get("index")
                        .and_then(|v| v.as_u64().map(|n| n.to_string()))
                        .unwrap_or_default();
                    let desc = item
                        .get("description")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let dev_desc = item
                        .get("properties")
                        .and_then(|p| p.get("device.description"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let label = desc.or(dev_desc).unwrap_or(name);
                    let muted = item
                        .get("mute")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    let volume = item
                        .get("volume")
                        .and_then(serde_json::Value::as_object)
                        .and_then(|map| map.values().next())
                        .and_then(|ch| ch.get("value_percent"))
                        .and_then(serde_json::Value::as_str)
                        .and_then(|s| s.trim().trim_end_matches('%').parse::<u8>().ok())
                        .unwrap_or(0);
                    let state = item
                        .get("state")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.trim().to_ascii_lowercase());
                    out.push(Self {
                        id,
                        name: name.to_owned(),
                        label: label.to_owned(),
                        is_default: false,
                        volume,
                        muted,
                        available: state.as_deref() != Some("suspended"),
                    });
                }
                return out;
            }
        }
        let mut out = Vec::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 2 {
                continue;
            }
            let id = fields[0].trim();
            let name = fields[1].trim();
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let state = fields.get(4).map(|s| s.trim().to_ascii_lowercase());
            out.push(Self {
                id: id.to_owned(),
                name: name.to_owned(),
                label: name.to_owned(),
                is_default: false,
                volume: 0,
                muted: false,
                available: state.as_deref() != Some("suspended"),
            });
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioStream {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub media: String,
    #[serde(default = "default_true")]
    pub is_output: bool,
    #[serde(default)]
    pub volume: u8,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub target: Option<String>,
}

impl AudioStream {
    pub fn new(id: impl Into<String>, app: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            app: app.into(),
            media: String::new(),
            is_output: true,
            volume: 100,
            muted: false,
            target: None,
        }
    }

    pub fn label(&self) -> String {
        let app = if self.app.trim().is_empty() {
            "Application"
        } else {
            self.app.trim()
        };
        let media = self.media.trim();
        if media.is_empty() || media.eq_ignore_ascii_case(app) {
            app.to_owned()
        } else {
            format!("{app} · {media}")
        }
    }

    pub fn glyph(&self) -> &'static str {
        if self.muted {
            if self.is_output {
                "volume_off"
            } else {
                "mic_off"
            }
        } else if self.is_output {
            "volume_up"
        } else {
            "mic"
        }
    }

    /// Parse `pactl list short sink-inputs` lines.
    pub fn parse_pactl_streams(text: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let Some(id) = fields.first().map(|s| s.trim()) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            out.push(Self::new(id, "Application"));
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PowerProfile {
    PowerSaver,
    #[default]
    Balanced,
    Performance,
}

impl PowerProfile {
    pub const fn name(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::PowerSaver => "Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::PowerSaver => "Cooler and quieter, and the battery lasts longer",
            Self::Balanced => "Speed and battery life kept in step",
            Self::Performance => "Full speed, for more heat and less battery",
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::PowerSaver => "eco",
            Self::Balanced => "speed",
            Self::Performance => "bolt",
        }
    }

    pub const fn daemon_name(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub fn from_daemon_name(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "power-saver" | "power_saver" | "powersaver" | "saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    pub const fn default_profiles() -> [Self; 2] {
        [Self::PowerSaver, Self::Balanced]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerActionKind {
    Lock,
    Suspend,
    Logout,
    Reboot,
    Shutdown,
}

impl PowerActionKind {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Suspend,
        Self::Logout,
        Self::Reboot,
        Self::Shutdown,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Suspend => "Suspend",
            Self::Logout => "Log out",
            Self::Reboot => "Restart",
            Self::Shutdown => "Shut down",
        }
    }

    pub const fn armed_label(self) -> &'static str {
        match self {
            Self::Lock => "Click again to lock",
            Self::Suspend => "Click again to suspend",
            Self::Logout => "Click again to log out",
            Self::Reboot => "Click again to restart",
            Self::Shutdown => "Click again to shut down",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "bedtime",
            Self::Logout => "logout",
            Self::Reboot => "restart_alt",
            Self::Shutdown => "power_settings_new",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }

    /// Matching Lucid's `Power.powerPick`: lock and suspend act at once, the
    /// session-ending actions need a second press to confirm.
    pub const fn requires_confirm(self) -> bool {
        !matches!(self, Self::Lock | Self::Suspend)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NightLightSchedule {
    #[default]
    Off,
    Sun,
    Custom,
}

impl NightLightSchedule {
    pub const ALL: [Self; 3] = [Self::Off, Self::Sun, Self::Custom];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Sun => "sun",
            Self::Custom => "custom",
        }
    }

    pub fn from_key(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "sun" => Self::Sun,
            "custom" => Self::Custom,
            _ => Self::Off,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "By hand",
            Self::Sun => "Sunset to sunrise",
            Self::Custom => "Set hours",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Off => "Only when you turn it on",
            Self::Sun => "On at dusk, off at dawn",
            Self::Custom => "Warm the screen during set hours",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherHour {
    pub label: String,
    pub temp_c: i16,
    pub temp_f: i16,
    pub code: u16,
    pub is_day: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherDay {
    pub label: String,
    pub high_c: i16,
    pub high_f: i16,
    pub low_c: i16,
    pub low_f: i16,
    pub code: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherReport {
    pub temp_c: i16,
    pub temp_f: i16,
    pub code: u16,
    pub is_day: bool,
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub high_c: Option<i16>,
    #[serde(default)]
    pub high_f: Option<i16>,
    #[serde(default)]
    pub low_c: Option<i16>,
    #[serde(default)]
    pub low_f: Option<i16>,
    #[serde(default)]
    pub hours: Vec<WeatherHour>,
    #[serde(default)]
    pub days: Vec<WeatherDay>,
}

impl WeatherReport {
    pub fn from_info(info: &WeatherInfo, place: impl Into<String>) -> Self {
        Self {
            temp_c: info.temp_c,
            temp_f: info.temp_f,
            code: info.code,
            is_day: info.is_day,
            place: place.into(),
            high_c: None,
            high_f: None,
            low_c: None,
            low_f: None,
            hours: Vec::new(),
            days: Vec::new(),
        }
    }

    pub fn desc_for_code(code: u16) -> &'static str {
        // Bands follow Lucid `WeatherSource.descFor` thresholds; the
        // wording stays Bwliss's.
        match code {
            0 => "Clear sky",
            1 => "Mainly clear",
            2 => "Partly cloudy",
            3 => "Overcast",
            4..=48 => "Fog",
            49..=57 => "Drizzle",
            58..=67 => "Rain",
            68..=77 => "Snow",
            78..=82 => "Rain showers",
            83..=86 => "Snow showers",
            87..=99 => "Thunderstorm",
            _ => "Cloudy",
        }
    }

    pub fn icon_for_code(code: u16, is_day: bool) -> &'static str {
        weather_kind(code).icon_name(!is_day)
    }

    pub fn glyph(&self) -> &'static str {
        Self::icon_for_code(self.code, self.is_day)
    }

    pub fn temp_text(c: i16, f: i16, metric: bool) -> String {
        if metric {
            format!("{c}°")
        } else {
            format!("{f}°")
        }
    }

    pub fn high_low_text(&self, metric: bool) -> Option<String> {
        match (
            self.high_c.or(self
                .high_f
                .map(|f| ((f - 32) as f32 * 5.0 / 9.0).round() as i16)),
            self.low_c.or(self
                .low_f
                .map(|f| ((f - 32) as f32 * 5.0 / 9.0).round() as i16)),
        ) {
            (Some(high), Some(low)) => {
                if metric {
                    Some(format!("{high}° / {low}°"))
                } else {
                    let high = self
                        .high_f
                        .unwrap_or(((high as f32) * 9.0 / 5.0 + 32.0).round() as i16);
                    let low = self
                        .low_f
                        .unwrap_or(((low as f32) * 9.0 / 5.0 + 32.0).round() as i16);
                    Some(format!("{high}° / {low}°"))
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NetworkStats {
    #[serde(default)]
    pub interface: String,
    #[serde(default)]
    pub rx_bytes: u64,
    #[serde(default)]
    pub tx_bytes: u64,
    #[serde(default)]
    pub down_bps: u64,
    #[serde(default)]
    pub up_bps: u64,
    #[serde(default)]
    pub down_history: Vec<u64>,
    #[serde(default)]
    pub up_history: Vec<u64>,
}

impl NetworkStats {
    pub const HISTORY_LEN: usize = 60;

    pub fn push_sample(&mut self, down_bps: u64, up_bps: u64) {
        self.down_bps = down_bps;
        self.up_bps = up_bps;
        push_bounded(&mut self.down_history, down_bps, Self::HISTORY_LEN);
        push_bounded(&mut self.up_history, up_bps, Self::HISTORY_LEN);
    }

    pub fn rate_text(bps: u64) -> String {
        Self::format_rate(bps)
    }

    pub fn format_rate(bytes_per_sec: u64) -> String {
        let kb = bytes_per_sec as f64 / 1024.0;
        if kb < 1000.0 {
            format!("{kb:.0} KB/s")
        } else {
            format!("{:.1} MB/s", kb / 1024.0)
        }
    }
}

fn push_bounded(list: &mut Vec<u64>, value: u64, max: usize) {
    if max == 0 {
        return;
    }
    if list.len() >= max {
        let drop = list.len() + 1 - max;
        list.drain(..drop);
    }
    list.push(value);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgendaEntry {
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub live: bool,
}

impl AgendaEntry {
    pub fn new(
        icon: impl Into<String>,
        title: impl Into<String>,
        when: impl Into<String>,
        subtitle: impl Into<String>,
        live: bool,
    ) -> Self {
        Self {
            icon: icon.into(),
            title: title.into(),
            when: when.into(),
            subtitle: subtitle.into(),
            live,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlCentreTarget {
    Main(ControlCentreHit),
    Outside,
    Panel,
    Back,
    SubviewToggle,
    Slider(ControlCentreSlider),
    SliderIcon(ControlCentreSlider),
    WifiScan,
    WifiNetwork(usize),
    WifiConnect(usize),
    WifiDisconnect(usize),
    WifiForget(usize),
    WifiPasswordField,
    WifiPasswordSubmit,
    WifiPasswordCancel,
    WifiPasswordReveal,
    BluetoothScan,
    BluetoothDevice(usize),
    BluetoothPair(usize),
    BluetoothConnect(usize),
    BluetoothDisconnect(usize),
    BluetoothForget(usize),
    AudioSink(usize),
    PowerAction(PowerActionKind),
    PowerProfile(PowerProfile),
    NightLightSchedule(NightLightSchedule),
    OpenView(ControlCentreView),
    MainBlock(ControlCentreBlockKind),
    CustomTile(usize),
    OpenSettings,
    Studio(super::studio::StudioAction),
}

impl ControlCentreTarget {
    pub fn is_control(&self) -> bool {
        !matches!(self, Self::Outside | Self::Panel)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioVolumeTarget {
    MasterSink,
    MasterSource,
    Sink(String),
    Stream(String),
}

impl AudioVolumeTarget {
    pub fn node(&self) -> &str {
        match self {
            Self::MasterSink => "@DEFAULT_AUDIO_SINK@",
            Self::MasterSource => "@DEFAULT_AUDIO_SOURCE@",
            Self::Sink(id) | Self::Stream(id) => id.as_str(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlCentreCommand {
    WifiRadio(bool),
    BluetoothPowered(bool),
    WifiScan,
    WifiConnect {
        ssid: String,
        password: Option<String>,
        hidden: bool,
    },
    WifiDisconnect {
        ssid: String,
    },
    WifiForget {
        ssid: String,
    },
    WifiSetAutoconnect {
        ssid: String,
        enabled: bool,
    },
    BluetoothScan(bool),
    BluetoothPair {
        address: String,
    },
    BluetoothConnect {
        address: String,
    },
    BluetoothDisconnect {
        address: String,
    },
    BluetoothForget {
        address: String,
    },
    AudioSetDefaultSink {
        id: String,
        name: String,
    },
    VolumeSet {
        target: AudioVolumeTarget,
        percent: u8,
    },
    VolumeMute {
        target: AudioVolumeTarget,
        muted: bool,
    },
    PowerAction(PowerActionKind),
    SetPowerProfile(PowerProfile),
    SetBrightness(u8),
    SetNightLight {
        active: bool,
        temperature_k: u16,
    },
    SetNightLightSchedule(NightLightSchedule),
    SetAirplane(bool),
    RunCustomTile {
        command: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlCentreKey {
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Escape,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ControlCentreKeyOutcome {
    pub handled: bool,
    pub close: bool,
    pub changed: bool,
    pub activated: Option<ControlCentreTarget>,
    pub command: Option<ControlCentreCommand>,
}

impl ControlCentreModel {
    pub fn open_view(&mut self, view: ControlCentreView) {
        if self.view == view {
            return;
        }
        self.previous_scroll = self.scroll;
        self.scroll = 0.0;
        self.view = view;
        self.hover = None;
        self.pressed = None;
        self.hover_target = None;
        self.pressed_target = None;
        self.focus = None;
        self.dragging_ext = None;
        self.studio_drag = None;
        self.close_studio_tools();
        if view != ControlCentreView::Wifi {
            self.wifi_password = None;
        }
        if view != ControlCentreView::Power {
            self.power_armed = None;
        }
    }

    /// Returns to the main view; `false` when already there.
    pub fn back(&mut self) -> bool {
        if self.view == ControlCentreView::Main {
            return false;
        }
        self.open_view(ControlCentreView::Main);
        true
    }

    /// Loads the persisted PanelStudio layout (Bwliss JSON, then preferences
    /// extra, then Lucid prefs read-only) and syncs custom tile states.
    pub fn reload_panel_config(&mut self) {
        self.panel = PanelConfig::load_default();
        self.custom_tile_states
            .resize(self.panel.tiles.len(), false);
        if let Some(selected) = self.studio_selected {
            if selected >= self.panel.blocks.len() {
                self.studio_selected = None;
            }
        }
    }

    pub fn wifi_subview_on(&self) -> bool {
        self.wifi_checked()
    }

    pub fn bluetooth_subview_on(&self) -> bool {
        self.bluetooth_checked()
    }

    pub fn night_light_slider_percent(&self) -> u8 {
        let span = self
            .night_light_max_temp
            .saturating_sub(self.night_light_min_temp)
            .max(1) as f32;
        let pos = (self.night_light_max_temp as f32 - self.night_light_temperature as f32) / span;
        (pos.clamp(0.0, 1.0) * 100.0).round() as u8
    }

    pub fn night_light_temp_for_percent(&self, percent: u8) -> u16 {
        let min = self.night_light_min_temp;
        let max = self.night_light_max_temp.max(min);
        let span = (max - min) as f32;
        let f = (percent.min(100) as f32 / 100.0).clamp(0.0, 1.0);
        let k = max as f32 - f * span;
        ((k / 100.0).round() as u16)
            .saturating_mul(100)
            .clamp(min, max)
    }

    pub fn active_power_profiles(&self) -> Vec<PowerProfile> {
        if self.power_profiles.is_empty() {
            PowerProfile::default_profiles().to_vec()
        } else {
            self.power_profiles.clone()
        }
    }

    pub fn slider_value(&self, slider: ControlCentreSlider) -> Option<u8> {
        match slider {
            ControlCentreSlider::Volume => Some(self.volume_percent.min(100)),
            ControlCentreSlider::Mic => Some(self.mic_percent.min(100)),
            ControlCentreSlider::Brightness => Some(self.brightness_percent.min(100)),
            ControlCentreSlider::NightLightTemperature => Some(self.night_light_slider_percent()),
            ControlCentreSlider::Sink(index) => {
                self.audio_outputs.get(index).map(|s| s.volume.min(100))
            }
            ControlCentreSlider::Stream(index) => {
                self.audio_streams.get(index).map(|s| s.volume.min(100))
            }
        }
    }

    pub fn slider_is_muted(&self, slider: ControlCentreSlider) -> Option<bool> {
        match slider {
            ControlCentreSlider::Volume => Some(self.volume_muted),
            ControlCentreSlider::Mic => Some(self.mic_muted),
            ControlCentreSlider::Brightness | ControlCentreSlider::NightLightTemperature => None,
            ControlCentreSlider::Sink(index) => self.audio_outputs.get(index).map(|s| s.muted),
            ControlCentreSlider::Stream(index) => self.audio_streams.get(index).map(|s| s.muted),
        }
    }

    /// Mutates the model's slider value and returns the command to run.
    pub fn set_slider_percent(
        &mut self,
        slider: ControlCentreSlider,
        percent: u8,
    ) -> Option<ControlCentreCommand> {
        let percent = percent.min(100);
        match slider {
            ControlCentreSlider::Volume => {
                self.volume_percent = percent;
                if self.volume_muted {
                    self.volume_muted = false;
                }
                Some(ControlCentreCommand::VolumeSet {
                    target: AudioVolumeTarget::MasterSink,
                    percent,
                })
            }
            ControlCentreSlider::Mic => {
                self.mic_percent = percent;
                if self.mic_muted {
                    self.mic_muted = false;
                }
                Some(ControlCentreCommand::VolumeSet {
                    target: AudioVolumeTarget::MasterSource,
                    percent,
                })
            }
            ControlCentreSlider::Brightness => {
                self.brightness_percent = percent;
                Some(ControlCentreCommand::SetBrightness(percent))
            }
            ControlCentreSlider::NightLightTemperature => {
                self.night_light_temperature = self.night_light_temp_for_percent(percent);
                if self.night_light_active {
                    Some(ControlCentreCommand::SetNightLight {
                        active: true,
                        temperature_k: self.night_light_temperature,
                    })
                } else {
                    None
                }
            }
            ControlCentreSlider::Sink(index) => {
                let sink = self.audio_outputs.get_mut(index)?;
                sink.volume = percent;
                let id = sink.id.clone();
                Some(ControlCentreCommand::VolumeSet {
                    target: AudioVolumeTarget::Sink(id),
                    percent,
                })
            }
            ControlCentreSlider::Stream(index) => {
                let stream = self.audio_streams.get_mut(index)?;
                stream.volume = percent;
                let id = stream.id.clone();
                Some(ControlCentreCommand::VolumeSet {
                    target: AudioVolumeTarget::Stream(id),
                    percent,
                })
            }
        }
    }

    /// Clears the active slider drag (call on pointer release/cancel).
    pub fn finish_slider_drag(&mut self) {
        self.dragging = None;
        self.dragging_ext = None;
    }

    /// Toggles mute for slider icons (master volume/mic, sink, stream).
    pub fn toggle_slider_mute(
        &mut self,
        slider: ControlCentreSlider,
    ) -> Option<ControlCentreCommand> {
        match slider {
            ControlCentreSlider::Volume => {
                self.volume_muted = !self.volume_muted;
                Some(ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSink,
                    muted: self.volume_muted,
                })
            }
            ControlCentreSlider::Mic => {
                self.mic_muted = !self.mic_muted;
                Some(ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::MasterSource,
                    muted: self.mic_muted,
                })
            }
            ControlCentreSlider::Sink(index) => {
                let sink = self.audio_outputs.get_mut(index)?;
                sink.muted = !sink.muted;
                let muted = sink.muted;
                let id = sink.id.clone();
                Some(ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::Sink(id),
                    muted,
                })
            }
            ControlCentreSlider::Stream(index) => {
                let stream = self.audio_streams.get_mut(index)?;
                stream.muted = !stream.muted;
                let muted = stream.muted;
                let id = stream.id.clone();
                Some(ControlCentreCommand::VolumeMute {
                    target: AudioVolumeTarget::Stream(id),
                    muted,
                })
            }
            ControlCentreSlider::Brightness | ControlCentreSlider::NightLightTemperature => None,
        }
    }

    pub fn custom_tile_text_edit(&self) -> Option<glint::text_input::TextEdit> {
        let editor = self.studio_tile_editor.as_ref()?;
        let tile = self.panel.tiles.get(editor.tile_index)?;
        let value = match editor.field {
            super::CustomTileField::Label => &tile.label,
            super::CustomTileField::Icon => &tile.icon,
            super::CustomTileField::OnCommand => &tile.on_command,
            super::CustomTileField::OffCommand => &tile.off_command,
            super::CustomTileField::StatusCommand => &tile.status_command,
        };
        let cursor = editor.cursor.min(value.len());
        let anchor = editor.anchor.min(value.len());
        Some(glint::text_input::TextEdit::from_parts_with_history(
            value.clone(),
            cursor,
            anchor,
            editor.history.clone(),
        ))
    }

    pub fn store_custom_tile_text_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (value, cursor, anchor) = edit.into_parts();
        let Some(editor) = self.studio_tile_editor.as_mut() else {
            return false;
        };
        let Some(tile) = self.panel.tiles.get_mut(editor.tile_index) else {
            return false;
        };
        let slot = match editor.field {
            super::CustomTileField::Label => &mut tile.label,
            super::CustomTileField::Icon => &mut tile.icon,
            super::CustomTileField::OnCommand => &mut tile.on_command,
            super::CustomTileField::OffCommand => &mut tile.off_command,
            super::CustomTileField::StatusCommand => &mut tile.status_command,
        };
        let changed = *slot != value;
        *slot = value;
        editor.cursor = cursor;
        editor.anchor = anchor;
        editor.history = history;
        if changed {
            self.save_studio_panel("Saved tile");
        }
        changed
    }

    pub fn save_studio_panel(&mut self, ok_notice: &str) {
        // Model tests exercise real edit actions. Only the application may
        // persist those actions to the signed-in user's configuration.
        #[cfg(not(test))]
        if let Err(err) = self.panel.save_default() {
            self.studio_notice = Some(format!("Could not save layout: {err}"));
            return;
        }
        self.studio_notice = Some(ok_notice.to_owned());
    }

    pub(super) fn push_studio_undo(&mut self, snapshot: super::PanelConfig) {
        const MAX_UNDO: usize = 32;
        if self.studio_undo.len() >= MAX_UNDO {
            self.studio_undo.remove(0);
        }
        self.studio_undo.push(snapshot);
        self.studio_redo.clear();
    }

    pub fn password_edit(&self) -> Option<glint::text_input::TextEdit> {
        let prompt = self.wifi_password.as_ref()?;
        Some(glint::text_input::TextEdit::from_parts_with_history(
            prompt.input.clone(),
            prompt.input_cursor,
            prompt.input_anchor,
            prompt.input_history.clone(),
        ))
    }

    pub fn store_password_edit(&mut self, edit: glint::text_input::TextEdit) -> bool {
        let history = edit.history();
        let (input, cursor, anchor) = edit.into_parts();
        let Some(prompt) = self.wifi_password.as_mut() else {
            return false;
        };
        let changed = input != prompt.input;
        prompt.input = input;
        prompt.input_cursor = cursor;
        prompt.input_anchor = anchor;
        prompt.input_history = history;
        if changed {
            prompt.error = None;
        }
        changed
    }

    pub fn set_password_input(&mut self, text: impl Into<String>) -> bool {
        let Some(prompt) = self.wifi_password.as_mut() else {
            return false;
        };
        prompt.input = text
            .into()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        prompt.input_cursor = prompt.input.len();
        prompt.input_anchor = prompt.input_cursor;
        prompt.input_history = glint::text_input::TextEditHistory::default();
        prompt.error = None;
        true
    }

    pub fn push_password_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let Some(prompt) = self.wifi_password.as_mut() else {
            return false;
        };
        if prompt.input.chars().count() < 128 {
            prompt.input.push(ch);
            prompt.input_cursor = prompt.input.len();
            prompt.input_anchor = prompt.input_cursor;
        }
        prompt.error = None;
        true
    }

    pub fn pop_password_char(&mut self) -> bool {
        let Some(prompt) = self.wifi_password.as_mut() else {
            return false;
        };
        prompt.input.pop();
        prompt.input_cursor = prompt.input.len();
        prompt.input_anchor = prompt.input_cursor;
        true
    }

    pub fn submit_password(&mut self) -> Option<ControlCentreCommand> {
        self.activate_target(ControlCentreTarget::WifiPasswordSubmit)
    }

    /// Pure state transition for a clicked control. Mutates optimistic state
    /// and returns a command for the caller to spawn in the background.
    pub fn activate_target(&mut self, target: ControlCentreTarget) -> Option<ControlCentreCommand> {
        match target {
            ControlCentreTarget::Main(hit) => self.activate_main_hit(hit),
            ControlCentreTarget::Outside | ControlCentreTarget::Panel => None,
            ControlCentreTarget::Back => {
                self.back();
                None
            }
            ControlCentreTarget::SubviewToggle => match self.view {
                ControlCentreView::Wifi => {
                    let desired = !self.wifi_checked();
                    if self.wifi_wired {
                        return None;
                    }
                    self.wifi_enabled = Some(desired);
                    Some(ControlCentreCommand::WifiRadio(desired))
                }
                ControlCentreView::Bluetooth => {
                    let desired = !self.bluetooth_checked();
                    self.bluetooth_enabled = Some(desired);
                    Some(ControlCentreCommand::BluetoothPowered(desired))
                }
                ControlCentreView::NightLight => {
                    self.night_light_active = !self.night_light_active;
                    Some(ControlCentreCommand::SetNightLight {
                        active: self.night_light_active,
                        temperature_k: self.night_light_temperature,
                    })
                }
                _ => None,
            },
            ControlCentreTarget::Slider(slider) => {
                if let Some(kind) = slider.as_kind() {
                    self.dragging = Some(kind);
                } else {
                    self.dragging_ext = Some(slider);
                }
                None
            }
            ControlCentreTarget::SliderIcon(slider) => self.toggle_slider_mute(slider),
            ControlCentreTarget::WifiScan => {
                self.wifi_scanning = true;
                self.wifi_error = None;
                Some(ControlCentreCommand::WifiScan)
            }
            ControlCentreTarget::WifiNetwork(index) => {
                let network = self.wifi_networks.get(index)?.clone();
                if network.connected {
                    self.wifi_networks[index].connected = false;
                    return Some(ControlCentreCommand::WifiDisconnect { ssid: network.ssid });
                }
                if network.secured && !network.known {
                    self.wifi_password = Some(WifiPasswordPrompt::new(network.ssid));
                    self.focus = Some(ControlCentreTarget::WifiPasswordField);
                    return None;
                }
                self.connect_wifi_index(index, None)
            }
            ControlCentreTarget::WifiConnect(index) => {
                let network = self.wifi_networks.get(index)?.clone();
                if network.secured && !network.known && self.wifi_password.is_none() {
                    self.wifi_password = Some(WifiPasswordPrompt::new(network.ssid));
                    self.focus = Some(ControlCentreTarget::WifiPasswordField);
                    return None;
                }
                self.connect_wifi_index(index, None)
            }
            ControlCentreTarget::WifiDisconnect(index) => {
                let network = self.wifi_networks.get_mut(index)?;
                network.connected = false;
                network.connecting = false;
                let ssid = network.ssid.clone();
                if self.wifi_connecting.as_deref() == Some(ssid.as_str()) {
                    self.wifi_connecting = None;
                }
                Some(ControlCentreCommand::WifiDisconnect { ssid })
            }
            ControlCentreTarget::WifiForget(index) => {
                let network = self.wifi_networks.get_mut(index)?;
                network.known = false;
                network.connected = false;
                network.auto_connect = false;
                let ssid = network.ssid.clone();
                Some(ControlCentreCommand::WifiForget { ssid })
            }
            ControlCentreTarget::WifiPasswordField => {
                self.focus = Some(ControlCentreTarget::WifiPasswordField);
                None
            }
            ControlCentreTarget::WifiPasswordSubmit => {
                let prompt = self.wifi_password.clone()?;
                if prompt.input.is_empty() {
                    if let Some(prompt) = self.wifi_password.as_mut() {
                        prompt.error = Some("Enter the password.".to_owned());
                    }
                    return None;
                }
                let ssid = prompt.ssid.clone();
                let hidden = prompt.hidden;
                self.wifi_password = None;
                if let Some(index) = self.wifi_networks.iter().position(|n| n.ssid == ssid) {
                    return self
                        .connect_wifi_index(index, Some(prompt.input.clone()))
                        .or_else(|| {
                            Some(ControlCentreCommand::WifiConnect {
                                ssid: ssid.clone(),
                                password: Some(prompt.input.clone()),
                                hidden,
                            })
                        });
                }
                Some(ControlCentreCommand::WifiConnect {
                    ssid,
                    password: Some(prompt.input),
                    hidden,
                })
            }
            ControlCentreTarget::WifiPasswordCancel => {
                self.wifi_password = None;
                None
            }
            ControlCentreTarget::WifiPasswordReveal => {
                if let Some(prompt) = self.wifi_password.as_mut() {
                    prompt.reveal = !prompt.reveal;
                }
                None
            }
            ControlCentreTarget::BluetoothScan => {
                self.bluetooth_discovering = !self.bluetooth_discovering;
                Some(ControlCentreCommand::BluetoothScan(
                    self.bluetooth_discovering,
                ))
            }
            ControlCentreTarget::BluetoothDevice(index) => {
                let device = self.bluetooth_devices.get(index)?;
                if !device.paired {
                    self.activate_target(ControlCentreTarget::BluetoothPair(index))
                } else if device.connected {
                    self.activate_target(ControlCentreTarget::BluetoothDisconnect(index))
                } else {
                    self.activate_target(ControlCentreTarget::BluetoothConnect(index))
                }
            }
            ControlCentreTarget::BluetoothPair(index) => {
                let device = self.bluetooth_devices.get_mut(index)?;
                device.pairing = true;
                device.connecting = false;
                Some(ControlCentreCommand::BluetoothPair {
                    address: device.address.clone(),
                })
            }
            ControlCentreTarget::BluetoothConnect(index) => {
                let device = self.bluetooth_devices.get_mut(index)?;
                device.connected = false;
                device.connecting = true;
                Some(ControlCentreCommand::BluetoothConnect {
                    address: device.address.clone(),
                })
            }
            ControlCentreTarget::BluetoothDisconnect(index) => {
                let device = self.bluetooth_devices.get_mut(index)?;
                device.connected = false;
                device.connecting = false;
                Some(ControlCentreCommand::BluetoothDisconnect {
                    address: device.address.clone(),
                })
            }
            ControlCentreTarget::BluetoothForget(index) => {
                let device = self.bluetooth_devices.get_mut(index)?;
                device.paired = false;
                device.connected = false;
                device.connecting = false;
                Some(ControlCentreCommand::BluetoothForget {
                    address: device.address.clone(),
                })
            }
            ControlCentreTarget::AudioSink(index) => {
                for (i, sink) in self.audio_outputs.iter_mut().enumerate() {
                    sink.is_default = i == index;
                }
                let sink = self.audio_outputs.get(index)?;
                Some(ControlCentreCommand::AudioSetDefaultSink {
                    id: sink.id.clone(),
                    name: sink.name.clone(),
                })
            }
            ControlCentreTarget::PowerAction(action) => {
                if action.requires_confirm() && self.power_armed != Some(action) {
                    self.power_armed = Some(action);
                    return None;
                }
                self.power_armed = None;
                Some(ControlCentreCommand::PowerAction(action))
            }
            ControlCentreTarget::PowerProfile(profile) => {
                let available = self.active_power_profiles();
                if !available.contains(&profile) || self.power_profile == profile {
                    return None;
                }
                self.power_profile = profile;
                Some(ControlCentreCommand::SetPowerProfile(profile))
            }
            ControlCentreTarget::NightLightSchedule(schedule) => {
                self.night_light_schedule = schedule;
                Some(ControlCentreCommand::SetNightLightSchedule(schedule))
            }
            ControlCentreTarget::OpenView(view) => {
                self.open_view(view);
                None
            }
            ControlCentreTarget::MainBlock(kind) => {
                if let Some(view) = ControlCentreView::for_block(kind) {
                    self.open_view(view);
                }
                None
            }
            ControlCentreTarget::CustomTile(index) => {
                let builtin_key = self
                    .panel
                    .tiles
                    .get(index)
                    .filter(|tile| !tile.custom)
                    .map(|tile| tile.key.clone());
                match builtin_key.as_deref() {
                    Some("awake") => {
                        self.keep_awake = !self.keep_awake;
                        return None;
                    }
                    Some("dark") => {
                        self.dark_mode = !self.dark_mode;
                        return None;
                    }
                    Some("airplane") => {
                        self.airplane_mode = !self.airplane_mode;
                        return Some(ControlCentreCommand::SetAirplane(self.airplane_mode));
                    }
                    Some("location") => {
                        self.gps_enabled = !self.gps_enabled;
                        return None;
                    }
                    Some(
                        "capture" | "record" | "picker" | "keyboard" | "timer" | "session"
                        | "stopwatch" | "screenshot" | "ocr" | "overview" | "settings" | "keybinds",
                    ) => return None,
                    _ => {}
                }
                if self.custom_tile_states.len() < self.panel.tiles.len() {
                    self.custom_tile_states
                        .resize(self.panel.tiles.len(), false);
                }
                let state = self.custom_tile_states.get(index).copied().unwrap_or(false);
                let next = !state;
                let cmd = self.panel.custom_tile_command(index, next);
                if let Some(slot) = self.custom_tile_states.get_mut(index) {
                    *slot = next;
                }
                cmd.map(|command| ControlCentreCommand::RunCustomTile { command })
            }
            ControlCentreTarget::OpenSettings => None,
            ControlCentreTarget::Studio(action) => {
                let active_tile = self
                    .studio_selected_tile
                    .and_then(|i| self.panel.tiles.get(i))
                    .map(|tile| tile.key.clone());
                let previous_tiles = self.panel.tiles.clone();
                match action {
                    super::StudioAction::SelectBlock(index) => self.select_studio_block(index),
                    super::StudioAction::ToggleLibrary => {
                        let open = !self.studio_library;
                        self.close_studio_tools();
                        self.studio_library = open;
                        if open && self.studio_tab == super::StudioTab::Tiles {
                            self.studio_tile_scroll = 0;
                            self.studio_tile_scroll_target = 0.0;
                            self.studio_tile_scroll_px = 0.0;
                        }
                    }
                    super::StudioAction::SetTab(tab) => {
                        self.studio_tab = tab;
                        self.studio_tile_editor = None;
                        if tab == super::StudioTab::Tiles {
                            self.studio_tile_scroll = 0;
                            self.studio_tile_scroll_target = 0.0;
                            self.studio_tile_scroll_px = 0.0;
                        }
                    }
                    super::StudioAction::OpenProperties(index) => {
                        if let Some(kind) = self.panel.blocks.get(index).copied() {
                            self.close_studio_tools();
                            self.select_studio_block(index);
                            self.studio_properties = Some(kind);
                        }
                    }
                    super::StudioAction::CloseTools => self.close_studio_tools(),
                    super::StudioAction::ScrollTiles(delta) => {
                        let max_scroll = self.panel.tiles.len().saturating_sub(6);
                        let step_px = 37.0_f32;
                        if delta < 0 {
                            self.studio_tile_scroll = self
                                .studio_tile_scroll
                                .saturating_sub(delta.unsigned_abs() as usize);
                            self.studio_tile_scroll_target = (self.studio_tile_scroll_target
                                - (delta.unsigned_abs() as f32) * step_px)
                                .max(0.0);
                        } else {
                            self.studio_tile_scroll =
                                (self.studio_tile_scroll + delta as usize).min(max_scroll);
                            self.studio_tile_scroll_target =
                                self.studio_tile_scroll_target + (delta as f32) * step_px;
                        }
                    }
                    super::StudioAction::Undo => {
                        if let Some(prev) = self.studio_undo.pop() {
                            self.studio_redo.push(self.panel.clone());
                            self.panel = prev;
                            self.studio_tile_editor = None;
                            if self
                                .studio_selected
                                .is_some_and(|i| i >= self.panel.blocks.len())
                            {
                                self.studio_selected = (!self.panel.blocks.is_empty()).then_some(0);
                            }
                            self.save_studio_panel("Undid change");
                        }
                    }
                    super::StudioAction::Redo => {
                        if let Some(next) = self.studio_redo.pop() {
                            self.studio_undo.push(self.panel.clone());
                            self.panel = next;
                            self.studio_tile_editor = None;
                            if self
                                .studio_selected
                                .is_some_and(|i| i >= self.panel.blocks.len())
                            {
                                self.studio_selected = (!self.panel.blocks.is_empty()).then_some(0);
                            }
                            self.save_studio_panel("Redid change");
                        }
                    }
                    super::StudioAction::EditCustomTile(index) => {
                        if let Some(tile) = self.panel.tiles.get(index).filter(|t| t.custom) {
                            self.studio_tab = super::StudioTab::Tiles;
                            if !self.studio_library && self.studio_properties.is_none() {
                                self.studio_library = true;
                            }
                            self.studio_tile_editor =
                                Some(super::CustomTileEditorState::new(index, tile.label.len()));
                        }
                    }
                    super::StudioAction::CloseCustomTileEditor => {
                        self.studio_tile_editor = None;
                    }
                    super::StudioAction::FocusCustomTileField(field) => {
                        if let Some(editor) = self.studio_tile_editor.as_mut() {
                            if let Some(tile) = self.panel.tiles.get(editor.tile_index) {
                                let len = match field {
                                    super::CustomTileField::Label => tile.label.len(),
                                    super::CustomTileField::Icon => tile.icon.len(),
                                    super::CustomTileField::OnCommand => tile.on_command.len(),
                                    super::CustomTileField::OffCommand => tile.off_command.len(),
                                    super::CustomTileField::StatusCommand => {
                                        tile.status_command.len()
                                    }
                                };
                                editor.field = field;
                                editor.cursor = len;
                                editor.anchor = len;
                                editor.history = glint::text_input::TextEditHistory::default();
                            }
                        }
                    }
                    super::StudioAction::PickCustomTileIcon(icon) => {
                        if let Some(editor) = self.studio_tile_editor.as_mut() {
                            let idx = editor.tile_index;
                            if let Some(tile) = self.panel.tiles.get_mut(idx) {
                                tile.icon = icon.to_owned();
                                if editor.field == super::CustomTileField::Icon {
                                    editor.cursor = tile.icon.len();
                                    editor.anchor = editor.cursor;
                                }
                                self.save_studio_panel("Updated tile icon");
                            }
                        }
                    }
                    super::StudioAction::AddCustomTile => {
                        let prev = self.panel.clone();
                        let _ = self.panel.add_custom_tile();
                        let new_idx = self.panel.tiles.len().saturating_sub(1);
                        self.push_studio_undo(prev);
                        self.studio_tab = super::StudioTab::Tiles;
                        if !self.studio_library && self.studio_properties.is_none() {
                            self.studio_library = true;
                        }
                        let len = self.panel.tiles.get(new_idx).map_or(0, |t| t.label.len());
                        self.studio_tile_editor =
                            Some(super::CustomTileEditorState::new(new_idx, len));
                        self.save_studio_panel("Added custom tile");
                    }
                    other => {
                        let prev = self.panel.clone();
                        let changed = super::studio::apply_studio_action(
                            &mut self.panel,
                            &mut self.studio_selected,
                            &other,
                        );
                        if changed && self.panel != prev {
                            self.studio_selected = self
                                .studio_selected
                                .or(Some(0))
                                .filter(|i| *i < self.panel.blocks.len());
                            self.push_studio_undo(prev);
                            if self
                                .studio_tile_editor
                                .as_ref()
                                .is_some_and(|e| e.tile_index >= self.panel.tiles.len())
                            {
                                self.studio_tile_editor = None;
                            }
                            self.save_studio_panel("Saved");
                        }
                    }
                }
                if self
                    .studio_properties
                    .is_some_and(|kind| !self.panel.blocks.contains(&kind))
                {
                    self.close_studio_tools();
                }
                if previous_tiles != self.panel.tiles {
                    // State belongs to the tile key, even across moves and undo.
                    self.custom_tile_states = self
                        .panel
                        .tiles
                        .iter()
                        .map(|t| {
                            previous_tiles
                                .iter()
                                .position(|prev| prev.key == t.key)
                                .and_then(|i| self.custom_tile_states.get(i))
                                .copied()
                                .unwrap_or(false)
                        })
                        .collect();
                    self.studio_selected_tile =
                        active_tile.and_then(|key| self.panel.tile_index(&key));
                    self.studio_tile_scroll = self
                        .studio_tile_scroll
                        .min(self.panel.tiles.len().saturating_sub(5));
                }
                None
            }
        }
    }

    fn connect_wifi_index(
        &mut self,
        index: usize,
        password: Option<String>,
    ) -> Option<ControlCentreCommand> {
        for (i, network) in self.wifi_networks.iter_mut().enumerate() {
            network.connecting = i == index;
            if i != index {
                // leave connected state as is; NetworkManager disconnects the old one
            }
        }
        let network = self.wifi_networks.get(index)?;
        let ssid = network.ssid.clone();
        self.wifi_connecting = Some(ssid.clone());
        self.wifi_error = None;
        Some(ControlCentreCommand::WifiConnect {
            ssid,
            password,
            hidden: false,
        })
    }

    fn activate_main_hit(&mut self, hit: ControlCentreHit) -> Option<ControlCentreCommand> {
        match hit {
            ControlCentreHit::Slider(kind) => {
                self.dragging = Some(kind);
                None
            }
            ControlCentreHit::SliderIcon(kind) => {
                self.toggle_slider_mute(ControlCentreSlider::from_kind(kind))
            }
            ControlCentreHit::Tile(tile) => match tile {
                super::ControlTile::Wifi => {
                    let desired = !self.wifi_checked();
                    if self.wifi_wired {
                        return None;
                    }
                    self.wifi_enabled = Some(desired);
                    Some(ControlCentreCommand::WifiRadio(desired))
                }
                super::ControlTile::Bluetooth => {
                    let desired = !self.bluetooth_checked();
                    self.bluetooth_enabled = Some(desired);
                    Some(ControlCentreCommand::BluetoothPowered(desired))
                }
                super::ControlTile::Dnd => {
                    self.dnd = !self.dnd;
                    None
                }
                super::ControlTile::Mic => self.toggle_slider_mute(ControlCentreSlider::Mic),
                super::ControlTile::Sound => self.toggle_slider_mute(ControlCentreSlider::Volume),
            },
            super::ControlCentreHit::Quick(action) => match action {
                // Lucid's header power button opens the power actions view.
                super::QuickAction::PowerOff => {
                    self.open_view(super::ControlCentreView::Power);
                    None
                }
                super::QuickAction::Edit => {
                    self.open_view(super::ControlCentreView::Studio);
                    None
                }
                super::QuickAction::Lock => {
                    Some(ControlCentreCommand::PowerAction(PowerActionKind::Lock))
                }
                super::QuickAction::Suspend => {
                    Some(ControlCentreCommand::PowerAction(PowerActionKind::Suspend))
                }
                super::QuickAction::Configure => None,
            },
            _ => None,
        }
    }

    /// Keyboard navigation for the control centre. Handles Tab/Shift+Tab focus
    /// cycling, arrow adjustment of focused sliders/step controls, Enter/Space
    /// activation and Escape (subview back, or closing the panel from main).
    pub fn handle_key(
        &mut self,
        key: ControlCentreKey,
        layout: &super::ControlCentreLayout,
    ) -> ControlCentreKeyOutcome {
        let mut outcome = ControlCentreKeyOutcome::default();
        match key {
            ControlCentreKey::Escape => {
                outcome.handled = true;
                if self.view != ControlCentreView::Main {
                    self.back();
                    outcome.changed = true;
                } else {
                    outcome.close = true;
                }
                return outcome;
            }
            ControlCentreKey::Tab | ControlCentreKey::BackTab => {
                let targets = super::views::focus_targets(self, layout);
                if targets.is_empty() {
                    return outcome;
                }
                let back = key == ControlCentreKey::BackTab;
                let current = self
                    .focus
                    .as_ref()
                    .and_then(|focus| targets.iter().position(|t| t == focus));
                let next = match (current, back) {
                    (Some(0), true) | (None, true) => targets.len() - 1,
                    (Some(i), true) => i - 1,
                    (Some(i), false) => (i + 1) % targets.len(),
                    (None, false) => 0,
                };
                self.focus = Some(targets[next].clone());
                outcome.handled = true;
                outcome.changed = true;
                return outcome;
            }
            ControlCentreKey::Enter | ControlCentreKey::Space => {
                let target = self.focus.clone();
                if let Some(target) = target {
                    let command = self.activate_target(target.clone());
                    outcome.handled = true;
                    outcome.changed = true;
                    outcome.activated = Some(target);
                    outcome.command = command;
                }
                return outcome;
            }
            ControlCentreKey::Left
            | ControlCentreKey::Right
            | ControlCentreKey::Up
            | ControlCentreKey::Down => {
                let increase = matches!(key, ControlCentreKey::Right | ControlCentreKey::Up);
                let focus = self.focus.clone();
                if let Some(ControlCentreTarget::Slider(slider)) = focus {
                    if let Some(current) = self.slider_value(slider) {
                        let step = match slider {
                            ControlCentreSlider::NightLightTemperature => 5,
                            _ => 5,
                        };
                        let next = if increase {
                            current.saturating_add(step).min(100)
                        } else {
                            current.saturating_sub(step)
                        };
                        if next != current {
                            let command = self.set_slider_percent(slider, next);
                            outcome.handled = true;
                            outcome.changed = true;
                            outcome.command = command;
                        }
                        return outcome;
                    }
                }
                let targets = super::views::focus_targets(self, layout);
                if targets.is_empty() {
                    return outcome;
                }
                let current = self
                    .focus
                    .as_ref()
                    .and_then(|focus| targets.iter().position(|t| t == focus));
                let next = match (current, increase) {
                    (None, true) => 0,
                    (None, false) => targets.len() - 1,
                    (Some(i), true) => (i + 1) % targets.len(),
                    (Some(i), false) => (i + targets.len() - 1) % targets.len(),
                };
                self.focus = Some(targets[next].clone());
                outcome.handled = true;
                outcome.changed = true;
                outcome
            }
        }
    }
}
