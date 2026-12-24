// SPDX-License-Identifier: LicenseRef-Unknown
//! Shared constants and small free helpers for the Wayland shell process.

use super::*;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;
/// Foreground animation cadence (~120 Hz) while any spring is unsettled.
pub const ANIM_TICK: Duration = Duration::from_micros(8_333);
/// Low idle cadence for polling and dirty-flag redraws when everything rests.
pub const IDLE_TICK: Duration = Duration::from_millis(100);
pub const CLOCK_INTERVAL: Duration = Duration::from_secs(1);
pub const WATCH_INTERVAL: Duration = Duration::from_secs(1);
pub const WEATHER_INTERVAL: Duration = Duration::from_secs(30);
pub const KEYBOARD_LAYOUT_INTERVAL: Duration = Duration::from_millis(250);
pub const BRIGHTNESS_POLL_INTERVAL: Duration = Duration::from_millis(250);
pub const OSD_DRAG_SEND_INTERVAL: Duration = Duration::from_millis(45);
pub const DOCK_LAUNCHER_KEY: &str = "__bwliss_launcher__";
pub static SCREENSHOT_TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

pub fn screenshot_temp_base_from(xdg_runtime_dir: Option<&OsStr>, fallback: &Path) -> PathBuf {
    xdg_runtime_dir
        .map(Path::new)
        .filter(|path| path.is_absolute() && !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| fallback.to_path_buf())
}

pub fn screenshot_temp_path_in(base: &Path, pid: u32, stamp_nanos: u128, serial: u64) -> PathBuf {
    base.join(format!(
        "bwliss-screenshot-{pid}-{:x}-{serial}.png",
        stamp_nanos as u64
    ))
}

pub fn screenshot_temp_path() -> PathBuf {
    let fallback = std::env::temp_dir();
    let base = screenshot_temp_base_from(std::env::var_os("XDG_RUNTIME_DIR").as_deref(), &fallback);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let serial = SCREENSHOT_TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
    screenshot_temp_path_in(&base, std::process::id(), stamp, serial)
}

pub fn bounce_clean_key(value: &str) -> String {
    let v = value.trim().to_lowercase();
    match v.strip_suffix(".desktop") {
        Some(stripped) => stripped.to_owned(),
        None => v,
    }
}

pub fn bounce_add_tokens(out: &mut Vec<String>, value: &str) {
    let v = bounce_clean_key(value);
    if v.is_empty() {
        return;
    }
    if !out.contains(&v) {
        out.push(v.clone());
    }
    if let Some(slash) = v.rfind('/') {
        bounce_add_tokens(out, &v[slash + 1..]);
    }
    // Every dot segment is a match token (e.g. "discordapp" in
    // "com.discordapp.Discord"), not just the last one.
    for segment in v.split('.') {
        if !segment.is_empty() && !out.contains(&segment.to_owned()) {
            out.push(segment.to_owned());
        }
    }
    if let Some(dash) = v.rfind('-') {
        if dash > 0 && dash + 1 < v.len() {
            bounce_add_tokens(out, &v[dash + 1..]);
        }
    }
}

pub fn bounce_tokens(app_id: &str, icon_name: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    bounce_add_tokens(&mut out, app_id);
    bounce_add_tokens(&mut out, icon_name);
    bounce_add_tokens(&mut out, name);
    out
}

pub fn bounce_client_matches(tokens: &[String], app_id: &str) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let raw = bounce_clean_key(app_id);
    if tokens.contains(&raw) {
        return true;
    }
    raw.split('.')
        .any(|segment| !segment.is_empty() && tokens.iter().any(|t| t == segment))
}

/// KDE hop from LaunchBounceLayer: phase 0..1 of the 500ms bounce gives
/// the vertical offset (dp units, +8 rest .. -16 apex) and the
/// squash/stretch amount on a 64dp basis.
pub fn bounce_phase_shape(phase: f32) -> (f32, f32) {
    let phase = phase.clamp(0.0, 1.0);
    let bounce_y = ((phase + 1.0) * std::f32::consts::PI).sin() * 24.0 + 8.0;
    let squeeze = ((phase - 0.25) * std::f32::consts::PI).cos().powi(2) * 24.0 - 12.0;
    (bounce_y, squeeze)
}

