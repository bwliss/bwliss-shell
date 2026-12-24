// SPDX-License-Identifier: LicenseRef-Unknown
//! Native PolicyKit1 authentication agent.
//!
//! Bwliss owns an object at [`AGENT_PATH`] implementing
//! `org.freedesktop.PolicyKit1.AuthenticationAgent` on the system bus and
//! registers it with polkitd.  A background thread drives zbus, while each
//! authentication request runs a small worker thread that speaks the
//! polkit-agent-helper protocol (or the socket-activated variant when the
//! distribution ships it) and publishes immutable snapshots for the shell.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::future::Future;
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// Object path exported by Bwliss on the system bus.
pub const AGENT_PATH: &str = "/org/bwliss/PolicyKit1/AuthenticationAgent";
/// Well-known name of polkitd on the system bus.
pub const AUTHORITY_BUS_NAME: &str = "org.freedesktop.PolicyKit1";
/// Object path of the polkitd authority.
pub const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
/// Interface implemented by polkitd's authority object.
pub const AUTHORITY_INTERFACE: &str = "org.freedesktop.PolicyKit1.Authority";
/// Interface implemented by authentication agents.
pub const AGENT_INTERFACE: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
/// systemd-logind manager used to resolve the shell process's login session.
const LOGIN1_BUS_NAME: &str = "org.freedesktop.login1";
const LOGIN1_MANAGER_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER_INTERFACE: &str = "org.freedesktop.login1.Manager";
const LOGIN1_SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";
const LOGIN1_USER_INTERFACE: &str = "org.freedesktop.login1.User";

/// Socket-activated helper endpoint used by modern polkit installations.
pub const HELPER_SOCKET_PATH: &str = "/run/polkit/agent-helper.socket";
/// Helper binaries in preference order (Fedora/Arch vs. traditional layout).
const HELPER_PATHS: [&str; 2] = [
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
];

/// Brief hold time for the green authenticated outline before closing.
pub const GRANT_HOLD_MS: u64 = 700;

fn unix_ms_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
const MAX_TEXT_CHARS: usize = 1024;
const MAX_STDERR_CHARS: usize = 200;

/// One identity offered by polkit in `BeginAuthentication`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolkitIdentity {
    /// Unix account or group name.
    pub name: String,
    /// Human-readable name (GECOS for users, name for groups).
    pub display_name: String,
    /// Unix user id for `unix-user` identities.
    pub uid: Option<u32>,
    /// True for `unix-group` identities.
    pub is_group: bool,
    /// Polkit's canonical identity string, e.g. `unix-user:1000`.
    pub string: String,
}

impl PolkitIdentity {
    /// Name to show in the dialog: display name, then name, then identity
    /// string.
    pub fn label(&self) -> &str {
        if !self.display_name.is_empty() {
            &self.display_name
        } else if !self.name.is_empty() {
            &self.name
        } else {
            &self.string
        }
    }
}

/// Immutable view of the agent consumed by the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolkitSnapshot {
    /// True once polkitd accepted our agent registration.
    pub registered: bool,
    /// Dialog should be visible.
    pub open: bool,
    /// Authentication succeeded (shown briefly before the dialog closes).
    pub granted: bool,
    /// Wall-clock ms when `granted` was set; drives the success morph.
    pub granted_at_ms: Option<u64>,
    /// Waiting for the helper or the verdict of a submitted response.
    pub busy: bool,
    /// PAM is currently asking for a response.
    pub prompting: bool,
    /// PAM's prompt text (e.g. `Password:`).
    pub prompt: String,
    /// True when the response is hidden input.
    pub secret: bool,
    /// Humanised polkit request message.
    pub message: String,
    /// Polkit action identifier.
    pub action_id: String,
    /// Localized description from `pkaction`, or empty.
    pub title: String,
    /// Vendor from `pkaction`, or empty.
    pub vendor: String,
    /// Icon name supplied by polkitd.
    pub icon_hint: String,
    /// One of `shield`, `terminal`, `drive`, `power`, `network`, `user`,
    /// `package`, `key`, `check`.
    pub glyph: &'static str,
    /// Identities offered for authentication.
    pub identities: Vec<PolkitIdentity>,
    /// Selected index into [`PolkitSnapshot::identities`].
    pub identity_index: usize,
    /// Failure line (or empty).
    pub error_text: String,
    /// Supplementary PAM info line (or empty).
    pub info_text: String,
}

impl Default for PolkitSnapshot {
    fn default() -> Self {
        Self {
            registered: false,
            open: false,
            granted: false,
            granted_at_ms: None,
            busy: false,
            prompting: false,
            prompt: "Password".to_owned(),
            secret: true,
            message: String::new(),
            action_id: String::new(),
            title: String::new(),
            vendor: String::new(),
            icon_hint: String::new(),
            glyph: "shield",
            identities: Vec::new(),
            identity_index: 0,
            error_text: String::new(),
            info_text: String::new(),
        }
    }
}

/// Event emitted by [`PolkitHandle::spawn`].  The payload is empty; read
/// [`PolkitHandle::snapshot`] for the current state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolkitEvent {
    Changed,
}

/// Parsed helper protocol line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperLine {
    Prompt { text: String, echo: bool },
    Error(String),
    Info(String),
    Success,
    Failure,
    Unknown(String),
}

/// Humanise polkit's `` `like this' `` quoting into typographic quotes.
pub fn humanise(message: &str) -> String {
    if message.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(open) = rest.find('`') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('\'') {
            out.push('“');
            out.push_str(&after[..close]);
            out.push('”');
            rest = &after[close + 1..];
        } else {
            out.push('`');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Pick the badge glyph using `Polkit.qml`'s `glyphFor` rules.
pub fn glyph_for(action_id: &str, icon_hint: &str) -> &'static str {
    let action = action_id;
    let icon = icon_hint;
    if action == "org.freedesktop.policykit.exec" {
        return "terminal";
    }
    if action.starts_with("org.freedesktop.udisks2")
        || action.starts_with("io.systemd.mount")
        || icon.contains("drive")
    {
        return "drive";
    }
    if action.starts_with("org.freedesktop.login1")
        || action.starts_with("org.freedesktop.systemd1")
        || action.starts_with("org.freedesktop.sysupdate1")
    {
        return "power";
    }
    if action.starts_with("org.freedesktop.NetworkManager")
        || action.starts_with("org.freedesktop.network1")
        || action.starts_with("org.freedesktop.resolve1")
        || action.starts_with("org.freedesktop.ModemManager")
    {
        return "network";
    }
    if action.starts_with("org.freedesktop.accounts")
        || action.starts_with("org.freedesktop.home1")
        || action.starts_with("org.freedesktop.machine1")
    {
        return "user";
    }
    if action.starts_with("org.freedesktop.packagekit")
        || action.starts_with("org.freedesktop.Flatpak")
        || icon.contains("software")
    {
        return "package";
    }
    "shield"
}

/// Material Symbol name for an [`PolkitSnapshot::glyph`].
pub fn glyph_symbol(glyph: &str) -> &'static str {
    match glyph {
        "shield" => "shield_lock",
        "terminal" => "terminal_2",
        "drive" => "hard_drive",
        "power" => "power_settings_new",
        "network" => "wifi",
        "user" => "person",
        "package" => "package_2",
        "key" => "key",
        "check" => "check",
        _ => "shield_lock",
    }
}

