// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar scene and motion tests.

use super::*;
use super::paint_test_support::*;


#[test]
fn compact_row_is_hit_and_close_and_nav_work() {
    let mut model = SettingsModel::new("test adapter".to_owned());
    model.page = SettingsPage::Bar;
    let layout = settings_layout(model.width, model.height, model.page);
    let row = layout.compact_row.unwrap();
    assert_eq!(
        settings_hit(&model, row.cx(), row.cy()),
        Some(SettingsHit::CompactBar)
    );
    let close = layout.close;
    assert_eq!(
        settings_hit(&model, close.cx(), close.cy()),
        Some(SettingsHit::Close)
    );
    let mut about_model = model.clone();
    about_model.page = SettingsPage::About;
    let about_layout = settings_layout_for(&about_model, about_model.height, SettingsPage::About);
    let about_rect = about_layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::About)
        .unwrap()
        .3;
    assert_eq!(
        settings_hit(&about_model, about_rect.cx(), about_rect.cy()),
        Some(SettingsHit::Nav(SettingsPage::About))
    );
}


#[test]
fn logo_choices_are_named_laid_out_and_hit_testable() {
    let labels: Vec<&str> = LogoColor::ALL.iter().map(|c| c.label()).collect();
    assert_eq!(
        labels,
        vec!["Accent", "Secondary", "Tertiary", "On surface", "Original"]
    );
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    let layout = settings_layout(model.width, model.height, model.page);
    assert_eq!(layout.logo_chips.len(), LogoColor::ALL.len());
    assert!(layout.logo_card.is_some());
    for (choice, rect) in &layout.logo_chips {
        assert!(rect.w >= 80.0, "chip too narrow for its label: {rect:?}");
        assert!(
            rect.right() <= layout.pane.right(),
            "chip overflows the pane: {rect:?}"
        );
        assert_eq!(
            settings_hit(&model, rect.cx(), rect.cy()),
            Some(SettingsHit::Logo(*choice))
        );
    }
    // Chips must not overlap each other.
    for pair in layout.logo_chips.windows(2) {
        assert!(pair[0].1.right() < pair[1].1.x);
    }
    // Minimum window size still lays the chips inside the pane.
    let narrow = settings_layout(720.0, 520.0, SettingsPage::General);
    assert!(narrow
        .logo_chips
        .last()
        .is_some_and(|(_, rect)| rect.right() <= narrow.pane.right()));
    assert!(narrow.logo_chips.iter().all(|(_, rect)| rect.w >= 80.0));
}


#[test]
fn mark_is_drawn_in_bar_and_configure_header() {
    let look = live_look_with_style("island");
    let bar = sample_bar(1280.0, false);
    let anim = BarAnim::snap(&bar);
    let scene = bar_scene_animated_with_look(&bar, &ThemePalette::default(), &anim, &look);
    assert_eq!(
        scene.compact_marks.len(),
        1,
        "bar has no compact launcher glyph"
    );
    let glyph = &scene.compact_marks[0];
    let layout = full_bar_layout(&bar, &look, 0.0, None);
    let start = layout.start.expect("start module missing");
    assert_eq!(glyph.tint, ThemePalette::default().primary);
    assert!(
        (glyph.x + glyph.height * Scene::compact_mark_aspect() * 0.5 - start.cx()).abs()
            < 0.01
    );
    assert_eq!(
        scene.marks.len(),
        0,
        "full mark should not crowd the launcher pill"
    );

    let mut model = SettingsModel::new("adapter".to_owned());
    for page in [
        SettingsPage::General,
        SettingsPage::Bar,
        SettingsPage::About,
    ] {
        model.page = page;
        let scene = settings_scene(&model);
        assert!(!scene.marks.is_empty(), "{page:?} has no mark");
    }
}


