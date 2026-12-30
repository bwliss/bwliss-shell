// SPDX-License-Identifier: MPL-2.0
//! Running the shell as several processes instead of one.
//!
//! Every process runs the same program, but only shows the surfaces and starts
//! the services its part owns. A small supervisor starts the parts and brings
//! back any that crash. Without the setting there is one process, which is
//! [`Part::All`] and owns everything.

use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command as ProcessCommand};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use bwliss_core::ipc::{self, Command};

pub const PREFERENCE: &str = "processIsolation";
/// Exists while the session is locked.
pub const LOCKED: &str = "locked";
/// Exists while the screen is being captured or recorded.
pub const CAPTURING: &str = "capturing";
/// Where the bar's logo is, as `x y w h`.
pub const LOGO: &str = "logo";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Part {
    All = 0,
    /// Bar, tray, control centre, media, clock and notifications. Also the
    /// address `bwlissctl` talks to.
    Bar,
    Dock,
    /// App menu and emoji picker.
    Launcher,
    /// Widgets, desktop icons, wallpaper and the loading screen.
    Desktop,
    /// Settings window; the only part that applies system-wide settings.
    Settings,
    /// Lock screen and idle handling.
    Lock,
    /// On-screen displays, password prompts, captures, overview, switcher and
    /// the session menu.
    Overlays,
}

static CURRENT: AtomicU8 = AtomicU8::new(Part::All as u8);

impl Part {
    pub const SEPARATE: [Part; 7] = [
        Part::Desktop,
        Part::Bar,
        Part::Dock,
        Part::Launcher,
        Part::Lock,
        Part::Overlays,
        Part::Settings,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Part::All => "all",
            Part::Bar => "bar",
            Part::Dock => "dock",
            Part::Launcher => "launcher",
            Part::Desktop => "desktop",
            Part::Settings => "settings",
            Part::Lock => "lock",
            Part::Overlays => "overlays",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::SEPARATE.into_iter().find(|part| part.name() == name)
    }

    /// The part that acts on a command.
    pub fn for_command(command: &Command) -> Self {
        match command {
            Command::SettingsToggle
            | Command::SettingsOpen
            | Command::SettingsClose
            | Command::SettingsShow(_) => Part::Settings,
            Command::LauncherToggle
            | Command::LauncherOpen
            | Command::LauncherClose
            | Command::LauncherClipboard
            | Command::LauncherQuery(_)
            | Command::EmojiToggle
            | Command::EmojiOpen
            | Command::EmojiOpenTab(_)
            | Command::EmojiClose => Part::Launcher,
            Command::WallpaperNext | Command::WallpaperPrev | Command::OnboardingOpen => {
                Part::Desktop
            }
            Command::Screenshot
            | Command::ScreenshotText
            | Command::ScreenshotColor
            | Command::ScreenshotRecord
            | Command::OverviewToggle
            | Command::OverviewClose
            | Command::SessionToggle
            | Command::SessionOpen
            | Command::SessionClose
            | Command::SwitcherNext
            | Command::SwitcherPrev => Part::Overlays,
            Command::Lock | Command::Unlock => Part::Lock,
            Command::FilesOpen
            | Command::FilesClose
            | Command::ClockOpen(_)
            | Command::ClockClose
            | Command::ClockToggle
            | Command::NotificationsToggle
            | Command::NotificationsOpen
            | Command::NotificationsClose
            | Command::ControlCentreOpen
            | Command::ControlCentreStudio => Part::Bar,
        }
    }
}

pub fn current() -> Part {
    let raw = CURRENT.load(Ordering::Relaxed);
    Part::SEPARATE
        .into_iter()
        .find(|part| *part as u8 == raw)
        .unwrap_or(Part::All)
}

/// Whether this process is one of several.
pub fn separate() -> bool {
    current() != Part::All
}

/// Whether this process is responsible for `part`.
pub fn owns(part: Part) -> bool {
    let current = current();
    current == Part::All || current == part
}

pub fn become_part(part: Part) {
    CURRENT.store(part as u8, Ordering::Relaxed);
    if let Ok(name) = std::ffi::CString::new(format!("bwliss-{}", part.name())) {
        // SAFETY: `name` is a valid C string for the length of the call.
        unsafe { libc::prctl(libc::PR_SET_NAME, name.as_ptr()) };
    }
}

/// The socket this process listens on.
pub fn bind_ipc() -> io::Result<ipc::Server> {
    match current() {
        Part::All | Part::Bar => ipc::Server::bind(),
        part => ipc::Server::bind_part(part.name()),
    }
}

/// Passes a command to the part that owns it.
pub fn forward(command: &Command) {
    let part = Part::for_command(command);
    let sent = match part {
        Part::Bar => ipc::send(command),
        part => ipc::send_part(part.name(), command),
    };
    if let Err(err) = sent {
        atomical::log_error!("Bwliss: the {} part did not answer: {err}", part.name());
    }
}

/// Raises or clears a flag the other parts can see.
pub fn set_flag(name: &str, on: bool) {
    let Ok(path) = ipc::shared_file(name) else {
        return;
    };
    let result = if on {
        std::fs::write(&path, b"")
    } else {
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    };
    if let Err(err) = result {
        atomical::log_error!("Bwliss: could not update {}: {err}", path.display());
    }
}

pub fn flag(name: &str) -> bool {
    ipc::shared_file(name).is_ok_and(|path| path.exists())
}

pub fn publish_rect(name: &str, rect: Option<[f32; 4]>) {
    let Some([x, y, w, h]) = rect else {
        set_flag(name, false);
        return;
    };
    if let Ok(path) = ipc::shared_file(name) {
        let _ = std::fs::write(path, format!("{x} {y} {w} {h}"));
    }
}

