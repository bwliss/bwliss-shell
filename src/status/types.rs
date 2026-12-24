// SPDX-License-Identifier: LicenseRef-Unknown
//! Status value types, constants and the command-runner trait.

use super::*;

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(2);
pub const POWER_SUPPLY_ROOT: &str = "/sys/class/power_supply";
pub const BACKLIGHT_ROOT: &str = "/sys/class/backlight";
pub const COMMAND_TIMEOUT: Duration = Duration::from_millis(2500);
pub const COMMAND_WAIT_SLICE: Duration = Duration::from_millis(10);
pub const MAX_COMMAND_OUTPUT: usize = 64 * 1024;

pub use systematics::media::MediaRunner as CommandRunner;
pub use systematics::media::{
    MediaStatus, PlaybackState, MAX_ART_URL_FIELD, MAX_TEXT_FIELD, PLAYERCTL_METADATA_FORMAT,
};
pub use systematics::{
    AudioStatus, BatteryStatus, BluetoothDevice, BluetoothStatus, NetworkKind, NetworkStatus,
};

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
