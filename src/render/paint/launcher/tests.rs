// SPDX-License-Identifier: LicenseRef-Unknown
//! Unit tests for launcher layout, hit testing and scene painting.

use super::*;

fn row(
    result_index: usize,
    name: &str,
    comment: &str,
    glyph: Option<&str>,
    header: bool,
) -> LauncherRow {
    LauncherRow {
        result_index,
        name: name.to_owned(),
        comment: comment.to_owned(),
        icon: None,
        glyph: glyph.map(str::to_owned),
        emoji: None,
        trailing: None,
        header,
        selectable: !header,
    }
}

fn sample_model(rows: Vec<LauncherRow>, selected_entry: Option<usize>) -> LauncherModel {
    LauncherModel {
        width: 960.0,
        height: 600.0,
        query: String::new(),
        mode: LauncherMode::Apps,
        rows,
        selected_entry,
        hover: None,
        pressed: None,
        loading: false,
        error: None,
        total_matches: 7,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
    }
}

#[test]
fn scroll_view_and_overflow_layout_keep_selected_row_visible_and_hittable() {
    let rows = vec![
        row(0, "Frequent", "", None, true),
        row(1, "One line", "", None, false),
        row(2, "Two lines", "A comment", None, false),
        row(3, "4", "2+2", Some(CALC_GLYPH), false),
        row(4, "Two lines", "A comment", None, false),
        row(5, "One line", "", None, false),
        row(6, "Selected target", "A comment", None, false),
        row(7, "All apps", "", None, true),
        row(8, "Another app", "", None, false),
    ];
    let look = LookConfig::default();
    let metrics = LauncherRowMetrics::from_look(&look);
    assert_eq!(launcher_row_height(&rows[0], &look), metrics.row_header);
    assert_eq!(launcher_row_height(&rows[1], &look), metrics.row_one);
    assert_eq!(launcher_row_height(&rows[2], &look), metrics.row_two);
    assert_eq!(launcher_row_height(&rows[3], &look), metrics.row_calc);
    assert!(metrics.row_calc > metrics.row_two);
    assert!(metrics.row_two > metrics.row_one);

    let view = launcher_scroll_view(&rows, &look, 130.0, Some(6), 0.0, 0);
    assert!(view.offset > 0.0);
    assert!(view.max_offset > 0.0);
    assert!(view.visible.iter().any(|(index, _)| *index == 6));
    assert!(view.visible.windows(2).all(|pair| {
        pair[0].1.bottom() <= pair[1].1.y + 0.001
    }));
    for (index, rect) in &view.visible {
        assert!(
            rect.y >= -0.01,
            "visible row {index} starts above viewport: {}",
            rect.y
        );
        assert!(
            rect.bottom() <= 130.0 + 0.01,
            "visible row {index} escapes viewport: {}",
            rect.bottom()
        );
        assert!((rect.h - launcher_row_height(&rows[*index], &look)).abs() < 0.01);
    }
    let bars = view.scrollbar.expect("scrollbar missing");
    assert!(bars.offset > 0.0);
    assert!(bars.thumb_y >= 0.0);
    assert!(bars.thumb_y + bars.thumb_h <= bars.track_h + 0.001);
    // Scrolling back to the top reverses cleanly.
    let top = launcher_scroll_view(&rows, &look, 130.0, Some(0), view.offset, 0);
    assert_eq!(top.offset, 0.0);
    assert_eq!(top.visible.first().map(|(index, _)| *index), Some(0));
    let capped = launcher_scroll_view(&rows, &look, 130.0, Some(6), 0.0, 2);
    assert!(capped.visible.len() <= 2);
    assert!(capped.visible.iter().any(|(index, _)| *index == 6));

    let mut model = sample_model(rows.clone(), Some(6));
    model.height = 420.0;
    let layout = launcher_layout_for_model(&model, &look);
    assert!(layout.scroll_offset > 0.0);
    assert!(layout.max_scroll > 0.0);
    assert!((layout.viewport_height - launcher_list_viewport_height(420.0, &look)).abs() < 0.01);
    assert!(layout.row_rects.iter().any(|(index, _)| *index == 6));
    assert!(layout.visible_start <= 6 && layout.visible_end > 6);
    for (index, rect) in &layout.row_rects {
        assert!(
            rect.y >= layout.mode_bar.bottom() - 0.01,
            "row {index} overlaps head: {}",
            rect.y
        );
        assert!(
            rect.bottom() <= layout.search.y + 0.01,
            "row {index} overlaps search/footer: {}",
            rect.bottom()
        );
        assert!(rect.x >= layout.panel.x && rect.right() <= layout.panel.right() + 0.01);
    }
    let scrollbar = layout.scrollbar.expect("overflow scrollbar missing");
    assert!(scrollbar.track.x >= layout.panel.x);
    assert!(scrollbar.track.right() <= layout.panel.right() + 0.01);
    assert!(scrollbar.thumb.y >= scrollbar.track.y - 0.01);
    assert!(scrollbar.thumb.bottom() <= scrollbar.track.bottom() + 0.01);
    let (_, selected_rect) = layout
        .row_rects
        .iter()
        .find(|(index, _)| *index == 6)
        .unwrap();
    assert_eq!(
        launcher_hit_look(
            &model,
            selected_rect.cx(),
            selected_rect.cy(),
            &look
        ),
        LauncherHit::Entry(6)
    );
    let scene = launcher_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &LauncherAnim::snap(&model),
        &look,
    );
    assert!(scene.rects.len() > 4);
    assert!(!scene.texts.is_empty());

    // Everything fits cleanly without a scrollbar.
    let compact_rows = vec![
        row(0, "Header", "", None, true),
        row(1, "One", "", None, false),
        row(2, "Two", "Comment", None, false),
    ];
    let fitted = launcher_layout(960.0, 600.0, &compact_rows);
    assert_eq!(fitted.scroll_offset, 0.0);
    assert!(fitted.scrollbar.is_none());
    assert_eq!(fitted.row_rects.len(), 3);
}

