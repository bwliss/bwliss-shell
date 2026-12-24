// SPDX-License-Identifier: LicenseRef-Unknown
//! Catalogue-parity tests: every widget kind/variant paints distinct, visible
//! output from a fully populated `WidgetData`. Extracted from `widget_paint.rs`.

use super::tests::*;
use super::*;

// -------------------------------------------------------------------
// Full Lucid catalogue parity: every kind/variant paints, distinctly.
// -------------------------------------------------------------------

fn rich_data() -> WidgetData {
    let mut data = WidgetData::at(now());
    data.use_celsius = true;
    data.use_24h = false;
    data.weather = Some(WeatherInfo::parse_cache(
        br#"{"report":{"code":2,"tempC":19,"tempF":66,"feelsC":18,"feelsF":64,"humidity":58,"windKmph":11,"windMph":7,"windDir":"W","uv":4,"isDay":true,"pop":20,"pressure":1013,"precip":0,"sunrise":"2026-12-18T08:01","sunset":"2026-12-18T15:52","place":"London, UK","days":[{"date":"2026-12-18","code":2,"maxC":21,"maxF":70,"minC":12,"minF":54,"pop":20},{"date":"2026-12-19","code":0,"maxC":23,"maxF":73,"minC":13,"minF":55,"pop":0},{"date":"2026-12-20","code":61,"maxC":18,"maxF":64,"minC":11,"minF":52,"pop":70},{"date":"2026-12-21","code":3,"maxC":20,"maxF":68,"minC":10,"minF":50,"pop":30}],"hours":[{"time":"2026-12-18T15:00","code":2,"tempC":19,"tempF":66,"pop":10,"day":true},{"time":"2026-12-18T18:00","code":2,"tempC":17,"tempF":63,"pop":10,"day":false},{"time":"2026-12-18T21:00","code":0,"tempC":14,"tempF":57,"pop":20,"day":false},{"time":"2026-12-19T00:00","code":0,"tempC":12,"tempF":54,"pop":20,"day":false},{"time":"2026-12-19T03:00","code":3,"tempC":11,"tempF":52,"pop":30,"day":false},{"time":"2026-12-19T06:00","code":3,"tempC":10,"tempF":50,"pop":30,"day":false},{"time":"2026-12-19T09:00","code":2,"tempC":15,"tempF":59,"pop":10,"day":true}]}}"#,
    ).unwrap());
    data.system = SystemInfo {
        cpu: 0.34,
        ram: 0.62,
        disk: 0.48,
        temp_c: Some(61.0),
        gpu: Some(0.42),
        gpu_temp_c: Some(58.0),
        net_down_bps: 1_468_006.0,
        net_up_bps: 88_064.0,
        cpu_history: (0..60)
            .map(|i| 0.3 + 0.2 * ((i as f32) * 0.3).sin().abs())
            .collect(),
        down_history: (0..60)
            .map(|i| 900_000.0 + 500_000.0 * ((i as f32) * 0.2).sin().abs())
            .collect(),
        up_history: (0..60)
            .map(|i| 90_000.0 + 40_000.0 * ((i as f32) * 0.25).sin().abs())
            .collect(),
        fans: vec![
            crate::widgets::FanInfo {
                name: "CPU Fan".into(),
                rpm: 1450.0,
                peak_rpm: 0.0,
            },
            crate::widgets::FanInfo {
                name: "GPU Fan".into(),
                rpm: 1800.0,
                peak_rpm: 0.0,
            },
        ],
        ..SystemInfo::default()
    };
    data.battery = Some(BatteryInfo {
        percent: 15,
        charging: false,
        state: BatteryState::Discharging,
        minutes_left: Some(95),
        rate_w: 12.5,
        health_percent: Some(91.0),
        capacity_wh: 56.0,
        present: true,
        devices: vec![crate::widgets::BatteryDevice {
            name: "Mouse".into(),
            glyph: "mouse",
            fraction: 0.6,
            plugged: false,
        }],
    });
    data.thermal = crate::widgets::ThermalInfo {
        gpu_name: "NVIDIA RTX 4070".into(),
        gpu_temp_c: Some(58.0),
        gpu_load: Some(0.42),
        vram_used_gb: 5.2,
        vram_total_gb: 12.0,
        gpu_power_w: Some(120.0),
        cpu_temp_c: Some(61.0),
        fans: data.system.fans.clone(),
    };
    data.network = Some(crate::widgets::NetworkInfo {
        connection: "HomeNet".into(),
        wifi: true,
        signal: Some(82),
        address: "192.168.1.42".into(),
        gateway: "192.168.1.1".into(),
        link_label: "866 Mbit/s".into(),
        vpn: String::new(),
        internet: "Reachable".into(),
    });
    let tog =
        |key: &'static str, icon: &'static str, on: bool, state: &str| crate::widgets::ToggleInfo {
            key,
            icon,
            label: crate::widgets::toggle_label(key),
            on,
            state: state.to_string(),
        };
    data.toggles = vec![
        tog("wifi", "wifi", true, "HomeNet"),
        tog("bluetooth", "bluetooth_connected", true, "1 connected"),
        tog("dnd", "do_not_disturb_on", false, "Off"),
        tog("awake", "coffee", true, "On"),
        tog("dark", "dark_mode", true, "On"),
        tog("nightlight", "nightlight", false, "Off"),
        tog("sound", "volume_up", true, "64%"),
        tog("mic", "mic_off", false, "Muted"),
    ];
    data.media = Some(MediaInfo {
        title: "Test Song".into(),
        artist: "Test Artist".into(),
        playing: true,
        position_secs: 12.5,
        duration_secs: 200.0,
        art_source: Some("/tmp/cover.jpg".into()),
        ..MediaInfo::default()
    });
    data.lyrics_synced = true;
    data.lyrics = Some(crate::status::Lyrics {
        synced: true,
        instrumental: false,
        source: None,
        lines: vec![
            crate::status::LyricLine {
                start_ms: 0,
                end_ms: 10_000,
                text: "First line here".into(),
                words: vec![
                    crate::status::LyricWord {
                        start_ms: 0,
                        end_ms: 3_000,
                        text: "First".into(),
                        space_after: true,
                    },
                    crate::status::LyricWord {
                        start_ms: 3_000,
                        end_ms: 6_000,
                        text: "line".into(),
                        space_after: true,
                    },
                    crate::status::LyricWord {
                        start_ms: 6_000,
                        end_ms: 10_000,
                        text: "here".into(),
                        space_after: true,
                    },
                ],
                ..crate::status::LyricLine::default()
            },
            crate::status::LyricLine {
                start_ms: 10_000,
                end_ms: 20_000,
                text: "Second line follows".into(),
                words: vec![
                    crate::status::LyricWord {
                        start_ms: 10_000,
                        end_ms: 13_000,
                        text: "Second".into(),
                        space_after: true,
                    },
                    crate::status::LyricWord {
                        start_ms: 13_000,
                        end_ms: 16_000,
                        text: "line".into(),
                        space_after: true,
                    },
                    crate::status::LyricWord {
                        start_ms: 16_000,
                        end_ms: 20_000,
                        text: "follows".into(),
                        space_after: true,
                    },
                ],
                ..crate::status::LyricLine::default()
            },
            crate::status::LyricLine {
                start_ms: 20_000,
                end_ms: 30_000,
                text: "Third line ends it".into(),
                words: vec![],
                ..crate::status::LyricLine::default()
            },
        ],
    });
    data.games_found = true;
    data.games = vec![
        crate::widgets::GameInfo {
            id: "570".into(),
            name: "Dota 2".into(),
            last_played: 1_767_000_000,
            playtime_minutes: 12_300,
            capsule: "/tmp/dota_capsule.jpg".into(),
            header: "/tmp/dota_header.jpg".into(),
            hero: "/tmp/dota_hero.jpg".into(),
            logo: String::new(),
        },
        crate::widgets::GameInfo {
            id: "730".into(),
            name: "Counter-Strike 2".into(),
            last_played: 1_766_000_000,
            playtime_minutes: 4_000,
            capsule: "/tmp/cs_capsule.jpg".into(),
            header: "/tmp/cs_header.jpg".into(),
            hero: String::new(),
            logo: String::new(),
        },
    ];
    data.shortcuts = (0..8)
        .map(|i| crate::widgets::ShortcutApp {
            name: format!("App {i}"),
            icon: String::new(),
            app_id: format!("app{i}"),
        })
        .collect();
    data.timer = crate::widgets::TimerInfoData {
        remaining_ms: 300_000,
        total_ms: 600_000,
        running: true,
        done: false,
        stopwatch_ms: 83_460,
        stopwatch_running: true,
        pomo_remaining_ms: 1_122_000,
        pomo_total_ms: 1_500_000,
        pomo_focus: true,
        pomo_round: 1,
        pomo_rounds: 4,
    };
    data.phone = Some(crate::widgets::PhoneInfo {
        name: "Pixel".into(),
        connected: true,
        is_tablet: false,
        battery_percent: Some(73),
        battery_charging: false,
        signal_type: "5G".into(),
        signal_strength: Some(80),
        media_title: "Phone Song".into(),
        media_artist: "Phone Artist".into(),
        media_playing: true,
    });
    data.photos = vec![
        crate::widgets::PhotoItem {
            path: "/tmp/a.jpg".into(),
            modified_secs: 1_767_000_000,
        },
        crate::widgets::PhotoItem {
            path: "/tmp/b.jpg".into(),
            modified_secs: 1_768_000_000,
        },
    ];
    data.fetch = Some(crate::widgets::FetchInfo::sample());
    data.github = crate::widgets::GithubStatus::Ready(crate::widgets::GithubReport {
        user: "buwryme".into(),
        total: 486,
        streak: 12,
        longest: 30,
        stale: false,
        days: (0..120)
            .map(|i| {
                let dt = now().add_days(-(119 - i));
                crate::widgets::GithubDay {
                    date: format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day),
                    year: dt.year,
                    month: dt.month,
                    day: dt.day,
                    count: (i * 7 % 11) as u32,
                    level: ((i * 7 % 11) % 5) as u8,
                }
            })
            .collect(),
    });
    data.visualiser = crate::widgets::VisualiserData {
        levels: vec![0.55; 48],
        active: true,
        fresh: false,
    };
    data.frame_ms = 1_767_000_000_000;
    data
}

