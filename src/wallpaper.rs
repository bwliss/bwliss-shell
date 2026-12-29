// SPDX-License-Identifier: MPL-2.0

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

const MAX_CACHE_BYTES: u64 = 64 * 1024;
const MAX_SCAN_ENTRIES: usize = 10_000;
const MAX_CANDIDATES: usize = 4096;
const MAX_SCAN_DEPTH: u8 = 3;
const WALLPAPER_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "avif", "gif", "mp4", "webm", "mkv", "mov", "m4v",
];

const INPROCESS_THUMB_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "qoi", "ppm", "pgm", "pbm", "pam",
    "tga", "ico",
];

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v"];

pub const WALLPAPER_THUMB_W: u32 = 640;
pub const WALLPAPER_THUMB_H: u32 = 360;

const MAX_INPROCESS_THUMB_BYTES: u64 = 8 * 1024 * 1024;
const THUMB_CACHE_MAX_AGE_SECS: u64 = 120 * 24 * 60 * 60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WallpaperSnapshot {
    pub current: Option<PathBuf>,
    pub live_video: Option<PathBuf>,
    pub live_frame: Option<PathBuf>,
    pub theme: String,
    pub mode: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetMode {
    Auto,
    Dark,
    Light,
}

impl SetMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

impl std::fmt::Display for SetMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptExit {
    Code(i32),
    Signal(i32),
}

impl ScriptExit {
    pub const fn success(self) -> bool {
        matches!(self, Self::Code(0))
    }
}

impl fmt::Display for ScriptExit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Code(code) => write!(f, "exit code {code}"),
            Self::Signal(signal) => write!(f, "signal {signal}"),
        }
    }
}

impl From<ExitStatus> for ScriptExit {
    fn from(status: ExitStatus) -> Self {
        if let Some(code) = status.code() {
            return Self::Code(code);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(signal) = status.signal() {
                return Self::Signal(signal);
            }
        }
        Self::Code(-1)
    }
}

pub trait WallpaperJob: Send {
    fn pid(&self) -> u32;
    fn try_wait(&mut self) -> io::Result<Option<ScriptExit>>;
}

impl fmt::Debug for dyn WallpaperJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WallpaperJob")
            .field("pid", &self.pid())
            .finish()
    }
}

struct ProcessJob(Child);

impl WallpaperJob for ProcessJob {
    fn pid(&self) -> u32 {
        self.0.id()
    }

    fn try_wait(&mut self) -> io::Result<Option<ScriptExit>> {
        self.0.try_wait().map(|status| status.map(ScriptExit::from))
    }
}

pub trait ScriptRunner: Send + Sync {
    fn run(&self, script: &Path, image: &Path, mode: &str) -> io::Result<Box<dyn WallpaperJob>>;
}

struct SpawnScriptRunner;

impl ScriptRunner for SpawnScriptRunner {
    fn run(&self, script: &Path, image: &Path, mode: &str) -> io::Result<Box<dyn WallpaperJob>> {
        let child = Command::new(script)
            .arg(image)
            .arg(mode)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Box::new(ProcessJob(child)))
    }
}

#[derive(Clone)]
pub struct WallpaperService {
    snapshot: WallpaperSnapshot,
    cache: PathBuf,
    script: PathBuf,
    runner: Arc<dyn ScriptRunner>,
}

impl WallpaperService {
    pub fn new(cache: PathBuf, script: PathBuf) -> Self {
        Self::with_runner(cache, script, Arc::new(SpawnScriptRunner))
    }

    pub fn with_runner(cache: PathBuf, script: PathBuf, runner: Arc<dyn ScriptRunner>) -> Self {
        let snapshot = read_snapshot_from(&cache);
        Self {
            snapshot,
            cache,
            script,
            runner,
        }
    }

    pub fn from_env() -> Self {
        let cache = cache_dir();
        let script = script_path();
        Self::new(cache, script)
    }

    pub fn snapshot(&self) -> &WallpaperSnapshot {
        &self.snapshot
    }

    pub fn cache(&self) -> &Path {
        &self.cache
    }

    pub fn script(&self) -> &Path {
        &self.script
    }

    pub fn refresh(&mut self) -> io::Result<bool> {
        let next = read_snapshot_from(&self.cache);
        if next == self.snapshot {
            return Ok(false);
        }
        self.snapshot = next;
        Ok(true)
    }

    pub fn script_is_available(&self) -> bool {
        validate_script(&self.script).is_ok()
    }

    pub fn set_wallpaper(&self, image: &Path, mode: SetMode) -> io::Result<Box<dyn WallpaperJob>> {
        validate_image(image)?;
        validate_script(&self.script)?;
        self.runner.run(&self.script, image, mode.as_str())
    }
}

/// `awww` first, then its older name, as in `set-wallpaper.sh`.
const WALLPAPER_DAEMONS: &[(&str, &str)] = &[
    ("bwliss-wallpaper", "bwliss-wallpaper"),
    ("awww", "awww-daemon"),
    ("swww", "swww-daemon"),
];
const DAEMON_READY_TRIES: u32 = 25;
const DAEMON_READY_DELAY: Duration = Duration::from_millis(200);

/// Puts the saved wallpaper back at login. The shell does not paint it, the
/// awww daemon does, and outside Hyprland's autostart nothing else starts that
/// daemon. One that is already running is left alone.
pub fn spawn_wallpaper_restore(image: PathBuf) {
    std::thread::spawn(move || {
        match restore_wallpaper_with(WALLPAPER_DAEMONS, &image, DAEMON_READY_TRIES) {
            Ok(None) => {}
            Ok(Some(mut daemon)) => {
                atomical::log_prod!("Bwliss: wallpaper daemon started (pid {})", daemon.id());
                match daemon.wait() {
                    Ok(status) => {
                        atomical::log_error!("Bwliss: wallpaper daemon exited with {status}")
                    }
                    Err(err) => {
                        atomical::log_error!("Bwliss: could not wait for wallpaper daemon: {err}")
                    }
                }
            }
            Err(err) => atomical::log_error!("Bwliss: could not restore wallpaper: {err}"),
        }
    });
}

