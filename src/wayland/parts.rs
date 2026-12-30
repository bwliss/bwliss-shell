// SPDX-License-Identifier: MPL-2.0
//! What the shell does differently when its parts run as separate processes.

use super::*;

const FLAG_CHECK_INTERVAL: Duration = Duration::from_millis(500);

impl App {
    /// Hands `command` to the process that owns it, after putting away this
    /// process's own popups. Returns whether it did.
    pub(super) fn hand_over(&mut self, command: Command) -> bool {
        let target = Part::for_command(&command);
        if part::owns(target) {
            return false;
        }
        let closes = matches!(
            command,
            Command::SettingsClose
                | Command::LauncherClose
                | Command::EmojiClose
                | Command::OverviewClose
                | Command::SessionClose
        );
        if !closes && part::owns(Part::Bar) {
            self.close_control_centre();
            self.close_media_dialog();
            self.close_clock_dialog();
            self.close_tray_overlay();
            if target == Part::Launcher {
                let logo = self.bar_logo_rect().map(|rect| [rect.x, rect.y, rect.w, rect.h]);
                part::publish_rect(part::LOGO, logo);
            }
        }
        part::forward(&command);
        true
    }

    /// Keeps the flags that other processes read, or reads theirs.
    pub(super) fn sync_part_flags(&mut self, now: Instant) {
        if !part::separate() {
            return;
        }
        let publish = if part::owns(Part::Lock) {
            Some((part::LOCKED, self.lockscreen.is_some()))
        } else if part::owns(Part::Overlays) {
            Some((part::CAPTURING, self.capturing_here()))
        } else {
            None
        };
        if let Some((name, on)) = publish {
            if self.part_flag != on {
                self.part_flag = on;
                part::set_flag(name, on);
            }
            return;
        }
        if !part::owns(Part::Bar)
            || now.saturating_duration_since(self.recording_checked) < FLAG_CHECK_INTERVAL
        {
            return;
        }
        self.recording_checked = now;
        let capturing = part::flag(part::CAPTURING);
        if self.part_flag != capturing {
            self.part_flag = capturing;
            self.dirty_bar = true;
            self.dirty_control_centre |= self.control_centre.is_some();
        }
    }

    fn capturing_here(&self) -> bool {
        self.recording.state.active()
            || self.screenshot.is_some()
            || self.screenshot_freeze.is_some()
    }

    /// Whether the screen is being captured, by this process or another.
    pub(super) fn screen_is_captured(&self) -> bool {
        self.capturing_here() || (part::separate() && part::owns(Part::Bar) && self.part_flag)
    }

    pub(super) fn prefs_to_edit(&self) -> Preferences {
        latest_prefs(&self.prefs)
    }

    pub(super) fn open_launcher_with(&mut self, query: &str) {
        if !query.is_empty() && self.hand_over(Command::LauncherQuery(query.to_owned())) {
            return;
        }
        self.open_launcher();
        if !query.is_empty() && part::owns(Part::Launcher) {
            self.launcher_state.set_query(query.to_owned());
            self.sync_launcher_mode_data();
            self.dirty_launcher = true;
        }
    }
}

/// The preferences to change and save. Another process may have saved since this
/// one last looked, so this reads the file again when there are several.
pub(super) fn latest_prefs(known: &Preferences) -> Preferences {
    if part::separate() {
        if let Ok(prefs) = Preferences::load() {
            return prefs;
        }
    }
    known.clone()
}
