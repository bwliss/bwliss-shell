// SPDX-License-Identifier: MPL-2.0
//! System info model and read-only system sampling helpers.

use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemInfo {
    pub cpu: f32,
    pub ram: f32,
    pub disk: f32,
    pub temp_c: Option<f32>,
    pub gpu: Option<f32>,
    pub cpu_mhz: Option<f32>,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub disk_free_gb: f32,
    pub disk_total_gb: f32,
    pub gpu_temp_c: Option<f32>,
    /// 1-minute load average (Lucid `Sys.load1`).
    pub load1: f32,
    /// Network throughput in bytes/s (Lucid `Sys.netDown`/`netUp`).
    pub net_down_bps: f32,
    pub net_up_bps: f32,
    /// Ring buffers of the last 60 samples (Lucid `historyLength: 60`),
    /// oldest first, for the graph/network spark lines.
    pub cpu_history: Vec<f32>,
    pub down_history: Vec<f32>,
    pub up_history: Vec<f32>,
    /// Hwmon fans (`/sys/class/hwmon/*/fan*_input`), for Thermals.
    pub fans: Vec<FanInfo>,
}

/// Lucid `Sys.rate`: bytes/s as `1.2 MB/s`, `340 KB/s` or `950 B/s`.
pub fn format_rate(bps: f32) -> String {
    if bps >= 1_048_576.0 {
        let mb = bps / 1_048_576.0;
        if bps >= 10_485_760.0 {
            format!("{mb:.0} MB/s")
        } else {
            format!("{mb:.1} MB/s")
        }
    } else if bps >= 1024.0 {
        format!("{} KB/s", (bps / 1024.0).round() as i64)
    } else {
        format!("{} B/s", bps.max(0.0).round() as i64)
    }
}

// ---------------------------------------------------------------------------
// System readings: pure parsers plus a small read-only sampler
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

impl CpuTimes {
    /// Parses the aggregate `cpu` line of `/proc/stat`.
    pub fn parse_proc_stat(text: &str) -> Option<Self> {
        let line = text
            .lines()
            .find(|line| line.trim_start().starts_with("cpu "))?;
        let mut fields = line.split_whitespace();
        fields.next()?; // "cpu"
        let mut values = [0u64; 8];
        for value in values.iter_mut() {
            let Some(token) = fields.next() else {
                break;
            };
            let Ok(parsed) = token.parse::<u64>() else {
                return None;
            };
            *value = parsed;
        }
        let idle = values[3].saturating_add(values[4]);
        let total = values.iter().copied().fold(0u64, u64::saturating_add);
        if total == 0 {
            return None;
        }
        Some(Self { idle, total })
    }

    pub fn percent_since(self, later: Self) -> Option<f32> {
        let total = later.total.checked_sub(self.total)?;
        if total == 0 {
            return None;
        }
        let idle = later.idle.saturating_sub(self.idle);
        let busy = total.saturating_sub(idle);
        Some((busy as f32 / total as f32).clamp(0.0, 1.0))
    }
}

/// `(total_kb, available_kb)` from `/proc/meminfo`.
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let mut total = None;
    let mut available = None;
    let mut free = None;
    let mut buffers = None;
    let mut cached = None;
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else {
            continue;
        };
        let Some(value) = fields.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key.trim_end_matches(':') {
            "MemTotal" => total = Some(value),
            "MemAvailable" => available = Some(value),
            "MemFree" => free = Some(value),
            "Buffers" => buffers = Some(value),
            "Cached" => cached = Some(value),
            _ => {}
        }
    }
    let total = total?;
    let available =
        available.or_else(|| Some(free? + buffers.unwrap_or(0) + cached.unwrap_or(0)))?;
    Some((total, available.min(total)))
}

