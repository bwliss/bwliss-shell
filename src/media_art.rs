// SPDX-License-Identifier: LicenseRef-Unknown
//! Local media artwork resolution and bounded LRU caching.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::icons::{decode_raster_asset, IconAsset, MAX_ICON_SIZE, MIN_ICON_SIZE};
use glint::desktop_widgets::{
    hsl_of, lucid_at_tone, lucid_container_fill, lucid_tone_of, lucid_with_hue, rgb_of_hsl,
};
use glint::theme::{Rgb, ThemePalette};

/// Maximum accepted `art_url` length (the status parser caps at 2048 chars).
pub const MAX_MEDIA_ART_URL_LEN: usize = 4096;
/// Maximum source file size read from disk.
pub const MAX_MEDIA_ART_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Default maximum number of cached decoded artworks.
pub const MAX_MEDIA_ART_ENTRIES: usize = 8;
/// Default approximate decoded-pixel budget (~32 MiB).
pub const MAX_MEDIA_ART_BYTES: usize = 32 * 1024 * 1024;
/// Maximum remote artwork payload accepted from the network.
pub const MAX_REMOTE_ART_BYTES: u64 = 8 * 1024 * 1024;
/// Bounded on-disk remote artwork cache (XDG cache).
pub const MAX_REMOTE_CACHE_ENTRIES: usize = 64;
pub const MAX_REMOTE_CACHE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEDIA_ART_FAILURES: usize = 64;
const REMOTE_RETRY_DELAY: Duration = Duration::from_secs(10);
const REMOTE_CURL_MAX_TIME_SECS: u32 = 5;
const REMOTE_ART_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"];
static NEXT_REMOTE_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileSignature {
    len: u64,
    mtime_ns: u128,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ArtCacheKey {
    path: PathBuf,
    len: u64,
    mtime_ns: u128,
    max_dim: u32,
}

/// Best-effort parent-death signal so a remote fetch cannot outlive the shell.
#[cfg(target_os = "linux")]
fn apply_pdeathsig(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let parent_pid = std::process::id() as i32;
    // SAFETY: only async-signal-safe libc calls run in the forked child.
    unsafe {
        command.pre_exec(move || {
            extern "C" {
                fn prctl(option: i32, ...) -> i32;
                fn getppid() -> i32;
                fn _exit(code: i32) -> !;
            }
            if prctl(1, 15i32) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if getppid() != parent_pid {
                _exit(0);
            }
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn apply_pdeathsig(_command: &mut Command) {}

fn remote_art_url(art_url: &str) -> Option<&str> {
    if art_url.len() > MAX_MEDIA_ART_URL_LEN {
        return None;
    }
    let trimmed = art_url.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let rest = if trimmed
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
    {
        &trimmed[8..]
    } else if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
    {
        &trimmed[7..]
    } else {
        return None;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_ok = !host.is_empty()
        && !host.starts_with(':')
        && !host.contains('@')
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '[' | ']'));
    host_ok.then_some(trimmed)
}

/// Returns true for a well-formed `http://` or `https://` artwork URL.
pub fn is_remote_art_url(art_url: &str) -> bool {
    remote_art_url(art_url).is_some()
}

/// XDG cache directory for fetched remote covers
/// (`$XDG_CACHE_HOME/bwliss/art`, falling back to `~/.cache/bwliss/art`).
pub fn remote_art_cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return Some(path.join("bwliss").join("art"));
        }
    }
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home);
    path.is_absolute()
        .then(|| path.join(".cache").join("bwliss").join("art"))
}

fn remote_art_cache_stem(art_url: &str) -> Option<String> {
    let url = remote_art_url(art_url)?;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(format!("{hash:016x}"))
}

/// Detects the image container from magic bytes so cached remote covers get
/// the right extension regardless of URL hints (`.img`, query strings, etc.).
pub fn detect_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("jpg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("bmp");
    }
    if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(&bytes[8..12], b"avif" | b"avis" | b"heic" | b"mif1")
    {
        return Some("avif");
    }
    None
}

/// Finds an already-cached remote cover for `art_url`, rejecting symlinks,
/// empty files and files above [`MAX_REMOTE_ART_BYTES`].
pub fn find_cached_remote_art(cache_dir: &Path, art_url: &str) -> Option<PathBuf> {
    let stem = remote_art_cache_stem(art_url)?;
    for ext in REMOTE_ART_EXTENSIONS {
        let path = cache_dir.join(format!("{stem}.{ext}"));
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_symlink()
            && meta.is_file()
            && meta.len() > 0
            && meta.len() <= MAX_REMOTE_ART_BYTES
        {
            return Some(path);
        }
    }
    None
}

/// Writes validated remote artwork bytes into the XDG cache atomically with
/// an extension derived from magic bytes. Keeps the cache bounded.
pub fn cache_remote_art_bytes(cache_dir: &Path, art_url: &str, bytes: &[u8]) -> Option<PathBuf> {
    if !is_remote_art_url(art_url) || bytes.is_empty() || bytes.len() as u64 > MAX_REMOTE_ART_BYTES
    {
        return None;
    }
    let extension = detect_image_extension(bytes)?;
    let stem = remote_art_cache_stem(art_url)?;
    fs::create_dir_all(cache_dir).ok()?;
    let serial = NEXT_REMOTE_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = cache_dir.join(format!("{stem}.{}.{}.tmp", std::process::id(), serial));
    let final_path = cache_dir.join(format!("{stem}.{extension}"));
    if fs::write(&temp, bytes).is_err() {
        let _ = fs::remove_file(&temp);
        return None;
    }
    if fs::rename(&temp, &final_path).is_err() {
        let _ = fs::remove_file(&temp);
        return None;
    }
    for ext in REMOTE_ART_EXTENSIONS {
        if ext != extension {
            let _ = fs::remove_file(cache_dir.join(format!("{stem}.{ext}")));
        }
    }
    prune_remote_art_cache(cache_dir, MAX_REMOTE_CACHE_ENTRIES, MAX_REMOTE_CACHE_BYTES);
    Some(final_path)
}

