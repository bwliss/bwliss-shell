// SPDX-License-Identifier: MPL-2.0

//! Timezone catalog, search and UTC offsets for the World clock chooser.
//!
//! The catalog is never a hardcoded short list. Sources, in order:
//! 1. a cached copy of IANA's official zone list (`zone1970.tab` inside
//!    `tzdata-latest.tar.gz` from iana.org), refreshed in the background at
//!    most weekly and stored under `~/.cache/bwliss/timezones.json`;
//! 2. the machine's authoritative tzdata: `timedatectl list-timezones`, or a
//!    walk of `/usr/share/zoneinfo` (the same fallback Lucid's World page
//!    uses) — this works fully offline;
//! 3. zones already saved in preferences, so existing picks always survive.
//!
//! Offsets come from parsing the system TZif files directly, so DST is
//! correct for the queried instant with no subprocess and no network.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Online IANA refresh cadence (daily so zone updates and DST rules stay current).
pub const ZONE_ONLINE_TTL_SECS: i64 = 24 * 3600;
/// Retry floor after a failed online refresh.
const ZONE_FETCH_RETRY_SECS: u64 = 3600;
const MAX_ZONE_BYTES: u64 = 1024 * 1024;
const MAX_CATALOG_ENTRIES: usize = 8192;
const IANA_TZDATA_URL: &str = "https://www.iana.org/time-zones/repository/tzdata-latest.tar.gz";

pub fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn cache_base() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path);
        }
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    let home = PathBuf::from(home);
    home.is_absolute().then(|| home.join(".cache"))
}

pub fn catalog_path() -> Option<PathBuf> {
    cache_base().map(|base| base.join("bwliss/timezones.json"))
}

/// A zone name must be a safe relative tzdata key: no traversal, no absolute
/// paths, sane characters only.
pub fn valid_zone_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 || name.starts_with('/') || name.ends_with('/') {
        return false;
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/' | '.'))
    {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
        && name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
}

pub fn merge_zones(lists: &[&[String]]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for list in lists {
        for zone in *list {
            let zone = zone.trim();
            if valid_zone_name(zone) {
                set.insert(zone.to_owned());
            }
            if set.len() >= MAX_CATALOG_ENTRIES {
                break;
            }
        }
    }
    set.into_iter().collect()
}

/// Parses an IANA `zone1970.tab`/`zone.tab` body: the zone name is the third
/// tab-separated column (`CC<TAB>coords<TAB>zone<TAB>comments`).
pub fn parse_zone_tab(text: &str) -> Vec<String> {
    let mut zones = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(zone) = line.split('\t').nth(2) else {
            continue;
        };
        let zone = zone.trim();
        if valid_zone_name(zone) {
            zones.push(zone.to_owned());
        }
    }
    merge_zones(&[&zones])
}

fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// Walks a zoneinfo tree (`/usr/share/zoneinfo` normally), skipping the
/// `posix/` and `right/` duplicate trees and top-level metadata files.
pub fn zoneinfo_zones(root: &Path) -> Vec<String> {
    const SKIP_FILES: &[&str] = &[
        "localtime",
        "posixrules",
        "tzdata.zi",
        "zone.tab",
        "zone1970.tab",
        "zonenow.tab",
        "zone1979.tab",
        "leapseconds",
        "leap-seconds.list",
        "iso3166.tab",
        "Factory",
    ];
    let mut zones = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        if zones.len() >= MAX_CATALOG_ENTRIES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if prefix.is_empty() && (name == "posix" || name == "right") {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if file_type.is_dir() {
                if prefix.matches('/').count() < 2 {
                    stack.push((entry.path(), rel));
                }
            } else if (file_type.is_file() || (file_type.is_symlink() && entry.path().is_file()))
                && !SKIP_FILES.contains(&name.as_str())
            {
                if valid_zone_name(&rel) {
                    zones.push(rel);
                }
            }
        }
    }
    merge_zones(&[&zones])
}