fn variant_opts_json(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Todo => {
            r#"{"hideDone":false,"items":"[{\"t\":\"Buy milk\",\"d\":false},{\"t\":\"Call Ana\",\"d\":true},{\"t\":\"Ship it\",\"d\":false}]"}"#
        }
        WidgetKind::Notes => {
            r#"{"tint":"","edited":1797600000000,"text":"Buy milk\nCall Ana today"}"#
        }
        WidgetKind::Timer => r#"{"presets":"1,5,10,25"}"#,
        WidgetKind::Github => r#"{"months":true,"user":"buwryme"}"#,
        _ => "{}",
    }
}

fn single_board(kind: WidgetKind, variant: &str, bw: f32, bh: f32) -> WidgetBoard {
    let (ow, oh) = if bw > 0.0 {
        (bw as i64, bh as i64)
    } else {
        let (w, h) = kind.default_size(variant);
        (w as i64, h as i64)
    };
    let json = format!(
        r#"{{"nextId":9,"boardFull":true,"laidScale":0.85,"instances":[{{"uid":"t1","type":"{}","variant":"{}","wx":20,"wy":20,"bw":{},"bh":{},"pinned":false,"zoom":1,"zOrder":1,"screenName":"","opts":{}}}]}}"#,
        kind.as_str(),
        variant,
        ow,
        oh,
        variant_opts_json(kind),
    );
    WidgetBoard::parse(json.as_bytes()).unwrap()
}

