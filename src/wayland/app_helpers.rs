// SPDX-License-Identifier: LicenseRef-Unknown
//! Free helpers for commands, dock, clock, notifications and surfaces.

use super::*;

pub fn legacy_command_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    lower.contains("quickshell") || lower.contains("lucid.lumen") || lower.contains("lucidlumen")
}

pub fn is_legacy_command(argv: &[String]) -> bool {
    argv.iter().any(|arg| legacy_command_token(arg))
}

pub fn is_legacy_dock_item(item: &DockItem, pinned: &[PinnedApp]) -> bool {
    if item.pinned {
        if let Some(pin) = pinned.iter().find(|pin| pin.id == item.key) {
            if is_legacy_command(&pin.command) {
                return true;
            }
        }
    }
    let legacy_id = |value: &str| {
        let lower = value.to_ascii_lowercase();
        lower.contains("quickshell")
            || lower.contains("lucid.lumen")
            || lower.contains("lucidlumen")
    };
    legacy_id(&item.key) || legacy_id(&item.name) || item.icon.as_deref().is_some_and(legacy_id)
}

pub fn dock_visually_same(left: &[DockItem], right: &[DockItem]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            a.key == b.key
                && a.name == b.name
                && a.icon == b.icon
                && a.pinned == b.pinned
                && a.running == b.running
                && a.focused == b.focused
        })
}

pub fn dock_snapshot_summary(items: &[DockItem]) -> String {
    let pinned = items.iter().filter(|item| item.pinned).count();
    let running_only = items.len().saturating_sub(pinned);
    format!(
        "dock items: {} total ({} pinned, {} running-only)",
        items.len(),
        pinned,
        running_only
    )
}

pub fn bar_status_from(status: &SystemStatus) -> BarStatus {
    let network_connected = status.network.as_ref().map(|network| network.connected);
    let network_signal = status
        .network
        .as_ref()
        .filter(|network| {
            network.connected && network.kind == bwliss_shell::status::NetworkKind::Wifi
        })
        .map(|network| network.signal);
    let audio_percent = status.audio.as_ref().map(|audio| audio.volume_percent);
    let battery_percent = status
        .battery
        .as_ref()
        .filter(|battery| battery.present)
        .map(|battery| battery.percent);
    let bluetooth = status.bluetooth.as_ref().map(|bluetooth| {
        if !bluetooth.powered {
            BarBluetooth::Off
        } else if bluetooth.connected > 0 {
            BarBluetooth::Connected
        } else {
            BarBluetooth::On
        }
    });
    let audio = status.audio.as_ref().map(|audio| {
        if audio.muted {
            BarAudio::Muted
        } else if audio.volume_percent < 50 {
            BarAudio::Low
        } else {
            BarAudio::Normal
        }
    });
    let battery = status
        .battery
        .as_ref()
        .filter(|battery| battery.present)
        .map(|battery| {
            if battery.charging {
                BarBattery::Charging
            } else if battery.percent >= 90 {
                BarBattery::Full
            } else if battery.percent >= 60 {
                BarBattery::High
            } else if battery.percent >= 25 {
                BarBattery::Medium
            } else {
                BarBattery::Low
            }
        });
    BarStatus {
        network_connected,
        network_signal,
        bluetooth,
        audio,
        audio_percent,
        battery,
        battery_percent,
    }
}

pub fn bar_media_from(status: &SystemStatus) -> Option<BarMedia> {
    status.media.as_ref().map(|media| BarMedia {
        player: media.player.clone(),
        status: media.status,
        title: media.title.clone(),
        artist: media.artist.clone(),
    })
}

/// Player renames only affect the visible pill when both title and artist are
/// empty, so those snapshots do not dirty the bar.
pub fn media_display_changed(left: Option<&BarMedia>, right: Option<&BarMedia>) -> bool {
    match (left, right) {
        (None, None) => false,
        (Some(left), Some(right)) => {
            left.status != right.status
                || left.title != right.title
                || left.artist != right.artist
                || (left.title.trim().is_empty()
                    && left.artist.trim().is_empty()
                    && left.player != right.player)
        }
        _ => true,
    }
}