pub fn published_rect(name: &str) -> Option<[f32; 4]> {
    parse_rect(&std::fs::read_to_string(ipc::shared_file(name).ok()?).ok()?)
}

fn parse_rect(text: &str) -> Option<[f32; 4]> {
    let mut values = text.split_whitespace().map(str::parse::<f32>);
    let rect = [
        values.next()?.ok()?,
        values.next()?.ok()?,
        values.next()?.ok()?,
        values.next()?.ok()?,
    ];
    (values.next().is_none() && rect.iter().all(|value| value.is_finite())).then_some(rect)
}

/// Whether the "Separate processes" setting is on.
pub fn wanted() -> bool {
    configure_system::preferences::Preferences::load().is_ok_and(|prefs| {
        prefs
            .extra
            .get(PREFERENCE)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    })
}

/// How long to wait before restarting a part that has failed `failures` times
/// in quick succession.
fn restart_delay(failures: u32) -> Duration {
    Duration::from_millis(250_u64 << failures.saturating_sub(1).min(7))
}

struct Running {
    part: Part,
    child: Option<Child>,
    started: Instant,
    failures: u32,
    restart_at: Instant,
}

impl Running {
    /// A part that ran this long before stopping is not in a crash loop.
    const STEADY: Duration = Duration::from_secs(20);

    fn start(&mut self, onboarding: bool) {
        self.started = Instant::now();
        // `/proc/self/exe` keeps working after an update replaced the file.
        let mut command = ProcessCommand::new("/proc/self/exe");
        command
            .arg0("bwliss-shell")
            .args(["--part", self.part.name()])
            .env_remove("BWLISS_ONBOARDING");
        if onboarding {
            command.env("BWLISS_ONBOARDING", "1");
        }
        crate::status::apply_pdeathsig(&mut command);
        match command.spawn() {
            Ok(child) => {
                atomical::log_prod!("Bwliss: started {} (pid {})", self.part.name(), child.id());
                self.child = Some(child);
            }
            Err(err) => {
                atomical::log_error!("Bwliss: could not start {}: {err}", self.part.name());
                self.stopped();
            }
        }
    }

    fn stopped(&mut self) {
        self.child = None;
        self.failures = if self.started.elapsed() >= Self::STEADY {
            1
        } else {
            self.failures.saturating_add(1)
        };
        self.restart_at = Instant::now() + restart_delay(self.failures);
    }

    fn check(&mut self) {
        let Some(child) = self.child.as_mut() else {
            if Instant::now() >= self.restart_at {
                self.start(false);
            }
            return;
        };
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => {
                atomical::log_error!("Bwliss: {} stopped ({status}); restarting", self.part.name());
                self.stopped();
            }
            Err(err) => {
                atomical::log_error!("Bwliss: could not check {}: {err}", self.part.name());
                self.stopped();
            }
        }
    }
}

fn compositor_socket() -> io::Result<UnixStream> {
    let display =
        std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| std::ffi::OsString::from("wayland-0"));
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    UnixStream::connect(PathBuf::from(runtime).join(display))
}

/// Waits up to `timeout`. Returns whether the compositor hung up.
fn compositor_left(socket: &UnixStream, timeout: Duration) -> bool {
    let mut poll = libc::pollfd {
        fd: socket.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // SAFETY: `poll` is one valid pollfd for the length of the call.
    let ready = unsafe { libc::poll(&mut poll, 1, timeout.as_millis() as i32) };
    if ready < 0 {
        std::thread::sleep(timeout);
        return false;
    }
    ready > 0 && poll.revents & (libc::POLLHUP | libc::POLLERR) != 0
}

/// Runs every part in its own process until the compositor goes away.
pub fn supervise(onboarding: bool) -> io::Result<()> {
    let compositor = compositor_socket()?;
    for name in [LOCKED, CAPTURING, LOGO] {
        set_flag(name, false);
    }
    let now = Instant::now();
    let mut parts = Part::SEPARATE.map(|part| Running {
        part,
        child: None,
        started: now,
        failures: 0,
        restart_at: now,
    });
    for running in &mut parts {
        running.start(onboarding && running.part == Part::Desktop);
    }
    while !compositor_left(&compositor, Duration::from_millis(250)) {
        for running in &mut parts {
            running.check();
        }
    }
    atomical::log_prod!("Bwliss: the compositor is gone; stopping");
    // The parts notice the hangup themselves; this is for any that do not.
    std::thread::sleep(Duration::from_millis(500));
    for child in parts.iter_mut().filter_map(|running| running.child.as_mut()) {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for part in Part::SEPARATE {
            assert_eq!(Part::from_name(part.name()), Some(part));
        }
        assert_eq!(Part::from_name("all"), None);
        assert_eq!(Part::from_name("nope"), None);
    }

    #[test]
    fn one_process_owns_everything() {
        assert!(!separate());
        for part in Part::SEPARATE {
            assert!(owns(part));
        }
    }

    #[test]
    fn restarts_back_off_and_stay_bounded() {
        assert_eq!(restart_delay(1), Duration::from_millis(250));
        assert!(restart_delay(2) > restart_delay(1));
        assert_eq!(restart_delay(8), Duration::from_secs(32));
        assert_eq!(restart_delay(u32::MAX), restart_delay(8));
    }

    #[test]
    fn rects_are_parsed_strictly() {
        assert_eq!(parse_rect("1 2.5 3 4"), Some([1.0, 2.5, 3.0, 4.0]));
        assert_eq!(parse_rect("1 2 3"), None);
        assert_eq!(parse_rect("1 2 3 4 5"), None);
        assert_eq!(parse_rect("1 2 3 NaN"), None);
    }
}