fn unescape_helper_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('a') => out.push('\u{7}'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('v') => out.push('\u{b}'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some(first @ '0'..='7') => {
                let mut value = first.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    let Some(next) = chars.clone().next() else {
                        break;
                    };
                    if let Some(digit) = next.to_digit(8) {
                        chars.next();
                        value = value * 8 + digit;
                    } else {
                        break;
                    }
                }
                out.push(char::from_u32(value).unwrap_or('\u{FFFD}'));
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn strip_helper_prefix<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    if line == prefix {
        return Some("");
    }
    line.strip_prefix(prefix)?.strip_prefix(' ')
}

/// Parse one line emitted by `polkit-agent-helper-1`.
pub fn parse_helper_line(raw: &str) -> HelperLine {
    let line = raw.trim_end_matches(['\r', '\n']);
    if line == "SUCCESS" {
        return HelperLine::Success;
    }
    if line == "FAILURE" {
        return HelperLine::Failure;
    }
    if let Some(rest) = strip_helper_prefix(line, "PAM_PROMPT_ECHO_OFF") {
        return HelperLine::Prompt {
            text: unescape_helper_text(rest),
            echo: false,
        };
    }
    if let Some(rest) = strip_helper_prefix(line, "PAM_PROMPT_ECHO_ON") {
        return HelperLine::Prompt {
            text: unescape_helper_text(rest),
            echo: true,
        };
    }
    if let Some(rest) = strip_helper_prefix(line, "PAM_ERROR_MSG") {
        return HelperLine::Error(unescape_helper_text(rest));
    }
    if let Some(rest) = strip_helper_prefix(line, "PAM_TEXT_INFO") {
        return HelperLine::Info(unescape_helper_text(rest));
    }
    HelperLine::Unknown(bounded_chars(line, 512))
}

/// Parse `pkaction --action-id <id> --verbose` output.
pub fn parse_pkaction_meta(output: &str) -> (String, String) {
    let mut title = String::new();
    let mut vendor = String::new();
    for line in output.lines() {
        let trimmed = line.trim_start();
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "description" if !value.is_empty() => title = value.to_owned(),
            "vendor" if !value.is_empty() => vendor = value.to_owned(),
            _ => {}
        }
    }
    (title, vendor)
}

fn bounded_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    value.chars().take(limit).collect()
}

fn current_uid() -> i32 {
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                let mut fields = rest.split_whitespace();
                let _real = fields.next();
                if let Some(effective) = fields.next() {
                    if let Ok(uid) = effective.parse::<i32>() {
                        return uid;
                    }
                }
            }
        }
    }
    fs::metadata("/proc/self")
        .map(|meta| meta.uid() as i32)
        .unwrap_or(0)
}

/// Parse field 22 (`starttime`) from `/proc/<pid>/stat` content.
pub fn parse_stat_start_time(stat: &str) -> Option<u64> {
    let close = stat.rfind(')')?;
    let rest = stat.get(close + 1..)?;
    let mut fields = rest.split_whitespace();
    let _state = fields.next()?; // field 3
                                 // field 22 is 19 tokens after the state field (field 4 is index 1).
    fields.nth(18)?.parse::<u64>().ok()
}

fn current_locale() -> String {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= 64
                && !trimmed.chars().any(|ch| ch.is_control() || ch == '\0')
            {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct UserEntry {
    name: String,
    display_name: String,
}

fn parse_passwd(content: &str) -> HashMap<u32, UserEntry> {
    let mut users = HashMap::new();
    for line in content.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split(':');
        let Some(name) = parts.next() else { continue };
        let _password = parts.next();
        let Some(uid) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        let _gid = parts.next();
        let gecos = parts.next().unwrap_or("");
        let real_name = gecos.split(',').next().unwrap_or("").trim();
        let display_name = if real_name.is_empty() {
            name.to_owned()
        } else {
            real_name.to_owned()
        };
        users.insert(
            uid,
            UserEntry {
                name: name.to_owned(),
                display_name,
            },
        );
    }
    users
}

fn parse_groups(content: &str) -> HashMap<u32, String> {
    let mut groups = HashMap::new();
    for line in content.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split(':');
        let Some(name) = parts.next() else { continue };
        let _password = parts.next();
        let Some(gid) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        groups.insert(gid, name.to_owned());
    }
    groups
}

fn read_passwd() -> HashMap<u32, UserEntry> {
    fs::read_to_string("/etc/passwd")
        .map(|content| parse_passwd(&content))
        .unwrap_or_default()
}

fn read_groups() -> HashMap<u32, String> {
    fs::read_to_string("/etc/group")
        .map(|content| parse_groups(&content))
        .unwrap_or_default()
}

fn owned_value_u32(value: &OwnedValue) -> Option<u32> {
    match &**value {
        Value::U8(v) => Some(u32::from(*v)),
        Value::U16(v) => Some(u32::from(*v)),
        Value::U32(v) => Some(*v),
        Value::I16(v) => u32::try_from(*v).ok(),
        Value::I32(v) => u32::try_from(*v).ok(),
        Value::I64(v) => u32::try_from(*v).ok(),
        Value::U64(v) => u32::try_from(*v).ok(),
        _ => None,
    }
}

fn resolve_identities(
    raw: &[(String, HashMap<String, OwnedValue>)],
    users: &HashMap<u32, UserEntry>,
    groups: &HashMap<u32, String>,
) -> Vec<PolkitIdentity> {
    let mut out = Vec::with_capacity(raw.len());
    for (kind, details) in raw {
        match kind.as_str() {
            "unix-user" => {
                let uid = details.iter().find_map(|(key, value)| {
                    (key == "uid").then(|| owned_value_u32(value)).flatten()
                });
                if let Some(uid) = uid {
                    let entry = users.get(&uid);
                    let name = entry
                        .map(|user| user.name.clone())
                        .unwrap_or_else(|| uid.to_string());
                    let display_name = entry
                        .map(|user| user.display_name.clone())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| name.clone());
                    out.push(PolkitIdentity {
                        name,
                        display_name,
                        uid: Some(uid),
                        is_group: false,
                        string: format!("unix-user:{uid}"),
                    });
                } else {
                    out.push(PolkitIdentity {
                        name: "unix-user".to_owned(),
                        display_name: "Unix user".to_owned(),
                        uid: None,
                        is_group: false,
                        string: "unix-user".to_owned(),
                    });
                }
            }
            "unix-group" => {
                let gid = details.iter().find_map(|(key, value)| {
                    (key == "gid").then(|| owned_value_u32(value)).flatten()
                });
                let name = gid
                    .and_then(|gid| groups.get(&gid).cloned())
                    .unwrap_or_else(|| {
                        gid.map(|gid| gid.to_string())
                            .unwrap_or_else(|| "group".to_owned())
                    });
                out.push(PolkitIdentity {
                    display_name: name.clone(),
                    name,
                    uid: None,
                    is_group: true,
                    string: gid
                        .map(|gid| format!("unix-group:{gid}"))
                        .unwrap_or_else(|| "unix-group".to_owned()),
                });
            }
            other => {
                out.push(PolkitIdentity {
                    name: other.to_owned(),
                    display_name: other.to_owned(),
                    uid: None,
                    is_group: false,
                    string: other.to_owned(),
                });
            }
        }
    }
    out
}

fn parse_identities(raw: &[(String, HashMap<String, OwnedValue>)]) -> Vec<PolkitIdentity> {
    let users = read_passwd();
    let groups = read_groups();
    resolve_identities(raw, &users, &groups)
}

/// Pick the first unix-user identity, falling back to index 0.
pub fn default_identity_index(identities: &[PolkitIdentity]) -> usize {
    identities
        .iter()
        .position(|identity| !identity.is_group && identity.uid.is_some())
        .unwrap_or(0)
}

/// The username used to start the helper for an identity.
pub fn identity_username(identity: &PolkitIdentity) -> Option<&str> {
    if identity.is_group || identity.uid.is_none() || identity.name.is_empty() {
        None
    } else {
        Some(identity.name.as_str())
    }
}

fn current_username() -> String {
    let uid = current_uid() as u32;
    let users = read_passwd();
    users
        .get(&uid)
        .map(|user| user.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| uid.to_string())
}

fn preview_identities() -> Vec<PolkitIdentity> {
    let users = read_passwd();
    let current = current_uid() as u32;
    let mut ids: Vec<PolkitIdentity> = Vec::new();
    let add_uid = |uid: u32, out: &mut Vec<PolkitIdentity>| {
        if out.iter().any(|identity| identity.uid == Some(uid)) || out.len() >= 8 {
            return;
        }
        let entry = users.get(&uid);
        let name = entry
            .map(|user| user.name.clone())
            .unwrap_or_else(|| uid.to_string());
        let display_name = entry
            .map(|user| user.display_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| name.clone());
        out.push(PolkitIdentity {
            name,
            display_name,
            uid: Some(uid),
            is_group: false,
            string: format!("unix-user:{uid}"),
        });
    };
    add_uid(current, &mut ids);
    if current != 0 {
        add_uid(0, &mut ids);
    }
    let mut others: Vec<u32> = users.keys().copied().collect();
    others.sort_unstable();
    for uid in others {
        if uid == 0 || uid >= 1000 {
            add_uid(uid, &mut ids);
        }
    }
    if ids.is_empty() {
        let name = current_username();
        ids.push(PolkitIdentity {
            display_name: name.clone(),
            name,
            uid: Some(current),
            is_group: false,
            string: format!("unix-user:{current}"),
        });
    }
    ids
}