/// Coarse transition summary for logs: ignores volume steps, battery percent
/// steps and player-name churn, but captures availability, mute/charge state
/// and the visible media track/state.
pub fn status_log_key(status: &SystemStatus) -> String {
    let network = match status.network.as_ref() {
        Some(network) if network.connected => "network=connected",
        Some(_) => "network=offline",
        None => "network=unknown",
    };
    let audio = match status.audio.as_ref() {
        Some(audio) if audio.muted => "audio=muted",
        Some(_) => "audio=on",
        None => "audio=unknown",
    };
    let bluetooth = match status.bluetooth.as_ref() {
        Some(bluetooth) if !bluetooth.powered => "bluetooth=off",
        Some(bluetooth) if bluetooth.connected > 0 => "bluetooth=connected",
        Some(_) => "bluetooth=on",
        None => "bluetooth=unknown",
    };
    let battery = match status.battery.as_ref() {
        Some(battery) if !battery.present => "battery=absent",
        Some(battery) if battery.charging => "battery=charging",
        Some(_) => "battery=discharging",
        None => "battery=unknown",
    };
    let media = match status.media.as_ref() {
        Some(media) => {
            let state = match media.status {
                status::PlaybackState::Playing => "playing",
                status::PlaybackState::Paused => "paused",
            };
            let title = media.title.trim();
            let artist = media.artist.trim();
            let track = match (title.is_empty(), artist.is_empty()) {
                (false, false) => format!("{title} · {artist}"),
                (false, true) => title.to_owned(),
                (true, false) => artist.to_owned(),
                (true, true) => {
                    let player = media.player.trim();
                    if player.is_empty() {
                        "media".to_owned()
                    } else {
                        player.to_owned()
                    }
                }
            };
            format!("media={state} ({track})")
        }
        None => "media=none".to_owned(),
    };
    format!("{network} {audio} {bluetooth} {battery} {media}")
}

pub fn wallpaper_label(snapshot: &WallpaperSnapshot) -> String {
    snapshot
        .current
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "No wallpaper selected".to_owned())
}

pub fn wallpaper_candidate(
    current: Option<&Path>,
    candidates: &[PathBuf],
    direction: i32,
) -> Option<PathBuf> {
    if direction < 0 {
        wallpaper::previous_wallpaper(current, candidates)
    } else {
        wallpaper::next_wallpaper(current, candidates)
    }
}

pub fn wallpaper_script_unavailable_message(script: &Path) -> String {
    if script.as_os_str().is_empty() {
        "Wallpaper script unavailable: no script configured".to_owned()
    } else {
        let name = script
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "set-wallpaper script".to_owned());
        format!("Wallpaper script unavailable: {name}")
    }
}

pub fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

pub fn weekday_short(weekday: u32) -> &'static str {
    match weekday {
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        7 => "Sun",
        _ => "",
    }
}

/// Formats `date "+%H %M %S %Y %m %d %u"` tokens into the legacy bar strings
/// and the full-style clock face for the active look.
pub fn format_clock_fields(tokens: &str, look: &LookConfig) -> Option<(String, String, BarClock)> {
    let parts: Vec<&str> = tokens.split_whitespace().collect();
    if parts.len() < 7 {
        return None;
    }
    let hour24: u32 = parts[0].parse().ok()?;
    let minute: u32 = parts[1].parse().ok()?;
    let second: u32 = parts[2].parse().ok()?;
    let year: u32 = parts[3].parse().ok()?;
    let month: u32 = parts[4].parse().ok()?;
    let day: u32 = parts[5].parse().ok()?;
    let weekday: u32 = parts[6].parse().ok()?;
    if hour24 > 23 || minute > 59 || second > 59 || year < 1970 || !(1..=12).contains(&month) {
        return None;
    }
    if !(1..=31).contains(&day) || !(1..=7).contains(&weekday) {
        return None;
    }
    let legacy_time = format!("{hour24:02}:{minute:02}");
    let legacy_date = format!("{} {} {}", weekday_short(weekday), day, month_short(month));
    let hour_text = if look.bar.clock_24h {
        format!("{hour24:02}")
    } else {
        let hour12 = if hour24 % 12 == 0 { 12 } else { hour24 % 12 };
        hour12.to_string()
    };
    let minute_text = format!("{minute:02}");
    let second_text = format!("{second:02}");
    let ampm = if hour24 < 12 { "AM" } else { "PM" }.to_owned();
    let (day_text, date_text) = match look.bar.clock_date_format.as_str() {
        "numeric" => (String::new(), format!("{month}/{day}/{:02}", year % 100)),
        "short" => (weekday_short(weekday).to_owned(), day.to_string()),
        "long" => (
            weekday_short(weekday).to_owned(),
            format!("{} {}", day, month_short(month)),
        ),
        _ => (
            format!("{},", weekday_short(weekday)),
            format!("{day:02}/{month:02}"),
        ),
    };
    Some((
        legacy_time,
        legacy_date,
        BarClock {
            hour: hour_text,
            minute: minute_text,
            second: second_text,
            ampm,
            day: day_text,
            date: date_text,
            second_odd: second % 2 == 1,
        },
    ))
}

