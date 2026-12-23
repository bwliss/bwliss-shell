// SPDX-License-Identifier: LicenseRef-Unknown
//! PAM authentication worker, helpers and auth result types.

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockParts {
    pub hour: String,
    pub minute: String,
    pub meridiem: String,
    pub time: String,
    pub date: String,
    pub greeting: String,
}

pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32)
}

/// Formats local clock data from a Unix timestamp and UTC offset.
pub fn clock_parts(now_secs: i64, utc_offset_secs: i32, clock_24h: bool) -> ClockParts {
    let local = now_secs.saturating_add(i64::from(utc_offset_secs));
    let days = local.div_euclid(86_400);
    let secs_of_day = local.rem_euclid(86_400);
    let hour24 = (secs_of_day / 3_600) as u32;
    let minute = ((secs_of_day % 3_600) / 60) as u32;
    let (hour_display, meridiem) = if clock_24h {
        (hour24, String::new())
    } else {
        let h = match hour24 % 12 {
            0 => 12,
            other => other,
        };
        (h, if hour24 < 12 { "AM" } else { "PM" }.to_owned())
    };
    let hour = if clock_24h && hour_display < 10 {
        format!("0{hour_display}")
    } else {
        format!("{hour_display}")
    };
    let minute = format!("{minute:02}");
    let time = format!("{hour}:{minute}");
    let (year, month, day) = civil_from_days(days);
    let weekday = WEEKDAYS[((days + 4).rem_euclid(7)) as usize];
    let month_name = MONTHS[(month.saturating_sub(1) as usize).min(11)];
    let date = format!("{weekday}, {day} {month_name}");
    let _ = year;
    let greeting = match hour24 {
        0..=4 => "Still up?",
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=21 => "Good evening",
        _ => "Good night",
    };
    ClockParts {
        hour,
        minute,
        meridiem,
        time,
        date,
        greeting: greeting.to_owned(),
    }
}

pub fn format_utc_date(now_secs: i64) -> String {
    clock_parts(now_secs, 0, true).date
}

// ---------------------------------------------------------------------------
// PAM authentication helper (no C ABI linking; external helper only)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthResult {
    Success,
    Failed(String),
    Error(String),
}

/// Authentication request. `Debug` redacts the password; the secret is kept
/// private and only exposed via [`AuthRequest::password`] for the worker.
pub struct AuthRequest {
    pub service: String,
    pub username: String,
    pub password: String,
}

impl AuthRequest {
    pub fn new(service: impl Into<String>, username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            username: username.into(),
            password: password.into(),
        }
    }

    pub fn password(&self) -> &str {
        &self.password
    }
}

impl Clone for AuthRequest {
    fn clone(&self) -> Self {
        Self {
            service: self.service.clone(),
            username: self.username.clone(),
            password: self.password.clone(),
        }
    }
}

impl fmt::Debug for AuthRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthRequest")
            .field("service", &self.service)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl PartialEq for AuthRequest {
    fn eq(&self, other: &Self) -> bool {
        self.service == other.service
            && self.username == other.username
            && self.password == other.password
    }
}

impl Eq for AuthRequest {}

/// Pluggable backend. Implementations must not log or persist the password.
pub trait AuthBackend: Send {
    fn authenticate(&mut self, request: &AuthRequest) -> AuthResult;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PamHelperKind {
    Pamtester,
    Kcheckpass,
    Custom,
}

impl PamHelperKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pamtester => "pamtester",
            Self::Kcheckpass => "kcheckpass",
            Self::Custom => "custom helper",
        }
    }
}

/// An external PAM conversation helper. Preferred: `pamtester <service>
/// <user> authenticate` with the password on stdin. Fallback:
/// `kcheckpass -c <user>`. `$BWLISS_PAM_HELPER <service> <user>` (password on
/// stdin) overrides detection for custom deployments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PamHelper {
    pub kind: PamHelperKind,
    pub program: PathBuf,
    pub service: String,
}

impl PamHelper {
    pub fn detect() -> Option<Self> {
        Self::detect_with_service(PAM_SERVICE_DEFAULT)
    }

