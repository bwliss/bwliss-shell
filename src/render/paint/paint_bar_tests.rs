// SPDX-License-Identifier: LicenseRef-Unknown
//! Bar scene and motion tests.

use super::paint_test_support::*;
use super::*;

#[test]
fn bar_preview_and_close_and_nav_work() {
    let mut model = SettingsModel::new("test adapter".to_owned());
    model.page = SettingsPage::Bar;
    let layout = settings_layout(model.width, model.height, model.page);
    let preview = layout.preview.unwrap();
    assert!(preview.w > 0.0 && preview.h > 0.0);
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
    model.page = SettingsPage::Appearance;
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
    let narrow = settings_layout(720.0, 520.0, SettingsPage::Appearance);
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
        (glyph.x + glyph.height * Scene::compact_mark_aspect() * 0.5 - start.cx()).abs() < 0.01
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
        // Transparent clear: glass comes from the pane fill below, so
        // the compositor frosts behind Configure System.
        assert_eq!(scene.clear, [0.0; 4]);
        let glass_palette = Palette::from_theme_with_glass(&theme, model.pref_look.glass_alpha);
        assert_eq!(
            scene.rects[0].fill,
            with_alpha(
                glass_palette.container_low,
                0.76 + 0.18 * model.pref_look.glass_alpha
            )
        );
        assert!(!scene.texts.is_empty());
    }
    model.page = SettingsPage::Appearance;
    let settings = settings_scene_with_palette(&model, &theme);
    assert!(settings
        .rects
        .iter()
        .any(|rect| rect.fill == palette.container_high));
    assert!(settings
        .texts
        .iter()
        .any(|text| text.text == "LIVE PALETTE" && text.color == palette.primary));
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
            thumb: None,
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
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let scene = launcher_scene_with_palette(&launcher, &theme);
    assert_eq!(scene.clear, [0.0; 4]);
    let launcher_glass = Palette::from_theme_with_glass(&theme, LookConfig::default().glass_alpha);
    assert_eq!(scene.rects[0].fill, launcher_glass.container);
    assert!(scene
        .rects
        .iter()
        .any(|rect| rect.fill == launcher_glass.with_blur(launcher_glass.container_high)));
    assert!(
        scene
            .texts
            .iter()
            .any(|text| text.text.contains("app directory unavailable")
                && text.color == palette.error)
    );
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
    model.pref_look.bar.show_start = true;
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
    assert_eq!(
        palette.state_hover(),
        with_alpha(palette.on_surface, STATE_HOVER)
    );
    assert_eq!(
        palette.state_pressed(),
        with_alpha(palette.on_surface, STATE_PRESSED)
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
            && item.fill == with_alpha(palette.on_primary, STATE_HOVER)
    }));

    model.hover = None;
    model.page = SettingsPage::Appearance;
    let layout = settings_layout(model.width, model.height, model.page);
    let active_nav = layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::Appearance)
        .unwrap()
        .3;
    model.hover = Some(SettingsHit::Nav(SettingsPage::Appearance));
    let scene = settings_scene(&model);
    assert!(scene.rects.iter().any(|item| {
        (item.x - active_nav.x).abs() < 1e-4
            && (item.y - active_nav.y).abs() < 1e-4
            && item.fill == with_alpha(palette.on_secondary_container, STATE_HOVER)
    }));
}

