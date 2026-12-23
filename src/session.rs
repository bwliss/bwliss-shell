// SPDX-License-Identifier: LicenseRef-Unknown
//! Session and power menu state, allowlisted commands and scene builder.
//!
//! Mirrors Lucid's `Power.qml`, `Session.qml` (full-screen expressive
//! shapes) and `SessionMenu.qml` (bar pill list/grid). The module is pure
//! except for [`CommandSpec::spawn_detached`]; Wayland/IPC integration calls
//! into [`SessionState`] and executes the returned [`SessionEvent`]s.

use std::io;
use std::process::{Command, Stdio};
use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::{EaseCurve, EaseTween, Rect};
use crate::render::{
    icon_vcenter, line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene,
    TextAnchor,
};

/// Delay between hiding the full-screen menu and running the action, so the
/// compositor can present a clean frame (`runLater` in `Session.qml`).
pub const SESSION_RUN_DELAY_MS: u64 = 260;
/// How long an armed destructive action waits for a second press.
pub const SESSION_CONFIRM_MS: u64 = 4_000;
/// Pill menu confession window (`disarm` in `SessionMenu.qml`).
pub const PILL_CONFIRM_MS: u64 = 3_000;

const FULLSCREEN_ENTER_MS: f32 = 320.0;
const FULLSCREEN_EXIT_MS: f32 = 140.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionAction {
    Lock,
    Suspend,
    Hibernate,
    Logout,
    Reboot,
    Shutdown,
}

impl SessionAction {
    /// Full-screen session menu, in `Session.qml` order.
    pub const FULLSCREEN: [Self; 5] = [
        Self::Lock,
        Self::Suspend,
        Self::Logout,
        Self::Reboot,
        Self::Shutdown,
    ];
    /// All actions known to the pill menu (`SessionMenu.qml` catalogue).
    pub const CATALOGUE: [Self; 6] = [
        Self::Lock,
        Self::Suspend,
        Self::Hibernate,
        Self::Logout,
        Self::Reboot,
        Self::Shutdown,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::Hibernate => "hibernate",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim() {
            "lock" => Some(Self::Lock),
            "suspend" => Some(Self::Suspend),
            "hibernate" => Some(Self::Hibernate),
            "logout" => Some(Self::Logout),
            "reboot" => Some(Self::Reboot),
            "shutdown" => Some(Self::Shutdown),
            _ => None,
        }
    }

    /// Label used by the full-screen `Session.qml` tiles.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Suspend => "Sleep",
            Self::Hibernate => "Hibernate",
            Self::Logout => "Log out",
            Self::Reboot => "Restart",
            Self::Shutdown => "Shut down",
        }
    }

    /// Label used by `Power.qml` / `SessionMenu.qml`.
    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Suspend => "Suspend",
            Self::Hibernate => "Hibernate",
            Self::Logout => "Log out",
            Self::Reboot => "Restart",
            Self::Shutdown => "Shut down",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "bedtime",
            Self::Hibernate => "mode_standby",
            Self::Logout => "logout",
            Self::Reboot => "restart_alt",
            Self::Shutdown => "power_settings_new",
        }
    }

    /// Material Expressive blob used by the full-screen grid.
    pub const fn shape(self) -> MaterialShape {
        match self {
            Self::Lock => MaterialShape::Cookie4Sided,
            Self::Suspend => MaterialShape::Clover4Leaf,
            Self::Hibernate => MaterialShape::Cookie6Sided,
            Self::Logout => MaterialShape::Pill,
            Self::Reboot => MaterialShape::Cookie9Sided,
            Self::Shutdown => MaterialShape::Sunny,
        }
    }

    /// Keyboard shortcut hint from `Session.qml`.
    pub const fn shortcut(self) -> char {
        match self {
            Self::Lock => 'L',
            Self::Suspend => 'S',
            Self::Hibernate => 'H',
            Self::Logout => 'E',
            Self::Reboot => 'R',
            Self::Shutdown => 'P',
        }
    }

    /// Index into `SessionState`'s per-action icon fill tweens.
    const fn fill_slot(self) -> usize {
        match self {
            Self::Lock => 0,
            Self::Suspend => 1,
            Self::Hibernate => 2,
            Self::Logout => 3,
            Self::Reboot => 4,
            Self::Shutdown => 5,
        }
    }

    /// Whether this action asks for a second press in `Session.qml`.
    pub const fn asks(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::Shutdown)
    }

    pub const fn ask(self) -> &'static str {
        match self {
            Self::Logout => "Log out and close everything?",
            Self::Reboot => "Restart now?",
            Self::Shutdown => "Shut down now?",
            Self::Lock => "Lock now?",
            Self::Suspend => "Sleep now?",
            Self::Hibernate => "Hibernate now?",
        }
    }

    /// Red-toned action (destructive or power-off).
    pub const fn danger(self) -> bool {
        matches!(self, Self::Shutdown | Self::Reboot | Self::Logout)
    }

    pub fn from_shortcut(ch: char) -> Option<Self> {
        let upper = ch.to_ascii_uppercase();
        [Self::Lock, Self::Suspend, Self::Logout, Self::Reboot, Self::Shutdown]
            .into_iter()
            .find(|action| action.shortcut() == upper)
    }
}

/// Parse `Prefs.powerModuleActions` (`"lock,suspend,reboot,shutdown"`),
/// dropping unknown ids and hibernate when logind says it is unavailable.
pub fn pill_actions_from_csv(csv: &str, can_hibernate: bool) -> Vec<SessionAction> {
    let mut out = Vec::new();
    for id in csv.split(',') {
        let Some(action) = SessionAction::from_id(id) else {
            continue;
        };
        if action == SessionAction::Hibernate && !can_hibernate {
            continue;
        }
        if !out.contains(&action) {
            out.push(action);
        }
    }
    if out.is_empty() {
        out.extend(SessionAction::CATALOGUE.into_iter().filter(|action| {
            *action != SessionAction::Hibernate || can_hibernate
        }));
        out.retain(|action| *action != SessionAction::Hibernate);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMode {
    Fullscreen,
    Pill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKey {
    Escape,
    Left,
    Right,
    Tab,
    BackTab,
    Enter,
    Space,
    Shortcut(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// The confirmation window timed out and the armed action stood down.
    Disarmed,
    /// Menu closed (escape, backdrop click or after a press).
    Closed,
    /// The screen has cleared; run this action now.
    Run(SessionAction),
}

/// Host facts used to pick an allowlisted command line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionEnv {
    /// `$KIT_INSTANCE_SIGNATURE` (Kit socket path) when running under KitWM.
    pub kit_socket: Option<String>,
    /// True when the session was started by `uwsm`.
    pub uwsm: bool,
}

/// Absolute-program allowlist for session actions. No shell is ever spawned.
pub const ALLOWED_PROGRAMS: [&str; 6] = [
    "systemctl",
    "loginctl",
    "uwsm",
    "talkit",
    "mmsg",
    "busctl",
];

pub fn is_allowed_program(program: &str) -> bool {
    ALLOWED_PROGRAMS.contains(&program)
}

/// A validated command line (argv array, never a shell string).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl CommandSpec {
    pub fn is_allowlisted(&self) -> bool {
        is_allowed_program(&self.program) && !self.args.iter().any(|a| a.contains('\0'))
    }

    /// Spawns the command detached with no inherited stdio. Refuses any
    /// program outside [`ALLOWED_PROGRAMS`].
    pub fn spawn_detached(&self) -> io::Result<()> {
        if !self.is_allowlisted() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "command is not on the session allowlist",
            ));
        }
        Command::new(&self.program)
            .args(&self.args)
            .envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
    }
}

