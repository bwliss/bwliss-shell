// SPDX-License-Identifier: LicenseRef-Unknown
//! GitHub contribution fetch service and bounded HTML/cache parser.
use super::*;

// ---------------------------------------------------------------------------
// GitHub live fetch (curl helper + cached fallback, no new dependencies)
// ---------------------------------------------------------------------------

/// GitHub username rule from Lucid's `github-contributions.py`: 1..39 ASCII
/// alphanumerics/hyphens, starting and ending alphanumeric, single hyphens.
pub fn valid_github_user(user: &str) -> bool {
    let user = user.trim();
    let len = user.len();
    if len == 0 || len > 39 || !user.is_ascii() {
        return false;
    }
    let bytes = user.as_bytes();
    let alnum = |b: u8| b.is_ascii_alphanumeric();
    if !alnum(bytes[0]) || !alnum(bytes[len - 1]) {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if alnum(b) {
            continue;
        }
        if b == b'-' && i + 1 < len && alnum(bytes[i + 1]) {
            continue;
        }
        return false;
    }
    true
}

fn decode_html_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(semi) = tail.find(';').filter(|s| *s <= 12) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" | "#x27" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &tail[semi + 1..];
        } else {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn attr_value<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let mut from = 0usize;
    while let Some(rel) = tag[from..].find(&needle) {
        let at = from + rel;
        let preceded = at == 0
            || tag[..at]
                .chars()
                .next_back()
                .is_none_or(|ch| ch.is_whitespace() || ch == '<' || ch == '>');
        if preceded {
            let start = at + needle.len();
            let rest = &tag[start..];
            let end = rest.find('"')?;
            return Some(&rest[..end]);
        }
        from = at + 1;
    }
    None
}

fn parse_contribution_count(text: &str) -> Option<u32> {
    let decoded = decode_html_entities(text);
    let text = decoded.trim();
    let token_end = text
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_digit() || *ch == ',')
        .last()
        .map(|(i, ch)| i + ch.len_utf8())
        .unwrap_or(0);
    if token_end == 0 {
        return None;
    }
    let digits: String = text[..token_end].chars().filter(|ch| *ch != ',').collect();
    let count = digits.parse::<u32>().ok()?;
    let after = text[token_end..].trim_start();
    if after.starts_with("contribution") {
        Some(count)
    } else {
        None
    }
}

fn parse_iso_date_tuple(date: &str) -> Option<(i32, u8, u8)> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = date[0..4].parse::<i32>().ok()?;
    let month = date[5..7].parse::<u8>().ok()?;
    let day = date[8..10].parse::<u8>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