#[test]
fn bar_media_switch_animates_width_with_slight_overshoot() {
    let look = live_look_with_style("full");
    let first = BarMedia {
        player: "player-a".to_owned(),
        status: PlaybackState::Playing,
        title: "Under Your Spell".to_owned(),
        artist: String::new(),
    };
    let second = BarMedia {
        player: "player-b".to_owned(),
        status: PlaybackState::Paused,
        title: "El Alma Que Te Trajo".to_owned(),
        artist: String::new(),
    };
    let spec_first = full_media_spec(&look, &first);
    let spec_second = full_media_spec(&look, &second);
    // The measured title width is the real (widget-shared) advance, wider
    // than the generic estimate that used to crowd the play button.
    let natural = media_text_width(&first.title, spec_first.title_size);
    let estimate = full_text_width(&first.title, spec_first.title_size, 0.0);
    assert!(natural > estimate, "{natural} !> {estimate}");
    assert!(spec_second.title_w > spec_first.title_w + 10.0);

    let mut motion = BarMotion::new();
    motion.sync_media(Some(&first), &look);
    assert_eq!(motion.snapshot().media_width_delta, 0.0);

    // Switching players: delta starts at the previous width difference
    // and eases to zero, overshooting slightly past the new width.
    motion.sync_media(Some(&second), &look);
    let start_delta = motion.snapshot().media_width_delta;
    assert!(
        (start_delta - (spec_first.title_w - spec_second.title_w)).abs() < 0.5,
        "start delta {start_delta}"
    );
    let mut overshot = false;
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
        if motion.snapshot().media_width_delta > 0.0 {
            overshot = true;
        }
    }
    assert!(overshot, "default-spatial ease should overshoot slightly");
    assert_eq!(motion.snapshot().media_width_delta, 0.0);

    // Same player/title again: no new animation.
    motion.sync_media(Some(&second), &look);
    assert!(!motion.media_delta.is_animating());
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
    let i = FullModuleKey::Start as usize;
    assert!(mid.module_growth[i] > 0.0 && mid.module_growth[i] < 1.0);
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
    let grow = bar_hover_grow_px(&look);
    let brand = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - (start.x - grow).max(0.0)).abs() < 1e-4
                && (rect.y - start.y).abs() < 1e-4
                && (rect.w - (start.w + 2.0 * grow)).abs() < 1e-4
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

#[test]
fn bar_battery_clock_and_media_title_use_rounded_bold_face() {
    let look = live_full_look();
    let model = live_full_model();
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);

    let battery = scene
        .texts
        .iter()
        .find(|t| t.text == "98")
        .expect("battery level text missing");
    assert_eq!(battery.family, FontFamily::Display);
    assert_eq!(battery.weight, BAR_ROUNDED_TEXT_WEIGHT);
    assert_eq!(battery.anchor, TextAnchor::Center);

    for token in ["3", "09", ":"] {
        let text = scene
            .texts
            .iter()
            .find(|t| t.text == token && t.family == FontFamily::Display)
            .unwrap_or_else(|| panic!("rounded clock token {token} missing"));
        assert_eq!(text.weight, BAR_ROUNDED_TEXT_WEIGHT);
        assert_eq!(text.anchor, TextAnchor::Start);
    }
    let pm = scene
        .texts
        .iter()
        .find(|t| t.text == "PM" && t.family == FontFamily::Display)
        .expect("rounded AM/PM missing");
    assert_eq!(pm.weight, 700);
    // AM/PM shares the digits' baseline: its line-box top sits exactly
    // one baseline-rise (1.26em of the size delta) below the hour's top,
    // instead of floating line-box-centred above the time.
    let hour = scene
        .texts
        .iter()
        .find(|t| t.text == "3" && t.family == FontFamily::Display)
        .expect("hour token missing");
    let stacked = look.bar.clock_style == "stacked";
    let main_size = look.bar_fs(if stacked { 12.0 } else { 13.5 });
    let small_size = look.bar_fs(12.0);
    let expected_rise = (main_size - small_size) * 1.26;
    assert!(
        (pm.y - hour.y - expected_rise).abs() < 0.05,
        "AM/PM top {} vs hour top {}: expected rise {expected_rise}",
        pm.y,
        hour.y
    );
    let date = scene
        .texts
        .iter()
        .find(|t| t.text == "12/18/26")
        .expect("clock date missing");
    assert_eq!(date.family, FontFamily::Display);

    let title = scene
        .texts
        .iter()
        .find(|t| t.text == "yes, and?" && t.family == FontFamily::Display)
        .expect("rounded media title missing");
    assert_eq!(title.weight, BAR_MEDIA_TITLE_WEIGHT);
    assert_eq!(BAR_MEDIA_TITLE_WEIGHT, BAR_ROUNDED_TEXT_WEIGHT);
}

