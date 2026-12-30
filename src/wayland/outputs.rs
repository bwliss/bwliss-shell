// SPDX-License-Identifier: MPL-2.0
//! Changes refresh rates through `wlr-output-management`.
//!
//! The compositor lists the modes and switches between them. The shell keeps
//! the choice in its preferences and asks for it again when a screen appears.

use super::*;
use bwliss_shell::display::{ScreenMode, SCREEN_MODES_KEY};
use bwliss_shell::shell_prefs::{self, RefreshRow, REFRESH_PREFIX};
use wayland_client::backend::ObjectId;
use wayland_client::globals::GlobalList;
use wayland_client::Dispatch;
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

/// How long a new rate has to be confirmed before the old one returns.
const TRIAL: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(1);
const RETRIES: u8 = 5;
/// A compositor that never answers must not block later changes.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

struct Mode {
    object: ZwlrOutputModeV1,
    mode: ScreenMode,
}

struct Head {
    object: ZwlrOutputHeadV1,
    name: String,
    enabled: bool,
    modes: Vec<Mode>,
    current: Option<ObjectId>,
    restored: bool,
}

impl Head {
    fn current(&self) -> Option<ScreenMode> {
        let current = self.current.as_ref()?;
        self.modes
            .iter()
            .find(|mode| mode.object.id() == *current)
            .map(|mode| mode.mode)
    }
}

#[derive(Clone)]
enum Purpose {
    /// Chosen in Settings; `from` comes back unless it is confirmed.
    Try { from: ScreenMode },
    Restore,
    GoBack,
}

struct Pending {
    config: ZwlrOutputConfigurationV1,
    output: String,
    to: ScreenMode,
    purpose: Purpose,
    since: Instant,
}

struct Trial {
    output: String,
    from: ScreenMode,
    to: ScreenMode,
    until: Instant,
    /// The seconds last shown in the dialog.
    shown: u64,
    /// Attempts left to return to the old rate.
    retries: u8,
}

#[derive(Default)]
pub(super) struct OutputControl {
    manager: Option<ZwlrOutputManagerV1>,
    serial: Option<u32>,
    heads: Vec<Head>,
    pending: Option<Pending>,
    trial: Option<Trial>,
    error: Option<String>,
}

impl OutputControl {
    pub(super) fn bind(globals: &GlobalList, qh: &QueueHandle<App>) -> Self {
        Self {
            manager: globals.bind(qh, 1..=4, ()).ok(),
            ..Self::default()
        }
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn head_mut(&mut self, object: &ZwlrOutputHeadV1) -> Option<&mut Head> {
        self.heads.iter_mut().find(|head| head.object == *object)
    }

    fn mode_mut(&mut self, object: &ZwlrOutputModeV1) -> Option<&mut Mode> {
        self.heads
            .iter_mut()
            .flat_map(|head| &mut head.modes)
            .find(|mode| mode.object == *object)
    }
}

impl App {
    /// Seconds left to confirm a new rate, for the dialog.
    pub(super) fn refresh_trial_seconds(&self) -> u64 {
        self.outputs.trial.as_ref().map_or(0, |trial| trial.shown)
    }

    /// The rate each screen is using, for Settings.
    pub(super) fn refresh_values(&self) -> Vec<(String, String)> {
        let now = |name: &str, mode: ScreenMode| {
            (format!("{REFRESH_PREFIX}{name}"), mode.refresh.to_string())
        };
        if self.outputs.serial.is_some() {
            return self
                .outputs
                .heads
                .iter()
                .filter_map(|head| Some(now(&head.name, head.current()?)))
                .collect();
        }
        self.wl_output_modes()
            .into_iter()
            .map(|(name, mode)| now(&name, mode))
            .collect()
    }

    fn wl_output_modes(&self) -> Vec<(String, ScreenMode)> {
        self.output_state
            .outputs()
            .filter_map(|output| self.output_state.info(&output))
            .filter_map(|info| {
                let mode = info.modes.iter().find(|mode| mode.current)?;
                let name = info.name.clone().unwrap_or_else(|| info.model.clone());
                Some((
                    name,
                    ScreenMode {
                        width: mode.dimensions.0,
                        height: mode.dimensions.1,
                        refresh: mode.refresh_rate,
                    },
                ))
            })
            .collect()
    }

    /// Puts the available rates on the Displays page.
    pub(super) fn publish_refresh_rates(&mut self) {
        let rows: Vec<RefreshRow> = if self.outputs.serial.is_some() {
            self.outputs
                .heads
                .iter()
                .filter(|head| head.enabled)
                .filter_map(|head| {
                    let current = head.current()?;
                    let modes: Vec<ScreenMode> = head.modes.iter().map(|mode| mode.mode).collect();
                    Some(RefreshRow::new(&head.name, current, &modes, true))
                })
                .collect()
        } else {
            self.wl_output_modes()
                .iter()
                .map(|(name, mode)| RefreshRow::new(name, *mode, &[], false))
                .collect()
        };
        if shell_prefs::set_refresh_rows(rows) {
            self.dirty_settings = true;
        }
        self.update_display_cards();
    }

