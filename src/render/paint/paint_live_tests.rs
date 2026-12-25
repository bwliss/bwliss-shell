// SPDX-License-Identifier: LicenseRef-Unknown
//! Live-preferences bar geometry tests.

use super::paint_test_support::*;
use super::*;

#[test]
fn full_bar_live_geometry_matches_lucid_formulas() {
    let look = live_full_look();
    assert_eq!(look.bar.style, "full");
    assert_eq!(look.bar.workspaces_style, "dots");
    assert_eq!(look.bar.workspaces_shown, 10);
    assert_eq!(look.bar.clock_style, "stacked");
    assert_eq!(look.bar.media_style, "cover");
    assert_eq!(
        look.bar.system_bar_items,
        "wifi,bluetooth,volume,level,mic,battery"
    );
    assert!(look.bar.joined("start", "workspaces"));
    assert!(look.bar.has_system_item("level"));
    assert_eq!(look.bar_ms(500.0), 759.0);
    assert_eq!(look.bar_ms(300.0), 456.0);
    assert!((look.glass_alpha - 0.235).abs() < 1e-6);

    let metrics = bar_surface_metrics(&look);
    assert_eq!(metrics.strip_height, 31.0);
    assert_eq!(metrics.layer_height, 46.0);
    assert_eq!(metrics.top_margin, 0.0);
    assert_eq!(metrics.exclusive_zone, 31.0);

    let model = live_full_model();
    let layout = full_bar_layout(&model, &look, 0.0, None);
    assert_eq!(layout.height, 31.0);
    assert_eq!(layout.surface_height, 46.0);
    assert_eq!(layout.metrics.compact_height, 31.0);
    assert_eq!(layout.metrics.cell_size, 22.0);
    assert_eq!(layout.metrics.cell_height, 22.0);
    assert_eq!(layout.metrics.horizontal_padding, 3.0);
    assert_eq!(layout.metrics.lit_grow, 11.0);

    let start = layout.start.unwrap();
    assert_eq!((start.x, start.w, start.h), (7.0, 31.0, 31.0));
    let ws = layout.workspaces.unwrap();
    assert_eq!(ws.x, 45.0);
    assert_eq!(ws.w, 10.0 * 22.0 + 3.0 * 2.0);
    assert_eq!(layout.slots.len(), 10);
    assert_eq!(layout.slots[0].slot.x, 48.0);
    assert_eq!(layout.slots[0].slot.y, 4.5);
    assert!((layout.slots[0].mark_size - 22.0 / 3.0).abs() < 1e-4);
    assert!((layout.slots[1].mark_size - 5.5).abs() < 1e-4);
    assert!((layout.slots[4].mark_size - 22.0 * 2.0 / 3.0).abs() < 1e-4);
    assert_eq!(layout.slots[4].slot.x, 136.0);

    let media = layout.media.unwrap();
    assert_eq!(media.x, ws.right() + 7.0);
    assert_eq!(
        media.w,
        full_media_spec(&look, model.media.as_ref().unwrap()).module_w
    );
    let clock = layout.clock.expect("clock missing");
    assert!(
        (clock.cx() - 960.0).abs() <= 2.0,
        "clock centered: {clock:?}"
    );
    assert!(clock.x > media.right() + layout.zone_gap - 1.0);
    let notifications = layout.notifications.unwrap();
    assert_eq!(notifications.x, 1733.0);
    assert_eq!(notifications.w, 30.0);
    let system = layout.system.unwrap();
    assert_eq!(system.x, 1770.0);
    assert!((system.w - 143.0).abs() <= 1.0, "system width {}", system.w);
    assert!((system.right() - (1920.0 - 7.0)).abs() <= 1.0);

    let kinds: Vec<&SystemPartKind> = layout.system_parts.iter().map(|part| &part.kind).collect();
    assert!(matches!(kinds[0], SystemPartKind::KeyboardLayout));
    assert!(matches!(kinds[1], SystemPartKind::Wifi { .. }));
    assert!(matches!(kinds[2], SystemPartKind::Volume { .. }));
    assert!(matches!(kinds[3], SystemPartKind::Mic));
    assert!(matches!(
        kinds[4],
        SystemPartKind::Battery { percent: 98, .. }
    ));
    assert_eq!(
        kinds.len(),
        5,
        "bluetooth off and volume muted hide bt/level"
    );

    // Surface metrics preserve the shipped island fallback.
    let island = LookConfig::default();
    let island_metrics = bar_surface_metrics(&island);
    assert_eq!(island_metrics.strip_height, 35.0);
    assert_eq!(island_metrics.layer_height, 35.0);
    assert_eq!(island_metrics.top_margin, 22.0);
}

#[test]
fn island_geometry_joins_dividers_radii_and_outline_follow_live_settings() {
    let look = live_look_with_style("island");
    let metrics = bar_surface_metrics(&look);
    assert_eq!(metrics.strip_height, 31.0, "dp(36) at uiScale .85");
    assert_eq!(metrics.layer_height, 31.0);
    assert_eq!(metrics.top_margin, 5.0, "dp(barTopMargin 6)");
    assert_eq!(metrics.exclusive_zone, 31.0);

    let model = island_model();
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let start = layout.start.unwrap();
    let window = layout.window.expect("window module missing");
    let ws = layout.workspaces.unwrap();
    let media = layout.media.unwrap();
    let tray = layout.tray.unwrap();
    assert_eq!((start.x, start.w, start.h), (7.0, 31.0, 31.0));
    assert_eq!(window.x, start.right() + 7.0, "spacing dp(8)");
    assert!(
        (ws.x - (window.right() + 7.0)).abs() <= 1.0,
        "window parts start+workspaces: {ws:?} vs {window:?}"
    );
    assert!(
        (media.x - ws.right()).abs() <= 1.0,
        "workspaces+media joined flush: {media:?} vs {ws:?}"
    );
    assert!(
        (tray.x - media.right()).abs() <= 1.0,
        "media+tray joined flush"
    );

    let by_key = |key: FullModuleKey| {
        layout
            .placements
            .iter()
            .find(|placement| placement.key == key)
            .unwrap()
    };
    assert!(!by_key(FullModuleKey::Start).join_right);
    assert!(by_key(FullModuleKey::Media).join_left && by_key(FullModuleKey::Media).join_right);
    assert!(by_key(FullModuleKey::Tray).join_left);
    assert_eq!(module_radii(by_key(FullModuleKey::Media), &look), [0.0; 4]);
    assert_eq!(
        module_radii(by_key(FullModuleKey::Start), &look),
        [16.0; 4],
        "barPillRadius for the live settings"
    );

    // Hover growth is capped at half the spacing and never grows a
    // joined module; its hit rect follows the painted growth.
    assert_eq!(bar_hover_grow_px(&look), 1.0);
    let start_hit = placement_hit_rect(by_key(FullModuleKey::Start), &look);
    assert_eq!((start_hit.x, start_hit.w), (6.0, 33.0));
    assert_eq!(
        placement_hit_rect(by_key(FullModuleKey::Media), &look).w,
        media.w
    );

    let theme = ThemePalette::default();
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);
    // No full strip: the first painted rect is the start pill, outlined
    // with the configured custom outline.
    let start_pill = &scene.rects[0];
    assert_eq!((start_pill.x, start_pill.w), (start.x, start.w));
    assert_eq!(start_pill.fill, palette.container);
    assert_eq!(start_pill.border, Some((0.5, rgba([255, 255, 255], 0.15))));
    // Seam dividers where joined modules meet.
    for seam_x in [media.x, tray.x] {
        assert!(
            scene.rects.iter().any(|rect| {
                (rect.x - seam_x).abs() < 1e-4
                    && rect.w >= 1.0
                    && (rect.h - 13.0).abs() < 1e-4
                    && rect.fill == with_alpha(palette.on_surface, 0.14)
            }),
            "divider missing at {seam_x}"
        );
    }
}

#[test]
fn notch_flares_edge_meets_and_bridges_follow_live_settings() {
    let json = String::from_utf8_lossy(LIVE_FULL_PREFS).replace(
        "\"barStyle\": \"full\"",
        "\"barStyle\": \"notch\", \"barNotchEdge\": true, \"barNotchFlare\": 14",
    );
    let look = LookConfig::from_json(json.as_bytes(), Some(LIVE_BLUR));
    let metrics = bar_surface_metrics(&look);
    assert_eq!(metrics.strip_height, 31.0);
    assert_eq!(metrics.layer_height, 43.0, "strip + dp(notchFlare 14)");
    assert_eq!(metrics.top_margin, 0.0, "notches sit flush");

    let model = island_model();
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let window = layout.window.unwrap();
    let media = layout.media.unwrap();
    let system = layout.system.unwrap();

    let start_p = layout
        .placements
        .iter()
        .find(|placement| placement.key == FullModuleKey::Start)
        .unwrap();
    let system_p = layout
        .placements
        .iter()
        .find(|placement| placement.key == FullModuleKey::System)
        .unwrap();
    assert!(start_p.meet_left && system_p.meet_right);
    assert_eq!(
        module_radii(start_p, &look),
        [0.0, 0.0, 16.0, 0.0],
        "flush top, squared bottom-left at the screen edge"
    );
    assert_eq!(module_radii(system_p, &look), [0.0, 0.0, 0.0, 16.0]);

    assert!(layout.edge_bridges.iter().any(|bridge| {
        bridge.owner == FullModuleKey::Start
            && (bridge.rect.x, bridge.rect.w, bridge.rect.h) == (0.0, 7.0, 31.0)
    }));
    assert!(layout.edge_bridges.iter().any(|bridge| {
        bridge.owner == FullModuleKey::System
            && (bridge.rect.x - 1913.0).abs() <= 1.0
            && (bridge.rect.w - 7.0).abs() <= 1.0
    }));
    assert!(layout.edge_fillets.iter().any(|fillet| {
        fillet.owner == FullModuleKey::Start
            && (fillet.x, fillet.y, fillet.size, fillet.mirrored) == (0.0, 31.0, 12.0, true)
    }));
    assert!(layout.edge_fillets.iter().any(|fillet| {
        fillet.owner == FullModuleKey::System
            && (fillet.x, fillet.y, fillet.size, fillet.mirrored) == (1908.0, 31.0, 12.0, false)
    }));

    // The window's left flare reaches halfway across the 7px gap to the
    // start pill; joined neighbours get no flare at all.
    assert!(layout.notch_flares.iter().any(|flare| {
        flare.owner == FullModuleKey::Window
            && !flare.mirrored
            && (flare.x - (window.x - 3.0)).abs() < 1e-4
            && flare.size == 3.0
            && flare.depth == 3.0
    }));
    assert!(
        layout
            .notch_flares
            .iter()
            .all(|flare| flare.owner != FullModuleKey::Media),
        "joined media has no room for a flare"
    );
    assert!((system.right() - 1913.0).abs() <= 1.0);
    assert!((media.x - layout.workspaces.unwrap().right()).abs() <= 1.0);

    let theme = ThemePalette::default();
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);
    assert!(scene
        .rects
        .iter()
        .any(
            |rect| (rect.x, rect.y, rect.w, rect.h) == (0.0, 0.0, 7.0, 31.0)
                && rect.fill == palette.container
        ));
    assert!(scene.shapes.iter().any(|shape| {
        (shape.x, shape.y, shape.w, shape.h) == (0.0, 31.0, 12.0, 12.0)
            && shape.fill == palette.container
    }));
    assert!(scene
        .shapes
        .iter()
        .any(|shape| { (shape.x, shape.y, shape.w, shape.h) == (1908.0, 31.0, 12.0, 12.0) }));
}