#[test]
fn workspace_wheel_focus_moves_lit_pill_under_stationary_hover() {
    let look = live_full_look();
    let focused = |id: u32| WorkspaceBar {
        workspaces: (1..=3)
            .map(|i| BarWorkspace {
                id: i,
                focused: i == id,
                occupied: true,
            })
            .collect(),
        hidden: 0,
    };
    let mut motion = BarMotion::new();
    motion.sync_with_look(&focused(1), Some(BarHit::Workspace(1)), None, &look);
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let metrics = full_workspace_metrics(&look);
    assert_eq!(motion.snapshot().lit_slot, Some(0));

    // Wheel step with the pointer parked on slot 1: focus moves to slot 2
    // and the lit pill must follow focus, not stay under the pointer.
    motion.sync_with_look(&focused(2), Some(BarHit::Workspace(1)), None, &look);
    assert!(motion.is_animating());
    let started = motion.snapshot();
    assert_eq!(
        started.lit_slot,
        Some(1),
        "wheel switch pins lit to the focused slot"
    );
    assert_eq!(started.grow_slot, Some(1));

    for _ in 0..10 {
        motion.sync_with_look(&focused(2), Some(BarHit::Workspace(1)), None, &look);
        motion.advance(1.0 / 120.0);
    }
    let pill = motion.snapshot().pill.expect("pill missing mid-switch");
    assert!(
        pill.x > 1.0,
        "pill should be stretching toward slot 2: {pill:?}"
    );
    assert!(
        pill.w > metrics.cell_size,
        "pill should span between slots mid-switch: {pill:?}"
    );

    for _ in 0..600 {
        motion.sync_with_look(&focused(2), Some(BarHit::Workspace(1)), None, &look);
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert_eq!(settled.lit_slot, Some(1));
    let pill = settled.pill.expect("pill missing after switch");
    assert!(
        (pill.x - metrics.cell_size).abs() < 0.5,
        "pill should settle on slot 2: {pill:?}"
    );

    // Moving the pointer to another slot hands lit back to hover.
    motion.sync_with_look(&focused(2), Some(BarHit::Workspace(3)), None, &look);
    assert_eq!(motion.snapshot().lit_slot, Some(2));

    // Wheel back under the parked pointer pins lit to focus again.
    motion.sync_with_look(&focused(1), Some(BarHit::Workspace(3)), None, &look);
    assert_eq!(motion.snapshot().lit_slot, Some(0));
}

#[test]
fn clock_weekday_and_date_keep_their_gap_in_all_formats() {
    let mut look = live_full_look();
    look.bar.clock_style = "inline".to_owned();
    look.bar.clock_show_date = true;
    look.bar.clock_24h = false;
    let size = look.bar_fs(12.5);

    for (day, date) in [
        ("Wed", "23"),
        ("Wed", "23 Dec"),
        ("Wed,", "12/23"),
        ("", "12/23/26"),
    ] {
        let mut model = live_full_model();
        model.clock = Some(BarClock {
            hour: "1".to_owned(),
            minute: "48".to_owned(),
            ampm: "PM".to_owned(),
            day: day.to_owned(),
            date: date.to_owned(),
            ..BarClock::default()
        });
        let clock = model.clock.as_ref().unwrap();
        if day.is_empty() {
            assert_eq!(clock_day_advance(&look, clock, size), 0.0);
            continue;
        }
        let advance = clock_day_advance(&look, clock, size);
        let measured =
            glint::desktop_widgets::text_width(day, size, 700) + 0.2 * day.chars().count() as f32;
        assert!(
            advance >= measured + look.bar_dp(3.0) - 0.01,
            "{day}: advance {advance} leaves less than the 3dp gap over measured width {measured}"
        );
        assert!(
            advance >= full_text_width(day, size, 0.2) + look.bar_dp(3.0) - 0.01,
            "{day}: advance {advance} regressed below the old estimate"
        );
        assert!(
            (clock_date_width(&look, clock) - (advance + full_text_width(date, size, 0.2)) - 0.0)
                .abs()
                < 0.01,
            "{day} {date}: layout width and paint advance diverge"
        );

        let anim = BarAnim::snap_with_look(&model, &look);
        let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);
        let day_text = scene
            .texts
            .iter()
            .find(|t| t.text == day && t.family == FontFamily::Display)
            .unwrap_or_else(|| panic!("weekday text {day} missing"));
        let date_text = scene
            .texts
            .iter()
            .find(|t| t.text == date && t.family == FontFamily::Display)
            .unwrap_or_else(|| panic!("date text {date} missing"));
        assert!(
            ((date_text.x - day_text.x) - advance).abs() < 0.01,
            "{day} {date}: painted gap {} != helper advance {advance}",
            date_text.x - day_text.x
        );
    }
}

