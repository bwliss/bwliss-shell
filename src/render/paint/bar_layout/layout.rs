// SPDX-License-Identifier: MPL-2.0
//! Full bar layout engine: clock, system, tray, placement and hit testing.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockToken {
    Hour,
    Colon,
    Minute,
    SecondsColon,
    Seconds,
    Ampm,
}

pub fn clock_tokens(look: &LookConfig) -> Vec<(ClockToken, f32, f32, f32)> {
    // (token, font size, left padding, tracking)
    let stacked = look.bar.clock_style == "stacked";
    let main_size = look.bar_fs(if stacked { 12.0 } else { 13.5 });
    let small_size = look.bar_fs(12.0);
    let mut out = vec![
        (ClockToken::Hour, main_size, 0.0, 0.2),
        (ClockToken::Colon, main_size, 0.0, 0.2),
        (ClockToken::Minute, main_size, 0.0, 0.2),
    ];
    if look.bar.clock_show_seconds {
        if look.bar.clock_date_format != "numeric" {
            out.push((ClockToken::SecondsColon, small_size, 0.0, 0.2));
            out.push((ClockToken::Seconds, small_size, 0.0, 0.2));
        } else {
            out.push((ClockToken::Seconds, small_size, look.bar_dp(2.0), 0.2));
        }
    }
    if !look.bar.clock_24h {
        out.push((ClockToken::Ampm, small_size, look.bar_dp(4.0), 0.2));
    }
    out
}

pub fn clock_token_text(clock: &BarClock, token: ClockToken) -> &str {
    match token {
        ClockToken::Hour => &clock.hour,
        ClockToken::Colon => ":",
        ClockToken::Minute => &clock.minute,
        ClockToken::SecondsColon => ":",
        ClockToken::Seconds => &clock.second,
        ClockToken::Ampm => &clock.ampm,
    }
}

pub fn clock_time_row_width(look: &LookConfig, clock: &BarClock) -> f32 {
    let stacked = look.bar.clock_style == "stacked";
    let main_size = look.bar_fs(if stacked { 12.0 } else { 13.5 });
    let small_size = look.bar_fs(12.0);
    clock_tokens(look)
        .into_iter()
        .map(|(token, _size, pad, tracking)| {
            let size = match token {
                ClockToken::Hour | ClockToken::Colon | ClockToken::Minute => main_size,
                ClockToken::SecondsColon | ClockToken::Seconds | ClockToken::Ampm => small_size,
            };
            pad + full_text_width(clock_token_text(clock, token), size, tracking)
        })
        .sum()
}

pub fn clock_date_visible(look: &LookConfig) -> bool {
    look.bar.clock_show_date
}

/// Advance past the weekday token, including the gap before the date.
/// Uses the measured Display-face advance rather than `full_text_width`,
/// whose estimate let the date start under the weekday's last glyph.
pub fn clock_day_advance(look: &LookConfig, clock: &BarClock, size: f32) -> f32 {
    if clock.day.trim().is_empty() {
        return 0.0;
    }
    glint::desktop_widgets::text_width(&clock.day, size, 700)
        + 0.2 * clock.day.chars().count() as f32
        + look.bar_dp(3.0)
}

pub fn clock_date_width(look: &LookConfig, clock: &BarClock) -> f32 {
    if !clock_date_visible(look) {
        return 0.0;
    }
    let stacked = look.bar.clock_style == "stacked";
    let size = if stacked {
        look.bar_fs(10.0)
    } else {
        look.bar_fs(12.5)
    };
    let date_w = full_text_width(&clock.date, size, 0.2);
    clock_day_advance(look, clock, size) + date_w
}

pub fn clock_weather_width(look: &LookConfig, weather: Option<&WeatherInfo>) -> Option<f32> {
    if !look.bar.clock_show_weather {
        return None;
    }
    let weather = weather?;
    // Mirrors the oversized draw in `paint_full_clock::draw_weather`.
    let icon = look.bar_dp(20.0) * 1.18;
    let gap = look.bar_dp(3.0);
    let size = look.bar_fs(13.5);
    let temp = weather.temp_text(look.bar.units != "imperial");
    Some(icon + gap + full_text_width(&temp, size, 0.2))
}

pub fn clock_row_width(look: &LookConfig, clock: &BarClock, weather: Option<&WeatherInfo>) -> f32 {
    let style = look.bar.clock_style.as_str();
    let time_w = clock_time_row_width(look, clock);
    let date_w = clock_date_width(look, clock);
    let weather_w = clock_weather_width(look, weather);
    let row_gap = look.bar_dp(8.0);
    let weather_part = weather_w.map_or(0.0, |w| row_gap + w);
    match style {
        "stacked" => {
            let stack_w = time_w.max(date_w);
            stack_w + weather_part
        }
        "inline" => {
            let mut w = time_w;
            if look.bar.clock_show_date {
                w += row_gap + look.bar_dp(3.0) + row_gap + date_w;
            }
            w + weather_part
        }
        _ => {
            // Accent face: date row, accent time chip, weather row.
            let date_part = if look.bar.clock_show_date {
                date_w + row_gap
            } else {
                0.0
            };
            let chip_w = time_w + look.bar_dp(17.0);
            date_part + chip_w + weather_part
        }
    }
}