#[test]
fn workspace_slot_count_honours_shown_but_keeps_meaningful_workspaces() {
    let mut look = live_full_look();
    look.bar.workspaces_shown = 6;
    let bar = |list: &[(u32, bool, bool)]| WorkspaceBar {
        workspaces: list
            .iter()
            .map(|&(id, focused, occupied)| BarWorkspace {
                id,
                focused,
                occupied,
            })
            .collect(),
        hidden: 0,
    };
    // Kit defines ten tags; only 1..=3 are occupied/focused, so the
    // configured count of 6 wins over the empty trailing tags.
    let ten: Vec<(u32, bool, bool)> = (1..=10).map(|id| (id, id == 2, id <= 3)).collect();
    assert_eq!(full_workspace_slot_count(&bar(&ten), &look), 6);
    // A focused workspace past the configured count stays visible.
    let focused_nine: Vec<(u32, bool, bool)> = (1..=10).map(|id| (id, id == 9, id <= 3)).collect();
    assert_eq!(full_workspace_slot_count(&bar(&focused_nine), &look), 9);
    // An occupied workspace past the count likewise.
    let occupied_eight: Vec<(u32, bool, bool)> = (1..=10)
        .map(|id| (id, id == 2, id <= 3 || id == 8))
        .collect();
    assert_eq!(full_workspace_slot_count(&bar(&occupied_eight), &look), 8);
    // A larger configured count still wins outright.
    look.bar.workspaces_shown = 10;
    assert_eq!(full_workspace_slot_count(&bar(&ten), &look), 10);
}

#[test]
fn rearranged_modules_land_in_their_zones_in_every_style() {
    let prefs = br##"{
        "barLayout": "{\"left\":[\"clock\"],\"center\":[\"system\",\"notifications\"],\"right\":[\"start\",\"workspaces\",\"media\",\"tray\",\"window\",\"apps\",\"privacy\",\"power\"]}",
        "showStart": true, "showWorkspaces": true, "showMedia": true,
        "showTray": true, "showClock": true, "showNotifications": true,
        "showSystem": true, "showPrivacy": true, "showPower": true,
        "showWindow": true, "showApps": true, "workspacesShown": 4
    }"##;
    let mut model = sample_bar(1920.0, false);
    model.clock = Some(BarClock {
        hour: "9".to_owned(),
        minute: "41".to_owned(),
        ..BarClock::default()
    });
    model.media = Some(sample_media());
    model.tray = vec![BarTrayItem {
        key: "tray-0".to_owned(),
        title: "Tray".to_owned(),
        detail: String::new(),
        asset: None,
        attention: false,
        has_menu: false,
        menu_open: false,
    }];
    model.active_window = Some("Firefox".to_owned());
    model.privacy_active = true;
    for style in ["full", "island", "notch"] {
        let json = format!(
            "{{\"barStyle\":\"{style}\",{}",
            std::str::from_utf8(prefs).unwrap().trim_start_matches('{')
        );
        let look = LookConfig::from_json(json.as_bytes(), None);
        let layout = full_bar_layout(&model, &look, 0.0, None);
        for (rect, name) in [
            (layout.clock, "clock"),
            (layout.system, "system"),
            (layout.start, "start"),
            (layout.workspaces, "workspaces"),
            (layout.media, "media"),
            (layout.tray, "tray"),
            (layout.notifications, "notifications"),
            (layout.window, "window"),
            (layout.apps, "apps"),
            (layout.privacy, "privacy"),
            (layout.power, "power"),
        ] {
            assert!(rect.is_some(), "{style} lost the {name} module");
        }
        assert_eq!(layout.clock.unwrap().x, layout.side_margin);
        assert!(layout.system.unwrap().x > layout.clock.unwrap().right());
        assert!(layout.start.unwrap().x > layout.system.unwrap().right());
        let zone_of = |key: FullModuleKey| {
            layout
                .placements
                .iter()
                .find(|placement| placement.key == key)
                .map(|placement| placement.zone)
                .unwrap()
        };
        assert_eq!(zone_of(FullModuleKey::Clock), BarZone::Left);
        assert_eq!(zone_of(FullModuleKey::System), BarZone::Center);
        assert_eq!(zone_of(FullModuleKey::Start), BarZone::Right);

        let hit = |rect: Rect| bar_hit_with_look(&model, rect.cx(), rect.cy(), &look);
        assert_eq!(hit(layout.clock.unwrap()), Some(BarHit::Clock), "{style}");
        assert_eq!(
            hit(layout.start.unwrap()),
            Some(BarHit::Launcher),
            "{style}"
        );
        assert_eq!(hit(layout.media.unwrap()), Some(BarHit::Media), "{style}");
        assert_eq!(hit(layout.window.unwrap()), Some(BarHit::Window), "{style}");
        assert_eq!(hit(layout.apps.unwrap()), Some(BarHit::Apps), "{style}");
        assert_eq!(
            hit(layout.privacy.unwrap()),
            Some(BarHit::Privacy),
            "{style}"
        );
        assert_eq!(hit(layout.power.unwrap()), Some(BarHit::Power), "{style}");
        assert_eq!(
            hit(layout.notifications.unwrap()),
            Some(BarHit::Notifications),
            "{style}"
        );
        let slot = layout.slots.first().unwrap();
        assert_eq!(
            bar_hit_with_look(&model, slot.hit.cx(), slot.hit.cy(), &look),
            Some(BarHit::Workspace(slot.id)),
            "{style}"
        );
        let tray_slot = layout.tray_slots.first().unwrap();
        assert_eq!(
            bar_hit_with_look(&model, tray_slot.cx(), tray_slot.cy(), &look),
            Some(BarHit::Tray(0)),
            "{style}"
        );
    }
}

#[test]
fn bottom_bar_scene_mirrors_the_strip_to_the_surface_bottom() {
    let mut look = live_look_with_style("island");
    look.bar.position = "bottom".to_owned();
    let model = island_model();
    let theme = ThemePalette::default();
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);
    let metrics = bar_surface_metrics(&look);
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let start = layout.start.unwrap();
    let pill = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - start.x).abs() < 1e-4
                && (rect.w - start.w).abs() < 1e-4
                && (rect.h - start.h).abs() < 1e-4
        })
        .expect("start pill missing");
    assert!(
        (pill.y - (metrics.layer_height - start.h)).abs() < 1e-4,
        "mirrored pill y {} should sit at the surface bottom",
        pill.y
    );
    // Text stays upright under the mirror (times still paint).
    assert!(scene.texts.iter().any(|text| text.text == "3"));
}

#[test]
fn bar_surface_metrics_follow_style_auto_hide_and_enabled() {
    let island = LookConfig::default();
    let metrics = bar_surface_metrics(&island);
    assert_eq!(
        (
            metrics.strip_height,
            metrics.layer_height,
            metrics.top_margin
        ),
        (35.0, 35.0, 22.0),
        "the compact toggle no longer overrides barHeight"
    );
    assert_eq!(metrics.exclusive_zone, 35.0);

    let auto_hide = LookConfig::from_json(br#"{"barAutoHide":true}"#, None);
    assert_eq!(bar_surface_metrics(&auto_hide).exclusive_zone, 0.0);

    let disabled = LookConfig::from_json(br#"{"barEnabled":false}"#, None);
    assert_eq!(bar_surface_metrics(&disabled).exclusive_zone, 0.0);

    let none_on = LookConfig::from_json(
        br#"{"showWorkspaces":false,"showMedia":false,"showTray":false,
            "showClock":false,"showNotifications":false,"showSystem":false,
            "showPrivacy":false,"showPower":false,"showWindow":false,
            "showStart":false,"showApps":false}"#,
        None,
    );
    assert_eq!(bar_surface_metrics(&none_on).exclusive_zone, 0.0);

    // A disabled bar paints nothing and answers no pointer.
    let mut model = sample_bar(1280.0, false);
    model.hover = Some(BarHit::Clock);
    assert_eq!(bar_hit_with_look(&model, 640.0, 17.0, &disabled), None);
    let scene = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap(&model),
        &disabled,
    );
    assert!(scene.rects.is_empty() && scene.texts.is_empty());
}