#[test]
fn every_variant_paints_visible_distinct_output() {
    let theme = custom_theme();
    let data = rich_data();
    let mut total = 0usize;
    for kind in WidgetKind::ALL {
        let mut seen: Vec<(String, String)> = Vec::new();
        for variant in kind.variant_ids() {
            total += 1;
            let board = single_board(kind, variant, 0.0, 0.0);
            let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
            let list = paint_widget(&board.instances[0].clone(), &board, &ctx);
            assert!(list.visible, "{kind:?}:{variant} invisible");
            assert!(!list.items.is_empty(), "{kind:?}:{variant} painted nothing");
            // Line boxes overshoot their ink on bare faces (poster
            // clock), so allow that much slack around the card.
            assert_within_bounds(&list, 14.0);
            seen.push((variant.to_string(), format!("{:?}", list.items)));
        }
        // Same box for every face: outputs must still differ.
        for variant in kind.variant_ids() {
            let board = single_board(kind, variant, 320.0, 280.0);
            let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
            let list = paint_widget(&board.instances[0].clone(), &board, &ctx);
            assert!(list.visible, "{kind:?}:{variant} invisible at shared size");
            assert!(
                !list.items.is_empty(),
                "{kind:?}:{variant} empty at shared size"
            );
            let fingerprint = format!("{:?}", list.items);
            for (other, other_fp) in &seen {
                let _ = other;
                let _ = other_fp;
            }
            // Compare only against other variants painted at this size:
            // (checked below via pairwise pass)
            seen.push((format!("{variant}@shared"), fingerprint));
        }
        let shared: Vec<&String> = seen
            .iter()
            .filter(|(name, _)| name.ends_with("@shared"))
            .map(|(_, fp)| fp)
            .collect();
        for i in 0..shared.len() {
            for j in i + 1..shared.len() {
                assert_ne!(
                    shared[i],
                    shared[j],
                    "{kind:?} variants {} and {} paint identically",
                    kind.variant_ids()[i % kind.variant_ids().len()],
                    kind.variant_ids()[j % kind.variant_ids().len()]
                );
            }
        }
    }
    assert_eq!(total, 88, "Lucid catalogue variant count");
}

