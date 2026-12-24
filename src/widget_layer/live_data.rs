// SPDX-License-Identifier: LicenseRef-Unknown
//! Pure widget data mapping, polling cadence and read-only cache helpers.
use super::*;

// ---------------------------------------------------------------------------
// Live data scheduling helpers (pure and injectable for tests)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetWeatherStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl WidgetWeatherStamp {
    pub fn from_metadata(meta: &std::fs::Metadata) -> Self {
        Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        }
    }
}

pub struct WidgetPollState {
    any_seconds: bool,
    last_minute: i64,
    last_second: i64,
    last_system: Instant,
    last_weather: Instant,
    last_github: Instant,
    pub weather_stamp: Option<WidgetWeatherStamp>,
}

impl WidgetPollState {
    pub fn new(
        now: Instant,
        unix_secs: i64,
        any_seconds: bool,
        weather_stamp: Option<WidgetWeatherStamp>,
    ) -> Self {
        let minute = unix_secs.div_euclid(60);
        Self {
            any_seconds,
            last_minute: minute,
            last_second: unix_secs,
            last_system: now,
            last_weather: now,
            last_github: now,
            weather_stamp,
        }
    }

    /// True when the local wall clock crossed a minute (or a second when any
    /// clock widget displays seconds).
    pub fn clock_due(&mut self, unix_secs: i64) -> bool {
        if self.any_seconds {
            if unix_secs != self.last_second {
                self.last_second = unix_secs;
                self.last_minute = unix_secs.div_euclid(60);
                true
            } else {
                false
            }
        } else {
            let minute = unix_secs.div_euclid(60);
            if minute != self.last_minute {
                self.last_minute = minute;
                self.last_second = unix_secs;
                true
            } else {
                false
            }
        }
    }

    pub fn system_due(&mut self, now: Instant) -> bool {
        let due = now
            .checked_duration_since(self.last_system)
            .is_some_and(|elapsed| elapsed >= WIDGET_SYSTEM_INTERVAL);
        if due {
            self.last_system = now;
        }
        due
    }

    pub fn weather_check_due(&mut self, now: Instant) -> bool {
        let due = now
            .checked_duration_since(self.last_weather)
            .is_some_and(|elapsed| elapsed >= WIDGET_WEATHER_INTERVAL);
        if due {
            self.last_weather = now;
        }
        due
    }

    /// GitHub's refresh cadence (Lucid uses 30 minutes).
    pub fn github_due(&mut self, now: Instant) -> bool {
        let due = now
            .checked_duration_since(self.last_github)
            .is_some_and(|elapsed| elapsed >= WIDGET_GITHUB_INTERVAL);
        if due {
            self.last_github = now;
        }
        due
    }

    /// Records a newly observed weather cache stamp; true only when it changed.
    pub fn weather_changed(&mut self, stamp: Option<WidgetWeatherStamp>) -> bool {
        if self.weather_stamp != stamp {
            self.weather_stamp = stamp;
            true
        } else {
            false
        }
    }
}

pub fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Replaces `slot` only when the new value differs; returns whether it did.
pub fn replace_if_changed<T: PartialEq>(slot: &mut T, next: T) -> bool {
    if *slot != next {
        *slot = next;
        true
    } else {
        false
    }
}

/// Maps the shell's status media snapshot into the widget model. Album art,
/// accent extraction and progress are not available from `playerctl` here.
pub fn media_from_status(media: Option<&MediaStatus>) -> Option<MediaInfo> {
    let media = media?;
    let artist = if media.artist.trim().is_empty() && !media.player.trim().is_empty() {
        media.player.clone()
    } else {
        media.artist.clone()
    };
    Some(MediaInfo {
        title: media.title.clone(),
        artist,
        playing: media.status == PlaybackState::Playing,
        position_secs: media.position_ms.map_or(0.0, |ms| ms as f64 / 1000.0),
        duration_secs: media.length_ms.map_or(0.0, |ms| ms as f64 / 1000.0),
        art_source: media.art_url.clone(),
        accent_rgb: None,
        can_previous: true,
        can_next: true,
    })
}

pub fn battery_from_status(battery: Option<&BatteryStatus>) -> Option<BatteryInfo> {
    let battery = battery?;
    if !battery.present {
        return None;
    }
    Some(BatteryInfo {
        percent: battery.percent,
        charging: battery.charging,
        state: if battery.charging {
            bwliss_shell::widgets::BatteryState::Charging
        } else {
            bwliss_shell::widgets::BatteryState::Unknown
        },
        present: true,
        ..BatteryInfo::default()
    })
}