#[test]
fn full_bar_scene_paints_strip_runs_shapes_media_clock_and_system() {
    let look = live_full_look();
    let model = live_full_model();
    let anim = BarAnim::snap_with_look(&model, &look);
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container": "#242525",
        "surface_container_high": "#2e2f30",
        "surface_container_highest": "#3a3a3b",
        "on_surface": "#f6f4f5",
        "on_surface_variant": "#c7c6c7",
        "primary": "#bbc8d2",
        "primary_container": "#6a767f",
        "on_primary": "#16222a",
        "error": "#ffb4ab",
    }));
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);

    // Full-width glass strip at the very top (y=0..31), alpha .235.
    let strip = &scene.rects[0];
    assert_eq!(
        (strip.x, strip.y, strip.w, strip.h),
        (0.0, 0.0, 1920.0, 31.0)
    );
    assert_eq!(strip.fill, palette.container);
    assert!((strip.fill[3] - 0.235).abs() < 1e-6);

    // Flares hang 15px below the strip at the screen corners.
    let flare_items: Vec<_> = scene
        .shapes
        .iter()
        .filter(|s| {
            (s.y - 31.0).abs() < 1e-4 && (s.w - 15.0).abs() < 1e-4 && s.fill == palette.container
        })
        .collect();
    assert_eq!(flare_items.len(), 2);
    assert!(flare_items.iter().any(|s| s.x.abs() < 1e-4));
    assert!(flare_items.iter().any(|s| (s.x - 1905.0).abs() < 1e-4));
    assert!(flare_items.iter().all(|s| s.fill == palette.container));

    // Occupied runs: slot 1 alone, slots 3-4 joined as one capsule.
    let run_color = palette.with_blur(palette.container_highest);
    let runs: Vec<_> = scene.rects.iter().filter(|r| r.fill == run_color).collect();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().any(|r| (r.x - 48.0).abs() < 1e-4
        && (r.w - 22.0).abs() < 1e-4
        && (r.radii[0] - 11.0).abs() < 1e-4));
    assert!(runs.iter().any(|r| (r.x - 92.0).abs() < 1e-4
        && (r.w - 44.0).abs() < 1e-4
        && (r.radii[0] - 11.0).abs() < 1e-4));

    // Accent pill on focused slot 5.
    let pill = scene
        .rects
        .iter()
        .find(|r| {
            r.fill == palette.primary && (r.w - 22.0).abs() < 1e-4 && (r.h - 22.0).abs() < 1e-4
        })
        .expect("active pill missing");
    assert!((pill.x - 136.0).abs() < 0.5 && (pill.y - 4.5).abs() < 0.5);
    let fg = palette.fg_on_fill;
    assert_eq!(
        [
            (fg[0] * 255.0).round() as u8,
            (fg[1] * 255.0).round() as u8,
            (fg[2] * 255.0).round() as u8,
        ],
        [36, 50, 61],
        "Lucid containerFill primary_container tone 20 (#24323d)"
    );

    // Marks use the Material shape renderer: occupied square, focused
    // shape in fgOnFill, empty circle with half-alpha subtext.
    let mark_shapes: Vec<_> = scene
        .shapes
        .iter()
        .filter(|s| s.y > 5.0 && s.y < 27.0 && s.w > 5.0 && s.w < 16.0)
        .collect();
    assert_eq!(mark_shapes.len(), 10);
    assert!(mark_shapes
        .iter()
        .any(|s| s.fill == palette.fg_on_fill && (s.w - 22.0 * 2.0 / 3.0).abs() < 1e-3));
    assert!(mark_shapes
        .iter()
        .any(|s| s.fill == palette.on_surface && (s.w - 22.0 / 3.0).abs() < 1e-3));
    assert!(mark_shapes
        .iter()
        .any(|s| s.fill == with_alpha(palette.on_surface_variant, 0.5)));

    // Media cover fallback tile + title + accent play button (paused → play_arrow).
    assert!(scene.rects.iter().any(|r| (r.x - 286.0).abs() < 0.5
        && (r.w - 18.0).abs() < 0.1
        && (r.h - 18.0).abs() < 0.1));
    let button = scene
        .rects
        .iter()
        .find(|r| r.fill == palette.primary && (r.w - 25.0).abs() < 0.1 && (r.h - 19.0).abs() < 0.1)
        .expect("media play button missing");
    let media_rect = full_bar_layout(&model, &look, 0.0, None)
        .media
        .expect("media module missing");
    let media_spec = full_media_spec(&look, model.media.as_ref().unwrap());
    let expected_button_x = media_rect.cx() - media_spec.row_w * 0.5
        + media_spec.icon_size
        + media_spec.spacing
        + media_spec.title_w
        + media_spec.spacing;
    assert!(
        (button.x - expected_button_x).abs() < 1.0,
        "play button at {} expected {}",
        button.x,
        expected_button_x
    );
    assert!(scene.texts.iter().any(|t| t.family == FontFamily::Display
        && t.text == "yes, and?"
        && t.weight == BAR_MEDIA_TITLE_WEIGHT
        && t.color == palette.on_surface));
    assert!(scene.texts.iter().any(|t| t.family == FontFamily::Icons
        && t.text == "play_arrow"
        && t.color == palette.fg_on_fill));
    assert!(scene.texts.iter().any(|t| t.family == FontFamily::Icons
        && t.text == "music_note"
        && t.color == palette.primary));

    // Stacked clock: 3:09 PM, numeric date, weather icon + 10°.
    // Figures use the rounded display face at extra-bold weight with
    // tabular numerals, never the mono family.
    let hour = scene
        .texts
        .iter()
        .find(|t| t.text == "3" && t.family == FontFamily::Display)
        .unwrap();
    assert!(
        hour.tabular && hour.weight == BAR_ROUNDED_TEXT_WEIGHT,
        "hour is tabular extra-bold display text"
    );
    let colon = scene
        .texts
        .iter()
        .find(|t| t.text == ":" && t.family == FontFamily::Display)
        .unwrap();
    assert_eq!(colon.weight, BAR_ROUNDED_TEXT_WEIGHT);
    assert!(
        (colon.color[3] - 0.35).abs() < 1e-4,
        "odd second dims colon"
    );
    assert!(scene.texts.iter().any(|t| t.text == "09"
        && t.family == FontFamily::Display
        && t.tabular
        && t.weight == BAR_ROUNDED_TEXT_WEIGHT));
    assert!(scene.texts.iter().any(|t| t.text == "PM"
        && t.family == FontFamily::Display
        && t.weight == 700
        && (t.color[3] - 0.7).abs() < 1e-4));
    assert!(
        !scene.texts.iter().any(|t| t.family == FontFamily::Mono
            && matches!(t.text.as_str(), "3" | ":" | "09" | "PM" | "12/18/26")),
        "bar clock must not fall back to the mono family"
    );
    let date = scene.texts.iter().find(|t| t.text == "12/18/26").unwrap();
    assert_eq!(date.color, palette.primary);
    assert_eq!(date.weight, 700);
    assert_eq!(date.family, FontFamily::Display);
    // Stacked centres follow Lucid's Column spacing (-barDp(2)) over
    // the two line boxes, not fixed pixel offsets.
    let hour_center = hour.y + crate::render::line_height(hour.size) * 0.5;
    let date_center = date.y + crate::render::line_height(date.size) * 0.5;
    let expected_gap =
        (crate::render::line_height(hour.size) + crate::render::line_height(date.size)) * 0.5
            - look.bar_dp(2.0);
    assert!(
        (date_center - hour_center - expected_gap).abs() < 0.1,
        "stacked line gap {} vs expected {expected_gap}",
        date_center - hour_center
    );
    // Weather is Lucid's filled two-tone symbol, not a glyph: the parts
    // rasterize into one premultiplied image (per-part tessellation seams
    // at bar sizes) drawn at round(barDp(20) * 1.18 * 1.1).
    let drawn = js_round(look.bar_dp(20.0) * 1.18 * 1.1);
    let weather_images = scene
        .images
        .iter()
        .filter(|image| image.w == drawn && image.h == drawn)
        .count();
    assert_eq!(weather_images, 1, "clear_day raster image count");
    assert_eq!(
        scene
            .shapes
            .iter()
            .filter(|s| s.w == drawn && s.h == drawn)
            .count(),
        0,
        "weather parts must not paint as separate shapes"
    );
    assert!(!scene
        .texts
        .iter()
        .any(|t| t.family == FontFamily::Icons && t.text == "wb_sunny"));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "10°" && t.color == palette.on_surface));
    assert!(hour.x > 900.0 && hour.x < 990.0);
    assert_eq!(scene.compact_marks.len(), 1);
    assert_eq!(scene.compact_marks[0].tint, palette.primary_rgb);
    assert!((scene.compact_marks[0].height - 18.0).abs() < 1e-3);

    // Right cluster: bell, US, accent wifi, muted red volume, mic, 98 pill.
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "notifications" && t.color == palette.on_surface));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "US" && t.color == palette.on_surface));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "signal_wifi_4_bar" && t.color == palette.primary));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "volume_off" && t.color == palette.error));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "mic" && t.color == palette.on_surface_variant));
    assert!(!scene
        .texts
        .iter()
        .any(|t| t.text == "bluetooth" || t.text == "bluetooth_connected"));
    let battery_text = scene.texts.iter().find(|t| t.text == "98").unwrap();
    // At >=50% the accent fill owns the pill, so the readout uses the
    // on-fill ink instead of the container tone.
    assert_eq!(battery_text.color, palette.fg_on_fill);
    assert_eq!(battery_text.family, FontFamily::Display);
    assert_eq!(battery_text.weight, BAR_ROUNDED_TEXT_WEIGHT);
    assert_eq!(battery_text.anchor, TextAnchor::Center);
    assert!(!scene.texts.iter().any(|t| t.text.contains("Configure")));

    // Outline: .5px #fff at 0.15 as one perimeter shape over the whole
    // surface (strip + flares) — no flat outline rects and no separately
    // bordered flares doubling the seams where they met the strip.
    let corner = look.full_corner_px();
    let lw = look.bar.outline_width;
    let outlines: Vec<_> = scene
        .shapes
        .iter()
        .filter(|s| s.border == Some((lw, [1.0, 1.0, 1.0, 0.15])))
        .collect();
    assert_eq!(outlines.len(), 1, "full bar outline must be one shape");
    let outline = outlines[0];
    assert_eq!(
        (outline.x, outline.y, outline.w, outline.h),
        (0.0, 0.0, 1920.0, strip.h + corner)
    );
    assert_eq!(outline.fill, [0.0; 4]);
    assert!(
        !scene.rects.iter().any(|r| r.fill == [1.0, 1.0, 1.0, 0.15]),
        "flat outline rects must not duplicate the perimeter stroke"
    );
    assert!(
        !scene
            .rects
            .iter()
            .any(|r| r.border.is_some() && (r.w - 1920.0).abs() < 1e-4),
        "flare outline must not draw a square around the surface"
    );
}

#[test]
fn full_bar_outline_is_one_inset_perimeter_across_scales_and_colours() {
    // (line width, opacity, mode, custom colour, full-corner pref)
    let variants = [
        (0.5_f32, 0.15_f32, "custom", "#ffffff", 18.0_f32),
        (2.5, 0.6, "primary", "#ffffff", 24.0),
        (1.0, 0.4, "custom", "#ff0000", 8.0),
    ];
    for (lw, opacity, mode, custom, corner_pref) in variants {
        let mut look = live_full_look();
        look.bar.outline_width = lw;
        look.bar.outline_opacity = opacity;
        look.bar.outline_mode = mode.to_owned();
        look.bar.outline_color = custom.to_owned();
        look.bar.full_corner = corner_pref;
        let corner = look.full_corner_px();
        assert!(corner > 2.0 * lw, "variant corner {corner} vs lw {lw}");
        let height = bar_surface_metrics(&look).strip_height;
        let model = live_full_model();
        let anim = BarAnim::snap_with_look(&model, &look);
        let theme = ThemePalette::default();
        let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
        let expected = bar_outline_color(&palette, &look);
        let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);

        let outlines: Vec<_> = scene.shapes.iter().filter(|s| s.border.is_some()).collect();
        assert_eq!(
            outlines.len(),
            1,
            "one outline shape (lw {lw}, mode {mode})"
        );
        let outline = outlines[0];
        assert_eq!(outline.border, Some((lw, expected)));
        assert_eq!(
            (outline.x, outline.y, outline.w, outline.h),
            (0.0, 0.0, 1920.0, height + corner)
        );
        assert_eq!(outline.fill, [0.0; 4]);
        assert!(
            !scene.rects.iter().any(|r| r.fill == expected),
            "no flat outline rects duplicate the stroke (lw {lw})"
        );

        let glint::render::ShapeSource::Outline(geometry) = &outline.source else {
            panic!("outline must be a custom perimeter, not a material shape");
        };
        // Top, right edge, right arc, bottom, left arc, left edge: the
        // closed perimeter, with no extra flare-top seam segments.
        assert_eq!(geometry.cubics.len(), 6);
        let scale = |p: [f32; 2]| [p[0] * 1920.0, p[1] * (height + corner)];
        let anchors: Vec<[f32; 2]> = geometry.cubics.iter().map(|c| scale(c.anchor1())).collect();
        let half = lw * 0.5;
        let drop = (2.0 * corner * lw).sqrt();
        let expected_anchors = [
            [1920.0 - half, half],
            [1920.0 - half, height + corner - drop],
            [1920.0 - corner, height - half],
            [corner, height - half],
            [half, height + corner - drop],
            [half, half],
        ];
        for (got, want) in anchors.iter().zip(expected_anchors) {
            assert!(
                (got[0] - want[0]).abs() < 0.01 && (got[1] - want[1]).abs() < 0.01,
                "perimeter anchor {got:?} != {want:?} (lw {lw}, corner {corner})"
            );
        }
        // Screen edges continue below the strip into the flares, joined
        // to the arcs at the meet points (no outline past them).
        assert!(expected_anchors[1][1] > height && expected_anchors[4][1] > height);
        // No horizontal seam at the strip/flare boundary (y == height)
        // and no straight segment outside the inset perimeter.
        for cubic in &geometry.cubics {
            let a = scale(cubic.anchor0());
            let b = scale(cubic.anchor1());
            if (a[1] - b[1]).abs() < 1e-4 {
                assert!(
                    (a[1] - half).abs() < 0.01 || (a[1] - (height - half)).abs() < 0.01,
                    "horizontal outline segment off the inset edges at y={}",
                    a[1]
                );
            }
            if (a[0] - b[0]).abs() < 1e-4 {
                assert!(
                    (a[0] - half).abs() < 0.01 || (a[0] - (1920.0 - half)).abs() < 0.01,
                    "vertical outline segment off the screen edges at x={}",
                    a[0]
                );
            }
        }
        // The flattened stroke path stays inside the surface.
        for p in geometry.flatten(0.01) {
            let [x, y] = scale(p);
            assert!(
                x >= half - 0.01 && x <= 1920.0 - half + 0.01,
                "x {x} outside inset"
            );
            assert!(
                y >= half - 0.01 && y <= height + corner - drop + 0.01,
                "y {y} outside inset"
            );
        }
    }
}

#[test]
fn full_bar_outline_fallbacks_and_other_styles_stay_single() {
    let model = live_full_model();
    let theme = ThemePalette::default();

    // No flares: the square strip outline remains one bordered rect.
    let mut look = live_full_look();
    look.bar.full_corner = 0.0;
    let lw = look.bar.outline_width;
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);
    assert!(!scene.shapes.iter().any(|s| s.border.is_some()));
    assert!(scene
        .rects
        .iter()
        .any(|r| { r.border == Some((lw, [1.0, 1.0, 1.0, 0.15])) && (r.w - 1920.0).abs() < 1e-4 }));

    // Bottom position mirrors the same single perimeter shape.
    let mut look = live_full_look();
    look.bar.position = "bottom".to_owned();
    let corner = look.full_corner_px();
    let height = bar_surface_metrics(&look).strip_height;
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &theme, &anim, &look);
    let outlines: Vec<_> = scene.shapes.iter().filter(|s| s.border.is_some()).collect();
    assert_eq!(outlines.len(), 1);
    assert_eq!(
        (outlines[0].x, outlines[0].y, outlines[0].w, outlines[0].h),
        (0.0, 0.0, 1920.0, height + corner)
    );

    // Island/notch keep per-pill rect outlines and gain no full-surface
    // perimeter shape.
    for style in ["island", "notch"] {
        let look = live_look_with_style(style);
        let island = island_model();
        let anim = BarAnim::snap_with_look(&island, &look);
        let scene = bar_scene_animated_with_look(&island, &theme, &anim, &look);
        assert!(
            !scene
                .shapes
                .iter()
                .any(|s| s.border.is_some() && s.w > 1000.0),
            "{style} must not paint a full-width outline shape"
        );
        // Notch style paints the bar's own notched outline pill; island keeps
        // per-pill outlines. Both must keep at least one bordered pill.
        let bordered = scene.rects.iter().filter(|r| r.border.is_some()).count();
        assert!(bordered >= 1, "{style} pills keep their own outlines");
    }
}