    pub fn detect_with_service(service: &str) -> Option<Self> {
        if let Some(custom) = std::env::var_os("BWLISS_PAM_HELPER") {
            let path = PathBuf::from(custom);
            if !path.as_os_str().is_empty() && path.is_file() {
                return Some(Self {
                    kind: PamHelperKind::Custom,
                    program: path,
                    service: service.to_owned(),
                });
            }
        }
        for candidate in [
            "/usr/bin/pamtester",
            "/usr/local/bin/pamtester",
            "/bin/pamtester",
        ] {
            let path = Path::new(candidate);
            if path.is_file() {
                return Some(Self {
                    kind: PamHelperKind::Pamtester,
                    program: path.to_path_buf(),
                    service: service.to_owned(),
                });
            }
        }
        if let Some(program) = find_on_path("pamtester") {
            return Some(Self {
                kind: PamHelperKind::Pamtester,
                program,
                service: service.to_owned(),
            });
        }
        for candidate in ["/usr/bin/kcheckpass", "/usr/local/bin/kcheckpass"] {
            let path = Path::new(candidate);
            if path.is_file() {
                return Some(Self {
                    kind: PamHelperKind::Kcheckpass,
                    program: path.to_path_buf(),
                    service: service.to_owned(),
                });
            }
        }
        if let Some(program) = find_on_path("kcheckpass") {
            return Some(Self {
                kind: PamHelperKind::Kcheckpass,
                program,
                service: service.to_owned(),
            });
        }
        None
    }

    pub fn command_for(&self, request: &AuthRequest) -> Command {
        let mut command = Command::new(&self.program);
        match self.kind {
            PamHelperKind::Pamtester => {
                command
                    .arg(&self.service)
                    .arg(&request.username)
                    .arg("authenticate");
            }
            PamHelperKind::Kcheckpass => {
                command.arg("-c").arg(&request.username);
            }
            PamHelperKind::Custom => {
                command.arg(&self.service).arg(&request.username);
            }
        }
        command
    }

    /// Runs the helper with the password on stdin (never in argv) and maps the
    /// exit status to an [`AuthResult`]. Output is bounded before parsing.
    fn authenticate(&self, request: &AuthRequest) -> AuthResult {
        let mut command = self.command_for(request);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                return AuthResult::Error(format!(
                    "Cannot start PAM helper {}: {err}",
                    self.program.display()
                ));
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(request.password().as_bytes());
            let _ = stdin.write_all(b"\n");
            // Dropping stdin closes the pipe so the helper sees EOF.
        }
        let output = match child.wait_with_output() {
            Ok(output) => output,
            Err(err) => {
                return AuthResult::Error(format!("PAM helper failed: {err}"));
            }
        };
        let code = output.status.code();
        parse_helper_result(&output.stdout, &output.stderr, code)
    }
}

/// Direct libpam backend via libsystematics (shared with KitWM's
/// emergency lock): talks to PAM in-process, so unlocking never depends
/// on an external `pamtester`/`kcheckpass` binary existing on the distro
/// (Arch ships neither in its official repositories).
pub struct LibPamBackend {
    pub service: String,
}

/// Runs one PAM authentication for `service`. Authentication failures map
/// to [`AuthResult::Failed`] with an empty message (the lockscreen adds
/// its tries-left copy); every other failure is an [`AuthResult::Error`].
pub fn libpam_authenticate(service: &str, username: &str, password: &str) -> AuthResult {
    match systematics::pam::authenticate(service, username, password) {
        systematics::pam::PamOutcome::Success => AuthResult::Success,
        systematics::pam::PamOutcome::Failed => AuthResult::Failed(String::new()),
        systematics::pam::PamOutcome::Error(message) => AuthResult::Error(message),
    }
}

impl AuthBackend for LibPamBackend {
    fn authenticate(&mut self, request: &AuthRequest) -> AuthResult {
        libpam_authenticate(&self.service, &request.username, request.password())
    }
}

/// Maps a helper's output/exit code to an [`AuthResult`]. Exit code 0 is
/// success; 1 is a failed attempt with the helper's last line as copy; other
/// codes are treated as an unavailable/broken helper. Output is truncated to
/// 200 characters and stripped of control characters.
pub fn parse_helper_result(stdout: &[u8], stderr: &[u8], exit_code: Option<i32>) -> AuthResult {
    if exit_code == Some(0) {
        return AuthResult::Success;
    }
    let clean = |bytes: &[u8]| -> Option<String> {
        let text = String::from_utf8_lossy(bytes);
        let line = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .last()?;
        let line: String = line
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        (!line.is_empty()).then_some(line)
    };
    let message = clean(stderr).or_else(|| clean(stdout));
    match exit_code {
        Some(1) => AuthResult::Failed(message.unwrap_or_else(|| "Incorrect password".into())),
        Some(code) => AuthResult::Error(
            message.unwrap_or_else(|| format!("PAM helper exited with status {code}")),
        ),
        None => AuthResult::Error(
            message.unwrap_or_else(|| "PAM helper was terminated".into()),
        ),
    }
}

pub struct CommandBackend {
    pub helper: PamHelper,
}

impl AuthBackend for CommandBackend {
    fn authenticate(&mut self, request: &AuthRequest) -> AuthResult {
        self.helper.authenticate(request)
    }
}

pub struct MissingBackend;

