// SPDX-License-Identifier: LicenseRef-Unknown
//! Launcher layout, scene and motion tests.

use super::*;

#[test]
fn launcher_layout_stays_bounded_and_selectable_across_sizes() {
    let rows: Vec<LauncherRow> = (0..7)
        .map(|result_index| LauncherRow {
            icon: None,
            thumb: None,
            result_index,
            name: format!("Application {}", result_index + 1),
            comment: "A description long enough to be capped cleanly".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        })
        .collect();
    for (width, height) in [(1280.0, 800.0), (960.0, 600.0), (720.0, 520.0)] {
        let layout = launcher_layout(width, height, &rows);
        assert!(layout.panel.x >= 0.0 && layout.panel.y >= 0.0);
        assert!(layout.panel.right() <= width && layout.panel.bottom() <= height);
        assert_eq!(
            layout.row_rects.len(),
            7.min(layout.row_capacity),
            "{width}x{height}"
        );
        assert!(layout.search.right() <= layout.panel.right());
        assert!(layout.footer.y >= layout.search.bottom());
        for pair in layout.row_rects.windows(2) {
            assert!(pair[0].1.bottom() < pair[1].1.y);
        }
        assert!(layout.row_rects.last().unwrap().1.bottom() <= layout.footer.y);

        let model = LauncherModel {
            width,
            height,
            query: "app".to_owned(),
            mode: LauncherMode::Apps,
            rows: rows.clone(),
            selected_entry: Some(3),
            hover: None,
            pressed: None,
            loading: false,
            error: None,
            total_matches: 7,
            focused: true,
            empty_label: None,
            empty_hint: None,
            armed_power: None,
            wallpaper_picker: None,
            query_cursor: 0,
            query_anchor: 0,
            caret_visible: true,
        };
        assert_eq!(launcher_hit(&model, 0.0, 0.0), LauncherHit::Outside);
        assert_eq!(
            launcher_hit(&model, layout.search.cx(), layout.search.cy()),
            LauncherHit::Panel
        );
        let (entry, rect) = &layout.row_rects[3];
        assert_eq!(
            launcher_hit(&model, rect.cx(), rect.cy()),
            LauncherHit::Entry(*entry)
        );
        let scene = launcher_scene(&model);
        assert!(
            scene.rects.len() >= 7,
            "panel, field, rows and badges missing"
        );
        assert!(scene.texts.iter().any(|text| text.text == "app"));
        // No keyboard-note footer hints at the bottom-left anymore.
        assert!(scene
            .texts
            .iter()
            .all(|text| !text.text.contains("Up/Down navigate")));
    }
}

#[test]
fn launcher_scene_has_explicit_loading_error_and_overflow_states() {
    let base = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: String::new(),
        mode: LauncherMode::Apps,
        rows: Vec::new(),
        selected_entry: None,
        hover: None,
        pressed: None,
        loading: true,
        error: None,
        total_matches: 0,
        focused: false,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let loading = launcher_scene(&base);
    assert!(loading
        .texts
        .iter()
        .any(|text| text.text == "Search apps and settings"));
    assert!(loading
        .texts
        .iter()
        .any(|text| text.text == "Loading applications…"));
    let mut failed = base.clone();
    failed.loading = false;
    failed.error = Some("app directory unavailable".to_owned());
    let error_scene = launcher_scene(&failed);
    assert!(error_scene
        .texts
        .iter()
        .any(|text| text.text.contains("app directory unavailable")));
    let mut empty = failed;
    empty.error = None;
    empty.query = "zzzz".to_owned();
    let empty_scene = launcher_scene(&empty);
    assert!(empty_scene
        .texts
        .iter()
        .any(|text| text.text.contains("No applications match")));

    let long = LauncherModel {
        query: "x".repeat(250),
        rows: vec![LauncherRow {
            icon: None,
            thumb: None,
            result_index: 0,
            name: "A very long application display name that would otherwise overflow every row boundary".to_owned(),
            comment: "An equally long explanatory comment that must not escape the row".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        }],
        selected_entry: Some(0),
        total_matches: 1,
        loading: false,
        error: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
        ..base
    };
    let scene = launcher_scene(&long);
    for text in &scene.texts {
        if text.anchor == TextAnchor::Start {
            let approx = text.text.chars().count() as f32 * text.size * 0.56;
            assert!(approx <= 620.0, "unbounded text {:?}", text.text);
        }
    }
    assert!(scene.texts.iter().any(|text| text.text.contains('…')));
}