/// Enforces the entry and byte bounds by deleting the oldest cache files.
/// Returns the number of files removed.
pub fn prune_remote_art_cache(cache_dir: &Path, max_entries: usize, max_bytes: u64) -> usize {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return 0;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        files.push((path, meta.len(), modified));
    }
    files.sort_by(|left, right| right.2.cmp(&left.2).then_with(|| left.0.cmp(&right.0)));
    let mut kept_entries = 0usize;
    let mut kept_bytes = 0u64;
    let mut removed = 0usize;
    for (path, len, _) in files {
        let fits = kept_entries < max_entries && kept_bytes.saturating_add(len) <= max_bytes;
        if fits {
            kept_entries += 1;
            kept_bytes = kept_bytes.saturating_add(len);
        } else if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[derive(Clone)]
struct RemoteRequest {
    url: String,
    cache_dir: PathBuf,
}

struct RemoteState {
    queue: VecDeque<RemoteRequest>,
    queued: HashSet<String>,
    failed_until: HashMap<String, Instant>,
}

struct RemoteShared {
    state: Mutex<RemoteState>,
    cond: Condvar,
    stop: AtomicBool,
}

impl RemoteShared {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, RemoteState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

struct RemoteFetcher {
    shared: Arc<RemoteShared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl RemoteFetcher {
    fn new() -> Self {
        Self {
            shared: Arc::new(RemoteShared {
                state: Mutex::new(RemoteState {
                    queue: VecDeque::new(),
                    queued: HashSet::new(),
                    failed_until: HashMap::new(),
                }),
                cond: Condvar::new(),
                stop: AtomicBool::new(false),
            }),
            thread: Mutex::new(None),
        }
    }

    fn request(&self, art_url: &str, cache_dir: &Path) {
        if self.shared.stop.load(Ordering::Acquire) {
            return;
        }
        {
            let mut state = self.shared.lock_state();
            let now = Instant::now();
            if let Some(until) = state.failed_until.get(art_url) {
                if now < *until {
                    return;
                }
                state.failed_until.remove(art_url);
            }
            if state.queued.contains(art_url) {
                return;
            }
            let stale: Vec<String> = state.queue.drain(..).map(|request| request.url).collect();
            for url in stale {
                state.queued.remove(&url);
            }
            state.queued.insert(art_url.to_owned());
            state.queue.push_back(RemoteRequest {
                url: art_url.to_owned(),
                cache_dir: cache_dir.to_path_buf(),
            });
        }
        let mut slot = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_none() {
            let shared = Arc::clone(&self.shared);
            match thread::Builder::new()
                .name("bwliss-remote-art".to_owned())
                .spawn(move || remote_worker(shared))
            {
                Ok(handle) => *slot = Some(handle),
                Err(_) => {
                    let mut state = self.shared.lock_state();
                    while let Some(request) = state.queue.pop_front() {
                        state.queued.remove(&request.url);
                    }
                    return;
                }
            }
        }
        drop(slot);
        self.shared.cond.notify_all();
    }
}

impl Drop for RemoteFetcher {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cond.notify_all();
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

fn remote_worker(shared: Arc<RemoteShared>) {
    loop {
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        let request = {
            let mut state = shared.lock_state();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(request) = state.queue.pop_front() {
                    break request;
                }
                state = shared
                    .cond
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        let result = fetch_remote_to_cache(&request.url, &request.cache_dir, &shared.stop);
        let mut state = shared.lock_state();
        state.queued.remove(&request.url);
        state.failed_until.remove(&request.url);
        if result.is_none() {
            if state.failed_until.len() >= 64 {
                state.failed_until.clear();
            }
            state
                .failed_until
                .insert(request.url.clone(), Instant::now() + REMOTE_RETRY_DELAY);
        }
    }
}

fn fetch_remote_to_cache(art_url: &str, cache_dir: &Path, stop: &AtomicBool) -> Option<PathBuf> {
    let url = remote_art_url(art_url)?;
    fs::create_dir_all(cache_dir).ok()?;
    prune_remote_art_cache(cache_dir, MAX_REMOTE_CACHE_ENTRIES, MAX_REMOTE_CACHE_BYTES);
    let stem = remote_art_cache_stem(art_url)?;
    let serial = NEXT_REMOTE_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = cache_dir.join(format!("{stem}.{}.{}.part", std::process::id(), serial));
    let Some(temp_str) = temp.to_str() else {
        return None;
    };
    let max_time = REMOTE_CURL_MAX_TIME_SECS.to_string();
    let max_size = MAX_REMOTE_ART_BYTES.to_string();
    let mut command = Command::new("curl");
    command
        .args([
            "-sfL",
            "--connect-timeout",
            "2",
            "--max-time",
            max_time.as_str(),
            "--max-filesize",
            max_size.as_str(),
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "-o",
            temp_str,
            "--",
            url,
        ])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_pdeathsig(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return None,
    };
    let status = loop {
        if stop.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&temp);
            return None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&temp);
                return None;
            }
        }
    };
    if !status.success() {
        let _ = fs::remove_file(&temp);
        return None;
    }
    let meta = match fs::symlink_metadata(&temp) {
        Ok(meta) if meta.is_file() && meta.len() > 0 && meta.len() <= MAX_REMOTE_ART_BYTES => meta,
        _ => {
            let _ = fs::remove_file(&temp);
            return None;
        }
    };
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    let read_ok = fs::File::open(&temp)
        .ok()
        .and_then(|file| {
            file.take(MAX_REMOTE_ART_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()
        })
        .is_some_and(|count| count as u64 == meta.len());
    if !read_ok || bytes.len() as u64 > MAX_REMOTE_ART_BYTES {
        let _ = fs::remove_file(&temp);
        return None;
    }
    let final_path = cache_remote_art_bytes(cache_dir, art_url, &bytes);
    let _ = fs::remove_file(&temp);
    final_path
}

/// Bounded, single-owner resolver/cache for local and cached remote artwork.
pub struct MediaArtResolver {
    max_dim: u32,
    entries: HashMap<ArtCacheKey, Arc<IconAsset>>,
    lru: VecDeque<ArtCacheKey>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
    /// Failure cache keyed by raw `art_url`. `None` means the URL/path was
    /// rejected or unparseable. `Some(signature)` means an existing regular
    /// file failed to read/decode; it is retried when its length or mtime
    /// changes. Missing files are not cached so late-written artwork resolves
    /// on a later poll.
    failures: HashMap<String, Option<FileSignature>>,
    remote_cache_dir: Option<PathBuf>,
    remote_fetcher: RemoteFetcher,
}

impl MediaArtResolver {
    /// Creates a resolver whose decoded assets fit within `max_dim x max_dim`
    /// (`max_dim` is clamped to `8..=512`). Defaults: 8 cached entries and a
    /// 32 MiB decoded-pixel budget.
    pub fn new(max_dim: u32) -> Self {
        Self {
            max_dim: max_dim.clamp(MIN_ICON_SIZE, MAX_ICON_SIZE),
            entries: HashMap::new(),
            lru: VecDeque::new(),
            bytes: 0,
            max_entries: MAX_MEDIA_ART_ENTRIES,
            max_bytes: MAX_MEDIA_ART_BYTES,
            failures: HashMap::new(),
            remote_cache_dir: remote_art_cache_dir(),
            remote_fetcher: RemoteFetcher::new(),
        }
    }

    pub fn max_dim(&self) -> u32 {
        self.max_dim
    }

    /// Directory used for fetched remote covers (defaults to XDG cache).
    pub fn remote_cache_dir(&self) -> Option<&Path> {
        self.remote_cache_dir.as_deref()
    }

    /// Overrides the remote cover cache directory (useful for tests/embedding).
    pub fn set_remote_cache_dir(&mut self, dir: Option<PathBuf>) {
        self.remote_cache_dir = dir;
    }

    /// Number of decoded artworks currently held in memory.
    pub fn cached_entries(&self) -> usize {
        self.entries.len()
    }

    pub fn memory_bytes(&self) -> usize {
        self.bytes
    }

    /// Clears the negative/failure cache so previously rejected or missing
    /// local paths are retried.
    pub fn clear_failures(&mut self) {
        self.failures.clear();
    }

    /// Clears cached assets and the failure cache.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.bytes = 0;
        self.failures.clear();
    }

    /// Resolves artwork for `art_url`, returning a cached `Arc` when the
    /// file's path, length and mtime are unchanged. Local files are read
    /// directly; remote `http(s)` covers are looked up in the bounded XDG
    /// cache and fetched asynchronously on a miss (returning `None` until the
    /// next poll sees them on disk). Missing/corrupt/unsafe inputs return `None`.
    pub fn resolve(&mut self, art_url: &str) -> Option<Arc<IconAsset>> {
        if is_remote_art_url(art_url) {
            return self.resolve_remote(art_url);
        }
        if art_url.is_empty() || art_url.len() > MAX_MEDIA_ART_URL_LEN {
            return None;
        }
        if let Some(failed_signature) = self.failures.get(art_url).copied() {
            match failed_signature {
                None => return None,
                Some(signature) => {
                    let path = parse_art_url(art_url)?;
                    match file_signature(&path) {
                        Some(current) if current == signature => return None,
                        _ => {
                            self.failures.remove(art_url);
                        }
                    }
                }
            }
        }

        let path = match parse_art_url(art_url) {
            Some(path) => path,
            None => {
                self.remember_failure(art_url, None);
                return None;
            }
        };
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => return None,
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            self.remember_failure(art_url, None);
            return None;
        }
        if meta.len() == 0 || meta.len() > MAX_MEDIA_ART_FILE_BYTES {
            let signature = signature_from_metadata(&meta);
            self.remember_failure(art_url, Some(signature));
            return None;
        }

        let signature = signature_from_metadata(&meta);
        let key = ArtCacheKey {
            path: path.clone(),
            len: meta.len(),
            mtime_ns: signature.mtime_ns,
            max_dim: self.max_dim,
        };
        if let Some(asset) = self.entries.get(&key).map(Arc::clone) {
            self.touch(&key);
            return Some(asset);
        }

        let bytes = match read_regular_bounded(&path, &meta) {
            Some(bytes) => bytes,
            None => {
                self.remember_failure(art_url, Some(signature));
                return None;
            }
        };
        let asset = match decode_raster_asset(&bytes, self.max_dim) {
            Ok(asset) => Arc::new(asset),
            Err(_) => {
                self.remember_failure(art_url, Some(signature));
                return None;
            }
        };

        self.failures.remove(art_url);
        self.remove_stale_path(&path);
        self.bytes = self.bytes.saturating_add(asset.pixels.len());
        self.entries.insert(key.clone(), Arc::clone(&asset));
        self.touch(&key);
        self.enforce_limits();
        Some(asset)
    }

    fn resolve_remote(&mut self, art_url: &str) -> Option<Arc<IconAsset>> {
        let Some(dir) = self.remote_cache_dir.clone() else {
            return None;
        };
        if let Some(path) = find_cached_remote_art(&dir, art_url) {
            if let Some(asset) = self.resolve_cached_file(art_url, &path) {
                return Some(asset);
            }
            // A corrupt cached file is discarded; the worker may refetch it
            // after the retry delay instead of silently poisoning the cache.
            let _ = fs::remove_file(&path);
        }
        self.remote_fetcher.request(art_url, &dir);
        None
    }

    fn resolve_cached_file(&mut self, art_url: &str, path: &Path) -> Option<Arc<IconAsset>> {
        let meta = fs::symlink_metadata(path).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return None;
        }
        if meta.len() == 0 || meta.len() > MAX_REMOTE_ART_BYTES {
            return None;
        }
        let signature = signature_from_metadata(&meta);
        let key = ArtCacheKey {
            path: path.to_path_buf(),
            len: meta.len(),
            mtime_ns: signature.mtime_ns,
            max_dim: self.max_dim,
        };
        if let Some(asset) = self.entries.get(&key).map(Arc::clone) {
            self.touch(&key);
            return Some(asset);
        }
        let bytes = read_regular_bounded(path, &meta)?;
        let asset = decode_raster_asset(&bytes, self.max_dim).ok()?;
        let asset = Arc::new(asset);
        self.failures.remove(art_url);
        self.remove_stale_path(path);
        self.bytes = self.bytes.saturating_add(asset.pixels.len());
        self.entries.insert(key.clone(), Arc::clone(&asset));
        self.touch(&key);
        self.enforce_limits();
        Some(asset)
    }

    fn remove_stale_path(&mut self, path: &Path) {
        let stale: Vec<ArtCacheKey> = self
            .entries
            .keys()
            .filter(|key| key.path == path && key.max_dim == self.max_dim)
            .cloned()
            .collect();
        for key in stale {
            if let Some(asset) = self.entries.remove(&key) {
                self.bytes = self.bytes.saturating_sub(asset.pixels.len());
                self.lru.retain(|candidate| candidate != &key);
            }
        }
    }

    fn touch(&mut self, key: &ArtCacheKey) {
        if self.lru.back() == Some(key) {
            return;
        }
        self.lru.retain(|candidate| candidate != key);
        self.lru.push_back(key.clone());
    }

    fn remember_failure(&mut self, art_url: &str, signature: Option<FileSignature>) {
        if self.failures.len() >= MAX_MEDIA_ART_FAILURES && !self.failures.contains_key(art_url) {
            self.failures.clear();
        }
        self.failures.insert(art_url.to_owned(), signature);
    }

    fn enforce_limits(&mut self) {
        while self.entries.len() > self.max_entries || self.bytes > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some(asset) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(asset.pixels.len());
            }
        }
    }
}