/// Maps an action to its Lucid command, restricted to the static allowlist.
///
/// * `Lock` → `loginctl lock-session` (prefer handling this internally in the
///   shell lock engine; this is the logind-compatible fallback).
/// * `Logout` → `uwsm stop`, else Kit `talkit dispatch quit`, else the
///   compositor's `mmsg dispatch quit`.
/// * `Suspend`/`Hibernate`/`Reboot`/`Shutdown` → `systemctl`.
pub fn command_for(action: SessionAction, env: &SessionEnv) -> Option<CommandSpec> {
    let spec = match action {
        SessionAction::Lock => CommandSpec {
            program: "loginctl".into(),
            args: vec!["lock-session".into()],
            env: Vec::new(),
        },
        SessionAction::Suspend => CommandSpec {
            program: "systemctl".into(),
            args: vec!["suspend".into()],
            env: Vec::new(),
        },
        SessionAction::Hibernate => CommandSpec {
            program: "systemctl".into(),
            args: vec!["hibernate".into()],
            env: Vec::new(),
        },
        SessionAction::Reboot => CommandSpec {
            program: "systemctl".into(),
            args: vec!["reboot".into(), "--no-wall".into()],
            env: Vec::new(),
        },
        SessionAction::Shutdown => CommandSpec {
            program: "systemctl".into(),
            args: vec!["poweroff".into(), "--no-wall".into()],
            env: Vec::new(),
        },
        SessionAction::Logout => {
            if env.uwsm {
                CommandSpec {
                    program: "uwsm".into(),
                    args: vec!["stop".into()],
                    env: Vec::new(),
                }
            } else if let Some(socket) = env.kit_socket.as_deref().filter(|s| !s.is_empty()) {
                CommandSpec {
                    program: "talkit".into(),
                    args: vec!["dispatch".into(), "quit".into()],
                    env: vec![("KIT_INSTANCE_SIGNATURE".into(), socket.to_owned())],
                }
            } else {
                CommandSpec {
                    program: "mmsg".into(),
                    args: vec!["dispatch".into(), "quit".into()],
                    env: Vec::new(),
                }
            }
        }
    };
    spec.is_allowlisted().then_some(spec)
}

/// Formats uptime the way `SessionMenu.qml` does (`"Up 2 days 3 h 4 min"`).
pub fn format_uptime(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let mut out = String::from("Up ");
    if days > 0 {
        out.push_str(&format!("{days} {}", if days == 1 { "day" } else { "days" }));
        out.push(' ');
    }
    if days > 0 || hours > 0 {
        out.push_str(&format!("{hours} h "));
    }
    out.push_str(&format!("{minutes} min"));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingRun {
    action: SessionAction,
    due_ms: u64,
}

/// Pure menu state: focus, armed confirmation, countdown and close timing.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionState {
    pub open: bool,
    pub mode: SessionMode,
    pub pill_grid: bool,
    /// Pill menu action list; ignored in full-screen mode.
    pub actions: Vec<SessionAction>,
    pub focus: usize,
    pub hover: Option<usize>,
    pub armed: Option<SessionAction>,
    pub armed_since_ms: u64,
    pub can_hibernate: bool,
    pub uptime_secs: u64,
    pub display_name: String,
    /// `Prefs.powerModuleConfirm`: require a second press in the pill menu.
    pub confirm_pill: bool,
    pub open_started_ms: u64,
    pub close_started_ms: Option<u64>,
    /// Material icon fill tween for each action's hot/focused session tile.
    icon_fills: [EaseTween; 6],
    fill_last_ms: Option<u64>,
    pending: Option<PendingRun>,
    pub env: SessionEnv,
}

impl Default for SessionState {
    fn default() -> Self {
        let mut state = Self {
            open: false,
            mode: SessionMode::Fullscreen,
            pill_grid: false,
            actions: vec![
                SessionAction::Lock,
                SessionAction::Suspend,
                SessionAction::Logout,
                SessionAction::Reboot,
                SessionAction::Shutdown,
            ],
            focus: 0,
            hover: None,
            armed: None,
            armed_since_ms: 0,
            can_hibernate: false,
            uptime_secs: 0,
            display_name: String::new(),
            confirm_pill: true,
            open_started_ms: 0,
            close_started_ms: None,
            icon_fills: [EaseTween::new(0.0); 6],
            fill_last_ms: None,
            pending: None,
            env: SessionEnv::default(),
        };
        state.validate_focus();
        state
    }
}

impl SessionState {
    pub fn new(mode: SessionMode) -> Self {
        let mut state = Self::default();
        state.mode = mode;
        state
    }

    pub fn is_visible(&self) -> bool {
        self.open || self.close_started_ms.is_some()
    }

    /// Opens the menu at `now_ms`, resetting focus, hover and confirmation.
    pub fn open_at(&mut self, mode: SessionMode, now_ms: u64) {
        self.mode = mode;
        self.open = true;
        self.focus = 0;
        self.hover = None;
        self.armed = None;
        self.armed_since_ms = now_ms;
        self.open_started_ms = now_ms;
        self.close_started_ms = None;
        self.icon_fills = [EaseTween::new(0.0); 6];
        self.fill_last_ms = None;
        self.pending = None;
        self.validate_focus();
    }

    pub fn toggle(&mut self, mode: SessionMode, now_ms: u64) {
        if self.open {
            self.hide(now_ms);
        } else {
            self.open_at(mode, now_ms);
        }
    }

    /// Closes the menu. Any armed confirmation is forgotten.
    pub fn hide(&mut self, now_ms: u64) {
        if !self.open && self.close_started_ms.is_some() {
            return;
        }
        self.open = false;
        self.armed = None;
        self.hover = None;
        self.close_started_ms = Some(now_ms);
    }

    /// Actions drawn by the current mode, already filtered for availability.
    pub fn visible_actions(&self) -> Vec<SessionAction> {
        match self.mode {
            SessionMode::Fullscreen => SessionAction::FULLSCREEN.to_vec(),
            SessionMode::Pill => self
                .actions
                .iter()
                .copied()
                .filter(|a| *a != SessionAction::Hibernate || self.can_hibernate)
                .collect(),
        }
    }

    fn validate_focus(&mut self) {
        let len = self.visible_actions().len();
        if len == 0 {
            self.focus = 0;
        } else if self.focus >= len {
            self.focus = len - 1;
        }
    }

