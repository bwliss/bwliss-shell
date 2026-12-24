// SPDX-License-Identifier: LicenseRef-Unknown
//! Lock screen state, PAM authentication worker and scene builder modelled on
//! Lucid's `Lockscreen.qml` and `lucidlock/*`.
//!
//! Oriented at `ext-session-lock-v1`: the Wayland layer owns the lock surface
//! and feeds keys/pointers into [`LockscreenState`], drives [`PamAuth`] with
//! the request returned from [`LockscreenState::take_auth_request`], and
//! paints [`build_lockscreen_ui`] on every output. Passwords never appear in
//! logs, `Debug` output, command arguments or [`AuthResult`] messages.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};
use crate::session::SessionAction;

pub const PAM_SERVICE_DEFAULT: &str = "login";
#[cfg(test)]
pub use glint::auth_field::MAX_PASSWORD_CHARS;
pub const PAM_TIMEOUT_MS: u64 = 20_000;
pub const GRACE_OUT_MS: f32 = 520.0;
pub const LOCK_EXIT_MS: f32 = 560.0;
pub const LOCK_ENTER_MS: f32 = 900.0;
pub const GLANCE_BACK_MS: f32 = 25_000.0;
pub const POWER_RECANT_MS: u64 = 3_000;
/// Lock screen power actions, matching `Lockscreen.qml::powerActions`.
pub const LOCK_POWER_ACTIONS: [SessionAction; 5] = [
    SessionAction::Suspend,
    SessionAction::Hibernate,
    SessionAction::Logout,
    SessionAction::Reboot,
    SessionAction::Shutdown,
];

mod auth;
mod layout;
mod motion;
mod paint;
mod state;

pub use auth::*;
pub use layout::*;
pub use motion::*;
pub use paint::*;
pub use state::*;

#[cfg(test)]
pub use glint::auth_field::{
    bead_dot_diameter, bead_pick, bead_slot_width, revealed_slot_layout, revealed_slot_width,
};
/// The shared password input widget now lives in libglint
/// (`glint::auth_field`); re-exported here so lockscreen/polkit call
/// sites keep their paths. KitWM's fallback lock uses the same state.
pub use glint::auth_field::{
    draw_auth_field, draw_glyph, draw_password_beads_for, elide_to_width, AuthFieldColors,
    AuthFieldMetrics, AuthFieldSpec, AuthFieldSubmit, LockField,
};

/// Scales for [`AuthFieldMetrics`] from the shell look.
pub fn auth_field_metrics(look: &LookConfig) -> AuthFieldMetrics {
    AuthFieldMetrics {
        dp_scale: look.ui_scale,
        fs_scale: look.type_scale,
        ms_scale: look.motion_scale * bwliss_shell::look::MOTION_BASELINE,
        pill_scale: look.corner_scale,
    }
}

mod tests {
    use super::*;

    fn look() -> LookConfig {
        let mut look = LookConfig::default();
        look.blur = 0.5;
        look.glass_alpha = 0.6;
        look
    }

    struct MockBackend {
        expected: String,
    }

    impl AuthBackend for MockBackend {
        fn authenticate(&mut self, request: &AuthRequest) -> AuthResult {
            if request.password() == self.expected {
                AuthResult::Success
            } else {
                AuthResult::Failed("Incorrect password".into())
            }
        }
    }

    #[test]
    fn lock_weather_glyphs_follow_day_night_kinds() {
        let glyph = |kind: &str, night: bool| {
            LockWeather {
                temp_text: "8°".into(),
                description: String::new(),
                detail: String::new(),
                kind: kind.into(),
                night,
            }
            .glyph()
        };
        assert_eq!(glyph("clear", false), "wb_sunny");
        assert_eq!(glyph("clear", true), "bedtime");
        assert_eq!(glyph("partly", false), "partly_cloudy_day");
        // Lucid partly-night is moon+cloud, not the clear-sky moon.
        assert_eq!(glyph("partly", true), "partly_cloudy_night");
        assert_eq!(glyph("rain", true), "rainy");
        assert_eq!(glyph("cloud", false), "cloud");
    }

    fn locked_state() -> LockscreenState {
        let mut state = LockscreenState::new(LockUser::new("miles", "Miles Davis"));
        state.clock_24h = true;
        state.weather = Some(LockWeather {
            temp_text: "18°".into(),
            description: "Partly cloudy".into(),
            detail: "H 21°  L 12°  ·  feels 17°".into(),
            kind: "partly".into(),
            night: false,
        });
        state.status_chips = LockStatusChips {
            battery_percent: Some(80),
            charging: false,
            network_label: "Home Wi-Fi".into(),
            network_up: true,
            ethernet: false,
            bluetooth: Some(LockBluetooth {
                enabled: true,
                connected_names: vec!["Headphones".into()],
            }),
            dnd: false,
        };
        let mut media = LockMedia::new("Windowlicker", "Aphex Twin");
        media.playing = true;
        media.length_secs = 366.0;
        media.position_secs = 120.0;
        state.media = Some(media);
        state.notifications = vec![LockNotification {
            app: "Chat".into(),
            title: "Miles".into(),
            body: "Dinner at eight?".into(),
            time: "18:02".into(),
        }];
        state.lock(0);
        state
    }