/// Parses a local artwork reference into an absolute filesystem path.
///
/// Accepted: absolute paths (`/tmp/art.jpg`), `file:///...` and
/// `file://localhost/...`, with UTF-8 percent escapes decoded (`%20` -> space,
/// `%C3%A9` -> `é`). Rejected: remote schemes (`http`, `https`, `data`, other
/// `file://host/...`), relative paths, malformed percent escapes, NUL/control
/// characters and `..` path components.
pub fn parse_art_url(art_url: &str) -> Option<PathBuf> {
    if art_url.len() > MAX_MEDIA_ART_URL_LEN {
        return None;
    }
    let trimmed = art_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }

    let raw_path: String = if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        let rest = &trimmed[7..];
        if let Some(path) = rest.strip_prefix('/') {
            format!("/{path}")
        } else {
            let (host, path) = rest.split_once('/')?;
            if !host.eq_ignore_ascii_case("localhost") {
                return None;
            }
            format!("/{path}")
        }
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        return None;
    };

    if raw_path.starts_with("//") {
        return None;
    }
    let decoded = percent_decode(&raw_path)?;
    if decoded.contains('\0') {
        return None;
    }
    let path = PathBuf::from(decoded);
    if !path.is_absolute() {
        return None;
    }
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::RootDir)) {
        return None;
    }
    let mut normal_count = 0usize;
    for component in components {
        match component {
            Component::Normal(_) => normal_count += 1,
            Component::CurDir => {}
            _ => return None,
        }
    }
    (normal_count > 0).then_some(path)
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let high = hex_value(bytes[index + 1])?;
            let low = hex_value(bytes[index + 2])?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn signature_from_metadata(meta: &fs::Metadata) -> FileSignature {
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    FileSignature {
        len: meta.len(),
        mtime_ns,
    }
}

fn file_signature(path: &Path) -> Option<FileSignature> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    Some(signature_from_metadata(&meta))
}

fn read_regular_bounded(path: &Path, expected: &fs::Metadata) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let opened = file.metadata().ok()?;
    if !opened.is_file()
        || opened.len() != expected.len()
        || opened.len() == 0
        || opened.len() > MAX_MEDIA_ART_FILE_BYTES
    {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened.dev() != expected.dev() || opened.ino() != expected.ino() {
            return None;
        }
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    let mut limited = file.take(MAX_MEDIA_ART_FILE_BYTES.saturating_add(1));
    limited.read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != opened.len() || bytes.len() as u64 > MAX_MEDIA_ART_FILE_BYTES {
        return None;
    }
    Some(bytes)
}