type PolkitSubject = (String, HashMap<String, OwnedValue>);

fn valid_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id.len() <= 128
        && session_id.chars().all(|ch| !ch.is_control() && ch != '\0')
}

fn env_session_id() -> Option<String> {
    let value = env::var("XDG_SESSION_ID").ok()?;
    let trimmed = value.trim();
    valid_session_id(trimmed).then(|| trimmed.to_owned())
}

/// polkitd matches session-wide challenges by resolving the challenged process
/// to its `unix-session`; a `unix-process` subject only matches the agent's
/// own PID, so `pkexec` and other callers never find it.
fn session_subject(session_id: &str) -> PolkitSubject {
    let mut details = HashMap::new();
    details.insert(
        "session-id".to_owned(),
        OwnedValue::try_from(Value::from(session_id.to_owned()))
            .expect("session id string is a valid D-Bus value"),
    );
    ("unix-session".to_owned(), details)
}

fn registration_body(session_id: &str, locale: String) -> (PolkitSubject, String, &'static str) {
    (session_subject(session_id), locale, AGENT_PATH)
}

async fn fetch_session_id(conn: &zbus::Connection, session_path: &str) -> Result<String, String> {
    let session = zbus::Proxy::new(
        conn,
        LOGIN1_BUS_NAME,
        session_path,
        LOGIN1_SESSION_INTERFACE,
    )
    .await
    .map_err(|error| format!("logind session proxy: {error}"))?;
    session
        .get_property::<String>("Id")
        .await
        .map_err(|error| format!("logind session Id: {error}"))
}

async fn fetch_display_session_id(
    conn: &zbus::Connection,
    user_path: &str,
) -> Result<String, String> {
    let user = zbus::Proxy::new(conn, LOGIN1_BUS_NAME, user_path, LOGIN1_USER_INTERFACE)
        .await
        .map_err(|error| format!("logind user proxy: {error}"))?;
    let (session_id, _session_path): (String, OwnedObjectPath) = user
        .get_property("Display")
        .await
        .map_err(|error| format!("logind user Display: {error}"))?;
    Ok(session_id)
}

/// Mirrors `polkit_unix_session_new_for_process(getpid())` as used by
/// Quickshell: resolve the process's own login session, then fall back to the
/// user's graphical session (and finally `XDG_SESSION_ID`) for processes that
/// live outside a logind session scope.
async fn resolve_session_id(conn: &zbus::Connection, pid: u32) -> Result<String, String> {
    let manager = zbus::Proxy::new(
        conn,
        LOGIN1_BUS_NAME,
        LOGIN1_MANAGER_PATH,
        LOGIN1_MANAGER_INTERFACE,
    )
    .await
    .map_err(|error| format!("logind manager proxy: {error}"))?;

    let mut errors = Vec::new();
    match manager
        .call::<_, _, OwnedObjectPath>("GetSessionByPID", &(pid,))
        .await
    {
        Ok(path) => match fetch_session_id(conn, path.as_str()).await {
            Ok(id) if valid_session_id(&id) => return Ok(id),
            Ok(_) => errors.push("GetSessionByPID returned an invalid session id".to_owned()),
            Err(error) => errors.push(error),
        },
        Err(error) => errors.push(format!("GetSessionByPID failed: {error}")),
    }

    if let Ok(uid) = u32::try_from(current_uid()) {
        match manager
            .call::<_, _, OwnedObjectPath>("GetUser", &(uid,))
            .await
        {
            Ok(path) => match fetch_display_session_id(conn, path.as_str()).await {
                Ok(id) if valid_session_id(&id) => return Ok(id),
                Ok(_) => {
                    errors.push("logind user Display returned an invalid session id".to_owned())
                }
                Err(error) => errors.push(error),
            },
            Err(error) => errors.push(format!("GetUser failed: {error}")),
        }
    }

    if let Some(id) = env_session_id() {
        return Ok(id);
    }
    Err(errors.join("; "))
}

async fn register_agent(conn: &zbus::Connection, session_id: &str) -> zbus::Result<()> {
    let locale = current_locale();
    let body = registration_body(session_id, locale);
    conn.call_method(
        Some(AUTHORITY_BUS_NAME),
        AUTHORITY_PATH,
        Some(AUTHORITY_INTERFACE),
        "RegisterAuthenticationAgent",
        &body,
    )
    .await?;
    Ok(())
}

async fn unregister_agent(conn: &zbus::Connection, session_id: &str) -> zbus::Result<()> {
    let body = (session_subject(session_id), AGENT_PATH);
    conn.call_method(
        Some(AUTHORITY_BUS_NAME),
        AUTHORITY_PATH,
        Some(AUTHORITY_INTERFACE),
        "UnregisterAuthenticationAgent",
        &body,
    )
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Helper protocol transport
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum HelperKill {
    Child(Arc<Mutex<Option<Child>>>),
    Socket(UnixStream),
}

struct HelperProcess {
    writer: Option<Box<dyn Write + Send>>,
    kill: HelperKill,
}

impl HelperProcess {
    fn write_line(&mut self, line: &str) -> io::Result<()> {
        let Some(writer) = self.writer.as_mut() else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "helper stdin closed",
            ));
        };
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()
    }

    fn kill(&mut self) {
        self.writer.take();
        match &self.kill {
            HelperKill::Child(child) => {
                let mut guard = lock(child);
                if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            HelperKill::Socket(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }
}

impl Drop for HelperProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

#[derive(Clone, Debug)]
enum HelperEvent {
    Line(String),
    Eof,
    Stderr(String),
}

#[derive(Clone, Debug)]
struct HelperMsg {
    session_id: u64,
    event: HelperEvent,
}

fn spawn_line_reader<R: BufRead>(
    mut reader: R,
    tx: Sender<HelperMsg>,
    session_id: u64,
    stderr: bool,
) {
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_until(b'\n', &mut buffer) {
            Ok(0) => {
                if !stderr {
                    let _ = tx.send(HelperMsg {
                        session_id,
                        event: HelperEvent::Eof,
                    });
                }
                break;
            }
            Ok(_) => {
                let line = String::from_utf8_lossy(&buffer);
                let line = line.trim_end_matches(['\r', '\n']);
                let line = bounded_chars(line, 4096);
                let event = if stderr {
                    HelperEvent::Stderr(bounded_chars(&line, MAX_STDERR_CHARS))
                } else {
                    HelperEvent::Line(line)
                };
                if tx.send(HelperMsg { session_id, event }).is_err() {
                    break;
                }
            }
            Err(_) => {
                if !stderr {
                    let _ = tx.send(HelperMsg {
                        session_id,
                        event: HelperEvent::Eof,
                    });
                }
                break;
            }
        }
    }
}

fn spawn_reader_thread<R: BufRead + Send + 'static>(
    reader: R,
    tx: Sender<HelperMsg>,
    session_id: u64,
    stderr: bool,
) -> io::Result<()> {
    let name = if stderr {
        "bwliss-polkit-helper-stderr"
    } else {
        "bwliss-polkit-helper-stdout"
    };
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || spawn_line_reader(reader, tx, session_id, stderr))
        .map(|_| ())
}

fn helper_paths() -> Vec<String> {
    HELPER_PATHS
        .iter()
        .filter(|path| Path::new(path).is_file())
        .map(|path| (*path).to_owned())
        .collect()
}