/// Builds the visible system-bar groups and places them relative to `x = 0`.
pub fn system_layout_parts(
    look: &LookConfig,
    status: &BarStatus,
    keyboard_layout: Option<&str>,
    cy: f32,
) -> (f32, Vec<SystemPart>) {
    let mut groups: Vec<Vec<SystemPartKind>> = Vec::new();
    let mut widths: Vec<f32> = Vec::new();
    let mut heights: Vec<f32> = Vec::new();

    if look.bar.show_kb_layout {
        if let Some(label) = keyboard_layout.map(str::trim).filter(|s| !s.is_empty()) {
            let size = look.bar_fs(12.0);
            let text_w = full_text_width(label, size, 0.2);
            let w = text_w + look.bar_dp(10.0);
            let h = look.bar_dp(20.0);
            groups.push(vec![SystemPartKind::KeyboardLayout]);
            widths.push(w);
            heights.push(h);
        }
    }
    if look.bar.has_system_item("wifi") {
        let size = look.bar_dp(17.0);
        groups.push(vec![SystemPartKind::Wifi {
            connected: status.network_connected,
            signal: status.network_signal,
        }]);
        widths.push(size);
        heights.push(size);
    }
    if look.bar.has_system_item("bluetooth") {
        if let Some(state @ (BarBluetooth::On | BarBluetooth::Connected)) = status.bluetooth {
            let size = look.bar_dp(16.0);
            groups.push(vec![SystemPartKind::Bluetooth { state }]);
            widths.push(size);
            heights.push(size);
        }
    }
    if look.bar.has_system_item("volume") {
        let icon = look.bar_dp(17.0);
        let state = status.audio;
        let show_level = state != Some(BarAudio::Muted)
            && look.bar.has_system_item("level")
            && status.audio_percent.is_some()
            && state.is_some();
        let mut parts = vec![SystemPartKind::Volume { state }];
        let mut w = icon;
        if show_level {
            let percent = status.audio_percent.unwrap_or(0);
            let text_w = full_text_width(&percent.to_string(), look.bar_fs(12.0), 0.2);
            w += look.bar_dp(3.0) + text_w;
            parts.push(SystemPartKind::VolumeLevel { percent });
        }
        groups.push(parts);
        widths.push(w);
        heights.push(icon);
    }
    if look.bar.has_system_item("mic") {
        let size = look.bar_dp(16.0);
        groups.push(vec![SystemPartKind::Mic]);
        widths.push(size);
        heights.push(size);
    }
    if look.bar.has_system_item("battery") {
        if let (Some(battery), Some(percent)) = (status.battery, status.battery_percent) {
            let charging = battery == BarBattery::Charging;
            let low = percent <= 20 && !charging;
            let w = look.bar_dp(30.0);
            let h = look.bar_dp(15.0);
            groups.push(vec![SystemPartKind::Battery {
                percent,
                charging,
                low,
            }]);
            widths.push(w);
            heights.push(h);
        }
    }

    let spacing = look.bar_dp(10.0);
    let mut parts = Vec::new();
    let mut x = 0.0;
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            x += spacing;
        }
        let w = widths[i];
        let h = heights[i];
        let group_rect = Rect {
            x,
            y: cy - h * 0.5,
            w,
            h,
        };
        match group.as_slice() {
            [SystemPartKind::Volume { state }] => {
                let icon_w = look.bar_dp(17.0);
                parts.push(SystemPart {
                    kind: SystemPartKind::Volume { state: *state },
                    rect: Rect {
                        x,
                        y: cy - h * 0.5,
                        w: icon_w,
                        h,
                    },
                    group: group_rect,
                });
            }
            [SystemPartKind::Volume { state }, SystemPartKind::VolumeLevel { percent }] => {
                let icon_w = look.bar_dp(17.0);
                let gap = look.bar_dp(3.0);
                let percent = *percent;
                parts.push(SystemPart {
                    kind: SystemPartKind::Volume { state: *state },
                    rect: Rect {
                        x,
                        y: cy - h * 0.5,
                        w: icon_w,
                        h,
                    },
                    group: group_rect,
                });
                let level_x = x + icon_w + gap;
                parts.push(SystemPart {
                    kind: SystemPartKind::VolumeLevel { percent },
                    rect: Rect {
                        x: level_x,
                        y: cy - h * 0.5,
                        w: (x + w - level_x).max(0.0),
                        h,
                    },
                    group: group_rect,
                });
            }
            [kind] => parts.push(SystemPart {
                kind: kind.clone(),
                rect: group_rect,
                group: group_rect,
            }),
            _ => {}
        }
        x += w;
    }
    (x, parts)
}