#[test]
fn morph_timing_reversal_and_reduced_motion_snap_correctly() {
    let mut motion = LauncherMotion::new();
    motion.set_morph_timings(0.48, 0.19, 0.20);
    assert_eq!(motion.morph_duration(), 0.48);
    assert_eq!(motion.content_delay(), 0.19);
    assert_eq!(motion.content_fade(), 0.20);
    motion.start_open();
    assert_eq!(motion.morph_progress(), 0.0);
    assert_eq!(motion.content_progress(), 0.0);
    assert!(motion.is_animating());
    motion.advance(0.10);
    assert!(motion.morph_progress() > 0.0);
    assert_eq!(motion.content_progress(), 0.0);
    motion.advance(0.19);
    let fading_in = motion.content_progress();
    assert!(fading_in > 0.0 && fading_in < 1.0);
    assert!((motion.snapshot().content - fading_in).abs() < 1e-6);
    let mut steps = 0;
    while motion.is_animating() && steps < 1200 {
        motion.advance(1.0 / 120.0);
        steps += 1;
    }
    let settled = motion.snapshot();
    assert!((settled.open - 1.0).abs() < 0.01);
    assert!((settled.morph - 1.0).abs() < 1e-4);
    assert!((settled.content - 1.0).abs() < 1e-4);
    assert!(!motion.close_finished());

    motion.start_close();
    assert!(motion.is_closing());
    assert!(motion.is_morph_active());
    motion.advance(0.10);
    assert!(motion.morph_progress() < 1.0);
    motion.advance(0.15);
    let fading_out = motion.content_progress();
    assert!(fading_out > 0.0 && fading_out < 1.0);
    motion.advance(0.12);
    assert_eq!(motion.content_progress(), 0.0);
    assert!(!motion.close_finished());
    let mut steps = 0;
    while !motion.close_finished() && steps < 1200 {
        motion.advance(1.0 / 120.0);
        steps += 1;
    }
    assert!(motion.close_finished());
    assert_eq!(motion.snapshot().morph, 0.0);
    assert_eq!(motion.snapshot().content, 0.0);

    // Rapid close -> open reverses from the current morph position.
    let mut reverse = LauncherMotion::new();
    reverse.set_morph_timings(0.48, 0.19, 0.20);
    reverse.start_open();
    reverse.advance(0.20);
    let before_close = reverse.snapshot().morph;
    reverse.start_close();
    reverse.advance(0.05);
    let closing = reverse.snapshot().morph;
    assert!(closing < before_close);
    reverse.start_open();
    assert!(!reverse.is_closing());
    let elapsed = reverse.morph_elapsed();
    assert!(elapsed > 0.0 && elapsed < 0.48);
    reverse.advance(0.02);
    let resumed = reverse.snapshot().morph;
    assert!(resumed > closing);
    let mut steps = 0;
    while reverse.is_animating() && steps < 1200 {
        reverse.advance(1.0 / 120.0);
        steps += 1;
    }
    let final_state = reverse.snapshot();
    assert!((final_state.morph - 1.0).abs() < 1e-4);
    assert!((final_state.content - 1.0).abs() < 1e-4);

    // Reduced motion: open snaps to the settled frame, close snaps gone.
    let mut reduced = LauncherMotion::new();
    reduced.set_morph_timings(0.48, 0.19, 0.20);
    reduced.start_open();
    reduced.snap();
    let snapped = reduced.snapshot();
    assert_eq!(snapped.morph, 1.0);
    assert_eq!(snapped.content, 1.0);
    assert!(!reduced.is_animating());
    assert!(!reduced.close_finished());
    reduced.start_close();
    reduced.snap();
    let closed = reduced.snapshot();
    assert_eq!(closed.morph, 0.0);
    assert_eq!(closed.content, 0.0);
    assert!(reduced.close_finished());
    assert!(!reduced.is_animating());
    reduced.reset();
    assert!(reduced.close_finished());
}