/// Network detail model from the shared status snapshot. Address, gateway,
/// VPN and internet-reachability are not collected by Bwliss's status
/// worker yet, so they stay empty and the painter omits those facts.
/// With `wifi_hide_name` the SSID never reaches the widget model: the
/// connection reads as the bare status, matching the control centre.
pub fn network_from_status(
    network: Option<&NetworkStatus>,
    wifi_hide_name: bool,
) -> Option<NetworkInfo> {
    let network = network?;
    if !network.connected {
        return None;
    }
    let is_wifi = matches!(network.kind, bwliss_shell::status::NetworkKind::Wifi);
    Some(NetworkInfo {
        connection: if wifi_hide_name && is_wifi {
            "Connected".to_owned()
        } else {
            network.label.clone()
        },
        wifi: matches!(network.kind, bwliss_shell::status::NetworkKind::Wifi),
        signal: Some(network.signal),
        ..NetworkInfo::default()
    })
}

/// Quick-toggle states (Lucid `TogglesWidget.info`) from status + shell
/// flags: DND snapshot, keep-awake idle flag, dark color mode and the
/// night-light state (tracked by the control centre; default off here).
pub fn toggles_from_status(
    status: &SystemStatus,
    dnd: bool,
    keep_awake: bool,
    dark_mode: bool,
    night_light_on: bool,
    wifi_hide_name: bool,
) -> Vec<ToggleInfo> {
    let wifi_on = status.wifi_enabled.unwrap_or(false);
    let ssid = status
        .network
        .as_ref()
        .filter(|n| matches!(n.kind, bwliss_shell::status::NetworkKind::Wifi))
        .map(|n| n.label.clone())
        .unwrap_or_default();
    let bt = status.bluetooth.as_ref();
    let bt_on = bt.map(|b| b.powered).unwrap_or(false);
    let bt_count = bt.map(|b| b.connected).unwrap_or(0);
    let audio = status.audio.as_ref();
    let mic = status.mic.as_ref();
    let info = |key: &'static str, icon: &'static str, on: bool, state: String| ToggleInfo {
        key,
        icon,
        label: bwliss_shell::widgets::toggle_label(key),
        on,
        state,
    };
    vec![
        info(
            "wifi",
            if wifi_on { "wifi" } else { "wifi_off" },
            wifi_on,
            if !wifi_on {
                "Off".into()
            } else if ssid.is_empty() {
                "On".into()
            } else if wifi_hide_name {
                "Connected".into()
            } else {
                ssid
            },
        ),
        info(
            "bluetooth",
            if !bt_on {
                "bluetooth_disabled"
            } else if bt_count > 0 {
                "bluetooth_connected"
            } else {
                "bluetooth"
            },
            bt_on,
            if bt.is_none() {
                "No adapter".into()
            } else if !bt_on {
                "Off".into()
            } else if bt_count > 0 {
                format!("{bt_count} connected")
            } else {
                "On".into()
            },
        ),
        info(
            "dnd",
            "do_not_disturb_on",
            dnd,
            if dnd { "On" } else { "Off" }.into(),
        ),
        info(
            "awake",
            "coffee",
            keep_awake,
            if keep_awake { "On" } else { "Off" }.into(),
        ),
        info(
            "dark",
            if dark_mode { "dark_mode" } else { "light_mode" },
            dark_mode,
            if dark_mode { "On" } else { "Off" }.into(),
        ),
        info(
            "nightlight",
            "nightlight",
            night_light_on,
            if night_light_on { "On" } else { "Off" }.into(),
        ),
        info(
            "sound",
            if audio.is_some_and(|a| a.muted) {
                "volume_off"
            } else {
                "volume_up"
            },
            audio.is_some_and(|a| !a.muted),
            match audio {
                Some(a) if a.muted => "Muted".into(),
                Some(a) => format!("{}%", a.volume_percent),
                None => "Off".into(),
            },
        ),
        info(
            "mic",
            if mic.is_some_and(|a| a.muted) {
                "mic_off"
            } else {
                "mic"
            },
            mic.is_some_and(|a| !a.muted),
            match mic {
                Some(a) if a.muted => "Muted".into(),
                Some(_) => "On".into(),
                None => "Off".into(),
            },
        ),
    ]
}

/// Hex colour for a PaletteCopy target id: 0..6 are the six roles, 100+i
/// walks the accent tonal ramp, 200+fi*8+si walks a scheme family.
pub fn palette_hex_for(theme: &ThemePalette, id: usize) -> Option<String> {
    let rgb = if id < 6 {
        let secondary_fill = lucid_container_fill(
            theme.secondary,
            lucid_tone_of(theme.secondary_container),
            0.22,
        );
        let tertiary_fill = lucid_container_fill(
            theme.tertiary,
            lucid_tone_of(theme.tertiary_container),
            0.22,
        );
        [
            theme.primary,
            secondary_fill,
            tertiary_fill,
            theme.primary_container,
            theme.surface_container_highest,
            theme.error,
        ][id]
    } else if id >= 100 && id < 100 + PALETTE_TONES.len() {
        lucid_at_tone(theme.primary, PALETTE_TONES[id - 100])
    } else if id >= 200 {
        let rel = id - 200;
        let (fi, si) = (rel / 8, rel % 8);
        if fi >= 4 || si >= PALETTE_SCHEME_STEPS.len() {
            return None;
        }
        let light = lucid_tone_of(theme.surface) > 50.0;
        let seed = [
            theme.primary,
            lucid_secondary(theme),
            lucid_tertiary(theme, light),
            theme.error,
        ][fi];
        lucid_at_tone(seed, PALETTE_SCHEME_STEPS[si])
    } else {
        return None;
    };
    Some(rgb_to_hex(rgb))
}