/// Returns the daemon when this call had to start it.
fn restore_wallpaper_with(
    daemons: &[(&str, &str)],
    image: &Path,
    tries: u32,
) -> io::Result<Option<Child>> {
    for (client, daemon) in daemons {
        match query_wallpaper_daemon(client) {
            Ok(Some(_)) => return Ok(None),
            Ok(None) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        }
        let mut command = Command::new(daemon);
        if *client == "bwliss-wallpaper" {
            command.arg("daemon");
            if image.is_file() {
                command.arg("--restore").arg(image);
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn()?;
        for _ in 0..tries {
            if let Some(status) = child.try_wait()? {
                // Another one may have won the race for the socket.
                if query_wallpaper_daemon(client)?.is_some() {
                    return Ok(None);
                }
                return Err(io::Error::other(format!("{daemon} exited with {status}")));
            }
            if let Some(shown) = query_wallpaper_daemon(client)? {
                // The daemon restores each output from its own cache. Only an
                // output it has no picture for needs the saved one.
                if !shown.contains("image:") && image.is_file() {
                    let status = Command::new(client)
                        .arg("img")
                        .arg(image)
                        .args(["--transition-type", "none"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()?;
                    if !status.success() {
                        atomical::log_error!("Bwliss: {client} img failed: {status}");
                    }
                }
                return Ok(Some(child));
            }
            std::thread::sleep(DAEMON_READY_DELAY);
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("{daemon} did not answer"),
        ));
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "neither bwliss-wallpaper, awww, nor swww is installed",
    ))
}

/// What the daemon shows on each output, or `None` when it is not running.
fn query_wallpaper_daemon(client: &str) -> io::Result<Option<String>> {
    let output = Command::new(client)
        .arg("query")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").and_then(|home| {
                let home = PathBuf::from(home);
                if home.is_absolute() {
                    Some(home.join(".cache"))
                } else {
                    None
                }
            })
        })
        .unwrap_or_default()
}

fn script_path() -> PathBuf {

    std::env::var_os("BWLISS_WALLPAPER_SCRIPT")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .map(|home| {
                    home.join(".config")
                        .join("hypr")
                        .join("scripts")
                        .join("wallpaper")
                        .join("set-wallpaper.sh")
                })
                .unwrap_or_default()
        })
}

pub fn read_snapshot_from(cache: &Path) -> WallpaperSnapshot {
    let current =
        read_single_line(&cache.join("current_wallpaper")).and_then(|line| parse_abs_path(&line));
    let (live_video, live_frame) = read_live(&cache.join("current_live_wallpaper"));
    let theme = read_single_line(&cache.join("current_theme")).unwrap_or_default();
    let mode = read_single_line(&cache.join("current_mode"))
        .map(|line| line.to_ascii_lowercase())
        .filter(|line| line == "dark" || line == "light")
        .unwrap_or_default();
    WallpaperSnapshot {
        current,
        live_video,
        live_frame,
        theme,
        mode,
    }
}

fn read_bounded(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CACHE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_CACHE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_CACHE_BYTES || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn read_single_line(path: &Path) -> Option<String> {
    let text = read_bounded(path)?;
    let line = text.trim_end_matches(|c| c == '\r' || c == '\n');
    if line.is_empty() || line.chars().any(|c| c == '\r' || c == '\n') {
        return None;
    }
    Some(line.to_owned())
}

fn read_live(path: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let text = match read_bounded(path) {
        Some(text) => text,
        None => return (None, None),
    };
    let mut parts = text.splitn(2, '\n');
    let first = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");

    let video_line = first.trim_end_matches('\r');
    let video = if video_line.is_empty() || video_line.chars().any(|c| c == '\r' || c == '\n') {
        None
    } else {
        parse_abs_path(video_line)
    };

    let frame_line = second.trim_end_matches(|c| c == '\r' || c == '\n');
    let frame = if frame_line.is_empty() || frame_line.chars().any(|c| c == '\r' || c == '\n') {
        None
    } else {
        parse_abs_path(frame_line)
    };

    (video, frame)
}

fn parse_abs_path(line: &str) -> Option<PathBuf> {
    let path = Path::new(line);
    if !path.is_absolute() || line.chars().any(|c| c == '\0' || c == '\r' || c == '\n') {
        return None;
    }
    Some(path.to_path_buf())
}

fn validate_image(image: &Path) -> io::Result<()> {
    let bytes = image.as_os_str().as_encoded_bytes();
    if bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "image path contains a NUL byte",
        ));
    }
    if !image.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "image path must be absolute",
        ));
    }
    let metadata = fs::metadata(image)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "image must resolve to a regular file",
        ));
    }
    if !is_wallpaper_extension(image) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported wallpaper extension",
        ));
    }
    Ok(())
}

fn validate_script(script: &Path) -> io::Result<()> {
    if script.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no wallpaper script configured",
        ));
    }
    let metadata = fs::metadata(script)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "wallpaper script must resolve to a regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "wallpaper script is not executable",
            ));
        }
    }
    Ok(())
}