pub fn spawn_pointer_watch() -> Option<(
    Arc<AtomicBool>,
    Receiver<(f32, f32)>,
    thread::JoinHandle<()>,
)> {
    let socket = std::env::var_os("KIT_INSTANCE_SIGNATURE")?;
    let socket_path = PathBuf::from(socket);
    if !socket_path.is_absolute() {
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let (tx, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("bwliss-pointer-watch".to_owned())
        .spawn(move || {
            let mut stream = match UnixStream::connect(&socket_path) {
                Ok(stream) => stream,
                Err(_) => return,
            };
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            if stream.write_all(b"watch pointer\n").is_err() {
                return;
            }
            let mut reader = match stream.try_clone() {
                Ok(clone) => std::io::BufReader::new(clone),
                Err(_) => return,
            };
            let mut line = String::new();
            while !stop_thread.load(Ordering::Relaxed) {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Ok(_) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {
                            let x = value.get("x").and_then(serde_json::Value::as_f64);
                            let y = value.get("y").and_then(serde_json::Value::as_f64);
                            if let (Some(x), Some(y)) = (x, y) {
                                if x.is_finite() && y.is_finite() {
                                    let _ = tx.send((x as f32, y as f32));
                                }
                            }
                        }
                    }
                    Err(ref err)
                        if err.kind() == std::io::ErrorKind::WouldBlock
                            || err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => break,
                }
            }
        })
        .ok()?;
    Some((stop, rx, handle))
}

pub fn screenshot_copy_path(freeze_path: &Path) -> PathBuf {
    freeze_path.with_extension("copy.png")
}

pub fn spawn_detached_path(program: &str, path: &Path) {
    let program = program.to_owned();
    let path = path.to_path_buf();
    let _ = thread::Builder::new()
        .name("bwliss-open-path".to_owned())
        .spawn(move || {
            let _ = ProcessCommand::new(program)
                .arg(&path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
}

pub fn tick_delay(animating: bool) -> Duration {
    if animating {
        ANIM_TICK
    } else {
        IDLE_TICK
    }
}

/// Exponential rate (per second) of the corner-scale animation: fast
/// enough to settle in a few hundred milliseconds at motion scale 1.
pub const CORNER_ANIM_RATE: f32 = 12.0;

/// Whether corner animation snaps straight to the preference target:
/// reduced motion was requested, or the motion scale is near zero.
pub fn corner_motion_snap(motion_scale: f32, reduced_motion: bool) -> bool {
    reduced_motion || !motion_scale.is_finite() || motion_scale <= 0.01
}

/// One exponential step of the animated corner scale toward the
/// preference target. Motion-scaled like every other tick rate (scale
/// 1.0 is the identity, no baseline factor); settles exactly on the
/// target once within 0.0005, and lands there immediately under snap
/// conditions. Paint paths read `look.corner_scale` via `rad`/`pill`,
/// so stepping the stored look morphs every radius without touching
/// paint code.
pub fn step_corner_scale(
    current: f32,
    target: f32,
    dt: f32,
    motion_scale: f32,
    reduced_motion: bool,
) -> f32 {
    let target = if target.is_finite() { target } else { current };
    if !current.is_finite() {
        return target;
    }
    if corner_motion_snap(motion_scale, reduced_motion) {
        return target;
    }
    if (target - current).abs() < 0.0005 {
        return target;
    }
    let dt = if dt.is_finite() && dt > 0.0 {
        dt / motion_scale
    } else {
        0.0
    };
    let factor = 1.0 - (-dt * CORNER_ANIM_RATE).exp();
    current + (target - current) * factor
}

/// Whether a corner retarget should discard the idle time accumulated
/// before the new target was observed: only when the previous animation
/// had settled (`current == previous_target`); a mid-flight retarget keeps
/// its normal frame dt so continuous drags stay smooth.
pub fn corner_retarget_resets_dt(current: f32, previous_target: f32, next_target: f32) -> bool {
    next_target != previous_target && current == previous_target
}

/// Look equality with `corner_scale` masked out. Preference polling and
/// save paths compare this way so a corner-only change updates the
/// animation target instead of resetting (and repainting) the look.
pub fn looks_equal_except_corner(a: &LookConfig, b: &LookConfig) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.corner_scale = 0.0;
    b.corner_scale = 0.0;
    a == b
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

pub fn default_config_base(home: Option<&OsStr>) -> Option<PathBuf> {
    let home = home.filter(|value| !value.is_empty())?;
    let path = PathBuf::from(home);
    if path.is_absolute() {
        Some(path.join(".config"))
    } else {
        None
    }
}

pub fn preferences_file_path() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty());
    let home = std::env::var_os("HOME");
    let base = match xdg {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                default_config_base(home.as_deref())?
            }
        }
        None => default_config_base(home.as_deref())?,
    };
    Some(base.join("bwliss").join("preferences.json"))
}