pub fn full_system_width(
    look: &LookConfig,
    status: &BarStatus,
    keyboard_layout: Option<&str>,
) -> f32 {
    let (content_w, _) = system_layout_parts(look, status, keyboard_layout, 0.0);
    content_w + look.bar_dp(16.0) * 2.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullModuleKey {
    Start,
    Workspaces,
    Media,
    Tray,
    Clock,
    Notifications,
    System,
    Window,
    Apps,
    Privacy,
    Power,
}

impl FullModuleKey {
    /// The `barLayout` id Lucid arranges this module by.
    pub fn id(self) -> &'static str {
        match self {
            FullModuleKey::Start => "start",
            FullModuleKey::Workspaces => "workspaces",
            FullModuleKey::Media => "media",
            FullModuleKey::Tray => "tray",
            FullModuleKey::Clock => "clock",
            FullModuleKey::Notifications => "notifications",
            FullModuleKey::System => "system",
            FullModuleKey::Window => "window",
            FullModuleKey::Apps => "apps",
            FullModuleKey::Privacy => "privacy",
            FullModuleKey::Power => "power",
        }
    }
}

/// Which arranged zone a module sits in (`barZones`: left, centre, right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarZone {
    Left,
    Center,
    Right,
}

/// One present module's placed rect in bar-surface coordinates, with the
/// join state Lucid's `placeGroup`/`joinedLeftOf`/`joinedRightOf` compute
/// for it. `meet_left`/`meet_right` mark a notch module whose side curves
/// into the screen edge (`barNotchEdge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModulePlacement {
    pub key: FullModuleKey,
    pub rect: Rect,
    pub zone: BarZone,
    pub join_left: bool,
    pub join_right: bool,
    pub meet_left: bool,
    pub meet_right: bool,
}

/// A concave `BarFlare` sweep: `size` along the edge it meets, `depth` down
/// the side (shallower than `size` makes a quarter ellipse on a short side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarFlareSpec {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub depth: f32,
    pub mirrored: bool,
    pub owner: FullModuleKey,
}

/// A filled gap between an edge-meeting notch module and the screen side it
/// curves into, across the side margin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarBridgeSpec {
    pub rect: Rect,
    pub owner: FullModuleKey,
}

/// Collapsed tray pile geometry matching Lucid `SysTray.qml`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FullTrayMetrics {
    pub icons_mode: bool,
    pub slot: f32,
    pub glyph: f32,
    pub step: f32,
    pub shown: usize,
    pub overflow: usize,
    pub pile_w: f32,
    pub more_w: f32,
    pub horizontal_padding: f32,
    pub module_w: f32,
}

pub fn full_tray_metrics(look: &LookConfig, count: usize) -> FullTrayMetrics {
    let compact_h = look.full_strip_height();
    let cap = compact_h - look.dp(12.0);
    let inner = ((compact_h * 0.55).min(compact_h - look.dp(16.0)) * look.bar_content_scale)
        .round()
        .max(0.0);
    let glyph = cap.min(look.bar_dp(12.0).max(inner)).max(1.0);
    let icons_mode = look.bar.tray_style == "icons";
    let slot = (compact_h - look.dp(4.0)).max(glyph + look.dp(4.0));
    if icons_mode {
        let shown = count;
        let horizontal_padding = look.dp(6.0);
        let pile_w = shown as f32 * slot;
        let module_w = pile_w + horizontal_padding * 2.0;
        return FullTrayMetrics {
            icons_mode: true,
            slot,
            glyph,
            step: slot,
            shown,
            overflow: 0,
            pile_w,
            more_w: 0.0,
            horizontal_padding,
            module_w,
        };
    }
    let step = (glyph * 0.78).round();
    let shown = count.min(3);
    let overflow = count.saturating_sub(3);
    let pile_w = if shown > 0 {
        glyph + (shown.saturating_sub(1) as f32) * step
    } else {
        0.0
    };
    let more_text = format!("+{overflow}");
    let more_fs = look.bar_fs(12.0);
    let more_w = if overflow > 0 {
        look.bar_dp(5.0) + full_text_width(&more_text, more_fs, 0.0)
    } else {
        0.0
    };
    let horizontal_padding = look.bar_dp(10.0);
    let module_w = pile_w + more_w + horizontal_padding * 2.0;
    FullTrayMetrics {
        icons_mode: false,
        slot,
        glyph,
        step,
        shown,
        overflow,
        pile_w,
        more_w,
        horizontal_padding,
        module_w,
    }
}