pub fn list_wallpapers_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0u8)];
    let mut budget = MAX_SCAN_ENTRIES;

    while let Some((current, depth)) = stack.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            if budget == 0 {
                break;
            }
            budget -= 1;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => continue,
            };
            let path = entry.path();
            if file_type.is_symlink() {

                let target = match fs::metadata(&path) {
                    Ok(target) => target,
                    Err(_) => continue,
                };
                if target.is_file() && is_wallpaper_extension(&path) {
                    found.push(path);
                }
                continue;
            }
            if file_type.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if file_type.is_file() && is_wallpaper_extension(&path) {
                found.push(path);
            }
        }
    }

    found.sort_by(|a, b| {
        a.file_name()
            .cmp(&b.file_name())
            .then_with(|| a.as_os_str().cmp(b.as_os_str()))
    });
    found.truncate(MAX_CANDIDATES);
    found
}

pub fn default_candidates() -> Vec<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| candidates_for_home(&home))
        .unwrap_or_default()
}

fn candidates_for_home(home: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen_dirs = HashSet::new();
    let mut dirs = Vec::new();
    for name in ["Wallpapers", "wallpapers"] {
        dirs.push(home.join("Pictures").join(name));
    }
    dirs.push(home.join(".local/share/wallpapers/bwliss"));
    dirs.push(PathBuf::from("/usr/local/share/wallpapers/bwliss"));
    dirs.push(PathBuf::from("/usr/share/wallpapers/bwliss"));
    for dir in dirs {
        let metadata = match fs::metadata(&dir) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if !metadata.is_dir() {
            continue;
        }
        let key = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if !seen_dirs.insert(key) {
            continue;
        }
        found.extend(list_wallpapers_in(&dir));
    }
    found.sort_by(|a, b| {
        a.file_name()
            .cmp(&b.file_name())
            .then_with(|| a.as_os_str().cmp(b.as_os_str()))
    });
    let mut seen_files = HashSet::new();
    found.retain(|path| {
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        seen_files.insert(key)
    });
    found.truncate(MAX_CANDIDATES);
    found
}

fn current_candidate_position(current: &Path, candidates: &[PathBuf]) -> Option<usize> {
    let current_canonical = fs::canonicalize(current).ok();
    candidates.iter().position(|item| {
        if item.as_path() == current {
            return true;
        }
        current_canonical
            .as_ref()
            .is_some_and(|current| fs::canonicalize(item).ok().as_ref() == Some(current))
    })
}

pub fn next_wallpaper(current: Option<&Path>, candidates: &[PathBuf]) -> Option<PathBuf> {
    if candidates.is_empty() {
        return None;
    }
    match current.and_then(|cur| current_candidate_position(cur, candidates)) {
        Some(index) => Some(candidates[(index + 1) % candidates.len()].clone()),
        None => Some(candidates[0].clone()),
    }
}

pub fn previous_wallpaper(current: Option<&Path>, candidates: &[PathBuf]) -> Option<PathBuf> {
    if candidates.is_empty() {
        return None;
    }
    match current.and_then(|cur| current_candidate_position(cur, candidates)) {
        Some(index) => Some(candidates[(index + candidates.len() - 1) % candidates.len()].clone()),
        None => Some(candidates[candidates.len() - 1].clone()),
    }
}

fn is_wallpaper_extension(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| WALLPAPER_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn extension_lower(path: &Path) -> String {
    path.extension()
        .and_then(OsStr::to_str)
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_video_wallpaper(path: &Path) -> bool {
    VIDEO_EXTENSIONS.contains(&extension_lower(path).as_str())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime_ns: i128,
}

pub fn thumb_key(path: &Path) -> Option<ThumbKey> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    let (dev, ino) = {
        use std::os::unix::fs::MetadataExt;
        (metadata.dev(), metadata.ino())
    };
    #[cfg(not(unix))]
    let (dev, ino) = (0u64, 0u64);
    let mtime_ns = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() as i128) * 1_000_000_000 + d.subsec_nanos() as i128)
        .unwrap_or(0);
    Some(ThumbKey {
        path: path.to_path_buf(),
        dev,
        ino,
        size: metadata.len(),
        mtime_ns,
    })
}

pub type WallpaperThumbCache = std::sync::Arc<
    std::sync::Mutex<std::collections::HashMap<PathBuf, (ThumbKey, Arc<crate::icons::IconAsset>)>>,
>;

pub fn new_wallpaper_thumb_cache() -> WallpaperThumbCache {
    std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn wallpaper_thumb_cache_get(
    cache: &WallpaperThumbCache,
    path: &Path,
) -> Option<Arc<crate::icons::IconAsset>> {
    let key = thumb_key(path)?;
    let guard = cache.lock().ok()?;
    let (stored_key, asset) = guard.get(path)?;
    (*stored_key == key).then(|| Arc::clone(asset))
}

pub fn wallpaper_thumb_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").and_then(|home| {
                let home = PathBuf::from(home);
                home.is_absolute().then(|| home.join(".cache"))
            })
        })
        .unwrap_or_default();
    base.join("bwliss").join("wallpaper-thumbs")
}

pub fn thumb_cache_path(key: &ThumbKey) -> PathBuf {
    wallpaper_thumb_dir().join(format!(
        "{}-{}-{}-{}-{}x{}.png",
        key.dev, key.ino, key.size, key.mtime_ns, WALLPAPER_THUMB_W, WALLPAPER_THUMB_H
    ))
}