    #[test]
    fn clock_and_date_formatting() {
        let parts = clock_parts(0, 0, true);
        assert_eq!(parts.date, "Thursday, 1 January");
        assert_eq!(parts.hour, "00");
        assert_eq!(parts.minute, "00");
        assert_eq!(parts.time, "00:00");
        assert_eq!(parts.greeting, "Still up?");
        assert_eq!(parts.meridiem, "");
        let p = clock_parts(0, 0, false);
        assert_eq!(p.hour, "12");
        assert_eq!(p.minute, "00");
        assert_eq!(p.time, "12:00");
        assert_eq!(p.meridiem, "AM");
        // 13:05 UTC -> 1:05 PM.
        let p = clock_parts(13 * 3600 + 5 * 60, 0, false);
        assert_eq!(p.hour, "1");
        assert_eq!(p.minute, "05");
        assert_eq!(p.meridiem, "PM");
        assert_eq!(p.greeting, "Good afternoon");
        let p = clock_parts(9 * 3600, 0, true);
        assert_eq!(p.hour, "09");
        assert_eq!(p.greeting, "Good morning");
        assert_eq!(clock_parts(20 * 3600, 0, true).greeting, "Good evening");
        assert_eq!(clock_parts(23 * 3600, 0, true).greeting, "Good night");
        // Offset shifts the date across midnight: 1970-01-01 23:30 UTC +1h -> Jan 2.
        let p = clock_parts(23 * 3600 + 30 * 60, 3600, true);
        assert_eq!(p.date, "Friday, 2 January");
        assert_eq!(p.time, "00:30");
        assert!(format_utc_date(0).starts_with("Thursday"));
    }

    #[test]
    fn field_editing_selection_and_bounds() {
        let mut field = LockField::default();
        assert!(field.insert_char('a'));
        assert!(field.insert_char('b'));
        assert!(field.insert_char('c'));
        assert_eq!(field.text(), "abc");
        assert_eq!(field.cursor, 3);
        assert!(field.insert_char('\n') == false);
        assert!(field.backspace());
        assert_eq!(field.text(), "ab");
        assert_eq!(field.cursor, 2);
        assert!(field.move_left(false));
        assert_eq!(field.cursor, 1);
        assert!(field.insert_char('X'));
        assert_eq!(field.text(), "aXb");
        // Shift selection left and replace.
        assert!(field.move_left(true));
        assert_eq!(field.selection(), Some((1, 2)));
        assert_eq!(field.selected_text(), "X");
        assert!(field.insert_char('Y'));
        assert_eq!(field.text(), "aYb");
        assert_eq!(field.cursor, 2);
        assert_eq!(field.selection(), None);
        // Home/End, delete.
        assert!(field.move_home(false));
        assert!(field.delete());
        assert_eq!(field.text(), "Yb");
        assert!(field.move_end(false));
        assert!(!field.delete());
        // Select all + backspace.
        field.select_all();
        assert_eq!(field.selection(), Some((0, 2)));
        assert!(field.backspace());
        assert_eq!(field.text(), "");
        // Bounded length.
        for _ in 0..(MAX_PASSWORD_CHARS + 10) {
            field.insert_char('x');
        }
        assert_eq!(field.char_count(), MAX_PASSWORD_CHARS);
        // Debug never leaks text.
        let debug = format!("{field:?}");
        assert!(!debug.contains("xxxx"));
        assert!(debug.contains("chars"));
        let request = AuthRequest::new("login", "miles", "hunter2");
        let debug = format!("{request:?}");
        assert!(!debug.contains("hunter2"));
        assert!(debug.contains("redacted"));
        assert_eq!(request.password(), "hunter2");
    }

    #[test]
    fn key_handling_engage_escape_and_submit() {
        let mut state = LockscreenState::new(LockUser::new("miles", "Miles Davis"));
        state.lock(0);
        assert!(!state.focused);
        assert_eq!(
            state.handle_key(LockKey::Char('s'), 10),
            LockAction::Changed
        );
        assert!(state.focused);
        assert_eq!(state.field.text(), "s");
        assert_eq!(
            state.handle_key(LockKey::Char('e'), 20),
            LockAction::Changed
        );
        assert_eq!(
            state.handle_key(LockKey::Char('c'), 30),
            LockAction::Changed
        );
        assert_eq!(
            state.handle_key(LockKey::Backspace, 40),
            LockAction::Changed
        );
        assert_eq!(state.field.text(), "se");
        // Escape clears text and reveal.
        state.field.reveal = true;
        assert_eq!(state.handle_key(LockKey::Escape, 50), LockAction::Changed);
        assert_eq!(state.field.text(), "");
        assert!(!state.field.reveal);
        assert_eq!(state.handle_key(LockKey::Escape, 60), LockAction::None);
        // Enter on empty does nothing; after typing it starts checking.
        assert_eq!(state.handle_key(LockKey::Enter, 70), LockAction::None);
        state.handle_key(LockKey::Char('p'), 80);
        assert_eq!(state.handle_key(LockKey::Enter, 90), LockAction::Submit);
        assert_eq!(state.phase, LockPhase::Checking);
        let req = state.take_auth_request().unwrap();
        assert_eq!(req.service, "login");
        assert_eq!(req.username, "miles");
        assert_eq!(req.password(), "p");
        assert!(state.take_auth_request().is_none());
        // Input is ignored while PAM is busy.
        assert!(!state.accepts_input(100));
        assert_eq!(state.handle_key(LockKey::Char('x'), 100), LockAction::None);
        assert_eq!(state.field.text(), "p");
        // Escape still clears.
        assert_eq!(state.handle_key(LockKey::Escape, 110), LockAction::Changed);
        assert_eq!(state.field.text(), "");
    }

