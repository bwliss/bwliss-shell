// SPDX-License-Identifier: MPL-2.0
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
        mic_percent: status.mic.as_ref().map(|mic| mic.volume_percent),
        // A capture volume of 0 counts as muted (Lucid shows mic_off).
        mic_muted: status
            .mic
            .as_ref()
            .is_some_and(|mic| mic.muted || mic.volume_percent == 0),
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
    if format == "+%H %M %S %Y %m %d %u" {
        let mut now: libc::time_t = 0;
        let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
        unsafe {
            libc::time(&mut now);
            if libc::localtime_r(&now, tm.as_mut_ptr()).is_null() {
                return None;
            }
            let tm = tm.assume_init();
            let weekday = if tm.tm_wday == 0 { 7 } else { tm.tm_wday };
            return Some(format!(
                "{:02} {:02} {:02} {:04} {:02} {:02} {}",
                tm.tm_hour,
                tm.tm_min,
                tm.tm_sec,
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                weekday
            ));
        }
    }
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

/// Resolve the small circular app avatar (app icon -> desktop entry -> app
/// name). Rich `image-data` / `image-path` payloads are deliberately not
/// resolved here or anywhere else on the card: Lucid has no thumbnail slot,
/// and showing the same picture large duplicated the avatar. Without an app
/// icon the card keeps its tonal initial avatar fallback.
pub fn resolve_notification_icon(
    icons: &mut IconCache,
    notification: &bwliss_shell::notify::Notification,
) -> Option<Arc<IconAsset>> {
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

/// Lucid tooltip durations (`Theme.durShort` enter / `durQuick`
/// exit, motion-scaled) for the libglint `TooltipTracker`.
pub fn tooltip_timing(look: &LookConfig) -> (f32, f32) {
    (look.ms(180.0), look.ms(120.0))
}

/// Panel enter/exit motion, mirroring the notification shade surface
/// (`notify_ui/motion.rs`): entry morphs over `bar_ms(320)` on the
/// emphasized-deceleration curve `(0.05, 0.7, 0.1, 1)` while content
/// fades in only after a `bar_ms(150)` delay over `bar_ms(220)`
/// cubic-out, with a linear-decay `dp(26)` blur over `bar_ms(240)`.
/// Exit is the emphasized-acceleration reverse `(0.3, 0, 0.8, 0.15)`
/// over `bar_ms(220)` with `(1-e)^1.4` content fade and `dp(26)`
/// blur-in. Panels scale about the anchor pill's bottom-centre
/// instead of morphing rects, but timings/easing/fade/blur match.
/// A close begun mid-entry takes the exit branch immediately (the
/// same interruption the notification shade allows), and `done`
/// only fires once the exit timeline has fully elapsed so the
/// caller can destroy the surface after the last exit frame.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn panel_transition_params(
    anchor: Option<Rect>,
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> ((f32, f32), f32, f32, f32, f32, bool, bool) {
    let origin = anchor.map_or((0., 0.), |a| (a.cx(), a.bottom()));
    if reduced {
        return (origin, 1.0, 0.0, 1.0, 0.0, false, closing.is_some());
    }
    let fraction = |elapsed_ms: f32, duration_ms: f32| -> f32 {
        if duration_ms <= 0.0 {
            if elapsed_ms >= 0.0 {
                1.0
            } else {
                0.0
            }
        } else {
            (elapsed_ms / duration_ms).clamp(0.0, 1.0)
        }
    };
    if let Some(closed) = closing {
        let duration_ms = look.bar_ms(220.);
        let elapsed = now.saturating_duration_since(closed).as_secs_f32();
        if elapsed * 1000.0 >= duration_ms {
            return (origin, 0.92, -look.dp(8.), 0.0, 0.0, false, true);
        }
        let progress = crate::render::paint::cubic_bezier_ease(
            fraction(elapsed * 1000.0, duration_ms),
            0.3,
            0.,
            0.8,
            0.15,
        );
        return (
            origin,
            1. - 0.08 * progress,
            -look.dp(8.) * progress,
            (1.0 - progress).clamp(0.0, 1.0).powf(1.4),
            look.dp(26.) * progress,
            true,
            false,
        );
    }
    let morph_ms = look.bar_ms(320.);
    let delay_ms = look.bar_ms(150.);
    let fade_ms = look.bar_ms(220.);
    let elapsed_ms = now.saturating_duration_since(shown).as_secs_f32() * 1000.0;
    if elapsed_ms >= morph_ms.max(delay_ms + fade_ms) {
        return (origin, 1.0, 0.0, 1.0, 0.0, false, false);
    }
    let progress =
        crate::render::paint::cubic_bezier_ease(fraction(elapsed_ms, morph_ms), 0.05, 0.7, 0.1, 1.);
    let fade_t = fraction(elapsed_ms - delay_ms, fade_ms);
    (
        origin,
        0.92 + 0.08 * progress,
        -look.dp(8.) * (1. - progress),
        1.0 - (1.0 - fade_t).powi(3),
        look.dp(26.) * (1.0 - fraction(elapsed_ms, look.bar_ms(240.))),
        true,
        false,
    )
}

/// Whether panel input is settled: false while closing and during
/// the entry morph (matching the notification surface's
/// `input_settled` gate), true once the entry timeline completes.
/// Reduced motion settles immediately unless closing.
pub fn panel_pointer_settled(
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> bool {
    if closing.is_some() {
        return false;
    }
    if reduced {
        return true;
    }
    let total_ms = look.bar_ms(320.).max(look.bar_ms(150.) + look.bar_ms(220.));
    now.saturating_duration_since(shown).as_secs_f32() * 1000.0 >= total_ms
}

/// Panel enter/exit transform with the panel face rect itself
/// morphs at full alpha on entry (as in the notification shade,
/// where the pill face grows immediately while content fades in
/// after the delay) instead of fading with the delayed content.
/// On exit the face fades with the content so the shrink ends
/// invisible rather than snapping out at partial scale. Falls back
/// to the whole-scene transform when no rect matches `face`.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn panel_transition_faced_content(
    scene: Scene,
    face: Rect,
    anchor: Option<Rect>,
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
) -> (Scene, f32, bool, bool) {
    let (origin, scale, dy, opacity, blur, animating, done) =
        panel_transition_params(anchor, shown, closing, now, look, reduced);
    if done {
        return (Scene::new([0.; 4]), 0.0, false, true);
    }
    if !animating {
        return (scene, 0.0, false, false);
    }
    let mut content = scene;
    let face_index = content.rects.iter().position(|rect| {
        (rect.x - face.x).abs() < 1.0
            && (rect.y - face.y).abs() < 1.0
            && (rect.w - face.w).abs() < 1.0
            && (rect.h - face.h).abs() < 1.0
    });
    let Some(face_index) = face_index else {
        let mut frame = Scene::new([0.; 4]);
        frame.append_scaled_transformed(&content, origin, scale, (0., dy), opacity);
        return (frame, blur, true, false);
    };
    let face_rect = content.rects.remove(face_index);
    let mut frame = Scene::new([0.; 4]);
    let face_alpha = if closing.is_some() { opacity } else { 1.0 };
    let fill = [
        face_rect.fill[0],
        face_rect.fill[1],
        face_rect.fill[2],
        face_rect.fill[3] * face_alpha,
    ];
    let fx = origin.0 + (face_rect.x - origin.0) * scale;
    let fy = origin.1 + (face_rect.y - origin.1) * scale + dy;
    let fw = face_rect.w * scale;
    let fh = face_rect.h * scale;
    let fr = face_rect.radii[0] * scale;
    if let Some((width, ink)) = face_rect.border {
        let ink = [ink[0], ink[1], ink[2], ink[3] * face_alpha];
        frame.outlined_round_rect(fx, fy, fw, fh, fr, width, fill, ink);
    } else {
        frame.round_rect(fx, fy, fw, fh, fr, fill);
    }
    frame.append_scaled_transformed(&content, origin, scale, (0., dy), opacity);
    (frame, blur, true, false)
}

/// Control-centre-style panel rect morph (see
/// `control_centre_morph`): the panel rect itself grows/shrinks
/// between the anchor pill and its settled rect (right edge pinned,
/// radius morphing), content stays unscaled and fades in behind a
/// delay, exit is the emphasized-accel reverse. This is the shared
/// enter/exit motion for tray, media dialog and clock dialog panels.
pub(crate) fn popup_morph_origin(
    anchor: Option<Rect>,
    panel: Rect,
    look: &LookConfig,
) -> Option<Rect> {
    if !look.bar.popup_mode {
        return anchor;
    }
    let pill = anchor?;
    let height = if look.bar.popup_notched {
        1.0
    } else {
        pill.h.min(panel.h)
    };
    Some(Rect {
        x: pill.x.clamp(panel.x, panel.right() - 1.0),
        y: if look.bar.position == "bottom" {
            panel.bottom() - height
        } else {
            panel.y
        },
        w: pill.w.min(panel.w),
        h: height,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelRectMorph {
    pub openness: f32,
    pub rect: Rect,
    pub radius: f32,
    pub content_alpha: f32,
    pub blur: f32,
    pub animating: bool,
    pub done: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn panel_rect_morph(
    face: Rect,
    face_radius: f32,
    anchor: Option<Rect>,
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
    overshoot: bool,
) -> PanelRectMorph {
    let fraction = |elapsed_ms: f32, duration_ms: f32| -> f32 {
        if duration_ms <= 0.0 {
            if elapsed_ms >= 0.0 {
                1.0
            } else {
                0.0
            }
        } else {
            (elapsed_ms / duration_ms).clamp(0.0, 1.0)
        }
    };
    let morph_ms = look.bar_ms(360.0);
    let (duration_ms, elapsed_ms) = if let Some(closed) = closing {
        (
            look.bar_ms(200.0),
            now.saturating_duration_since(closed).as_secs_f32() * 1000.0,
        )
    } else {
        (
            morph_ms,
            now.saturating_duration_since(shown).as_secs_f32() * 1000.0,
        )
    };
    if reduced {
        let done = closing.is_some();
        return PanelRectMorph {
            openness: if done { 0.0 } else { 1.0 },
            rect: face,
            radius: face_radius,
            content_alpha: if done { 0.0 } else { 1.0 },
            blur: 0.0,
            animating: false,
            done,
        };
    }
    if closing.is_some() && elapsed_ms >= duration_ms {
        return PanelRectMorph {
            openness: 0.0,
            rect: face,
            radius: face_radius,
            content_alpha: 0.0,
            blur: 0.0,
            animating: false,
            done: true,
        };
    }
    if closing.is_none() && elapsed_ms >= morph_ms.max(look.bar_ms(70.0) + look.bar_ms(180.0)) {
        return PanelRectMorph {
            openness: 1.0,
            rect: face,
            radius: face_radius,
            content_alpha: 1.0,
            blur: 0.0,
            animating: false,
            done: false,
        };
    }
    let linear = fraction(elapsed_ms, duration_ms);
    // Entry may overshoot slightly (y2 > 1) so the panel springs past
    // its settled size and settles back — the dynamic feel; exit
    // clamps. Callers whose visible shape is clipped to the settled
    // panel (media dialog) disable overshoot: the rect would
    // saturate at the settled size mid-flight, freeze there, then
    // pop its border in when the animation ends.
    let p = if closing.is_some() {
        (1.0 - crate::render::paint::cubic_bezier_ease(linear, 0.3, 0.0, 0.8, 0.15)).clamp(0.0, 1.0)
    } else if overshoot {
        crate::render::paint::cubic_bezier_ease(linear, 0.05, 0.7, 0.1, 1.12).max(0.0)
    } else {
        crate::render::paint::cubic_bezier_ease(linear, 0.05, 0.7, 0.1, 1.0).clamp(0.0, 1.0)
    };
    let start = popup_morph_origin(anchor, face, look).unwrap_or(Rect {
        x: face.cx() - face.w * 0.5,
        y: face.y - look.dp(8.0),
        w: face.w,
        h: look.dp(30.0),
    });
    let mix = |from: f32, to: f32| from + (to - from) * p;
    let w = mix(start.w, face.w);
    let h = mix(start.h, face.h);
    let rect = Rect {
        x: mix(start.x + start.w, face.x + face.w) - w,
        y: if look.bar.position == "bottom" {
            mix(start.bottom(), face.bottom()) - h
        } else {
            mix(start.y, face.y)
        },
        w,
        h,
    };
    let radius = mix((start.h * 0.5).min(face_radius), face_radius);
    let content_alpha = if closing.is_some() {
        p.powf(1.4)
    } else {
        let t = fraction(elapsed_ms - look.bar_ms(70.0), look.bar_ms(180.0));
        1.0 - (1.0 - t).powi(3)
    };
    let blur = if closing.is_some() {
        look.dp(16.0) * (1.0 - p)
    } else {
        look.dp(16.0) * (1.0 - fraction(elapsed_ms, look.bar_ms(200.0)))
    };
    PanelRectMorph {
        openness: p,
        rect,
        radius,
        content_alpha,
        blur,
        animating: true,
        done: false,
    }
}

/// Applies [`panel_rect_morph`] to a scene whose panel face rect is
/// `face`: the face is redrawn at the morphing rect/full alpha, the
/// remaining content rides unscaled at `content_alpha`, clipped to
/// the morphing rect. Returns `(frame, blur_radius, animating, done)`.
#[allow(clippy::too_many_arguments)]
pub fn panel_rect_morph_content(
    scene: Scene,
    face: Rect,
    face_radius: f32,
    anchor: Option<Rect>,
    shown: Instant,
    closing: Option<Instant>,
    now: Instant,
    look: &LookConfig,
    reduced: bool,
    overshoot: bool,
) -> (Scene, f32, bool, bool) {
    let morph = panel_rect_morph(
        face,
        face_radius,
        anchor,
        shown,
        closing,
        now,
        look,
        reduced,
        overshoot,
    );
    paint_panel_rect_morph(scene, face, morph)
}

pub(crate) fn paint_panel_rect_morph(
    scene: Scene,
    face: Rect,
    morph: PanelRectMorph,
) -> (Scene, f32, bool, bool) {
    if morph.done {
        return (Scene::new([0.; 4]), 0.0, false, true);
    }
    if !morph.animating {
        return (scene, 0.0, false, false);
    }
    let mut content = scene;
    let face_index = content.rects.iter().position(|rect| {
        (rect.x - face.x).abs() < 1.0
            && (rect.y - face.y).abs() < 1.0
            && (rect.w - face.w).abs() < 1.0
            && (rect.h - face.h).abs() < 1.0
    });
    let mut frame = Scene::new([0.0; 4]);
    if let Some(face_index) = face_index {
        let face_rect = content.rects.remove(face_index);
        let fill = face_rect.fill;
        if let Some((width, ink)) = face_rect.border {
            frame.outlined_round_rect(
                morph.rect.x,
                morph.rect.y,
                morph.rect.w,
                morph.rect.h,
                morph.radius,
                width,
                fill,
                ink,
            );
        } else {
            frame.round_rect(
                morph.rect.x,
                morph.rect.y,
                morph.rect.w,
                morph.rect.h,
                morph.radius,
                fill,
            );
        }
    }
    frame.append_transformed(&content, (0.0, 0.0), morph.content_alpha);
    frame.clip = Some([morph.rect.x, morph.rect.y, morph.rect.w, morph.rect.h]);
    (frame, morph.blur, true, false)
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
        .emoji_surface
        .as_ref()
        .is_some_and(|emoji| surface == emoji.layer.wl_surface())
    {
        SurfaceKind::Emoji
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
        .dock_preview
        .surface
        .as_ref()
        .is_some_and(|state| surface == state.surface.layer.wl_surface())
    {
        SurfaceKind::DockPreview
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
        .widget_popup_surface
        .as_ref()
        .is_some_and(|popups| surface == popups.layer.wl_surface())
    {
        SurfaceKind::WidgetsSheets
    } else if app
        .widget_selection_surface
        .as_ref()
        .is_some_and(|selection| surface == selection.layer.wl_surface())
    {
        SurfaceKind::WidgetsSheets
    } else if app
        .widget_sheets_surface
        .as_ref()
        .is_some_and(|sheets| surface == sheets.layer.wl_surface())
    {
        SurfaceKind::WidgetsSheets
    } else if app
        .widget_surface
        .as_ref()
        .is_some_and(|widgets| surface == widgets.layer.wl_surface())
    {
        SurfaceKind::Widgets
    } else if app
        .launch_bounce
        .as_ref()
        .is_some_and(|bounce| surface == bounce.surface.layer.wl_surface())
    {
        SurfaceKind::LaunchBounce
    } else {
        SurfaceKind::Other
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::notify::{Notification, NotificationImage, Urgency};
    use std::path::{Path, PathBuf};

    fn encode_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let pixels: Vec<u8> = rgba
            .iter()
            .copied()
            .cycle()
            .take((width * height * 4) as usize)
            .collect();
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&pixels).unwrap();
            writer.finish().unwrap();
        }
        out
    }

    fn temp_png(tag: &str, width: u32, height: u32, rgba: [u8; 4]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bwliss-notify-icon-{}-{tag}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("icon.png");
        fs::write(&path, encode_png(width, height, rgba)).unwrap();
        path
    }

    fn base_notification() -> Notification {
        Notification {
            id: 1,
            app_name: "Chat".to_owned(),
            app_icon: None,
            summary: "Message".to_owned(),
            body: "Hello".to_owned(),
            actions: Vec::new(),
            urgency: Urgency::Normal,
            timeout_ms: 0,
            timestamp_ms: 1_000,
            sequence: 1,
            popup: true,
            desktop_entry: None,
            category: None,
            transient: false,
            resident: false,
            image: None,
            image_path: None,
            progress: None,
        }
    }

    fn empty_cache() -> IconCache {
        IconCache::with_search_paths(Vec::new(), Vec::new())
    }

    #[test]
    fn panel_transition_matches_notification_shade_timing() {
        let look = LookConfig::default();
        let shown = Instant::now();
        let at = |ms: f32| shown + Duration::from_millis(ms.max(0.0) as u64);
        let params = |now| panel_transition_params(None, shown, None, now, &look, false);
        // Entry: scale starts at 0.92, content held at zero opacity
        // through the 150ms delay, then cubic-out fade.
        let (_, scale, _, opacity, blur, animating, done) = params(at(0.0));
        assert!(animating && !done);
        assert!((scale - 0.92).abs() < 1e-4);
        assert_eq!(opacity, 0.0);
        assert!(blur > look.dp(25.0));
        let (_, _, _, opacity, _, _, _) = params(at(look.bar_ms(140.0)));
        assert_eq!(opacity, 0.0, "fade must not start before the delay");
        let (_, _, _, opacity, _, animating, _) =
            params(at(look.bar_ms(150.0) + look.bar_ms(110.0)));
        assert!(animating);
        assert!(
            (opacity - 0.875).abs() < 0.02,
            "cubic-out midpoint: {opacity}"
        );
        // The fade (150+220) outlasts the 320ms morph: still
        // animating at 340ms, settled once both have elapsed.
        let (_, scale, dy, opacity, blur, animating, _) = params(at(look.bar_ms(340.0)));
        assert!(animating && opacity > 0.99 && opacity <= 1.0);
        assert!((scale - 1.0).abs() < 1e-4 && dy.abs() < 1e-4 && blur.abs() < 0.1);
        let (_, _, _, _, _, animating, done) =
            params(at(look.bar_ms(150.0) + look.bar_ms(220.0) + 1.0));
        assert!(!animating && !done);
        assert!(panel_pointer_settled(shown, None, at(look.bar_ms(200.0)), &look, false) == false);
        assert!(panel_pointer_settled(
            shown,
            None,
            at(look.bar_ms(150.0) + look.bar_ms(220.0) + 1.0),
            &look,
            false
        ));
    }

    #[test]
    fn panel_transition_exit_completes_before_done_and_interrupts_entry() {
        let look = LookConfig::default();
        let shown = Instant::now();
        let closed = shown + Duration::from_millis(5);
        let at = |ms: f32| closed + Duration::from_millis(ms.max(0.0) as u64);
        let params = |now| panel_transition_params(None, shown, Some(closed), now, &look, false);
        // Exit starts from the settled panel even when the entry was
        // interrupted immediately, and is not done until the full
        // bar_ms(220) exit timeline has elapsed.
        let (_, scale, _, opacity, blur, animating, done) = params(at(0.0));
        assert!(animating && !done);
        assert!((scale - 1.0).abs() < 1e-4 && (opacity - 1.0).abs() < 1e-4 && blur.abs() < 1e-4);
        let (_, _, _, opacity, blur, animating, done) = params(at(look.bar_ms(200.0)));
        assert!(
            animating && !done,
            "exit must visibly finish before destroy"
        );
        assert!(opacity < 0.2 && blur > look.dp(10.0));
        let (_, _, _, opacity, _, animating, done) = params(at(look.bar_ms(219.0)));
        assert!(animating && !done && opacity > 0.0);
        let (_, _, _, opacity, _, animating, done) = params(at(look.bar_ms(221.0)));
        assert!(!animating && done && opacity == 0.0);
        assert!(!panel_pointer_settled(
            shown,
            Some(closed),
            at(0.0),
            &look,
            false
        ));
        // Reduced motion: no entry animation, close is done at once.
        let (_, scale, _, opacity, _, animating, done) =
            panel_transition_params(None, shown, None, at(0.0), &look, true);
        assert!(!animating && !done && scale == 1.0 && opacity == 1.0);
        let (_, _, _, _, _, _, done) =
            panel_transition_params(None, shown, Some(closed), at(0.0), &look, true);
        assert!(done);
        assert!(panel_pointer_settled(shown, None, at(0.0), &look, true));
    }

    #[test]
    fn panel_transition_faced_face_morphs_before_content_fades() {
        let look = LookConfig::default();
        let shown = Instant::now();
        let face = Rect {
            x: 400.0,
            y: 40.0,
            w: 300.0,
            h: 160.0,
        };
        let mut settled = Scene::new([0.0; 4]);
        settled.outlined_round_rect(
            face.x,
            face.y,
            face.w,
            face.h,
            24.0,
            1.0,
            [0.2, 0.2, 0.2, 0.9],
            [1.0, 1.0, 1.0, 0.5],
        );
        settled.text(
            420.0,
            60.0,
            "Panel",
            16.0,
            600,
            [1.0; 4],
            crate::render::FontFamily::Sans,
        );
        // Entry at t=0: face is already visible at 0.92 scale with its
        // full fill alpha, while the delayed content is still zero.
        let (frame, _, animating, done) = panel_transition_faced_content(
            settled.clone(),
            face,
            None,
            shown,
            None,
            shown,
            &look,
            false,
        );
        assert!(animating && !done);
        assert!((frame.rects[0].w - face.w * 0.92).abs() < 0.01);
        assert!((frame.rects[0].fill[3] - 0.9).abs() < 1e-4);
        assert_eq!(frame.texts.first().map_or(0.0, |t| t.color[3]), 0.0);
        // On exit the face fades together with the content so the
        // shrink ends invisible instead of snapping out.
        let closed = shown;
        let mid = closed + Duration::from_millis(look.bar_ms(165.0) as u64);
        let (frame, _, animating, done) = panel_transition_faced_content(
            settled,
            face,
            None,
            shown,
            Some(closed),
            mid,
            &look,
            false,
        );
        assert!(animating && !done);
        assert!(frame.rects[0].fill[3] > 0.0 && frame.rects[0].fill[3] < 0.45);
    }

    #[test]
    fn avatar_icon_ignores_large_image_path() {
        let app_icon = temp_png("app", 48, 48, [255, 0, 0, 255]);
        let large = temp_png("large", 160, 90, [0, 255, 0, 255]);
        let mut notification = base_notification();
        notification.app_icon = Some(app_icon.to_string_lossy().into_owned());
        notification.image_path = Some(format!("file://{}", large.display()));

        let mut icons = empty_cache();
        let avatar = resolve_notification_icon(&mut icons, &notification)
            .expect("app icon still resolves for the avatar");
        assert_eq!(avatar.key.path, app_icon);
        // The rich image-path is never resolved for the card: the avatar
        // above is the only picture a notification card shows.
        assert_ne!(avatar.key.path, large);

        let _ = fs::remove_dir_all(Path::new(&app_icon).parent().unwrap());
        let _ = fs::remove_dir_all(Path::new(&large).parent().unwrap());
    }

    #[test]
    fn avatar_keeps_initial_fallback_when_only_image_data_exists() {
        let mut notification = base_notification();
        notification.image = Some(NotificationImage {
            width: 1,
            height: 1,
            stride: 4,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            premultiplied_rgba: true,
            data: vec![255, 0, 0, 255],
        });
        let mut icons = empty_cache();
        // The card must not duplicate inline image-data as a circular avatar;
        // an empty icon lookup keeps the tonal initial fallback.
        assert!(resolve_notification_icon(&mut icons, &notification).is_none());
    }
}