#[test]
fn morph_bounds_radii_content_blur_and_origin_rects() {
    let look = LookConfig::default();
    let theme = ThemePalette::default();
    let rows = vec![
        row(0, "Files", "", None, false),
        row(1, "Firefox", "Web browser", None, false),
    ];
    let model = sample_model(rows, Some(0));
    let dock = Rect {
        x: 380.0,
        y: 548.0,
        w: 200.0,
        h: 44.0,
    };
    let offset = docked_launcher_offset(&model, dock, &look);
    let layout = launcher_layout_for_model(&model, &look);
    assert!((layout.panel.bottom() + offset - dock.bottom()).abs() < 0.01);
    let end = docked_launcher_end_rect(&model, &look, dock);
    assert!((end.bottom() - dock.bottom()).abs() < 0.01);
    assert!((end.w - layout.panel.w).abs() < 0.01);
    assert!((end.h - layout.panel.h).abs() < 0.01);
    assert!(end.x >= 0.0 && end.right() <= model.width + 0.01);
    assert!(end.y >= 0.0 && end.bottom() <= model.height + 0.01);
    let origin = docked_launcher_origin(dock, &look);
    assert_eq!(origin.rect, dock);
    assert!(origin.radius >= 0.0);

    assert_eq!(launcher_morph_rect(dock, end, 0.0), dock);
    assert_eq!(launcher_morph_rect(dock, end, 1.0), end);
    let mid = launcher_morph_rect(dock, end, 0.5);
    assert!((mid.x - (dock.x + end.x) * 0.5).abs() < 0.01);
    assert!((mid.y - (dock.y + end.y) * 0.5).abs() < 0.01);
    assert!((mid.w - (dock.w + end.w) * 0.5).abs() < 0.01);
    assert!((mid.h - (dock.h + end.h) * 0.5).abs() < 0.01);
    assert_eq!(launcher_morph_rect(dock, end, -1.0), dock);
    assert_eq!(launcher_morph_rect(dock, end, 2.0), end);

    assert_eq!(launcher_morph_radii(10.0, 28.0, false, 200.0, 80.0, 0.0), [10.0; 4]);
    assert_eq!(launcher_morph_radii(10.0, 28.0, false, 200.0, 80.0, 1.0), [28.0; 4]);
    let notch = launcher_morph_radii(10.0, 28.0, true, 200.0, 80.0, 1.0);
    assert_eq!(notch, [28.0, 28.0, 0.0, 0.0]);
    let clamped = launcher_morph_radii(100.0, 100.0, false, 40.0, 20.0, 1.0);
    assert_eq!(clamped, [10.0; 4]);

    let anim_at = |morph: f32, content: f32| LauncherAnim {
        loading_t: 0.0,
        open: 1.0,
        morph,
        content,
        selection_y: 0.0,
        selection_alpha: 0.0,
        layers: Vec::new(),
    };
    let start_scene = docked_launcher_scene(
        &model,
        &theme,
        &anim_at(0.0, 0.0),
        &look,
        dock,
    );
    let panel0 = &start_scene.rects[0];
    assert!((panel0.x - dock.x).abs() < 0.01);
    assert!((panel0.y - dock.y).abs() < 0.01);
    assert!((panel0.w - dock.w).abs() < 0.01);
    assert!((panel0.h - dock.h).abs() < 0.01);
    assert_eq!(start_scene.clip, Some([dock.x, dock.y, dock.w, dock.h]));
    assert_eq!(start_scene.rects.len(), 1);
    assert!(start_scene.texts.is_empty());

    let mid_scene = docked_launcher_scene(
        &model,
        &theme,
        &anim_at(0.5, 0.5),
        &look,
        dock,
    );
    let panel_mid = &mid_scene.rects[0];
    assert!((panel_mid.x - (dock.x + end.x) * 0.5).abs() < 0.01);
    assert!((panel_mid.w - (dock.w + end.w) * 0.5).abs() < 0.01);
    assert_eq!(
        mid_scene.clip,
        Some([panel_mid.x, panel_mid.y, panel_mid.w, panel_mid.h])
    );
    // Fading content goes through the blur foreground rather than painting
    // opaque at full alpha.
    assert_eq!(mid_scene.rects.len(), 1);
    assert!(mid_scene.texts.is_empty());

    let full_scene = docked_launcher_scene(
        &model,
        &theme,
        &anim_at(1.0, 1.0),
        &look,
        dock,
    );
    let panel_full = &full_scene.rects[0];
    assert!((panel_full.x - end.x).abs() < 0.01);
    assert!((panel_full.y - end.y).abs() < 0.01);
    assert!((panel_full.w - end.w).abs() < 0.01);
    assert!((panel_full.h - end.h).abs() < 0.01);
    assert!(full_scene.rects.len() > 1);
    assert!(!full_scene.texts.is_empty());
    assert_eq!(full_scene.clip, Some([panel_full.x, panel_full.y, panel_full.w, panel_full.h]));

    // A bar or hidden-dock origin can morph to its own settled panel rect.
    let top_origin = LauncherMorphOrigin {
        rect: Rect {
            x: 420.0,
            y: 6.0,
            w: 120.0,
            h: 32.0,
        },
        radius: 16.0,
        square_bottom: false,
    };
    let top_end = Rect {
        x: 250.0,
        y: 38.0,
        w: 460.0,
        h: 340.0,
    };
    let top_scene = launcher_morph_scene(
        &model,
        &theme,
        &anim_at(0.5, 0.0),
        &look,
        top_origin,
        top_end,
    );
    let top_panel = &top_scene.rects[0];
    assert!(top_panel.x > 250.0 && top_panel.x < 420.0);
    assert!(top_panel.y > 6.0 && top_panel.y < 38.0);
    assert_eq!(
        top_scene.clip,
        Some([top_panel.x, top_panel.y, top_panel.w, top_panel.h])
    );
    assert!(top_panel.radii[0] > 16.0 && top_panel.radii[0] < look.rad(28.0));
}