fn cover_crop_asset(asset: &crate::icons::IconAsset) -> Result<crate::icons::IconAsset, String> {
    let (w, h) = (asset.width.max(1), asset.height.max(1));
    let target_ratio = WALLPAPER_THUMB_W as f64 / WALLPAPER_THUMB_H as f64;
    let ratio = w as f64 / h as f64;
    let (crop_w, crop_h) = if ratio > target_ratio {
        let cw = ((h as f64) * target_ratio).round() as u32;
        (cw.clamp(1, w), h)
    } else {
        let ch = ((w as f64) / target_ratio).round() as u32;
        (w, ch.clamp(1, h))
    };
    let dst_w = crop_w.min(WALLPAPER_THUMB_W);
    let dst_h = ((dst_w as f64 / target_ratio).round() as u32).clamp(1, WALLPAPER_THUMB_H);
    let src_x0 = (w - crop_w) / 2;
    let src_y0 = (h - crop_h) / 2;
    let needed = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    if asset.pixels.len() < needed {
        return Err("thumbnail source buffer truncated".to_owned());
    }
    let src = image::RgbaImage::from_raw(w, h, asset.pixels[..needed].to_vec())
        .ok_or_else(|| "invalid thumbnail source dimensions".to_owned())?;
    let cropped = image::imageops::crop_imm(&src, src_x0, src_y0, crop_w, crop_h).to_image();
    let mut out = if crop_w == dst_w && crop_h == dst_h {
        cropped.into_raw()
    } else {
        image::imageops::resize(
            &cropped,
            dst_w,
            dst_h,
            image::imageops::FilterType::CatmullRom,
        )
        .into_raw()
    };

    for px in out.chunks_exact_mut(4) {
        let a = px[3];
        for c in &mut px[..3] {
            *c = (*c).min(a);
        }
    }
    crate::icons::IconAsset::from_premultiplied_rgba(dst_w, dst_h, out)
}

fn write_thumb_png(path: &Path, asset: &crate::icons::IconAsset) -> io::Result<()> {
    let mut rgba = Vec::with_capacity(asset.pixels.len());
    for px in asset.pixels.chunks_exact(4) {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(px);
        } else {
            let un = |c: u8| ((c as u32 * 255) / a as u32).min(255) as u8;
            rgba.extend_from_slice(&[un(px[0]), un(px[1]), un(px[2]), a]);
        }
    }
    let image = image::RgbaImage::from_raw(asset.width, asset.height, rgba)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "thumbnail buffer"))?;
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .map_err(io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("png.tmp");
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, path)
}

fn read_thumb_png(path: &Path) -> Option<Arc<crate::icons::IconAsset>> {
    let bytes = fs::read(path).ok()?;
    let asset =
        crate::icons::decode_backdrop_asset(&bytes, WALLPAPER_THUMB_W.max(WALLPAPER_THUMB_H))
            .ok()?;
    let cropped = cover_crop_asset(&asset).ok()?;
    Some(Arc::new(cropped))
}

fn command_exists(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

fn run_thumb_tool(args: &[String], timeout: std::time::Duration) -> bool {
    let mut cmd = if command_exists("nice") {
        let mut c = Command::new("nice");
        c.arg("-n").arg("19");
        for a in args {
            c.arg(a);
        }
        c
    } else {
        let mut c = Command::new(&args[0]);
        c.args(&args[1..]);
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(_) => return false,
    };
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(_) => return false,
        }
    }
}

fn external_thumbnail(path: &Path, dest: &Path) -> bool {
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let tmp = dest.with_file_name(format!(
        "{}.tmp.png",
        dest.file_stem().and_then(|s| s.to_str()).unwrap_or("thumb")
    ));
    let ok = if is_video_wallpaper(path) {
        command_exists("ffmpeg") && {
            let scale = format!(
                "scale={}:{}:force_original_aspect_ratio=decrease",
                WALLPAPER_THUMB_W, WALLPAPER_THUMB_H
            );
            run_thumb_tool(
                &[
                    "ffmpeg".to_owned(),
                    "-v".to_owned(),
                    "error".to_owned(),
                    "-y".to_owned(),
                    "-threads".to_owned(),
                    "1".to_owned(),
                    "-i".to_owned(),
                    path.to_string_lossy().into_owned(),
                    "-frames:v".to_owned(),
                    "1".to_owned(),
                    "-vf".to_owned(),
                    scale,
                    tmp.to_string_lossy().into_owned(),
                ],
                std::time::Duration::from_secs(30),
            )
        }
    } else {
        command_exists("magick") && {
            let size = format!("{}x{}", WALLPAPER_THUMB_W * 2, WALLPAPER_THUMB_H * 2);

            let mut args: Vec<String> = vec!["magick".to_owned()];
            if matches!(extension_lower(path).as_str(), "jpg" | "jpeg") {
                args.push("-define".to_owned());
                args.push("jpeg:size=1360x844".to_owned());
            }
            args.push(format!("{}[0]", path.to_string_lossy()));
            args.push("-auto-orient".to_owned());
            args.push("-thumbnail".to_owned());
            args.push(size);
            args.push("-strip".to_owned());
            args.push(tmp.to_string_lossy().into_owned());
            run_thumb_tool(&args, std::time::Duration::from_secs(30))
        }
    };
    if ok && tmp.is_file() {
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::rename(&tmp, dest).is_ok()
    } else {
        let _ = fs::remove_file(&tmp);
        false
    }
}

pub fn decode_wallpaper_thumbnail(path: &Path) -> Option<Arc<crate::icons::IconAsset>> {
    let key = thumb_key(path)?;
    let cached = thumb_cache_path(&key);
    if let Some(asset) = read_thumb_png(&cached) {
        return Some(asset);
    }
    let inprocess = INPROCESS_THUMB_EXTENSIONS.contains(&extension_lower(path).as_str())
        && metadata_len(path).is_some_and(|len| len <= MAX_INPROCESS_THUMB_BYTES);
    let inprocess_asset = if inprocess {
        fs::read(path).ok().and_then(|bytes| {
            let decoded = crate::icons::decode_backdrop_asset(
                &bytes,
                WALLPAPER_THUMB_W.max(WALLPAPER_THUMB_H),
            )
            .ok()?;
            let cropped = cover_crop_asset(&decoded).ok()?;
            let _ = write_thumb_png(&cached, &cropped);
            Some(Arc::new(cropped))
        })
    } else {
        None
    };
    if let Some(asset) = inprocess_asset {
        return Some(asset);
    }
    if external_thumbnail(path, &cached) {
        return read_thumb_png(&cached);
    }
    None
}

