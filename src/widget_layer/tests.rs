// SPDX-License-Identifier: LicenseRef-Unknown

use super::*;
use bwliss_shell::look::LucidPrefs;
use bwliss_shell::status::{BatteryStatus, MediaStatus, PlaybackState};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widget_paint::{DrawItem, TextAnchor, WidgetBounds, WidgetDrawList};
use bwliss_shell::widgets::{DateTime, MediaInfo, WidgetBoard, WidgetData, WidgetKind};

fn fixture_theme() -> ThemePalette {
    let mut theme = ThemePalette::default();
    theme.primary = [240, 80, 120];
    theme.primary_container = [40, 20, 30];
    theme.on_primary_container = [230, 220, 225];
    theme.surface_container = [24, 26, 34];
    theme.on_surface = [245, 245, 248];
    theme.on_surface_variant = [180, 184, 196];
    theme
}

fn fixture_now() -> DateTime {
    DateTime::new(2026, 12, 18, 15, 9, 0).unwrap()
}

fn empty_adapter() -> WidgetAdapter {
    // No search paths means icon lookups are guaranteed misses with no
    // filesystem reads at all.
    WidgetAdapter::new()
}

pub(super) fn fixture_list(items: Vec<DrawItem>, z_order: i32, visible: bool) -> WidgetDrawList {
    WidgetDrawList {
        uid: "fixture".to_string(),
        kind: WidgetKind::Github,
        variant: "year".to_string(),
        screen_name: String::new(),
        bounds: WidgetBounds {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 200.0,
        },
        radius: 12.0,
        bare: false,
        z_order,
        visible,
        targets: Vec::new(),
        calendar_targets: Vec::new(),
        widget_targets: Vec::new(),
        items,
    }
}

#[test]
fn paint_uses_look_glass_alpha_and_corner_scale() {
    let board = WidgetBoard::parse(
        br#"{"laidScale":0.85,"instances":[
            {"uid":"cal","type":"calendar","variant":"month","wx":20,"wy":200,"bw":300,"bh":306,"zOrder":3,"opts":{"showMonthName":true}}
        ]}"#,
    )
    .unwrap();
    let data = WidgetData::at(fixture_now());
    let theme = fixture_theme();
    let mut look = LookConfig::from_parts(LucidPrefs::default(), 0.5);
    look.corner_scale = 0.5;
    // Blur 0.5 snaps to the locked Medium glass level (0.40), so the
    // shell alpha is 1 - 0.40 * 0.85 = 0.66 (see `prefs_glass::LEVELS`).
    assert!((look.glass_alpha - 0.66).abs() < 1e-5);
    let mut adapter = empty_adapter();
    let lists = adapter.paint_draw_lists(&board, &data, &theme, &look, 1920.0, 1080.0, "", true);
    assert_eq!(lists.len(), 1);
    let list = &lists[0];
    assert_eq!(list.radius, 12.0);
    match &list.items[0] {
        DrawItem::Rect { fill, radii, .. } => {
            assert!((fill[3] - 0.66).abs() < 1e-5);
            assert_eq!(*radii, [12.0; 4]);
            assert_eq!(
                fill[0..3],
                [
                    theme.surface_container[0] as f32 / 255.0,
                    theme.surface_container[1] as f32 / 255.0,
                    theme.surface_container[2] as f32 / 255.0,
                ]
            );
        }
        other => panic!("first item was {other:?}"),
    }
    assert!(has_visible_draws(&lists));

    // An idle visualiser with idleFade is not visible content.
    let visual = WidgetBoard::parse(
        br#"{"instances":[{"uid":"vis","type":"visualiser","variant":"bars","wx":0,"wy":0,"bw":320,"bh":80}]}"#,
    )
    .unwrap();
    let lists = adapter.paint_draw_lists(
        &visual,
        &WidgetData::at(fixture_now()),
        &theme,
        &look,
        320.0,
        200.0,
        "",
        true,
    );
    assert!(!has_visible_draws(&lists));
}

#[test]
fn glance_shadow_text_weight_follows_persisted_font_family() {
    let board = WidgetBoard::parse(
        br#"{"laidScale":0.85,"instances":[
            {"uid":"glance","type":"glance","variant":"line","wx":20,"wy":79,"bw":460,"bh":96,"zOrder":1,"opts":{"tone":"auto"}}
        ]}"#,
    )
    .unwrap();
    let data = WidgetData::at(fixture_now());
    let theme = fixture_theme();
    let mut adapter = empty_adapter();
    let mut date_weight = |font_family: &str| {
        let mut look = LookConfig::from_parts(LucidPrefs::default(), 0.5);
        look.font_family = font_family.to_string();
        let lists =
            adapter.paint_draw_lists(&board, &data, &theme, &look, 1920.0, 1080.0, "", true);
        let list = &lists[0];
        list.items
            .iter()
            .filter_map(|item| match item {
                DrawItem::Text { text, weight, .. } if text == "Friday, 18 Dec" => Some(*weight),
                _ => None,
            })
            .collect::<Vec<u16>>()
    };
    // Persisted live family: Lucid ShadowText renders at Normal.
    assert_eq!(date_weight("Allo Variable"), vec![400, 400]);
    // Brand aliases resolve to the Flex family: snapped wght axis.
    assert_eq!(date_weight(""), vec![550, 550]);
    assert_eq!(date_weight("Google Sans"), vec![550, 550]);
}