#[test]
fn launcher_polish_geometry_and_calc_card_scene() {
    let look = LookConfig::default();
    let metrics = LauncherRowMetrics::from_look(&look);
    let scale = metrics.scale;
    let scaled = |value: f32| (value * scale * look.type_scale).round().max(1.0);

    let calc_rows = vec![
        row(0, "4", "2+2", Some(CALC_GLYPH), false),
        row(1, "Firefox", "Web browser", None, false),
    ];
    let chip_model = sample_model(calc_rows.clone(), Some(0));
    let chip_layout = launcher_layout_for_model(&chip_model, &look);
    assert_eq!(chip_layout.mode_tabs.len(), LauncherMode::TABS.len());
    for (_, rect) in &chip_layout.mode_tabs {
        assert!(rect.x >= chip_layout.panel.x && rect.right() <= chip_layout.panel.right() + 0.01);
        assert!(rect.y >= chip_layout.mode_bar.y && rect.bottom() <= chip_layout.mode_bar.bottom() + 0.01);
    }
    assert!(chip_layout.home.x >= chip_layout.panel.x && chip_layout.home.right() <= chip_layout.panel.right());
    assert_eq!(chip_layout.power_chips.len(), LAUNCHER_POWER_CHIPS.len());
    for pair in chip_layout.power_chips.windows(2) {
        assert!(pair[0].1.right() < pair[1].1.x);
    }
    for (_, chip) in &chip_layout.power_chips {
        assert!(chip.x >= chip_layout.search.x && chip.right() <= chip_layout.search.right() - 0.01);
    }
    assert_eq!(
        launcher_hit(&chip_model, chip_layout.home.cx(), chip_layout.home.cy()),
        LauncherHit::Home
    );

    let mut model = sample_model(calc_rows, Some(0));
    model.query = "2+2".to_owned();
    model.total_matches = 2;
    let layout = launcher_layout_for_model(&model, &look);
    assert!(layout.power_chips.is_empty());
    let clear = layout.clear.expect("clear button missing");
    assert!(clear.x >= layout.search.x && clear.right() <= layout.search.right());
    let calc_rect = layout
        .row_rects
        .iter()
        .find(|(index, _)| *index == 0)
        .unwrap()
        .1;
    assert!((calc_rect.h - metrics.row_calc).abs() < 0.01);

    let scene = launcher_scene(&model);
    let result_text = scene
        .texts
        .iter()
        .find(|text| text.text == "4")
        .expect("calc result missing");
    assert_eq!(result_text.weight, 500);
    assert_eq!(result_text.size, scaled(HEADLINE_MEDIUM));
    let expression_text = scene
        .texts
        .iter()
        .find(|text| text.text == "2+2" && text.weight == 500)
        .expect("calc expression missing");
    assert_eq!(expression_text.size, scaled(LABEL_MEDIUM));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Return" && text.weight == 560));
    let active_tab = scene
        .texts
        .iter()
        .find(|text| text.text == "Apps" && text.family == FontFamily::Sans)
        .expect("active mode label missing");
    assert_eq!(active_tab.weight, 560);
    assert_eq!(active_tab.size, scaled(LABEL_LARGE));

    // Header, row title, subtitle and action hint use Lucid type roles.
    let mut rows_model = sample_model(
        vec![
            row(0, "Frequent", "", None, true),
            row(1, "OpenCode", "Code editor", None, false),
        ],
        Some(1),
    );
    rows_model.query = "app".to_owned();
    let scene = launcher_scene(&rows_model);
    let header = scene
        .texts
        .iter()
        .find(|text| text.text == "Frequent")
        .expect("header missing");
    assert_eq!(header.weight, 560);
    assert_eq!(header.size, scaled(LABEL_LARGE));
    assert_eq!(header.color, Palette::default().primary);
    let title = scene
        .texts
        .iter()
        .find(|text| text.text == "OpenCode")
        .expect("title missing");
    assert_eq!(title.weight, 420);
    assert_eq!(title.size, scaled(BODY_LARGE));
    let subtitle = scene
        .texts
        .iter()
        .find(|text| text.text == "Code editor")
        .expect("subtitle missing");
    assert_eq!(subtitle.weight, 420);
    assert_eq!(subtitle.size, scaled(BODY_MEDIUM));
    let hint = scene
        .texts
        .iter()
        .find(|text| text.text == "Open")
        .expect("action hint missing");
    assert_eq!(hint.weight, 560);
    assert_eq!(hint.size, scaled(LABEL_SMALL));
    let count = scene
        .texts
        .iter()
        .find(|text| text.text.contains("7 results"))
        .expect("result readout missing");
    assert_eq!(count.weight, 560);
    assert_eq!(count.size, scaled(LABEL_SMALL));

    // Empty/error states keep their explicit icon box and centred copy.
    let mut empty = sample_model(Vec::new(), None);
    empty.query = "zzzz".to_owned();
    empty.total_matches = 0;
    empty.loading = false;
    let empty_scene = launcher_scene(&empty);
    assert!(empty_scene.texts.iter().any(|text| text.text.contains("No applications match")));
    assert!(empty_scene
        .rects
        .iter()
        .any(|rect| (rect.w - look.dp(58.0 * scale).max(24.0)).abs() < 0.01));
    assert!(empty_scene.texts.iter().any(|text| text.text == ">"));
}