#[test]
fn media_marquee_title_uses_rounded_bold_face() {
    let look = live_full_look();
    let mut model = live_full_model();
    let media = model.media.as_mut().unwrap();
    media.status = PlaybackState::Playing;
    media.title = "A song title far too long for the media capsule".to_owned();

    let mut motion = BarMotion::new();
    motion.sync_with_look(&model.workspaces, None, None, &look);
    motion.sync_media(model.media.as_ref(), &look);
    let mut anim = motion.snapshot();
    assert!(anim.media_marquee_segment > 0.0, "marquee did not start");
    // One full lap puts the second copy inside the slot without sleeping
    // for the hold + scroll delay.
    anim.media_marquee_offset = (anim.media_marquee_segment - 1.0).max(0.0);

    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);
    let copies: Vec<_> = scene
        .texts
        .iter()
        .filter(|t| t.text.contains("A song title far too long"))
        .collect();
    assert_eq!(copies.len(), 2, "marquee draws two scrolling copies");
    for copy in copies {
        assert_eq!(copy.family, FontFamily::Display);
        assert_eq!(copy.weight, BAR_MEDIA_TITLE_WEIGHT);
        assert!(
            copy.fade_right.is_some(),
            "marquee copy must fade at the slot edge"
        );
    }
}

#[test]
fn bar_fallback_clock_uses_rounded_bold_face() {
    let look = live_full_look();
    let mut model = live_full_model();
    model.clock = None;
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);

    let time = scene
        .texts
        .iter()
        .find(|t| t.text == "15:09")
        .expect("fallback clock missing");
    assert_eq!(time.family, FontFamily::Display);
    assert_eq!(time.weight, BAR_ROUNDED_TEXT_WEIGHT);
    assert_eq!(time.anchor, TextAnchor::Center);
}

#[test]
fn power_battery_icon_fill_morphs_between_charged_and_discharging() {
    let mut look = live_full_look();
    look.bar.show_power = true;
    let mut model = live_full_model();
    model.status.battery = Some(BarBattery::High);
    model.status.battery_percent = Some(70);

    // Start fully filled (charging), then retarget to the outlined tier.
    let mut motion = BarMotion::new();
    motion.sync_with_look(&model.workspaces, None, None, &look);
    motion.sync_battery(Some(BarBattery::Charging), Some(70), &look);
    motion.snap();
    assert_eq!(motion.snapshot().battery_icon_fill, 1.0);

    motion.sync_battery(model.status.battery, model.status.battery_percent, &look);
    assert!(motion.advance(0.05));
    let anim = motion.snapshot();
    let mid = anim.battery_icon_fill;
    assert!(mid > 0.0 && mid < 1.0, "mid battery fill {mid}");
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);
    let icon = scene
        .texts
        .iter()
        .find(|text| text.text == "battery_5_bar")
        .expect("power battery icon missing");
    assert!((icon.icon_fill.unwrap() - mid).abs() < 1e-4);
    assert!(!icon.symbol_filled);

    // Settles exactly to the outlined target.
    assert!(motion.advance(1.0) || !motion.is_animating());
    let settled = motion.snapshot();
    assert_eq!(settled.battery_icon_fill, 0.0);
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &settled, &look);
    let icon = scene
        .texts
        .iter()
        .find(|text| text.text == "battery_5_bar")
        .unwrap();
    assert_eq!(icon.icon_fill, Some(0.0));

    // Static snapshots keep the exact filled state for charging / >=95%.
    let mut full = live_full_model();
    full.status.battery = Some(BarBattery::Full);
    full.status.battery_percent = Some(98);
    let snap = BarAnim::snap_with_look(&full, &look);
    assert_eq!(snap.battery_icon_fill, 1.0);
    let scene = bar_scene_animated_with_look(&full, &ThemePalette::default(), &snap, &look);
    let icon = scene
        .texts
        .iter()
        .find(|text| text.text == "battery_full")
        .unwrap();
    assert_eq!(icon.icon_fill, Some(1.0));

    // Reduced motion / zero motion scale retargets in a single frame.
    look.motion_scale = 0.0;
    let mut reduced = BarMotion::new();
    reduced.sync_battery(Some(BarBattery::Charging), Some(50), &look);
    assert_eq!(reduced.snapshot().battery_icon_fill, 1.0);
    assert!(!reduced.is_animating());
}