#[test]
fn glance_weather_and_context_icons_are_filled() {
    let mut adapter = empty_adapter();
    let icon = |name: &'static str, x: f32| DrawItem::Icon {
        name,
        x,
        y: 5.0,
        size: 16.0,
        color: [1.0, 1.0, 1.0, 1.0],
        alpha: 1.0,
    };
    let list = fixture_list(
        vec![
            icon("cloud", 5.0),
            icon("wb_twilight", 30.0),
            icon("today", 55.0),
        ],
        5,
        true,
    );
    let scene = adapter.scene_from_draw_lists(&[list], 200.0, 200.0, 1.0);
    let filled = |name: &str| {
        scene
            .texts
            .iter()
            .find(|t| t.text == name)
            .unwrap_or_else(|| panic!("missing icon {name}"))
            .symbol_filled
    };
    assert!(filled("cloud"));
    assert!(filled("wb_twilight"));
    assert!(!filled("today"));
}

#[test]
fn shadow_text_items_use_sans_family() {
    let mut adapter = empty_adapter();
    let temp = |x: f32, shadow_text: bool| DrawItem::Text {
        x,
        y: 10.0,
        text: "8°".to_string(),
        size: 24.0,
        weight: 400,
        color: [1.0, 1.0, 1.0, 1.0],
        anchor: TextAnchor::Start,
        max_width: None,
        shadow_text,
        tabular: false,
        tracking_em: None,
        glow: None,
    };
    let list = fixture_list(vec![temp(10.0, true), temp(60.0, false)], 5, true);
    let scene = adapter.scene_from_draw_lists(&[list], 200.0, 200.0, 1.0);
    assert_eq!(scene.texts.len(), 2);
    // Lucid ShadowText and plain LText alike always use
    // Theme.fontFamily (sans): a compact degree stat is proportional
    // sans, not mono (fixture lists are not Fetch-terminal).
    assert_eq!(scene.texts[0].family, FontFamily::Sans);
    assert_eq!(scene.texts[1].family, FontFamily::Sans);
}

#[test]
fn unresolved_media_art_paints_music_note_placeholder() {
    let mut adapter = empty_adapter();
    adapter.fallback_ink = [0.9, 0.9, 0.9, 0.7];
    let missing = "/tmp/bwliss-widget-missing-art-fixture.png";
    let _ = std::fs::remove_file(missing);
    let mut list = fixture_list(
        vec![DrawItem::Image {
            x: 10.0,
            y: 20.0,
            w: 80.0,
            h: 80.0,
            source: missing.to_string(),
            shape: None,
            corner: 16.0,
            alpha: 1.0,
        }],
        5,
        true,
    );
    list.kind = WidgetKind::Media;
    let scene = adapter.scene_from_draw_lists(&[list], 200.0, 200.0, 1.0);
    assert!(scene.images.is_empty());
    let note = scene
        .texts
        .iter()
        .find(|text| text.text == "music_note")
        .expect("missing media art falls back to a note icon");
    assert_eq!(note.family, FontFamily::Icons);
    assert!(note.symbol_filled);
}

#[test]
fn adapter_maps_all_draw_items_and_fallbacks() {
    let mut adapter = empty_adapter();
    let list = fixture_list(
        vec![
            DrawItem::Rect {
                x: 10.0,
                y: 20.0,
                w: 50.0,
                h: 30.0,
                radii: [4.0, 5.0, 6.0, 7.0],
                fill: [0.2, 0.3, 0.4, 0.8],
                border: Some((2.0, [1.0, 1.0, 1.0, 0.5])),
            },
            DrawItem::Text {
                x: 100.0,
                y: 40.0,
                text: "Hello".to_string(),
                size: 16.0,
                weight: 600,
                color: [1.0, 0.0, 0.0, 0.5],
                anchor: TextAnchor::Center,
                max_width: Some(80.0),
                shadow_text: false,
                tabular: false,
                tracking_em: None,
                glow: None,
            },
            DrawItem::Text {
                x: 10.0,
                y: 10.0,
                text: String::new(),
                size: 12.0,
                weight: 400,
                color: [1.0, 1.0, 1.0, 1.0],
                anchor: TextAnchor::Start,
                max_width: None,
                shadow_text: false,
                tabular: false,
                tracking_em: None,
                glow: None,
            },
            DrawItem::Icon {
                name: "material_missing",
                x: 5.0,
                y: 5.0,
                size: 16.0,
                color: [1.0, 1.0, 1.0, 1.0],
                alpha: 1.0,
            },
            DrawItem::Polygon {
                points: vec![(10.0, 100.0), (60.0, 100.0), (35.0, 140.0)],
                fill: [0.0, 1.0, 0.0, 0.9],
                fallback: None,
            },
            DrawItem::Polygon {
                points: vec![(10.0, 10.0), (20.0, 20.0)],
                fill: [0.0, 1.0, 0.0, 1.0],
                fallback: Some(Box::new(DrawItem::Rect {
                    x: 150.0,
                    y: 150.0,
                    w: 20.0,
                    h: 10.0,
                    radii: [2.0; 4],
                    fill: [1.0, 1.0, 0.0, 1.0],
                    border: None,
                })),
            },
            DrawItem::Polyline {
                points: vec![(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)],
                width: 2.0,
                color: [0.0, 0.0, 1.0, 1.0],
                closed: false,
                fill: None,
                fallback: None,
            },
            DrawItem::Image {
                x: 80.0,
                y: 80.0,
                w: 40.0,
                h: 40.0,
                source: "/tmp/cover.png".to_string(),
                shape: Some("cookie9".to_string()),
                corner: 20.0,
                alpha: 1.0,
            },
            DrawItem::Rect {
                x: 300.0,
                y: 0.0,
                w: 20.0,
                h: 20.0,
                radii: [0.0; 4],
                fill: [1.0, 0.0, 1.0, 1.0],
                border: None,
            },
        ],
        5,
        true,
    );
    let scene = adapter.scene_from_draw_lists(&[list], 200.0, 200.0, 1.0);
    assert_eq!(scene.clear, [0.0, 0.0, 0.0, 0.0]);
    // Explicit rect + polygon fallback rect + 3 polyline round
    // cap/joint discs (the trailing rect is offscreen culled).
    assert_eq!(scene.rects.len(), 5);
    let rect = &scene.rects[0];
    assert_eq!((rect.x, rect.y, rect.w, rect.h), (10.0, 20.0, 50.0, 30.0));
    assert_eq!(rect.radii, [4.0, 5.0, 6.0, 7.0]);
    assert_eq!(rect.border, Some((2.0, [1.0, 1.0, 1.0, 0.5])));
    // Invalid polygon fell back to its rounded rect.
    assert_eq!((scene.rects[1].x, scene.rects[1].y), (150.0, 150.0));
    assert_eq!(scene.texts.len(), 2);
    let text = &scene.texts[0];
    assert_eq!(text.text, "Hello");
    assert_eq!(text.anchor, SceneTextAnchor::Center);
    assert_eq!(text.color, [1.0, 0.0, 0.0, 0.5]);
    assert_eq!(text.max_width, None);
    assert_eq!(text.family, FontFamily::Sans);
    // Missing icon and unsupported image are both skipped.
    assert!(scene.images.is_empty());
    // Triangle + two polyline segments.
    assert_eq!(scene.shapes.len(), 3);
    let triangle = scene.shapes[0].source.geometry();
    assert!(triangle.flatten(0.01).len() >= 3);
    assert_eq!((scene.shapes[0].x, scene.shapes[0].y), (10.0, 100.0));
    assert_eq!((scene.shapes[0].w, scene.shapes[0].h), (50.0, 40.0));
}