/// `timedatectl list-timezones` with the zoneinfo walk as fallback (Lucid
/// uses the same pair, via a shell command).
pub fn system_zones() -> Vec<String> {
    if let Some(zones) = timedatectl_zones() {
        if zones.len() >= 100 {
            return zones;
        }
    }
    zoneinfo_zones(Path::new("/usr/share/zoneinfo"))
}

fn timedatectl_zones() -> Option<Vec<String>> {
    let mut child = Command::new("timedatectl")
        .arg("list-timezones")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    let read = stdout.by_ref().take(256 * 1024 + 1).read_to_end(&mut bytes);
    drop(stdout);
    let status = child.wait().ok()?;
    read.ok()?;
    if !status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let zones: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| valid_zone_name(line))
        .map(str::to_owned)
        .collect();
    Some(merge_zones(&[&zones]))
}

#[derive(Clone, Debug)]
pub struct ZoneCatalog {
    pub zones: Vec<String>,
    pub source: String,
    pub fetched_at: i64,
}

impl ZoneCatalog {
    /// Cached catalog merged with the system tzdata list. Falls back to a
    /// bare `UTC` only when neither source produced anything.
    pub fn load() -> Self {
        let cached = load_cached_catalog(catalog_path().as_deref());
        let system = system_zones();
        let (zones, source, fetched_at) = match cached {
            Some(cached) if !cached.zones.is_empty() => {
                let zones = merge_zones(&[&cached.zones, &system]);
                let source = if system.is_empty() {
                    cached.source
                } else {
                    format!("{} + system", cached.source)
                };
                (zones, source, cached.fetched_at)
            }
            _ => (system, "system".to_owned(), 0),
        };
        if zones.is_empty() {
            Self {
                zones: vec!["UTC".to_owned()],
                source: "fallback".to_owned(),
                fetched_at: 0,
            }
        } else {
            Self {
                zones,
                source,
                fetched_at,
            }
        }
    }
}

pub fn load_cached_catalog(path: Option<&Path>) -> Option<ZoneCatalog> {
    let bytes = read_bounded(path?, MAX_ZONE_BYTES)?;
    let root: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let zones: Vec<String> = root
        .get("zones")?
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .filter(|zone| valid_zone_name(zone.trim()))
        .map(|zone| zone.trim().to_owned())
        .collect();
    if zones.len() < 50 {
        return None;
    }
    Some(ZoneCatalog {
        zones: merge_zones(&[&zones]),
        source: root
            .get("source")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("cache")
            .to_owned(),
        fetched_at: root
            .get("at")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
    })
}

pub fn save_catalog(zones: &[String], source: &str, at: i64) -> bool {
    let Some(path) = catalog_path() else {
        return false;
    };
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let text = serde_json::json!({"at": at, "source": source, "zones": zones}).to_string();
    if text.len() as u64 > MAX_ZONE_BYTES {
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

fn fetch_iana_tab(member: &str) -> Option<String> {
    let mut curl = Command::new("curl")
        .args([
            "-sSfL",
            "--max-time",
            "15",
            "-A",
            "bwliss-timezones",
            IANA_TZDATA_URL,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let curl_stdout = curl.stdout.take()?;
    let mut tar = Command::new("tar")
        .args(["-xzOf", "-", member])
        .stdin(curl_stdout)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut tar_stdout = tar.stdout.take()?;
    let mut bytes = Vec::new();
    let read = tar_stdout
        .by_ref()
        .take(512 * 1024 + 1)
        .read_to_end(&mut bytes);
    drop(tar_stdout);
    let tar_status = tar.wait().ok()?;
    let _ = curl.wait();
    read.ok()?;
    if !tar_status.success() || bytes.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Fetches IANA's official zone list. Blocking; worker threads only.
pub fn fetch_iana_zones_blocking() -> Option<Vec<String>> {
    for member in ["zone1970.tab", "zone.tab"] {
        let Some(text) = fetch_iana_tab(member) else {
            continue;
        };
        let zones = parse_zone_tab(&text);
        if zones.len() >= 300 {
            return Some(zones);
        }
    }
    None
}

/// Background online refresh for the catalog: one worker thread, weekly
/// cadence, hourly retry floor after failures.
pub struct ZoneFetcher {
    tx: Sender<Option<Vec<String>>>,
    rx: Receiver<Option<Vec<String>>>,
    in_flight: bool,
    last_attempt: Option<Instant>,
}

impl Default for ZoneFetcher {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: false,
            last_attempt: None,
        }
    }
}

impl Clone for ZoneFetcher {
    fn clone(&self) -> Self {
        // A cloned dialog state gets a fresh channel; fetches are not shared.
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: false,
            last_attempt: self.last_attempt,
        }
    }
}

impl std::fmt::Debug for ZoneFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneFetcher")
            .field("in_flight", &self.in_flight)
            .finish_non_exhaustive()
    }
}