pub fn preferences_file_stamp() -> Option<FileStamp> {
    let path = preferences_file_path()?;
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

pub fn widget_weather_stamp() -> Option<WidgetWeatherStamp> {
    let path = widgets::default_weather_path()?;
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(WidgetWeatherStamp::from_metadata(&meta))
}

pub fn media_progress_enabled(board: &WidgetBoard) -> bool {
    board
        .instances
        .iter()
        .any(|instance| instance.kind == WidgetKind::Media && instance.opts.show_progress)
}

pub fn cache_base_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".cache"))
        })
}

pub fn pin_state_path() -> Option<PathBuf> {
    cache_base_dir().map(|base| base.join("bwliss/pins/state.json"))
}

pub fn pin_image_dir() -> Option<PathBuf> {
    cache_base_dir().map(|base| base.join("bwliss/pins"))
}

pub fn executable_in_path(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| {
        let candidate = dir.join(name);
        candidate.is_file()
    })
}

pub fn read_network_counters() -> Option<(String, u64, u64)> {
    let entries = fs::read_dir("/sys/class/net").ok()?;
    let mut best: Option<(String, u64, u64, bool)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "lo" {
            continue;
        }
        let base = entry.path();
        let rx = fs::read_to_string(base.join("statistics/rx_bytes"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok());
        let tx = fs::read_to_string(base.join("statistics/tx_bytes"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok());
        let (Some(rx), Some(tx)) = (rx, tx) else {
            continue;
        };
        let up = fs::read_to_string(base.join("operstate"))
            .ok()
            .is_some_and(|state| matches!(state.trim(), "up" | "unknown"));
        if up {
            return Some((name, rx, tx));
        }
        if best.is_none() || rx + tx > best.as_ref().map_or(0, |b| b.1 + b.2) {
            best = Some((name, rx, tx, up));
        }
    }
    best.map(|(name, rx, tx, _)| (name, rx, tx))
}

pub fn weekday_short_from_date(date: &str) -> Option<String> {
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let offsets = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let adjusted_year = if month < 3 { year - 1 } else { year };
    let weekday = (adjusted_year + adjusted_year / 4 - adjusted_year / 100
        + adjusted_year / 400
        + offsets[(month - 1) as usize]
        + day as i32)
        .rem_euclid(7);
    Some(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][weekday as usize].to_owned())
}

pub fn lock_user_from_env() -> LockUser {
    let username = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "user".to_owned());
    let mut display_name = String::new();
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let mut fields = line.split(':');
            if fields.next() != Some(username.as_str()) {
                continue;
            }
            let _password = fields.next();
            let _uid = fields.next();
            let _gid = fields.next();
            let gecos = fields.next().unwrap_or("");
            let name = gecos.split(',').next().unwrap_or("").trim();
            if !name.is_empty() {
                display_name = name.to_owned();
            }
            break;
        }
    }
    if display_name.is_empty() {
        display_name = username.clone();
    }
    LockUser::new(username, display_name)
}

pub fn user_card_info() -> (String, String, String) {
    let user = lock_user_from_env();
    let has_gecos = {
        let username = user.username.clone();
        fs::read_to_string("/etc/passwd")
            .map(|passwd| {
                passwd.lines().any(|line| {
                    let mut fields = line.split(':');
                    fields.next() == Some(username.as_str())
                        && fields.nth(3).is_some_and(|gecos| {
                            !gecos.split(',').next().unwrap_or("").trim().is_empty()
                        })
                })
            })
            .unwrap_or(false)
    };
    let subtitle = if has_gecos {
        user.username.clone()
    } else {
        String::new()
    };
    (user.display_name.clone(), subtitle, user.initials.clone())
}