    fn update_display_cards(&mut self) {
        if self.page != SettingsPage::Monitors {
            return;
        }
        let cards = self.settings_status_cards(self.page);
        if let Some(settings) = self.settings.as_mut() {
            settings.status_cards = cards;
            self.dirty_settings = true;
        }
    }

    /// Switches the refresh rate picked in Settings. Returns whether `key` was one.
    pub(super) fn choose_refresh_rate(&mut self, key: &str, choice: &str) -> bool {
        let Some(name) = key.strip_prefix(REFRESH_PREFIX) else {
            return false;
        };
        let Ok(refresh) = choice.parse::<i32>() else {
            return true;
        };
        if self.outputs.pending.is_some() || self.outputs.trial.is_some() {
            return true;
        }
        let from = self
            .outputs
            .heads
            .iter()
            .find(|head| head.name == name)
            .and_then(Head::current);
        if let Some(from) = from.filter(|from| from.refresh != refresh) {
            self.outputs.error = None;
            let to = ScreenMode { refresh, ..from };
            self.request_mode(name.to_owned(), to, Purpose::Try { from });
        }
        true
    }

    fn request_mode(&mut self, output: String, to: ScreenMode, purpose: Purpose) -> bool {
        let (Some(manager), Some(serial)) = (&self.outputs.manager, self.outputs.serial) else {
            return false;
        };
        let target = self
            .outputs
            .heads
            .iter()
            .find(|head| head.name == output && head.enabled)
            .and_then(|head| head.modes.iter().find(|mode| mode.mode == to))
            .map(|mode| mode.object.clone());
        let Some(target) = target else {
            return false;
        };
        let config = manager.create_configuration(serial, &self.qh, ());
        // Leaving a screen out is a protocol error, so all of them are listed.
        for head in &self.outputs.heads {
            if !head.enabled {
                config.disable_head(&head.object);
                continue;
            }
            let change = config.enable_head(&head.object, &self.qh, ());
            if head.name == output {
                change.set_mode(&target);
            }
        }
        config.apply();
        self.outputs.pending = Some(Pending {
            config,
            output,
            to,
            purpose,
            since: Instant::now(),
        });
        true
    }

    fn mode_answered(&mut self, config: &ZwlrOutputConfigurationV1, applied: bool) {
        let Some(pending) = self
            .outputs
            .pending
            .take_if(|pending| pending.config == *config)
        else {
            return;
        };
        self.finish_mode_request(pending, applied);
    }

    fn finish_mode_request(&mut self, pending: Pending, applied: bool) {
        let Pending { output, to, purpose, .. } = pending;
        match (purpose, applied) {
            (Purpose::Try { from }, true) => {
                self.outputs.trial = Some(Trial {
                    output,
                    from,
                    to,
                    until: Instant::now() + TRIAL,
                    shown: TRIAL.as_secs(),
                    retries: RETRIES,
                });
                self.open_keep_refresh_modal(to.rate_label());
            }
            (Purpose::Try { .. }, false) => {
                self.outputs.error = Some(format!("Couldn't switch to {}", to.rate_label()));
            }
            (Purpose::GoBack, true) => self.outputs.trial = None,
            (Purpose::GoBack, false) => {
                if let Some(trial) = self.outputs.trial.as_mut() {
                    trial.until = Instant::now() + RETRY;
                }
            }
            (Purpose::Restore, true) => {}
            (Purpose::Restore, false) => {
                atomical::log_error!("Bwliss: {output} refused its saved {}", to.rate_label());
            }
        }
        self.update_display_cards();
    }

    /// Saves the rate being tried.
    pub(super) fn keep_refresh_rate(&mut self) {
        // An answer still pending means the old rate is already on its way back.
        if self.outputs.pending.is_some() {
            return;
        }
        let Some(trial) = self.outputs.trial.take() else {
            return;
        };
        let mut prefs = self.prefs_to_edit();
        let saved = prefs
            .extra
            .entry(SCREEN_MODES_KEY)
            .or_insert_with(|| serde_json::json!({}));
        if !saved.is_object() {
            *saved = serde_json::json!({});
        }
        saved[&trial.output] = trial.to.to_string().into();
        self.save_preferences_direct(prefs);
    }