#[test]
fn adapter_preserves_z_order_and_visibility() {
    let mut adapter = empty_adapter();
    let make = |text: &str, z: i32, visible: bool| {
        let mut list = fixture_list(
            vec![DrawItem::Text {
                x: 10.0,
                y: 10.0,
                text: text.to_string(),
                size: 12.0,
                weight: 500,
                color: [1.0, 1.0, 1.0, 1.0],
                anchor: TextAnchor::Start,
                max_width: None,
                shadow_text: false,
                tabular: false,
                tracking_em: None,
                glow: None,
            }],
            z,
            visible,
        );
        list.uid = text.to_string();
        list
    };
    let lists = vec![
        make("z2", 2, true),
        make("z1", 1, true),
        make("hidden", 0, false),
    ];
    let scene = adapter.scene_from_draw_lists(&lists, 200.0, 200.0, 1.0);
    let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["z1", "z2"]);
}

#[test]
fn poll_state_uses_minute_second_and_interval_cadences() {
    let base = Instant::now();
    let mut minute = WidgetPollState::new(base, 60 * 100 + 5, false, None);
    assert!(!minute.clock_due(60 * 100 + 59));
    assert!(minute.clock_due(60 * 101));
    assert!(!minute.clock_due(60 * 101 + 30));

    let mut seconds = WidgetPollState::new(base, 1_000, true, None);
    assert!(!seconds.clock_due(1_000));
    assert!(seconds.clock_due(1_001));
    assert!(!seconds.clock_due(1_001));
    assert!(seconds.clock_due(1_002));

    assert!(!minute.system_due(base + Duration::from_millis(1_999)));
    assert!(minute.system_due(base + Duration::from_secs(2)));
    assert!(!minute.system_due(base + Duration::from_secs(2)));
    assert!(minute.system_due(base + Duration::from_secs(4)));

    assert!(!minute.weather_check_due(base + Duration::from_millis(9_999)));
    assert!(minute.weather_check_due(base + Duration::from_secs(10)));
    let stamp = Some(WidgetWeatherStamp {
        modified: Some(SystemTime::UNIX_EPOCH),
        len: 42,
    });
    assert!(minute.weather_changed(stamp.clone()));
    assert!(!minute.weather_changed(stamp.clone()));
    assert!(minute.weather_changed(Some(WidgetWeatherStamp {
        modified: Some(SystemTime::UNIX_EPOCH),
        len: 43,
    })));
    assert!(minute.weather_changed(None));
}