/// Pure parser for github.com's public contributions HTML, matching the fields
/// Lucid's `github-contributions.py` extracts. `today` is used for the current
/// streak grace (today with no contribution yet does not break the streak).
pub fn parse_github_contributions_html(
    page: &str,
    user: &str,
    today: (i32, u8, u8),
) -> GithubStatus {
    let user = user.trim();
    if !valid_github_user(user) {
        return GithubStatus::Error(GithubError::Invalid);
    }
    let lower = page.to_ascii_lowercase();
    if page.len() > MAX_GITHUB_HTML_BYTES as usize {
        return GithubStatus::Error(GithubError::Parse);
    }
    if lower.contains("<title>404") || lower.contains("page not found") {
        return GithubStatus::Error(GithubError::NotFound);
    }

    // Tooltips carry the per-day counts keyed by cell id.
    let mut counts = std::collections::HashMap::<String, u32>::new();
    let mut cursor = 0usize;
    while let Some(rel) = page[cursor..].find("<tool-tip") {
        let start = cursor + rel;
        let Some(open_end_rel) = page[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_rel;
        let open_tag = &page[start..=open_end];
        let Some(close_rel) = page[open_end + 1..].find("</tool-tip>") else {
            break;
        };
        let close_start = open_end + 1 + close_rel;
        let body = &page[open_end + 1..close_start];
        if let Some(target) = attr_value(open_tag, "for") {
            counts.insert(
                target.to_string(),
                parse_contribution_count(body).unwrap_or(0),
            );
        }
        cursor = (close_start + "</tool-tip>".len()).min(page.len());
        if cursor >= page.len() {
            break;
        }
    }

    let mut days_by_date = std::collections::BTreeMap::<String, GithubDay>::new();
    let mut cursor = 0usize;
    while let Some(rel) = page[cursor..].find("data-date=\"") {
        let value_start = cursor + rel + "data-date=\"".len();
        let Some(value_end_rel) = page[value_start..].find('"') else {
            break;
        };
        let value_end = value_start + value_end_rel;
        let date = &page[value_start..value_end];
        let tag_start = page[..cursor + rel].rfind('<').unwrap_or(cursor + rel);
        let tag_end = page[value_start..]
            .find('>')
            .map(|end| value_start + end)
            .unwrap_or(value_end);
        let tag = &page[tag_start..tag_end.min(page.len())];
        cursor = value_end.max(cursor + rel + 1);
        let Some((year, month, day)) = parse_iso_date_tuple(date) else {
            continue;
        };
        if days_by_date.len() >= MAX_GITHUB_DAYS && !days_by_date.contains_key(date) {
            continue;
        }
        let count = attr_value(tag, "id")
            .and_then(|id| counts.get(id).copied())
            .unwrap_or(0);
        let level = attr_value(tag, "data-level")
            .and_then(|v| v.parse::<u8>().ok())
            .map(|v| v.min(4))
            .unwrap_or_else(|| bwliss_shell::widgets::level_for_count(count));
        days_by_date.insert(
            date.to_string(),
            GithubDay {
                date: date.to_string(),
                year,
                month,
                day,
                count,
                level,
            },
        );
    }
    if days_by_date.is_empty() {
        return GithubStatus::Error(GithubError::Parse);
    }
    let days: Vec<GithubDay> = days_by_date.into_values().collect();
    let summed_total: u32 = days.iter().fold(0u32, |acc, d| acc.saturating_add(d.count));
    let total = page
        .find("id=\"js-contribution-activity-description\"")
        .and_then(|start| {
            let after_open = page[start..].find('>').map(|i| start + i + 1)?;
            let tail: String = page.get(after_open..)?.chars().take(120).collect();
            parse_contribution_count(&tail)
        })
        .unwrap_or(summed_total);
    let mut longest = 0u32;
    let mut run = 0u32;
    for day in &days {
        if day.count > 0 {
            run = run.saturating_add(1);
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let mut streak = 0u32;
    for day in days.iter().rev() {
        if day.count > 0 {
            streak = streak.saturating_add(1);
        } else if (day.year, day.month, day.day) == today && streak == 0 {
            continue;
        } else {
            break;
        }
    }
    GithubStatus::Ready(GithubReport {
        user: user.to_string(),
        total,
        streak,
        longest,
        days,
        stale: false,
    })
}

/// Convenience wrapper using the local civil date for streak calculations.
pub fn parse_github_contributions(page: &str, user: &str) -> GithubStatus {
    let today = bwliss_shell::widgets::now_local();
    parse_github_contributions_html(page, user, (today.year, today.month, today.day))
}

/// The JSON answer shape Lucid's cache and `GithubStatus::from_answer` share.
pub fn github_report_answer_json(report: &GithubReport, stale: bool) -> String {
    let days: Vec<serde_json::Value> = report
        .days
        .iter()
        .map(|day| serde_json::json!([day.date, day.count, day.level]))
        .collect();
    serde_json::json!({
        "ok": true,
        "user": report.user,
        "total": report.total,
        "streak": report.streak,
        "longest": report.longest,
        "days": days,
        "stale": stale,
    })
    .to_string()
}

fn mark_cached_stale(user: &str) -> Option<GithubStatus> {
    let path = cached_github_path(user)?;
    let Some(GithubStatus::Ready(mut report)) = load_cached_github_from(&path, user) else {
        return None;
    };
    report.stale = true;
    Some(GithubStatus::Ready(report))
}

/// Best-effort, bounded and atomic cache write matching Lucid's
/// `~/.cache/lucid/github-<user>.json` location.
pub fn save_github_cache(report: &GithubReport) -> bool {
    let Some(path) = cached_github_path(&report.user) else {
        return false;
    };
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let text = github_report_answer_json(report, false);
    if text.len() as u64 > MAX_GITHUB_BYTES {
        return false;
    }
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    if std::fs::write(&tmp, text.as_bytes()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

fn run_curl(args: &[&str]) -> Option<Vec<u8>> {
    let mut child = Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    stdout
        .take(MAX_GITHUB_HTML_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let status = child.wait().ok()?;
    if !status.success() || bytes.len() as u64 > MAX_GITHUB_HTML_BYTES {
        return None;
    }
    Some(bytes)
}

/// Blocking fetch used only on the background worker thread. If `curl` is
/// missing or the network fails, the last cached report is returned stale, or
/// `Offline` when no cache exists. Never panics.
pub fn fetch_github_blocking(user: &str) -> GithubStatus {
    let user = user.trim();
    if !valid_github_user(user) {
        return GithubStatus::Error(GithubError::Invalid);
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let fetched = run_curl(&[
        "-fsSL",
        "--max-time",
        "15",
        "-A",
        "lucid-github-widget",
        "-H",
        "Accept: text/html",
        &url,
    ]);
    let Some(bytes) = fetched else {
        return mark_cached_stale(user).unwrap_or(GithubStatus::Error(GithubError::Offline));
    };
    let page = String::from_utf8_lossy(&bytes);
    let status = parse_github_contributions(&page, user);
    if let GithubStatus::Ready(report) = &status {
        let _ = save_github_cache(report);
    }
    status
}

#[derive(Clone, Debug, PartialEq)]
pub struct GithubUpdate {
    pub user: String,
    pub status: GithubStatus,
}

/// One-request-at-a-time GitHub fetch service; bounded by a single worker
/// thread and one pending username.
pub struct GithubFetcher {
    tx: mpsc::Sender<GithubUpdate>,
    rx: Receiver<GithubUpdate>,
    in_flight: Option<String>,
    pending: Option<String>,
    immediate: Option<GithubUpdate>,
    last_request: Option<(String, Instant)>,
}

impl Default for GithubFetcher {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: None,
            pending: None,
            immediate: None,
            last_request: None,
        }
    }
}

impl GithubFetcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn in_flight(&self) -> Option<&str> {
        self.in_flight.as_deref()
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    fn start(&mut self, user: String) -> bool {
        if !valid_github_user(&user) {
            self.immediate = Some(GithubUpdate {
                user,
                status: GithubStatus::Error(GithubError::Invalid),
            });
            return false;
        }
        let tx = self.tx.clone();
        let worker_user = user.clone();
        let spawn = thread::Builder::new()
            .name("bwliss-github".to_string())
            .spawn(move || {
                let status = fetch_github_blocking(&worker_user);
                let _ = tx.send(GithubUpdate {
                    user: worker_user,
                    status,
                });
            });
        if spawn.is_err() {
            return false;
        }
        self.in_flight = Some(user.clone());
        self.last_request = Some((user, Instant::now()));
        true
    }

    /// Requests a fetch now. Returns true if work started or was queued.
    pub fn request(&mut self, user: &str) -> bool {
        let user = user.trim();
        if !valid_github_user(user) {
            self.immediate = Some(GithubUpdate {
                user: user.to_string(),
                status: GithubStatus::Error(GithubError::Invalid),
            });
            return false;
        }
        if self.in_flight.as_deref() == Some(user) {
            self.pending = None;
            return false;
        }
        if self.in_flight.is_some() {
            self.pending = Some(user.to_string());
            return true;
        }
        self.start(user.to_string())
    }

    /// Requests only when the user changed or the 30 minute refresh expired.
    pub fn ensure_recent(&mut self, user: &str) -> bool {
        let user = user.trim();
        if !valid_github_user(user) {
            return false;
        }
        if self.in_flight.as_deref() == Some(user) || self.pending.as_deref() == Some(user) {
            return false;
        }
        if let Some((last_user, at)) = &self.last_request {
            if last_user == user && at.elapsed() < WIDGET_GITHUB_INTERVAL {
                return false;
            }
        }
        self.request(user)
    }

    pub fn poll(&mut self) -> Option<GithubUpdate> {
        if let Some(update) = self.immediate.take() {
            return Some(update);
        }
        let update = match self.rx.try_recv() {
            Ok(update) => update,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => return None,
        };
        if self.in_flight.as_deref() == Some(update.user.as_str()) {
            self.in_flight = None;
        }
        if let Some(next) = self.pending.take() {
            if self.in_flight.is_none() && valid_github_user(&next) {
                self.start(next);
            }
        }
        Some(update)
    }
}