/// 1-minute load average from `/proc/loadavg` (Lucid `Sys.load1`).
pub fn parse_loadavg(text: &str) -> Option<f32> {
    text.split_whitespace()
        .next()?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

/// `(rx_bytes, tx_bytes)` summed over real interfaces in `/proc/net/dev`,
/// excluding loopback and virtual bridges (Lucid `Sys.qml` net section).
pub fn parse_net_dev(text: &str) -> Option<(u64, u64)> {
    let mut rx = 0u64;
    let mut tx = 0u64;
    let mut any = false;
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty()
            || name == "lo"
            || name.starts_with("virbr")
            || name.starts_with("docker")
            || name.starts_with("veth")
            || name.starts_with("br-")
        {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() < 9 {
            continue;
        }
        let Ok(r) = fields[0].parse::<u64>() else {
            continue;
        };
        let Ok(t) = fields[8].parse::<u64>() else {
            continue;
        };
        rx = rx.saturating_add(r);
        tx = tx.saturating_add(t);
        any = true;
    }
    any.then_some((rx, tx))
}

fn push_history(history: &mut Vec<f32>, value: f32) {
    if value.is_finite() {
        history.push(value.max(0.0));
        while history.len() > 60 {
            history.remove(0);
        }
    }
}

/// `(used_kb, available_kb, total_kb)` from `df -Pk <mount>`.
pub fn parse_df_pk(text: &str) -> Option<(u64, u64, u64)> {
    for line in text.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let _fs = fields.next()?;
        let total = fields.next()?.parse::<u64>().ok()?;
        let used = fields.next()?.parse::<u64>().ok()?;
        let available = fields.next()?.parse::<u64>().ok()?;
        if total > 0 {
            return Some((used, available, total));
        }
    }
    None
}

pub fn read_text_bounded(path: &Path, max_bytes: u64) -> Option<String> {
    let bytes = read_bounded(path, max_bytes).ok()?;
    String::from_utf8(bytes).ok()
}

/// A small production-only sampler for the System widget. All parsing is
/// available as pure functions above so tests never touch real hardware.

#[derive(Clone, Debug, Default)]
pub struct SystemSampler {
    pub previous_cpu: Option<CpuTimes>,
    pub disk: Option<(Instant, u64, u64, u64)>,
    pub previous_net: Option<(Instant, u64, u64)>,
    pub cpu_history: Vec<f32>,
    pub down_history: Vec<f32>,
    pub up_history: Vec<f32>,
}

impl SystemSampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> SystemInfo {
        let mut info = SystemInfo::default();
        if let Some(stat) = read_text_bounded(Path::new("/proc/stat"), 256 * 1024)
            .and_then(|text| CpuTimes::parse_proc_stat(&text))
        {
            if let Some(previous) = self.previous_cpu {
                if let Some(percent) = previous.percent_since(stat) {
                    info.cpu = percent;
                    push_history(&mut self.cpu_history, percent);
                }
            }
            self.previous_cpu = Some(stat);
        }
        if let Some((total_kb, available_kb)) =
            read_text_bounded(Path::new("/proc/meminfo"), 512 * 1024)
                .and_then(|text| parse_meminfo(&text))
        {
            let used_kb = total_kb.saturating_sub(available_kb);
            info.ram = (used_kb as f32 / total_kb as f32).clamp(0.0, 1.0);
            info.ram_used_gb = used_kb as f32 / 1024.0 / 1024.0;
            info.ram_total_gb = total_kb as f32 / 1024.0 / 1024.0;
        }
        if let Some(mhz) = read_text_bounded(Path::new("/proc/cpuinfo"), 512 * 1024)
            .and_then(|text| parse_cpu_mhz(&text))
        {
            info.cpu_mhz = Some(mhz);
        }
        info.temp_c = read_thermal_celsius();
        info.gpu = read_text_bounded(
            Path::new("/sys/class/drm/card0/device/gpu_busy_percent"),
            64,
        )
        .and_then(|text| text.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .map(|v| (v / 100.0).clamp(0.0, 1.0));

        if let Some(load1) =
            read_text_bounded(Path::new("/proc/loadavg"), 64).and_then(|text| parse_loadavg(&text))
        {
            info.load1 = load1;
        }
        if let Some((rx, tx)) = read_text_bounded(Path::new("/proc/net/dev"), 64 * 1024)
            .and_then(|text| parse_net_dev(&text))
        {
            let now = Instant::now();
            if let Some((stamp, prev_rx, prev_tx)) = self.previous_net {
                let dt = now.duration_since(stamp).as_secs_f32();
                if dt > 0.0 {
                    info.net_down_bps = (rx.saturating_sub(prev_rx) as f32 / dt).max(0.0);
                    info.net_up_bps = (tx.saturating_sub(prev_tx) as f32 / dt).max(0.0);
                    push_history(&mut self.down_history, info.net_down_bps);
                    push_history(&mut self.up_history, info.net_up_bps);
                }
            }
            self.previous_net = Some((now, rx, tx));
        }

        let refresh_disk = match self.disk {
            Some((stamp, _, _, _)) => stamp.elapsed() > Duration::from_secs(5),
            None => true,
        };
        if refresh_disk {
            let configured = configured_disk_mount();
            let picked = match configured.as_deref() {
                Some(path) if !path.is_empty() && path != "auto" => {
                    run_df(path).as_deref().and_then(parse_df_pk)
                }
                _ => {
                    let root = run_df("/").as_deref().and_then(parse_df_pk);
                    let home_path = std::env::var("HOME").ok();
                    let home = home_path
                        .as_deref()
                        .filter(|p| !p.is_empty())
                        .and_then(|p| run_df(p).as_deref().and_then(parse_df_pk));
                    match (root, home) {
                        (Some(r), Some(h)) if r != h => {
                            let r_ratio = r.0 as f64 / r.2.max(1) as f64;
                            let h_ratio = h.0 as f64 / h.2.max(1) as f64;
                            if h_ratio >= r_ratio { Some(h) } else { Some(r) }
                        }
                        (Some(r), _) => Some(r),
                        (None, Some(h)) => Some(h),
                        (None, None) => None,
                    }
                }
            };
            if let Some((used, available, total)) = picked {
                self.disk = Some((Instant::now(), used, available, total));
            }
        }
        if let Some((_, used, available, total)) = self.disk {
            info.disk = (used as f32 / total as f32).clamp(0.0, 1.0);
            info.disk_free_gb = available as f32 / 1024.0 / 1024.0;
            info.disk_total_gb = total as f32 / 1024.0 / 1024.0;
        }
        info.cpu_history = self.cpu_history.clone();
        info.down_history = self.down_history.clone();
        info.up_history = self.up_history.clone();
        info.fans = read_hwmon_fans();
        info
    }
}

