// SPDX-License-Identifier: MPL-2.0
//! Shared fixtures for the paint test modules.

use super::*;

pub(super) fn sample_workspaces() -> WorkspaceBar {
    WorkspaceBar {
        workspaces: vec![
            BarWorkspace {
                id: 1,
                focused: false,
                occupied: true,
            },
            BarWorkspace {
                id: 2,
                focused: true,
                occupied: true,
            },
            BarWorkspace {
                id: 3,
                focused: false,
                occupied: false,
            },
            BarWorkspace {
                id: 4,
                focused: false,
                occupied: true,
            },
        ],
        hidden: 0,
    }
}

pub(super) fn sample_bar(width: f32, _compact: bool) -> BarModel {
    BarModel {
        width,
        hover: None,
        pressed: None,
        time: "09:41".to_owned(),
        date: "Fri 18 Dec".to_owned(),
        clock: None,
        workspaces: sample_workspaces(),
        mark_tint: None,
        status: BarStatus::default(),
        media: None,
        media_art: None,
        media_progress: 0.0,
        media_rotation: 0.0,
        media_can_previous: false,
        media_can_next: false,
        tray: Vec::new(),
        notif_unread: 0,
        notif_critical: false,
        notif_dnd: false,
        weather: None,
        keyboard_layout: None,
        active_window: None,
        active_window_icon: None,
        privacy_active: false,
        tip: None,
    }
}

pub(super) fn sample_media() -> BarMedia {
    BarMedia {
        player: "Spotify".to_owned(),
        status: PlaybackState::Playing,
        title: "Song".to_owned(),
        artist: "Artist".to_owned(),
    }
}

pub(super) fn fixture_dock_icon() -> Arc<IconAsset> {
    let pixels: Arc<[u8]> = vec![255u8; 8 * 8 * 4].into();
    Arc::new(IconAsset {
        width: 8,
        height: 8,
        pixels,
        key: bwliss_shell::icons::IconKey {
            path: std::path::PathBuf::from("/fixture/dock-icon.svg"),
            size: 8,
            mtime_ns: 0,
            hash: 0x5eed,
        },
    })
}

pub(super) const LIVE_PREFS: &[u8] = br#"{
    "uiScale": 0.85, "cornerScale": 1.25, "fontScale": 1.05,
    "dockMagnify": true, "dockMagnifyScale": 1.55, "dockMagnifyWidth": 2.25,
    "dockHoverEffect": 0.7, "dockIconSize": 49, "dockSpacing": 17, "dockRadius": 13,
    "dockIconTint": true, "dockIconTiles": false, "dockHideLauncher": true,
    "dockAutoHide": true, "dockDynamicHide": true, "dockBottomMargin": 4,
    "dockStyle": "notch"
}"#;

pub(super) const LIVE_BLUR: &[u8] = br#"{"value": 0.8}"#;

pub(super) fn live_look() -> LookConfig {
    LookConfig::from_json(LIVE_PREFS, Some(LIVE_BLUR))
}

pub(super) fn many_dock_entries() -> Vec<DockEntry> {
    let mut entries: Vec<DockEntry> = (0..14)
        .map(|index| DockEntry {
            key: format!("pin-{index}"),
            name: format!("Pinned {}", index + 1),
            pinned: true,
            running: index == 0,
            focused: false,
            window_count: usize::from(index == 0),
            icon: None,
        })
        .collect();
    entries.push(DockEntry {
        key: "running-extra".to_owned(),
        name: "Running Extra".to_owned(),
        pinned: false,
        running: true,
        focused: true,
        window_count: 1,
        icon: None,
    });
    entries
}

// ---------------------------------------------------------------------
// Lucid full bar
// ---------------------------------------------------------------------