    pub(super) fn undo_refresh_rate(&mut self) {
        let Some(trial) = self.outputs.trial.as_mut() else {
            return;
        };
        trial.until = Instant::now() + RETRY;
        let (output, from) = (trial.output.clone(), trial.from);
        self.close_keep_refresh_modal();
        let present = self
            .outputs
            .heads
            .iter()
            .find(|head| head.name == output)
            .map(Head::current);
        match present {
            // Unplugged, or already back.
            None => self.outputs.trial = None,
            Some(current) if current == Some(from) => self.outputs.trial = None,
            Some(_) if self.outputs.pending.is_some() => {}
            Some(_) => {
                let exhausted = self.outputs.trial.as_mut().is_none_or(|trial| {
                    trial.retries = trial.retries.saturating_sub(1);
                    trial.retries == 0
                });
                if exhausted || !self.request_mode(output, from, Purpose::GoBack) {
                    self.outputs.trial = None;
                    self.outputs.error = Some(format!("Couldn't return to {}", from.rate_label()));
                    self.update_display_cards();
                }
            }
        }
    }

    /// Counts a trial down and undoes it when nobody confirms.
    pub(super) fn poll_outputs(&mut self) {
        if let Some(late) = self
            .outputs
            .pending
            .take_if(|pending| pending.since.elapsed() >= ANSWER_TIMEOUT)
        {
            late.config.destroy();
            self.finish_mode_request(late, false);
        }
        let Some(trial) = self.outputs.trial.as_mut() else {
            return;
        };
        let left = trial.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.undo_refresh_rate();
        } else if trial.shown != left.as_secs() + 1 {
            trial.shown = left.as_secs() + 1;
            self.dirty_settings = true;
        }
    }

    /// Asks once for the rate saved for each screen that has appeared.
    fn restore_modes(&mut self) {
        if !part::owns(Part::Settings) {
            return;
        }
        if self.outputs.pending.is_some() || self.outputs.trial.is_some() {
            return;
        }
        let saved = self.prefs.extra.get(SCREEN_MODES_KEY).cloned();
        loop {
            let Some(head) = self
                .outputs
                .heads
                .iter_mut()
                .find(|head| head.enabled && !head.restored && head.current().is_some())
            else {
                return;
            };
            head.restored = true;
            let wanted = saved
                .as_ref()
                .and_then(|saved| saved.get(&head.name)?.as_str()?.parse::<ScreenMode>().ok());
            let (name, current) = (head.name.clone(), head.current());
            if let Some(wanted) = wanted.filter(|wanted| Some(*wanted) != current) {
                // The next `done` continues with the other screens.
                if self.request_mode(name, wanted, Purpose::Restore) {
                    return;
                }
            }
        }
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for App {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => state.outputs.heads.push(Head {
                object: head,
                name: String::new(),
                enabled: false,
                modes: Vec::new(),
                current: None,
                restored: false,
            }),
            zwlr_output_manager_v1::Event::Done { serial } => {
                state.outputs.serial = Some(serial);
                state.publish_refresh_rates();
                state.restore_modes();
            }
            zwlr_output_manager_v1::Event::Finished => {
                state.outputs = OutputControl::default();
                state.close_keep_refresh_modal();
                state.publish_refresh_rates();
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(App, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for App {
    fn event(
        state: &mut Self,
        object: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, zwlr_output_head_v1::Event::Finished) {
            state.outputs.heads.retain(|head| head.object != *object);
            if object.version() >= zwlr_output_head_v1::REQ_RELEASE_SINCE {
                object.release();
            }
            return;
        }
        let Some(head) = state.outputs.head_mut(object) else {
            return;
        };
        match event {
            zwlr_output_head_v1::Event::Name { name } => head.name = name,
            zwlr_output_head_v1::Event::Enabled { enabled } => head.enabled = enabled != 0,
            zwlr_output_head_v1::Event::Mode { mode } => head.modes.push(Mode {
                object: mode,
                mode: ScreenMode::default(),
            }),
            zwlr_output_head_v1::Event::CurrentMode { mode } => head.current = Some(mode.id()),
            _ => {}
        }
    }

    wayland_client::event_created_child!(App, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for App {
    fn event(
        state: &mut Self,
        object: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, zwlr_output_mode_v1::Event::Finished) {
            for head in &mut state.outputs.heads {
                head.modes.retain(|mode| mode.object != *object);
            }
            if object.version() >= zwlr_output_mode_v1::REQ_RELEASE_SINCE {
                object.release();
            }
            return;
        }
        let Some(mode) = state.outputs.mode_mut(object) else {
            return;
        };
        match event {
            zwlr_output_mode_v1::Event::Size { width, height } => {
                mode.mode.width = width;
                mode.mode.height = height;
            }
            zwlr_output_mode_v1::Event::Refresh { refresh } => mode.mode.refresh = refresh,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for App {
    fn event(
        state: &mut Self,
        config: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let applied = matches!(event, zwlr_output_configuration_v1::Event::Succeeded);
        config.destroy();
        state.mode_answered(config, applied);
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &ZwlrOutputConfigurationHeadV1,
        _: zwlr_output_configuration_head_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