#[test]
fn full_bar_hits_cover_modules_workspace_cells_and_keyboard_layout() {
    let look = live_full_look();
    let mut model = live_full_model();
    let layout = full_bar_layout(&model, &look, 0.0, None);
    assert_eq!(
        bar_hit_with_look(&model, layout.start.unwrap().cx(), 15.0, &look),
        Some(BarHit::Launcher)
    );
    let slot5 = layout.slots[4];
    assert_eq!(
        bar_hit_with_look(&model, slot5.slot.cx(), 15.0, &look),
        Some(BarHit::Workspace(5))
    );
    let ws = layout.workspaces.unwrap();
    assert_eq!(
        bar_hit_with_look(&model, ws.x + 1.0, 15.0, &look),
        Some(BarHit::Workspaces)
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.media.unwrap().cx(), 15.0, &look),
        Some(BarHit::Media)
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.clock.unwrap().cx(), 15.0, &look),
        Some(BarHit::Clock)
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.notifications.unwrap().cx(), 15.0, &look),
        Some(BarHit::Notifications)
    );
    let kb = layout
        .system_parts
        .iter()
        .find(|p| matches!(p.kind, SystemPartKind::KeyboardLayout))
        .unwrap();
    assert_eq!(
        bar_hit_with_look(&model, kb.group.cx(), kb.group.cy(), &look),
        Some(BarHit::KeyboardLayout)
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.system.unwrap().right() - 4.0, 15.0, &look),
        Some(BarHit::System)
    );
    // Hovering the workspaces row grows the hovered slot by lit_grow and
    // shifts media by the same amount; hit testing follows.
    model.hover = Some(BarHit::Workspace(7));
    let hovered = full_bar_layout(&model, &look, 1.0, Some(6));
    assert!((hovered.slots[6].slot.w - 33.0).abs() < 1e-3);
    assert_eq!(hovered.workspaces.unwrap().w, 237.0);
    assert_eq!(hovered.media.unwrap().x, ws.right() + 7.0 + 11.0);
    assert_eq!(
        bar_hit_with_look(&model, hovered.slots[6].slot.cx(), 15.0, &look),
        Some(BarHit::Workspace(7))
    );
    let input = bar_input_rects_with_look(&model, &look);
    assert_eq!(input.len(), 6);
}

#[test]
fn full_workspaces_hover_shows_numbers_and_lit_slot_slides() {
    let look = live_full_look();
    let mut model = live_full_model();
    let mut motion = BarMotion::new();

    // Rest: shapes, no numbers.
    motion.sync_with_look(&model.workspaces, None, None, &look);
    assert!(!motion.is_animating());
    let rest = motion.snapshot();
    assert_eq!(rest.row_hover, 0.0);
    assert_eq!(rest.lit_slot, Some(4));
    assert!(rest.pill.is_some());

    // Hover slot 7: numbers reveal, slot 7 grows, pill glides there.
    model.hover = Some(BarHit::Workspace(7));
    motion.sync_with_look(&model.workspaces, model.hover, None, &look);
    assert!(motion.is_animating());
    assert_eq!(motion.snapshot().grow_slot, Some(6));
    for _ in 0..240 {
        if !motion.is_animating() {
            break;
        }
        motion.sync_with_look(&model.workspaces, model.hover, None, &look);
        motion.advance(1.0 / 120.0);
    }
    let hovered = motion.snapshot();
    assert!((hovered.row_hover - 1.0).abs() < 1e-4);
    assert_eq!(hovered.grow_slot, Some(6));
    assert_eq!(hovered.lit_slot, Some(6));
    assert!(
        (hovered.pill.unwrap().x - 132.0).abs() < 0.5,
        "dots-row relative pill {:?}",
        hovered.pill
    );
    assert!(
        (hovered.pill.unwrap().w - 33.0).abs() < 0.5,
        "pill {:?}",
        hovered.pill
    );
    let theme = ThemePalette::default();
    let scene = bar_scene_animated_with_look(&model, &theme, &hovered, &look);
    let mark_shapes: Vec<_> = scene
        .shapes
        .iter()
        .filter(|s| s.y > 5.0 && s.y < 27.0 && s.w > 4.0 && s.w < 16.0)
        .collect();
    assert!(mark_shapes.is_empty(), "shapes hide while numbers show");
    let numbers: Vec<_> = scene
        .texts
        .iter()
        .filter(|t| {
            t.family == FontFamily::Display
                && t.text.parse::<u32>().is_ok()
                && t.x > 40.0
                && t.x < 295.0
        })
        .collect();
    assert_eq!(numbers.len(), 10);
    let focused_number = numbers.iter().find(|t| t.text == "5").unwrap();
    // Focused slot stays accent while the lit pill is elsewhere.
    assert_eq!(focused_number.color, Palette::from_theme(&theme).primary);
    let pill = scene
        .rects
        .iter()
        .find(|r| r.fill == Palette::from_theme(&theme).primary && (r.w - 33.0).abs() < 0.6)
        .expect("hovered active pill missing");
    assert!((pill.x - 180.0).abs() < 0.6);

    // Leave: numbers fade out while marks fade back in (both visible
    // mid-transition), then settle to shapes.
    model.hover = None;
    motion.sync_with_look(&model.workspaces, None, None, &look);
    motion.advance(0.12);
    let mid = motion.snapshot();
    assert!(mid.row_hover > 0.0 && mid.row_hover < 1.0);
    let mid_scene = bar_scene_animated_with_look(&model, &theme, &mid, &look);
    assert!(mid_scene
        .shapes
        .iter()
        .any(|s| s.y > 5.0 && s.y < 27.0 && s.fill[3] > 0.0 && s.fill[3] < 1.0));
    assert!(mid_scene.texts.iter().any(|t| t.text == "1"
        && t.family == FontFamily::Display
        && t.x > 40.0
        && t.x < 295.0
        && t.color[3] > 0.0
        && t.color[3] < 1.0));
    for _ in 0..400 {
        if !motion.is_animating() {
            break;
        }
        motion.sync_with_look(&model.workspaces, None, None, &look);
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert!(settled.row_hover.abs() < 1e-4);
    assert_eq!(settled.lit_slot, Some(4));
    assert!(settled.grow_slot.is_none());
}

#[test]
fn full_workspace_focus_shapes_morph_and_interrupt() {
    let look = live_full_look();
    let mut workspaces = WorkspaceBar {
        workspaces: vec![
            BarWorkspace {
                id: 1,
                focused: false,
                occupied: true,
            },
            BarWorkspace {
                id: 2,
                focused: false,
                occupied: false,
            },
            BarWorkspace {
                id: 3,
                focused: false,
                occupied: true,
            },
            BarWorkspace {
                id: 4,
                focused: false,
                occupied: false,
            },
            BarWorkspace {
                id: 5,
                focused: true,
                occupied: false,
            },
        ],
        hidden: 0,
    };
    // Sanity on the exact Lucid curve and pool.
    assert_eq!(lucid_default_spatial_curve(0.0), 0.0);
    assert_eq!(lucid_default_spatial_curve(1.0), 1.0);
    assert!((0..=100).any(|step| lucid_default_spatial_curve(step as f32 / 100.0) > 1.001));
    let pool = full_focus_shape_pool();
    assert_eq!(pool.len(), 18);
    assert_eq!(
        FULL_FOCUS_SHAPE_IDS,
        [
            "slanted",
            "oval",
            "pill",
            "triangle",
            "arrow",
            "diamond",
            "pentagon",
            "gem",
            "verySunny",
            "sunny",
            "cookie4",
            "cookie6",
            "cookie7",
            "cookie9",
            "cookie12",
            "clover4",
            "softBurst",
            "ghostish"
        ]
    );
    let mut counter = 0;
    let first = deal_focus_shape(None, &mut counter);
    let second = deal_focus_shape(Some(first), &mut counter);
    assert_ne!(first, second);
    let mut only = 0;
    let mut prev = None;
    for _ in 0..50 {
        let next = deal_focus_shape(prev, &mut only);
        assert_ne!(Some(next), prev);
        prev = Some(next);
    }

    let mut motion = BarMotion::new();
    motion.sync_with_look(&workspaces, None, None, &look);
    assert!(!motion.is_animating());
    let initial = motion.snapshot();
    let ws5 = initial.workspaces.iter().find(|w| w.id == 5).unwrap();
    assert!(!ws5.shape_morphing);
    assert_eq!(ws5.shape_to, pool[0]);

    // Focus 1: square -> dealt focus shape, animated with curveDefaultSpatial.
    workspaces.workspaces[4].focused = false;
    workspaces.workspaces[0].focused = true;
    motion.sync_with_look(&workspaces, None, None, &look);
    assert!(motion.is_animating());
    let started = motion.snapshot();
    let ws1 = started.workspaces.iter().find(|w| w.id == 1).unwrap();
    let ws5 = started.workspaces.iter().find(|w| w.id == 5).unwrap();
    assert!(ws1.shape_morphing);
    assert_eq!(ws1.shape_from, MaterialShape::Square);
    assert_eq!(ws1.shape_to, pool[1]);
    assert!(ws5.shape_morphing);
    assert_eq!(ws5.shape_from, pool[0]);
    assert_eq!(ws5.shape_to, MaterialShape::Circle);
    for _ in 0..8 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    let ws1_mid = mid.workspaces.iter().find(|w| w.id == 1).unwrap();
    assert!(ws1_mid.shape_progress > 0.0 && ws1_mid.shape_progress < 1.2);
    assert!(
        mid.workspaces
            .iter()
            .find(|w| w.id == 5)
            .unwrap()
            .shape_progress
            > 0.0
    );

    // Interrupt mid-flight by focusing workspace 3: the new morph must
    // start from the exact current interpolated outline's radial samples.
    workspaces.workspaces[0].focused = false;
    workspaces.workspaces[2].focused = true;
    motion.sync_with_look(&workspaces, None, None, &look);
    let interrupted = motion.snapshot();
    let ws1_int = interrupted.workspaces.iter().find(|w| w.id == 1).unwrap();
    assert!(ws1_int.shape_morphing);
    assert_eq!(ws1_int.shape_to, MaterialShape::Square);
    assert!(
        ws1_int.shape_radial_from.is_some(),
        "interrupted morph keeps current outline"
    );
    let ws3_int = interrupted.workspaces.iter().find(|w| w.id == 3).unwrap();
    assert!(ws3_int.shape_morphing);
    assert_eq!(ws3_int.shape_to, pool[2]);
    assert_eq!(ws3_int.shape_from, MaterialShape::Square);

    // Render mid-morph: shapes are drawn as outlines/morphs, never rects,
    // and the drawn mark size eases from its old size toward the new one.
    let theme = ThemePalette::default();
    let mut model = live_full_model();
    model.workspaces = workspaces.clone();
    let scene = bar_scene_animated_with_look(&model, &theme, &interrupted, &look);
    let expected_mark = ws3_int.mark_scale * 22.0;
    assert!(
        expected_mark >= 22.0 / 3.0 - 1e-3 && expected_mark <= 22.0 * 2.0 / 3.0,
        "drawn mark size should ease from the old square toward focus: {expected_mark}"
    );
    assert!(scene
        .shapes
        .iter()
        .any(|s| s.y > 5.0 && s.y < 27.0 && (s.w - expected_mark).abs() < 0.6 && s.fill[3] > 0.5));

    for _ in 0..400 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert!(!motion.is_animating());
    for entry in &settled.workspaces {
        assert!(!entry.shape_morphing);
        assert!((entry.shape_progress - 1.0).abs() < 1e-5);
        assert!(entry.shape_radial_from.is_none());
    }
    let ws3 = settled.workspaces.iter().find(|w| w.id == 3).unwrap();
    assert_eq!(ws3.shape_to, pool[2]);
    assert_eq!(ws3.shape_from, pool[2]);
    let ws1 = settled.workspaces.iter().find(|w| w.id == 1).unwrap();
    assert_eq!(ws1.shape_to, MaterialShape::Square);
    let ws5 = settled.workspaces.iter().find(|w| w.id == 5).unwrap();
    assert_eq!(ws5.shape_to, MaterialShape::Circle);

    // Leaving focus returns occupied -> square, empty -> circle; the new
    // focused slot deals the next shape from the pool.
    workspaces.workspaces[2].focused = false;
    workspaces.workspaces[1].focused = true;
    motion.sync_with_look(&workspaces, None, None, &look);
    let next = motion.snapshot();
    assert_eq!(
        next.workspaces.iter().find(|w| w.id == 3).unwrap().shape_to,
        MaterialShape::Square
    );
    assert_eq!(
        next.workspaces.iter().find(|w| w.id == 5).unwrap().shape_to,
        MaterialShape::Circle
    );
    let ws2 = next.workspaces.iter().find(|w| w.id == 2).unwrap();
    assert!(ws2.shape_morphing);
    assert!(pool.contains(&ws2.shape_to));
    assert_ne!(ws2.shape_to, MaterialShape::Circle);
    assert_ne!(ws2.shape_to, MaterialShape::Square);
}

#[test]
fn full_system_bar_items_follow_live_states_and_battery_pill() {
    let look = live_full_look();
    let mut model = live_full_model();
    model.status = BarStatus {
        network_connected: Some(true),
        network_signal: Some(40),
        bluetooth: Some(BarBluetooth::On),
        audio: Some(BarAudio::Normal),
        audio_percent: Some(70),
        mic_percent: Some(80),
        mic_muted: false,
        battery: Some(BarBattery::Low),
        battery_percent: Some(20),
    };
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let kinds: Vec<String> = layout
        .system_parts
        .iter()
        .map(|p| match &p.kind {
            SystemPartKind::KeyboardLayout => "kb".to_owned(),
            SystemPartKind::Wifi { .. } => "wifi".to_owned(),
            SystemPartKind::Bluetooth { .. } => "bt".to_owned(),
            SystemPartKind::Volume { .. } => "vol".to_owned(),
            SystemPartKind::VolumeLevel { percent } => format!("level:{percent}"),
            SystemPartKind::Mic => "mic".to_owned(),
            SystemPartKind::Battery { percent, low, .. } => {
                format!("bat:{percent}:{}", if *low { "low" } else { "ok" })
            }
        })
        .collect();
    assert_eq!(
        kinds,
        vec!["kb", "wifi", "bt", "vol", "level:70", "mic", "bat:20:low"]
    );
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "on_surface": "#f6f4f5",
        "on_surface_variant": "#c7c6c7",
        "primary": "#bbc8d2",
        "error": "#ffb4ab",
    }));
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let scene = bar_scene_animated_with_look(
        &model,
        &theme,
        &BarAnim::snap_with_look(&model, &look),
        &look,
    );
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "network_wifi_2_bar" && t.color == palette.primary));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "bluetooth" && t.color == palette.on_surface_variant));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "volume_up" && t.color == palette.on_surface));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "70" && t.color == palette.on_surface));
    // Low battery uses error fill.
    assert!(scene.rects.iter().any(|r| r.fill == palette.error
        && (r.w - 22.0 * 0.2).abs() < 0.6
        && (r.h - 12.0).abs() < 0.1));
}