#[test]
fn battery_low_warns_in_error_colour() {
    let theme = custom_theme();
    let mut data = rich_data();
    let warn = single_board(WidgetKind::Battery, "ring", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&warn.instances[0].clone(), &warn, &ctx);
    let err = rgba(theme.error, 1.0);
    let has_error = list.items.iter().any(|item| match item {
        DrawItem::Polygon { fill, .. } => *fill == err,
        _ => false,
    });
    assert!(has_error, "low battery ring must paint in the error colour");
    // Lucid ring: big figures and a small baseline "%" as separate runs.
    assert!(has_text_containing(&list, "15"));
    assert!(list
        .items
        .iter()
        .any(|item| matches!(item, DrawItem::Text { text, .. } if text == "%")));
    assert!(has_text_containing(&list, "left"));
    data.battery.as_mut().unwrap().percent = 80;
    data.battery.as_mut().unwrap().state = BatteryState::Discharging;
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&warn.instances[0].clone(), &warn, &ctx);
    assert!(has_text_containing(&list, "1 h 35 m left"));
}

#[test]
fn todo_focus_and_notes_render_user_content() {
    let theme = custom_theme();
    let data = rich_data();
    let focus = single_board(WidgetKind::Todo, "focus", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&focus.instances[0].clone(), &focus, &ctx);
    assert!(
        has_text_containing(&list, "Buy milk"),
        "focus shows next item"
    );
    assert!(has_text_containing(&list, "Done"));
    assert!(has_text_containing(&list, "Later"));
    assert!(list
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::TodoToggle(0)));
    assert!(list
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::TodoLater(0)));

    let lined = single_board(WidgetKind::Notes, "lined", 0.0, 0.0);
    let text_now = now();
    let _ = text_now;
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&lined.instances[0].clone(), &lined, &ctx);
    assert!(has_text_containing(&list, "Buy milk"));
    assert!(has_text_containing(&list, "5 words"), "lined word count");
    assert!(has_text_containing(&list, "Note"));

    let sticky = single_board(WidgetKind::Notes, "sticky", 0.0, 0.0);
    let list = paint_widget(&sticky.instances[0].clone(), &sticky, &ctx);
    assert!(has_text_containing(&list, "Call Ana today"));
}

#[test]
fn lyrics_karaoke_fills_prefix_and_sun_shows_times() {
    let theme = custom_theme();
    let data = rich_data();
    let karaoke = single_board(WidgetKind::Lyrics, "karaoke", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&karaoke.instances[0].clone(), &karaoke, &ctx);
    assert!(list.visible);
    // Karaoke paints per-word runs; a held long word rides a per-character wave.
    assert!(
        list.items.iter().any(|item| matches!(item, DrawItem::Text { text, .. } if !text.is_empty() && "Second".contains(text.as_str()))),
        "karaoke first word"
    );
    assert!(has_text_containing(&list, "follows"), "karaoke last word");
    let accent = Style::resolve(&karaoke.instances[0], &theme, 0.86, -1.0, -1.0, 1.0).accent;
    let filled = list.items.iter().any(|item| matches!(item, DrawItem::Text { text, color, .. } if *color == accent && text.len() < "Second line follows".len() && !text.is_empty() && "Second line follows".starts_with(text.as_str())));
    assert!(filled, "karaoke paints a sung accent prefix");

    let sun = single_board(WidgetKind::Sun, "compact", 0.0, 0.0);
    let list = paint_widget(&sun.instances[0].clone(), &sun, &ctx);
    assert!(
        has_text_containing(&list, "Sunset · in"),
        "sun compact names next event"
    );
    assert!(
        has_text_containing(&list, "3:52 PM"),
        "sun compact shows the time on its own line"
    );
}