    pub fn confirm_timeout_ms(&self) -> u64 {
        match self.mode {
            SessionMode::Fullscreen => SESSION_CONFIRM_MS,
            SessionMode::Pill => PILL_CONFIRM_MS,
        }
    }

    fn requires_confirm(&self, action: SessionAction) -> bool {
        match self.mode {
            SessionMode::Fullscreen => action.asks(),
            SessionMode::Pill => self.confirm_pill && action.asks(),
        }
    }

    /// 1 → 0 countdown while an action is armed, `None` otherwise.
    pub fn arm_progress(&self, now_ms: u64) -> Option<f32> {
        let armed = self.armed?;
        self.visible_actions().iter().any(|a| *a == armed).then(|| {
            let timeout = self.confirm_timeout_ms().max(1) as f32;
            let elapsed = now_ms.saturating_sub(self.armed_since_ms) as f32;
            (1.0 - elapsed / timeout).clamp(0.0, 1.0)
        })
    }

    /// 0 → 1 reveal factor for the scene, honouring motion scaling.
    pub fn reveal_at(&self, now_ms: u64, look: &LookConfig) -> f32 {
        if self.open {
            let dur = look.ms(FULLSCREEN_ENTER_MS).max(1.0);
            let t = (now_ms.saturating_sub(self.open_started_ms) as f32 / dur).clamp(0.0, 1.0);
            ease_out_cubic(t)
        } else if let Some(closed) = self.close_started_ms {
            let dur = look.ms(FULLSCREEN_EXIT_MS).max(1.0);
            let t = (now_ms.saturating_sub(closed) as f32 / dur).clamp(0.0, 1.0);
            1.0 - t * t
        } else {
            0.0
        }
    }