#[test]
fn workspace_numbers_use_bolder_round_flex_axes() {
    let look = live_look_with_style("full");
    let mut bar = sample_bar(1280.0, false);
    bar.hover = Some(BarHit::Workspaces);
    let anim = BarAnim::snap_with_look(&bar, &look);
    let scene = bar_scene_animated_with_look(&bar, &ThemePalette::default(), &anim, &look);
    let numbers: Vec<_> = scene
        .texts
        .iter()
        .filter(|text| text.text.chars().all(|ch| ch.is_ascii_digit()) && text.size >= 8.0)
        .collect();
    assert!(!numbers.is_empty(), "no workspace digits painted");
    assert!(
        numbers.iter().any(|text| {
            text.weight == 900
                && text.family == FontFamily::Display
                && (text.rond - 100.0).abs() < 1e-6
        }),
        "workspace numbers must request Display wght 900 + ROND 100: {numbers:?}"
    );
}

#[test]
fn volume_level_centres_with_the_filled_icon() {
    let look = live_look_with_style("full");
    let size = look.bar_fs(12.0).max(1.0);
    let cy = 18.0_f32;
    let text_top = volume_level_text_y(cy, size);
    assert!(
        text_top > text_vcenter(cy, size),
        "digits need the optical downward nudge"
    );
    assert!((text_top - text_vcenter(cy + size * 0.10, size)).abs() < 1e-6);

    let mut model = sample_bar(1280.0, false);
    model.status.audio = Some(BarAudio::Normal);
    model.status.audio_percent = Some(40);
    let layout = full_bar_layout(&model, &look, 0.0, None);
    let volume = layout
        .system_parts
        .iter()
        .find(|part| matches!(part.kind, SystemPartKind::Volume { .. }))
        .expect("volume icon part");
    let level = layout
        .system_parts
        .iter()
        .find(|part| matches!(part.kind, SystemPartKind::VolumeLevel { .. }))
        .expect("volume level part");
    assert!(volume.group.contains(level.rect.cx(), level.rect.cy()));
    assert!(volume.group.right() >= level.rect.right() - 0.01);
    let anim = BarAnim::snap_with_look(&model, &look);
    let scene = bar_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);
    let icon = scene
        .texts
        .iter()
        .find(|text| text.text == "volume_up")
        .expect("volume glyph");
    let digits = scene
        .texts
        .iter()
        .find(|text| text.text == "40")
        .expect("volume level");
    let icon_center = icon.y + icon.size * 0.5;
    let digits_line_center = digits.y + digits.size * 1.32 * 0.5;
    let optical_center = digits_line_center - digits.size * 0.10;
    assert!(
        (icon_center - optical_center).abs() < 0.01,
        "icon centre {icon_center} vs digits optical centre {optical_center}"
    );
}

#[test]
fn media_styles_use_distinct_bar_faces() {
    let mut look = live_look_with_style("island");
    let mut model = sample_bar(1280.0, false);
    model.media = Some(BarMedia {
        player: "fixture".into(),
        status: PlaybackState::Playing,
        title: "Test track".into(),
        artist: "".into(),
    });
    model.media_progress = 0.25;
    let theme = ThemePalette::default();
    let palette = Palette::from_theme(&theme);

    look.bar.media_style = "disc".into();
    let disc = bar_scene_animated_with_look(&model, &theme, &BarAnim::snap(&model), &look);
    assert!(disc
        .rects
        .iter()
        .any(|rect| matches!(rect.mask, glint::render::RectMask::RingArc { .. })));
    assert!(!disc.texts.iter().any(|text| text.text == "skip_next"));

    look.bar.media_style = "progress".into();
    let progress = bar_scene_animated_with_look(&model, &theme, &BarAnim::snap(&model), &look);
    assert!(!progress
        .rects
        .iter()
        .any(|rect| matches!(rect.mask, glint::render::RectMask::RingArc { .. })));
    assert!(progress
        .rects
        .iter()
        .any(|rect| rect.fill == with_alpha(palette.primary, 0.28)));

    look.bar.media_play_button = false;
    look.bar.media_style = "controls".into();
    let controls = bar_scene_animated_with_look(&model, &theme, &BarAnim::snap(&model), &look);
    for glyph in ["skip_previous", "pause", "skip_next"] {
        assert!(controls.texts.iter().any(|text| text.text == glyph));
    }
}