#[test]
fn data_dirty_detection_compares_all_fields() {
    let mut data = WidgetData::at(fixture_now());
    let same = data.clone();
    assert!(!replace_if_changed(&mut data, same));
    let same_again = data.clone();
    assert!(!replace_if_changed(&mut data, same_again));

    let mut next = data.clone();
    next.now.second = 1;
    assert!(replace_if_changed(&mut data, next));

    let mut next = data.clone();
    next.system.cpu = 0.5;
    assert!(replace_if_changed(&mut data, next));

    let mut next = data.clone();
    next.media = Some(MediaInfo::default());
    assert!(replace_if_changed(&mut data, next));

    let mut next = data.clone();
    next.weather = Some(
        bwliss_shell::widgets::WeatherInfo::parse_cache(br#"{"tempC":10,"isDay":true}"#).unwrap(),
    );
    assert!(replace_if_changed(&mut data, next));
}

#[test]
fn status_conversion_is_honest_about_missing_art_and_progress() {
    let status = MediaStatus {
        player: "spotify".to_string(),
        status: PlaybackState::Playing,
        title: "Song".to_string(),
        artist: "Artist".to_string(),
        art_url: None,
        position_ms: None,
        length_ms: None,
    };
    let media = media_from_status(Some(&status)).unwrap();
    assert_eq!(media.title, "Song");
    assert_eq!(media.artist, "Artist");
    assert!(media.playing);
    assert_eq!(media.art_source, None);
    assert_eq!(media.accent_rgb, None);
    assert_eq!(media.position_secs, 0.0);
    assert_eq!(media.duration_secs, 0.0);
    assert!(media.can_previous && media.can_next);
    assert!(media_from_status(None).is_none());

    let paused = MediaStatus {
        status: PlaybackState::Paused,
        ..status.clone()
    };
    assert!(!media_from_status(Some(&paused)).unwrap().playing);

    // Lucid falls back to the player identity when a track has no artist.
    let unnamed = MediaStatus {
        player: "Spotify".to_string(),
        artist: String::new(),
        ..status.clone()
    };
    assert_eq!(media_from_status(Some(&unnamed)).unwrap().artist, "Spotify");

    let battery = BatteryStatus {
        percent: 64,
        charging: true,
        present: true,
    };
    let mapped = battery_from_status(Some(&battery)).expect("battery maps");
    assert_eq!((mapped.percent, mapped.charging), (64, true));
    let absent = BatteryStatus {
        present: false,
        ..battery
    };
    assert!(battery_from_status(Some(&absent)).is_none());
}

#[test]
fn media_animator_interpolates_position_and_flows_wave() {
    let look = LookConfig::from_parts(LucidPrefs::default(), 0.0);
    let mut animator = MediaAnimator::new();
    let playing = MediaInfo {
        title: "Song".to_string(),
        artist: "Artist".to_string(),
        playing: true,
        position_secs: 10.0,
        duration_secs: 120.0,
        ..MediaInfo::default()
    };
    assert!(animator.advance(0.0, Some(&playing), &look, false, true));
    let start = animator.paint_animation().unwrap();
    assert_eq!(start.live_position_secs, 10.0);
    assert_eq!(start.play_morph, 1.0);
    assert_eq!(start.shape_to, MaterialShape::Cookie9Sided);
    assert!(animator.is_animating());

    assert!(animator.advance(0.5, Some(&playing), &look, false, true));
    let half = animator.paint_animation().unwrap();
    assert!((half.live_position_secs - 10.5).abs() < 1e-6);
    assert!((half.wave_time_secs - 0.5).abs() < 1e-6);

    let paused = MediaInfo {
        playing: false,
        ..playing.clone()
    };
    assert!(animator.advance(0.0, Some(&paused), &look, false, true));
    let frozen = animator.paint_animation().unwrap();
    let wave_at_pause = frozen.wave_time_secs;
    // The play button morphs circle-ward over durDefaultSpatial.
    assert!(animator.is_animating());
    assert!(animator.advance(look.ms(500.0) / 1000.0, Some(&paused), &look, false, true));
    let rested = animator.paint_animation().unwrap();
    assert_eq!(rested.play_morph, 0.0);
    assert_eq!(rested.wave_time_secs, wave_at_pause);
    assert!(!animator.is_animating());
    assert!((rested.live_position_secs - 10.5).abs() < 1e-6);

    // Paused ticks do not move live progress or flow the wave.
    assert!(!animator.advance(1.0, Some(&paused), &look, false, true));
    let still = animator.paint_animation().unwrap();
    assert!((still.live_position_secs - 10.5).abs() < 1e-6);
    assert_eq!(still.wave_time_secs, wave_at_pause);
}

#[test]
fn media_animator_eases_seeks_and_snaps_track_shape_changes() {
    let look = LookConfig::from_parts(LucidPrefs::default(), 0.0);
    let mut animator = MediaAnimator::new();
    let track = MediaInfo {
        title: "Song".to_string(),
        artist: "Artist".to_string(),
        playing: true,
        position_secs: 30.0,
        duration_secs: 120.0,
        ..MediaInfo::default()
    };
    animator.advance(0.0, Some(&track), &look, false, true);
    let seeked = MediaInfo {
        position_secs: 90.0,
        ..track.clone()
    };
    assert!(animator.advance(0.0, Some(&seeked), &look, false, true));
    let jump_start = animator.paint_animation().unwrap();
    // Large discontinuity starts at the old displayed position and eases.
    assert!((jump_start.live_position_secs - 30.0).abs() < 1e-6);
    assert!(animator.is_animating());
    let jump_duration = look.ms(320.0) / 1000.0;
    animator.advance(jump_duration * 0.5, Some(&seeked), &look, false, true);
    let mid = animator.paint_animation().unwrap();
    assert!(mid.live_position_secs > 30.0 && mid.live_position_secs < 90.5);
    animator.advance(jump_duration * 0.5, Some(&seeked), &look, false, true);
    let landed = animator.paint_animation().unwrap();
    assert!((landed.live_position_secs - f64::from(90.0 + jump_duration)).abs() < 1e-3);

    // A small poll correction (<1.5 s) snaps without a jump.
    let corrected = MediaInfo {
        position_secs: landed.live_position_secs + 0.5,
        playing: false,
        ..track.clone()
    };
    animator.advance(0.0, Some(&corrected), &look, false, true);
    let snapped = animator.paint_animation().unwrap();
    assert!((snapped.live_position_secs - corrected.position_secs).abs() < 1e-6);

    // Changing track snaps progress and morphs the cover shape.
    let next = MediaInfo {
        title: "yes, and?".to_string(),
        artist: "Ariana Grande".to_string(),
        playing: false,
        position_secs: 0.0,
        duration_secs: 200.0,
        ..MediaInfo::default()
    };
    assert!(animator.advance(0.0, Some(&next), &look, false, true));
    let shape_start = animator.paint_animation().unwrap();
    assert_eq!(shape_start.live_position_secs, 0.0);
    assert_eq!(shape_start.shape_from, MaterialShape::Cookie9Sided);
    assert_eq!(shape_start.shape_to, MaterialShape::Pentagon);
    assert_eq!(shape_start.shape_morph, 0.0);

    let shape_duration = look.ms(650.0) / 1000.0;
    animator.advance(shape_duration * 0.5, Some(&next), &look, false, true);
    let shape_mid = animator.paint_animation().unwrap();
    assert!(shape_mid.shape_morph > 0.0 && shape_mid.shape_morph < 1.0);
    animator.advance(shape_duration * 0.5, Some(&next), &look, false, true);
    let shape_done = animator.paint_animation().unwrap();
    assert_eq!(shape_done.shape_from, MaterialShape::Pentagon);
    assert_eq!(shape_done.shape_to, MaterialShape::Pentagon);
    assert_eq!(shape_done.shape_morph, 0.0);

    // The same track stays on its hash-selected shape.
    let same_shape = media_track_shape_for(Some(&next));
    assert_eq!(same_shape, MaterialShape::Pentagon);
}

#[test]
fn adapter_layers_polygons_after_images_above_the_cover() {
    let mut adapter = empty_adapter();
    let list = fixture_list(
        vec![
            DrawItem::Image {
                x: 80.0,
                y: 80.0,
                w: 60.0,
                h: 60.0,
                source: "/tmp/missing-cover.png".to_string(),
                shape: Some("cookie9".to_string()),
                corner: 30.0,
                alpha: 1.0,
            },
            DrawItem::Polygon {
                points: vec![(95.0, 95.0), (125.0, 95.0), (125.0, 125.0), (95.0, 125.0)],
                fill: [1.0, 0.2, 0.2, 0.5],
                fallback: None,
            },
        ],
        2,
        true,
    );
    let scene = adapter.scene_from_draw_lists(&[list], 200.0, 200.0, 2.0);
    // The polygon was converted to an image pushed after the cover slot so
    // it paints above the artwork in the scene's image pass.
    assert_eq!(scene.images.len(), 1);
    let overlay = &scene.images[0];
    assert!((overlay.x - 95.0).abs() < 1e-3);
    assert!((overlay.y - 95.0).abs() < 1e-3);
    assert!((overlay.w - 30.0).abs() < 1e-3);
    assert!((overlay.h - 30.0).abs() < 1e-3);
    assert!(scene.shapes.is_empty());
}

#[test]
fn cached_github_parser_is_bounded_and_read_only() {
    let answer = br#"{"ok":true,"user":"buwryme","total":42,"streak":3,"longest":11,"days":[["2026-12-17",5,2]],"stale":false}"#;
    let status = parse_cached_github(answer, "buwryme").unwrap();
    match status {
        GithubStatus::Ready(report) => {
            assert_eq!(report.user, "buwryme");
            assert_eq!(report.total, 42);
        }
        other => panic!("unexpected status {other:?}"),
    }
    assert!(parse_cached_github(answer, "someone").is_none());
    assert!(parse_cached_github(br#"{"ok":false,"error":"notfound","user":"x"}"#, "x").is_none());
    assert!(parse_cached_github(b"not json", "x").is_none());
    assert!(parse_cached_github(answer, "").is_none());
}

#[test]
fn github_html_parser_extracts_days_counts_streaks_and_errors() {
    let page = r#"<html><body>
        <tool-tip for="c1">3 contributions on December 17</tool-tip>
        <tool-tip for="c2">No contributions on December 18</tool-tip>
        <table><tr>
          <td id="c1" data-date="2026-12-17" data-level="2"></td>
          <td id="c2" data-date="2026-12-18" data-level="0"></td>
        </tr></table>
        <h2 id="js-contribution-activity-description">5 contributions in 2026</h2>
    </body></html>"#;
    assert!(valid_github_user("buwryme"));
    assert!(valid_github_user("a-b-c"));
    assert!(!valid_github_user(""));
    assert!(!valid_github_user("-bad"));
    assert!(!valid_github_user("bad-"));
    assert!(!valid_github_user("bad--name"));
    assert!(!valid_github_user("bad name"));
    assert!(!valid_github_user(&"a".repeat(40)));

    let status = parse_github_contributions_html(page, "buwryme", (2026, 12, 18));
    let GithubStatus::Ready(report) = status else {
        panic!("expected ready, got {status:?}");
    };
    assert_eq!(report.user, "buwryme");
    assert_eq!(report.total, 5);
    assert_eq!(report.days.len(), 2);
    assert_eq!(report.days[0].date, "2026-12-17");
    assert_eq!(report.days[0].count, 3);
    assert_eq!(report.days[0].level, 2);
    assert_eq!(report.days[1].count, 0);
    // Today (Dec 18) with no contribution yet keeps yesterday's streak.
    assert_eq!(report.streak, 1);
    assert_eq!(report.longest, 1);
    assert!(!report.stale);

    // Answer JSON stays compatible with the existing parser and cache path.
    let answer = github_report_answer_json(&report, false);
    assert_eq!(
        GithubStatus::from_answer(answer.as_bytes(), "BUWRYME"),
        GithubStatus::Ready(report.clone())
    );
    assert!(parse_cached_github(answer.as_bytes(), "buwryme").is_some());

    // Errors.
    assert_eq!(
        parse_github_contributions_html("", "buwryme", (2026, 12, 18)),
        GithubStatus::Error(GithubError::Parse)
    );
    assert_eq!(
        parse_github_contributions_html(page, "bad name", (2026, 12, 18)),
        GithubStatus::Error(GithubError::Invalid)
    );
    assert_eq!(
        parse_github_contributions_html("<title>404</title>", "buwryme", (2026, 12, 18)),
        GithubStatus::Error(GithubError::NotFound)
    );

    // Full run: streak breaks on a gap and longest picks the best run.
    let page = r#"<span id="js-contribution-activity-description">6 contributions</span>
        <tool-tip for="a">1 contribution</tool-tip>
        <tool-tip for="b">2 contributions</tool-tip>
        <td id="a" data-date="2026-12-14"></td>
        <td id="b" data-date="2026-12-15"></td>
        <td id="c" data-date="2026-12-16" data-level="1"></td>
        <td id="d" data-date="2026-12-17"></td>
        <td id="e" data-date="2026-12-18"></td>"#;
    let GithubStatus::Ready(run) = parse_github_contributions_html(page, "user", (2026, 12, 18))
    else {
        panic!("expected run");
    };
    assert_eq!(run.days.len(), 5);
    assert!(valid_github_user("u"));
    // 14,15 have contributions, 16 has level but no tooltip count -> 0;
    // 17,18 zero. longest=2, streak=0.
    assert_eq!(run.longest, 2);
    assert_eq!(run.streak, 0);
}

#[test]
fn github_fetcher_invalid_is_immediate_and_poll_cadence_is_bounded() {
    let mut fetcher = GithubFetcher::new();
    assert!(!fetcher.request("bad name"));
    let update = fetcher.poll().expect("immediate invalid update");
    assert_eq!(update.status, GithubStatus::Error(GithubError::Invalid));
    assert!(fetcher.poll().is_none());
    assert!(!fetcher.is_busy());

    let now = Instant::now();
    let mut poll = WidgetPollState::new(now, 0, false, None);
    assert!(!poll.github_due(now + WIDGET_GITHUB_INTERVAL - Duration::from_secs(1)));
    assert!(poll.github_due(now + WIDGET_GITHUB_INTERVAL));
    assert!(!poll.github_due(now + WIDGET_GITHUB_INTERVAL + Duration::from_secs(1)));
}

#[test]
fn live_github_page_parses_when_fixture_present() {
    // Manual/live verification hook: point BWLISS_TEST_GITHUB_HTML at a
    // saved https://github.com/users/<user>/contributions page.
    let Ok(path) = std::env::var("BWLISS_TEST_GITHUB_HTML") else {
        return;
    };
    let user = std::env::var("BWLISS_TEST_GITHUB_USER").unwrap_or_else(|_| "buwryme".to_owned());
    let page = std::fs::read_to_string(&path).expect("fixture readable");
    let status = parse_github_contributions_html(&page, &user, (2026, 12, 20));
    let GithubStatus::Ready(report) = status else {
        panic!("live page did not parse: {status:?}");
    };
    assert!(report.days.len() >= 300, "days={}", report.days.len());
    assert!(report.total > 0);
    eprintln!(
        "github live fixture: user={} days={} total={} streak={} longest={}",
        report.user,
        report.days.len(),
        report.total,
        report.streak,
        report.longest
    );
}

#[test]
fn cava_parser_smoothing_and_config_are_bounded() {
    let conf = cava_conf_text(1000);
    assert!(conf.contains("bars = 320"));
    assert!(conf.contains("method = raw"));
    let conf_small = cava_conf_text(1);
    assert!(conf_small.contains("bars = 8"));

    let frame = parse_cava_frame("100 50 0 120 bad -5", &[]);
    assert_eq!(frame.len(), 6);
    assert!((frame[0] - 1.0).abs() < 1e-6);
    assert!((frame[1] - 0.5).abs() < 1e-6);
    assert_eq!(frame[2], 0.0);
    assert!((frame[3] - 1.0).abs() < 1e-6);
    assert_eq!(frame[4], 0.0);
    assert_eq!(frame[5], 0.0);
    let smoothed = parse_cava_frame("50", &[0.8]);
    assert!((smoothed[0] - (0.8 * 0.78 + 0.5 * 0.22)).abs() < 1e-5);
    assert!(parse_cava_frame("", &[0.5]).is_empty());
    let long = (0..400).map(|_| "50").collect::<Vec<_>>().join(" ");
    assert_eq!(parse_cava_frame(&long, &[]).len(), VISUALISER_MAX_BANDS);

    let mut sampler = VisualiserSampler::new();
    assert!(!sampler.is_running());
    assert!(sampler.poll(Instant::now()).is_none());
    sampler.stop();
}

#[test]
fn adapter_edit_glue_drags_widgets_and_exposes_full_screen_regions() {
    let mut adapter = empty_adapter();
    let mut board = WidgetBoard::default();
    let uid = board
        .add_widget(WidgetKind::Visualiser, "bars", 100.0, 100.0, "")
        .unwrap();
    let expected = uid.clone();
    adapter.enable_edit_mode(&board, 1920.0, 1080.0);
    assert!(adapter.edit_active());
    assert_eq!(adapter.input_regions(), vec![[0, 0, 1920, 1080]]);
    let hit = adapter.edit_press(&mut board, 200.0, 150.0, 1920.0, 1080.0);
    assert!(
        matches!(hit, bwliss_shell::widgets::EditHit::Widget { ref uid, .. } if uid == &expected)
    );
    assert!(adapter.edit_motion(&mut board, 310.0, 230.0));
    assert!(adapter.edit_release(&board));
    let inst = board.instance(&uid).unwrap();
    assert_eq!((inst.wx, inst.wy), (210.0, 180.0));
    assert!(adapter.disable_edit_mode(&mut board));
    assert!(!adapter.edit_active());
}

#[test]
fn desktop_field_grabs_bare_desktop_on_widgets_surface_only() {
    // Bare-desktop right-clicks (context menu) reach the shell only
    // if the Bottom widgets surface holds the desktop-field
    // fullscreen grab; the Overlay sheets surface must stay empty
    // in that state or it would swallow every pointer event.
    let mut adapter = empty_adapter();
    adapter.input.desktop_field = true;
    adapter.input.set_screen_size(1920.0, 1080.0, "DP-1");
    assert_eq!(
        adapter.widget_input_regions(),
        vec![[0, 0, 1920, 1080]],
        "widgets surface must grab the bare desktop"
    );
    assert!(
        adapter.sheet_regions().is_empty(),
        "sheets surface must not grab on desktop_field alone"
    );
}

#[test]
fn github_action_url_is_pure_and_validated() {
    let board = WidgetBoard::parse(
        br#"{"instances":[{"uid":"gh","type":"github","variant":"year","opts":{"user":"buwryme"}}]}"#,
    )
    .unwrap();
    assert_eq!(
        widget_action_url("gh", WidgetAction::GithubProfile, &board).as_deref(),
        Some("https://github.com/buwryme")
    );
    assert!(widget_action_url("missing", WidgetAction::GithubProfile, &board).is_none());
    assert!(widget_action_url("gh", WidgetAction::Clock, &board).is_none());
    let bad = WidgetBoard::parse(
        br#"{"instances":[{"uid":"gh","type":"github","variant":"year","opts":{"user":"-bad"}}]}"#,
    )
    .unwrap();
    assert!(widget_action_url("gh", WidgetAction::GithubProfile, &bad).is_none());
}

#[test]
fn status_builders_cover_network_toggles_and_shortcuts() {
    use bwliss_shell::status::{AudioStatus, BluetoothStatus, NetworkKind, NetworkStatus};
    let net = NetworkStatus {
        connected: true,
        label: "HomeNet".into(),
        kind: NetworkKind::Wifi,
        signal: 82,
    };
    let info = network_from_status(Some(&net), false).unwrap();
    assert!(info.online() && info.wifi);
    assert_eq!(info.connection, "HomeNet");
    assert_eq!(info.signal, Some(82));
    // Hide-name mode: the SSID never reaches the widget model.
    let hidden = network_from_status(Some(&net), true).unwrap();
    assert!(hidden.online() && hidden.wifi);
    assert_eq!(hidden.connection, "Connected");
    assert!(network_from_status(None, true).is_none());
    assert!(network_from_status(Some(&NetworkStatus::default()), true).is_none());

    let status = SystemStatus {
        wifi_enabled: Some(true),
        network: Some(net),
        bluetooth: Some(BluetoothStatus {
            powered: true,
            connected: 2,
            devices: Vec::new(),
        }),
        audio: Some(AudioStatus {
            volume_percent: 64,
            muted: false,
        }),
        mic: Some(AudioStatus {
            volume_percent: 50,
            muted: true,
        }),
        ..SystemStatus::default()
    };
    let toggles = toggles_from_status(&status, true, false, true, false, false);
    let by_key = |k: &str| toggles.iter().find(|t| t.key == k).unwrap();
    assert!(by_key("wifi").on && by_key("wifi").state == "HomeNet");
    let hidden_toggles = toggles_from_status(&status, true, false, true, false, true);
    let hidden_wifi = hidden_toggles.iter().find(|t| t.key == "wifi").unwrap();
    assert!(hidden_wifi.on && hidden_wifi.state == "Connected");
    assert!(by_key("bluetooth").on && by_key("bluetooth").state == "2 connected");
    assert!(by_key("dnd").on);
    assert!(!by_key("awake").on);
    assert!(by_key("dark").on && by_key("dark").icon == "dark_mode");
    assert!(!by_key("nightlight").on);
    assert!(by_key("sound").on && by_key("sound").state == "64%");
    assert!(!by_key("mic").on && by_key("mic").state == "Muted");

    let pinned = vec![bwliss_shell::dock::PinnedApp {
        id: "firefox".into(),
        app_id: "firefox".into(),
        name: "Firefox".into(),
        icon: "firefox".into(),
        command: vec!["firefox".into()],
    }];
    let apps = shortcuts_from_pinned(&pinned);
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].name, "Firefox");
    assert_eq!(apps[0].app_id, "firefox");
}

#[test]
fn palette_hex_covers_roles_ramp_and_scheme() {
    let theme = ThemePalette::default();
    assert_eq!(palette_hex_for(&theme, 0), Some(rgb_to_hex(theme.primary)));
    assert_eq!(
        palette_hex_for(&theme, 3),
        Some(rgb_to_hex(theme.primary_container))
    );
    assert_eq!(
        palette_hex_for(&theme, 100),
        Some(rgb_to_hex(lucid_at_tone(theme.primary, 95.0)))
    );
    assert_eq!(
        palette_hex_for(&theme, 109),
        Some(rgb_to_hex(lucid_at_tone(theme.primary, 10.0)))
    );
    assert_eq!(
        palette_hex_for(&theme, 200),
        Some(rgb_to_hex(lucid_at_tone(theme.primary, 75.0)))
    );
    assert_eq!(palette_hex_for(&theme, 6), None);
    assert_eq!(palette_hex_for(&theme, 110), None);
    assert_eq!(palette_hex_for(&theme, 232), None);
    for hex in [
        palette_hex_for(&theme, 1),
        palette_hex_for(&theme, 2),
        palette_hex_for(&theme, 204),
        palette_hex_for(&theme, 228),
    ] {
        let hex = hex.expect("scheme/role hex");
        assert!(hex.starts_with('#') && hex.len() == 7, "{hex}");
    }
}

#[test]
fn search_mode_queries_match_launcher_prefixes() {
    assert_eq!(launcher_query_for_search_mode(""), "");
    assert_eq!(launcher_query_for_search_mode("web"), "?");
    assert_eq!(launcher_query_for_search_mode("emoji"), ":");
    assert_eq!(launcher_query_for_search_mode("clipboard"), ">clip");
    assert_eq!(launcher_query_for_search_mode("wallpaper"), ">wallpaper");
    assert_eq!(launcher_query_for_search_mode("command"), ">");
    assert_eq!(launcher_query_for_search_mode("bogus"), "");
    for mode in ["web", "emoji", "clipboard", "wallpaper", "command"] {
        let query = launcher_query_for_search_mode(mode);
        assert_ne!(
            bwliss_shell::launcher::LauncherMode::for_query(query),
            bwliss_shell::launcher::LauncherMode::Apps,
            "{mode} -> {query}"
        );
    }
}

#[test]
fn photo_next_advances_and_wraps() {
    // No override: rotates from the time-based pick.
    let first = next_photo_index(4, 0, 0, None).unwrap();
    assert_eq!(first, 1);
    // With an override it advances from there, wrapping at the end.
    assert_eq!(next_photo_index(4, 0, 0, Some(1)), Some(2));
    assert_eq!(next_photo_index(4, 0, 0, Some(3)), Some(0));
    assert_eq!(next_photo_index(4, 0, 0, Some(9)), Some(2));
    assert_eq!(next_photo_index(0, 0, 0, None), None);
    // Timed rotation (every 15m): step boundary at 900s.
    assert_eq!(next_photo_index(4, 899, 15, None), Some(1));
    assert_eq!(next_photo_index(4, 900, 15, None), Some(2));
}

#[test]
fn todo_toggle_and_later_preserve_order_and_bounds() {
    let items = vec![
        TodoItem {
            text: "a".into(),
            done: false,
        },
        TodoItem {
            text: "b".into(),
            done: true,
        },
        TodoItem {
            text: "c".into(),
            done: false,
        },
    ];
    let toggled = todo_toggled(items.clone(), 1).unwrap();
    assert_eq!(toggled[1].done, false);
    assert_eq!(toggled[0].done, false);
    assert!(todo_toggled(items.clone(), 3).is_none());
    let later = todo_later(items.clone(), 0).unwrap();
    assert_eq!(
        later
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["b", "c", "a"]
    );
    assert!(todo_later(items, 9).is_none());
}

/// Isolated visual proof for the oval clock band/ink fix. Opt-in:
/// `BWLISS_OVAL_PROOF_DIR=/tmp/oval-proof cargo test --bin bwliss-shell oval_proof`
/// writes one PNG per palette/scale case for parent review.
#[test]
fn oval_clock_proof_when_requested() {
    use bwliss_shell::widget_paint::{paint_widget, PaintContext};
    let Some(dir) = std::env::var_os("BWLISS_OVAL_PROOF_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match bwliss_shell::render::Renderer::new_embedded() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("skip oval proof: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");

    let board_json = br#"{
      "boardFull": true, "laidScale": 0.85,
      "instances": [
        {"uid":"w18","type":"clock","variant":"oval","wx":40,"wy":40,"bw":220,"bh":220,"zOrder":128,"opts":{"hourMode":"auto","seconds":true,"showDate":true,"tone":"auto"}}
      ]
    }"#;
    let board = WidgetBoard::parse(board_json).unwrap();
    let data = WidgetData::at(fixture_now());

    let mut dark = fixture_theme();
    dark.primary = [205, 199, 172];
    dark.primary_container = [122, 117, 93];
    dark.surface = [20, 19, 17];
    let mut light = fixture_theme();
    light.primary = [52, 96, 200];
    light.primary_container = [180, 200, 250];
    light.surface = [250, 248, 240];
    light.surface_container = [235, 233, 225];
    light.surface_container_high = [228, 226, 216];
    light.on_surface = [20, 20, 22];
    let mut collapsed = light.clone();
    collapsed.primary = [24, 44, 92];

    let cases: [(&str, &ThemePalette, f32, f32, [f32; 4]); 5] = [
        (
            "oval-dark-220.png",
            &dark,
            220.0,
            220.0,
            [0.10, 0.11, 0.13, 1.0],
        ),
        (
            "oval-light-220.png",
            &light,
            220.0,
            220.0,
            [0.92, 0.91, 0.88, 1.0],
        ),
        (
            "oval-light-collapsed-220.png",
            &collapsed,
            220.0,
            220.0,
            [0.92, 0.91, 0.88, 1.0],
        ),
        (
            "oval-light-small-88.png",
            &light,
            88.0,
            88.0,
            [0.92, 0.91, 0.88, 1.0],
        ),
        (
            "oval-dark-wide-440x180.png",
            &dark,
            440.0,
            180.0,
            [0.10, 0.11, 0.13, 1.0],
        ),
    ];
    for (name, theme, bw, bh, bg) in cases {
        let mut inst = board.instance("w18").unwrap().clone();
        inst.bw = bw;
        inst.bh = bh;
        let ctx = PaintContext::new(theme, &data, 1920.0, 1080.0);
        let list = paint_widget(&inst, &board, &ctx);
        let mut adapter = empty_adapter();
        let widget_scene = adapter.scene_from_draw_lists(&[list], 1920.0, 1080.0, 1.0);
        let mut scene = Scene::new(bg);
        scene.append_transformed(&widget_scene, (0.0, 0.0), 1.0);
        let path = dir.join(name);
        renderer
            .render_to_image(&scene, 560, 320)
            .expect("oval proof render")
            .save_png(&path)
            .expect("oval proof save");
        eprintln!("wrote {}", path.display());
    }
}