#[test]
fn full_bar_hover_islands_and_press_springs_follow_layout() {
    let look = live_full_look();
    let mut model = live_full_model();
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container_high": "#2e2f30",
        "primary": "#bbc8d2",
        "on_surface": "#f6f4f5",
    }));
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let mut motion = BarMotion::new();
    motion.sync_with_look(&model.workspaces, None, None, &look);

    // Hover media: its non-joined hover capsule lifts out of the strip.
    model.hover = Some(BarHit::Media);
    motion.sync_with_look(&model.workspaces, model.hover, None, &look);
    assert!(motion.is_animating());
    for _ in 0..240 {
        if !motion.is_animating() {
            break;
        }
        motion.sync_with_look(&model.workspaces, model.hover, None, &look);
        motion.advance(1.0 / 120.0);
    }
    let hovered = motion.snapshot();
    let scene = bar_scene_animated_with_look(&model, &theme, &hovered, &look);
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let media = layout.media.unwrap();
    let island_color = with_alpha(palette.container_high, look.glass_alpha);
    let island = scene
        .rects
        .iter()
        .find(|r| r.fill == island_color && (r.h - 25.0).abs() < 0.1)
        .expect("full hover island missing");
    assert!((island.x - (media.x - 1.0)).abs() < 0.6);
    assert!((island.w - (media.w + 2.0)).abs() < 0.6);
    assert!((island.y - 3.0).abs() < 0.1);

    // Press media capsule body: play button stays round until the button itself is pressed.
    model.pressed = Some(BarHit::Media);
    motion.sync_with_look(&model.workspaces, model.hover, model.pressed, &look);
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.sync_with_look(&model.workspaces, model.hover, model.pressed, &look);
        motion.advance(1.0 / 120.0);
    }
    let body_pressed = motion.snapshot();
    assert!((body_pressed.media.press - 1.0).abs() < 0.02);
    let body_scene = bar_scene_animated_with_look(&model, &theme, &body_pressed, &look);
    let rest_button = body_scene
        .rects
        .iter()
        .find(|r| r.fill == palette.primary && (r.w - 25.0).abs() < 0.1 && (r.h - 19.0).abs() < 0.1)
        .unwrap();
    assert!(
        (rest_button.radii[0] - 9.5).abs() < 0.1,
        "rest radius {}",
        rest_button.radii[0]
    );

    // Press media play button: radius morphs toward barDp(8)=6 with curveDefaultSpatial.
    motion.sync_media_play(true, true, &look);
    for _ in 0..240 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let pressed = motion.snapshot();
    assert!((pressed.media_play_press - 1.0).abs() < 1e-4);
    let pressed_scene = bar_scene_animated_with_look(&model, &theme, &pressed, &look);
    let button = pressed_scene
        .rects
        .iter()
        .find(|r| r.fill == palette.primary && (r.w - 25.0).abs() < 0.1 && (r.h - 19.0).abs() < 0.1)
        .unwrap();
    assert!(
        (button.radii[0] - 6.0).abs() < 0.1,
        "radius {}",
        button.radii[0]
    );
    motion.sync_media_play(false, false, &look);

    // Hover workspaces row also lifts the row capsule and grows lit slot.
    model.hover = Some(BarHit::Workspaces);
    model.pressed = None;
    motion.sync_with_look(&model.workspaces, model.hover, None, &look);
    for _ in 0..240 {
        if !motion.is_animating() {
            break;
        }
        motion.sync_with_look(&model.workspaces, model.hover, None, &look);
        motion.advance(1.0 / 120.0);
    }
    let row = motion.snapshot();
    assert!((row.row_hover - 1.0).abs() < 1e-4);
    assert_eq!(row.grow_slot, Some(4));
    assert_eq!(row.lit_slot, Some(4));
    let scene = bar_scene_animated_with_look(&model, &theme, &row, &look);
    let ws = full_bar_layout(&model, &look, 1.0, Some(4))
        .workspaces
        .unwrap();
    assert!(scene.rects.iter().any(|r| r.fill == island_color
        && (r.x - ws.x).abs() < 0.1
        && (r.w - ws.w).abs() < 0.1
        && (r.h - 25.0).abs() < 0.1));
}

fn test_asset(r: u8, g: u8, b: u8) -> Arc<IconAsset> {
    Arc::new(
        IconAsset::from_premultiplied_rgba(2, 2, vec![r, g, b, 255].repeat(4))
            .expect("valid synthetic icon"),
    )
}

#[test]
fn full_bar_tray_layout_hit_paint_and_overflow() {
    let look = live_full_look();
    let mut model = live_full_model();
    assert!(model.media.is_some());
    model.tray = (0..4)
        .map(|index| BarTrayItem {
            key: format!(":1.{index}/StatusNotifierItem"),
            title: format!("App {index}"),
            detail: String::new(),
            asset: Some(test_asset(10 + index as u8, 20, 30)),
            attention: index == 0,
            has_menu: false,
            menu_open: false,
        })
        .collect();
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let media = layout.media.expect("media module");
    let tray = layout.tray.expect("tray module");
    assert_eq!(tray.x, (media.right() + look.bar_spacing_px()).floor());
    assert!(tray.w > 0.0);
    assert_eq!(layout.tray_slots.len(), 3);
    let metrics = full_tray_metrics(&look, 4);
    assert_eq!(metrics.shown, 3);
    assert_eq!(metrics.overflow, 1);
    assert!(metrics.glyph >= 12.0);
    assert_eq!(
        bar_hit_with_look(&model, layout.tray_slots[0].cx(), 15.0, &look),
        Some(BarHit::Tray(0))
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.tray_slots[1].cx(), 15.0, &look),
        Some(BarHit::Tray(1))
    );
    assert_eq!(
        bar_hit_with_look(&model, layout.tray_slots[2].cx(), 15.0, &look),
        Some(BarHit::Tray(2))
    );
    assert_eq!(
        bar_hit_with_look(&model, tray.right() - 2.0, 15.0, &look),
        Some(BarHit::Tray(usize::MAX))
    );
    let rects = bar_input_rects_with_look(&model, &look);
    assert!(rects.iter().any(|rect| *rect == tray));
    let scene = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap_with_look(&model, &look),
        &look,
    );
    assert!(scene
        .images
        .iter()
        .any(|image| (image.w - metrics.glyph).abs() < 1e-3));
    assert!(scene.texts.iter().any(|text| text.text == "+1"));
    // Fewer than three items: no overflow label.
    model.tray.truncate(2);
    let two = full_tray_metrics(&look, 2);
    assert_eq!((two.shown, two.overflow), (2, 0));
}

#[test]
fn full_bar_media_art_uses_rounded_image() {
    let look = live_full_look();
    let mut model = live_full_model();
    let asset = test_asset(120, 80, 40);
    model.media_art = Some(Arc::clone(&asset));
    let scene = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap_with_look(&model, &look),
        &look,
    );
    let image = scene
        .images
        .iter()
        .find(|item| Arc::ptr_eq(&item.asset, &asset))
        .expect("cover-art image");
    assert!(image.radius > 0.0);
    assert!(!scene
        .texts
        .iter()
        .any(|text| text.text == "music_note" && text.family == FontFamily::Icons));
}

#[test]
fn dock_preference_page_lays_out_and_routes_controls() {
    let mut model = SettingsModel::new(String::new());
    model.page = SettingsPage::Dock;
    model.height = 8000.0;
    let layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    assert_eq!(layout.pref_page.map(|page| page.slug), Some("dock"));
    let row = |key: &str| {
        layout
            .pref_rows
            .iter()
            .find(|row| row.key == key)
            .unwrap_or_else(|| panic!("missing pref row {key}"))
    };
    let hit_at = |x: f32, y: f32| settings_hit_scrolled(&model, x, y, 8000.0, 0.0);

    let dock = row("dockEnabled");
    assert_eq!(
        hit_at(dock.rect.cx(), dock.rect.cy()),
        Some(SettingsHit::PrefToggle("dockEnabled"))
    );

    let style = row("dockStyle");
    let notch = style
        .choices
        .iter()
        .find(|(choice, _)| choice.value == "notch")
        .unwrap()
        .1;
    assert_eq!(
        hit_at(notch.cx(), notch.cy()),
        Some(SettingsHit::PrefChoice("dockStyle", "notch"))
    );

    let icon = row("dockIconSize");
    assert!(matches!(
        hit_at(icon.control_rect.cx(), icon.control_rect.cy()),
        Some(SettingsHit::PrefValue("dockIconSize", _))
    ));

    let scene = settings_scene(&model);
    assert!(scene.texts.iter().any(|text| text.text == "Style"));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Magnify on hover"));

    model.pref_look.dock.magnify = false;
    let off_layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    assert!(
        !off_layout
            .pref_rows
            .iter()
            .find(|row| row.key == "dockMagnifyScale")
            .unwrap()
            .enabled
    );
    model.pref_look.dock.magnify = true;
    let on_layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    assert!(
        on_layout
            .pref_rows
            .iter()
            .find(|row| row.key == "dockMagnifyScale")
            .unwrap()
            .enabled
    );
}