/// A zone's switched-on modules in arranged order, each flagged present:
/// a module with nothing to show right now (an idle media pill, an empty
/// tray) keeps its slot at zero width so joins can carry across it, exactly
/// as Lucid's `zoneKeys` keeps it until its pill has emptied.
pub fn zone_module_list(
    look: &LookConfig,
    model: &BarModel,
    zone: &str,
) -> Vec<(FullModuleKey, bool)> {
    look.bar
        .visible_keys(zone)
        .into_iter()
        .filter_map(|key| match key {
            "start" => Some((FullModuleKey::Start, true)),
            "workspaces" => Some((FullModuleKey::Workspaces, true)),
            "media" => Some((FullModuleKey::Media, model.media.is_some())),
            "tray" => Some((FullModuleKey::Tray, !model.tray.is_empty())),
            "clock" => Some((FullModuleKey::Clock, true)),
            "notifications" => Some((FullModuleKey::Notifications, true)),
            "system" => Some((FullModuleKey::System, true)),
            "window" => Some((
                FullModuleKey::Window,
                look.bar.show_window
                    && (look.bar.window_fixed_width
                        || model
                            .active_window
                            .as_deref()
                            .is_some_and(|title| !title.trim().is_empty())),
            )),
            "apps" => Some((FullModuleKey::Apps, true)),
            "privacy" => Some((FullModuleKey::Privacy, model.privacy_active)),
            "power" => Some((FullModuleKey::Power, true)),
            _ => None,
        })
        .collect()
}

pub fn full_zone_modules(look: &LookConfig, model: &BarModel, zone: &str) -> Vec<FullModuleKey> {
    zone_module_list(look, model, zone)
        .into_iter()
        .filter_map(|(key, present)| present.then_some(key))
        .collect()
}

/// Lucid `bar.joinedAfter`: whether the module at `i` sits flush against the
/// next module that has room. An emptied module between them carries the
/// join only when every link across it is on; a switched-off link parts the
/// group. Joins never count on the full bar (`barJoinedNow`).
pub fn joined_after(
    look: &LookConfig,
    list: &[(FullModuleKey, bool)],
    widths: &[f32],
    i: usize,
) -> bool {
    if look.bar_full() || !(widths[i] > 0.5 && list[i].1) {
        return false;
    }
    for j in (i + 1)..list.len() {
        if !look.bar.joined(list[j - 1].0.id(), list[j].0.id()) {
            return false;
        }
        if widths[j] > 0.5 {
            return list[j].1;
        }
    }
    false
}

/// Lucid `bar.joinedLeftOf`: the mirror of [`joined_after`] looking back.
pub fn joined_left_of(
    look: &LookConfig,
    list: &[(FullModuleKey, bool)],
    widths: &[f32],
    at: usize,
) -> bool {
    if look.bar_full() || !(widths[at] > 0.5 && list[at].1) {
        return false;
    }
    for j in (0..at).rev() {
        if !look.bar.joined(list[j].0.id(), list[j + 1].0.id()) {
            return false;
        }
        if widths[j] > 0.5 {
            return list[j].1;
        }
    }
    false
}

pub fn place_group(widths: &[f32], origin: f32, gap: f32) -> (Vec<f32>, f32) {
    let mut out = Vec::with_capacity(widths.len());
    let mut x = js_round(origin);
    let mut end = x;
    let mut any = false;
    for &w in widths {
        out.push(x);
        if w > 0.5 {
            end = x + w;
            let trailing = if gap > 0.0 { gap.min(w) } else { 0.0 };
            x = (end + trailing).floor();
            any = true;
        }
    }
    (out, if any { end } else { origin })
}

/// Lucid `bar.placeGroup`: whole-pixel placement from `origin`, the spacing
/// gap after each module scaled down on a narrow one, and no gap at all
/// after a module joined to the next (`joined_after` already returns false
/// on the full bar). The returned end is the group's extent (or `origin`
/// when nothing has room).
pub fn place_group_joined(
    look: &LookConfig,
    list: &[(FullModuleKey, bool)],
    widths: &[f32],
    origin: f32,
    gap: f32,
) -> (Vec<f32>, f32) {
    let mut out = Vec::with_capacity(widths.len());
    let mut x = js_round(origin);
    let mut end = x;
    let mut any = false;
    for (i, &w) in widths.iter().enumerate() {
        out.push(x);
        if w > 0.5 {
            end = x + w;
            let trailing = if joined_after(look, list, widths, i) {
                0.0
            } else if gap > 0.0 {
                gap.min(w)
            } else {
                0.0
            };
            x = (end + trailing).floor();
            any = true;
        }
    }
    (out, if any { end } else { origin })
}

/// Builds the Lucid full bar layout for the current model and animated
/// workspace growth state.
pub fn full_bar_layout(
    model: &BarModel,
    look: &LookConfig,
    grow: f32,
    grow_slot: Option<usize>,
) -> FullBarLayout {
    full_bar_layout_with_growth(model, look, grow, grow_slot, None, 0.0)
}

pub fn full_bar_layout_animated(
    model: &BarModel,
    look: &LookConfig,
    anim: &BarAnim,
) -> FullBarLayout {
    let growth = if anim.slot_growth.is_empty() {
        None
    } else {
        Some(anim.slot_growth.as_slice())
    };
    full_bar_layout_with_growth(
        model,
        look,
        anim.row_hover.clamp(0.0, 1.0),
        anim.grow_slot,
        growth,
        anim.media_width_delta,
    )
}