impl ZoneFetcher {
    /// Starts a refresh when the catalog is older than the online TTL (or
    /// absent). Returns true if work started.
    pub fn ensure_fresh(&mut self, fetched_at: i64) -> bool {
        if self.in_flight {
            return false;
        }
        let now = unix_now_secs();
        if fetched_at > 0 && now.saturating_sub(fetched_at) < ZONE_ONLINE_TTL_SECS {
            return false;
        }
        if let Some(at) = self.last_attempt {
            if at.elapsed().as_secs() < ZONE_FETCH_RETRY_SECS {
                return false;
            }
        }
        let tx = self.tx.clone();
        let spawn = std::thread::Builder::new()
            .name("bwliss-timezones".to_string())
            .spawn(move || {
                let zones = fetch_iana_zones_blocking();
                let _ = tx.send(zones);
            });
        if spawn.is_err() {
            return false;
        }
        self.in_flight = true;
        self.last_attempt = Some(Instant::now());
        true
    }

    pub fn poll(&mut self) -> Option<Vec<String>> {
        match self.rx.try_recv() {
            Ok(result) => {
                self.in_flight = false;
                result
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }
}

/// Background prefetcher for all catalog UTC offsets.
/// Computes DST-accurate offsets from local TZif files off the main thread
/// at startup and whenever the hour rolls over (so DST transitions update
/// automatically without blocking rendering).
pub struct OffsetPrefetcher {
    tx: Sender<(i64, Vec<(String, i32)>)>,
    rx: Receiver<(i64, Vec<(String, i32)>)>,
    in_flight: bool,
    last_stamp: Option<i64>,
}

impl Default for OffsetPrefetcher {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: false,
            last_stamp: None,
        }
    }
}

impl Clone for OffsetPrefetcher {
    fn clone(&self) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            in_flight: false,
            last_stamp: None,
        }
    }
}

impl std::fmt::Debug for OffsetPrefetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffsetPrefetcher")
            .field("in_flight", &self.in_flight)
            .field("last_stamp", &self.last_stamp)
            .finish_non_exhaustive()
    }
}

impl OffsetPrefetcher {
    /// Starts a background prefetch when the hour stamp changed (or `force`
    /// is true after a catalog refresh). Returns true if work started.
    pub fn ensure_fresh(&mut self, zones: &[String], unix: i64, force: bool) -> bool {
        if self.in_flight || zones.is_empty() {
            return false;
        }
        let stamp = unix.div_euclid(3600);
        if !force && self.last_stamp == Some(stamp) {
            return false;
        }
        let tx = self.tx.clone();
        let list = zones.to_vec();
        let spawn = std::thread::Builder::new()
            .name("bwliss-tz-offsets".to_string())
            .spawn(move || {
                let mut out = Vec::with_capacity(list.len());
                for zone in list {
                    if let Some(offset) = offset_minutes_at(&zone, unix) {
                        out.push((zone, offset));
                    }
                }
                let _ = tx.send((stamp, out));
            });
        if spawn.is_err() {
            return false;
        }
        self.in_flight = true;
        self.last_stamp = Some(stamp);
        true
    }

    pub fn poll(&mut self) -> Option<(i64, Vec<(String, i32)>)> {
        match self.rx.try_recv() {
            Ok(result) => {
                self.in_flight = false;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.in_flight = false;
                None
            }
        }
    }
}