fn configured_disk_mount() -> Option<String> {
    let path = configure_system::defaults::default_bwliss_prefs_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    val.get("storageDiskMount")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

/// Bounded hwmon fan scan: each `fan<N>_input` with its `name` chip label.
pub fn read_hwmon_fans() -> Vec<FanInfo> {
    let mut out = Vec::new();
    let Ok(chips) = std::fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    for chip in chips.flatten() {
        let chip_name = read_text_bounded(&chip.path().join("name"), 64)
            .map(|s| bounded_text(s.trim(), 24))
            .unwrap_or_default();
        let Ok(files) = std::fs::read_dir(chip.path()) else {
            continue;
        };
        let mut entries: Vec<_> = files.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("fan") || !name.ends_with("_input") {
                continue;
            }
            let Some(rpm) = read_text_bounded(&entry.path(), 64)
                .and_then(|text| text.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
            else {
                continue;
            };
            let label = read_text_bounded(&chip.path().join(name.replace("_input", "_label")), 128)
                .map(|s| bounded_text(s.trim(), 32))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if chip_name.is_empty() {
                        name.trim_end_matches("_input").to_string()
                    } else {
                        chip_name.clone()
                    }
                });
            let peak_rpm = read_text_bounded(&chip.path().join(name.replace("_input", "_max")), 64)
                .and_then(|text| text.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0);
            out.push(FanInfo {
                name: label,
                rpm,
                peak_rpm,
            });
            if out.len() >= 8 {
                return out;
            }
        }
    }
    out
}

pub fn parse_cpu_mhz(text: &str) -> Option<f32> {
    let mut total = 0.0f64;
    let mut count = 0u32;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim() == "cpu MHz" {
                if let Ok(mhz) = value.trim().parse::<f64>() {
                    if mhz.is_finite() && mhz > 0.0 {
                        total += mhz;
                        count += 1;
                    }
                }
            }
        }
    }
    (count > 0).then(|| (total / f64::from(count)) as f32)
}

pub fn read_thermal_celsius() -> Option<f32> {
    let base = Path::new("/sys/class/thermal");
    let entries = std::fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let temp = read_text_bounded(&entry.path().join("temp"), 64)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite());
        if let Some(millideg) = temp {
            let celsius = millideg / 1000.0;
            if (0.0..150.0).contains(&celsius) {
                return Some(celsius as f32);
            }
        }
    }
    None
}

pub fn run_df(mount: &str) -> Option<String> {
    let output = std::process::Command::new("df")
        .args(["-Pk", "--", mount])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > 64 * 1024 {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Tiny formatting helper kept here so painter and tests agree on plural text.
pub fn plural(count: u32, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}