fn spawn_socket_helper(
    username: &str,
    cookie: &str,
    session_id: u64,
    helper_tx: Sender<HelperMsg>,
) -> io::Result<HelperProcess> {
    let stream = UnixStream::connect(HELPER_SOCKET_PATH)?;
    let reader_stream = stream.try_clone()?;
    let kill_stream = stream.try_clone()?;
    let mut writer: Box<dyn Write + Send> = Box::new(stream);
    // Socket-activated helpers receive the username first, then the cookie.
    writer.write_all(username.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.write_all(cookie.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    spawn_reader_thread(BufReader::new(reader_stream), helper_tx, session_id, false)?;
    Ok(HelperProcess {
        writer: Some(writer),
        kill: HelperKill::Socket(kill_stream),
    })
}

fn spawn_child_helper(
    username: &str,
    cookie: &str,
    session_id: u64,
    helper_tx: Sender<HelperMsg>,
) -> Result<HelperProcess, String> {
    let paths = helper_paths();
    if paths.is_empty() {
        return Err("polkit-agent-helper-1 not found".to_owned());
    }
    let mut last_error = String::new();
    for path in paths {
        let mut command = Command::new(&path);
        command
            .arg(username)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                last_error = format!("{path}: {error}");
                continue;
            }
        };
        let Some(helper_stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            last_error = format!("{path}: helper stdin unavailable");
            continue;
        };
        let Some(helper_stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            last_error = format!("{path}: helper stdout unavailable");
            continue;
        };
        let Some(helper_stderr) = child.stderr.take() else {
            let _ = child.kill();
            let _ = child.wait();
            last_error = format!("{path}: helper stderr unavailable");
            continue;
        };
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let mut writer: Box<dyn Write + Send> = Box::new(helper_stdin);
        // Direct (setuid) helpers are invoked with the username as argv[1]
        // and read the cookie as the first line of stdin.
        let initial = (|| -> io::Result<()> {
            writer.write_all(cookie.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()
        })();
        if let Err(error) = initial {
            kill_child(&child_arc);
            last_error = format!("{path}: {error}");
            continue;
        }
        if let Err(error) = spawn_reader_thread(
            BufReader::new(helper_stdout),
            helper_tx.clone(),
            session_id,
            false,
        ) {
            kill_child(&child_arc);
            return Err(format!("reader thread failed: {error}"));
        }
        let _ = spawn_reader_thread(
            BufReader::new(helper_stderr),
            helper_tx.clone(),
            session_id,
            true,
        );
        return Ok(HelperProcess {
            writer: Some(writer),
            kill: HelperKill::Child(child_arc),
        });
    }
    Err(if last_error.is_empty() {
        "could not spawn polkit-agent-helper-1".to_owned()
    } else {
        last_error
    })
}

fn kill_child(child: &Arc<Mutex<Option<Child>>>) {
    let mut guard = lock(child);
    if let Some(mut child) = guard.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn spawn_helper_process(
    username: &str,
    cookie: &str,
    session_id: u64,
    helper_tx: Sender<HelperMsg>,
) -> Result<HelperProcess, String> {
    let username = username.replace(['\n', '\r'], "");
    let cookie = cookie.replace(['\n', '\r'], "");
    // Modern polkit ships the helper socket-activated. Prefer it when the
    // socket exists; it authenticates using the peer pidfd of this process.
    if Path::new(HELPER_SOCKET_PATH).exists() {
        if let Ok(helper) = spawn_socket_helper(&username, &cookie, session_id, helper_tx.clone()) {
            return Ok(helper);
        }
    }
    spawn_child_helper(&username, &cookie, session_id, helper_tx)
}

// ---------------------------------------------------------------------------
// Shared state and worker
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct ActionMeta {
    title: String,
    vendor: String,
}

struct ActiveWorker {
    cookie: String,
    tx: Sender<WorkerCommand>,
    generation: u64,
}

struct AgentState {
    snapshot: PolkitSnapshot,
    preview: bool,
    checking: bool,
    submitted: bool,
    restarting: bool,
    active: Option<ActiveWorker>,
    generation: u64,
    meta_cache: HashMap<String, ActionMeta>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            snapshot: PolkitSnapshot::default(),
            preview: false,
            checking: false,
            submitted: false,
            restarting: false,
            active: None,
            generation: 0,
            meta_cache: HashMap::new(),
        }
    }
}

impl AgentState {
    fn refresh_busy(&mut self) {
        self.snapshot.busy = self.snapshot.open
            && (self.checking
                || (!self.snapshot.prompting && !self.preview && !self.snapshot.granted));
    }

    fn close_dialog(&mut self) {
        self.preview = false;
        self.checking = false;
        self.submitted = false;
        self.restarting = false;
        self.snapshot.open = false;
        self.snapshot.prompting = false;
        self.snapshot.prompt = "Password".to_owned();
        self.snapshot.secret = true;
        self.snapshot.error_text.clear();
        self.snapshot.info_text.clear();
        self.refresh_busy();
    }
}