#[test]
fn matugen_palette_roles_drive_bar_settings_and_launcher_scenes() {
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface": "#102030",
        "on_surface": "#f0e0d0",
        "on_surface_variant": "#c0d0e0",
        "surface_container_lowest": "#010203",
        "surface_container_low": "#111213",
        "surface_container": "#212223",
        "surface_container_high": "#313233",
        "surface_container_highest": "#414243",
        "outline": "#515253",
        "outline_variant": "#616263",
        "primary": "#a1b2c3",
        "on_primary": "#d1e2f3",
        "primary_container": "#718293",
        "on_primary_container": "#fafafa",
        "error": "#ff0000",
        "scrim": "#020408"
    }));
    let palette = Palette::from_theme(&theme);

    let look = live_look_with_style("island");
    let glass = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let mut bar = sample_bar(1280.0, false);
    bar.clock = Some(BarClock {
        hour: "09".to_owned(),
        minute: "41".to_owned(),
        day: "Fri 18 Dec".to_owned(),
        ..BarClock::default()
    });
    let anim = BarAnim::snap_with_look(&bar, &look);
    let scene = bar_scene_animated_with_look(&bar, &theme, &anim, &look);
    assert_eq!(scene.rects[0].fill, glass.container);
    assert_eq!(scene.compact_marks[0].tint, theme.primary);
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "09" && text.color == palette.on_surface));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Fri 18 Dec" && text.color == palette.on_surface_variant));
    let layout = full_bar_layout(&bar, &look, 0.0, None);
    let active = layout
        .slots
        .iter()
        .find(|slot| slot.focused)
        .expect("focused slot missing");
    let active_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - active.slot.x).abs() < 1e-4
                && (rect.y - active.slot.y).abs() < 1e-4
                && (rect.w - active.slot.w).abs() < 1e-4
                && (rect.h - active.slot.h).abs() < 1e-4
        })
        .expect("active workspace rect missing");
    assert_eq!(active_rect.fill, palette.primary);

    let mut model = SettingsModel::new("adapter".to_owned());
    for page in [
        SettingsPage::General,
        SettingsPage::Bar,
        SettingsPage::About,
    ] {
        model.page = page;
        let scene = settings_scene_with_palette(&model, &theme);
        assert_eq!(scene.clear, palette.container);
        assert_eq!(scene.rects[0].fill, palette.container_low);
        assert!(!scene.texts.is_empty());
    }
    model.page = SettingsPage::General;
    let settings = settings_scene_with_palette(&model, &theme);
    assert!(settings
        .rects
        .iter()
        .any(|rect| rect.fill == palette.container_high));
    assert!(settings
        .texts
        .iter()
        .any(|text| text.text == "LOGO COLOUR" && text.color == palette.primary));
    assert!(settings
        .rects
        .iter()
        .any(|rect| rect.fill == palette.secondary_container));

    let launcher = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: "app".to_owned(),
        mode: LauncherMode::Apps,
        rows: vec![LauncherRow {
            icon: None,
            result_index: 0,
            name: "Applications".to_owned(),
            comment: "Browse installed apps".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        }],
        selected_entry: Some(0),
        hover: None,
        pressed: None,
        loading: false,
        error: Some("app directory unavailable".to_owned()),
        total_matches: 1,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
    };
    let scene = launcher_scene_with_palette(&launcher, &theme);
    assert_eq!(scene.clear, [0.0; 4]);
    assert_eq!(scene.rects[0].fill, palette.container);
    assert!(scene
        .rects
        .iter()
        .any(|rect| rect.fill == palette.container_high));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text.contains("app directory unavailable")
            && text.color == palette.error));
}


#[test]
fn bar_compact_glyph_and_preview_follow_mark_tint() {
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "primary": "#a1b2c3",
        "on_surface": "#f0e0d0",
    }));
    let look = live_look_with_style("island");
    let mut bar = sample_bar(1280.0, true);
    bar.mark_tint = theme.logo_tint(LogoColor::Accent);
    let anim = BarAnim::snap(&bar);
    let bar_scene = bar_scene_animated_with_look(&bar, &theme, &anim, &look);
    assert_eq!(bar_scene.compact_marks.len(), 1);
    assert_eq!(bar_scene.compact_marks[0].tint, theme.primary);

    bar.mark_tint = theme.logo_tint(LogoColor::Original);
    let original = bar_scene_animated_with_look(&bar, &theme, &anim, &look);
    // No explicit tint: the mark draws in the accent in every style, as
    // Lucid's start mark does (the full bar's shipped behaviour).
    assert_eq!(original.compact_marks[0].tint, theme.primary);

    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::Bar;
    model.mark_tint = Some(theme.secondary);
    let preview = settings_scene_with_palette(&model, &theme);
    let glyph = preview
        .compact_marks
        .first()
        .expect("bar preview glyph missing");
    assert_eq!(glyph.tint, theme.secondary);
}


#[test]
fn state_layers_use_m3_tokens_and_matching_content_colours() {
    let palette = Palette::default();
    assert_eq!(palette.state_hover(), with_alpha(palette.on_surface, 0.08));
    assert_eq!(
        palette.state_pressed(),
        with_alpha(palette.on_surface, 0.10)
    );

    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    let layout = settings_layout(model.width, model.height, model.page);
    let wallpaper = layout.wallpaper.unwrap();
    model.hover = Some(SettingsHit::WallpaperNext);
    let scene = settings_scene(&model);
    assert!(scene.rects.iter().any(|item| {
        (item.x - wallpaper.next.x).abs() < 1e-4
            && (item.y - wallpaper.next.y).abs() < 1e-4
            && item.fill == with_alpha(palette.on_primary, 0.08)
    }));

    let active_nav = layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::General)
        .unwrap()
        .3;
    model.hover = Some(SettingsHit::Nav(SettingsPage::General));
    let scene = settings_scene(&model);
    assert!(scene.rects.iter().any(|item| {
        (item.x - active_nav.x).abs() < 1e-4
            && (item.y - active_nav.y).abs() < 1e-4
            && item.fill == with_alpha(palette.on_secondary_container, 0.08)
    }));
}