#[test]
fn lyrics_classic_uses_karaoke_word_fill_and_dims_inactive_lines() {
    let theme = custom_theme();
    let data = rich_data();
    let classic = single_board(WidgetKind::Lyrics, "classic", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&classic.instances[0].clone(), &classic, &ctx);
    assert!(list.visible);
    assert!(
        list.items.iter().any(|item| matches!(item, DrawItem::Text { text, .. } if !text.is_empty() && "Second".contains(text.as_str()))),
        "classic paints the held word"
    );
    assert!(has_text_containing(&list, "follows"));
    assert!(has_text_containing(&list, "Third"));
    let bright = list.items.iter().any(|item| {
        matches!(
            item,
            DrawItem::Text { text, color, .. }
                if !text.is_empty() && "Second".starts_with(text.as_str()) && color[3] > 0.9
        )
    });
    assert!(
        bright,
        "classic paints a bright karaoke prefix for the active word"
    );
    assert!(
        list.items.iter().any(|item| {
            matches!(
                item,
                DrawItem::Text { glow: Some(glow), .. }
                    if glow.radius > 0.0 && glow.intensity > 0.0
            )
        }),
        "classic applies the libglint glow to the held word"
    );
    let dim = list.items.iter().any(|item| {
        matches!(
            item,
            DrawItem::Text { text, color, .. } if text == "Third" && color[3] < 0.5
        )
    });
    assert!(dim, "inactive lines stay dimmed");
}

#[test]
fn lyrics_widgets_handle_background_duet_interludes_and_long_words() {
    let theme = custom_theme();
    let mut data = rich_data();
    data.media = Some(MediaInfo {
        title: "Duet".into(),
        artist: "Artist".into(),
        playing: true,
        position_secs: 0.6,
        duration_secs: 20.0,
        ..MediaInfo::default()
    });
    data.lyrics_synced = true;
    data.lyrics = Some(crate::status::Lyrics {
        synced: true,
        instrumental: false,
        source: None,
        lines: vec![
            crate::status::LyricLine {
                start_ms: 0,
                end_ms: 2_000,
                text: "Lead".into(),
                bg_text: Some("ooh ooh".into()),
                bg_words: vec![
                    crate::status::LyricWord {
                        start_ms: 100,
                        end_ms: 900,
                        text: "ooh".into(),
                        space_after: true,
                    },
                    crate::status::LyricWord {
                        start_ms: 900,
                        end_ms: 1_700,
                        text: "ooh".into(),
                        space_after: false,
                    },
                ],
                ..crate::status::LyricLine::default()
            },
            crate::status::LyricLine {
                start_ms: 2_000,
                end_ms: 4_000,
                text: "Answer".into(),
                opposite_voice: true,
                ..crate::status::LyricLine::default()
            },
            crate::status::LyricLine {
                start_ms: 10_000,
                end_ms: 12_000,
                text: "Later".into(),
                ..crate::status::LyricLine::default()
            },
        ],
    });
    let classic = single_board(WidgetKind::Lyrics, "classic", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&classic.instances[0].clone(), &classic, &ctx);
    assert!(has_text_containing(&list, "ooh"));
    assert!(has_text_containing(&list, "Answer"));
    assert!(
        list.items.iter().any(
            |item| matches!(item, DrawItem::Text { glow: Some(glow), .. } if glow.intensity > 0.0)
        ),
        "background vocal long word glows"
    );
    let x_of = |needle: &str| -> Option<f32> {
        list.items.iter().find_map(|item| match item {
            DrawItem::Text { text, x, .. } if text == needle => Some(*x),
            _ => None,
        })
    };
    assert!(
        x_of("Answer").unwrap() > x_of("Lead").unwrap(),
        "second singer aligns opposite"
    );

    data.media.as_mut().unwrap().position_secs = 5.0;
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&classic.instances[0].clone(), &classic, &ctx);
    let dots = list.items.iter().filter(|item| matches!(item, DrawItem::Rect { w, h, radii, .. } if (*w - *h).abs() < 0.01 && *w < 12.0 && radii[0] > 0.0)).count();
    assert!(dots >= 3, "interlude paints three dots, got {dots}");

    let karaoke = single_board(WidgetKind::Lyrics, "karaoke", 0.0, 0.0);
    data.media.as_mut().unwrap().position_secs = 0.6;
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&karaoke.instances[0].clone(), &karaoke, &ctx);
    assert!(has_text_containing(&list, "ooh"));
    assert!(list.items.iter().any(
        |item| matches!(item, DrawItem::Text { glow: Some(glow), .. } if glow.intensity > 0.0)
    ));
}