/// Ranked search over the catalog. Ranking mirrors Lucid's World page:
/// city-name prefixes first, then city substrings, then full-name matches.
/// Spaces become underscores (`new york` finds `America/New_York`); matching
/// is case-insensitive and already-saved zones are excluded.
pub fn search_zones(
    catalog: &[String],
    query: &str,
    exclude: &[String],
    limit: usize,
) -> Vec<String> {
    let needle = query.trim().to_lowercase().replace(' ', "_");
    if needle.is_empty() || limit == 0 {
        return Vec::new();
    }
    let excluded: BTreeSet<&str> = exclude.iter().map(String::as_str).collect();
    let compact = needle.replace('_', "");
    let mut tiers: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for zone in catalog {
        if excluded.contains(zone.as_str()) {
            continue;
        }
        let lower = zone.to_lowercase();
        let city = lower.rsplit('/').next().unwrap_or(&lower);
        let city_compact = city.replace('_', "");
        let tier = if city.starts_with(&needle)
            || (!compact.is_empty() && city_compact.starts_with(&compact))
        {
            0
        } else if city.contains(&needle) || (!compact.is_empty() && city_compact.contains(&compact))
        {
            1
        } else if lower.contains(&needle) {
            2
        } else {
            continue;
        };
        tiers[tier].push(zone.clone());
    }
    let mut out = Vec::with_capacity(limit.min(catalog.len()));
    for tier in tiers {
        for zone in tier {
            if out.len() >= limit {
                return out;
            }
            out.push(zone);
        }
    }
    out
}

