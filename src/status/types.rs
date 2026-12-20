// SPDX-License-Identifier: LicenseRef-Unknown
//! Status value types, constants and the command-runner trait.

use super::*;

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(2);
pub const POWER_SUPPLY_ROOT: &str = "/sys/class/power_supply";
pub const BACKLIGHT_ROOT: &str = "/sys/class/backlight";
pub const COMMAND_TIMEOUT: Duration = Duration::from_millis(500);
pub const COMMAND_WAIT_SLICE: Duration = Duration::from_millis(10);
pub const MAX_COMMAND_OUTPUT: usize = 64 * 1024;
pub const MAX_TEXT_FIELD: usize = 256;
pub const MAX_ART_URL_FIELD: usize = 2048;
/// `playerctl --format` template used by the status worker. The literal
/// `art=` marker lets the parser separate optional metadata from an artist
/// field that may itself contain tabs in legacy fixtures.
pub const PLAYERCTL_METADATA_FORMAT: &str =
    "{{status}}\t{{playerName}}\t{{title}}\t{{artist}}\tart={{mpris:artUrl}}\tpos={{position}}\tlen={{mpris:length}}";

pub use systematics::{AudioStatus, BatteryStatus, BluetoothStatus, NetworkKind, NetworkStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaStatus {
    pub player: String,
    pub status: PlaybackState,
    pub title: String,
    pub artist: String,
    /// Local or remote MPRIS art URL, sanitized and capped at 2048 chars.
    pub art_url: Option<String>,
    /// Playback position in milliseconds (derived from playerctl microseconds,
    /// truncated with integer division by 1000).
    pub position_ms: Option<u64>,
    /// Track length in milliseconds (derived from `mpris:length` microseconds,
    /// truncated with integer division by 1000).
    pub length_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemStatus {
    pub audio: Option<AudioStatus>,
    /// Default capture source volume/mute (`wpctl get-volume @DEFAULT_AUDIO_SOURCE@`).
    pub mic: Option<AudioStatus>,
    pub network: Option<NetworkStatus>,
    /// Wi-Fi radio state parsed from `nmcli radio wifi`.
    pub wifi_enabled: Option<bool>,
    pub bluetooth: Option<BluetoothStatus>,
    pub battery: Option<BatteryStatus>,
    pub media: Option<MediaStatus>,
}