#[test]
fn lyrics_widget_tints_from_cover_art_when_enabled() {
    let theme = custom_theme();
    let mut data = rich_data();
    data.media = Some(MediaInfo {
        title: "Tinted".into(),
        artist: "Artist".into(),
        playing: true,
        position_secs: 0.6,
        duration_secs: 20.0,
        accent_rgb: Some([30, 60, 220]),
        ..MediaInfo::default()
    });
    data.lyrics_synced = false;
    data.lyrics = Some(crate::status::Lyrics {
        synced: false,
        instrumental: false,
        source: None,
        lines: vec![crate::status::LyricLine {
            start_ms: 0,
            end_ms: 0,
            text: "Plain line".into(),
            ..crate::status::LyricLine::default()
        }],
    });
    let board = single_board(WidgetKind::Lyrics, "classic", 0.0, 0.0);
    let tinted = {
        let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
        paint_widget(&board.instances[0].clone(), &board, &ctx)
    };
    data.media_art_tint = false;
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let plain = paint_widget(&board.instances[0].clone(), &board, &ctx);
    let card_fill = |list: &WidgetDrawList| match &list.items[0] {
        DrawItem::Rect { fill, .. } => *fill,
        _ => panic!("expected card rect"),
    };
    assert_ne!(card_fill(&tinted), card_fill(&plain));
}

#[test]
fn lyrics_classic_shows_plain_unsynced_lyrics() {
    let theme = custom_theme();
    let mut data = rich_data();
    data.lyrics_synced = false;
    data.lyrics = Some(crate::status::Lyrics {
        synced: false,
        instrumental: false,
        source: None,
        lines: vec![
            crate::status::LyricLine {
                start_ms: 0,
                end_ms: 0,
                text: "Plain first line".into(),
                words: Vec::new(),
                ..crate::status::LyricLine::default()
            },
            crate::status::LyricLine {
                start_ms: 0,
                end_ms: 0,
                text: "Plain second line".into(),
                words: Vec::new(),
                ..crate::status::LyricLine::default()
            },
        ],
    });
    let board = single_board(WidgetKind::Lyrics, "classic", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&board.instances[0].clone(), &board, &ctx);
    assert!(list.visible);
    assert!(has_text_containing(&list, "Plain"));
    assert!(has_text_containing(&list, "second"));
}

#[test]
fn lyrics_classic_wraps_long_lines_across_rows() {
    let theme = custom_theme();
    let mut data = rich_data();
    data.media = Some(MediaInfo {
        title: "Long Song".into(),
        artist: "Artist".into(),
        playing: true,
        position_secs: 5.0,
        duration_secs: 20.0,
        ..MediaInfo::default()
    });
    data.lyrics_synced = true;
    data.lyrics = Some(crate::status::Lyrics {
        synced: true,
        instrumental: false,
        source: None,
        lines: vec![crate::status::LyricLine {
            start_ms: 0,
            end_ms: 10_000,
            text: "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau".into(),
            words: Vec::new(),
            ..crate::status::LyricLine::default()
        }],
    });
    let board = single_board(WidgetKind::Lyrics, "classic", 380.0, 320.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&board.instances[0].clone(), &board, &ctx);
    let y_of = |needle: &str| -> Option<f32> {
        list.items.iter().find_map(|item| match item {
            DrawItem::Text { text, y, .. } if text == needle => Some(*y),
            _ => None,
        })
    };
    let alpha_y = y_of("alpha").expect("alpha painted");
    let sigma_y = y_of("sigma").expect("sigma painted");
    assert!(
        (alpha_y - sigma_y).abs() > 1.0,
        "long line must wrap onto later rows: {alpha_y} vs {sigma_y}"
    );
}