#[test]
fn environment_font_dropdown_lists_installed_unknown_and_filters() {
    use bwliss_shell::prefs_schema::font_families_with_current;
    let installed: Vec<String> = ["Allo Variable", "Geist", "Inter"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut model = SettingsModel::new(String::new());
    model.page = SettingsPage::Environment;
    model.height = 8000.0;
    // A saved value naming a font that is not installed.
    model.pref_look.font_family = "Fira Code".to_owned();
    let families = font_families_with_current(&installed, "Fira Code");
    assert_eq!(families, ["Allo Variable", "Fira Code", "Geist", "Inter"]);

    // Closed: the trigger shows the saved name verbatim and is clickable.
    let layout = with_pref_layout(
        settings_layout_for(&model, 8000.0, SettingsPage::Environment),
        &model,
    );
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "fontFamily")
        .unwrap();
    assert!(row.font_panel.is_none());
    assert_eq!(
        settings_hit_scrolled(
            &model,
            row.control_rect.cx(),
            row.control_rect.cy(),
            8000.0,
            0.0
        ),
        Some(SettingsHit::PrefFontTrigger("fontFamily"))
    );
    let closed_scene = settings_scene(&model);
    assert!(closed_scene
        .texts
        .iter()
        .any(|text| text.text == "Fira Code"));

    // Open: the unknown value is listed, items route to PrefFontChoice,
    // and the search field reports the installed count.
    model.font_dropdown = Some(FontDropdownModel {
        key: "fontFamily",
        filter: String::new(),
        filter_cursor: 0,
        filter_anchor: 0,
        highlighted: 1,
        first_visible: 0,
        families: std::sync::Arc::new(families.clone()),
    });
    let layout = with_pref_layout(
        settings_layout_for(&model, 8000.0, SettingsPage::Environment),
        &model,
    );
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "fontFamily")
        .unwrap();
    let panel = row.font_panel.as_ref().expect("open panel missing");
    let item_names: Vec<&str> = panel
        .items
        .iter()
        .map(|(name, _, _)| name.as_str())
        .collect();
    assert_eq!(item_names, ["Allo Variable", "Fira Code", "Geist", "Inter"]);
    let geist = panel
        .items
        .iter()
        .find(|(name, _, _)| name == "Geist")
        .unwrap();
    assert_eq!(
        settings_hit_scrolled(&model, geist.1.cx(), geist.1.cy(), 8000.0, 0.0),
        Some(SettingsHit::PrefFontChoice(
            "fontFamily",
            "Geist".to_owned()
        ))
    );
    assert_eq!(
        settings_hit_scrolled(&model, panel.search.cx(), panel.search.cy(), 8000.0, 0.0),
        Some(SettingsHit::PrefFontSearch("fontFamily"))
    );
    // A point on a row beneath the open panel is swallowed, not routed
    // to the control underneath.
    let covered = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "envMonoFont")
        .unwrap();
    assert_eq!(
        settings_hit_scrolled(
            &model,
            covered.rect.x + 10.0,
            covered.rect.y + 10.0,
            8000.0,
            0.0
        ),
        None
    );
    let open_scene = settings_scene(&model);
    assert!(
        open_scene
            .texts
            .iter()
            .any(|text| text.text == "Search 4 installed fonts"),
        "search placeholder missing"
    );
    assert!(open_scene.texts.iter().any(|text| text.text == "Geist"));

    // Filtering narrows the list; a no-match filter paints an empty state.
    model.font_dropdown = Some(FontDropdownModel {
        key: "fontFamily",
        filter: "fir".to_owned(),
        filter_cursor: 3,
        filter_anchor: 3,
        highlighted: 0,
        first_visible: 0,
        families: std::sync::Arc::new(families.clone()),
    });
    let layout = with_pref_layout(
        settings_layout_for(&model, 8000.0, SettingsPage::Environment),
        &model,
    );
    let panel = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "fontFamily")
        .unwrap()
        .font_panel
        .as_ref()
        .unwrap();
    assert_eq!(panel.items.len(), 1);
    assert_eq!(panel.items[0].0, "Fira Code");
    model.font_dropdown.as_mut().unwrap().filter = "zzz".to_owned();
    let empty_scene = settings_scene(&model);
    assert!(empty_scene
        .texts
        .iter()
        .any(|text| text.text.contains("No fonts match")));
}

#[test]
fn environment_reread_action_hits_and_arms() {
    let mut model = SettingsModel::new(String::new());
    model.page = SettingsPage::Environment;
    model.height = 8000.0;
    let layout = with_pref_layout(
        settings_layout_for(&model, 8000.0, SettingsPage::Environment),
        &model,
    );
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "envReRead")
        .expect("envReRead row missing");
    assert!(row.enabled);
    assert_eq!(
        settings_hit_scrolled(
            &model,
            row.control_rect.cx(),
            row.control_rect.cy(),
            8000.0,
            0.0
        ),
        Some(SettingsHit::PrefAction("envReRead"))
    );
    let scene = settings_scene(&model);
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Reload system defaults"));
    assert!(scene.texts.iter().any(|text| text.text == "Reload"));
    model.armed_action = Some("envReRead");
    let armed_scene = settings_scene(&model);
    assert!(armed_scene.texts.iter().any(|text| text.text == "Confirm"));
}

#[test]
fn environment_font_dropdown_flips_above_trigger_near_pane_bottom() {
    let installed: Vec<String> = (0..12).map(|index| format!("Font {index:02}")).collect();
    let mut model = SettingsModel::new(String::new());
    model.page = SettingsPage::Environment;
    model.height = 520.0;
    model.font_dropdown = Some(FontDropdownModel {
        key: "envMonoFont",
        filter: String::new(),
        filter_cursor: 0,
        filter_anchor: 0,
        highlighted: 0,
        first_visible: 0,
        families: std::sync::Arc::new(installed),
    });
    let layout = with_pref_layout(
        settings_layout_for(&model, 1600.0, SettingsPage::Environment),
        &model,
    );
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "envMonoFont")
        .unwrap();
    let panel = row.font_panel.as_ref().expect("panel missing");
    assert!(
        panel.panel.bottom() <= row.control_rect.y - 3.0,
        "panel should flip above its trigger: panel {:?} trigger {:?}",
        panel.panel,
        row.control_rect
    );
    let first_item = &panel.items[0];
    assert_eq!(
        settings_hit_scrolled(&model, first_item.1.cx(), first_item.1.cy(), 1600.0, 0.0),
        Some(SettingsHit::PrefFontChoice(
            "envMonoFont",
            "Font 00".to_owned()
        ))
    );
    // Scrollbar drag maps the track ends to the first/last window.
    assert_eq!(
        pref_page::font_scroll_at(&layout, "envMonoFont", panel.track.y),
        Some(0)
    );
    assert_eq!(
        pref_page::font_scroll_at(&layout, "envMonoFont", panel.track.bottom()),
        Some(panel.total - panel.visible_rows)
    );
}

#[test]
fn declarative_settings_pages_render_their_controls() {
    let mut model = SettingsModel::new(String::new());
    for (page, expected) in [
        (SettingsPage::Appearance, "Interface scale"),
        (SettingsPage::Bar, "Style"),
        (SettingsPage::Dock, "Magnify on hover"),
        (SettingsPage::Launcher, "Content size"),
    ] {
        model.page = page;
        let layout = with_pref_layout(settings_layout(model.width, 1600.0, page), &model);
        assert!(!layout.pref_rows.is_empty(), "{page:?} has no pref rows");
        let scene = settings_scene(&model);
        assert!(
            scene.texts.iter().any(|text| text.text == expected),
            "{page:?} missing {expected}"
        );
    }
}

#[test]
fn every_settings_page_has_slug_title_blurb_and_renderable_scene() {
    let mut model = SettingsModel::new("adapter".to_owned());
    // Displayable pages: rail hosts plus the hidden Users/Search.
    // Folded variants are aliases onto hosts (checked below), so their
    // slugs intentionally do not round-trip to themselves.
    let displayable: Vec<SettingsPage> = NAV_PAGES
        .iter()
        .map(|(page, _, _)| *page)
        .chain([SettingsPage::Users, SettingsPage::Search])
        .collect();
    for page in &displayable {
        let page = *page;
        assert_eq!(SettingsPage::from_slug(page.slug()), page, "{page:?}");
        assert!(!page.title().is_empty() && !page.blurb().is_empty());
        assert!(
            PAGES.iter().any(|(entry, _, _)| *entry == page),
            "{page:?} missing from rail"
        );
        model.page = page;
        let layout = settings_layout_for(&model, 1250.0, page);
        let declared = pref_page_for(page);
        if declared.is_some() {
            let laid = with_pref_layout(layout.clone(), &model);
            assert!(!laid.pref_rows.is_empty(), "{page:?} has no pref rows");
        }
        let scene = settings_scene(&model);
        assert!(!scene.texts.is_empty(), "{page:?} has no text");
    }
    // Folded variants resolve to their hosts and stay in the registry
    // for icons/groups.
    for (folded, host) in [
        (SettingsPage::Compositor, SettingsPage::Appearance),
        (SettingsPage::Glass, SettingsPage::Appearance),
        (SettingsPage::Theme, SettingsPage::Appearance),
        (SettingsPage::Colours, SettingsPage::Appearance),
        (SettingsPage::Palettes, SettingsPage::Appearance),
        (SettingsPage::ContextMenus, SettingsPage::Titlebar),
        (SettingsPage::Genie, SettingsPage::Titlebar),
        (SettingsPage::Workspaces, SettingsPage::Windows),
        (SettingsPage::Keybinds, SettingsPage::Input),
        (SettingsPage::Bluetooth, SettingsPage::Network),
        (SettingsPage::KdeConnect, SettingsPage::Network),
        (SettingsPage::Idle, SettingsPage::Power),
        (SettingsPage::Lock, SettingsPage::Power),
    ] {
        assert_eq!(SettingsPage::from_slug(folded.slug()), host, "{folded:?}");
        assert!(PAGES.iter().any(|(entry, _, _)| *entry == folded));
    }
}

#[test]
fn nav_scrolls_every_page_through_one_vertical_column() {
    for (width, height) in [(1180.0, 800.0), (1180.0, 520.0), (720.0, 520.0)] {
        let mut layout = settings_layout(width, height, SettingsPage::General);
        assert!(layout.rail_scroll_limit > 0.0);
        for (index, (page, ..)) in NAV_PAGES.into_iter().enumerate() {
            // `rail_scroll` is a pixel offset (the event loop tweens it);
            // scrolling one 42px stride per page brings each page's row
            // into the viewport top.
            layout.layout_navigation(height, SettingsPage::General, Some(index as f32 * 42.0));
            assert!(layout.nav.iter().any(|(candidate, ..)| *candidate == page));
            for (_, _, _, rect) in &layout.nav {
                // Rows may sit part-way through either viewport edge while
                // scrolling (by less than one stride) so they can gradient-fade.
                assert!(
                    rect.y >= layout.search.bottom() - 42.0
                        && rect.y < height
                        && rect.bottom() <= height + 42.0
                );
                assert_eq!(rect.x, layout.nav[0].3.x);
                assert!(rect.right() <= layout.rail_w);
            }
        }
        for group in ["Appearance", "Shell", "Windows", "Devices", "System"] {
            assert!(
                NAV_PAGES.iter().any(|(_, g, _)| *g == group),
                "missing group {group}"
            );
        }
    }
    assert_eq!(SettingsPage::from_slug("displays"), SettingsPage::Monitors);
    assert_eq!(SettingsPage::from_slug("sound"), SettingsPage::Audio);
    assert_eq!(SettingsPage::from_slug("phone"), SettingsPage::Network);
    assert_eq!(
        SettingsPage::from_slug("contextmenus"),
        SettingsPage::Titlebar
    );
    assert_eq!(SettingsPage::from_slug("bar-layout"), SettingsPage::Bar);
    assert_eq!(SettingsPage::from_slug("dock"), SettingsPage::Dock);
    assert_eq!(
        SettingsPage::from_slug("unknown-page"),
        SettingsPage::Appearance
    );
}