pub fn run_date(format: &str) -> Option<String> {
    let output = ProcessCommand::new("date").arg(format).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim().to_owned();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn resolve_notification_icon(
    icons: &mut IconCache,
    notification: &bwliss_shell::notify::Notification,
) -> Option<Arc<IconAsset>> {
    if let Some(img) = notification.image.as_ref().filter(|img| img.is_valid()) {
        if let Some(asset) = notification_image_asset(img) {
            return Some(asset);
        }
    }
    if let Some(raw_path) = notification.image_path.as_deref() {
        let trimmed = raw_path
            .trim()
            .strip_prefix("file://")
            .unwrap_or(raw_path.trim());
        if !trimmed.is_empty() {
            if let Some(asset) = icons.load(trimmed, 96) {
                return Some(asset);
            }
        }
    }
    if let Some(name) = notification
        .app_icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        if let Some(asset) = icons.load(name, 96) {
            return Some(asset);
        }
    }
    if let Some(entry) = notification
        .desktop_entry
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        if let Some(asset) = icons.load(entry, 96) {
            return Some(asset);
        }
        let lower = entry.to_ascii_lowercase();
        if let Some(asset) = icons.load(&lower, 96) {
            return Some(asset);
        }
    }
    let app = notification.app_name.trim();
    if !app.is_empty() {
        if let Some(asset) = icons.load(app, 96) {
            return Some(asset);
        }
        let slug = app.to_ascii_lowercase().replace(' ', "-");
        if let Some(asset) = icons.load(&slug, 96) {
            return Some(asset);
        }
    }
    None
}

pub fn resolve_notification_thumbnail(
    icons: &mut IconCache,
    notification: &bwliss_shell::notify::Notification,
) -> Option<Arc<IconAsset>> {
    if let Some(image) = notification.image.as_ref().filter(|img| img.is_valid()) {
        if let Some(asset) = notification_image_asset(image) {
            return Some(asset);
        }
    }
    if let Some(raw_path) = notification.image_path.as_deref() {
        let trimmed = raw_path
            .trim()
            .strip_prefix("file://")
            .unwrap_or(raw_path.trim());
        if !trimmed.is_empty() {
            if let Some(asset) = icons.load(trimmed, 320) {
                return Some(asset);
            }
        }
    }
    None
}

pub fn notification_image_asset(
    image: &bwliss_shell::notify::NotificationImage,
) -> Option<Arc<IconAsset>> {
    if image.bits_per_sample != 8 || (image.channels != 3 && image.channels != 4) {
        return None;
    }
    let (w, h, stride, ch) = (
        image.width as usize,
        image.height as usize,
        image.stride as usize,
        image.channels as usize,
    );
    let mut out = vec![0u8; w.checked_mul(h)?.checked_mul(4)?];
    for y in 0..h {
        let row = image.data.get(y.checked_mul(stride)?..)?;
        for x in 0..w {
            let src = row.get(x * ch..x * ch + ch)?;
            let a = if image.has_alpha && ch == 4 {
                src[3]
            } else {
                255
            };
            let dst = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 4];
            if image.premultiplied_rgba && image.has_alpha && ch == 4 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                dst[3] = a;
            } else {
                let af = f32::from(a) / 255.0;
                dst[0] = (f32::from(src[0]) * af).round() as u8;
                dst[1] = (f32::from(src[1]) * af).round() as u8;
                dst[2] = (f32::from(src[2]) * af).round() as u8;
                dst[3] = a;
            }
        }
    }
    IconAsset::from_premultiplied_rgba(image.width, image.height, out)
        .ok()
        .map(Arc::new)
}

pub fn collect_tray_menu_icon_names(entries: &[TrayMenuEntry], out: &mut Vec<String>) {
    for entry in entries {
        if !entry.visible {
            continue;
        }
        if let Some(name) = entry.icon_name.as_deref() {
            if !out.iter().any(|existing| existing == name) {
                out.push(name.to_owned());
            }
        }
        collect_tray_menu_icon_names(&entry.children, out);
    }
}