#[test]
fn palette_ramp_and_fetch_terminal_paint() {
    let theme = custom_theme();
    let data = rich_data();
    let ramp = single_board(WidgetKind::Palette, "ramp", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&ramp.instances[0].clone(), &ramp, &ctx);
    let fills: std::collections::HashSet<String> = list
        .items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Rect { fill, .. } => Some(format!("{fill:?}")),
            _ => None,
        })
        .collect();
    assert!(
        fills.len() >= 10,
        "ramp has >=10 distinct tone fills, got {}",
        fills.len()
    );
    assert!(list
        .widget_targets
        .iter()
        .any(|t| matches!(t.action, WidgetAction::PaletteCopy(_))));

    let fetch = single_board(WidgetKind::Fetch, "terminal", 0.0, 0.0);
    let list = paint_widget(&fetch.instances[0].clone(), &fetch, &ctx);
    assert!(
        has_text_containing(&list, "bwliss-fetch"),
        "terminal fetch prompt"
    );
    assert!(has_text_containing(&list, "Kernel:"));

    let card = single_board(WidgetKind::Fetch, "card", 0.0, 0.0);
    let list = paint_widget(&card.instances[0].clone(), &card, &ctx);
    assert!(
        has_text_containing(&list, "Bwliss on"),
        "Bwliss-branded fetch card"
    );
}

#[test]
fn toggle_targets_and_phone_ring_paint() {
    let theme = custom_theme();
    let data = rich_data();
    let shapes = single_board(WidgetKind::Toggles, "shapes", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&shapes.instances[0].clone(), &shapes, &ctx);
    assert!(list.bare, "toggle shapes draw on the wallpaper");
    for key in ["wifi", "bluetooth", "dnd", "awake"] {
        assert!(
            list.widget_targets
                .iter()
                .any(|t| t.action == WidgetAction::Toggle(key)),
            "toggle target {key}"
        );
    }
    let phone = single_board(WidgetKind::KdeConnect, "compact", 0.0, 0.0);
    let list = paint_widget(&phone.instances[0].clone(), &phone, &ctx);
    assert!(has_text_containing(&list, "73%"));
    assert!(list
        .widget_targets
        .iter()
        .any(|t| t.action == WidgetAction::PhoneAction("ring")));
}

#[test]
fn lyrics_hide_when_idle_fade_and_nothing_showing() {
    let theme = custom_theme();
    let mut data = rich_data();
    data.lyrics = None;
    let board = single_board(WidgetKind::Lyrics, "words", 0.0, 0.0);
    let ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    let list = paint_widget(&board.instances[0].clone(), &board, &ctx);
    assert!(!list.visible, "idleFade hides lyrics with no lyrics");
}

#[test]
fn photo_next_override_wins_over_time_pick() {
    let theme = custom_theme();
    let mut data = live_data();
    data.photos = vec![
        PhotoItem {
            path: std::path::PathBuf::from("/photos/a.jpg"),
            modified_secs: 100,
        },
        PhotoItem {
            path: std::path::PathBuf::from("/photos/b.jpg"),
            modified_secs: 200,
        },
        PhotoItem {
            path: std::path::PathBuf::from("/photos/c.jpg"),
            modified_secs: 300,
        },
    ];
    let b = board();
    let inst = WidgetInstance {
        uid: "wp".to_string(),
        kind: WidgetKind::Photo,
        variant: "frame".to_string(),
        wx: 0.0,
        wy: 0.0,
        bw: 300.0,
        bh: 220.0,
        zoom: 1.0,
        z_order: 1,
        pinned: false,
        screen_name: String::new(),
        opts: WidgetOptions::default(),
    };
    let overrides = vec![("wp".to_string(), 2usize)];
    let mut ctx = PaintContext::new(&theme, &data, 1920.0, 1080.0);
    ctx.photo_overrides = &overrides;
    let list = paint_widget(&inst, &b, &ctx);
    assert!(list.items.iter().any(|item| matches!(
        item,
        DrawItem::Image { source, .. } if source == "/photos/c.jpg"
    )));
    assert!(list
        .widget_targets
        .iter()
        .any(|target| target.action == WidgetAction::PhotoNext));
}