    #[test]
    fn status_copy_tries_and_lockout() {
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.last_engage_ms = 0;
        assert_eq!(state.status_text(0), "");
        assert_eq!(state.status_kind(0), LockStatusKind::None);
        state.phase = LockPhase::Checking;
        assert_eq!(state.status_text(0), "Checking…");
        assert_eq!(state.status_kind(0), LockStatusKind::Info);
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.fail("", 100);
        assert_eq!(state.phase, LockPhase::Failed);
        assert_eq!(state.attempts, 1);
        assert_eq!(state.tries_left(), 2);
        assert!(state.field.is_empty());
        assert!(state.focused);
        assert_eq!(state.status_text(0), "Incorrect password — 2 tries left");
        assert_eq!(state.status_kind(0), LockStatusKind::Error);
        state.fail("", 200);
        assert_eq!(state.status_text(0), "Incorrect password — one try left");
        state.fail("", 300);
        assert_eq!(state.status_text(0), "Incorrect password");
        state.fail("Account locked", 400);
        assert_eq!(state.status_text(0), "Account locked");
        // Lockout takes precedence and ticks out.
        state.set_lockout(600, 1_000);
        assert!(state.locked_out(1_000));
        assert!(!state.accepts_input(1_000));
        assert_eq!(
            state.status_text(1_000),
            "Too many attempts — try again in 10 minutes"
        );
        assert_eq!(state.lockout_left(1_000), 600);
        state.tick(601_000, &look());
        assert!(!state.locked_out(601_000));
        assert_eq!(state.phase, LockPhase::Idle);
        assert!(state.accepts_input(601_000));
        assert_eq!(state.status_text(601_000), "");
        // Errors.
        state.error("", 602_000);
        assert_eq!(
            state.status_text(602_000),
            "Authentication is unavailable right now"
        );
        state.apply_prompt("Password:", true, 603_000);
        assert_eq!(state.phase, LockPhase::Prompting);
        assert_eq!(state.status_text(603_000), "Password");
        assert_eq!(state.status_kind(603_000), LockStatusKind::Info);
    }