#[test]
fn launcher_caret_and_selection_follow_model_state() {
    let mut model = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: "fi".to_owned(),
        mode: LauncherMode::Apps,
        rows: vec![
            LauncherRow {
                icon: None,
                thumb: None,
                result_index: 0,
                name: "Files".to_owned(),
                comment: String::new(),
                glyph: None,
                emoji: None,
                trailing: None,
                header: false,
                selectable: true,
            },
            LauncherRow {
                icon: None,
                thumb: None,
                result_index: 1,
                name: "Firefox".to_owned(),
                comment: String::new(),
                glyph: None,
                emoji: None,
                trailing: None,
                header: false,
                selectable: true,
            },
        ],
        selected_entry: Some(1),
        hover: Some(LauncherHit::Entry(0)),
        pressed: Some(LauncherHit::Entry(0)),
        loading: false,
        error: None,
        total_matches: 2,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 2,
        query_anchor: 0,
        caret_visible: true,
    };
    let scene = launcher_scene(&model);
    let look = LookConfig::default();
    let layout = launcher_layout_for_model(&model, &look);
    let (text_x, _, query_size) = launcher_search_text_metrics(&layout, &look);
    let scale = look.launcher.content_scale;
    let type_px = |v: f32| (v * scale * look.type_scale).round().max(1.);
    let expected_caret = text_x + full_text_width("fi", query_size, 0.0) + type_px(1.0);
    assert!(scene.rects.iter().any(|rect| {
        (rect.x - expected_caret).abs() < 1.0
            && rect.w == type_px(1.5)
            && rect.h == type_px(18.0)
    }));
    // The selected prefix "fi" paints a highlight behind the text.
    let selected_w = full_text_width("fi", query_size, 0.0);
    assert!(scene.rects.iter().any(|rect| {
        (rect.x - text_x).abs() < 1.0
            && (rect.w - selected_w).abs() < 1.0
            && rect.h == type_px(20.0)
    }));
    // Blink phase hides the caret without hiding the selection.
    model.caret_visible = false;
    let hidden_caret = launcher_scene(&model);
    assert!(!hidden_caret.rects.iter().any(|rect| {
        (rect.x - expected_caret).abs() < 1.0
            && rect.w == type_px(1.5)
            && rect.h == type_px(18.0)
    }));
    model.focused = false;
    let unfocused = launcher_scene(&model);
    assert!(unfocused.rects.len() < scene.rects.len());
}

#[test]
fn launcher_mode_tabs_home_back_clear_and_power_chips_are_clickable() {
    let mut model = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: String::new(),
        mode: LauncherMode::Apps,
        rows: Vec::new(),
        selected_entry: None,
        hover: None,
        pressed: None,
        loading: false,
        error: None,
        total_matches: 0,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let layout = launcher_layout_look(
        model.width,
        model.height,
        &model.rows,
        &LookConfig::default(),
        model.mode,
        model.query.is_empty(),
    );
    assert_eq!(layout.mode_tabs.len(), LauncherMode::TABS.len());
    for (mode, rect) in &layout.mode_tabs {
        assert_eq!(
            launcher_hit(&model, rect.cx(), rect.cy()),
            LauncherHit::Mode(*mode)
        );
    }
    assert_eq!(
        launcher_hit(&model, layout.home.cx(), layout.home.cy()),
        LauncherHit::Home
    );
    assert!(layout.back.is_none());
    assert!(layout.clear.is_none());
    assert_eq!(layout.power_chips.len(), LAUNCHER_POWER_CHIPS.len());
    for (action, rect) in &layout.power_chips {
        assert_eq!(
            launcher_hit(&model, rect.cx(), rect.cy()),
            LauncherHit::PowerChip(*action)
        );
    }

    model.mode = LauncherMode::Commands;
    model.query = ">".to_owned();
    let layout = launcher_layout_look(
        model.width,
        model.height,
        &model.rows,
        &LookConfig::default(),
        model.mode,
        model.query.is_empty(),
    );
    let back = layout.back.expect("back button missing outside apps");
    assert_eq!(
        launcher_hit(&model, back.cx(), back.cy()),
        LauncherHit::Back
    );
    let clear = layout.clear.expect("clear button missing with a query");
    assert_eq!(
        launcher_hit(&model, clear.cx(), clear.cy()),
        LauncherHit::Clear
    );
    assert!(layout.power_chips.is_empty());
}