pub fn load_user_avatar() -> Option<std::sync::Arc<bwliss_shell::icons::IconAsset>> {
    let home = std::env::var_os("HOME")?;
    for name in [".face", ".face.icon"] {
        let path = PathBuf::from(&home).join(name);
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(asset) = bwliss_shell::icons::decode_raster_asset(&bytes, 160) {
                return Some(std::sync::Arc::new(asset));
            }
        }
    }
    None
}

pub fn local_utc_offset_secs() -> i32 {
    let output = ProcessCommand::new("date").arg("+%z").output().ok();
    let Some(output) = output.filter(|output| output.status.success()) else {
        return 0;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 5 || !(bytes[0] == b'+' || bytes[0] == b'-') {
        return 0;
    }
    let hours: i32 = text[1..3].parse().unwrap_or(0);
    let minutes: i32 = text[3..5].parse().unwrap_or(0);
    let total = hours * 3600 + minutes * 60;
    if bytes[0] == b'-' {
        -total
    } else {
        total
    }
}

pub fn session_can_hibernate() -> bool {
    fs::read_to_string("/sys/power/state")
        .map(|state| state.split_whitespace().any(|token| token == "disk"))
        .unwrap_or(false)
}

pub fn read_uptime_secs() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|text| text.split('.').next()?.parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn lock_weather_from_info(info: &WeatherInfo) -> LockWeather {
    // Kind bands come from the shared Lucid `kindFor` mapping in
    // `weather_kind`; only the lockscreen kind names are local here.
    let kind = match info.kind() {
        WeatherKind::Clear => "clear",
        WeatherKind::PartlyCloudy => "partly",
        WeatherKind::Cloudy => "cloud",
        WeatherKind::Fog => "fog",
        WeatherKind::Drizzle | WeatherKind::Rain => "rain",
        WeatherKind::Snow => "snow",
        WeatherKind::Thunder => "storm",
    };
    let temp_text = format!("{}°", info.temp_c);
    let description = WeatherReport::desc_for_code(info.code).to_owned();
    let detail = if info.pop > 0 {
        format!("{}% chance of rain", info.pop)
    } else {
        String::new()
    };
    LockWeather {
        temp_text,
        description,
        detail,
        kind: kind.to_owned(),
        night: info.night(),
    }
}

pub fn control_centre_weather_report(info: Option<&WeatherInfo>) -> Option<WeatherReport> {
    let info = info?;
    let mut report = WeatherReport::from_info(info, "");
    let Some(path) = widgets::default_weather_path() else {
        return Some(report);
    };
    let Ok(bytes) = fs::read(&path) else {
        return Some(report);
    };
    if bytes.len() > 256 * 1024 {
        return Some(report);
    }
    let Ok(root) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Some(report);
    };
    let data = root.get("report").unwrap_or(&root);
    if let Some(place) = root
        .get("place")
        .or_else(|| data.get("place"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|place| !place.is_empty())
    {
        report.place = place.to_owned();
    }
    let as_i16 = |value: &serde_json::Value, key: &str| -> Option<i16> {
        value
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.round() as i16)
    };
    if let Some(days) = data.get("days").and_then(serde_json::Value::as_array) {
        for (index, day) in days.iter().take(7).enumerate() {
            let date = day
                .get("date")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let label = if index == 0 {
                "Today".to_owned()
            } else {
                weekday_short_from_date(date).unwrap_or_else(|| date.to_owned())
            };
            let high_c = as_i16(day, "maxC")
                .or_else(|| as_i16(day, "maxc"))
                .unwrap_or(0);
            let high_f = as_i16(day, "maxF")
                .or_else(|| as_i16(day, "maxf"))
                .unwrap_or(32);
            let low_c = as_i16(day, "minC")
                .or_else(|| as_i16(day, "minc"))
                .unwrap_or(0);
            let low_f = as_i16(day, "minF")
                .or_else(|| as_i16(day, "minf"))
                .unwrap_or(32);
            let code = day
                .get("code")
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 999.0) as u16)
                .unwrap_or(0);
            report.days.push(WeatherDay {
                label,
                high_c,
                high_f,
                low_c,
                low_f,
                code,
            });
        }
        if let Some(day) = report.days.first() {
            report.high_c = Some(day.high_c);
            report.high_f = Some(day.high_f);
            report.low_c = Some(day.low_c);
            report.low_f = Some(day.low_f);
        }
    }
    if let Some(hours) = data.get("hours").and_then(serde_json::Value::as_array) {
        for hour in hours.iter().take(8) {
            let time = hour
                .get("time")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let label = time
                .split('T')
                .nth(1)
                .and_then(|clock| clock.get(..2))
                .map(|hh| format!("{hh}:00"))
                .unwrap_or_else(|| time.to_owned());
            let temp_c = as_i16(hour, "tempC")
                .or_else(|| as_i16(hour, "tempc"))
                .unwrap_or(info.temp_c);
            let temp_f = as_i16(hour, "tempF")
                .or_else(|| as_i16(hour, "tempf"))
                .unwrap_or(info.temp_f);
            let code = hour
                .get("code")
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 999.0) as u16)
                .unwrap_or(info.code);
            let is_day = hour
                .get("day")
                .or_else(|| hour.get("isDay"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            report.hours.push(WeatherHour {
                label,
                temp_c,
                temp_f,
                code,
                is_day,
            });
        }
    }
    Some(report)
}