pub fn full_bar_layout_with_growth(
    model: &BarModel,
    look: &LookConfig,
    grow: f32,
    grow_slot: Option<usize>,
    slot_growth: Option<&[f32]>,
    media_delta: f32,
) -> FullBarLayout {
    let width = model.width.max(0.0);
    let height = look.full_strip_height();
    let surface_height = bar_surface_metrics(look).layer_height;
    let side_margin = look.bar_side_margin_px();
    let spacing = look.bar_spacing_px();
    let zone_gap = look.bar_zone_gap_px();
    let metrics = full_workspace_metrics(look);
    let slot_count = full_workspace_slot_count(&model.workspaces, look);
    let grow = grow.clamp(0.0, 1.0);

    let ws_slot_widths: Vec<f32> = (0..slot_count)
        .map(|index| {
            let growth = match slot_growth {
                Some(growths) => growths.get(index).copied().unwrap_or(0.0),
                None if grow_slot == Some(index) => grow,
                None => 0.0,
            }
            .clamp(0.0, 1.0);
            metrics.cell_size + metrics.lit_grow * growth
        })
        .collect();
    let dots_width: f32 = ws_slot_widths.iter().sum();
    let workspaces_w = js_round(dots_width) + metrics.horizontal_padding * 2.0;

    let start_w = height;
    let media_spec = if look.bar.show_media {
        model
            .media
            .as_ref()
            .map(|media| full_media_spec(look, media))
    } else {
        None
    };
    let media_w = media_spec.as_ref().map_or(0.0, |spec| {
        // Player-switch settling delta: the pill keeps the previous
        // title width and eases (with slight overshoot) to the new one.
        (spec.module_w + media_delta).max(0.0)
    });
    let tray_metrics = if look.bar.show_tray && !model.tray.is_empty() {
        Some(full_tray_metrics(look, model.tray.len()))
    } else {
        None
    };
    let tray_w = tray_metrics.map_or(0.0, |metrics| metrics.module_w);
    let clock_w = model.clock.as_ref().map_or_else(
        || {
            let fallback = BarClock {
                hour: model.time.clone(),
                ..BarClock::default()
            };
            clock_row_width(look, &fallback, model.weather.as_ref()) + look.bar_dp(30.0)
        },
        |clock| clock_row_width(look, clock, model.weather.as_ref()) + look.bar_dp(30.0),
    );
    let notifications_pad = look.bar_dp(10.0);
    let notifications_w = notifications_pad * 2.0 + look.bar_dp(17.0);
    let system_w = full_system_width(look, &model.status, model.keyboard_layout.as_deref());
    let window_text = model
        .active_window
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("");
    let window_w = if look.bar.show_window && (!window_text.is_empty() || look.bar.window_fixed_width) {
        let pad = look.bar_dp(12.0);
        let icon_gap = look.bar_dp(8.0);
        let max_title_w = look.bar_dp(look.bar.window_title_width.clamp(80.0, 360.0));
        let title_w = if look.bar.window_fixed_width {
            max_title_w
        } else {
            full_text_width(window_text, look.bar_fs(12.0), 0.2).min(max_title_w)
        };
        (pad * 2.0 + look.bar_dp(16.0) + icon_gap + title_w).max(look.bar_dp(76.0))
    } else {
        0.0
    };
    let apps_w = if look.bar.show_apps {
        height.max(look.bar_dp(28.0))
    } else {
        0.0
    };
    let privacy_w = if look.bar.show_privacy && model.privacy_active {
        height.max(look.bar_dp(28.0))
    } else {
        0.0
    };
    let power_w = if look.bar.show_power {
        height.max(look.bar_dp(28.0))
    } else {
        0.0
    };

    let width_of = |key: &FullModuleKey| -> f32 {
        match key {
            FullModuleKey::Start => start_w,
            FullModuleKey::Workspaces => workspaces_w,
            FullModuleKey::Media => media_w,
            FullModuleKey::Tray => tray_w,
            FullModuleKey::Clock => clock_w,
            FullModuleKey::Notifications => notifications_w,
            FullModuleKey::System => system_w,
            FullModuleKey::Window => window_w,
            FullModuleKey::Apps => apps_w,
            FullModuleKey::Privacy => privacy_w,
            FullModuleKey::Power => power_w,
        }
    };

    // Zones place by the arranged lists, emptied modules included at zero
    // width so joins carry across them. Every module lands wherever its
    // zone puts it; the per-module rects are filled from the placements.
    let zone_widths = |zone: &str| -> (Vec<(FullModuleKey, bool)>, Vec<f32>) {
        let list = zone_module_list(look, model, zone);
        let widths = list
            .iter()
            .map(|(key, present)| if *present { width_of(key) } else { 0.0 })
            .collect();
        (list, widths)
    };
    let (left_mods, left_widths) = zone_widths("left");
    let (right_mods, right_widths) = zone_widths("right");
    let (centre_mods, centre_widths) = zone_widths("center");
    let group_width = |list: &[(FullModuleKey, bool)], widths: &[f32]| -> f32 {
        if widths.is_empty() {
            0.0
        } else {
            place_group_joined(look, list, widths, 0.0, spacing).1
        }
    };
    let left_group_w = group_width(&left_mods, &left_widths);
    let right_group_w = group_width(&right_mods, &right_widths);
    let centre_group_w = group_width(&centre_mods, &centre_widths);
    let left_origin = side_margin;
    let right_origin = width - side_margin - right_group_w;
    let min_centre = side_margin + left_group_w + zone_gap;
    let max_centre = (right_origin - centre_group_w - zone_gap).max(min_centre);
    let centre_origin = ((width - centre_group_w) * 0.5).clamp(min_centre, max_centre);

    let mut placements: Vec<ModulePlacement> = Vec::new();
    let place_zone = |list: &[(FullModuleKey, bool)],
                      widths: &[f32],
                      origin: f32,
                      zone: BarZone,
                      placements: &mut Vec<ModulePlacement>| {
        let (places, _) = place_group_joined(look, list, widths, origin, spacing);
        for (index, (key, present)) in list.iter().enumerate() {
            if !*present {
                continue;
            }
            placements.push(ModulePlacement {
                key: *key,
                rect: Rect {
                    x: places[index],
                    y: 0.0,
                    w: widths[index],
                    h: height,
                },
                zone,
                join_left: joined_left_of(look, list, widths, index),
                join_right: joined_after(look, list, widths, index),
                meet_left: false,
                meet_right: false,
            });
        }
    };
    place_zone(
        &left_mods,
        &left_widths,
        left_origin,
        BarZone::Left,
        &mut placements,
    );
    place_zone(
        &centre_mods,
        &centre_widths,
        centre_origin,
        BarZone::Center,
        &mut placements,
    );
    place_zone(
        &right_mods,
        &right_widths,
        right_origin,
        BarZone::Right,
        &mut placements,
    );

    // Notch dressing: side flares on every module, and — with `barNotchEdge` —
    // a curve into the screen side for a module that reaches it, the side
    // margin filled in and the facing bottom corner squared off.
    let mut notch_flares: Vec<BarFlareSpec> = Vec::new();
    let mut edge_fillets: Vec<BarFlareSpec> = Vec::new();
    let mut edge_bridges: Vec<BarBridgeSpec> = Vec::new();
    if look.bar.style == "notch" {
        let most = look.dp(look.bar.notch_flare);
        let mut sorted: Vec<usize> = (0..placements.len()).collect();
        sorted.sort_by(|&a, &b| {
            placements[a]
                .rect
                .x
                .partial_cmp(&placements[b].rect.x)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if look.bar.notch_edge {
            if let Some(&first) = sorted.first() {
                let rect = placements[first].rect;
                if rect.x < side_margin + 0.5 {
                    placements[first].meet_left = true;
                    edge_fillets.push(BarFlareSpec {
                        x: 0.0,
                        y: rect.y + rect.h,
                        size: most,
                        depth: most,
                        mirrored: true,
                        owner: placements[first].key,
                    });
                    if rect.x > 0.5 {
                        edge_bridges.push(BarBridgeSpec {
                            rect: Rect {
                                x: 0.0,
                                y: rect.y,
                                w: rect.x.ceil(),
                                h: rect.h,
                            },
                            owner: placements[first].key,
                        });
                    }
                }
            }
            if let Some(&last) = sorted.last() {
                let rect = placements[last].rect;
                if width - rect.right() < side_margin + 0.5 {
                    placements[last].meet_right = true;
                    edge_fillets.push(BarFlareSpec {
                        x: width - most,
                        y: rect.y + rect.h,
                        size: most,
                        depth: most,
                        mirrored: false,
                        owner: placements[last].key,
                    });
                    let bridge_x = rect.right().floor();
                    if width - bridge_x > 0.5 {
                        edge_bridges.push(BarBridgeSpec {
                            rect: Rect {
                                x: bridge_x,
                                y: rect.y,
                                w: width - bridge_x,
                                h: rect.h,
                            },
                            owner: placements[last].key,
                        });
                    }
                }
            }
        }
        for (index, placement) in placements.iter().enumerate() {
            for left in [true, false] {
                if (left && placement.meet_left) || (!left && placement.meet_right) {
                    continue;
                }
                let edge = if left {
                    placement.rect.x
                } else {
                    placement.rect.right()
                };
                let to_edge = if left { edge } else { width - edge };
                let mut to_neighbour = f32::INFINITY;
                for (other_index, other) in placements.iter().enumerate() {
                    if other_index == index {
                        continue;
                    }
                    let d = if left {
                        edge - other.rect.right()
                    } else {
                        other.rect.x - edge
                    };
                    if d >= 0.0 {
                        to_neighbour = to_neighbour.min(d);
                    }
                }
                let reach = most
                    .min((to_neighbour * 0.5).floor())
                    .min(to_edge.floor())
                    .max(0.0);
                if reach <= 0.0 {
                    continue;
                }
                let pill_radius = look.bar_pill_radius();
                let far = if left {
                    if placement.join_left || placement.meet_left {
                        0.0
                    } else {
                        pill_radius
                    }
                } else if placement.join_right || placement.meet_right {
                    0.0
                } else {
                    pill_radius
                };
                let side = placement.rect.h - far;
                let depth = reach.min(side.floor()).max(0.0);
                if depth <= 0.0 {
                    continue;
                }
                notch_flares.push(BarFlareSpec {
                    x: if left {
                        placement.rect.x - reach
                    } else {
                        placement.rect.right()
                    },
                    y: placement.rect.y,
                    size: reach,
                    depth,
                    mirrored: !left,
                    owner: placement.key,
                });
            }
        }
    }

    let mut start = None;
    let mut workspaces = None;
    let mut media = None;
    let mut tray = None;
    let mut clock = None;
    let mut notifications = None;
    let mut system = None;
    let mut window = None;
    let mut apps = None;
    let mut privacy = None;
    let mut power = None;
    for placement in &placements {
        let rect = placement.rect;
        match placement.key {
            FullModuleKey::Start => start = Some(rect),
            FullModuleKey::Workspaces => workspaces = Some(rect),
            FullModuleKey::Media => media = Some(rect),
            FullModuleKey::Tray => tray = Some(rect),
            FullModuleKey::Clock => clock = Some(rect),
            FullModuleKey::Notifications => notifications = Some(rect),
            FullModuleKey::System => system = Some(rect),
            FullModuleKey::Window => window = Some(rect),
            FullModuleKey::Apps => apps = Some(rect),
            FullModuleKey::Privacy => privacy = Some(rect),
            FullModuleKey::Power => power = Some(rect),
        }
    }

    let mut slots = Vec::with_capacity(slot_count);
    let mut dot_origin = (0.0, height * 0.5);
    if let Some(ws_rect) = workspaces {
        let dots_x = ws_rect.x + (ws_rect.w - dots_width) * 0.5;
        let dots_y = ws_rect.y + (metrics.compact_height - metrics.cell_height) * 0.5;
        dot_origin = (dots_x, dots_y);
        let mut x = dots_x;
        for index in 0..slot_count {
            let workspace = workspace_at(&model.workspaces, index);
            let focused = workspace.is_some_and(|w| w.focused);
            let occupied = workspace.is_some_and(|w| w.occupied);
            let slot_w = ws_slot_widths[index];
            let slot_rect = Rect {
                x,
                y: dots_y,
                w: slot_w,
                h: metrics.cell_height,
            };
            let hit = Rect {
                x,
                y: ws_rect.y,
                w: slot_w,
                h: ws_rect.h,
            };
            let form_x = x + js_round((slot_w - metrics.cell_size) * 0.5);
            let form = Rect {
                x: form_x,
                y: dots_y + js_round((metrics.cell_height - metrics.cell_size) * 0.5),
                w: metrics.cell_size,
                h: metrics.cell_size,
            };
            let mark_size = if focused {
                metrics.cell_size * (2.0 / 3.0)
            } else if occupied {
                metrics.cell_size * (1.0 / 3.0)
            } else {
                metrics.cell_size * 0.25
            };
            slots.push(FullWorkspaceSlot {
                id: index as u32 + 1,
                index,
                focused,
                occupied,
                slot: slot_rect,
                hit,
                form,
                mark_size,
            });
            x += slot_w;
        }
    }

    let tray_slots = if let (Some(tray_rect), Some(metrics)) = (tray, tray_metrics) {
        let pile_x = tray_rect.x + metrics.horizontal_padding;
        (0..metrics.shown)
            .map(|index| Rect {
                x: pile_x + index as f32 * metrics.step,
                y: tray_rect.y,
                w: if metrics.icons_mode {
                    metrics.slot
                } else if index + 1 < metrics.shown {
                    metrics.step
                } else {
                    metrics.glyph
                },
                h: tray_rect.h,
            })
            .collect()
    } else {
        Vec::new()
    };

    let system_parts = if let Some(sys_rect) = system {
        let content_x = sys_rect.x + look.bar_dp(16.0);
        let cy = sys_rect.y + sys_rect.h * 0.5;
        let (_, parts) =
            system_layout_parts(look, &model.status, model.keyboard_layout.as_deref(), cy);
        parts
            .into_iter()
            .map(|mut part| {
                part.rect.x += content_x;
                part.group.x += content_x;
                part
            })
            .collect()
    } else {
        Vec::new()
    };

    FullBarLayout {
        width,
        surface_height,
        height,
        side_margin,
        spacing,
        zone_gap,
        placements,
        notch_flares,
        edge_fillets,
        edge_bridges,
        start,
        workspaces,
        media,
        tray,
        tray_slots,
        clock,
        notifications,
        system,
        window,
        apps,
        privacy,
        power,
        metrics,
        slots,
        dot_origin,
        dots_width,
        system_parts,
    }
}

/// For hit testing / input routing: derives the current row-hover growth from
/// the model's hover state.
pub fn workspace_hover_grow(model: &BarModel, look: &LookConfig) -> (f32, Option<usize>) {
    let slot_count = full_workspace_slot_count(&model.workspaces, look);
    let focused = focused_slot(&model.workspaces, slot_count);
    let hovered_slot = match model.hover {
        Some(BarHit::Workspace(id)) => {
            let index = id.saturating_sub(1) as usize;
            (id >= 1 && index < slot_count).then_some(index)
        }
        _ => None,
    };
    let row_hovered = matches!(model.hover, Some(BarHit::Workspaces | BarHit::Workspace(_)));
    if row_hovered {
        (1.0, hovered_slot.or(focused))
    } else {
        (0.0, None)
    }
}

/// How far an unjoined island module's surface grows sideways on hover
/// (`BarPill.hoverGrow`): the `barHoverGrow` preference through `dp()`,
/// capped at half the spacing so grown neighbours never reach each other.
/// Notches and joined modules light up in place instead of growing.
pub fn bar_hover_grow_px(look: &LookConfig) -> f32 {
    if look.bar.style != "island" || look.bar.hover_grow <= 0.0 {
        return 0.0;
    }
    look.dp(look.bar.hover_grow)
        .min((look.bar_spacing_px() * 0.5).max(0.0))
        .max(0.0)
}

/// A placement's hit rect: the island hover growth included, so the grown
/// surface stays hoverable out to its painted edge.
pub fn placement_hit_rect(placement: &ModulePlacement, look: &LookConfig) -> Rect {
    let grow = if placement.join_left || placement.join_right {
        0.0
    } else {
        bar_hover_grow_px(look)
    };
    Rect {
        x: (placement.rect.x - grow).max(0.0),
        y: placement.rect.y,
        w: placement.rect.w + grow * 2.0,
        h: placement.rect.h,
    }
}

/// Hit testing for every bar style from the arranged placements: modules
/// answer wherever `barLayout` put them, workspace cells and tray slots
/// keep their finer targets inside their module.
pub fn bar_hit_with_look(model: &BarModel, x: f32, y: f32, look: &LookConfig) -> Option<BarHit> {
    if !look.bar.enabled {
        return None;
    }
    let (grow, grow_slot) = workspace_hover_grow(model, look);
    let layout = full_bar_layout(model, look, grow, grow_slot);
    let mut ordered: Vec<&ModulePlacement> = layout.placements.iter().collect();
    ordered.sort_by(|a, b| {
        a.rect
            .x
            .partial_cmp(&b.rect.x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for placement in ordered {
        if !placement_hit_rect(placement, look).contains(x, y) {
            continue;
        }
        return Some(match placement.key {
            FullModuleKey::Start => BarHit::Launcher,
            FullModuleKey::Workspaces => layout
                .slots
                .iter()
                .find(|slot| slot.hit.contains(x, y))
                .map_or(BarHit::Workspaces, |slot| BarHit::Workspace(slot.id)),
            FullModuleKey::Media => BarHit::Media,
            FullModuleKey::Tray => layout
                .tray_slots
                .iter()
                .position(|slot| slot.contains(x, y))
                .map_or(BarHit::Tray(usize::MAX), BarHit::Tray),
            FullModuleKey::Clock => BarHit::Clock,
            FullModuleKey::Notifications => BarHit::Notifications,
            FullModuleKey::System => layout
                .system_parts
                .iter()
                .find(|part| {
                    matches!(part.kind, SystemPartKind::KeyboardLayout) && part.group.contains(x, y)
                })
                .map_or(BarHit::System, |_| BarHit::KeyboardLayout),
            FullModuleKey::Window => BarHit::Window,
            FullModuleKey::Apps => BarHit::Apps,
            FullModuleKey::Privacy => BarHit::Privacy,
            FullModuleKey::Power => BarHit::Power,
        });
    }
    None
}

/// Input-region rectangles: each present module's hit area.
#[allow(dead_code)]
pub fn bar_input_rects_with_look(model: &BarModel, look: &LookConfig) -> Vec<Rect> {
    if !look.bar.enabled {
        return Vec::new();
    }
    let (grow, grow_slot) = workspace_hover_grow(model, look);
    let layout = full_bar_layout(model, look, grow, grow_slot);
    layout
        .placements
        .iter()
        .map(|placement| placement_hit_rect(placement, look))
        .collect()
}

/// Input rects using the animated workspace growth (matches what was painted).
pub fn bar_input_rects_with_anim(model: &BarModel, look: &LookConfig, anim: &BarAnim) -> Vec<Rect> {
    if !look.bar.enabled {
        return Vec::new();
    }
    let layout = full_bar_layout_animated(model, look, anim);
    layout
        .placements
        .iter()
        .map(|placement| placement_hit_rect(placement, look))
        .collect()
}