#[test]
fn launcher_layout_applies_width_scale_density_and_mode_bar_preferences() {
    let mut look = LookConfig::default();
    let base = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(!base.mode_tabs.is_empty());
    let base_search_y = base.search.y;

    look.launcher.width = "compact".to_owned();
    let compact = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(compact.panel.w < base.panel.w);
    look.launcher.width = "wide".to_owned();
    let wide = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(wide.panel.w > base.panel.w);

    look.launcher.width = "standard".to_owned();
    look.launcher.content_scale = 1.2;
    let scaled = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(scaled.row_h > base.row_h);
    assert!(scaled.search.h > base.search.h);

    look.launcher.content_scale = 0.8;
    look.launcher.density = "comfortable".to_owned();
    let comfortable = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(comfortable.row_h > base.row_h);

    look.launcher.mode_bar = false;
    let bare = launcher_layout_look(960.0, 600.0, &[], &look, LauncherMode::Apps, true);
    assert!(bare.mode_tabs.is_empty());
    assert!(bare.search.y < base_search_y);
    assert_eq!(bare.home.w, 0.0);
}

#[test]
fn launcher_motion_entrance_selection_slide_and_row_layers_are_springy() {
    let rows: Vec<LauncherRow> = (0..4)
        .map(|result_index| LauncherRow {
            icon: None,
            thumb: None,
            result_index,
            name: format!("Application {}", result_index + 1),
            comment: "A short comment".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        })
        .collect();
    let mut model = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: "app".to_owned(),
        mode: LauncherMode::Apps,
        rows,
        selected_entry: Some(0),
        hover: None,
        pressed: None,
        loading: false,
        error: None,
        total_matches: 4,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let layout = launcher_layout(model.width, model.height, &model.rows);
    let row0_y = layout.row_rects[0].1.y;
    let row2_y = layout.row_rects[2].1.y;
    let snapped = launcher_scene_with_palette(&model, &ThemePalette::default());

    let mut motion = LauncherMotion::new();
    motion.start_open();
    motion.sync(&model, &LookConfig::default());
    let start = motion.snapshot();
    assert_eq!(start.open, 0.0);
    assert_eq!(start.content, 0.0);
    assert_eq!(start.selection_y, row0_y);
    assert!((start.selection_alpha - 1.0).abs() < 1e-4);
    for _ in 0..8 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    assert!(mid.open > 0.0 && mid.open < 1.0);
    assert!(mid.content > 0.0 && mid.content < 1.0);
    let mid_scene = launcher_scene_animated(&model, &ThemePalette::default(), &mid);
    assert_eq!(mid_scene.clear, [0.0; 4]);
    assert_eq!(snapped.clear, [0.0; 4]);
    let panel_mid = &mid_scene.rects[0];
    assert!(panel_mid.w < layout.panel.w && panel_mid.w > layout.panel.w * 0.95);
    assert!(panel_mid.h < layout.panel.h && panel_mid.h > layout.panel.h * 0.95);

    // Selection highlight slides and retargets mid-flight preserving value.
    model.selected_entry = Some(2);
    motion.sync(&model, &LookConfig::default());
    assert_eq!(motion.snapshot().selection_y, row0_y);
    motion.advance(1.0 / 120.0);
    let moving = motion.snapshot().selection_y;
    assert!(moving > row0_y && moving < row2_y);
    model.selected_entry = Some(0);
    motion.sync(&model, &LookConfig::default());
    assert_eq!(motion.snapshot().selection_y, moving);
    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert!((settled.open - 1.0).abs() < 0.01);
    assert!((settled.content - 1.0).abs() < 1e-4);
    assert_eq!(settled.selection_y, row0_y);

    // Row hover layer uses fast effects opacity.
    model.hover = Some(LauncherHit::Entry(1));
    motion.sync(&model, &LookConfig::default());
    motion.advance(1.0 / 120.0);
    let layer = motion.snapshot().layer(1).unwrap();
    assert!(layer > 0.0 && layer < STATE_HOVER);
    let layer_scene = launcher_scene_animated(&model, &ThemePalette::default(), &motion.snapshot());
    let row = layout.row_rects[1].1;
    assert!(layer_scene.rects.iter().any(|rect| {
        (rect.x - row.x).abs() < 1e-4
            && (rect.y - row.y).abs() < 1e-4
            && rect.fill[3] > 0.0
            && rect.fill[3] < STATE_HOVER
    }));
}