pub fn theme_rgba(rgb: [u8; 3], alpha: f32) -> [f32; 4] {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

pub fn unix_millis_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

pub fn probe_idle_capabilities() -> IdleCapabilities {
    let has_backlight = Path::new(status::BACKLIGHT_ROOT)
        .read_dir()
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false);
    let has_kbd_backlight = Path::new("/sys/class/leds")
        .read_dir()
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("kbd")
            })
        })
        .unwrap_or(false);
    let mut has_battery = false;
    let mut ac_online = None;
    if let Ok(entries) = Path::new(status::POWER_SUPPLY_ROOT).read_dir() {
        for entry in entries.flatten() {
            let path = entry.path();
            let kind = fs::read_to_string(path.join("type"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if kind == "battery" {
                has_battery = true;
            } else if kind == "mains" {
                if let Ok(online) = fs::read_to_string(path.join("online")) {
                    ac_online = Some(online.trim() != "0");
                }
            }
        }
    }
    IdleCapabilities {
        has_backlight,
        has_kbd_backlight,
        has_battery,
        ac_online,
    }
}

pub fn start_window_poller() -> Option<Receiver<Vec<bwliss_shell::kit::KitClient>>> {
    let kit = bwliss_shell::kit::Kit::from_env().ok()?;
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("bwliss-windows".to_owned())
        .spawn(move || loop {
            match kit.clients() {
                Ok(clients) => {
                    if tx.send(clients).is_err() {
                        break;
                    }
                }
                Err(_) => {
                    if tx.send(Vec::new()).is_err() {
                        break;
                    }
                }
            }
            thread::sleep(Duration::from_millis(400));
        });
    match spawned {
        Ok(_) => Some(rx),
        Err(_) => None,
    }
}

pub fn raw_handles(
    conn: &Connection,
    surface: &wl_surface::WlSurface,
) -> (RawDisplayHandle, RawWindowHandle) {
    // SAFETY: both pointers come from live Wayland objects owned by the loop.
    let display = NonNull::new(conn.backend().display_ptr() as *mut std::ffi::c_void)
        .expect("wl_display pointer must be non-null");
    let window = NonNull::new(surface.id().as_ptr() as *mut std::ffi::c_void)
        .expect("wl_surface pointer must be non-null");
    (
        RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display)),
        RawWindowHandle::Wayland(WaylandWindowHandle::new(window)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_look() -> LookConfig {
        LookConfig::load_with_extra(&serde_json::Map::new())
    }

    #[test]
    fn corner_step_is_monotonic_motion_scaled_and_settles_exactly() {
        // Monotonic approach without overshoot from below.
        let mut value = 0.0;
        for _ in 0..30 {
            let next = step_corner_scale(value, 1.5, 0.0083, 1.0, false);
            assert!(next >= value && next <= 1.5, "{value} -> {next}");
            value = next;
        }
        assert!(value > 1.3 && value < 1.5, "value={value}");
        // Settles exactly on the target (no perpetual near-miss).
        for _ in 0..600 {
            value = step_corner_scale(value, 1.5, 0.0083, 1.0, false);
        }
        assert_eq!(value, 1.5);
        // And from above.
        let mut value = 1.5;
        for _ in 0..600 {
            let next = step_corner_scale(value, 0.25, 0.0083, 1.0, false);
            assert!(next <= value && next >= 0.25, "{value} -> {next}");
            value = next;
        }
        assert_eq!(value, 0.25);
        // Scale 2 is slower than 1.0 over the same dt; 0.5 is faster;
        // 1.0 matches the unscaled exponential (no baseline factor).
        let slow = step_corner_scale(0.0, 1.0, 0.016, 2.0, false);
        let normal = step_corner_scale(0.0, 1.0, 0.016, 1.0, false);
        let fast = step_corner_scale(0.0, 1.0, 0.016, 0.5, false);
        assert!(slow < normal && normal < fast, "{slow} {normal} {fast}");
        let expected = 1.0 - (-0.016 * CORNER_ANIM_RATE).exp();
        assert!((normal - expected).abs() < 1e-9);
        // Zero dt never moves (outside snap); settled value stays put.
        assert_eq!(step_corner_scale(0.4, 1.2, 0.0, 1.0, false), 0.4);
        assert_eq!(step_corner_scale(1.0, 1.0, 0.016, 2.0, false), 1.0);
        // Non-finite target keeps current; non-finite current adopts target.
        assert_eq!(step_corner_scale(0.7, f32::NAN, 0.016, 1.0, false), 0.7);
        assert_eq!(
            step_corner_scale(f32::INFINITY, 1.2, 0.016, 1.0, false),
            1.2
        );
    }

    #[test]
    fn corner_step_snaps_under_reduced_motion_and_zero_scale() {
        for (scale, reduced) in [
            (1.0, true),
            (0.0, false),
            (0.01, false),
            (-2.0, false),
            (f32::NAN, false),
            (f32::INFINITY, false),
        ] {
            assert!(
                corner_motion_snap(scale, reduced),
                "scale={scale} reduced={reduced}"
            );
            assert_eq!(
                step_corner_scale(0.2, 1.4, 0.016, scale, reduced),
                1.4,
                "scale={scale} reduced={reduced}"
            );
        }
        assert!(!corner_motion_snap(0.5, false));
        assert!(!corner_motion_snap(1.0, false));
        assert!(!corner_motion_snap(2.0, false));
        // Even a zero dt lands on target when snapping.
        assert_eq!(step_corner_scale(0.2, 1.4, 0.0, 1.0, true), 1.4);
    }

    #[test]
    fn corner_retarget_only_resets_dt_when_settled() {
        assert!(corner_retarget_resets_dt(1.0, 1.0, 0.5));
        // Mid-flight retarget keeps the normal frame delta.
        assert!(!corner_retarget_resets_dt(0.8, 1.0, 0.5));
        // Same target is not a retarget.
        assert!(!corner_retarget_resets_dt(1.0, 1.0, 1.0));
    }

    #[test]
    fn masked_look_equality_ignores_only_the_corner() {
        let base = default_look();
        assert!(looks_equal_except_corner(&base, &base.clone()));
        // Corner-only difference is masked (poll must not reset it).
        let mut cornered = base.clone();
        cornered.corner_scale = base.corner_scale + 0.75;
        assert!(looks_equal_except_corner(&base, &cornered));
        assert!(looks_equal_except_corner(&cornered, &base));
        // Any other field difference is still a real change.
        let mut motioned = base.clone();
        motioned.motion_scale += 0.5;
        assert!(!looks_equal_except_corner(&base, &motioned));
        let mut fonted = base.clone();
        fonted.font_family = "Something Else".to_owned();
        assert!(!looks_equal_except_corner(&base, &fonted));
        let mut punched = base.clone();
        punched.accent_punch += 0.25;
        assert!(!looks_equal_except_corner(&base, &punched));
    }
}
