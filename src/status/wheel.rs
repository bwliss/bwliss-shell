// SPDX-License-Identifier: LicenseRef-Unknown
//! Smooth wheel volume/seek accumulation and allowlisted wheel commands.

use super::*;

// ---------------------------------------------------------------------------
// Wheel volume/seek helpers
// ---------------------------------------------------------------------------

/// Percentage points moved per whole wheel notch over the media dialog.
pub const WHEEL_VOLUME_STEP_PERCENT: u8 = 5;
/// Milliseconds skipped per whole wheel notch over the progress bar.
pub const WHEEL_SEEK_STEP_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaWheelRegion {
    Volume,
    Seek,
}

/// Accumulates smooth/precision scroll deltas (in notches, positive = up)
/// until at least one whole step is reached. Feed `Axis` values such as
/// `value120 / 120.0` (or `absolute / 120.0`) into [`Self::push`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MediaWheelAccumulator {
    volume_remainder: f32,
    seek_remainder: f32,
}

impl MediaWheelAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.volume_remainder = 0.0;
        self.seek_remainder = 0.0;
    }

    pub fn push(&mut self, region: MediaWheelRegion, delta_notches: f32) -> i8 {
        let remainder = match region {
            MediaWheelRegion::Volume => &mut self.volume_remainder,
            MediaWheelRegion::Seek => &mut self.seek_remainder,
        };
        if !delta_notches.is_finite() {
            return 0;
        }
        let delta = delta_notches.clamp(-32.0, 32.0);
        *remainder = (*remainder + delta).clamp(-32.0, 32.0);
        let steps = remainder.trunc();
        *remainder -= steps;
        steps.clamp(f32::from(i8::MIN), f32::from(i8::MAX)) as i8
    }

    pub fn push_volume(&mut self, delta_notches: f32) -> i8 {
        self.push(MediaWheelRegion::Volume, delta_notches)
    }

    pub fn push_seek(&mut self, delta_notches: f32) -> i8 {
        self.push(MediaWheelRegion::Seek, delta_notches)
    }

    pub fn remainder(&self, region: MediaWheelRegion) -> f32 {
        match region {
            MediaWheelRegion::Volume => self.volume_remainder,
            MediaWheelRegion::Seek => self.seek_remainder,
        }
    }
}

/// Applies whole volume steps to a 0..=100 percentage.
pub fn wheel_volume_target(current_percent: u8, steps: i8) -> u8 {
    let current = i32::from(current_percent.min(100));
    let delta = i32::from(steps) * i32::from(WHEEL_VOLUME_STEP_PERCENT);
    (current + delta).clamp(0, 100) as u8
}

/// Applies whole seek steps to a millisecond position, clamped to the track.
pub fn wheel_seek_target(position_ms: u64, length_ms: Option<u64>, steps: i8) -> u64 {
    let delta = i128::from(steps) * i128::from(WHEEL_SEEK_STEP_MS);
    let raw = i128::from(position_ms) + delta;
    let upper = match length_ms {
        Some(length) if length > 0 => i128::from(length),
        _ => i128::from(u64::MAX),
    };
    raw.clamp(0, upper) as u64
}

/// Allowlisted wheel-driven media actions. No caller text reaches argv.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelCommand {
    /// Sets the active player's MPRIS volume (`playerctl volume 0.00..1.00`).
    PlayerVolume(u8),
    /// Seeks the active player to an absolute position in milliseconds.
    PlayerSeekMs(u64),
    /// Adjusts the default PipeWire/Pulse sink via `wpctl` as a fallback.
    SinkVolume(u8),
}

impl WheelCommand {
    pub const fn program(self) -> &'static str {
        match self {
            Self::PlayerVolume(_) | Self::PlayerSeekMs(_) => "playerctl",
            Self::SinkVolume(_) => "wpctl",
        }
    }

    pub fn args(self) -> Vec<String> {
        match self {
            Self::PlayerVolume(percent) => vec![
                "volume".to_owned(),
                format!("{:.2}", f32::from(percent.min(100)) / 100.0),
            ],
            Self::PlayerSeekMs(ms) => {
                vec!["position".to_owned(), format!("{:.3}", ms as f64 / 1000.0)]
            }
            Self::SinkVolume(percent) => vec![
                "set-volume".to_owned(),
                AudioTarget::Sink.node().to_owned(),
                format!("{:.2}", f32::from(percent.min(100)) / 100.0),
            ],
        }
    }
}

/// Executes an allowlisted wheel command without blocking the UI.
pub fn send_wheel_command(command: WheelCommand) -> bool {
    let args = command.args();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    spawn_detached(command.program(), &refs)
}

/// Convenience helper for wayland axis events over the dialog cover/body:
/// accumulates fractional scroll notches and returns a player volume command
/// once a whole 5% step is crossed. Use [`WheelCommand::SinkVolume`] with
/// [`wheel_volume_target`] via `send_wheel_command` as a sink fallback.
pub fn wheel_volume_step(
    accumulator: &mut MediaWheelAccumulator,
    delta_notches: f32,
    current_percent: u8,
) -> Option<WheelCommand> {
    let steps = accumulator.push_volume(delta_notches);
    (steps != 0).then(|| WheelCommand::PlayerVolume(wheel_volume_target(current_percent, steps)))
}

/// Convenience helper for wayland axis events over the progress bar:
/// accumulates fractional scroll notches and returns the clamped target
/// position plus a playable seek command.
pub fn wheel_seek_step(
    accumulator: &mut MediaWheelAccumulator,
    delta_notches: f32,
    position_ms: u64,
    length_ms: Option<u64>,
) -> Option<(u64, WheelCommand)> {
    let steps = accumulator.push_seek(delta_notches);
    if steps == 0 {
        return None;
    }
    let target = wheel_seek_target(position_ms, length_ms, steps);
    Some((target, WheelCommand::PlayerSeekMs(target)))
}