impl AuthBackend for MissingBackend {
    fn authenticate(&mut self, _request: &AuthRequest) -> AuthResult {
        AuthResult::Error(
            "No PAM backend available — libpam failed to load and no helper was found"
                .into(),
        )
    }
}

/// First executable named `name` on `$PATH` (the hardcoded prefixes in
/// [`PamHelper::detect_with_service`] miss `~/.local/bin` installs).
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub struct PamReply {
    pub id: u64,
    pub result: AuthResult,
}

/// Background authentication worker. At most one request runs at a time; a
/// bounded channel carries the result back. `abort` invalidates the in-flight
/// reply (the helper thread is left to finish and its result is discarded).
pub struct PamAuth {
    pub backend: Arc<Mutex<Box<dyn AuthBackend>>>,
    pub tx: Sender<PamReply>,
    pub rx: Receiver<PamReply>,
    pub in_flight: Option<u64>,
    pub next_id: u64,
    pub immediate: Option<PamReply>,
}

impl fmt::Debug for PamAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PamAuth")
            .field("in_flight", &self.in_flight)
            .finish()
    }
}

impl PamAuth {
    pub fn new(backend: Box<dyn AuthBackend>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            backend: Arc::new(Mutex::new(backend)),
            tx,
            rx,
            in_flight: None,
            next_id: 0,
            immediate: None,
        }
    }

    /// Worker using direct libpam for `service`.
    pub fn detected() -> Self {
        Self::detected_with_service(PAM_SERVICE_DEFAULT)
    }

    /// Worker for an explicit PAM service name. Direct libpam is the
    /// primary backend (no external helper needed); the helper chain is
    /// kept only for exotic deployments via
    /// [`Self::detected_with_helper_fallback`].
    pub fn detected_with_service(service: &str) -> Self {
        Self::new(Box::new(LibPamBackend {
            service: service.to_owned(),
        }))
    }

    /// Worker using the first available external PAM helper.
    pub fn detected_with_helper_fallback() -> Self {
        match PamHelper::detect() {
            Some(helper) => Self::new(Box::new(CommandBackend { helper })),
            None => Self::new(Box::new(MissingBackend)),
        }
    }

    pub fn helper_available() -> bool {
        PamHelper::detect().is_some()
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn request_id(&self) -> Option<u64> {
        self.in_flight
    }

    /// Starts an authentication request. Returns `None` if one is already in
    /// flight. The password is moved into the worker thread and dropped when
    /// `authenticate` returns.
    pub fn submit(&mut self, request: AuthRequest) -> Option<u64> {
        if self.in_flight.is_some() {
            return None;
        }
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        self.in_flight = Some(id);
        let backend = Arc::clone(&self.backend);
        let tx = self.tx.clone();
        let spawned = thread::Builder::new()
            .name("bwliss-pam-auth".into())
            .spawn(move || {
                let result = match backend.lock() {
                    Ok(mut guard) => guard.authenticate(&request),
                    Err(_) => AuthResult::Error("Authentication backend unavailable".into()),
                };
                let _ = tx.send(PamReply { id, result });
            });
        if spawned.is_err() {
            self.immediate = Some(PamReply {
                id,
                result: AuthResult::Error("Could not start the authentication worker".into()),
            });
        }
        Some(id)
    }

    /// Invalidates the current request; any late reply is ignored.
    pub fn abort(&mut self) {
        self.in_flight = None;
        self.immediate = None;
        loop {
            match self.rx.try_recv() {
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }

    pub fn accept_reply(&mut self, reply: PamReply) -> Option<(u64, AuthResult)> {
        if Some(reply.id) == self.in_flight {
            self.in_flight = None;
            Some((reply.id, reply.result))
        } else {
            None
        }
    }

    /// Non-blocking poll used by the Wayland event loop.
    pub fn poll(&mut self) -> Option<(u64, AuthResult)> {
        loop {
            if let Some(reply) = self.immediate.take() {
                if let Some(done) = self.accept_reply(reply) {
                    return Some(done);
                }
                continue;
            }
            match self.rx.try_recv() {
                Ok(reply) => {
                    if let Some(done) = self.accept_reply(reply) {
                        return Some(done);
                    }
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => return None,
            }
        }
    }

    /// Blocking wait with timeout (handy for tests and synchronous callers).
    pub fn wait(&mut self, timeout: Duration) -> Option<(u64, AuthResult)> {
        if let Some(done) = self.poll() {
            return Some(done);
        }
        if self.in_flight.is_none() {
            return None;
        }
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            match self.rx.recv_timeout(remaining) {
                Ok(reply) => {
                    if let Some(done) = self.accept_reply(reply) {
                        return Some(done);
                    }
                }
                Err(_) => return None,
            }
        }
    }
}