#[test]
fn rail_hides_users_and_search_and_labels_stay_short() {
    // Hidden pages keep panes/headers/slugs but no rail row: Users is
    // reached from the account card, Search from the rail search field.
    for hidden in [SettingsPage::Users, SettingsPage::Search] {
        assert!(
            !NAV_PAGES.iter().any(|(page, ..)| *page == hidden),
            "{hidden:?} should not be listed in the rail"
        );
        assert!(
            PAGES.iter().any(|(page, ..)| *page == hidden),
            "{hidden:?} missing from the page registry"
        );
        assert_eq!(SettingsPage::from_slug(hidden.slug()), hidden);
    }
    // Short rail labels; full titles are kept for headers.
    assert_eq!(SettingsPage::Theme.rail_label(), "Theme");
    assert_eq!(SettingsPage::Theme.title(), "Theme and Appearance");
    assert_eq!(SettingsPage::Capture.rail_label(), "Screenshots");
    assert_eq!(SettingsPage::Bluetooth.rail_label(), "Bluetooth");
    assert_eq!(SettingsPage::Workspaces.rail_label(), "Workspaces");
    assert_eq!(SettingsPage::Monitors.rail_label(), "Displays");
    assert_eq!(SettingsPage::DateTime.rail_label(), "Locale");
    assert_eq!(SettingsPage::Theme.group(), "Appearance");
    assert_eq!(SettingsPage::Search.group(), "");

    // The rail already shows the group. The header only needs the page title.
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Theme;
    let scene = settings_scene(&model);
    assert!(!scene.texts.iter().any(|text| text.text == "APPEARANCE"));
    assert!(
        scene
            .texts
            .iter()
            .any(|text| text.text == "Theme and Appearance"),
        "full page title missing from the header"
    );
    assert!(
        !scene
            .texts
            .iter()
            .any(|text| text.text.contains("Colour schemes, wallpapers")),
        "blurb subtitle should no longer be painted under the title"
    );
}

#[test]
fn sidebar_collapse_search_and_reset_hits_work() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    let expanded = settings_layout_for(&model, 800.0, model.page);
    assert!(expanded.expanded);
    assert_eq!(expanded.rail_w, 268.0);
    model.sidebar_collapsed = true;
    let collapsed = settings_layout_for(&model, 800.0, model.page);
    assert!(!collapsed.expanded);
    assert_eq!(collapsed.rail_w, 88.0);
    assert!(collapsed.pane.x < expanded.pane.x);
    assert_eq!(
        settings_hit(
            &model,
            collapsed.rail_toggle.cx(),
            collapsed.rail_toggle.cy()
        ),
        Some(SettingsHit::ToggleRail)
    );
    assert_eq!(
        settings_hit(&model, collapsed.search.cx(), collapsed.search.cy()),
        Some(SettingsHit::SearchFocus)
    );
    // Searching must NOT unfold a collapsed rail (user requirement
    // superseding Lucid; see `settings_rail_expanded`).
    model.search_query = "kitty".to_owned();
    let searching = settings_layout_for(&model, 800.0, model.page);
    assert!(!searching.expanded);
    assert_eq!(searching.rail_w, 88.0);
    // Header reset button is hit-testable and distinct from close.
    assert_eq!(
        settings_hit(&model, searching.reset.cx(), searching.reset.cy()),
        Some(SettingsHit::ResetPage(SettingsPage::General))
    );
    assert_eq!(
        settings_hit(&model, searching.close.cx(), searching.close.cy()),
        Some(SettingsHit::Close)
    );
    model.keyboard_focus = false;
    let scene = settings_scene(&model);
    // The folded rail fades its field label out, so the query text itself
    // is not painted while collapsed (the search icon stays primaried).
    assert!(!scene.texts.iter().any(|text| text.text == "kitty"));
    assert!(scene.texts.iter().any(|text| text.text == "restart_alt"));
}

#[test]
fn rail_fold_layout_interpolates_geometry_and_hits() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.rail_t = Some(0.5);
    let layout = settings_layout_for(&model, 800.0, SettingsPage::Appearance);
    assert!((layout.rail_t - 0.5).abs() < 1e-6);
    assert!((layout.rail_w - 178.0).abs() < 1e-4);
    assert!((layout.pane.x - 178.0).abs() < 1e-4);
    // Lucid menu button x: 20*t + centred*(1-t).
    assert!((layout.rail_toggle.x - 43.5).abs() < 1e-4);
    assert!((layout.user_card.w - 154.0).abs() < 1e-4);
    assert!((layout.search.x - 12.0).abs() < 1e-4);
    assert!((layout.search.w - 154.0).abs() < 1e-4);
    // Hits track the animated geometry, not either end state: the
    // unfolded toggle centre misses, the drawn centre hits.
    assert_eq!(
        settings_hit(&model, 42.0, 39.0),
        None,
        "unfolded toggle position must miss mid-fold"
    );
    assert_eq!(
        settings_hit(&model, layout.rail_toggle.cx(), layout.rail_toggle.cy()),
        Some(SettingsHit::ToggleRail)
    );
    assert_eq!(
        settings_hit(&model, layout.user_card.cx(), layout.user_card.cy()),
        Some(SettingsHit::Nav(SettingsPage::Users))
    );
    assert_eq!(
        settings_hit(&model, layout.search.cx(), layout.search.cy()),
        Some(SettingsHit::SearchFocus)
    );
    let general = layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::Appearance)
        .map(|(_, _, _, rect)| *rect)
        .expect("Appearance row missing mid-fold");
    assert_eq!(
        settings_hit(&model, general.cx(), general.cy()),
        Some(SettingsHit::Nav(SettingsPage::Appearance))
    );

    // Below 880 wide the three-line button is disabled, as in Lucid.
    let mut narrow = SettingsModel::new("adapter".to_owned());
    narrow.width = 720.0;
    narrow.height = 520.0;
    narrow.rail_t = Some(0.0);
    let narrow_layout = settings_layout_for(&narrow, 520.0, SettingsPage::General);
    assert_eq!(
        settings_hit(
            &narrow,
            narrow_layout.rail_toggle.cx(),
            narrow_layout.rail_toggle.cy()
        ),
        None
    );
}

#[test]
fn rail_fold_tween_matches_lucid_dur_long_out_cubic() {
    let mut motion = SettingsMotion::new();
    // First sync snaps (window opens at the saved fold state).
    motion.sync_rail(1.0, 0.45);
    assert_eq!(motion.rail_t(), 1.0);
    assert!(!motion.rail_animating());

    motion.sync_rail(0.0, 0.45);
    assert!(motion.rail_animating());
    motion.advance(0.225);
    // OutCubic(0.5) = 0.875, so folding is 87.5% done at half duration.
    assert!(
        (motion.rail_t() - 0.125).abs() < 0.01,
        "halfway fold at {}",
        motion.rail_t()
    );
    assert!((motion.snapshot().rail_t - 0.125).abs() < 0.01);

    // Retargeting mid-fold continues from the current progress.
    motion.sync_rail(1.0, 0.45);
    motion.advance(0.225);
    let expect = 0.125 + 0.875 * 0.875;
    assert!(
        (motion.rail_t() - expect).abs() < 0.01,
        "retargeted fold at {} want {expect}",
        motion.rail_t()
    );
    for _ in 0..120 {
        motion.advance(1.0 / 120.0);
    }
    assert!(!motion.rail_animating());
    assert_eq!(motion.rail_t(), 1.0);

    // Zero duration (motionScale 0) snaps, as Lucid's animation would.
    motion.sync_rail(0.0, 0.0);
    assert_eq!(motion.rail_t(), 0.0);
    assert!(!motion.rail_animating());
}

#[test]
fn rail_fold_scene_fades_labels_by_threshold() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.rail_t = Some(0.25);
    let scene = settings_scene(&model);
    // Wordmark, group headings and row labels are still invisible.
    assert!(!scene.texts.iter().any(|text| text.text == "Bwliss"));
    assert!(!scene
        .texts
        .iter()
        .any(|text| text.text == "Appearance" && (text.size - 14.0).abs() < 0.01));
    assert!(scene.texts.iter().any(|text| text.text == "menu"));
    // Folded group headings shrink to Lucid's small rule.
    assert!(scene
        .rects
        .iter()
        .any(|rect| (rect.w - 22.0).abs() < 0.01 && (rect.h - 1.5).abs() < 0.01));

    model.rail_t = Some(0.75);
    let scene = settings_scene(&model);
    let wordmark = scene
        .texts
        .iter()
        .find(|text| text.text == "Bwliss")
        .expect("wordmark missing at rail_t 0.75");
    // Heading fade is smoothstep over [0.45, 0.95]:
    // x = (0.75 - 0.45) / 0.5 = 0.6 -> 0.6² · (3 - 1.2) = 0.648
    assert!(
        (wordmark.color[3] - 0.648).abs() < 0.02,
        "wordmark alpha {}",
        wordmark.color[3]
    );
    let label = scene
        .texts
        .iter()
        .find(|text| text.text == "Appearance" && (text.size - 14.0).abs() < 0.01)
        .expect("nav label missing at rail_t 0.75");
    // Label fade is smoothstep over [0.30, 0.85]:
    // x = (0.75 - 0.30) / 0.55 ≈ 0.818 -> ≈ 0.913
    assert!(
        (label.color[3] - 0.913).abs() < 0.02,
        "nav label alpha {}",
        label.color[3]
    );
}

#[test]
fn search_page_filters_settings_and_routes_to_matching_controls() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Search;
    model.search_query = "accent strength".to_owned();
    model.height = 900.0;
    let layout = with_pref_layout(settings_layout_for(&model, 900.0, model.page), &model);
    let rows = search_result_layouts(&model, &layout, 900.0);
    let accent = rows
        .iter()
        .find(|row| row.key == "accentPunch")
        .expect("accent strength result missing");
    assert_eq!(
        settings_hit(&model, accent.rect.cx(), accent.rect.cy()),
        Some(SettingsHit::SearchResult(
            SettingsPage::Appearance,
            "accentPunch"
        ))
    );
    let scene = settings_scene(&model);
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text.contains("accent strength")));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text.contains("Accent strength")));

    model.search_query = "zzzz-nothing".to_owned();
    let empty = settings_scene(&model);
    assert!(empty
        .texts
        .iter()
        .any(|text| text.text.contains("Nothing matches")));
    model.search_query.clear();
    let idle = settings_scene(&model);
    // Empty query: no instructional subtitle paragraph — the field's
    // placeholder carries the prompt instead.
    assert!(!idle
        .texts
        .iter()
        .any(|text| text.text.contains("Type a setting")));
    assert!(idle
        .texts
        .iter()
        .any(|text| text.text.contains("Search settings")));
}