#[test]
fn launcher_tab_slide_travels_18pct_and_settles_calmly() {
    let rows: Vec<LauncherRow> = (0..2)
        .map(|result_index| LauncherRow {
            icon: None,
            thumb: None,
            result_index,
            name: format!("Application {}", result_index + 1),
            comment: "A short comment".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        })
        .collect();
    let mut model = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: String::new(),
        mode: LauncherMode::Apps,
        rows,
        selected_entry: Some(0),
        hover: None,
        pressed: None,
        loading: false,
        error: None,
        total_matches: 2,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let look = LookConfig::default();
    let layout = launcher_layout(model.width, model.height, &model.rows);
    let travel = (layout.panel.w * 0.18).max(look.dp(18.0));

    let mut motion = LauncherMotion::new();
    motion.sync(&model, &look);
    assert_eq!(motion.snapshot().content_slide_x, 0.0);

    // Apps -> Commands is one tab forward: the incoming body enters
    // from +travel (18% of the panel width).
    model.mode = LauncherMode::Commands;
    motion.sync(&model, &look);
    let start_x = motion.snapshot().content_slide_x;
    assert!(
        (start_x - travel).abs() < 0.5,
        "entry offset {start_x} != 18% travel {travel}"
    );

    // Calm arrival: still on the entry side after 0.2s (the old spec
    // crossed centre at ~0.19s), overshoot past centre stays under 1%
    // of travel but remains perceptible, and it settles within 1s.
    let mut min_x = start_x;
    let mut x_at_200ms = None;
    for step in 1..=120 {
        motion.advance(1.0 / 120.0);
        let x = motion.snapshot().content_slide_x;
        min_x = min_x.min(x);
        if step == 24 {
            x_at_200ms = Some(x);
        }
    }
    assert!(
        x_at_200ms.is_some_and(|x| x > 0.0),
        "slide crossed centre before 0.2s: {x_at_200ms:?}"
    );
    let overshoot = -min_x;
    assert!(
        overshoot > 0.0 && overshoot < travel * 0.01,
        "overshoot {overshoot}px of {travel}px travel"
    );
    assert!(
        motion.snapshot().content_slide_x.abs() < 0.3,
        "slide not settled after 1s: {}",
        motion.snapshot().content_slide_x
    );

    // Reduced motion path (MotionState snaps after sync): a tab switch
    // lands settled with no outgoing body, never mid-slide.
    let mut reduced = LauncherMotion::new();
    reduced.sync(&model, &look);
    model.mode = LauncherMode::Clipboard;
    reduced.sync(&model, &look);
    reduced.snap();
    let settled = reduced.snapshot();
    assert_eq!(settled.content_slide_x, 0.0);
    assert!(settled.outgoing.is_none());
}