    /// Advances timers. Emits [`SessionEvent::Disarmed`] when a confirmation
    /// lapses and [`SessionEvent::Run`] once the close delay has elapsed.
    pub fn tick(&mut self, now_ms: u64) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        if let Some(armed) = self.armed {
            let alive_in_mode = self.visible_actions().iter().any(|a| *a == armed);
            if !alive_in_mode
                || now_ms.saturating_sub(self.armed_since_ms) >= self.confirm_timeout_ms()
            {
                self.armed = None;
                events.push(SessionEvent::Disarmed);
            }
        }
        if let Some(pending) = self.pending {
            if now_ms >= pending.due_ms {
                self.pending = None;
                events.push(SessionEvent::Run(pending.action));
            }
        }
        events
    }

    /// Advances the hot-tile Material Symbols FILL tweens (emphasized decel,
    /// `look.ms(200)`). Reduced motion snaps directly to the target.
    pub fn advance_icon_fills(&mut self, now_ms: u64, look: &LookConfig, reduced: bool) -> bool {
        let dt = self
            .fill_last_ms
            .map_or(0.0, |last| now_ms.saturating_sub(last) as f32 / 1000.0);
        self.fill_last_ms = Some(now_ms);
        let duration = if reduced {
            0.0
        } else {
            (look.ms(200.0) / 1000.0).max(0.0)
        };
        let mut changed = false;
        for action in SessionAction::CATALOGUE {
            let target = if self.mode == SessionMode::Fullscreen {
                let hot = SessionAction::FULLSCREEN
                    .iter()
                    .position(|candidate| *candidate == action)
                    .is_some_and(|index| {
                        self.focus == index
                            || self.hover == Some(index)
                            || self.armed == Some(action)
                    });
                if hot { 1.0 } else { 0.0 }
            } else {
                0.0
            };
            let tween = &mut self.icon_fills[action.fill_slot()];
            if reduced {
                if (tween.value - target).abs() > 1e-5 || tween.is_animating() {
                    changed = true;
                }
                tween.set_value(target);
            } else {
                let previous = tween.value;
                tween.retarget_with_curve(target, duration, EaseCurve::EmphasizedDecel);
                tween.advance(dt);
                changed |= (tween.value - previous).abs() > 1e-5 || tween.is_animating();
            }
        }
        changed
    }

    /// Current Material Symbols FILL value for an action's session tile.
    pub fn icon_fill(&self, action: SessionAction) -> f32 {
        self.icon_fills[action.fill_slot()].value.clamp(0.0, 1.0)
    }

    /// Moves focus by `delta`, wrapping, and clears any armed action.
    pub fn move_focus(&mut self, delta: i32) {
        let len = self.visible_actions().len();
        if len == 0 {
            return;
        }
        let len_i = len as i32;
        let next = (self.focus as i32 + delta).rem_euclid(len_i) as usize;
        if next != self.focus {
            self.focus = next;
        }
        self.armed = None;
    }

    /// Second press on an armed action (or the first press on a safe one)
    /// closes the menu and schedules the run event.
    pub fn press(&mut self, index: usize, now_ms: u64) -> Option<SessionEvent> {
        let actions = self.visible_actions();
        let action = *actions.get(index)?;
        self.focus = index;
        if self.requires_confirm(action) && self.armed != Some(action) {
            self.armed = Some(action);
            self.armed_since_ms = now_ms;
            return None;
        }
        self.armed = None;
        self.hide(now_ms);
        let delay = match self.mode {
            SessionMode::Fullscreen => SESSION_RUN_DELAY_MS,
            SessionMode::Pill => 0,
        };
        self.pending = Some(PendingRun {
            action,
            due_ms: now_ms.saturating_add(delay),
        });
        Some(SessionEvent::Closed)
    }

    /// Keyboard handling from `Session.qml` / `SessionMenu.qml`.
    pub fn handle_key(&mut self, key: SessionKey, now_ms: u64) -> Option<SessionEvent> {
        if !self.open {
            return None;
        }
        match key {
            SessionKey::Escape => {
                if self.armed.is_some() {
                    self.armed = None;
                    Some(SessionEvent::Disarmed)
                } else {
                    self.hide(now_ms);
                    Some(SessionEvent::Closed)
                }
            }
            SessionKey::Left | SessionKey::BackTab => {
                self.move_focus(-1);
                None
            }
            SessionKey::Right | SessionKey::Tab => {
                self.move_focus(1);
                None
            }
            SessionKey::Enter | SessionKey::Space => self.press(self.focus, now_ms),
            SessionKey::Shortcut(ch) => {
                let actions = self.visible_actions();
                let index = SessionAction::from_shortcut(ch)
                    .and_then(|wanted| actions.iter().position(|a| *a == wanted))?;
                self.press(index, now_ms)
            }
        }
    }

    /// Pointer press on a tile index; uses the same confirmation flow as keys.
    pub fn click_action(&mut self, index: usize, now_ms: u64) -> Option<SessionEvent> {
        if !self.open {
            return None;
        }
        self.press(index, now_ms)
    }

    /// Hovering a tile focuses it and cancels an armed action on a different
    /// tile (matching `Session.qml` mouse `onEntered`).
    pub fn hover_action(&mut self, index: Option<usize>) {
        self.hover = index.filter(|i| *i < self.visible_actions().len());
        if let Some(i) = self.hover {
            self.focus = i;
            if let Some(armed) = self.armed {
                let actions = self.visible_actions();
                if actions.get(i).copied() != Some(armed) {
                    self.armed = None;
                }
            }
        }
    }

    /// Backdrop click: cancels an armed action first, otherwise closes.
    pub fn click_backdrop(&mut self, now_ms: u64) -> Option<SessionEvent> {
        if !self.open {
            return None;
        }
        if self.armed.is_some() {
            self.armed = None;
            Some(SessionEvent::Disarmed)
        } else {
            self.hide(now_ms);
            Some(SessionEvent::Closed)
        }
    }

    fn who(&self) -> String {
        self.display_name
            .split_whitespace()
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("there")
            .to_owned()
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, color[3] * alpha.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionTile {
    pub index: usize,
    pub action: SessionAction,
    /// Full pointer/selection target (blob/row plus caption area).
    pub hit: Rect,
    /// Expressive blob in full-screen mode, or the icon disc in pill mode.
    pub glyph_box: Rect,
    pub cell: Rect,
    pub focused: bool,
    pub armed: bool,
    /// Animated Material Symbols FILL value in `0..=1` for hot tiles.
    pub icon_fill: f32,
    /// Staggered entrance factor 0..=1.
    pub enter: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionLayout {
    pub mode: SessionMode,
    pub grid_panel: bool,
    /// Pill card; `None` in full-screen mode.
    pub panel: Option<Rect>,
    pub tiles: Vec<SessionTile>,
    pub reveal: f32,
    pub arm_progress: Option<f32>,
    pub heading_x: f32,
    pub heading_y: f32,
    pub heading_size: f32,
    pub subheading_x: f32,
    pub subheading_y: f32,
    pub subheading_size: f32,
    pub footer_y: f32,
    pub footer_size: f32,
    pub header_y: f32,
    pub header_size: f32,
}

/// Computes hit targets and geometry for both menu faces.
pub fn session_layout(
    state: &SessionState,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> SessionLayout {
    let width = if width.is_finite() && width > 0.0 { width } else { 1920.0 };
    let height = if height.is_finite() && height > 0.0 { height } else { 1080.0 };
    let actions = state.visible_actions();
    let reveal = state.reveal_at(now_ms, look);
    let arm_progress = state.arm_progress(now_ms);
    let heading_size = look.fs(40.0).max(24.0);
    let subheading_size = look.fs(16.0).max(11.0);
    let footer_size = look.fs(13.0).max(10.0);

    if state.mode == SessionMode::Fullscreen {
        let blob = look.dp(136.0).max(64.0);
        let gap = look.dp(28.0).max(8.0);
        let tile_w = blob;
        let tile_h = blob + look.dp(44.0);
        let count = actions.len().max(1);
        let row_w = count as f32 * tile_w + (count.saturating_sub(1)) as f32 * gap;
        let start_x = (width - row_w) * 0.5;

        let head_lines = line_height(heading_size) + look.dp(6.0) + line_height(subheading_size);
        let block_h = head_lines + look.dp(44.0) + tile_h + look.dp(30.0) + line_height(footer_size);
        let top = ((height - block_h) * 0.5).max(look.dp(16.0));
        let heading_y = top;
        let subheading_y = top + line_height(heading_size) + look.dp(6.0);
        let tiles_top = subheading_y + line_height(subheading_size) + look.dp(44.0);
        let footer_y = tiles_top + tile_h + look.dp(30.0);

        let mut tiles = Vec::with_capacity(actions.len());
        for (index, action) in actions.iter().enumerate() {
            let x = start_x + index as f32 * (tile_w + gap);
            let enter = ((reveal * 1.6) - index as f32 * 0.12).clamp(0.0, 1.0);
            tiles.push(SessionTile {
                index,
                action: *action,
                hit: Rect {
                    x,
                    y: tiles_top,
                    w: tile_w,
                    h: tile_h,
                },
                glyph_box: Rect {
                    x,
                    y: tiles_top,
                    w: blob,
                    h: blob,
                },
                cell: Rect {
                    x,
                    y: tiles_top,
                    w: tile_w,
                    h: tile_h,
                },
                focused: state.focus == index || state.hover == Some(index),
                armed: state.armed == Some(*action),
                icon_fill: state.icon_fill(*action),
                enter,
            });
        }
        return SessionLayout {
            mode: SessionMode::Fullscreen,
            grid_panel: false,
            panel: None,
            tiles,
            reveal,
            arm_progress,
            heading_x: width * 0.5,
            heading_y,
            heading_size,
            subheading_x: width * 0.5,
            subheading_y,
            subheading_size,
            footer_y,
            footer_size,
            header_y: 0.0,
            header_size: 0.0,
        };
    }

    // Pill menu (SessionMenu.qml): list or 3-column grid in a rounded card.
    let grid = state.pill_grid;
    let pad = look.dp(16.0);
    let panel_w = if grid { look.dp(300.0) } else { look.dp(260.0) };
    let header_h = look.dp(34.0);
    let spacing = if grid { look.dp(8.0) } else { look.dp(4.0) };
    let columns = if grid { 3 } else { 1 };
    let count = actions.len();
    let rows = count.div_ceil(columns).max(if count == 0 { 0 } else { 1 });
    let inner_w = panel_w - pad * 2.0;
    let cell_w = if grid {
        (inner_w - 2.0 * spacing) / 3.0
    } else {
        inner_w
    };
    let cell_h = if grid { look.dp(84.0) } else { look.dp(48.0) };
    let grid_h = if count == 0 {
        0.0
    } else {
        rows as f32 * cell_h + rows.saturating_sub(1) as f32 * spacing
    };
    let panel_h = pad * 2.0 + header_h + look.dp(4.0) + grid_h;
    let panel = Rect {
        x: ((width - panel_w) * 0.5).round(),
        y: ((height - panel_h) * 0.5).round(),
        w: panel_w,
        h: panel_h,
    };
    let header_y = panel.y + pad;
    let grid_top = header_y + header_h + look.dp(4.0);

    let mut tiles = Vec::with_capacity(actions.len());
    for (index, action) in actions.iter().enumerate() {
        let col = index % columns;
        let row = index / columns;
        let x = panel.x + pad + col as f32 * (cell_w + spacing);
        let y = grid_top + row as f32 * (cell_h + spacing);
        let cell = Rect { x, y, w: cell_w, h: cell_h };
        let icon_d = look.dp(34.0);
        let glyph_box = if grid {
            Rect {
                x: (x + (cell_w - icon_d) * 0.5).round(),
                y: y + look.dp(12.0),
                w: icon_d,
                h: icon_d,
            }
        } else {
            Rect {
                x: x + look.dp(8.0),
                y: y + (cell_h - icon_d) * 0.5,
                w: icon_d,
                h: icon_d,
            }
        };
        let enter = ((reveal * 1.6) - index as f32 * 0.06).clamp(0.0, 1.0);
        tiles.push(SessionTile {
            index,
            action: *action,
            hit: cell,
            glyph_box,
            cell,
            focused: state.focus == index || state.hover == Some(index),
            armed: state.armed == Some(*action),
            icon_fill: state.icon_fill(*action),
            enter,
        });
    }

    SessionLayout {
        mode: SessionMode::Pill,
        grid_panel: grid,
        panel: Some(panel),
        tiles,
        reveal,
        arm_progress,
        heading_x: panel.x + pad,
        heading_y: header_y,
        heading_size: look.fs(15.0).max(11.0),
        subheading_x: 0.0,
        subheading_y: 0.0,
        subheading_size: 0.0,
        footer_y: 0.0,
        footer_size: 0.0,
        header_y,
        header_size: look.fs(15.0).max(11.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionHit {
    Action(usize),
    /// Inside the card but not on an action; should not dismiss the menu.
    Panel,
    /// The dimmed area outside the card.
    Backdrop,
}

#[derive(Clone, Debug)]
pub struct SessionUi {
    pub scene: Scene,
    pub layout: SessionLayout,
    hits: Vec<(Rect, SessionHit)>,
    /// Blur strength the compositor/underlay should apply behind the menu.
    pub blur_radius: f32,
}

impl SessionUi {
    pub fn hit_test(&self, x: f32, y: f32) -> SessionHit {
        for (rect, hit) in self.hits.iter().rev() {
            if rect.contains(x, y) {
                return *hit;
            }
        }
        SessionHit::Backdrop
    }
}


/// Builds the session/power menu scene for the current state at `now_ms`.
pub fn build_session_ui(
    state: &SessionState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> SessionUi {
    let layout = session_layout(state, look, width, height, now_ms);
    let width = if width.is_finite() && width > 0.0 { width } else { 1920.0 };
    let height = if height.is_finite() && height > 0.0 { height } else { 1080.0 };
    let mut scene = Scene::new([0.0; 4]);
    let reveal = layout.reveal.clamp(0.0, 1.0);
    let mut hits = Vec::new();

    match layout.mode {
        SessionMode::Fullscreen => {
            let stage_alpha = (reveal * 1.4).clamp(0.0, 1.0);
            let scrim_alpha = if look.blur > 0.0 { 0.42 } else { 0.72 };
            scene.vignette(
                0.0,
                0.0,
                width,
                height,
                color_alpha(rgba(theme.scrim, 1.0), scrim_alpha),
                0.80,
            );
            if stage_alpha <= 0.001 {
                return SessionUi {
                    scene,
                    layout,
                    hits,
                    blur_radius: look.blur * 64.0 * reveal,
                };
            }

            // Heading: the ask while armed, otherwise a greeting.
            let heading_size = layout.heading_size;
            let heading = match state.armed {
                Some(action) => action.ask().to_owned(),
                None => format!("See you soon, {}", state.who()),
            };
            let heading_color = color_alpha([1.0, 1.0, 1.0, 1.0], stage_alpha);
            let heading_y = layout.heading_y - (1.0 - reveal) * look.dp(24.0);
            scene.text_anchored(
                layout.heading_x,
                heading_y,
                heading,
                heading_size,
                560,
                heading_color,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            let sub = if state.armed.is_some() {
                "Press it again to go ahead, Esc to stay".to_owned()
            } else if state.uptime_secs > 0 {
                format!("Up for {}", format_uptime(state.uptime_secs).trim_start_matches("Up "))
            } else {
                " ".to_owned()
            };
            scene.text_anchored(
                layout.subheading_x,
                layout.subheading_y,
                sub,
                layout.subheading_size,
                450,
                color_alpha([1.0, 1.0, 1.0, 1.0], 0.72 * stage_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );

            for tile in &layout.tiles {
                let enter = (tile.enter * stage_alpha).clamp(0.0, 1.0);
                if enter <= 0.001 {
                    continue;
                }
                let offset_y = (1.0 - tile.enter) * look.dp(60.0);
                let blob = tile.glyph_box;
                let hot = tile.focused || tile.armed;
                // Lucid scales the blob up under the pointer/focus.
                let scale = if tile.focused && !tile.armed { 1.06 } else { 1.0 };
                let w = blob.w * scale;
                let h = blob.h * scale;
                let x = blob.x + blob.w * 0.5 - w * 0.5;
                let y = blob.y + offset_y + blob.h * 0.5 - h * 0.5;
                let fill_base = if tile.armed {
                    rgba(theme.error, 1.0)
                } else if tile.focused {
                    rgba(theme.primary, 1.0)
                } else {
                    color_alpha(rgba(theme.surface_container_high, 1.0), 0.92)
                };
                let fill = color_alpha(fill_base, enter);
                if tile.armed {
                    scene.material_shape_rotated(
                        x,
                        y,
                        w,
                        h,
                        MaterialShape::Circle,
                        0.0,
                        fill,
                    );
                    // Countdown ring (Lucid CircularProgress, no track).
                    let progress = layout.arm_progress.unwrap_or(0.0).clamp(0.0, 1.0);
                    if progress > 0.001 {
                        let ring_size = look.dp(156.0).max(h);
                        let rx = x + w * 0.5 - ring_size * 0.5;
                        let ry = y + h * 0.5 - ring_size * 0.5;
                        let thickness = look
                            .dp(4.0)
                            .max(2.0)
                            .clamp(ring_size * 0.02, ring_size * 0.4);
                        scene.ring_arc(
                            rx,
                            ry,
                            ring_size,
                            ring_size,
                            thickness,
                            -std::f32::consts::FRAC_PI_2,
                            std::f32::consts::TAU * progress,
                            color_alpha(rgba(theme.error, 1.0), enter),
                        );
                    }
                } else if tile.focused {
                    scene.material_shape_rotated(
                        x,
                        y,
                        w,
                        h,
                        MaterialShape::Circle,
                        22.0,
                        fill,
                    );
                } else {
                    let shape = tile.action.shape();
                    if shape == MaterialShape::Circle {
                        scene.material_shape_rotated(
                            x,
                            y,
                            w,
                            h,
                            shape,
                            0.0,
                            fill,
                        );
                    } else {
                        scene.shape_morph(x, y, w, h, shape, MaterialShape::Circle, 0.55, fill);
                    }
                }
                let icon_color = if tile.armed {
                    color_alpha(rgba(theme.on_error, 1.0), enter)
                } else if tile.focused {
                    color_alpha(rgba(theme.on_primary, 1.0), enter)
                } else {
                    color_alpha(rgba(theme.on_surface, 1.0), enter)
                };
                let icon_size = look.dp(46.0);
                scene.text_anchored(
                    x + w * 0.5,
                    icon_vcenter(y + h * 0.5, icon_size),
                    tile.action.icon(),
                    icon_size,
                    400,
                    icon_color,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.icon_fill(tile.icon_fill);
                let label_size = look.fs(16.0).max(11.0);
                let label_y = y + h + look.dp(14.0);
                scene.text_anchored(
                    x + w * 0.5,
                    label_y,
                    tile.action.label(),
                    label_size,
                    if hot { 640 } else { 500 },
                    color_alpha([1.0, 1.0, 1.0, 1.0], enter),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                let hint_size = look.fs(11.0).max(9.0);
                scene.text_anchored(
                    x + w * 0.5,
                    label_y + line_height(label_size) + look.dp(2.0),
                    tile.action.shortcut().to_string(),
                    hint_size,
                    500,
                    color_alpha([1.0, 1.0, 1.0, 1.0], 0.5 * enter),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                // Hit rects are placed where the tiles settle (no enter offset).
                hits.push((tile.hit, SessionHit::Action(tile.index)));
            }
            scene.text_anchored(
                width * 0.5,
                layout.footer_y,
                "← → to choose  ·  Enter to go  ·  Esc to stay",
                layout.footer_size,
                450,
                color_alpha([1.0, 1.0, 1.0, 1.0], 0.5 * stage_alpha),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        SessionMode::Pill => {
            let Some(panel) = layout.panel else {
                return SessionUi {
                    scene,
                    layout,
                    hits,
                    blur_radius: 0.0,
                };
            };
            let scrim_alpha = if look.blur > 0.0 { 0.24 } else { 0.42 };
            scene.vignette(
                0.0,
                0.0,
                width,
                height,
                color_alpha(rgba(theme.scrim, 1.0), scrim_alpha * reveal),
                0.80,
            );
            if reveal <= 0.001 {
                return SessionUi {
                    scene,
                    layout,
                    hits,
                    blur_radius: 0.0,
                };
            }
            let panel_alpha = look.glass_alpha.max(0.84) * reveal;
            let fill = color_alpha(rgba(theme.surface_container, 1.0), panel_alpha);
            let border = color_alpha(rgba(theme.outline_variant, 1.0), 0.45 * reveal);
            let radius = look.rad(24.0);
            let slide_y = (1.0 - reveal) * look.dp(10.0);
            scene.outlined_round_rect(
                panel.x,
                panel.y + slide_y,
                panel.w,
                panel.h,
                radius,
                1.0,
                fill,
                border,
            );
            hits.push((
                Rect {
                    x: panel.x,
                    y: panel.y,
                    w: panel.w,
                    h: panel.h,
                },
                SessionHit::Panel,
            ));

            // Header: "Power" on the left, optional uptime pill on the right.
            let title_color = color_alpha(rgba(theme.primary, 1.0), reveal);
            scene.text(
                layout.heading_x,
                text_vcenter(panel.y + look.dp(16.0) + look.dp(17.0), layout.header_size) + slide_y,
                "Power",
                layout.header_size,
                600,
                title_color,
                FontFamily::Sans,
            );
            if state.uptime_secs > 0 {
                let label = format_uptime(state.uptime_secs);
                let pill_size = look.fs(11.0).max(9.0);
                let pill_w = (label.chars().count() as f32 * pill_size * 0.56 + look.dp(20.0))
                    .max(look.dp(30.0));
                let pill_h = look.dp(26.0);
                let pill_x = panel.x + panel.w - look.dp(16.0) - pill_w;
                let pill_y = panel.y + look.dp(16.0) + (look.dp(34.0) - pill_h) * 0.5;
                scene.round_rect(
                    pill_x,
                    pill_y + slide_y,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    color_alpha(rgba(theme.secondary_container, 1.0), reveal),
                );
                scene.text_anchored(
                    pill_x + pill_w * 0.5,
                    text_vcenter(pill_y + slide_y + pill_h * 0.5, pill_size),
                    label,
                    pill_size,
                    500,
                    color_alpha(rgba(theme.on_secondary_container, 1.0), reveal),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }

            for tile in &layout.tiles {
                let enter = (tile.enter * reveal).clamp(0.0, 1.0);
                if enter <= 0.001 {
                    continue;
                }
                let cell = tile.cell;
                let y_off = slide_y + (1.0 - reveal) * look.dp(6.0);
                let hover_fill = color_alpha(rgba(theme.on_surface, 1.0), 0.10 * enter);
                if tile.armed {
                    scene.round_rect(
                        cell.x,
                        cell.y + y_off,
                        cell.w,
                        cell.h,
                        look.rad(12.0),
                        color_alpha(rgba(theme.error, 1.0), 0.9 * enter),
                    );
                } else if tile.focused || state.hover == Some(tile.index) {
                    scene.round_rect(
                        cell.x,
                        cell.y + y_off,
                        cell.w,
                        cell.h,
                        look.rad(12.0),
                        hover_fill,
                    );
                }
                let disc = tile.glyph_box;
                let disc_fill = if tile.armed {
                    color_alpha(rgba(theme.on_error, 1.0), 0.18 * enter)
                } else if tile.action.danger() {
                    color_alpha(rgba(theme.error_container, 1.0), enter)
                } else {
                    color_alpha(rgba(theme.primary_container, 1.0), enter)
                };
                scene.round_rect(
                    disc.x,
                    disc.y + y_off,
                    disc.w,
                    disc.h,
                    disc.w * 0.5,
                    disc_fill,
                );
                let icon_color = if tile.armed {
                    color_alpha(rgba(theme.on_error, 1.0), enter)
                } else if tile.action.danger() {
                    color_alpha(rgba(theme.on_error_container, 1.0), enter)
                } else {
                    color_alpha(rgba(theme.on_primary_container, 1.0), enter)
                };
                let icon_size = look.dp(18.0);
                scene.text_anchored(
                    disc.x + disc.w * 0.5,
                    icon_vcenter(disc.y + y_off + disc.h * 0.5, icon_size),
                    tile.action.icon(),
                    icon_size,
                    400,
                    icon_color,
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                let label_size = look.fs(15.0).max(11.0);
                let armed_suffix = if tile.armed {
                    if layout.grid_panel { "?" } else { "? Click again" }
                } else {
                    ""
                };
                let label = format!("{}{}", tile.action.menu_label(), armed_suffix);
                let label_color = if tile.armed {
                    color_alpha(rgba(theme.on_error, 1.0), enter)
                } else {
                    color_alpha(rgba(theme.on_surface, 1.0), enter)
                };
                if layout.grid_panel {
                    scene.text_anchored(
                        cell.x + cell.w * 0.5,
                        disc.y + y_off + disc.h + look.dp(8.0),
                        label,
                        label_size,
                        450,
                        label_color,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                } else {
                    scene.text(
                        disc.x + disc.w + look.dp(12.0),
                        text_vcenter(cell.y + y_off + cell.h * 0.5, label_size),
                        label,
                        label_size,
                        450,
                        label_color,
                        FontFamily::Sans,
                    );
                }
                hits.push((tile.hit, SessionHit::Action(tile.index)));
            }
        }
    }

    SessionUi {
        scene,
        layout,
        hits,
        blur_radius: look.blur * 64.0 * reveal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> LookConfig {
        LookConfig::default()
    }

    #[test]
    fn actions_match_lucid_catalogue() {
        assert_eq!(SessionAction::FULLSCREEN.len(), 5);
        assert_eq!(SessionAction::FULLSCREEN[0], SessionAction::Lock);
        assert_eq!(SessionAction::Shutdown.shortcut(), 'P');
        assert_eq!(SessionAction::Suspend.icon(), "bedtime");
        assert_eq!(SessionAction::Reboot.shape(), MaterialShape::Cookie9Sided);
        assert!(SessionAction::Shutdown.asks());
        assert!(!SessionAction::Lock.asks());
        assert!(SessionAction::Lock.danger() == false);
        assert!(SessionAction::Shutdown.danger());
        assert_eq!(SessionAction::from_id("logout"), Some(SessionAction::Logout));
        assert_eq!(SessionAction::from_id("nope"), None);
        assert_eq!(
            SessionAction::from_shortcut('e'),
            Some(SessionAction::Logout)
        );
        assert_eq!(pill_actions_from_csv("lock,bad,reboot", false), vec![SessionAction::Lock, SessionAction::Reboot]);
        assert_eq!(pill_actions_from_csv("", false).len(), 5);
        assert_eq!(pill_actions_from_csv("hibernate", false).len(), 5);
        assert_eq!(pill_actions_from_csv("hibernate", true), vec![SessionAction::Hibernate]);
    }

    #[test]
    fn fullscreen_confirmation_and_run_delay() {
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.display_name = "Miles Davis".into();
        state.uptime_secs = 90061;
        state.open_at(SessionMode::Fullscreen, 1_000);
        // Move to Shutdown (index 4).
        for _ in 0..4 {
            assert_eq!(state.handle_key(SessionKey::Right, 1_010), None);
        }
        assert_eq!(state.visible_actions()[state.focus], SessionAction::Shutdown);
        // First press arms, does not close.
        assert_eq!(state.handle_key(SessionKey::Enter, 1_100), None);
        assert_eq!(state.armed, Some(SessionAction::Shutdown));
        assert!(state.open);
        assert_eq!(state.arm_progress(1_100), Some(1.0));
        assert!((state.arm_progress(3_100).unwrap() - 0.5).abs() < 1e-6);
        // Second press closes and schedules after 260 ms.
        assert_eq!(
            state.handle_key(SessionKey::Space, 3_200),
            Some(SessionEvent::Closed)
        );
        assert!(!state.open);
        assert!(state.armed.is_none());
        assert!(state.tick(3_300).is_empty());
        assert_eq!(state.tick(3_460), vec![SessionEvent::Run(SessionAction::Shutdown)]);
        assert!(state.tick(4_000).is_empty());
    }

    #[test]
    fn confirmation_times_out_and_escape_disarms_first() {
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.open_at(SessionMode::Fullscreen, 0);
        state.focus = 2; // Logout
        assert_eq!(state.handle_key(SessionKey::Enter, 100), None);
        assert_eq!(state.armed, Some(SessionAction::Logout));
        assert_eq!(state.tick(4_099), vec![]);
        assert_eq!(state.tick(4_100), vec![SessionEvent::Disarmed]);
        assert!(state.open);
        assert!(state.armed.is_none());
        // Escape arms nothing -> closes.
        state.focus = 2;
        state.handle_key(SessionKey::Enter, 5_000);
        assert_eq!(
            state.handle_key(SessionKey::Escape, 5_100),
            Some(SessionEvent::Disarmed)
        );
        assert!(state.open);
        assert_eq!(
            state.handle_key(SessionKey::Escape, 5_200),
            Some(SessionEvent::Closed)
        );
        assert!(!state.open);
    }

    #[test]
    fn keyboard_shortcuts_and_wrap() {
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.open_at(SessionMode::Fullscreen, 0);
        state.handle_key(SessionKey::Left, 10);
        assert_eq!(state.focus, 4);
        state.handle_key(SessionKey::Tab, 20);
        assert_eq!(state.focus, 0);
        state.handle_key(SessionKey::BackTab, 30);
        assert_eq!(state.focus, 4);
        // Lock shortcut (L) prompts immediately and closes.
        assert_eq!(
            state.handle_key(SessionKey::Shortcut('l'), 40),
            Some(SessionEvent::Closed)
        );
        assert_eq!(state.tick(300), vec![SessionEvent::Run(SessionAction::Lock)]);
        // Shortcut for an ask action arms once.
        state.open_at(SessionMode::Fullscreen, 500);
        assert_eq!(state.handle_key(SessionKey::Shortcut('r'), 510), None);
        assert_eq!(state.armed, Some(SessionAction::Reboot));
        assert!(state.open);
        // Switching focus clears the armed action.
        state.handle_key(SessionKey::Right, 520);
        assert!(state.armed.is_none());
    }

    #[test]
    fn pill_menu_confirm_click_and_backdrop() {
        let mut state = SessionState::new(SessionMode::Pill);
        state.actions = vec![
            SessionAction::Lock,
            SessionAction::Suspend,
            SessionAction::Reboot,
            SessionAction::Shutdown,
        ];
        state.open_at(SessionMode::Pill, 0);
        // Suspend in pill mode needs no confirm; runs immediately on next tick.
        assert_eq!(state.click_action(1, 10), Some(SessionEvent::Closed));
        assert_eq!(state.tick(10), vec![SessionEvent::Run(SessionAction::Suspend)]);
        // Reboot requires confirm in pill mode.
        state.open_at(SessionMode::Pill, 100);
        assert_eq!(state.click_action(2, 110), None);
        assert_eq!(state.armed, Some(SessionAction::Reboot));
        assert_eq!(state.tick(3_110), vec![SessionEvent::Disarmed]);
        state.click_action(2, 3_200);
        assert!(state.tick(3_300).is_empty());
        assert_eq!(state.click_action(2, 3_400), Some(SessionEvent::Closed));
        assert_eq!(state.tick(3_400), vec![SessionEvent::Run(SessionAction::Reboot)]);
        // Clicking backdrop disarms first.
        state.open_at(SessionMode::Pill, 4_000);
        state.click_action(2, 4_010);
        assert_eq!(state.click_backdrop(4_100), Some(SessionEvent::Disarmed));
        assert!(state.open);
        assert_eq!(state.click_backdrop(4_200), Some(SessionEvent::Closed));
        assert!(!state.open);
    }

    #[test]
    fn allowlisted_commands_never_use_a_shell() {
        let env = SessionEnv {
            kit_socket: Some("/run/user/1000/kit.sock".into()),
            uwsm: false,
        };
        let suspend = command_for(SessionAction::Suspend, &env).unwrap();
        assert_eq!(suspend.program, "systemctl");
        assert_eq!(suspend.args, ["suspend"]);
        assert!(suspend.is_allowlisted());

        let logout = command_for(SessionAction::Logout, &env).unwrap();
        assert_eq!(logout.program, "talkit");
        assert_eq!(logout.args, ["dispatch", "quit"]);
        assert_eq!(
            logout.env,
            [("KIT_INSTANCE_SIGNATURE".to_string(), "/run/user/1000/kit.sock".to_string())]
        );
        assert!(logout.is_allowlisted());

        let mmsg = command_for(SessionAction::Logout, &SessionEnv::default()).unwrap();
        assert_eq!(mmsg.program, "mmsg");
        let uwsm = command_for(
            SessionAction::Logout,
            &SessionEnv {
                uwsm: true,
                kit_socket: None,
            },
        )
        .unwrap();
        assert_eq!(uwsm.program, "uwsm");
        assert_eq!(
            command_for(SessionAction::Lock, &env).unwrap().program,
            "loginctl"
        );
        let shutdown = command_for(SessionAction::Shutdown, &env).unwrap();
        assert_eq!(shutdown.args, ["poweroff", "--no-wall"]);
        let forged = CommandSpec {
            program: "sh".into(),
            args: vec!["-c".into(), "rm -rf /".into()],
            env: vec![],
        };
        assert!(!forged.is_allowlisted());
        assert!(forged.spawn_detached().is_err());
        assert_eq!(
            format_uptime(2 * 86_400 + 3 * 3_600 + 4 * 60),
            "Up 2 days 3 h 4 min"
        );
        assert_eq!(format_uptime(61), "Up 1 min");
        assert_eq!(format_uptime(3_600), "Up 1 h 0 min");
    }

    #[test]
    fn scene_exposes_tiles_and_hits() {
        let theme = ThemePalette::default();
        let look = look();
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.display_name = "Miles".into();
        state.open_at(SessionMode::Fullscreen, 0);
        let ui = build_session_ui(&state, &theme, &look, 1920.0, 1080.0, 1_000);
        assert_eq!(ui.layout.tiles.len(), 5);
        assert!(ui.hit_test(5.0, 5.0) == SessionHit::Backdrop);
        let tile = ui.layout.tiles[4];
        assert_eq!(ui.hit_test(tile.hit.cx(), tile.hit.cy()), SessionHit::Action(4));
        assert!(!ui.scene.shapes.is_empty());
        assert!(!ui.scene.texts.is_empty());
        // Armed state draws an error blob and countdown dots.
        state.armed = Some(SessionAction::Shutdown);
        state.armed_since_ms = 900;
        let ui = build_session_ui(&state, &theme, &look, 1920.0, 1080.0, 1_000);
        assert!(ui.layout.arm_progress.is_some());
    }

    #[test]
    fn pill_scene_list_and_grid_hit_testing() {
        let theme = ThemePalette::default();
        let look = look();
        let mut state = SessionState::new(SessionMode::Pill);
        state.pill_grid = true;
        state.uptime_secs = 3600;
        state.open_at(SessionMode::Pill, 0);
        let ui = build_session_ui(&state, &theme, &look, 1280.0, 720.0, 500);
        let panel = ui.layout.panel.unwrap();
        assert_eq!(ui.hit_test(panel.x + 2.0, panel.y + 2.0), SessionHit::Panel);
        let tile = ui.layout.tiles[1];
        assert_eq!(ui.hit_test(tile.hit.cx(), tile.hit.cy()), SessionHit::Action(1));
        assert_eq!(ui.hit_test(panel.x - 4.0, panel.y - 4.0), SessionHit::Backdrop);
        // Empty action list does not panic.
        state.actions.clear();
        let ui = build_session_ui(&state, &theme, &look, 1280.0, 720.0, 500);
        assert!(ui.layout.tiles.is_empty());
    }

    #[test]
    fn fullscreen_hot_icon_fill_morphs_and_snaps_when_reduced() {
        let look = look();
        let theme = ThemePalette::default();
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.open_at(SessionMode::Fullscreen, 0);
        assert_eq!(state.icon_fill(SessionAction::Lock), 0.0);

        // Target retargets immediately but starts from the outlined value.
        state.advance_icon_fills(0, &look, false);
        assert_eq!(state.icon_fill(SessionAction::Lock), 0.0);
        state.advance_icon_fills(100, &look, false);
        let mid = state.icon_fill(SessionAction::Lock);
        assert!(mid > 0.0 && mid < 1.0, "mid fill {mid}");
        assert_eq!(state.icon_fill(SessionAction::Suspend), 0.0);
        let ui = build_session_ui(&state, &theme, &look, 1920.0, 1080.0, 1_000);
        let lock_icon = ui
            .scene
            .texts
            .iter()
            .find(|text| {
                text.family == FontFamily::Icons && text.text == SessionAction::Lock.icon()
            })
            .unwrap();
        assert!((lock_icon.icon_fill.unwrap() - mid).abs() < 1e-4);
        assert!(!lock_icon.symbol_filled);

        // Settle exactly on the filled active tile.
        state.advance_icon_fills(1_000, &look, false);
        assert_eq!(state.icon_fill(SessionAction::Lock), 1.0);
        // Moving focus cross-fades the actual FILL axis between both tiles.
        state.handle_key(SessionKey::Right, 1_000);
        state.advance_icon_fills(1_050, &look, false);
        let old = state.icon_fill(SessionAction::Lock);
        let new = state.icon_fill(SessionAction::Suspend);
        assert!(old > 0.0 && old < 1.0, "old focus still filled: {old}");
        assert!(new > 0.0 && new < 1.0, "new focus filling: {new}");

        // Reduced motion snaps both endpoints.
        let mut reduced = SessionState::new(SessionMode::Fullscreen);
        reduced.open_at(SessionMode::Fullscreen, 0);
        reduced.advance_icon_fills(0, &look, true);
        assert_eq!(reduced.icon_fill(SessionAction::Lock), 1.0);
        assert_eq!(reduced.icon_fill(SessionAction::Suspend), 0.0);
        reduced.handle_key(SessionKey::Right, 100);
        reduced.advance_icon_fills(100, &look, true);
        assert_eq!(reduced.icon_fill(SessionAction::Lock), 0.0);
        assert_eq!(reduced.icon_fill(SessionAction::Suspend), 1.0);
        let ui = build_session_ui(&reduced, &theme, &look, 1920.0, 1080.0, 1_000);
        let suspend_icon = ui
            .scene
            .texts
            .iter()
            .find(|text| {
                text.family == FontFamily::Icons
                    && text.text == SessionAction::Suspend.icon()
            })
            .unwrap();
        assert_eq!(suspend_icon.icon_fill, Some(1.0));

        // Pill menu icons do not use the hot full-screen fill.
        let mut pill = SessionState::new(SessionMode::Pill);
        pill.open_at(SessionMode::Pill, 0);
        pill.advance_icon_fills(1_000, &look, false);
        assert_eq!(pill.icon_fill(SessionAction::Lock), 0.0);
    }

    #[test]
    fn reveal_transitions_open_and_close() {
        let look = look();
        let mut state = SessionState::new(SessionMode::Fullscreen);
        state.open_at(SessionMode::Fullscreen, 0);
        assert_eq!(state.reveal_at(0, &look), 0.0);
        let mid = state.reveal_at(80, &look);
        assert!(mid > 0.0 && mid < 1.0);
        assert!((state.reveal_at(10_000, &look) - 1.0).abs() < 1e-6);
        state.hide(10_000);
        assert!(state.reveal_at(10_050, &look) < 1.0);
        assert_eq!(state.reveal_at(20_000, &look), 0.0);
    }
}