#[test]
fn glass_page_has_summary_catalog_disabled_reason_and_extra_controls() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Appearance;
    model.height = 8000.0;
    let layout = with_pref_layout(settings_layout_for(&model, 8000.0, model.page), &model);
    // Shell-side Glass lives on the merged Appearance page as one locked
    // slider row among the colour rows.
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "glassAmount")
        .expect("glass row on appearance page");
    assert!(row.enabled);
    assert!(matches!(
        settings_hit(
            &model,
            row.control_rect.cx(),
            row.control_rect.cy()
        ),
        Some(SettingsHit::PrefValue("glassAmount", value))
            if [0.15, 0.40, 0.65, 0.90].iter().any(|level| (level - value).abs() < 1e-6)
    ));
    let scene = settings_scene(&model);
    // The four locked levels are labelled under the track, never as floats.
    for label in ["Low", "Medium", "Heavy", "Full"] {
        assert!(
            scene.texts.iter().any(|text| text.text == label),
            "missing glass tick label {label}"
        );
    }
    assert!(!scene
        .texts
        .iter()
        .any(|text| text.text.contains("0.15 · Medium")));
    // Resetting the page is exposed through the header button.
    let base = settings_layout_for(&model, 800.0, model.page);
    assert_eq!(
        settings_hit(&model, base.reset.cx(), base.reset.cy()),
        Some(SettingsHit::ResetPage(SettingsPage::Appearance))
    );
}

#[test]
fn scrolling_collapses_the_header_and_helpers_focus_and_ease() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Appearance;
    // The merged Appearance page is long; shrink the viewport so it scrolls.
    model.height = 400.0;
    let palette = ThemePalette::default();
    let anim = SettingsAnim::snap(&model);
    let (scene, _, limit) =
        settings_scene_scrolled(&model, &palette, &anim, &LookConfig::default(), true, 200.0);
    assert!(limit > 80.0, "glass page should scroll");
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Appearance" && text.weight == 700 && text.size > 18.0));
    // Sticky header also carries the section's Material icon.
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "palette" && text.family == FontFamily::Icons));

    assert_eq!(settings_header_collapse(0.0), 0.0);
    assert_eq!(settings_header_collapse(100.0), 1.0);
    let mut value = 0.0;
    for _ in 0..120 {
        value = smooth_scroll_step(value, 240.0, 1.0 / 120.0);
    }
    assert!((value - 240.0).abs() < 1.0);

    model.page = SettingsPage::Appearance;
    model.height = SETTINGS_DEFAULT_H as f32;
    let layout = with_pref_layout(settings_layout_for(&model, 1200.0, model.page), &model);
    let order = settings_focus_order(&model, &layout);
    assert!(order.contains(&SettingsHit::ToggleRail));
    assert!(order.contains(&SettingsHit::SearchFocus));
    assert!(order.contains(&SettingsHit::ResetPage(SettingsPage::Appearance)));
    assert!(order.contains(&SettingsHit::Nav(SettingsPage::Users)));
    assert!(order
        .iter()
        .any(|hit| matches!(hit, SettingsHit::PrefValue("glassAmount", _))));
    let next = focus_neighbor(&order, Some(&SettingsHit::ToggleRail), 1);
    assert_eq!(next, Some(SettingsHit::SearchFocus));
    let prev = focus_neighbor(&order, order.first(), -1);
    assert_eq!(prev, order.last().cloned());
    assert!(focus_neighbor(&[], None, 1).is_none());
}

#[test]
fn only_the_open_settings_section_exposes_controls() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Appearance;
    model.height = 8000.0;
    model.fold_sections = true;
    let layout = with_pref_layout(
        settings_layout_for(&model, model.height, model.page),
        &model,
    );
    assert_eq!(layout.pref_sections.len(), 4);
    assert!(layout.pref_rows.iter().any(|row| row.key == "themeId"));
    assert!(!layout.pref_rows.iter().any(|row| row.key == "glassAmount"));
    let (index, rect) = layout.pref_sections[1];
    assert_eq!(
        settings_hit(&model, rect.cx(), rect.cy()),
        Some(SettingsHit::SectionToggle(index))
    );
    model.open_section = Some(index);
    let layout = with_pref_layout(
        settings_layout_for(&model, model.height, model.page),
        &model,
    );
    assert!(!layout.pref_rows.iter().any(|row| row.key == "themeId"));
    assert!(layout.pref_rows.iter().any(|row| row.key == "glassAmount"));
}

#[test]
fn glass_actions_and_search_reveal_are_reachable() {
    let mut small = SettingsModel::new("adapter".to_owned());
    let scroll = settings_reveal_scroll(&small, SettingsPage::Appearance, "surfaceTint")
        .expect("surfaceTint row scroll target");
    assert!(scroll > 0.0);
    assert_eq!(
        settings_reveal_scroll(&small, SettingsPage::Appearance, ""),
        Some(0.0)
    );
    assert!(settings_reveal_scroll(&small, SettingsPage::Appearance, "missing").is_none());
    small.search_query = "accent".to_owned();
    assert!(settings_reveal_scroll(&small, SettingsPage::Appearance, "accentPunch").is_some());
}

#[test]
fn tray_icons_mode_highlights_menu_open_and_anchors_two_line_tooltip() {
    let mut look = live_full_look();
    look.bar.tray_style = "icons".to_owned();
    let mut model = live_full_model();
    model.tray = vec![
        BarTrayItem {
            key: "a".to_owned(),
            title: "Alpha".to_owned(),
            detail: "Syncing".to_owned(),
            asset: Some(test_asset(20, 40, 60)),
            attention: false,
            has_menu: true,
            menu_open: false,
        },
        BarTrayItem {
            key: "b".to_owned(),
            title: "Beta".to_owned(),
            detail: String::new(),
            asset: Some(test_asset(60, 40, 20)),
            attention: true,
            has_menu: true,
            menu_open: true,
        },
    ];
    let rest_scene = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap(&model),
        &look,
    );
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let slot1_cx = layout.tray_slots[1].cx();
    assert!(rest_scene.rects.iter().any(|rect| {
        let cx = rect.x + rect.w * 0.5;
        (cx - slot1_cx).abs() < 1.5 && rect.w > 10.0 && rect.h > 10.0 && rect.fill[3] > 0.1
    }));

    model.hover = Some(BarHit::Tray(0));
    model.tip = Some(BarTip {
        title: "Alpha".to_owned(),
        detail: Some("Syncing".to_owned()),
        slot: Some(0),
        alpha: 1.0,
        scale: 1.0,
        y_offset: 0.0,
    });
    let hover_scene = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap(&model),
        &look,
    );
    let title_text = hover_scene
        .texts
        .iter()
        .find(|text| text.text == "Alpha")
        .expect("tooltip title");
    assert!(hover_scene.texts.iter().any(|text| text.text == "Syncing"));
    assert!((title_text.x - layout.tray_slots[0].cx()).abs() < 2.0);
}

#[test]
fn rail_scroll_paints_partial_rows_with_edge_gradient_alpha() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.height = 420.0;
    model.rail_scroll = Some(100.0);
    let layout = settings_layout_for(&model, model.height, model.page);
    let top = layout.search.bottom() + 8.0;
    let bottom = model.height - 8.0;
    let (page, expected) = layout
        .nav
        .iter()
        .filter_map(|(page, _, _, rect)| {
            let cy = rect.cy();
            if cy < top || cy > bottom {
                return None;
            }
            let alpha = settings_rail_scroll_fade(
                cy,
                top,
                bottom,
                layout.rail_scroll,
                layout.rail_scroll_limit,
                rect.h,
            );
            (alpha > 0.02 && alpha < 0.95).then_some((*page, alpha))
        })
        .next()
        .expect("a row in the top/bottom fade zone");
    let scene = settings_scene(&model);
    let label = page.rail_label();
    assert!(
        scene.texts.iter().any(|text| {
            text.text == label
                && text.family == FontFamily::Sans
                && text.size < 18.0
                && (text.color[3] - expected).abs() < 0.02
        }),
        "rail row {label:?} should paint with gradient alpha {expected}"
    );
}

#[test]
fn bar_and_dock_previews_reflect_live_style_and_position() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Bar;
    model.pref_look.bar.style = "full".to_owned();
    model.pref_look.bar.position = "bottom".to_owned();
    let bar_scene = settings_scene(&model);
    assert!(bar_scene.texts.iter().any(|text| text.text == "PREVIEW"));
    assert!(
        bar_scene
            .texts
            .iter()
            .any(|text| text.text == "Full bar · Bottom"),
        "bar preview caption should describe the active style and edge"
    );
    assert!(
        !bar_scene.compact_marks.is_empty() || !bar_scene.rects.is_empty(),
        "bar preview should paint the real bar"
    );

    model.page = SettingsPage::Dock;
    model.pref_look.dock.style = "split".to_owned();
    let dock_scene = settings_scene(&model);
    assert!(
        dock_scene
            .texts
            .iter()
            .any(|text| text.text == "Split · Magnify"),
        "dock preview caption should describe the active style"
    );
    model.pref_look.dock.enabled = false;
    let off_scene = settings_scene(&model);
    assert!(off_scene
        .texts
        .iter()
        .any(|text| text.text == "Dock is off"));
}

#[test]
fn title_only_rows_and_search_results_use_compact_heights() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Dock;
    model.height = 8000.0;
    let layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    let toggle_row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "dockEnabled")
        .expect("dock toggle row");
    assert_eq!(toggle_row.rect.h, 58.0);
    let inline_choice_row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "dockStyle")
        .expect("dock style row");
    assert!(inline_choice_row.inline_choice);
    assert_eq!(inline_choice_row.rect.h, 60.0);
    let number_row = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "dockRadius")
        .expect("dock radius row");
    assert_eq!(number_row.rect.h, 82.0);
    // A row with a disabled reason keeps its subtitle line for the reason.
    let gated = layout
        .pref_rows
        .iter()
        .find(|row| row.key == "dockSplitGap")
        .expect("split gap row");
    assert!(!gated.enabled);
    assert_eq!(gated.rect.h, 98.0);

    // 2-column ToggleGrid and Stepper widgets on Bar.
    model.page = SettingsPage::Bar;
    let bar_layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    let start_mod = bar_layout
        .pref_rows
        .iter()
        .find(|row| row.key == "showStart")
        .expect("showStart module tile");
    let ws_mod = bar_layout
        .pref_rows
        .iter()
        .find(|row| row.key == "showWorkspaces")
        .expect("showWorkspaces module tile");
    assert_eq!(start_mod.rect.y, ws_mod.rect.y);
    assert!(start_mod.rect.right() < ws_mod.rect.x);
    assert!(start_mod.module_open.is_some());
    assert!(ws_mod.module_open.is_some());
    assert!(!bar_layout.section_chips.is_empty());

    // Inside the Workspaces module view, its stepper controls live cleanly under the breadcrumb.
    model.bar_widget = Some(1);
    let ws_layout = with_pref_layout(settings_layout(model.width, 8000.0, model.page), &model);
    let ws_stepper = ws_layout
        .pref_rows
        .iter()
        .find(|row| row.key == "workspacesShown")
        .expect("workspacesShown stepper");
    let plus = ws_stepper.stepper_plus.expect("stepper plus button");
    let minus = ws_stepper.stepper_minus.expect("stepper minus button");
    assert_eq!(
        settings_hit(&model, plus.cx(), plus.cy()),
        Some(SettingsHit::PrefValue("workspacesShown", 7.0))
    );
    assert_eq!(
        settings_hit(&model, minus.cx(), minus.cy()),
        Some(SettingsHit::PrefValue("workspacesShown", 5.0))
    );
    model.bar_widget = None;

    // Collapsible Animation curves starts collapsed on Windows and expands on toggle.
    model.page = SettingsPage::Windows;
    let win_collapsed = with_pref_layout(settings_layout_for(&model, 8000.0, model.page), &model);
    assert!(!win_collapsed
        .pref_rows
        .iter()
        .any(|row| row.key == "animOpenEasing"));
    model.expanded_sections.push(4);
    let win_open = with_pref_layout(settings_layout_for(&model, 8000.0, model.page), &model);
    assert!(win_open
        .pref_rows
        .iter()
        .any(|row| row.key == "animOpenEasing"));

    model.page = SettingsPage::Search;
    model.search_query = "dock style".to_owned();
    let search_layout = with_pref_layout(
        settings_layout(model.width, model.height, model.page),
        &model,
    );
    let results = search_result_layouts(&model, &search_layout, model.height);
    let row = results
        .iter()
        .find(|row| row.key == "dockStyle")
        .expect("dock style search hit");
    assert_eq!(row.description, "");
    assert_eq!(row.rect.h, 52.0);
}