/// Picks a seed colour from album artwork.
///
/// Colour must earn its place: a pixel only counts as chromatic when its
/// channel spread is wide enough to survive JPEG chroma noise around edges
/// (anti-aliased black text on white rings green/yellow at low chroma), and
/// a hue family only wins when it covers a real share of the cover with a
/// solid average chroma. Covers that fail both tests (black-and-white
/// photography, cream paper, small tinted artefacts) get an exact grey seed
/// at the cover's mean luminance, which `media_palette` turns into a fully
/// neutral scheme instead of inventing a hue. Returns None only for blank
/// or fully transparent art.
pub fn accent_from_asset(asset: &IconAsset) -> Option<[u8; 3]> {
    // A pixel is chromatic only past this RGB channel spread (of 255).
    // JPEG ringing on monochrome art sits below ~0.12; muted real colours
    // (dusty blue, pastel) sit above ~0.15.
    const MIN_CHROMA: f32 = 0.14;
    const MIN_BUCKET_CHROMA: f32 = 0.16;
    const MIN_BUCKET_SHARE: f32 = 0.05;
    const FALLBACK_SHARE: f32 = 0.015;

    let width = asset.width as usize;
    let height = asset.height as usize;
    if width == 0 || height == 0 || asset.pixels.len() < width * height * 4 {
        return None;
    }
    let step = (width.max(height) / 64).max(1);
    // 24 hue buckets (15 degrees each): count, summed rgb, chroma, lightness.
    let mut buckets = [[0.0f32; 6]; 24];
    let mut total = 0.0f32;
    let mut neutral_count = 0.0f32;
    let mut neutral_luma = 0.0f32;
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let index = (y * width + x) * 4;
            let alpha = asset.pixels[index + 3];
            if alpha >= 48 {
                let inv = 255.0 / f32::from(alpha);
                let r = (f32::from(asset.pixels[index]) * inv).clamp(0.0, 255.0);
                let g = (f32::from(asset.pixels[index + 1]) * inv).clamp(0.0, 255.0);
                let b = (f32::from(asset.pixels[index + 2]) * inv).clamp(0.0, 255.0);
                let rgb = [
                    r.round().clamp(0.0, 255.0) as u8,
                    g.round().clamp(0.0, 255.0) as u8,
                    b.round().clamp(0.0, 255.0) as u8,
                ];
                let chroma = (f32::from(*rgb.iter().max().unwrap())
                    - f32::from(*rgb.iter().min().unwrap()))
                    / 255.0;
                let (hue, sat, lightness) = hsl_of(rgb);
                total += 1.0;
                if chroma < MIN_CHROMA || sat < 0.12 || !(0.06..=0.94).contains(&lightness) {
                    neutral_count += 1.0;
                    neutral_luma += 0.2126 * r + 0.7152 * g + 0.0722 * b;
                } else if let Some(hue) = hue {
                    let bucket = &mut buckets[(hue * 24.0) as usize % 24];
                    bucket[0] += 1.0;
                    bucket[1] += r;
                    bucket[2] += g;
                    bucket[3] += b;
                    bucket[4] += chroma;
                    bucket[5] += lightness;
                }
            }
            x += step;
        }
        y += step;
    }
    if total <= 0.0 {
        return None;
    }
    let score = |bucket: &[f32; 6]| -> Option<([u8; 3], f32, f32)> {
        let count = bucket[0];
        if count <= 0.0 {
            return None;
        }
        let mean_chroma = bucket[4] / count;
        let mean_lightness = bucket[5] / count;
        let share = count / total;
        let light_weight = (-((mean_lightness - 0.55) / 0.35).powi(2)).exp();
        let score = share.sqrt() * (mean_chroma * 2.5).min(1.0) * light_weight;
        let rgb = [
            (bucket[1] / count).round().clamp(0.0, 255.0) as u8,
            (bucket[2] / count).round().clamp(0.0, 255.0) as u8,
            (bucket[3] / count).round().clamp(0.0, 255.0) as u8,
        ];
        Some((rgb, score, mean_chroma))
    };
    // First pass: hue families with real coverage. Second pass (collage
    // covers where every hue is small): the strongest bucket past a lower
    // share floor, still requiring solid chroma.
    for min_share in [MIN_BUCKET_SHARE, FALLBACK_SHARE] {
        let mut best: Option<([u8; 3], f32)> = None;
        for bucket in &buckets {
            let Some((rgb, bucket_score, mean_chroma)) = score(bucket) else {
                continue;
            };
            if mean_chroma < MIN_BUCKET_CHROMA || bucket[0] / total < min_share {
                continue;
            }
            if best.is_none_or(|(_, current)| bucket_score > current) {
                best = Some((rgb, bucket_score));
            }
        }
        if let Some((rgb, _)) = best {
            return Some(rgb);
        }
    }
    // Monochrome cover: exact grey at the mean luminance of the neutral
    // pixels (or of the whole cover when nothing classified neutral).
    let (count, luma) = if neutral_count > 0.0 {
        (neutral_count, neutral_luma)
    } else {
        let mut sum = 0.0f32;
        for bucket in &buckets {
            sum += 0.2126 * bucket[1] + 0.7152 * bucket[2] + 0.0722 * bucket[3];
        }
        (total, sum)
    };
    if count <= 0.0 {
        return None;
    }
    let grey = (luma / count).round().clamp(0.0, 255.0) as u8;
    Some([grey, grey, grey])
}

fn mix_rgb(base: Rgb, tint: Rgb, amount: f32) -> Rgb {
    let t = amount.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        channel(base[0], tint[0]),
        channel(base[1], tint[1]),
        channel(base[2], tint[2]),
    ]
}

/// Auto-detects the most fitting `matugen` Material 3 scheme from a cover's
/// seed colour saturation and chroma. Never selects `scheme-expressive` from
/// saturation alone because M3 Expressive intentionally rotates the primary
/// hue away from the seed (e.g. orange → purple, blue → green); call
/// [`detect_matugen_scheme_for_asset`] when the cover pixels are available.
pub fn detect_matugen_scheme(seed: [u8; 3]) -> &'static str {
    let (_hue, sat, _) = hsl_of(seed);
    let chroma =
        (f32::from(*seed.iter().max().unwrap()) - f32::from(*seed.iter().min().unwrap())) / 255.0;
    if sat < 0.14 || chroma < 0.14 {
        "scheme-monochrome"
    } else if sat < 0.28 || chroma < 0.24 {
        "scheme-neutral"
    } else {
        "scheme-content"
    }
}

/// Measures how many distinct chromatic hue bands (out of 12, each 30° wide)
/// carry meaningful coverage in the cover image. Monochromatic and duotone
/// covers score 1–3; vibrant multi-color collages/rainbows score 5+.
pub fn distinct_hue_bands_from_asset(asset: &IconAsset) -> usize {
    let w = asset.width as usize;
    let h = asset.height as usize;
    if w == 0 || h == 0 {
        return 0;
    }
    let step = ((w.max(h) as f32 / 64.0).ceil() as usize).max(1);
    let mut band_counts = [0.0f32; 12];
    let mut band_chroma = [0.0f32; 12];
    let mut total = 0.0f32;
    let mut y = 0usize;
    while y < h {
        let mut x = 0usize;
        while x < w {
            let idx = (y * w + x) * 4;
            let alpha = asset.pixels[idx + 3];
            if alpha >= 48 {
                let inv = 255.0 / f32::from(alpha);
                let r = (f32::from(asset.pixels[idx]) * inv).clamp(0.0, 255.0);
                let g = (f32::from(asset.pixels[idx + 1]) * inv).clamp(0.0, 255.0);
                let b = (f32::from(asset.pixels[idx + 2]) * inv).clamp(0.0, 255.0);
                let rgb = [r.round() as u8, g.round() as u8, b.round() as u8];
                let chroma = (f32::from(*rgb.iter().max().unwrap())
                    - f32::from(*rgb.iter().min().unwrap()))
                    / 255.0;
                let (hue, sat, lightness) = hsl_of(rgb);
                total += 1.0;
                if chroma >= 0.16 && sat >= 0.22 && (0.08..=0.92).contains(&lightness) {
                    if let Some(hue) = hue {
                        let band = ((hue * 12.0) as usize) % 12;
                        band_counts[band] += 1.0;
                        band_chroma[band] += chroma;
                    }
                }
            }
            x += step;
        }
        y += step;
    }
    if total <= 0.0 {
        return 0;
    }
    (0..12)
        .filter(|&i| {
            band_counts[i] / total >= 0.035 && (band_chroma[i] / band_counts[i].max(1.0)) >= 0.22
        })
        .count()
}