#[test]
fn bar_motion_hover_press_and_workspace_focus_animate_and_settle() {
    let workspaces = sample_workspaces();
    let mut motion = BarMotion::new();
    motion.sync(&workspaces, None, None);
    assert!(!motion.is_animating());

    motion.sync(&workspaces, Some(BarHit::Launcher), None);
    assert!(motion.is_animating());
    motion.advance(1.0 / 120.0);
    let mid = motion.snapshot();
    assert!(mid.launcher.layer > 0.0 && mid.launcher.layer < STATE_HOVER);
    assert_eq!(mid.launcher.press, 0.0);
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let hover = motion.snapshot();
    assert!((hover.launcher.layer - STATE_HOVER).abs() < 1e-4);
    assert_eq!(hover.launcher.press, 0.0);

    motion.sync(&workspaces, Some(BarHit::Launcher), Some(BarHit::Launcher));
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let pressed = motion.snapshot();
    assert!((pressed.launcher.press - 1.0).abs() < 0.02);
    assert!((pressed.launcher.layer - STATE_PRESSED).abs() < 1e-4);
    let look = live_look_with_style("island");
    let model = sample_bar(1280.0, false);
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let start = layout.start.expect("start module missing");
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &pressed, &look);
    let brand = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - start.x).abs() < 1e-4
                && (rect.y - start.y).abs() < 1e-4
                && (rect.w - start.w).abs() < 1e-4
                && (rect.h - start.h).abs() < 1e-4
        })
        .expect("start pill missing");
    assert_eq!(brand.fill[3], look.glass_alpha);
    let glyph = &scene.compact_marks[0];
    let resting = bar_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &BarAnim::snap(&model),
        &look,
    );
    let resting_glyph = resting.compact_marks[0].height;
    assert!(
        glyph.height < resting_glyph,
        "pressed glyph should squash: {} !< {}",
        glyph.height,
        resting_glyph
    );

    // Partial press produces an in-between glyph scale (real spring morph).
    let mut halfway = pressed.clone();
    halfway.launcher.press = 0.5;
    let halfway_scene =
        bar_scene_animated_with_look(&model, &ThemePalette::default(), &halfway, &look);
    let halfway_glyph = halfway_scene.compact_marks[0].height;
    assert!(glyph.height < halfway_glyph && halfway_glyph < resting_glyph);

    // Releasing returns through the spatial spring, preserving motion.
    motion.sync(&workspaces, Some(BarHit::Launcher), None);
    motion.advance(1.0 / 120.0);
    let releasing = motion.snapshot();
    assert!(releasing.launcher.press < pressed.launcher.press);
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    assert!(!motion.is_animating());
    assert_eq!(motion.snapshot().launcher.press, 0.0);

    // Workspace focus morphs width and colour independently.
    let first_focused = WorkspaceBar {
        workspaces: vec![
            BarWorkspace {
                id: 1,
                focused: true,
                occupied: true,
            },
            BarWorkspace {
                id: 2,
                focused: false,
                occupied: true,
            },
        ],
        hidden: 0,
    };
    let second_focused = WorkspaceBar {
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
        ],
        hidden: 0,
    };
    let mut ws_motion = BarMotion::new();
    ws_motion.sync(&first_focused, None, None);
    assert!(!ws_motion.is_animating());
    ws_motion.sync(&second_focused, None, None);
    assert!(ws_motion.is_animating());
    for _ in 0..10 {
        ws_motion.advance(1.0 / 120.0);
    }
    let ws_mid = ws_motion.snapshot();
    let one = ws_mid.workspaces.iter().find(|w| w.id == 1).unwrap();
    let two = ws_mid.workspaces.iter().find(|w| w.id == 2).unwrap();
    assert!(one.focus < 1.0 && one.focus > 0.0);
    assert!(two.focus > 0.0 && two.focus < 1.0);
    assert!(one.color < 1.0 && one.color > 0.0);
    assert!(two.color > 0.0 && two.color < 1.0);
    for _ in 0..600 {
        if !ws_motion.is_animating() {
            break;
        }
        ws_motion.advance(1.0 / 120.0);
    }
    let ws_settled = ws_motion.snapshot();
    let one = ws_settled.workspaces.iter().find(|w| w.id == 1).unwrap();
    let two = ws_settled.workspaces.iter().find(|w| w.id == 2).unwrap();
    assert!(one.focus.abs() < 0.01 && one.color.abs() < 1e-4);
    assert!((two.focus - 1.0).abs() < 0.01 && (two.color - 1.0).abs() < 1e-4);
    assert!(!ws_motion.is_animating());
}