pub fn panel_transition(
    scene: Scene,
    anchor: Option<Rect>,
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> (Scene, bool, bool) {
    if reduced {
        return (scene, false, closing.is_some());
    }
    let origin = anchor.map_or((0., 0.), |a| (a.cx(), a.bottom()));
    if let Some(closed) = closing {
        let duration = (look.bar_ms(190.) / 1000.).max(0.01);
        let elapsed = now.saturating_duration_since(closed).as_secs_f32();
        if elapsed >= duration {
            return (Scene::new([0.; 4]), false, true);
        }
        let progress =
            crate::render::paint::cubic_bezier_ease(elapsed / duration, 0.3, 0., 0.8, 0.15);
        let mut frame = Scene::new([0.; 4]);
        frame.append_scaled_transformed(
            &scene,
            origin,
            1. - 0.08 * progress,
            (0., -look.dp(8.) * progress),
            1. - progress,
        );
        return (frame.blurred(look.dp(24.) * progress), true, false);
    }
    let duration = (look.ms(280.) / 1000.).max(0.01);
    let elapsed = now.saturating_duration_since(shown).as_secs_f32();
    if elapsed >= duration {
        return (scene, false, false);
    }
    let progress = crate::render::paint::cubic_bezier_ease(elapsed / duration, 0.05, 0.7, 0.1, 1.);
    let mut frame = Scene::new([0.; 4]);
    frame.append_scaled_transformed(
        &scene,
        origin,
        0.92 + 0.08 * progress,
        (0., -look.dp(8.) * (1. - progress)),
        progress,
    );
    (frame.blurred(look.dp(28.) * (1. - progress)), true, false)
}

pub fn surface_kind(app: &App, surface: &wl_surface::WlSurface) -> SurfaceKind {
    if surface == app.bar.layer.wl_surface() {
        SurfaceKind::Bar
    } else if app
        .settings
        .as_ref()
        .is_some_and(|settings| surface == settings.window.wl_surface())
    {
        SurfaceKind::Settings
    } else if app
        .launcher
        .as_ref()
        .is_some_and(|launcher| surface == launcher.layer.wl_surface())
    {
        SurfaceKind::Launcher
    } else if app
        .dock_surface
        .as_ref()
        .is_some_and(|dock| surface == dock.layer.wl_surface())
    {
        SurfaceKind::Dock
    } else if app
        .dock_visualiser_surface
        .as_ref()
        .is_some_and(|strip| surface == strip.layer.wl_surface())
    {
        SurfaceKind::DockVisualiser
    } else if app
        .dock_menu
        .as_ref()
        .is_some_and(|menu| surface == menu.surface.layer.wl_surface())
    {
        SurfaceKind::DockMenu
    } else if app
        .notify_surface
        .as_ref()
        .is_some_and(|notify| surface == notify.layer.wl_surface())
    {
        SurfaceKind::Notifications
    } else if app
        .tray_surface
        .as_ref()
        .is_some_and(|tray| surface == tray.layer.wl_surface())
    {
        SurfaceKind::Tray
    } else if app
        .shot_card
        .as_ref()
        .is_some_and(|card| surface == card.layer.wl_surface())
    {
        SurfaceKind::ShotCard
    } else if app
        .media_dialog
        .as_ref()
        .is_some_and(|dialog| surface == dialog.layer.wl_surface())
    {
        SurfaceKind::MediaDialog
    } else if app
        .clock_dialog
        .as_ref()
        .is_some_and(|dialog| surface == dialog.layer.wl_surface())
    {
        SurfaceKind::ClockDialog
    } else if app
        .control_centre
        .as_ref()
        .is_some_and(|centre| surface == centre.layer.wl_surface())
    {
        SurfaceKind::ControlCentre
    } else if app
        .session_menu
        .as_ref()
        .is_some_and(|menu| surface == menu.surface.layer.wl_surface())
    {
        SurfaceKind::Session
    } else if app
        .overview_overlay
        .as_ref()
        .is_some_and(|overlay| surface == overlay.surface.layer.wl_surface())
    {
        SurfaceKind::Overview
    } else if app
        .switcher_overlay
        .as_ref()
        .is_some_and(|overlay| surface == overlay.surface.layer.wl_surface())
    {
        SurfaceKind::Switcher
    } else if app
        .lockscreen
        .as_ref()
        .is_some_and(|screen| screen.surface.matches_wl(surface))
    {
        SurfaceKind::Lockscreen
    } else if app
        .osd
        .as_ref()
        .is_some_and(|osd| surface == osd.layer.wl_surface())
    {
        SurfaceKind::Osd
    } else if app
        .polkit_surface
        .as_ref()
        .is_some_and(|polkit| surface == polkit.layer.wl_surface())
    {
        SurfaceKind::Polkit
    } else if app
        .screenshot
        .as_ref()
        .is_some_and(|shot| surface == shot.layer.wl_surface())
    {
        SurfaceKind::Screenshot
    } else if app
        .pin_surface
        .as_ref()
        .is_some_and(|pins| surface == pins.layer.wl_surface())
    {
        SurfaceKind::Pins
    } else if app
        .widget_surface
        .as_ref()
        .is_some_and(|widgets| surface == widgets.layer.wl_surface())
    {
        SurfaceKind::Widgets
    } else {
        SurfaceKind::Other
    }
}