/// Picks the `matugen` scheme using both seed chroma and actual hue variety
/// across the cover image. `scheme-expressive` is reserved strictly for covers
/// with a genuinely wide variety of distinct hues (`>= 5` of 12 hue bands),
/// keeping single-hue/duotone covers faithful to their real color.
pub fn detect_matugen_scheme_for_asset(seed: [u8; 3], asset: Option<&IconAsset>) -> &'static str {
    let base = detect_matugen_scheme(seed);
    if base != "scheme-content" {
        return base;
    }
    if let Some(asset) = asset {
        let hue_bands = distinct_hue_bands_from_asset(asset);
        if hue_bands >= 5 {
            return "scheme-expressive";
        }
    }
    "scheme-content"
}

fn parse_hex_rgb(hex: &str) -> Option<Rgb> {
    let h = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

fn matugen_palette_cached(
    base: &ThemePalette,
    seed: [u8; 3],
    scheme: &'static str,
) -> Option<ThemePalette> {
    static CACHE: OnceLock<Mutex<HashMap<(Rgb, &'static str, bool), Option<ThemePalette>>>> =
        OnceLock::new();
    let is_light = base.is_light();
    let key = (seed, scheme, is_light);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return *hit;
        }
    }
    let hex = format!("#{:02x}{:02x}{:02x}", seed[0], seed[1], seed[2]);
    let mode = if is_light { "light" } else { "dark" };
    let output = Command::new("matugen")
        .args([
            "color",
            "hex",
            &hex,
            "-t",
            scheme,
            "-m",
            mode,
            "-j",
            "hex",
            "--dry-run",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok();
    let parsed = output.and_then(|out| {
        if !out.status.success() {
            return None;
        }
        let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let colors = val.get("colors")?;
        let role = |name: &str, fallback: Rgb| -> Rgb {
            colors
                .get(name)
                .and_then(|r| r.get(mode).or_else(|| r.get("default")))
                .and_then(|c| c.get("color"))
                .and_then(serde_json::Value::as_str)
                .and_then(parse_hex_rgb)
                .unwrap_or(fallback)
        };
        let mut p = *base;
        p.source_color = seed;
        p.primary = role("primary", p.primary);
        p.on_primary = role("on_primary", p.on_primary);
        p.primary_container = role("primary_container", p.primary_container);
        p.on_primary_container = role("on_primary_container", p.on_primary_container);
        p.inverse_primary = role("inverse_primary", p.inverse_primary);
        p.secondary = role("secondary", p.secondary);
        p.on_secondary = role("on_secondary", p.on_secondary);
        p.secondary_container = role("secondary_container", p.secondary_container);
        p.on_secondary_container = role("on_secondary_container", p.on_secondary_container);
        p.tertiary = role("tertiary", p.tertiary);
        p.on_tertiary = role("on_tertiary", p.on_tertiary);
        p.tertiary_container = role("tertiary_container", p.tertiary_container);
        p.on_tertiary_container = role("on_tertiary_container", p.on_tertiary_container);
        p.surface_tint = role("surface_tint", p.primary);
        p.surface = role("surface", p.surface);
        p.surface_dim = role("surface_dim", p.surface_dim);
        p.surface_bright = role("surface_bright", p.surface_bright);
        p.surface_container_lowest = role("surface_container_lowest", p.surface_container_lowest);
        p.surface_container_low = role("surface_container_low", p.surface_container_low);
        p.surface_container = role("surface_container", p.surface_container);
        p.surface_container_high = role("surface_container_high", p.surface_container_high);
        p.surface_container_highest =
            role("surface_container_highest", p.surface_container_highest);
        p.on_surface = role("on_surface", p.on_surface);
        p.on_surface_variant = role("on_surface_variant", p.on_surface_variant);
        p.outline = role("outline", p.outline);
        p.outline_variant = role("outline_variant", p.outline_variant);
        Some(p)
    });
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(key, parsed);
    }
    parsed
}

/// Builds a full Material palette around a cover-derived seed using `matugen`
/// (with an auto-detected scheme type), falling back to the built-in HSL tonal
/// generator if `matugen` is unavailable.
pub fn media_palette(base: &ThemePalette, seed: [u8; 3]) -> ThemePalette {
    media_palette_for_asset(base, seed, None)
}

/// Like [`media_palette`], also inspects `asset` hue diversity so
/// `scheme-expressive` is only chosen for genuinely multi-color covers.
pub fn media_palette_for_asset(
    base: &ThemePalette,
    seed: [u8; 3],
    asset: Option<&IconAsset>,
) -> ThemePalette {
    let scheme = detect_matugen_scheme_for_asset(seed, asset);
    if let Some(matugen) = matugen_palette_cached(base, seed, scheme) {
        return matugen;
    }
    let is_light = base.is_light();
    let (hue, sat, _) = hsl_of(seed);
    // A near-achromatic seed stays neutral: never amplify a faint tint
    // (scanner warmth, JPEG residue) into a full-strength hue. HSL
    // saturation alone is not enough here (it inflates near white), so
    // require a real channel spread as well.
    let seed_chroma =
        (f32::from(*seed.iter().max().unwrap()) - f32::from(*seed.iter().min().unwrap())) / 255.0;
    let vivid = match hue {
        Some(hue) if sat >= 0.14 && seed_chroma >= 0.14 => {
            rgb_of_hsl(hue, (sat * 1.35).clamp(0.28, 1.0), 0.5)
        }
        _ => {
            let grey = (0.2126 * f32::from(seed[0])
                + 0.7152 * f32::from(seed[1])
                + 0.0722 * f32::from(seed[2]))
            .round()
            .clamp(0.0, 255.0) as u8;
            [grey, grey, grey]
        }
    };
    let primary_tone = if is_light { 40.0 } else { 80.0 };
    let container_tone = if is_light { 90.0 } else { 30.0 };
    let on_container_tone = if is_light { 10.0 } else { 90.0 };
    let on_primary_tone = if is_light { 100.0 } else { 20.0 };
    let secondary_seed = lucid_with_hue(vivid, -20.0);
    let tertiary_seed = lucid_with_hue(vivid, 14.0);
    let mut palette = *base;
    palette.source_color = seed;
    palette.primary = lucid_at_tone(vivid, primary_tone);
    palette.on_primary = lucid_at_tone(vivid, on_primary_tone);
    palette.primary_container = lucid_at_tone(vivid, container_tone);
    palette.on_primary_container = lucid_at_tone(vivid, on_container_tone);
    palette.inverse_primary = lucid_at_tone(vivid, if is_light { 80.0 } else { 40.0 });
    palette.secondary = lucid_container_fill(secondary_seed, lucid_tone_of(base.secondary), 0.24);
    palette.on_secondary = lucid_at_tone(secondary_seed, on_primary_tone);
    palette.secondary_container =
        lucid_container_fill(secondary_seed, if is_light { 90.0 } else { 30.0 }, 0.24);
    palette.on_secondary_container = lucid_at_tone(secondary_seed, on_container_tone);
    palette.tertiary =
        lucid_container_fill(tertiary_seed, if is_light { 42.0 } else { 80.0 }, 0.24);
    palette.on_tertiary = lucid_at_tone(tertiary_seed, on_primary_tone);
    palette.tertiary_container =
        lucid_container_fill(tertiary_seed, if is_light { 90.0 } else { 30.0 }, 0.24);
    palette.on_tertiary_container = lucid_at_tone(tertiary_seed, on_container_tone);
    palette.surface_tint = palette.primary;
    let surface_tint_amount = if hue.is_some() && sat >= 0.14 && seed_chroma >= 0.14 {
        0.14
    } else {
        0.0
    };
    let tint_role = |role: Rgb| -> Rgb {
        let toned = lucid_container_fill(vivid, lucid_tone_of(role), 0.08);
        mix_rgb(role, toned, surface_tint_amount)
    };
    palette.surface = tint_role(base.surface);
    palette.surface_dim = tint_role(base.surface_dim);
    palette.surface_bright = tint_role(base.surface_bright);
    palette.surface_container_lowest = tint_role(base.surface_container_lowest);
    palette.surface_container_low = tint_role(base.surface_container_low);
    palette.surface_container = tint_role(base.surface_container);
    palette.surface_container_high = tint_role(base.surface_container_high);
    palette.surface_container_highest = tint_role(base.surface_container_highest);
    palette.outline = mix_rgb(
        base.outline,
        lucid_container_fill(vivid, lucid_tone_of(base.outline), 0.14),
        0.5,
    );
    palette.outline_variant = mix_rgb(
        base.outline_variant,
        lucid_container_fill(vivid, lucid_tone_of(base.outline_variant), 0.14),
        0.5,
    );
    palette
}

/// Per-role colour wash between two palettes for track-change transitions:
/// every role (accents, containers, surfaces, outlines) travels together
/// so the whole dialog shifts hue smoothly instead of snapping.
pub fn lerp_media_palettes(a: &ThemePalette, b: &ThemePalette, t: f32) -> ThemePalette {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: Rgb, y: Rgb| -> Rgb {
        [
            (f32::from(x[0]) + (f32::from(y[0]) - f32::from(x[0])) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            (f32::from(x[1]) + (f32::from(y[1]) - f32::from(x[1])) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            (f32::from(x[2]) + (f32::from(y[2]) - f32::from(x[2])) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
        ]
    };
    ThemePalette {
        source_color: mix(a.source_color, b.source_color),
        primary: mix(a.primary, b.primary),
        on_primary: mix(a.on_primary, b.on_primary),
        primary_container: mix(a.primary_container, b.primary_container),
        on_primary_container: mix(a.on_primary_container, b.on_primary_container),
        inverse_primary: mix(a.inverse_primary, b.inverse_primary),
        secondary: mix(a.secondary, b.secondary),
        on_secondary: mix(a.on_secondary, b.on_secondary),
        secondary_container: mix(a.secondary_container, b.secondary_container),
        on_secondary_container: mix(a.on_secondary_container, b.on_secondary_container),
        tertiary: mix(a.tertiary, b.tertiary),
        on_tertiary: mix(a.on_tertiary, b.on_tertiary),
        tertiary_container: mix(a.tertiary_container, b.tertiary_container),
        on_tertiary_container: mix(a.on_tertiary_container, b.on_tertiary_container),
        error: mix(a.error, b.error),
        on_error: mix(a.on_error, b.on_error),
        error_container: mix(a.error_container, b.error_container),
        on_error_container: mix(a.on_error_container, b.on_error_container),
        surface: mix(a.surface, b.surface),
        on_surface: mix(a.on_surface, b.on_surface),
        surface_variant: mix(a.surface_variant, b.surface_variant),
        on_surface_variant: mix(a.on_surface_variant, b.on_surface_variant),
        surface_dim: mix(a.surface_dim, b.surface_dim),
        surface_bright: mix(a.surface_bright, b.surface_bright),
        surface_tint: mix(a.surface_tint, b.surface_tint),
        surface_container_lowest: mix(a.surface_container_lowest, b.surface_container_lowest),
        surface_container_low: mix(a.surface_container_low, b.surface_container_low),
        surface_container: mix(a.surface_container, b.surface_container),
        surface_container_high: mix(a.surface_container_high, b.surface_container_high),
        surface_container_highest: mix(a.surface_container_highest, b.surface_container_highest),
        outline: mix(a.outline, b.outline),
        outline_variant: mix(a.outline_variant, b.outline_variant),
        inverse_surface: mix(a.inverse_surface, b.inverse_surface),
        inverse_on_surface: mix(a.inverse_on_surface, b.inverse_on_surface),
        shadow: mix(a.shadow, b.shadow),
        scrim: mix(a.scrim, b.scrim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "bwliss-media-art-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.path.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
            writer.finish().unwrap();
        }
        out
    }

    fn solid_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&color);
        }
        encode_png(width, height, &pixels)
    }

    fn solid_jpeg(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        let pixels = rgb.repeat((width * height) as usize);
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
        encoder
            .encode(&pixels, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    fn percent_encode_path(path: &Path) -> String {
        let text = path.to_str().unwrap();
        let mut out = String::new();
        for byte in text.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                    out.push(byte as char)
                }
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    }

    fn pixel(asset: &IconAsset, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * asset.width + x) * 4) as usize;
        [
            asset.pixels[index],
            asset.pixels[index + 1],
            asset.pixels[index + 2],
            asset.pixels[index + 3],
        ]
    }

    #[test]
    fn resolves_png_jpeg_percent_encoded_and_localhost_uris() {
        let dir = TempDir::new("decode");
        let png_path = dir.write("café art.png", &solid_png(16, 8, [200, 100, 50, 128]));
        let png_url = format!("file://{}", percent_encode_path(&png_path));
        let jpeg_path = dir.write("cover image.jpg", &solid_jpeg(16, 8, [220, 40, 40]));

        let mut resolver = MediaArtResolver::new(8);
        let png = resolver.resolve(&png_url).unwrap();
        assert_eq!((png.width, png.height), (8, 4));
        assert_eq!(png.pixels.len(), 8 * 4 * 4);
        assert_eq!(pixel(&png, 4, 2), [100, 50, 25, 128]);
        assert!(png.key.path.to_string_lossy().starts_with("media:"));
        assert_eq!(png.key.mtime_ns, 0);

        let localhost_url = format!("file://localhost{}", percent_encode_path(&jpeg_path));
        let jpeg = resolver.resolve(&localhost_url).unwrap();
        assert_eq!((jpeg.width, jpeg.height), (8, 4));
        assert_eq!(jpeg.pixels.len(), 8 * 4 * 4);
        let sample = pixel(&jpeg, 4, 2);
        assert!(sample[0] > 160, "pixel {sample:?}");
        assert_eq!(sample[3], 255);

        // Plain absolute paths are accepted as well.
        let plain = resolver.resolve(jpeg_path.to_str().unwrap()).unwrap();
        assert!(Arc::ptr_eq(&jpeg, &plain));
    }

    #[test]
    fn cache_hits_are_shared_and_mtime_or_length_changes_invalidate() {
        let dir = TempDir::new("cache");
        let path = dir.write("art.png", &solid_png(8, 8, [10, 20, 30, 255]));
        let url = format!("file://{}", percent_encode_path(&path));
        let mut resolver = MediaArtResolver::new(8);
        let first = resolver.resolve(&url).unwrap();
        let second = resolver.resolve(&url).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(resolver.cached_entries(), 1);
        assert_eq!(resolver.memory_bytes(), first.pixels.len());

        fs::write(&path, solid_png(8, 8, [200, 30, 40, 255])).unwrap();
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(2))
            .unwrap();
        drop(file);
        let changed = resolver.resolve(&url).unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(pixel(&changed, 0, 0), [200, 30, 40, 255]);
        assert_eq!(resolver.cached_entries(), 1);
        assert_eq!(resolver.memory_bytes(), changed.pixels.len());
    }

    #[test]
    fn rejects_remote_relative_traversal_corrupt_missing_symlink_and_directories() {
        let dir = TempDir::new("reject");
        let valid = dir.write("valid.png", &solid_png(4, 4, [1, 2, 3, 255]));
        let corrupt_path = dir.write("corrupt.jpg", b"not a jpeg");
        let directory_url = format!("file://{}", percent_encode_path(&dir.path));
        let missing_url = format!(
            "file://{}",
            percent_encode_path(&dir.path.join("missing.png"))
        );
        let traversal = format!(
            "file://{}/../{}",
            percent_encode_path(&dir.path),
            dir.path.file_name().unwrap().to_string_lossy()
        );
        let link_path = dir.path.join("link.png");
        symlink(&valid, &link_path).unwrap();

        let mut resolver = MediaArtResolver::new(16);
        for rejected in [
            "",
            "http://example.com/art.jpg",
            "https://example.com/art.jpg",
            "data:image/png;base64,AAAA",
            "file://example.com/art.png",
            "file:relative.png",
            "relative/art.png",
            "~/art.png",
            "/tmp/%ZZ",
            "/tmp/%",
            "/tmp/art\0.png",
            "/tmp/art\n.png",
            traversal.as_str(),
            directory_url.as_str(),
            missing_url.as_str(),
        ] {
            assert!(
                resolver.resolve(rejected).is_none(),
                "accepted unsafe URL {rejected:?}"
            );
        }

        let corrupt_url = format!("file://{}", percent_encode_path(&corrupt_path));
        assert!(resolver.resolve(&corrupt_url).is_none());
        assert!(resolver.resolve(&corrupt_url).is_none());
        let link_url = format!("file://{}", percent_encode_path(&link_path));
        assert!(resolver.resolve(&link_url).is_none());

        // A corrupt regular file is retried when its mtime/length changes.
        fs::write(&corrupt_path, solid_png(4, 4, [5, 6, 7, 255])).unwrap();
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&corrupt_path)
            .unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(2))
            .unwrap();
        drop(file);
        let repaired = resolver.resolve(&corrupt_url).unwrap();
        assert_eq!(pixel(&repaired, 0, 0), [5, 6, 7, 255]);

        let late_path = dir.path.join("late.png");
        let late_url = format!("file://{}", percent_encode_path(&late_path));
        assert!(resolver.resolve(&late_url).is_none());
        fs::write(&late_path, solid_png(4, 4, [9, 8, 7, 255])).unwrap();
        let late = resolver
            .resolve(&late_url)
            .expect("late local cover resolves once written");
        assert_eq!(pixel(&late, 0, 0), [9, 8, 7, 255]);

        // Oversized regular files are rejected by metadata before any read.
        let huge_path = dir.path.join("huge.png");
        let huge = File::create(&huge_path).unwrap();
        huge.set_len(MAX_MEDIA_ART_FILE_BYTES + 1).unwrap();
        drop(huge);
        let huge_url = format!("file://{}", percent_encode_path(&huge_path));
        assert!(resolver.resolve(&huge_url).is_none());
    }

    #[test]
    fn lru_and_byte_limits_evict_oldest_assets() {
        let dir = TempDir::new("lru");
        let mut urls = Vec::new();
        let mut paths = Vec::new();
        for (index, color) in [
            [10, 0, 0, 255],
            [0, 20, 0, 255],
            [0, 0, 30, 255],
            [40, 40, 40, 255],
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.write(&format!("art{index}.png"), &solid_png(8, 8, color));
            urls.push(format!("file://{}", percent_encode_path(&path)));
            paths.push(path);
        }

        let mut resolver = MediaArtResolver::new(8);
        resolver.max_entries = 2;
        let a = resolver.resolve(&urls[0]).unwrap();
        let b = resolver.resolve(&urls[1]).unwrap();
        assert_eq!(resolver.cached_entries(), 2);
        assert_eq!(resolver.memory_bytes(), a.pixels.len() + b.pixels.len());

        let a_again = resolver.resolve(&urls[0]).unwrap();
        assert!(Arc::ptr_eq(&a, &a_again));
        let c = resolver.resolve(&urls[2]).unwrap();
        assert_eq!(resolver.cached_entries(), 2);
        let a_after = resolver.resolve(&urls[0]).unwrap();
        assert!(Arc::ptr_eq(&a, &a_after));
        let c_after = resolver.resolve(&urls[2]).unwrap();
        assert!(Arc::ptr_eq(&c, &c_after));
        let b_reloaded = resolver.resolve(&urls[1]).unwrap();
        assert!(!Arc::ptr_eq(&b, &b_reloaded));
        assert_eq!(resolver.cached_entries(), 2);
        assert_eq!(resolver.memory_bytes(), 2 * a.pixels.len());

        let mut byte_limited = MediaArtResolver::new(8);
        byte_limited.max_bytes = a.pixels.len() + a.pixels.len() / 2;
        let d = byte_limited.resolve(&urls[3]).unwrap();
        let a_in_limited = byte_limited.resolve(&urls[0]).unwrap();
        assert_eq!(byte_limited.cached_entries(), 1);
        assert_eq!(byte_limited.memory_bytes(), a_in_limited.pixels.len());
        let a_after_evict = byte_limited.resolve(&urls[0]).unwrap();
        assert!(Arc::ptr_eq(&a_in_limited, &a_after_evict));
        assert!(!Arc::ptr_eq(&d, &byte_limited.resolve(&urls[3]).unwrap()));
        assert!(paths.len() == urls.len());
    }

    #[test]
    fn default_cache_is_bounded_to_eight_entries() {
        let dir = TempDir::new("default-bound");
        let mut resolver = MediaArtResolver::new(100_000);
        assert_eq!(resolver.max_dim(), MAX_ICON_SIZE);
        assert_eq!(MediaArtResolver::new(1).max_dim(), MIN_ICON_SIZE);
        for index in 0..10u8 {
            let path = dir.write(
                &format!("art{index}.png"),
                &solid_png(4, 4, [index, 0, 0, 255]),
            );
            let url = format!("file://{}", percent_encode_path(&path));
            assert!(resolver.resolve(&url).is_some());
            assert!(resolver.cached_entries() <= MAX_MEDIA_ART_ENTRIES);
        }
        assert_eq!(resolver.cached_entries(), MAX_MEDIA_ART_ENTRIES);
        assert_eq!(MAX_MEDIA_ART_ENTRIES, 8);
        assert_eq!(MAX_MEDIA_ART_BYTES, 32 * 1024 * 1024);
        resolver.clear();
        assert_eq!(resolver.cached_entries(), 0);
        assert_eq!(resolver.memory_bytes(), 0);
    }

    #[test]
    fn remote_extension_detection_and_bounded_cache() {
        let png = solid_png(4, 4, [1, 2, 3, 255]);
        let jpeg = solid_jpeg(4, 4, [200, 10, 10]);
        assert_eq!(detect_image_extension(&png), Some("png"));
        assert_eq!(detect_image_extension(&jpeg), Some("jpg"));
        assert_eq!(detect_image_extension(b"GIF89a...."), Some("gif"));
        assert_eq!(
            detect_image_extension(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("webp")
        );
        assert_eq!(detect_image_extension(b"BM......"), Some("bmp"));
        assert_eq!(detect_image_extension(b"not an image"), None);

        let dir = TempDir::new("remote-cache");
        let cache = dir.path.join("art");
        let url = "https://example.invalid/cover?size=large";
        assert!(is_remote_art_url(url));
        assert!(!is_remote_art_url("file:///tmp/a.png"));
        assert!(!is_remote_art_url("https://"));
        assert!(!is_remote_art_url("http://bad host/a.jpg"));

        let path = cache_remote_art_bytes(&cache, url, &png).expect("cache png");
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
        assert_eq!(
            find_cached_remote_art(&cache, url).as_deref(),
            Some(path.as_path())
        );
        assert!(cache_remote_art_bytes(&cache, url, b"garbage").is_none());
        // A different container replaces the old extension instead of duplicating.
        let jpeg_path = cache_remote_art_bytes(&cache, url, &jpeg).expect("cache jpeg");
        assert_eq!(
            jpeg_path.extension().and_then(|ext| ext.to_str()),
            Some("jpg")
        );
        assert!(!path.exists());
        assert_eq!(
            find_cached_remote_art(&cache, url).as_deref(),
            Some(jpeg_path.as_path())
        );

        let mut resolver = MediaArtResolver::new(16);
        resolver.set_remote_cache_dir(Some(cache.clone()));
        let cached = resolver.resolve(url).expect("cached remote art resolves");
        assert_eq!((cached.width, cached.height), (4, 4));
        assert_eq!(resolver.cached_entries(), 1);
    }

    #[test]
    fn remote_cache_prunes_by_entry_and_byte_bounds() {
        let dir = TempDir::new("remote-prune");
        let cache = dir.path.join("art");
        fs::create_dir_all(&cache).unwrap();
        for index in 0..5u8 {
            fs::write(cache.join(format!("file{index}.img")), [index; 100]).unwrap();
        }
        // Filesystem mtimes may tie on coarse clocks, so only counts/bytes are asserted.
        let removed = prune_remote_art_cache(&cache, 3, u64::MAX);
        assert_eq!(removed, 2);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
        let removed = prune_remote_art_cache(&cache, 10, 150);
        assert_eq!(removed, 2);
        let total: u64 = fs::read_dir(&cache)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.metadata().unwrap().len())
            .sum();
        assert!(total <= 150);
    }

    #[test]
    fn cover_accent_and_palette_follow_artwork() {
        let red = IconAsset::from_premultiplied_rgba(
            2,
            2,
            vec![
                220, 40, 30, 255, 220, 40, 30, 255, 220, 40, 30, 255, 220, 40, 30, 255,
            ],
        )
        .unwrap();
        let blue = IconAsset::from_premultiplied_rgba(
            2,
            2,
            vec![
                30, 60, 220, 255, 30, 60, 220, 255, 30, 60, 220, 255, 30, 60, 220, 255,
            ],
        )
        .unwrap();
        let red_seed = accent_from_asset(&red).expect("red seed");
        let blue_seed = accent_from_asset(&blue).expect("blue seed");
        assert!(red_seed[0] > red_seed[1] && red_seed[0] > red_seed[2]);
        assert!(blue_seed[2] > blue_seed[0] && blue_seed[2] > blue_seed[1]);
        let transparent = IconAsset::from_premultiplied_rgba(1, 1, vec![0, 0, 0, 0]).unwrap();
        assert!(accent_from_asset(&transparent).is_none());

        let base = ThemePalette::default();
        let warm = media_palette(&base, red_seed);
        let cool = media_palette(&base, blue_seed);
        assert_ne!(warm.primary, base.primary);
        assert_ne!(warm.primary, cool.primary);
        assert_ne!(warm.surface_container, base.surface_container);
        assert_eq!(warm.is_light(), base.is_light());
        let light_base =
            ThemePalette::default().overlay(&serde_json::json!({"surface": "#f2ecf4"}));
        let light = media_palette(&light_base, red_seed);
        assert!(light.is_light());
    }

    #[test]
    fn monochrome_cover_with_jpeg_tint_stays_neutral() {
        // White cover, black lettering, and the faint green-yellow ringing
        // JPEG compression leaves around the letters. The old scorer picked
        // that ringing as the accent; it must classify as achromatic.
        let mut pixels = Vec::new();
        for y in 0..16 {
            for x in 0..16 {
                let px = match (x, y) {
                    (3, 3) | (4, 3) | (3, 4) | (4, 4) => [210, 205, 180, 255],
                    (8, 8) | (9, 8) => [170, 178, 165, 255],
                    (5, 10) | (10, 5) | (6, 12) => [15, 15, 15, 255],
                    _ => [250, 248, 246, 255],
                };
                pixels.extend_from_slice(&px);
            }
        }
        let art = IconAsset::from_premultiplied_rgba(16, 16, pixels).unwrap();
        let seed = accent_from_asset(&art).expect("monochrome seed");
        assert_eq!(seed[0], seed[1], "seed must be exact grey: {seed:?}");
        assert_eq!(seed[1], seed[2], "seed must be exact grey: {seed:?}");
        assert!(seed[0] > 180, "mostly-white cover -> light grey: {seed:?}");

        let palette = media_palette(&ThemePalette::default(), seed);
        assert_eq!(palette.primary[0], palette.primary[1]);
        assert_eq!(palette.primary[1], palette.primary[2]);

        // A faint warm tint on a monochrome seed must not be amplified
        // into a hue by the palette builder either.
        let tinted = media_palette(&ThemePalette::default(), [240, 232, 205]);
        assert_eq!(tinted.primary[0], tinted.primary[1]);
        assert_eq!(tinted.primary[1], tinted.primary[2]);
    }

    #[test]
    fn expressive_only_triggers_for_wide_hue_variety() {
        let orange =
            IconAsset::from_premultiplied_rgba(4, 4, [255, 170, 51, 255].repeat(16)).unwrap();
        let blue =
            IconAsset::from_premultiplied_rgba(4, 4, [79, 155, 255, 255].repeat(16)).unwrap();
        assert_eq!(
            detect_matugen_scheme_for_asset([255, 170, 51], Some(&orange)),
            "scheme-content"
        );
        assert_eq!(
            detect_matugen_scheme_for_asset([79, 155, 255], Some(&blue)),
            "scheme-content"
        );

        // 6 distinct saturated hues across the wheel -> expressive unlocked.
        let mut rainbow_px = Vec::with_capacity(6 * 6 * 4);
        let hues: [[u8; 4]; 6] = [
            [255, 40, 40, 255],
            [255, 180, 30, 255],
            [230, 240, 30, 255],
            [40, 220, 90, 255],
            [40, 140, 255, 255],
            [200, 60, 255, 255],
        ];
        for _row in 0..6 {
            for col in 0..6 {
                rainbow_px.extend_from_slice(&hues[col]);
            }
        }
        let rainbow = IconAsset::from_premultiplied_rgba(6, 6, rainbow_px).unwrap();
        assert!(distinct_hue_bands_from_asset(&rainbow) >= 5);
        assert_eq!(
            detect_matugen_scheme_for_asset([255, 40, 40], Some(&rainbow)),
            "scheme-expressive"
        );
    }

    #[test]
    fn colourful_cover_wins_over_minority_tint() {
        // Mostly dusty blue with a small warm-white corner: blue must win.
        let mut pixels = Vec::new();
        for y in 0..10 {
            for x in 0..10 {
                if x < 2 && y < 2 {
                    pixels.extend_from_slice(&[245, 240, 225, 255]);
                } else {
                    pixels.extend_from_slice(&[110, 140, 170, 255]);
                }
            }
        }
        let art = IconAsset::from_premultiplied_rgba(10, 10, pixels).unwrap();
        let seed = accent_from_asset(&art).expect("blue seed");
        assert!(
            seed[2] > seed[0] && seed[2] > seed[1],
            "expected blue seed: {seed:?}"
        );
    }

    #[test]
    fn remote_without_network_fails_gracefully() {
        let dir = TempDir::new("remote-offline");
        let cache = dir.path.join("art");
        let mut resolver = MediaArtResolver::new(8);
        resolver.set_remote_cache_dir(Some(cache));
        assert!(resolver.resolve("http://127.0.0.1:1/never.png").is_none());
        assert!(resolver.resolve("http://").is_none());
        assert!(resolver.resolve("https://bad host/art.png").is_none());
    }
}