    #[test]
    fn wrong_password_shakes_and_typing_clears_verdict() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.handle_key(LockKey::Char('x'), 10);
        state.handle_key(LockKey::Enter, 20);
        state.apply_auth_result(AuthResult::Failed("Incorrect password".into()), 100);
        assert_eq!(state.phase, LockPhase::Failed);
        assert_eq!(state.attempts, 1);
        assert_eq!(state.field.text(), "");
        // Shake offset moves left then right then settles to 0.
        let first = state.shake_offset(125, &lk);
        assert!(first < 0.0, "expected negative first swing, got {first}");
        let mid_total: f32 = [45.0, 90.0, 90.0, 90.0, 60.0]
            .iter()
            .map(|b| lk.ms(*b))
            .sum();
        let later = state.shake_offset(100 + lk.ms(45.0) as u64 + (lk.ms(90.0) * 0.75) as u64, &lk);
        assert!(later > 0.0, "expected positive swing, got {later}");
        assert_eq!(state.shake_offset(100 + mid_total as u64 + 5, &lk), 0.0);
        // Typing engages and clears failed phase.
        state.focused = false;
        assert_eq!(
            state.handle_key(LockKey::Char('y'), 600),
            LockAction::Changed
        );
        assert_eq!(state.phase, LockPhase::Idle);
        assert!(state.focused);
        assert_eq!(state.status_text(0), "");
    }

    #[test]
    fn grant_grace_exit_and_external_unlock() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.handle_key(LockKey::Char('p'), 10);
        state.handle_key(LockKey::Enter, 20);
        state.apply_auth_result(AuthResult::Success, 100);
        assert_eq!(state.phase, LockPhase::Granted);
        assert_eq!(state.status_text(100), "Welcome back");
        assert_eq!(state.status_kind(100), LockStatusKind::Good);
        assert!(!state.accepts_input(100));
        // Grace beat.
        let grace = lk.ms(GRACE_OUT_MS) as u64;
        state.tick(100 + grace - 1, &lk);
        assert!(!state.leaving);
        let tick = state.tick(100 + grace, &lk);
        assert!(state.leaving);
        assert!(tick.changed && !tick.released);
        // Exit animation completes and releases.
        let exit = lk.ms(LOCK_EXIT_MS) as u64;
        let tick = state.tick(100 + grace + exit, &lk);
        assert!(tick.released);
        assert!(!state.locked);
        assert!(!state.leaving);
        assert_eq!(state.phase, LockPhase::Idle);
        // External unlock while locked plays exit without granting.
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.request_unlock(50);
        assert!(state.leaving);
        assert_eq!(state.phase, LockPhase::Idle);
        let tick = state.tick(50 + exit, &lk);
        assert!(tick.released);
        // Request unlock twice / when unlocked never strands leaving.
        state.request_unlock(100_000);
        assert!(!state.leaving);
        // Lock again works and resets auth.
        state.lock(200_000);
        assert!(state.locked && !state.leaving);
        assert_eq!(state.attempts, 0);
    }

    #[test]
    fn auth_timeout_errors_and_clears_field() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.handle_key(LockKey::Char('p'), 10);
        assert_eq!(state.handle_key(LockKey::Enter, 20), LockAction::Submit);
        let timeout = lk.ms(PAM_TIMEOUT_MS as f32) as u64;
        assert!(!state.tick(20 + timeout - 1, &lk).changed);
        assert_eq!(state.phase, LockPhase::Checking);
        let tick = state.tick(20 + timeout, &lk);
        assert!(tick.changed);
        assert_eq!(state.phase, LockPhase::Error);
        assert_eq!(state.pam_text, "The check timed out");
        assert_eq!(state.status_text(20 + timeout), "The check timed out");
        assert!(state.field.is_empty());
        assert!(state.accepts_input(20 + timeout));
        // Late worker results are ignored once the state left Checking.
        state.apply_auth_result(AuthResult::Success, 20 + timeout + 10);
        assert_eq!(state.phase, LockPhase::Error);
    }

    #[test]
    fn glance_idle_returns_and_power_recant() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::from_username("miles"));
        state.lock(0);
        state.engage(100);
        let idle = lk.ms(GLANCE_BACK_MS) as u64;
        assert!(!state.tick(100 + idle - 1, &lk).changed);
        assert!(state.focused);
        assert!(state.tick(100 + idle, &lk).changed);
        assert!(!state.focused);
        // Busy/Prompting keeps focus.
        state.engage(200);
        state.phase = LockPhase::Checking;
        state.tick(200 + idle + 10, &lk);
        assert!(state.focused);
        // Power bar arm + recant.
        state.phase = LockPhase::Idle;
        assert_eq!(
            state.click(LockscreenTarget::Power(SessionAction::Shutdown), 1_000),
            LockAction::Changed
        );
        assert_eq!(state.power_pending, Some(SessionAction::Shutdown));
        state.tick(1_000 + POWER_RECANT_MS - 1, &lk);
        assert_eq!(state.power_pending, Some(SessionAction::Shutdown));
        state.tick(1_000 + POWER_RECANT_MS, &lk);
        assert_eq!(state.power_pending, None);
        // Confirm flow for shutdown; suspend now arms the pill too.
        state.click(LockscreenTarget::Power(SessionAction::Shutdown), 2_000);
        assert_eq!(
            state.click(LockscreenTarget::PowerConfirm, 2_100),
            LockAction::Power(SessionAction::Shutdown)
        );
        assert_eq!(
            state.click(LockscreenTarget::Power(SessionAction::Suspend), 2_200),
            LockAction::Changed
        );
        assert_eq!(state.power_pending, Some(SessionAction::Suspend));
        assert_eq!(
            state.click(LockscreenTarget::PowerConfirm, 2_300),
            LockAction::Power(SessionAction::Suspend)
        );
        // Cancel.
        state.click(LockscreenTarget::Power(SessionAction::Reboot), 2_300);
        assert_eq!(
            state.click(LockscreenTarget::PowerCancel, 2_400),
            LockAction::Changed
        );
        assert_eq!(state.power_pending, None);
    }

    #[test]
    fn pam_worker_runs_mock_backend_and_aborts() {
        let mut auth = PamAuth::new(Box::new(MockBackend {
            expected: "correct horse".into(),
        }));
        assert!(!auth.is_busy());
        let id = auth
            .submit(AuthRequest::new("login", "miles", "wrong"))
            .unwrap();
        assert!(auth.is_busy());
        assert!(auth
            .submit(AuthRequest::new("login", "miles", "x"))
            .is_none());
        let (done_id, result) = auth.wait(Duration::from_secs(5)).unwrap();
        assert_eq!(done_id, id);
        assert!(matches!(result, AuthResult::Failed(_)));
        assert!(!auth.is_busy());
        // Success case.
        let id2 = auth
            .submit(AuthRequest::new("login", "miles", "correct horse"))
            .unwrap();
        let (_, result) = auth.wait(Duration::from_secs(5)).unwrap();
        assert_eq!(result, AuthResult::Success);
        assert!(id2 > id);
        // Abort discards replies.
        let id3 = auth
            .submit(AuthRequest::new("login", "miles", "wrong"))
            .unwrap();
        auth.abort();
        assert!(!auth.is_busy());
        assert!(auth.request_id().is_none());
        // A new request still works after abort.
        let id4 = auth
            .submit(AuthRequest::new("login", "miles", "correct horse"))
            .unwrap();
        assert!(id4 > id3);
        let (done, result) = auth.wait(Duration::from_secs(5)).unwrap();
        assert_eq!(done, id4);
        assert_eq!(result, AuthResult::Success);
    }

    #[test]
    fn helper_result_parsing_is_bounded_and_safe() {
        assert_eq!(parse_helper_result(b"", b"", Some(0)), AuthResult::Success);
        assert_eq!(
            parse_helper_result(b"", b"pamtester: Authentication failure\n", Some(1)),
            AuthResult::Failed("pamtester: Authentication failure".into())
        );
        assert_eq!(
            parse_helper_result(b"", b"", Some(1)),
            AuthResult::Failed("Incorrect password".into())
        );
        assert_eq!(
            parse_helper_result(b"", b"", Some(7)),
            AuthResult::Error("PAM helper exited with status 7".into())
        );
        assert!(matches!(
            parse_helper_result(b"", b"", None),
            AuthResult::Error(_)
        ));
        let long = "x".repeat(500);
        match parse_helper_result(b"", long.as_bytes(), Some(1)) {
            AuthResult::Failed(msg) => assert_eq!(msg.chars().count(), 200),
            other => panic!("expected failed, got {other:?}"),
        }
        // Clear reporting when no helper is available.
        let mut missing = MissingBackend;
        match missing.authenticate(&AuthRequest::new("login", "miles", "x")) {
            AuthResult::Error(msg) => assert!(msg.contains("No PAM backend available")),
            other => panic!("expected error, got {other:?}"),
        }
    }

    #[test]
    fn libpam_rejects_nul_inputs_without_calling_pam() {
        assert!(matches!(
            libpam_authenticate("login", "bad\0user", "x"),
            AuthResult::Error(_)
        ));
        assert!(matches!(
            libpam_authenticate("login", "miles", "bad\0password"),
            AuthResult::Error(_)
        ));
        assert!(matches!(
            libpam_authenticate("bad\0service", "miles", "x"),
            AuthResult::Error(_)
        ));
    }

    #[test]
    fn scene_hits_and_layouts_two_column_and_compact() {
        let lk = look();
        let theme = ThemePalette::default();
        let mut state = locked_state();
        let now = 1_000_000;
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, now);
        assert!(!ui.scene.rects.is_empty());
        assert!(!ui.scene.texts.is_empty());
        assert!(ui.layout.auth.is_some());
        assert!(ui.layout.media_card.is_some());
        assert!(ui.layout.notif_card.is_some());
        assert!(ui.layout.weather_rect.is_some());
        assert!(ui.layout.chips_rect.is_some());
        assert!(ui.hits.len() > 5);
        // Field click engages; submit hit starts auth.
        let auth = ui.layout.auth.unwrap();
        assert_eq!(
            ui.hit_test(auth.pill.cx(), auth.pill.cy()),
            Some(LockscreenTarget::Field)
        );
        assert_eq!(
            ui.hit_test(auth.submit.cx(), auth.submit.cy()),
            Some(LockscreenTarget::Submit)
        );
        // Backdrop click disengages.
        assert_eq!(ui.hit_test(5.0, 5.0), Some(LockscreenTarget::Backdrop));
        // Media buttons.
        let prev = ui.layout.media_buttons[0].unwrap();
        assert_eq!(
            ui.hit_test(prev.cx(), prev.cy()),
            Some(LockscreenTarget::MediaPrevious)
        );
        // Power buttons visible.
        let power = &ui.layout.power_buttons;
        assert_eq!(power.len(), 5);
        let suspend_rect = power[0].1;
        assert_eq!(
            ui.hit_test(suspend_rect.cx(), suspend_rect.cy()),
            Some(LockscreenTarget::Power(SessionAction::Suspend))
        );
        // Typing fills the field and shows the eye; eye toggles reveal.
        for ch in "secret".chars() {
            state.handle_key(LockKey::Char(ch), 200);
        }
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, now);
        let auth = ui.layout.auth.unwrap();
        let eye = auth.eye.expect("eye button visible with text");
        assert_eq!(
            ui.hit_test(eye.cx(), eye.cy()),
            Some(LockscreenTarget::ToggleReveal)
        );
        assert_eq!(
            state.click(LockscreenTarget::ToggleReveal, 300),
            LockAction::Changed
        );
        assert!(state.field.reveal);
        assert_eq!(
            state.click(LockscreenTarget::Submit, 310),
            LockAction::Submit
        );
        assert!(state.busy());
        // Busy scene draws a spinner and hides the eye.
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, now);
        assert!(ui.layout.auth.unwrap().eye.is_none());
        // Failed state shows error status and shakes the pill.
        state.apply_auth_result(AuthResult::Failed(String::new()), 1_000);
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, now);
        assert!(ui.scene.texts.iter().any(|t| t.text.contains("tries left")));

        // Compact / narrow layout keeps field usable.
        let mut compact_state = locked_state();
        compact_state.weather = None;
        let ui = build_lockscreen_ui(&compact_state, &theme, &lk, 820.0, 600.0, now);
        assert!(ui.layout.compact);
        let auth = ui.layout.auth.expect("compact auth card");
        assert!(auth.pill.w > 100.0);
        assert_eq!(
            ui.hit_test(auth.submit.cx(), auth.submit.cy()),
            Some(LockscreenTarget::Submit)
        );
        // Very small output still produces sane geometry.
        let ui = build_lockscreen_ui(&compact_state, &theme, &lk, 640.0, 480.0, now);
        assert!(ui.layout.auth.is_some());
        assert!(ui.layout.pad > 0.0);
    }

    #[test]
    fn secondary_screen_has_clock_only_and_power_pending_scene() {
        let lk = look();
        let theme = ThemePalette::default();
        let mut state = locked_state();
        state.primary = false;
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, 2_000);
        assert!(ui.layout.auth.is_none());
        assert!(ui.layout.power_bar.is_none());
        assert!(ui.scene.texts.iter().any(|t| t.text == "Locked"));
        assert_eq!(ui.hit_test(5.0, 5.0), Some(LockscreenTarget::Backdrop));

        // Primary pending power confirmation shows the Confirm? pill hit
        // (no cancel button; clicking away recants).
        let mut state = locked_state();
        state.click(LockscreenTarget::Power(SessionAction::Reboot), 500);
        let ui = build_lockscreen_ui(&state, &theme, &lk, 1920.0, 1080.0, 2_000);
        assert!(ui.layout.power_cancel.is_none());
        assert!(ui.layout.power_confirm.is_some());
        let confirm = ui.layout.power_confirm.unwrap();
        assert_eq!(
            ui.hit_test(confirm.cx(), confirm.cy()),
            Some(LockscreenTarget::PowerConfirm)
        );
        assert!(ui.scene.texts.iter().any(|t| t.text == "Confirm?"));
    }

    #[test]
    fn power_confirm_pill_expands_from_clicked_side() {
        let lk = look();
        let theme = ThemePalette::default();
        let plain = locked_state();
        let normal = draw_power_bar(&plain, &theme, &lk, 100.0, 700.0, 1_000);
        let first = normal.buttons[0].1;
        let last = normal.buttons[normal.buttons.len() - 1].1;

        // Sleep (leftmost): pill anchored at its left edge, grows right.
        let mut sleepy = locked_state();
        sleepy.click(LockscreenTarget::Power(SessionAction::Suspend), 1_000);
        let mid = draw_power_bar(&sleepy, &theme, &lk, 100.0, 700.0, 1_190);
        let pill = mid.confirm.expect("pill mid-expansion");
        assert!((pill.x - first.x).abs() < 0.01, "left pill anchors left");
        assert!(
            pill.w > first.w && pill.w < normal.bar.w,
            "pill growing: {}",
            pill.w
        );

        // Shutdown (rightmost): pill anchored at its right edge, grows left.
        let mut doomed = locked_state();
        doomed.click(LockscreenTarget::Power(SessionAction::Shutdown), 1_000);
        let mid = draw_power_bar(&doomed, &theme, &lk, 100.0, 700.0, 1_190);
        let pill = mid.confirm.expect("pill mid-expansion");
        assert!(
            (pill.right() - last.right()).abs() < 0.01,
            "right pill anchors right"
        );
        assert!(
            pill.w > last.w && pill.w < normal.bar.w,
            "pill growing: {}",
            pill.w
        );
        // Settled pill fits just the label.
        let done = draw_power_bar(&doomed, &theme, &lk, 100.0, 700.0, 5_000);
        let pill = done.confirm.expect("settled pill");
        assert!(
            pill.w < normal.bar.w * 0.6,
            "settled pill just fits: {}",
            pill.w
        );
    }

    #[test]
    fn repeated_keys_do_not_restart_focus_appearance() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::new("miles", "Miles Davis"));
        state.lock(0);
        state.handle_key(LockKey::Char('a'), 100);
        assert!(state.focused);
        assert_eq!(state.last_engage_ms, 100);
        state.handle_key(LockKey::Char('b'), 300);
        state.handle_key(LockKey::Char('c'), 500);
        assert_eq!(
            state.last_engage_ms, 100,
            "typing must not restart the focus/appearance ramp"
        );
        let frame = state.frame_at(100 + lk.ms(520.0) as u64, &lk);
        assert_eq!(frame.focus_k, 1.0);
    }

    #[test]
    fn lockscreen_wallpaper_scrim_uses_content_tone() {
        let lk = look();
        let theme = ThemePalette::default();
        let state = locked_state();
        let now = 2_000_000;
        let dark = build_lockscreen_ui_with_tone(
            &state,
            &theme,
            &lk,
            1920.0,
            1080.0,
            now,
            Some(glint::backdrop::ImageTone {
                luminance: 0.1,
                chroma: 0.05,
            }),
        );
        let bright = build_lockscreen_ui_with_tone(
            &state,
            &theme,
            &lk,
            1920.0,
            1080.0,
            now,
            Some(glint::backdrop::ImageTone {
                luminance: 0.9,
                chroma: 0.1,
            }),
        );
        let scrim_alpha = |ui: &LockscreenUi| ui.scene.rects[0].fill[3];
        assert!(
            scrim_alpha(&bright) > scrim_alpha(&dark) + 0.1,
            "bright wallpaper should dim more: dark {} bright {}",
            scrim_alpha(&dark),
            scrim_alpha(&bright)
        );
    }

    #[test]
    fn animation_frames_lock_unlock_and_wrong_password_shake() {
        let lk = look();
        let mut state = LockscreenState::new(LockUser::new("miles", "Miles Davis"));
        state.lock(0);
        let f0 = state.frame_at(0, &lk);
        assert_eq!(f0.enter_t, 0.0);
        assert_eq!(f0.shade, 0.0);
        let f_mid = state.frame_at(200, &lk);
        assert!(f_mid.enter_t > 0.0 && f_mid.enter_t < 1.0);
        assert!(f_mid.shade > 0.0);
        assert!(f_mid.reveal(0.0) > 0.0);
        // Cards reveal later than weather.
        assert!(f_mid.reveal(0.0) >= f_mid.reveal(0.42));
        assert!(f_mid.blur_radius > 0.0);
        let f_end = state.frame_at(5_000, &lk);
        assert_eq!(f_end.enter_t, 1.0);
        assert_eq!(f_end.enter, 1.0);
        assert_eq!(f_end.out, 1.0);
        assert_eq!(f_end.stage_alpha, 1.0);
        // Focus raises blur and scales backdrop slightly, ramping over
        // 520ms instead of popping.
        state.engage(5_100);
        let ff = state.frame_at(5_200, &lk);
        assert!(
            ff.focus_k > 0.0 && ff.focus_k < 1.0,
            "focus_k {}",
            ff.focus_k
        );
        assert!(ff.blur_radius > f_end.blur_radius);
        let settled = state.frame_at(5_100 + lk.ms(520.0) as u64 + 1, &lk);
        assert_eq!(settled.focus_k, 1.0);
        // Disengage ramps back down.
        state.disengage(6_000);
        let mid = state.frame_at(6_100, &lk);
        assert!(
            mid.focus_k > 0.0 && mid.focus_k < 1.0,
            "focus_k {}",
            mid.focus_k
        );
        assert_eq!(
            state.frame_at(6_000 + lk.ms(520.0) as u64 + 1, &lk).focus_k,
            0.0
        );
        // Wrong-password shake offset is non-zero during animation and zero after.
        state.fail("nope", 6_000);
        assert!(state.shake_offset(6_010, &lk) < 0.0);
        assert_eq!(state.shake_offset(6_500, &lk), 0.0);
        // Request unlock drives exit fade.
        state.request_unlock(7_000);
        let fx = state.frame_at(7_050, &lk);
        assert!(fx.exit_u > 0.0 && fx.out < 1.0);
        assert_eq!(state.frame_at(8_000, &lk).out, 0.0);
    }

    #[test]
    fn layout_short_and_media_time() {
        let mut state = LockscreenState::default();
        state.layout = "English (US)".into();
        assert_eq!(state.layout_short(), "US");
        state.layout = "German".into();
        assert_eq!(state.layout_short(), "GERMAN");
        state.layout = "".into();
        assert_eq!(state.layout_short(), "");
        assert_eq!(LockMedia::format_time(65.4), "1:05");
        assert_eq!(LockMedia::format_time(-3.0), "0:00");
        let mut media = LockMedia::new("A", "B");
        media.length_secs = 200.0;
        media.position_secs = 50.0;
        assert!((media.progress() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn beads_sync_insert_delete_clear_and_paste_lag() {
        let mut field = LockField::default();
        for ch in "abc".chars() {
            field.insert_char(ch);
            field.sync_beads(1_000);
        }
        assert_eq!(
            field
                .beads
                .iter()
                .filter(|b| b.dying_since.is_none())
                .count(),
            3
        );
        assert!(field
            .beads
            .iter()
            .all(|b| b.born_ms == 1_000 && b.lag_ms == 0));
        // Shapes dealt without immediate repeats.
        let shapes: Vec<_> = field.beads.iter().map(|b| b.shape).collect();
        assert!(shapes.windows(2).all(|w| w[0] != w[1]));

        // Backspace: last bead dies in place, others stay live.
        field.backspace();
        field.sync_beads(2_000);
        let dying: Vec<_> = field
            .beads
            .iter()
            .filter(|b| b.dying_since == Some(2_000))
            .collect();
        assert_eq!(dying.len(), 1);
        assert_eq!(
            field
                .beads
                .iter()
                .filter(|b| b.dying_since.is_none())
                .count(),
            2
        );

        // Mid-string insert deals one bead at the cursor.
        field.move_home(false);
        field.insert_char('X');
        field.sync_beads(3_000);
        assert_eq!(field.text(), "Xab");
        assert_eq!(
            field
                .beads
                .iter()
                .filter(|b| b.dying_since.is_none())
                .count(),
            3
        );
        assert_eq!(field.beads[0].born_ms, 3_000);

        // Paste staggers by 24ms per char, capped at the 13th.
        let mut paste = LockField::default();
        paste.insert_text("0123456789abcd");
        paste.sync_beads(5_000);
        let lags: Vec<u64> = paste.beads.iter().map(|b| b.lag_ms).collect();
        assert_eq!(lags[0], 0);
        assert_eq!(lags[1], 24);
        assert_eq!(lags[12], 288);
        assert_eq!(lags[13], 288);

        // Clear-all marks every bead dying with the hold flag.
        paste.clear();
        paste.sync_beads(6_000);
        assert!(
            paste
                .beads
                .iter()
                .filter(|b| b.dying_since.is_some())
                .count()
                >= 14
        );
        assert!(paste.beads.iter().take(14).all(|b| b.hold));

        // Dying beads prune after the death window.
        paste.sync_beads(6_000 + 901);
        assert!(paste.beads.iter().all(|b| b.dying_since.is_none()));
    }

    #[test]
    fn bead_pick_sweeps_from_selection_start() {
        let mut field = LockField::default();
        field.insert_text("abcd");
        field.sync_beads(1_000);
        field.move_home(false);
        field.move_right(true);
        field.move_right(true); // selection (0,2)
        field.sync_beads(2_000);
        let lk = look();
        let sel = field.selection();
        let metrics = auth_field_metrics(&lk);
        let at = |idx: usize, now: u64| {
            bead_pick(
                &field.beads[idx],
                idx,
                now,
                sel,
                field.pick_since_ms,
                &metrics,
            )
        };
        assert_eq!(at(0, 2_000), 0.0);
        assert!(at(0, 2_100) > 0.3);
        assert!(at(1, 2_100) < at(0, 2_100)); // delayed by one bead
        assert_eq!(at(2, 2_100), 0.0);
        assert!((at(1, 2_000 + lk.ms(560.0) as u64 + 22) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn password_beads_settle_to_twelve_dot_with_four_gap() {
        let dot = 12.0;
        let gap = 4.0;
        let pitch = dot + gap;
        assert!((bead_dot_diameter(dot, 1.0, 1.0) - 12.0).abs() < 1e-6);
        assert!((bead_dot_diameter(dot, 1.0, 0.0) - 18.0).abs() < 1e-6);
        assert!((bead_dot_diameter(dot, 1.0, 0.5) - 15.0).abs() < 1e-6);
        assert!((bead_slot_width(pitch, 1.0, 1.0) - pitch).abs() < 1e-6);
        assert!(
            bead_slot_width(pitch, 1.0, 0.0) > pitch,
            "landing bead opens"
        );
        assert!((bead_slot_width(pitch, 0.0, 0.0) - pitch * 0.30).abs() < 1e-6);
    }

    #[test]
    fn revealed_password_slots_use_advance_and_shift_on_overflow() {
        let pitch = 16.0;
        let gap = 4.0;
        assert!((revealed_slot_width(pitch, gap, 3.0) - pitch).abs() < 1e-6);
        assert!(
            (revealed_slot_width(pitch, gap, 30.0) - (30.0 + gap / 3.0)).abs() < 1e-6,
            "wide glyph gets its own advance plus a third of the gap"
        );
        let chars: Vec<char> = "iWi".chars().collect();
        let measure =
            |text: &str, size: f32| crate::render::paint::full_text_width(text, size, 0.0);
        let (widths, shift) = revealed_slot_layout(&chars, pitch, gap, 30.0, 1000.0, &measure);
        assert_eq!(widths.len(), 3);
        assert!(widths.iter().all(|w| *w >= pitch - 1e-6));
        assert!(widths[1] > widths[0], "wide glyph gets a wider slot");
        assert_eq!(shift, 0.0);
        let (_, shift) = revealed_slot_layout(&chars, pitch, gap, 15.0, 10.0, &measure);
        assert!(shift < 0.0, "overflow keeps the newest end visible");
    }

    #[test]
    fn password_bead_paint_uses_settled_dot_and_reveal_slot_caret() {
        let lk = look();
        let mut state = locked_state();
        state.field.secret = true;
        state.field.reveal = false;
        state.field.insert_text("a");
        state.field.sync_beads(1_000);
        state.focused = true;

        let mut scene = Scene::new([0.0; 4]);
        draw_password_beads(
            &mut scene,
            &state,
            &ThemePalette::default(),
            &lk,
            200.0,
            40.0,
            500.0,
            6_000,
            rgba([1, 2, 3], 1.0),
            rgba([4, 5, 6], 1.0),
        );
        let dot = lk.dp(12.0).max(4.0);
        let shape = scene.shapes.iter().next().expect("settled bead missing");
        assert!(
            (shape.w - bead_dot_diameter(dot, 1.0, 1.0)).abs() < 0.01,
            "settled bead {} should be 12dp",
            shape.w
        );

        state.field.reveal = true;
        state.field.reveal_since_ms = 6_000;
        state.field.reset_caret_blink(6_500);
        let mut revealed = Scene::new([0.0; 4]);
        draw_password_beads(
            &mut revealed,
            &state,
            &ThemePalette::default(),
            &lk,
            200.0,
            40.0,
            500.0,
            6_500,
            rgba([1, 2, 3], 1.0),
            rgba([4, 5, 6], 1.0),
        );
        let caret = revealed
            .rects
            .iter()
            .find(|r| {
                (r.w - lk.dp(2.0).max(1.0)).abs() < 0.01
                    && (r.h - line_height(lk.fs(15.0).max(11.0))).abs() < 0.01
            })
            .expect("revealed caret missing");
        assert!(
            caret.x > 40.0,
            "caret follows the slot boundary, not the string origin: {}",
            caret.x
        );
    }

    #[test]
    fn clock_block_metrics_agree_and_slots_do_not_overlap() {
        let lk = look();
        for unit in [44.0f32, 96.0, 160.0, 200.0] {
            for focus_k in [0.0f32, 0.5, 1.0] {
                let m = clock_block_metrics(unit, focus_k, &lk);
                assert!((m.k - (1.0 - 0.48 * focus_k)).abs() < 1e-6);
                assert!((m.stack_h - unit * 1.64 * m.k).abs() < 1e-3);
                let expected = m.stack_h
                    + m.meta_gap
                    + crate::render::line_height(m.date_size)
                    + lk.dp(4.0)
                    + crate::render::line_height(m.greet_size);
                assert!((m.total_h - expected).abs() < 1e-3);
            }
        }
        // Hour and minute glyph boxes sit in adjacent 0.82*unit slots:
        // their line-box tops differ by exactly one slot height.
        let state = locked_state();
        let ui = build_lockscreen_ui(
            &state,
            &ThemePalette::default(),
            &lk,
            1920.0,
            1080.0,
            1_000_000,
        );
        let display: Vec<_> = ui
            .scene
            .texts
            .iter()
            .filter(|t| t.family == FontFamily::Display)
            .collect();
        assert!(display.len() >= 2, "clock texts present");
        let unit = (1080.0f32 * 0.155).min(lk.dp(178.0).max(48.0));
        let slot = display[1].y - display[0].y;
        assert!(
            (slot - unit * 0.82).abs() < 1.5,
            "slot {slot} vs {}",
            unit * 0.82
        );
    }
    #[test]
    fn password_word_navigation_selection_and_deletion() {
        let mut field = LockField::default();
        field.insert_text("alpha beta gamma");
        assert_eq!(field.cursor, 16);
        assert!(field.move_word_left(false));
        assert_eq!(field.cursor, 11);
        assert!(field.move_word_left(false));
        assert_eq!(field.cursor, 6);
        assert!(field.move_word_left(false));
        assert_eq!(field.cursor, 0);
        assert!(field.move_word_right(false));
        assert_eq!(field.cursor, 5);
        // Shift word selection extends the anchor.
        field.cursor = 0;
        field.selection_anchor = None;
        assert!(field.move_word_right(true));
        assert_eq!(field.selection(), Some((0, 5)));
        assert_eq!(field.selected_text(), "alpha");
        assert!(field.delete_word_right());
        assert_eq!(field.text(), " beta gamma");
        // Ctrl+Backspace removes a word and its preceding whitespace.
        field.clear();
        field.insert_text("alpha beta gamma");
        assert!(field.delete_word_left());
        assert_eq!(field.text(), "alpha beta ");
        assert_eq!(field.cursor, 11);
        field.clear();
        field.insert_text("  alpha beta");
        field.cursor = 0;
        assert!(field.delete_word_right());
        assert_eq!(field.text(), " beta");
        assert_eq!(field.cursor, 0);
    }

    #[test]
    fn caret_blinks_when_idle_and_resets_on_keyboard_activity() {
        let lk = look();
        let mut state = locked_state();
        assert_eq!(
            state.handle_key(LockKey::Char('a'), 100),
            LockAction::Changed
        );
        assert!(state.focused);
        assert!(state.caret_visible);
        assert_eq!(state.field.caret_blink.epoch_ms(), 100);
        // Still solid at 100ms, hidden at 600ms, visible again after a full second.
        let early = state.tick(200, &lk);
        assert!(state.caret_visible);
        assert!(!early.changed);
        let _hidden = state.tick(700, &lk);
        assert!(!state.caret_visible);
        let _shown = state.tick(1_200, &lk);
        assert!(state.caret_visible);
        // Cursor movement resets the blink to solid immediately.
        state.tick(1_700, &lk);
        assert!(!state.caret_visible);
        assert_eq!(
            state.handle_key(LockKey::WordLeft, 1_800),
            LockAction::Changed
        );
        assert!(state.caret_visible);
        assert_eq!(state.field.caret_blink.epoch_ms(), 1_800);
    }
}