fn metadata_len(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

pub fn ensure_wallpaper_thumbnails(paths: &[PathBuf], cache: &WallpaperThumbCache) -> usize {
    let dir = wallpaper_thumb_dir();
    prune_thumb_cache(&dir);
    let mut made = 0;
    for path in paths {
        if wallpaper_thumb_cache_get(cache, path).is_some() {
            continue;
        }
        let Some(key) = thumb_key(path) else {
            continue;
        };
        if let Some(asset) = decode_wallpaper_thumbnail(path) {
            if let Ok(mut guard) = cache.lock() {
                guard.insert(path.clone(), (key, asset));
            }
            made += 1;
        } else {
            atomical::log_error!(
                "Bwliss: wallpaper thumbnail unavailable for {}",
                path.display()
            );
        }
    }
    made
}

fn prune_thumb_cache(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let stale = metadata
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age.as_secs() > THUMB_CACHE_MAX_AGE_SECS);
        if stale {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    static TEST_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let seq = TEST_DIR.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "bwliss-wallpaper-test-{}-{}",
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.path.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct FakeJob {
        pid: u32,
        status: Option<ScriptExit>,
    }

    impl WallpaperJob for FakeJob {
        fn pid(&self) -> u32 {
            self.pid
        }

        fn try_wait(&mut self) -> io::Result<Option<ScriptExit>> {
            Ok(self.status.take())
        }
    }

    #[derive(Default)]
    struct RecordingRunner {
        calls: Mutex<Vec<(PathBuf, PathBuf, String)>>,
    }

    impl ScriptRunner for RecordingRunner {
        fn run(
            &self,
            script: &Path,
            image: &Path,
            mode: &str,
        ) -> io::Result<Box<dyn WallpaperJob>> {
            self.calls.lock().unwrap().push((
                script.to_path_buf(),
                image.to_path_buf(),
                mode.to_owned(),
            ));
            Ok(Box::new(FakeJob {
                pid: 4242,
                status: Some(ScriptExit::Code(0)),
            }))
        }
    }

    fn fake_script(dir: &TempDir) -> PathBuf {
        let path = dir.write("set-wallpaper.sh", b"#!/bin/sh\nexit 0\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn service(dir: &TempDir, script: &Path) -> (WallpaperService, Arc<RecordingRunner>) {
        let runner = Arc::new(RecordingRunner::default());
        let service =
            WallpaperService::with_runner(dir.path.clone(), script.to_path_buf(), runner.clone());
        (service, runner)
    }

    #[test]
    fn missing_cache_files_produce_a_default_snapshot() {
        let dir = TempDir::new();
        assert_eq!(read_snapshot_from(&dir.path), WallpaperSnapshot::default());
        let mut service = WallpaperService::new(dir.path.clone(), PathBuf::new());
        assert!(!service.refresh().unwrap());
        assert_eq!(service.snapshot(), &WallpaperSnapshot::default());
    }

    #[test]
    fn single_line_fields_strip_line_endings_and_normalise_mode() {
        let dir = TempDir::new();
        dir.write("current_wallpaper", b"/img/a.png\r\n");
        dir.write("current_theme", b"matugen\n");
        dir.write("current_mode", b"DARK\r\n");

        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.current, Some(PathBuf::from("/img/a.png")));
        assert_eq!(snapshot.theme, "matugen");
        assert_eq!(snapshot.mode, "dark");
        assert_eq!(snapshot.live_video, None);
        assert_eq!(snapshot.live_frame, None);
    }

    #[test]
    fn live_wallpaper_splits_once_with_an_optional_video_line() {
        let dir = TempDir::new();
        dir.write("current_live_wallpaper", b"/vid/a.mp4\r\n/frame/f0.png\r\n");
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, Some(PathBuf::from("/vid/a.mp4")));
        assert_eq!(snapshot.live_frame, Some(PathBuf::from("/frame/f0.png")));

        dir.write("current_live_wallpaper", b"\n/frame/f0.png\n");
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, None);
        assert_eq!(snapshot.live_frame, Some(PathBuf::from("/frame/f0.png")));

        dir.write("current_live_wallpaper", b"/vid/a.mp4\n");
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, Some(PathBuf::from("/vid/a.mp4")));
        assert_eq!(snapshot.live_frame, None);
    }

    #[test]
    fn live_wallpaper_parses_video_and_frame_lines_independently() {
        let dir = TempDir::new();
        dir.write("current_live_wallpaper", b"/vid/a.mp4\nrelative.png\n");
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, Some(PathBuf::from("/vid/a.mp4")));
        assert_eq!(snapshot.live_frame, None);

        dir.write("current_live_wallpaper", b"relative.mp4\n/frame/f0.png\n");
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, None);
        assert_eq!(snapshot.live_frame, Some(PathBuf::from("/frame/f0.png")));

        dir.write(
            "current_live_wallpaper",
            b"/vid/a.mp4\n/frame/f0.png\nextra\n",
        );
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, Some(PathBuf::from("/vid/a.mp4")));
        assert_eq!(snapshot.live_frame, None);
    }

    #[test]
    fn malformed_or_oversized_cache_files_are_ignored() {
        let dir = TempDir::new();
        dir.write("current_wallpaper", b"/img/a.png\n/extra.png");
        dir.write("current_theme", b"matugen\npywal");
        dir.write("current_mode", b"auto");
        dir.write("current_live_wallpaper", b"bad\rline\n/frame/f0.png");

        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.current, None);
        assert_eq!(snapshot.theme, "");
        assert_eq!(snapshot.mode, "");
        assert_eq!(snapshot.live_video, None);
        assert_eq!(snapshot.live_frame, Some(PathBuf::from("/frame/f0.png")));

        let huge = vec![b'x'; MAX_CACHE_BYTES as usize + 1];
        dir.write("current_wallpaper", &huge);
        assert_eq!(read_snapshot_from(&dir.path).current, None);

        dir.write("current_wallpaper", b"/img/\0a.png");
        assert_eq!(read_snapshot_from(&dir.path).current, None);

        dir.write("current_wallpaper", b"relative.png");
        assert_eq!(read_snapshot_from(&dir.path).current, None);
    }

    #[test]
    fn refresh_reports_only_meaningful_changes() {
        let dir = TempDir::new();
        let mut service = WallpaperService::new(dir.path.clone(), PathBuf::new());
        assert!(!service.refresh().unwrap());

        dir.write("current_wallpaper", b"/img/a.png");
        assert!(service.refresh().unwrap());
        assert!(!service.refresh().unwrap());

        dir.write("current_wallpaper", b"/img/a.png");
        assert!(!service.refresh().unwrap());

        dir.write("current_mode", b"light");
        assert!(service.refresh().unwrap());
        assert_eq!(service.snapshot().mode, "light");
    }

    #[test]
    fn set_wallpaper_rejects_unsafe_paths_before_running_anything() {
        let dir = TempDir::new();
        let script = fake_script(&dir);
        let (service, runner) = service(&dir, &script);

        let bad_paths: Vec<(PathBuf, io::ErrorKind)> = vec![
            (PathBuf::from("relative.png"), io::ErrorKind::InvalidInput),
            (dir.path.join("missing.png"), io::ErrorKind::NotFound),
            (dir.path.clone(), io::ErrorKind::InvalidInput),
            (dir.write("note.txt", b"text"), io::ErrorKind::InvalidInput),
            (PathBuf::from("/img/\0bad.png"), io::ErrorKind::InvalidInput),
        ];
        for (path, kind) in bad_paths {
            let err = service.set_wallpaper(&path, SetMode::Auto).unwrap_err();
            assert_eq!(err.kind(), kind, "{path:?}");
        }
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn set_wallpaper_requires_a_ready_script_and_passes_exact_mode_args() {
        let dir = TempDir::new();
        let image = dir.write("Wallpaper.PNG", b"image");

        let (no_script, no_script_runner) = service(&dir, &dir.path.join("missing.sh"));
        assert!(no_script.set_wallpaper(&image, SetMode::Auto).is_err());
        assert!(no_script_runner.calls.lock().unwrap().is_empty());

        let plain = dir.write("plain.sh", b"#!/bin/sh\n");
        let (not_exec, not_exec_runner) = service(&dir, &plain);
        assert_eq!(
            not_exec
                .set_wallpaper(&image, SetMode::Auto)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(not_exec_runner.calls.lock().unwrap().is_empty());

        let script = fake_script(&dir);
        let (service, runner) = service(&dir, &script);
        assert!(service.script_is_available());
        for mode in [SetMode::Auto, SetMode::Dark, SetMode::Light] {
            let mut job = service.set_wallpaper(&image, mode).unwrap();
            assert_eq!(job.pid(), 4242);
            assert_eq!(job.try_wait().unwrap(), Some(ScriptExit::Code(0)));
            assert_eq!(job.try_wait().unwrap(), None);
        }

        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 3);
        for (index, expected) in ["auto", "dark", "light"].iter().enumerate() {
            assert_eq!(calls[index].0, script);
            assert_eq!(calls[index].1, image);
            assert_eq!(calls[index].2, *expected);
        }
    }

    #[test]
    fn symlinked_images_scripts_and_listed_files_follow_regular_targets() {
        let dir = TempDir::new();
        let image = dir.write("actual.png", b"image");
        let image_link = dir.path.join("linked.png");
        symlink(&image, &image_link).unwrap();

        let script = fake_script(&dir);
        let script_link = dir.path.join("linked-script.sh");
        symlink(&script, &script_link).unwrap();
        let (linked_service, runner) = service(&dir, &script_link);
        assert!(linked_service.script_is_available());
        let job = linked_service
            .set_wallpaper(&image_link, SetMode::Auto)
            .unwrap();
        assert_eq!(job.pid(), 4242);
        assert_eq!(runner.calls.lock().unwrap()[0].1, image_link);

        let broken_image = dir.path.join("broken.png");
        symlink(dir.path.join("missing-target.png"), &broken_image).unwrap();
        assert_eq!(
            linked_service
                .set_wallpaper(&broken_image, SetMode::Auto)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        let dir_link = dir.path.join("dir-target.png");
        symlink(&dir.path, &dir_link).unwrap();
        assert_eq!(
            linked_service
                .set_wallpaper(&dir_link, SetMode::Auto)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );

        let listed = list_wallpapers_in(&dir.path);
        assert!(listed.contains(&image));
        assert!(listed.contains(&image_link));
    }

    #[test]
    fn symlinked_script_target_must_be_executable_regular_file() {
        let dir = TempDir::new();
        let image = dir.write("ok.png", b"image");
        let plain = dir.write("plain.sh", b"#!/bin/sh\n");
        let link = dir.path.join("script-link.sh");
        symlink(&plain, &link).unwrap();
        let (linked_service, runner) = service(&dir, &link);
        assert_eq!(
            linked_service
                .set_wallpaper(&image, SetMode::Auto)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(runner.calls.lock().unwrap().is_empty());

        let dir_link = dir.path.join("dir-script.sh");
        symlink(&dir.path, &dir_link).unwrap();
        let (dir_service, _) = service(&dir, &dir_link);
        assert_eq!(
            dir_service
                .set_wallpaper(&image, SetMode::Auto)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn listing_is_sorted_and_skips_hidden_symlinks_and_deep_entries() {
        let dir = TempDir::new();
        let root = &dir.path;
        fs::create_dir_all(root.join("sub/deep/deeper/deeper2")).unwrap();
        fs::create_dir_all(root.join(".hidden-dir")).unwrap();

        dir.write("b.png", b"x");
        dir.write("a.jpg", b"x");
        dir.write(".hidden.png", b"x");
        dir.write("note.txt", b"x");
        dir.write("sub/c.webp", b"x");
        dir.write("sub/deep/e.mp4", b"x");
        dir.write("sub/deep/deeper/g.png", b"x");
        dir.write("sub/deep/deeper/deeper2/h.png", b"x");
        dir.write(".hidden-dir/i.png", b"x");
        symlink(root.join("sub"), root.join("linkdir")).unwrap();
        symlink(root.join("a.jpg"), root.join("linkfile.png")).unwrap();
        symlink(root.join("missing.jpg"), root.join("broken.png")).unwrap();

        let listed = list_wallpapers_in(root);
        let expected: Vec<PathBuf> = [
            "a.jpg",
            "b.png",
            "sub/c.webp",
            "sub/deep/e.mp4",
            "sub/deep/deeper/g.png",
            "linkfile.png",
        ]
        .iter()
        .map(|name| root.join(name))
        .collect();
        assert_eq!(listed, expected);
    }

    #[test]
    fn default_candidates_scan_both_wallpaper_directory_cases_and_deduplicate() {
        let dir = TempDir::new();
        assert!(candidates_for_home(&dir.path).is_empty());

        let upper = dir.path.join("Pictures/Wallpapers");
        let lower = dir.path.join("Pictures/wallpapers");
        fs::create_dir_all(&upper).unwrap();
        fs::write(upper.join("b.png"), b"x").unwrap();
        assert_eq!(candidates_for_home(&dir.path), vec![upper.join("b.png")]);

        fs::create_dir_all(&lower).unwrap();
        fs::write(lower.join("a.png"), b"x").unwrap();
        let listed = candidates_for_home(&dir.path);
        assert_eq!(listed, vec![lower.join("a.png"), upper.join("b.png")]);

        let alias_home = TempDir::new();
        fs::create_dir_all(alias_home.path.join("Pictures")).unwrap();
        let real = alias_home.path.join("Pictures/Wallpapers");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("one.png"), b"x").unwrap();
        symlink(&real, alias_home.path.join("Pictures/wallpapers")).unwrap();
        assert_eq!(
            candidates_for_home(&alias_home.path),
            vec![real.join("one.png")]
        );
    }

    #[test]
    fn next_wallpaper_wraps_and_falls_back_to_the_first_entry() {
        let candidates: Vec<PathBuf> = ["a.png", "b.png", "c.png"]
            .iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(
            next_wallpaper(None, &candidates),
            Some(candidates[0].clone())
        );
        assert_eq!(
            next_wallpaper(Some(&candidates[0]), &candidates),
            Some(candidates[1].clone())
        );
        assert_eq!(
            next_wallpaper(Some(&candidates[2]), &candidates),
            Some(candidates[0].clone())
        );
        assert_eq!(
            next_wallpaper(Some(Path::new("/elsewhere.png")), &candidates),
            Some(candidates[0].clone())
        );
        assert_eq!(next_wallpaper(None, &[]), None);
    }

    #[test]
    fn previous_wallpaper_wraps_backwards_and_falls_back_to_the_last_entry() {
        let candidates: Vec<PathBuf> = ["a.png", "b.png", "c.png"]
            .iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(
            previous_wallpaper(Some(&candidates[0]), &candidates),
            Some(candidates[2].clone())
        );
        assert_eq!(
            previous_wallpaper(Some(&candidates[1]), &candidates),
            Some(candidates[0].clone())
        );
        assert_eq!(
            previous_wallpaper(Some(Path::new("/elsewhere.png")), &candidates),
            Some(candidates[2].clone())
        );
        assert_eq!(
            previous_wallpaper(None, &candidates),
            Some(candidates[2].clone())
        );
        assert_eq!(previous_wallpaper(None, &[]), None);
    }

    #[test]
    fn next_and_previous_match_canonical_paths_with_raw_fallback() {
        let dir = TempDir::new();
        let a = dir.write("a.png", b"x");
        let b = dir.write("b.png", b"x");
        let c = dir.write("c.png", b"x");
        let link = dir.path.join("linked-b.png");
        symlink(&b, &link).unwrap();
        let candidates = vec![a.clone(), b.clone(), c.clone()];
        assert_eq!(next_wallpaper(Some(&link), &candidates), Some(c.clone()));
        assert_eq!(
            previous_wallpaper(Some(&link), &candidates),
            Some(a.clone())
        );

        let raw = vec![PathBuf::from("one.png"), PathBuf::from("two.png")];
        assert_eq!(
            next_wallpaper(Some(Path::new("one.png")), &raw),
            Some(PathBuf::from("two.png"))
        );
        assert_eq!(
            previous_wallpaper(Some(Path::new("two.png")), &raw),
            Some(PathBuf::from("one.png"))
        );
    }

    #[test]
    fn thumb_key_changes_when_file_is_replaced_in_place() {
        let dir = TempDir::new();
        let path = dir.write("a.png", b"one");
        let key1 = thumb_key(&path).unwrap();
        assert_eq!(thumb_key(&path).unwrap(), key1, "static file keeps its key");
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(&path, b"two-two").unwrap();
        let key2 = thumb_key(&path).unwrap();
        assert_ne!(key1, key2, "replaced file (size/mtime) gets a new key");
        assert!(thumb_key(&dir.path.join("missing.png")).is_none());
        assert!(
            thumb_key(&dir.path).is_none(),
            "directories have no thumb key"
        );
    }

    #[test]
    fn thumbnails_decode_cover_crop_and_round_trip_disk_cache() {
        let dir = TempDir::new();

        let mut png = Vec::new();
        {
            let image = image::RgbaImage::from_raw(
                16,
                8,
                (0..16 * 8).flat_map(|_| [220u8, 30, 60, 255]).collect(),
            )
            .unwrap();
            image
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
        }
        let path = dir.write("wide.png", &png);
        let asset = decode_wallpaper_thumbnail(&path).expect("png thumbnail");
        assert_eq!(
            asset.width, 14,
            "2:1 source cover-crops to 16:9 (8 * 16/9 ≈ 14)"
        );
        assert_eq!(asset.height, 8);

        let again = decode_wallpaper_thumbnail(&path).expect("cached thumbnail");
        assert_eq!(again.pixels.as_ref(), asset.pixels.as_ref());

        let rgba: Vec<u8> = (0..64).flat_map(|_| [10u8, 200, 90, 255]).collect();
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .encode(&rgba, 8, 8, image::ExtendedColorType::Rgba8)
            .unwrap();
        let webp_path = dir.write("small.webp", &webp);
        let asset = decode_wallpaper_thumbnail(&webp_path).expect("webp thumbnail");
        assert_eq!(
            (asset.width, asset.height),
            (8, 5),
            "square source cover-crops to 5:3"
        );
    }

    #[test]
    fn ensure_thumbnails_populates_shared_cache() {
        let dir = TempDir::new();
        let mut png = Vec::new();
        image::RgbaImage::from_raw(4, 4, vec![9u8, 80, 160, 255].repeat(16))
            .unwrap()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let path = dir.write("one.png", &png);
        let cache = new_wallpaper_thumb_cache();
        assert_eq!(ensure_wallpaper_thumbnails(&[path.clone()], &cache), 1);
        assert!(wallpaper_thumb_cache_get(&cache, &path).is_some());
        assert_eq!(
            ensure_wallpaper_thumbnails(&[path.clone()], &cache),
            0,
            "second ensure is a no-op for cached files"
        );
        assert!(decode_wallpaper_thumbnail(&dir.write("junk.png", b"not an image")).is_none());
    }

    #[test]
    fn real_spawn_runner_passes_arguments_and_reaps_success_and_failure() {
        use std::time::{Duration, Instant};

        let dir = TempDir::new();
        let image = dir.write("Forest.PNG", b"image");

        for code in [0, 1] {
            let script = dir.write(
                &format!("real-{code}.sh"),
                format!(
                    "#!/bin/sh\nprintf '%s\\n%s\\n' \"$1\" \"$2\" > \"$0.marker\"\nexit {code}\n"
                )
                .as_bytes(),
            );
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            let service = WallpaperService::new(dir.path.clone(), script.clone());
            let mut job = service.set_wallpaper(&image, SetMode::Dark).unwrap();
            assert!(job.pid() > 0);

            let deadline = Instant::now() + Duration::from_secs(5);
            let status = loop {
                match job.try_wait().unwrap() {
                    Some(status) => break status,
                    None if Instant::now() >= deadline => {
                        panic!("wallpaper script did not exit in time")
                    }
                    None => std::thread::sleep(Duration::from_millis(10)),
                }
            };
            assert_eq!(status, ScriptExit::Code(code));
            assert_eq!(status.success(), code == 0);
            assert_eq!(status.to_string(), format!("exit code {code}"));

            let marker_path = PathBuf::from(format!("{}.marker", script.display()));
            let marker = fs::read_to_string(marker_path).unwrap();
            assert_eq!(marker, format!("{}\ndark\n", image.display()));
        }
    }

    /// Fake client and daemon: the client answers once the daemon has run.
    fn fake_daemon(dir: &Path, shown: &str) -> (String, String) {
        let write = |name: &str, body: String| {
            let path = dir.join(name);
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.to_str().unwrap().to_owned()
        };
        let d = dir.display();
        let client = write(
            "client",
            format!(
                "#!/bin/sh\nif [ \"$1\" = query ]; then [ -e '{d}/up' ] || exit 1; echo '{shown}'; else echo \"$*\" >>'{d}/calls'; fi\n"
            ),
        );
        let daemon = write(
            "daemon",
            format!("#!/bin/sh\ntouch '{d}/up' '{d}/started'\nexec sleep 30\n"),
        );
        (client, daemon)
    }

    #[test]
    fn restore_starts_a_missing_daemon_and_fills_an_empty_output() {
        for (shown, sets_image) in [("DP-1: image: /a.png", false), ("DP-1: color: 000000", true)] {
            let dir = TempDir::new();
            let image = dir.path.join("a.png");
            fs::write(&image, b"x").unwrap();
            let (client, daemon) = fake_daemon(&dir.path, shown);
            let mut child = restore_wallpaper_with(&[(&client, &daemon)], &image, 25)
                .unwrap()
                .expect("daemon was started");
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(dir.path.join("calls").exists(), sets_image, "{shown}");
        }
    }

    #[test]
    fn restore_leaves_a_running_daemon_alone() {
        let dir = TempDir::new();
        let (client, daemon) = fake_daemon(&dir.path, "DP-1: color: 000000");
        fs::write(dir.path.join("up"), b"").unwrap();
        let started =
            restore_wallpaper_with(&[(&client, &daemon)], Path::new("/a.png"), 25).unwrap();
        assert!(started.is_none());
        assert!(!dir.path.join("started").exists());
        assert!(!dir.path.join("calls").exists());
    }

    #[test]
    fn restore_reports_a_missing_client() {
        let err = restore_wallpaper_with(
            &[("/nonexistent/awww", "/nonexistent/awww-daemon")],
            Path::new("/a.png"),
            1,
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
}