pub(super) const LIVE_FULL_PREFS: &[u8] = br##"{
    "uiScale": 0.85,
    "cornerScale": 1.25,
    "fontScale": 1.05,
    "barStyle": "full",
    "barHeight": 36,
    "barContentScale": 0.95,
    "barTopMargin": 6,
    "barSideMargin": 8,
    "barSpacing": 8,
    "barHoverGrow": 1,
    "barZoneGap": 26,
    "barOutlineWidth": 0.5,
    "barOutlineOpacity": 0.15,
    "barOutlineColor": "#ffffff",
    "barOutlineMode": "custom",
    "barFullCorner": 18,
    "barLayout": "{\"left\":[\"start\",\"window\",\"workspaces\",\"media\",\"tray\"],\"center\":[\"clock\",\"apps\"],\"right\":[\"notifications\",\"system\",\"privacy\",\"power\"]}",
    "barJoins": "[\"start+workspaces\",\"workspaces+media\",\"media+tray\"]",
    "barJoinDividers": true,
    "showStart": true,
    "showWindow": true,
    "showWorkspaces": true,
    "showMedia": true,
    "showTray": true,
    "showClock": true,
    "showApps": false,
    "showNotifications": true,
    "showSystem": true,
    "showPrivacy": false,
    "showPower": false,
    "showKbLayout": true,
    "workspacesStyle": "dots",
    "workspacesShown": 10,
    "workspacesWheel": true,
    "clockStyle": "stacked",
    "clockShowDate": true,
    "clockShowWeather": true,
    "clockDateFormat": "numeric",
    "clockShowSeconds": false,
    "clock24h": false,
    "mediaStyle": "cover",
    "mediaTitleWidth": 170,
    "mediaPlayButton": true,
    "mediaArtist": false,
    "systemBarItems": "wifi,bluetooth,volume,level,mic,battery",
    "units": "metric"
}"##;

pub(super) fn live_full_look() -> LookConfig {
    let mut look = LookConfig::from_json(LIVE_FULL_PREFS, Some(LIVE_BLUR));
    // Historical Lucid fixture predates `windowFixedWidth` keeping the empty
    // active-window pill visible.
    look.bar.window_fixed_width = false;
    look
}

/// The live bar prefs with only the style swapped, so island/notch
/// geometry is checked against the same saved settings as full.
pub(super) fn live_look_with_style(style: &str) -> LookConfig {
    let json = String::from_utf8_lossy(LIVE_FULL_PREFS).replace(
        "\"barStyle\": \"full\"",
        &format!("\"barStyle\": \"{style}\""),
    );
    LookConfig::from_json(json.as_bytes(), Some(LIVE_BLUR))
}

pub(super) fn live_full_model() -> BarModel {
    let mut model = BarModel::new(1920.0);
    model.workspaces = WorkspaceBar {
        workspaces: (1..=10)
            .map(|id| BarWorkspace {
                id,
                focused: id == 5,
                occupied: matches!(id, 1 | 3 | 4),
            })
            .collect(),
        hidden: 0,
    };
    model.media = Some(BarMedia {
        player: "Spotify".to_owned(),
        status: PlaybackState::Paused,
        title: "yes, and?".to_owned(),
        artist: "Ariana Grande".to_owned(),
    });
    model.clock = Some(BarClock {
        hour: "3".to_owned(),
        minute: "09".to_owned(),
        second: "05".to_owned(),
        ampm: "PM".to_owned(),
        day: String::new(),
        date: "12/18/26".to_owned(),
        second_odd: true,
    });
    model.weather = Some(
        WeatherInfo::parse_cache(br#"{"report":{"code":0,"tempC":10,"tempF":50,"isDay":true}}"#)
            .unwrap(),
    );
    model.status = BarStatus {
        network_connected: Some(true),
        network_signal: Some(100),
        bluetooth: Some(BarBluetooth::Off),
        audio: Some(BarAudio::Muted),
        audio_percent: Some(70),
        mic_percent: Some(80),
        mic_muted: false,
        battery: Some(BarBattery::Full),
        battery_percent: Some(98),
    };
    model.keyboard_layout = Some("US".to_owned());
    model.time = "15:09".to_owned();
    model.date = "Fri 18 Dec".to_owned();
    model
}

pub(super) fn island_model() -> BarModel {
    let mut model = live_full_model();
    model.active_window = Some("Firefox — Example Window".to_owned());
    model.tray = (0..2)
        .map(|index| BarTrayItem {
            key: format!("tray-{index}"),
            title: format!("Tray {index}"),
            detail: String::new(),
            asset: None,
            attention: false,
            has_menu: false,
            menu_open: false,
        })
        .collect();
    model
}