pub fn city_of(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

pub fn region_of(zone: &str) -> String {
    match zone.split_once('/') {
        Some((region, _)) => region.to_owned(),
        None => "UTC".to_owned(),
    }
}

/// `UTC+05:30` style label (Lucid `ClockMath.utcText`).
pub fn utc_text(offset_min: i32) -> String {
    let sign = if offset_min < 0 { "-" } else { "+" };
    let abs = offset_min.abs();
    format!("UTC{sign}{:02}:{:02}", abs / 60, abs % 60)
}

fn etc_offset(zone: &str) -> Option<i32> {
    match zone {
        "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT" | "Etc/GMT0" | "GMT0" | "Universal" | "Zulu" => {
            Some(0)
        }
        _ => {
            let rest = zone.strip_prefix("Etc/GMT")?;
            let (sign, digits) = match rest.strip_prefix('+') {
                Some(d) => (1, d),
                None => match rest.strip_prefix('-') {
                    Some(d) => (-1, d),
                    None => return None,
                },
            };
            // Etc/GMT+5 is UTC-5: the sign is inverted by definition.
            let hours: i32 = digits.parse().ok()?;
            if !(0..=14).contains(&hours) {
                return None;
            }
            Some(-sign * hours * 60)
        }
    }
}

fn be32(bytes: &[u8], off: usize) -> Option<i32> {
    bytes
        .get(off..off + 4)
        .map(|s| i32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be64(bytes: &[u8], off: usize) -> Option<i64> {
    bytes
        .get(off..off + 8)
        .map(|s| i64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

struct TtInfo {
    gmtoff: i32,
    isdst: bool,
}

/// Reads the given TZif block (v1 seconds or v2+ 64-bit seconds starting at
/// `base`) and returns the UTC offset in seconds at `unix`.
fn tzif_offset_at(bytes: &[u8], base: usize, wide: bool, unix: i64) -> Option<i32> {
    let count =
        |off: usize| -> Option<usize> { be32(bytes, base + off).map(|v| v.max(0) as usize) };
    let timecnt = count(32)?;
    let typecnt = count(36)?;
    let charcnt = count(40)?;
    let leapcnt = count(28)?;
    let word = if wide { 8 } else { 4 };
    let trans_start = base + 44;
    let idx_start = trans_start.checked_add(timecnt.checked_mul(word)?)?;
    let info_start = idx_start.checked_add(timecnt)?;
    let info_end = info_start.checked_add(typecnt.checked_mul(6)?)?;
    if info_end
        .checked_add(charcnt)?
        .checked_add(leapcnt.checked_mul(word + 4)?)?
        > bytes.len()
        || typecnt == 0
    {
        return None;
    }
    let infos: Vec<TtInfo> = (0..typecnt)
        .map(|i| {
            let at = info_start + i * 6;
            TtInfo {
                gmtoff: be32(bytes, at).unwrap_or(0),
                isdst: bytes.get(at + 4).copied().unwrap_or(0) != 0,
            }
        })
        .collect();
    let pick = |idx: u8| infos.get(idx as usize).map(|info| info.gmtoff);
    if timecnt == 0 {
        return infos
            .iter()
            .find(|info| !info.isdst)
            .map(|info| info.gmtoff)
            .or_else(|| infos.first().map(|info| info.gmtoff));
    }
    let transition = |i: usize| -> Option<i64> {
        if wide {
            be64(bytes, trans_start + i * 8)
        } else {
            be32(bytes, trans_start + i * 4).map(i64::from)
        }
    };
    let mut chosen: Option<u8> = None;
    for i in 0..timecnt {
        let at = transition(i)?;
        if unix >= at {
            chosen = Some(*bytes.get(idx_start + i)?);
        } else {
            break;
        }
    }
    match chosen {
        Some(idx) => pick(idx),
        // Before the first recorded transition: standard-time rule.
        None => infos
            .iter()
            .find(|info| !info.isdst)
            .map(|info| info.gmtoff)
            .or_else(|| infos.first().map(|info| info.gmtoff)),
    }
}

fn parse_tzif(bytes: &[u8], unix: i64) -> Option<i32> {
    if bytes.len() < 44 || &bytes[0..4] != b"TZif" {
        return None;
    }
    let version = bytes[4];
    if version == 0 {
        return tzif_offset_at(bytes, 0, false, unix);
    }
    // Skip the v1 block, then parse the 64-bit block that follows.
    let count = |off: usize| -> Option<usize> { be32(bytes, off).map(|v| v.max(0) as usize) };
    let v1_size = 44usize
        .checked_add(count(32)?.checked_mul(4)?)?
        .checked_add(count(32)?)?
        .checked_add(count(36)?.checked_mul(6)?)?
        .checked_add(count(40)?)?
        .checked_add(count(28)?.checked_mul(8)?)?
        .checked_add(count(24)?)?
        .checked_add(count(20)?)?;
    if bytes.len() < v1_size + 44 || &bytes[v1_size..v1_size + 4] != b"TZif" {
        return tzif_offset_at(bytes, 0, false, unix);
    }
    tzif_offset_at(bytes, v1_size, true, unix)
}

/// UTC offset in minutes for `zone` at instant `unix`, from the system
/// tzdata. Returns `None` for unknown zones (callers show a placeholder).
pub fn offset_minutes_at(zone: &str, unix: i64) -> Option<i32> {
    if let Some(offset) = etc_offset(zone) {
        return Some(offset);
    }
    if !valid_zone_name(zone) {
        return None;
    }
    let path = Path::new("/usr/share/zoneinfo").join(zone);
    let bytes = read_bounded(&path, 512 * 1024)?;
    parse_tzif(&bytes, unix).map(|secs| secs / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: &str = "# tzdb zone.tab\n\
GB\t+5130-0008\tEurope/London\n\
US\t+4042-0740\tAmerica/New_York\tEastern Time\n\
IN\t+2232+0882\tAsia/Kolkata\n\
\tbadline\n\
XX\t+0000\t../escape\n";

    #[test]
    fn zone_tab_parsing_skips_comments_and_traversal() {
        let zones = parse_zone_tab(TAB);
        assert_eq!(
            zones,
            vec![
                "America/New_York".to_string(),
                "Asia/Kolkata".to_string(),
                "Europe/London".to_string()
            ]
        );
        assert!(!valid_zone_name("../etc/passwd"));
        assert!(!valid_zone_name("/etc/passwd"));
        assert!(!valid_zone_name("Europe//London"));
        assert!(valid_zone_name("America/Argentina/Buenos_Aires"));
        assert!(valid_zone_name("UTC"));
    }

    #[test]
    fn search_ranks_city_prefix_first_and_excludes_saved() {
        let catalog: Vec<String> = [
            "Africa/Lagos",
            "America/Los_Angeles",
            "Asia/Tokyo",
            "Europe/London",
            "Pacific/Auckland",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        // Prefix tier (London) wins over substring tiers.
        let hits = search_zones(&catalog, "lon", &[], 5);
        assert_eq!(hits.first().map(String::as_str), Some("Europe/London"));
        // Space and compact spellings find New_York-style names.
        let hits = search_zones(&catalog, "los angeles", &[], 5);
        assert_eq!(
            hits.first().map(String::as_str),
            Some("America/Los_Angeles")
        );
        let hits = search_zones(&catalog, "losangeles", &[], 5);
        assert_eq!(
            hits.first().map(String::as_str),
            Some("America/Los_Angeles")
        );
        // Region match lands in the last tier.
        let hits = search_zones(&catalog, "asia", &[], 5);
        assert_eq!(hits, vec!["Asia/Tokyo".to_string()]);
        // Saved zones are excluded.
        let hits = search_zones(&catalog, "a", &["Asia/Tokyo".to_string()], 5);
        assert!(!hits.contains(&"Asia/Tokyo".to_string()));
        assert!(search_zones(&catalog, "  ", &[], 5).is_empty());
        assert_eq!(utc_text(330), "UTC+05:30");
        assert_eq!(utc_text(-240), "UTC-04:00");
        assert_eq!(utc_text(0), "UTC+00:00");
    }

    #[test]
    fn zoneinfo_walk_uses_fixture_tree() {
        let root = std::env::temp_dir().join(format!("bwliss-zones-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Europe")).unwrap();
        std::fs::create_dir_all(root.join("posix/Europe")).unwrap();
        std::fs::write(root.join("Europe/London"), b"TZif").unwrap();
        std::fs::write(root.join("Europe/Paris"), b"TZif").unwrap();
        std::fs::write(root.join("posix/Europe/London"), b"TZif").unwrap();
        std::fs::write(root.join("zone.tab"), b"").unwrap();
        std::fs::write(root.join("UTC"), b"TZif").unwrap();
        let zones = zoneinfo_zones(&root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(zones, vec!["Europe/London", "Europe/Paris", "UTC"]);
    }

    #[test]
    fn tzif_offsets_are_dst_correct() {
        // Instant helpers without a date crate: 2026-01-15T12:00Z / 2026-07-15T12:00Z.
        let winter = 1768478400i64;
        let summer = winter + 181 * 86400;
        if !Path::new("/usr/share/zoneinfo/Europe/London").exists() {
            return;
        }
        assert_eq!(offset_minutes_at("Europe/London", winter), Some(0));
        assert_eq!(offset_minutes_at("Europe/London", summer), Some(60));
        assert_eq!(offset_minutes_at("America/New_York", winter), Some(-300));
        assert_eq!(offset_minutes_at("America/New_York", summer), Some(-240));
        assert_eq!(offset_minutes_at("Asia/Kolkata", winter), Some(330));
        assert_eq!(offset_minutes_at("Asia/Kolkata", summer), Some(330));
        assert_eq!(offset_minutes_at("Etc/GMT+5", winter), Some(-300));
        assert_eq!(offset_minutes_at("Etc/GMT-8", winter), Some(480));
        assert_eq!(offset_minutes_at("UTC", winter), Some(0));
        assert_eq!(offset_minutes_at("No/Such_Zone", winter), None);
        assert_eq!(offset_minutes_at("../../etc/passwd", winter), None);
        assert_eq!(city_of("America/New_York"), "New York");
        assert_eq!(region_of("America/New_York"), "America");
        assert_eq!(region_of("UTC"), "UTC");
    }

    #[test]
    fn live_iana_fetch_when_requested() {
        if std::env::var("BWLISS_TEST_LIVE_ZONES").as_deref() != Ok("1") {
            return;
        }
        let zones = fetch_iana_zones_blocking().expect("IANA fetch succeeds");
        assert!(zones.len() >= 300, "got {} zones", zones.len());
        assert!(zones.iter().any(|z| z == "Europe/London"));
    }
}