#[derive(Clone, Debug)]
enum WorkerCommand {
    Submit(String),
    Cancel,
    SwitchIdentity(String),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn emit_event(events: &Sender<PolkitEvent>) {
    let _ = events.send(PolkitEvent::Changed);
}

#[derive(Debug)]
enum Outcome {
    Success,
    Cancelled,
    Failed(String),
}

#[derive(Default)]
struct CompletionState {
    outcome: Option<Outcome>,
    waker: Option<Waker>,
}

#[derive(Clone, Default)]
struct Completion {
    state: Arc<Mutex<CompletionState>>,
}

impl Completion {
    fn complete(&self, outcome: Outcome) {
        let waker = {
            let mut state = lock(&self.state);
            if state.outcome.is_some() {
                return;
            }
            state.outcome = Some(outcome);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Future for Completion {
    type Output = Outcome;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = lock(&self.state);
        if let Some(outcome) = state.outcome.take() {
            Poll::Ready(outcome)
        } else {
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

struct WorkerStart {
    cookie: String,
    username: String,
    generation: u64,
}

struct AuthWorker {
    shared: Arc<Mutex<AgentState>>,
    events: Sender<PolkitEvent>,
    completion: Completion,
    generation: u64,
    cookie: String,
    username: String,
    helper: Option<HelperProcess>,
    next_session_id: u64,
    session_id: u64,
    pending_password: Option<String>,
    helper_tx: Sender<HelperMsg>,
    helper_rx: Receiver<HelperMsg>,
    last_stderr: String,
    done: bool,
    completed: bool,
}

impl AuthWorker {
    fn new(
        start: WorkerStart,
        shared: Arc<Mutex<AgentState>>,
        events: Sender<PolkitEvent>,
        completion: Completion,
    ) -> Self {
        let (helper_tx, helper_rx) = mpsc::channel();
        Self {
            shared,
            events,
            completion,
            generation: start.generation,
            cookie: start.cookie,
            username: start.username,
            helper: None,
            next_session_id: 0,
            session_id: 0,
            pending_password: None,
            helper_tx,
            helper_rx,
            last_stderr: String::new(),
            done: false,
            completed: false,
        }
    }

    fn update_current<F>(&self, update: F)
    where
        F: FnOnce(&mut AgentState),
    {
        let mut state = lock(&self.shared);
        let current = state.generation == self.generation
            && state
                .active
                .as_ref()
                .is_some_and(|active| active.generation == self.generation);
        if !current {
            return;
        }
        update(&mut state);
        state.refresh_busy();
        drop(state);
        emit_event(&self.events);
    }

    fn kill_helper(&mut self) {
        self.session_id = 0;
        self.pending_password = None;
        if let Some(mut helper) = self.helper.take() {
            helper.kill();
        }
    }

    fn start_helper(&mut self) -> bool {
        self.kill_helper();
        self.last_stderr.clear();
        self.next_session_id = self.next_session_id.wrapping_add(1);
        let session_id = self.next_session_id;
        match spawn_helper_process(
            &self.username,
            &self.cookie,
            session_id,
            self.helper_tx.clone(),
        ) {
            Ok(helper) => {
                self.session_id = session_id;
                self.helper = Some(helper);
                true
            }
            Err(error) => {
                let message = format!(
                    "The authentication helper could not start: {}",
                    bounded_chars(&error, 160)
                );
                self.update_current(|state| {
                    state.checking = false;
                    state.submitted = false;
                    state.restarting = false;
                    state.snapshot.prompting = true;
                    state.snapshot.prompt = "Password".to_owned();
                    state.snapshot.secret = true;
                    state.snapshot.error_text = message;
                    state.snapshot.info_text.clear();
                });
                false
            }
        }
    }

    fn record_stderr(&mut self, line: String) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        // Never echo the helper's stderr to logs; it is only a last-resort
        // error hint when the helper exits without a protocol message.
        self.last_stderr = bounded_chars(trimmed, MAX_STDERR_CHARS);
    }

    fn finish_success(&mut self) {
        self.done = true;
        self.completed = true;
        self.kill_helper();
        self.update_current(|state| {
            state.checking = false;
            state.submitted = false;
            state.restarting = false;
            state.snapshot.granted = true;
            state.snapshot.granted_at_ms = Some(unix_ms_now());
            state.snapshot.open = true;
            state.snapshot.prompting = false;
            state.snapshot.prompt = "Password".to_owned();
            state.snapshot.secret = true;
            state.snapshot.error_text.clear();
            state.snapshot.info_text.clear();
        });
        self.clear_active();
        self.completion.complete(Outcome::Success);
        let shared = self.shared.clone();
        let events = self.events.clone();
        let generation = self.generation;
        let _ = thread::Builder::new()
            .name("bwliss-polkit-grant-close".to_owned())
            .spawn(move || {
                thread::sleep(Duration::from_millis(GRANT_HOLD_MS));
                let mut state = lock(&shared);
                if state.generation == generation && state.snapshot.open && state.snapshot.granted {
                    state.snapshot.granted_at_ms = None;
                    state.snapshot.open = false;
                    state.snapshot.prompting = false;
                    state.checking = false;
                    state.submitted = false;
                    state.restarting = false;
                    state.snapshot.prompt = "Password".to_owned();
                    state.snapshot.secret = true;
                    state.snapshot.error_text.clear();
                    state.snapshot.info_text.clear();
                    state.refresh_busy();
                    drop(state);
                    emit_event(&events);
                }
            });
    }

    fn fail_attempt(&mut self, fallback: Option<String>) {
        let stderr_hint = self.last_stderr.clone();
        self.kill_helper();
        self.update_current(|state| {
            let was_submitted = std::mem::take(&mut state.submitted);
            state.checking = false;
            state.restarting = false;
            state.snapshot.prompting = true;
            if state.snapshot.error_text.is_empty() {
                state.snapshot.error_text = if was_submitted {
                    fallback.unwrap_or_else(|| "That password was not accepted.".to_owned())
                } else if let Some(fallback) = fallback {
                    fallback
                } else if !stderr_hint.trim().is_empty() {
                    stderr_hint
                } else {
                    "Authentication failed.".to_owned()
                };
            }
        });
    }

    fn handle_line(&mut self, line: &str) {
        match parse_helper_line(line) {
            HelperLine::Prompt { text, echo } => {
                let pending = self.pending_password.take();
                if let Some(secret) = pending.as_deref() {
                    let write_result = self
                        .helper
                        .as_mut()
                        .map(|helper| helper.write_line(secret))
                        .unwrap_or_else(|| {
                            Err(io::Error::new(
                                io::ErrorKind::BrokenPipe,
                                "helper unavailable",
                            ))
                        });
                    if write_result.is_err() {
                        self.fail_attempt(Some(
                            "Could not send the response to the authentication helper.".to_owned(),
                        ));
                        return;
                    }
                }
                let prompt = {
                    let trimmed = text.trim_end();
                    if trimmed.is_empty() {
                        "Password".to_owned()
                    } else {
                        bounded_chars(trimmed, MAX_TEXT_CHARS)
                    }
                };
                let has_pending = pending.is_some();
                self.update_current(|state| {
                    state.restarting = false;
                    state.snapshot.prompt = prompt;
                    state.snapshot.secret = !echo;
                    state.snapshot.info_text.clear();
                    if has_pending {
                        state.checking = true;
                        state.submitted = true;
                        state.snapshot.prompting = false;
                    } else {
                        state.checking = false;
                        state.snapshot.prompting = true;
                    }
                });
            }
            HelperLine::Error(text) => {
                let text = humanise(&text);
                self.update_current(|state| {
                    if state.restarting {
                        return;
                    }
                    state.snapshot.error_text = bounded_chars(&text, MAX_TEXT_CHARS);
                    state.snapshot.info_text.clear();
                });
            }
            HelperLine::Info(text) => {
                let text = humanise(&text);
                self.update_current(|state| {
                    if state.restarting {
                        return;
                    }
                    state.snapshot.info_text = bounded_chars(&text, MAX_TEXT_CHARS);
                });
            }
            HelperLine::Success => self.finish_success(),
            HelperLine::Failure => self.fail_attempt(None),
            HelperLine::Unknown(_) => {}
        }
    }

    fn submit(&mut self, secret: String) {
        if self.helper.is_none() {
            // Start the replacement helper first: start_helper/kill_helper
            // clears any stale pending response.
            if !self.start_helper() {
                return;
            }
            self.pending_password = Some(secret);
            self.update_current(|state| {
                state.restarting = false;
                state.checking = true;
                state.submitted = true;
                state.snapshot.prompting = false;
            });
            return;
        }
        let write_result = self
            .helper
            .as_mut()
            .map(|helper| helper.write_line(&secret))
            .unwrap_or_else(|| {
                Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "helper unavailable",
                ))
            });
        if write_result.is_err() {
            self.fail_attempt(Some(
                "Could not send the response to the authentication helper.".to_owned(),
            ));
            return;
        }
        self.update_current(|state| {
            state.restarting = false;
            state.checking = true;
            state.submitted = true;
            state.snapshot.prompting = false;
        });
    }

    fn switch_identity(&mut self, username: String) {
        self.username = username;
        self.update_current(|state| {
            state.checking = false;
            state.submitted = false;
            state.restarting = true;
            state.snapshot.prompting = false;
            state.snapshot.prompt = "Password".to_owned();
            state.snapshot.secret = true;
            state.snapshot.error_text.clear();
            state.snapshot.info_text.clear();
        });
        if !self.start_helper() {
            self.pending_password = None;
        }
    }

    fn cancel(&mut self) {
        self.done = true;
        self.completed = true;
        self.kill_helper();
        self.update_current(|state| {
            state.close_dialog();
        });
        self.clear_active();
        self.completion.complete(Outcome::Cancelled);
    }

    fn clear_active(&self) {
        let mut state = lock(&self.shared);
        if state
            .active
            .as_ref()
            .is_some_and(|active| active.generation == self.generation)
        {
            state.active = None;
        }
    }
}

fn run_worker(worker: &mut AuthWorker, commands: Receiver<WorkerCommand>) {
    worker.start_helper();
    loop {
        while let Ok(message) = worker.helper_rx.try_recv() {
            if message.session_id == 0 || message.session_id != worker.session_id {
                continue;
            }
            match message.event {
                HelperEvent::Line(line) => worker.handle_line(&line),
                HelperEvent::Eof => {
                    worker.fail_attempt(Some(
                        "The authentication helper exited unexpectedly.".to_owned(),
                    ));
                }
                HelperEvent::Stderr(line) => worker.record_stderr(line),
            }
            if worker.done {
                break;
            }
        }
        if worker.done {
            break;
        }
        match commands.recv_timeout(Duration::from_millis(10)) {
            Ok(WorkerCommand::Submit(secret)) => worker.submit(secret),
            Ok(WorkerCommand::Cancel) => {
                worker.cancel();
                break;
            }
            Ok(WorkerCommand::SwitchIdentity(username)) => worker.switch_identity(username),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                worker.cancel();
                break;
            }
        }
    }
    if !worker.completed {
        worker.cancel();
    }
}

// ---------------------------------------------------------------------------
// Metadata lookup
// ---------------------------------------------------------------------------

fn spawn_meta_lookup(
    shared: Arc<Mutex<AgentState>>,
    events: Sender<PolkitEvent>,
    action_id: String,
    generation: u64,
) {
    if action_id.is_empty() {
        return;
    }
    {
        let mut state = lock(&shared);
        if let Some(meta) = state.meta_cache.get(&action_id).cloned() {
            if state.generation == generation && state.snapshot.action_id == action_id {
                state.snapshot.title = meta.title;
                state.snapshot.vendor = meta.vendor;
                drop(state);
                emit_event(&events);
            }
            return;
        }
    }
    let _ = thread::Builder::new()
        .name("bwliss-polkit-meta".to_owned())
        .spawn(move || {
            let meta = Command::new("pkaction")
                .args(["--action-id", action_id.as_str(), "--verbose"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .map(|output| {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let (title, vendor) = parse_pkaction_meta(&stdout);
                    ActionMeta { title, vendor }
                })
                .unwrap_or_default();
            let mut state = lock(&shared);
            state.meta_cache.insert(action_id.clone(), meta.clone());
            let mut changed = false;
            if state.generation == generation && state.snapshot.action_id == action_id {
                if state.snapshot.title != meta.title || state.snapshot.vendor != meta.vendor {
                    state.snapshot.title = meta.title;
                    state.snapshot.vendor = meta.vendor;
                    changed = true;
                }
            }
            drop(state);
            if changed {
                emit_event(&events);
            }
        });
}

// ---------------------------------------------------------------------------
// D-Bus interface
// ---------------------------------------------------------------------------

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1")]
pub enum PolkitDbusError {
    #[zbus(name = "Error.Cancelled")]
    Cancelled(String),
    #[zbus(name = "Error.Failed")]
    Failed(String),
}

struct AgentInterface {
    shared: Arc<Mutex<AgentState>>,
    events: Sender<PolkitEvent>,
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl AgentInterface {
    #[zbus(name = "BeginAuthentication")]
    async fn begin_authentication(
        &self,
        action_id: String,
        message: String,
        icon_name: String,
        details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedValue>)>,
    ) -> Result<(), PolkitDbusError> {
        let _ = details;
        let identities = parse_identities(&identities);
        let identity_index = default_identity_index(&identities);
        let username = identities
            .get(identity_index)
            .and_then(identity_username)
            .map(str::to_owned)
            .unwrap_or_else(current_username);
        let action_id = bounded_chars(&action_id, MAX_TEXT_CHARS);
        let message = humanise(&bounded_chars(&message, MAX_TEXT_CHARS));
        let icon_name = bounded_chars(&icon_name, 512);
        let glyph = glyph_for(&action_id, &icon_name);

        let (command_tx, command_rx) = mpsc::channel();
        let completion = Completion::default();
        let generation = {
            let mut state = lock(&self.shared);
            if let Some(old) = state.active.take() {
                let _ = old.tx.send(WorkerCommand::Cancel);
            }
            state.generation = state.generation.wrapping_add(1);
            let generation = state.generation;
            state.preview = false;
            state.checking = false;
            state.submitted = false;
            state.restarting = false;
            let registered = state.snapshot.registered;
            state.snapshot = PolkitSnapshot {
                registered,
                open: true,
                granted: false,
                granted_at_ms: None,
                busy: true,
                prompting: false,
                prompt: "Password".to_owned(),
                secret: true,
                message,
                action_id: action_id.clone(),
                title: String::new(),
                vendor: String::new(),
                icon_hint: icon_name,
                glyph,
                identities,
                identity_index,
                error_text: String::new(),
                info_text: String::new(),
            };
            state.refresh_busy();
            state.active = Some(ActiveWorker {
                cookie: cookie.clone(),
                tx: command_tx.clone(),
                generation,
            });
            generation
        };
        emit_event(&self.events);
        spawn_meta_lookup(
            self.shared.clone(),
            self.events.clone(),
            action_id,
            generation,
        );

        let worker_shared = self.shared.clone();
        let worker_events = self.events.clone();
        let worker_completion = completion.clone();
        let start = WorkerStart {
            cookie,
            username,
            generation,
        };
        let spawn_result = thread::Builder::new()
            .name("bwliss-polkit-auth".to_owned())
            .spawn(move || {
                let mut worker =
                    AuthWorker::new(start, worker_shared, worker_events, worker_completion);
                run_worker(&mut worker, command_rx);
            });
        if let Err(error) = spawn_result {
            let message = format!("failed to start authentication worker: {error}");
            let mut state = lock(&self.shared);
            if state.generation == generation {
                state.checking = false;
                state.submitted = false;
                state.restarting = false;
                state.snapshot.open = false;
                state.snapshot.prompting = false;
                state.snapshot.error_text = message.clone();
                state.refresh_busy();
                state.active = None;
            }
            drop(state);
            emit_event(&self.events);
            completion.complete(Outcome::Failed(message.clone()));
        }

        match completion.await {
            Outcome::Success => Ok(()),
            Outcome::Cancelled => Err(PolkitDbusError::Cancelled(
                "Authentication was cancelled".to_owned(),
            )),
            Outcome::Failed(message) => Err(PolkitDbusError::Failed(message)),
        }
    }

    #[zbus(name = "CancelAuthentication")]
    async fn cancel_authentication(&self, cookie: String) {
        let mut changed = false;
        {
            let mut state = lock(&self.shared);
            let matches = state
                .active
                .as_ref()
                .is_some_and(|active| active.cookie == cookie);
            if matches {
                state.close_dialog();
                if let Some(active) = state.active.as_ref() {
                    let _ = active.tx.send(WorkerCommand::Cancel);
                }
                changed = true;
            }
        }
        if changed {
            emit_event(&self.events);
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime thread
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ShutdownState {
    fired: bool,
    waker: Option<Waker>,
}

#[derive(Clone, Default)]
struct ShutdownSignal {
    state: Arc<Mutex<ShutdownState>>,
}

impl ShutdownSignal {
    fn fire(&self) {
        let waker = {
            let mut state = lock(&self.state);
            state.fired = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let mut state = lock(&self.state);
            if state.fired {
                Poll::Ready(())
            } else {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }
}

fn set_registered(shared: &Arc<Mutex<AgentState>>, events: &Sender<PolkitEvent>, value: bool) {
    let changed = {
        let mut state = lock(shared);
        if state.snapshot.registered == value {
            false
        } else {
            state.snapshot.registered = value;
            true
        }
    };
    if changed {
        emit_event(events);
    }
}

async fn runtime_main(
    shared: Arc<Mutex<AgentState>>,
    events: Sender<PolkitEvent>,
    shutdown: ShutdownSignal,
) {
    let interface = AgentInterface {
        shared: shared.clone(),
        events: events.clone(),
    };
    let build_result: Result<zbus::Connection, zbus::Error> = async {
        let builder = zbus::connection::Builder::system()?.serve_at(AGENT_PATH, interface)?;
        builder.build().await
    }
    .await;
    let connection = match build_result {
        Ok(connection) => connection,
        Err(error) => {
            eprintln!("Bwliss: polkit agent unavailable: {error}");
            return;
        }
    };
    let session_id = match resolve_session_id(&connection, std::process::id()).await {
        Ok(session_id) => session_id,
        Err(error) => {
            eprintln!(
                "Bwliss: polkit agent unavailable: could not determine login session: {error}"
            );
            let _ = connection.clone().close().await;
            return;
        }
    };
    let mut registered = false;
    match register_agent(&connection, &session_id).await {
        Ok(()) => {
            registered = true;
            set_registered(&shared, &events, true);
            eprintln!("Bwliss: polkit agent registered for unix-session:{session_id}");
        }
        Err(error) => {
            eprintln!(
                "Bwliss: polkit agent registration failed for unix-session:{session_id} (another authentication agent may already be registered): {error}"
            );
        }
    }
    shutdown.wait().await;
    {
        let tx = lock(&shared)
            .active
            .as_ref()
            .map(|active| active.tx.clone());
        if let Some(tx) = tx {
            let _ = tx.send(WorkerCommand::Cancel);
        }
    }
    if registered {
        if let Err(error) = unregister_agent(&connection, &session_id).await {
            eprintln!("Bwliss: polkit agent unregister failed: {error}");
        }
    }
    set_registered(&shared, &events, false);
    let _ = connection.clone().close().await;
}

struct HandleInner {
    shared: Arc<Mutex<AgentState>>,
    events: Sender<PolkitEvent>,
    shutdown: ShutdownSignal,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for HandleInner {
    fn drop(&mut self) {
        self.shutdown.fire();
        let active = {
            let state = lock(&self.shared);
            state
                .active
                .as_ref()
                .map(|active| (active.tx.clone(), active.generation))
        };
        if let Some((tx, generation)) = active {
            let _ = tx.send(WorkerCommand::Cancel);
            for _ in 0..15 {
                let finished = {
                    let state = lock(&self.shared);
                    !state
                        .active
                        .as_ref()
                        .is_some_and(|active| active.generation == generation)
                };
                if finished {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        let join = {
            let mut guard = lock(&self.join);
            guard.take()
        };
        if let Some(join) = join {
            for _ in 0..50 {
                if join.is_finished() {
                    let _ = join.join();
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// Cloneable shell-side handle to the PolicyKit authentication agent.
#[derive(Clone)]
pub struct PolkitHandle {
    inner: Arc<HandleInner>,
}

impl PolkitHandle {
    /// Start the background agent thread and return a handle plus event
    /// receiver.  Never blocks or panics on a missing system bus; the agent
    /// simply logs the failure and leaves `registered` false.
    pub fn spawn() -> (PolkitHandle, Receiver<PolkitEvent>) {
        let (event_tx, event_rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(AgentState::default()));
        let shutdown = ShutdownSignal::default();
        let thread_shared = shared.clone();
        let thread_events = event_tx.clone();
        let thread_shutdown = shutdown.clone();
        let join_result = thread::Builder::new()
            .name("bwliss-polkit".to_owned())
            .spawn(move || {
                zbus::block_on(runtime_main(thread_shared, thread_events, thread_shutdown));
            });
        let join = match join_result {
            Ok(join) => Some(join),
            Err(error) => {
                eprintln!("Bwliss: polkit agent thread failed to start: {error}");
                None
            }
        };
        let inner = Arc::new(HandleInner {
            shared,
            events: event_tx,
            shutdown,
            join: Mutex::new(join),
        });
        (PolkitHandle { inner }, event_rx)
    }

    /// Latest immutable snapshot; safe to call from the UI thread every frame.
    pub fn snapshot(&self) -> PolkitSnapshot {
        lock(&self.inner.shared).snapshot.clone()
    }

    /// Whether the dialog is currently open.
    pub fn active(&self) -> bool {
        lock(&self.inner.shared).snapshot.open
    }

    /// Submit a response to the current PAM prompt.
    pub fn submit(&self, secret: String) {
        let mut changed = false;
        let mut send: Option<(Sender<WorkerCommand>, String)> = None;
        {
            let mut state = lock(&self.inner.shared);
            if state.preview {
                let error = if secret.is_empty() {
                    "Type something to see the error state."
                } else {
                    ""
                };
                if state.snapshot.error_text != error {
                    state.snapshot.error_text = error.to_owned();
                    changed = true;
                }
                state.checking = false;
                state.refresh_busy();
            } else if state.snapshot.open
                && !state.snapshot.granted
                && !state.snapshot.busy
                && state.snapshot.prompting
            {
                if let Some(active) = state.active.as_ref() {
                    let tx = active.tx.clone();
                    state.checking = true;
                    state.submitted = true;
                    state.snapshot.prompting = false;
                    state.snapshot.error_text.clear();
                    state.refresh_busy();
                    changed = true;
                    send = Some((tx, secret));
                }
            }
        }
        if let Some((tx, secret)) = send {
            let _ = tx.send(WorkerCommand::Submit(secret));
        }
        if changed {
            emit_event(&self.inner.events);
        }
    }

    /// Cancel the current request (or close a preview).
    pub fn cancel(&self) {
        let mut changed = false;
        {
            let mut state = lock(&self.inner.shared);
            if state.preview {
                state.close_dialog();
                changed = true;
            } else if state.snapshot.open || state.active.is_some() {
                state.close_dialog();
                if let Some(active) = state.active.as_ref() {
                    let _ = active.tx.send(WorkerCommand::Cancel);
                }
                changed = true;
            }
        }
        if changed {
            emit_event(&self.inner.events);
        }
    }

    /// Select another identity, restarting the helper with that account.
    pub fn pick_identity(&self, index: usize) {
        {
            let mut state = lock(&self.inner.shared);
            if index >= state.snapshot.identities.len() || index == state.snapshot.identity_index {
                return;
            }
            let username = state
                .snapshot
                .identities
                .get(index)
                .and_then(identity_username)
                .map(str::to_owned);
            state.snapshot.identity_index = index;
            state.snapshot.error_text.clear();
            state.snapshot.info_text.clear();
            if state.preview {
                state.checking = false;
                state.submitted = false;
                state.restarting = false;
            } else if state.snapshot.open && !state.snapshot.granted {
                state.checking = false;
                state.submitted = false;
                state.snapshot.prompting = false;
                state.snapshot.prompt = "Password".to_owned();
                state.snapshot.secret = true;
                if let Some(username) = username {
                    state.restarting = true;
                    if let Some(active) = state.active.as_ref() {
                        let _ = active.tx.send(WorkerCommand::SwitchIdentity(username));
                    }
                } else {
                    state.restarting = false;
                    state.snapshot.prompting = true;
                    state.snapshot.error_text = "Only user accounts can authenticate.".to_owned();
                }
            }
            state.refresh_busy();
        }
        emit_event(&self.inner.events);
    }

    /// Show the themed preview/demo dialog without a PAM session.
    pub fn preview_show(&self) {
        let identities = preview_identities();
        let current = current_uid() as u32;
        let identity_index = identities
            .iter()
            .position(|identity| identity.uid == Some(current))
            .unwrap_or(0);
        let action_id = "org.freedesktop.policykit.exec";
        let message =
            humanise("Authentication is needed to run `/usr/bin/lucid-preview' as the super user");
        let glyph = glyph_for(action_id, "");
        let generation;
        {
            let mut state = lock(&self.inner.shared);
            if let Some(old) = state.active.take() {
                let _ = old.tx.send(WorkerCommand::Cancel);
            }
            state.generation = state.generation.wrapping_add(1);
            generation = state.generation;
            state.preview = true;
            state.checking = false;
            state.submitted = false;
            state.restarting = false;
            let registered = state.snapshot.registered;
            state.snapshot = PolkitSnapshot {
                registered,
                open: true,
                granted: false,
                granted_at_ms: None,
                busy: false,
                prompting: false,
                prompt: "Password".to_owned(),
                secret: true,
                message,
                action_id: action_id.to_owned(),
                title: String::new(),
                vendor: String::new(),
                icon_hint: String::new(),
                glyph,
                identities,
                identity_index,
                error_text: String::new(),
                info_text: String::new(),
            };
            state.refresh_busy();
        }
        emit_event(&self.inner.events);
        spawn_meta_lookup(
            self.inner.shared.clone(),
            self.inner.events.clone(),
            action_id.to_owned(),
            generation,
        );
    }

    /// Show the success check state in the preview.
    pub fn preview_grant(&self) {
        let changed = {
            let mut state = lock(&self.inner.shared);
            if state.preview && !state.snapshot.granted {
                state.snapshot.granted = true;
                state.snapshot.granted_at_ms = Some(unix_ms_now());
                state.checking = false;
                state.submitted = false;
                state.snapshot.prompting = false;
                state.refresh_busy();
                true
            } else {
                false
            }
        };
        if changed {
            emit_event(&self.inner.events);
        }
    }

    /// Show the error state in the preview.
    pub fn preview_fail(&self) {
        let changed = {
            let mut state = lock(&self.inner.shared);
            if state.preview {
                state.checking = false;
                state.snapshot.error_text = "That password was not accepted.".to_owned();
                state.refresh_busy();
                true
            } else {
                false
            }
        };
        if changed {
            emit_event(&self.inner.events);
        }
    }

    /// Request a clean shutdown without dropping every clone.
    pub fn shutdown(&self) {
        self.inner.shutdown.fire();
        let tx = lock(&self.inner.shared)
            .active
            .as_ref()
            .map(|active| active.tx.clone());
        if let Some(tx) = tx {
            let _ = tx.send(WorkerCommand::Cancel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_identity(kind: &str, key: &str, id: u32) -> (String, HashMap<String, OwnedValue>) {
        let mut details = HashMap::new();
        details.insert(key.to_owned(), OwnedValue::from(id));
        (kind.to_owned(), details)
    }

    #[test]
    fn humanise_converts_polkit_quotes() {
        assert_eq!(humanise(""), "");
        assert_eq!(
            humanise("Authentication is needed to run `/usr/bin/foo' as the super user"),
            "Authentication is needed to run “/usr/bin/foo” as the super user"
        );
        assert_eq!(humanise("Run `a' and `b' now"), "Run “a” and “b” now");
        assert_eq!(humanise("stray ` backtick"), "stray ` backtick");
        assert_eq!(humanise("plain text"), "plain text");
    }

    #[test]
    fn glyph_for_matches_lucid_rules() {
        assert_eq!(glyph_for("org.freedesktop.policykit.exec", ""), "terminal");
        assert_eq!(
            glyph_for("org.freedesktop.udisks2.filesystem-mount", ""),
            "drive"
        );
        assert_eq!(glyph_for("io.systemd.mount", ""), "drive");
        assert_eq!(glyph_for("org.example.thing", "drive-harddisk"), "drive");
        assert_eq!(glyph_for("org.freedesktop.login1.reboot", ""), "power");
        assert_eq!(
            glyph_for("org.freedesktop.systemd1.manage-units", ""),
            "power"
        );
        assert_eq!(glyph_for("org.freedesktop.sysupdate1.update", ""), "power");
        assert_eq!(
            glyph_for("org.freedesktop.NetworkManager.network-control", ""),
            "network"
        );
        assert_eq!(
            glyph_for("org.freedesktop.network1.set-link", ""),
            "network"
        );
        assert_eq!(glyph_for("org.freedesktop.resolve1.set-dns", ""), "network");
        assert_eq!(
            glyph_for("org.freedesktop.ModemManager.control", ""),
            "network"
        );
        assert_eq!(
            glyph_for("org.freedesktop.accounts.change-own-user-data", ""),
            "user"
        );
        assert_eq!(glyph_for("org.freedesktop.home1.create-home", ""), "user");
        assert_eq!(
            glyph_for("org.freedesktop.machine1.manage-machines", ""),
            "user"
        );
        assert_eq!(
            glyph_for("org.freedesktop.packagekit.install", ""),
            "package"
        );
        assert_eq!(
            glyph_for("org.freedesktop.Flatpak.app-install", ""),
            "package"
        );
        assert_eq!(glyph_for("org.example.action", "software-store"), "package");
        assert_eq!(glyph_for("org.example.action", ""), "shield");
        assert_eq!(glyph_symbol("shield"), "shield_lock");
        assert_eq!(glyph_symbol("terminal"), "terminal_2");
        assert_eq!(glyph_symbol("drive"), "hard_drive");
        assert_eq!(glyph_symbol("power"), "power_settings_new");
        assert_eq!(glyph_symbol("network"), "wifi");
        assert_eq!(glyph_symbol("user"), "person");
        assert_eq!(glyph_symbol("package"), "package_2");
        assert_eq!(glyph_symbol("key"), "key");
        assert_eq!(glyph_symbol("check"), "check");
    }

    #[test]
    fn parses_helper_protocol_lines() {
        assert_eq!(
            parse_helper_line("PAM_PROMPT_ECHO_OFF Password: \n"),
            HelperLine::Prompt {
                text: "Password: ".to_owned(),
                echo: false,
            }
        );
        assert_eq!(
            parse_helper_line("PAM_PROMPT_ECHO_ON Username:"),
            HelperLine::Prompt {
                text: "Username:".to_owned(),
                echo: true,
            }
        );
        assert_eq!(
            parse_helper_line("PAM_ERROR_MSG Sorry, try again."),
            HelperLine::Error("Sorry, try again.".to_owned())
        );
        assert_eq!(
            parse_helper_line("PAM_TEXT_INFO Authenticating as: miles"),
            HelperLine::Info("Authenticating as: miles".to_owned())
        );
        assert_eq!(parse_helper_line("SUCCESS\n"), HelperLine::Success);
        assert_eq!(parse_helper_line("FAILURE"), HelperLine::Failure);
        assert_eq!(
            parse_helper_line("PAM_PROMPT_ECHO_OFF"),
            HelperLine::Prompt {
                text: String::new(),
                echo: false,
            }
        );
        assert_eq!(
            parse_helper_line("PAM_ERROR_MSG line\\nnext"),
            HelperLine::Error("line\nnext".to_owned())
        );
        assert!(matches!(
            parse_helper_line("weird line"),
            HelperLine::Unknown(_)
        ));
    }

    #[test]
    fn parses_pkaction_metadata() {
        let output = "org.freedesktop.policykit.exec:\n  description:       Run a program as another user\n  message:           Authentication is required\n  vendor:            The polkit project\n  vendor_url:        http://example.invalid/\n  icon:              \n";
        let (title, vendor) = parse_pkaction_meta(output);
        assert_eq!(title, "Run a program as another user");
        assert_eq!(vendor, "The polkit project");

        let (title, vendor) = parse_pkaction_meta("  description:   \n  vendor:\t\n");
        assert_eq!(title, "");
        assert_eq!(vendor, "");
    }

    #[test]
    fn resolves_identities_and_picks_first_unix_user() {
        let users = parse_passwd(
            "root:x:0:0:Root User:/root:/bin/bash\nmiles:x:1000:1000:Miles Example,,,:/home/miles:/bin/bash\n",
        );
        let groups = parse_groups("wheel:x:998:miles\n");
        let raw = vec![
            raw_identity("unix-group", "gid", 998),
            raw_identity("unix-user", "uid", 1000),
            raw_identity("unix-user", "uid", 0),
        ];
        let identities = resolve_identities(&raw, &users, &groups);
        assert_eq!(identities.len(), 3);
        assert_eq!(identities[0].name, "wheel");
        assert!(identities[0].is_group);
        assert_eq!(identities[0].uid, None);
        assert_eq!(identities[0].string, "unix-group:998");
        assert_eq!(identities[1].name, "miles");
        assert_eq!(identities[1].display_name, "Miles Example");
        assert_eq!(identities[1].uid, Some(1000));
        assert!(!identities[1].is_group);
        assert_eq!(identities[1].string, "unix-user:1000");
        assert_eq!(identities[2].name, "root");
        assert_eq!(identities[2].display_name, "Root User");
        assert_eq!(identities[2].label(), "Root User");
        assert_eq!(default_identity_index(&identities), 1);
        assert_eq!(default_identity_index(&identities[0..1]), 0);
        assert_eq!(identity_username(&identities[0]), None);
        assert_eq!(identity_username(&identities[1]), Some("miles"));
    }

    #[test]
    fn parses_process_start_time_with_spaces_in_comm() {
        let stat =
            "1234 (my weird ) proc) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 1432853 20 21";
        assert_eq!(parse_stat_start_time(stat), Some(1432853));
        assert_eq!(parse_stat_start_time("bad"), None);
    }

    #[test]
    fn session_subject_uses_polkit_unix_session_details() {
        let (kind, details) = session_subject("2");
        assert_eq!(kind, "unix-session");
        assert_eq!(details.len(), 1);
        let value = details.get("session-id").expect("session-id detail");
        assert_eq!(<&str>::try_from(value).unwrap(), "2");
        assert!(!details.contains_key("pid"));
        assert!(!details.contains_key("start-time"));
    }

    #[test]
    fn registration_body_matches_polkit_authority_signature() {
        let body = registration_body("2", "en_US.UTF-8".to_owned());
        let message = zbus::Message::method_call(AUTHORITY_PATH, "RegisterAuthenticationAgent")
            .unwrap()
            .destination(AUTHORITY_BUS_NAME)
            .unwrap()
            .interface(AUTHORITY_INTERFACE)
            .unwrap()
            .build(&body)
            .unwrap();
        assert_eq!(
            message.body().signature().to_string_no_parens(),
            "(sa{sv})ss"
        );
        let (subject, locale, path): ((String, HashMap<String, OwnedValue>), String, String) =
            message.body().deserialize().unwrap();
        assert_eq!(subject.0, "unix-session");
        assert_eq!(
            <&str>::try_from(subject.1.get("session-id").unwrap()).unwrap(),
            "2"
        );
        assert_eq!(locale, "en_US.UTF-8");
        assert_eq!(path, AGENT_PATH);

        let unregister =
            zbus::Message::method_call(AUTHORITY_PATH, "UnregisterAuthenticationAgent")
                .unwrap()
                .destination(AUTHORITY_BUS_NAME)
                .unwrap()
                .interface(AUTHORITY_INTERFACE)
                .unwrap()
                .build(&(session_subject("2"), AGENT_PATH))
                .unwrap();
        assert_eq!(
            unregister.body().signature().to_string_no_parens(),
            "(sa{sv})s"
        );
    }

    #[test]
    fn validates_login_session_ids() {
        assert!(valid_session_id("2"));
        assert!(valid_session_id("c1"));
        assert!(!valid_session_id(""));
        assert!(!valid_session_id("2\n"));
        assert!(!valid_session_id("2\0"));
        assert!(!valid_session_id(&"x".repeat(129)));
    }

    #[test]
    fn default_identity_for_empty_is_zero() {
        assert_eq!(default_identity_index(&[]), 0);
    }

    #[test]
    fn handle_is_clone_send_sync() {
        fn assert_traits<T: Clone + Send + Sync>() {}
        assert_traits::<PolkitHandle>();
        assert_traits::<PolkitSnapshot>();
        assert_traits::<PolkitIdentity>();
        let snapshot = PolkitSnapshot::default();
        assert!(!snapshot.open);
        assert!(!snapshot.registered);
        assert_eq!(snapshot.prompt, "Password");
        assert_eq!(snapshot.glyph, "shield");
        assert!(snapshot.busy == false && snapshot.prompting == false);
    }
}