/// Launcher query prefix for a Search widget mode (`""` opens plain).
pub fn launcher_query_for_search_mode(mode: &str) -> &'static str {
    match mode {
        "web" => "?",
        "emoji" => ":",
        "clipboard" => ">clip",
        "wallpaper" => ">wallpaper",
        "command" => ">",
        _ => "",
    }
}

/// Next photo frame index for PhotoNext: the click-through override when
/// present, otherwise the rotating pick, advanced by one (wrapping).
pub fn next_photo_index(
    count: usize,
    now_secs: i64,
    every_minutes: u32,
    current_override: Option<usize>,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let current = current_override
        .map(|index| index % count)
        .unwrap_or_else(|| photo_pick(count, now_secs, every_minutes));
    Some((current + 1) % count)
}

/// Flips one todo item, returning the updated list (Lucid `items` order).
pub fn todo_toggled(items: Vec<TodoItem>, at: usize) -> Option<Vec<TodoItem>> {
    let mut items = items;
    let item = items.get_mut(at)?;
    item.done = !item.done;
    Some(items)
}

/// Pushes one todo item to the back of the list (Lucid "later").
pub fn todo_later(items: Vec<TodoItem>, at: usize) -> Option<Vec<TodoItem>> {
    let mut items = items;
    if at >= items.len() {
        return None;
    }
    let item = items.remove(at);
    items.push(item);
    Some(items)
}

/// Dock pinned apps as shortcut-widget entries.
pub fn shortcuts_from_pinned(pinned: &[bwliss_shell::dock::PinnedApp]) -> Vec<ShortcutApp> {
    pinned
        .iter()
        .map(|app| ShortcutApp {
            name: app.name.clone(),
            icon: app.icon.clone(),
            app_id: app.app_id.clone(),
        })
        .collect()
}

/// Pure parser for Lucid's cached GitHub answer (`~/.cache/lucid/github-<user>.json`).
pub fn parse_cached_github(bytes: &[u8], user: &str) -> Option<GithubStatus> {
    if user.trim().is_empty() {
        return None;
    }
    let status = GithubStatus::from_answer(bytes, user);
    matches!(status, GithubStatus::Ready(_)).then_some(status)
}

/// Read-only, bounded cache lookup for one GitHub widget user. Never fetches
/// from the network and never writes the cache.
pub fn load_cached_github_from(path: &Path, user: &str) -> Option<GithubStatus> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_GITHUB_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    std::fs::File::open(path)
        .ok()?
        .take(MAX_GITHUB_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_GITHUB_BYTES {
        return None;
    }
    parse_cached_github(&bytes, user)
}

pub fn cached_github_path(user: &str) -> Option<PathBuf> {
    let user = sanitize_github_user(user);
    if user.is_empty() {
        return None;
    }
    let base = if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            path
        } else {
            cache_base_home()?
        }
    } else {
        cache_base_home()?
    };
    Some(
        base.join("lucid")
            .join(format!("github-{}.json", user.to_ascii_lowercase())),
    )
}

/// Pure action target helper for the future wayland glue: only GitHub profile
/// actions have a well-defined external URL in Lucid. Clock/Weather/Glance/
/// SystemMetric actions are shell surfaces the glue handles directly.
pub fn widget_action_url(uid: &str, action: WidgetAction, board: &WidgetBoard) -> Option<String> {
    match action {
        WidgetAction::GithubProfile => {
            let instance = board.instance(uid)?;
            if instance.kind != WidgetKind::Github {
                return None;
            }
            let user = instance.opts.user.trim();
            valid_github_user(user).then(|| format!("https://github.com/{user}"))
        }
        _ => None,
    }
}

/// Opens the widget's GitHub profile with `xdg-open`, detached and without
/// blocking the render loop. Returns false for invalid users or spawn errors.
pub fn open_github_profile(uid: &str, board: &WidgetBoard) -> bool {
    let Some(url) = widget_action_url(uid, WidgetAction::GithubProfile, board) else {
        return false;
    };
    Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

pub fn load_cached_github_for_board(board: &WidgetBoard) -> Option<GithubStatus> {
    for instance in &board.instances {
        if instance.kind != bwliss_shell::widgets::WidgetKind::Github {
            continue;
        }
        let user = instance.opts.user.trim();
        if user.is_empty() {
            continue;
        }
        let Some(path) = cached_github_path(user) else {
            continue;
        };
        if let Some(status) = load_cached_github_from(&path, user) {
            return Some(status);
        }
    }
    None
}
