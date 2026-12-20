// SPDX-License-Identifier: LicenseRef-Unknown
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;

const MAX_CACHE_BYTES: u64 = 64 * 1024;
const MAX_SCAN_ENTRIES: usize = 10_000;
const MAX_CANDIDATES: usize = 4096;
const MAX_SCAN_DEPTH: u8 = 3;
const WALLPAPER_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "avif", "gif", "mp4", "webm", "mkv", "mov", "m4v",
];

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

/// The observable completion state of a spawned wallpaper script.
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

/// A spawned script whose exit status is polled without blocking the UI.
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
    fn run(
        &self,
        script: &Path,
        image: &Path,
        mode: &str,
    ) -> io::Result<Box<dyn WallpaperJob>>;
}

struct SpawnScriptRunner;

impl ScriptRunner for SpawnScriptRunner {
    fn run(
        &self,
        script: &Path,
        image: &Path,
        mode: &str,
    ) -> io::Result<Box<dyn WallpaperJob>> {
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

    pub fn with_runner(
        cache: PathBuf,
        script: PathBuf,
        runner: Arc<dyn ScriptRunner>,
    ) -> Self {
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

    pub fn set_wallpaper(
        &self,
        image: &Path,
        mode: SetMode,
    ) -> io::Result<Box<dyn WallpaperJob>> {
        validate_image(image)?;
        validate_script(&self.script)?;
        self.runner.run(&self.script, image, mode.as_str())
    }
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
    // only an absolute override is honoured, so a stray cwd-relative file cannot be executed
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
    let current = read_single_line(&cache.join("current_wallpaper"))
        .and_then(|line| parse_abs_path(&line));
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

    // Parse each line independently so a malformed frame path does not discard
    // an otherwise valid playing video.
    let video_line = first.trim_end_matches('\r');
    let video = if video_line.is_empty()
        || video_line.chars().any(|c| c == '\r' || c == '\n')
    {
        None
    } else {
        parse_abs_path(video_line)
    };

    let frame_line = second.trim_end_matches(|c| c == '\r' || c == '\n');
    let frame = if frame_line.is_empty()
        || frame_line.chars().any(|c| c == '\r' || c == '\n')
    {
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
                // Follow links to regular files, but never traverse symlinked
                // directories (that could loop back into the scan root).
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
    for name in ["Wallpapers", "wallpapers"] {
        let dir = home.join("Pictures").join(name);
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
        current_canonical.as_ref().is_some_and(|current| {
            fs::canonicalize(item).ok().as_ref() == Some(current)
        })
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
            let path =
                env::temp_dir().join(format!("bwliss-wallpaper-test-{}-{}", std::process::id(), seq));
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
        let service = WallpaperService::with_runner(
            dir.path.clone(),
            script.to_path_buf(),
            runner.clone(),
        );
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

        dir.write(
            "current_live_wallpaper",
            b"relative.mp4\n/frame/f0.png\n",
        );
        let snapshot = read_snapshot_from(&dir.path);
        assert_eq!(snapshot.live_video, None);
        assert_eq!(snapshot.live_frame, Some(PathBuf::from("/frame/f0.png")));

        dir.write("current_live_wallpaper", b"/vid/a.mp4\n/frame/f0.png\nextra\n");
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
            not_exec.set_wallpaper(&image, SetMode::Auto).unwrap_err().kind(),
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

        // A symlinked alias for the same directory must not duplicate entries.
        let alias_home = TempDir::new();
        fs::create_dir_all(alias_home.path.join("Pictures")).unwrap();
        let real = alias_home.path.join("Pictures/Wallpapers");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("one.png"), b"x").unwrap();
        symlink(&real, alias_home.path.join("Pictures/wallpapers")).unwrap();
        assert_eq!(candidates_for_home(&alias_home.path), vec![real.join("one.png")]);
    }

    #[test]
    fn next_wallpaper_wraps_and_falls_back_to_the_first_entry() {
        let candidates: Vec<PathBuf> = ["a.png", "b.png", "c.png"]
            .iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(next_wallpaper(None, &candidates), Some(candidates[0].clone()));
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
        assert_eq!(previous_wallpaper(Some(&link), &candidates), Some(a.clone()));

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
}
