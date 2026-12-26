// SPDX-License-Identifier: MPL-2.0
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
        thumb: None,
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
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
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
    assert!(view
        .visible
        .windows(2)
        .all(|pair| { pair[0].1.bottom() <= pair[1].1.y + 0.001 }));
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
        launcher_hit_look(&model, selected_rect.cx(), selected_rect.cy(), &look),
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

    assert_eq!(
        launcher_morph_radii(10.0, 28.0, false, 200.0, 80.0, 0.0),
        [10.0; 4]
    );
    assert_eq!(
        launcher_morph_radii(10.0, 28.0, false, 200.0, 80.0, 1.0),
        [28.0; 4]
    );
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
        tab_expansions: Vec::new(),
        tab_alphas: Vec::new(),
        content_slide_x: 0.0,
        content_fade: 1.0,
        tab_ripple: None,
        tab_entrance: Vec::new(),
        outgoing: None,
        picker_from: Vec::new(),
        picker_t: 1.0,
        panel_w: None,
        panel_h: None,
        picker_sb_hover: 0.0,
        picker_sb_press: 0.0,
        picker_sb_pos: None,
        clip_enter: Vec::new(),
    };
    let start_scene = docked_launcher_scene(&model, &theme, &anim_at(0.0, 0.0), &look, dock);
    let panel0 = &start_scene.rects[0];
    assert!((panel0.x - dock.x).abs() < 0.01);
    assert!((panel0.y - dock.y).abs() < 0.01);
    assert!((panel0.w - dock.w).abs() < 0.01);
    assert!((panel0.h - dock.h).abs() < 0.01);
    assert_eq!(start_scene.clip, Some([dock.x, dock.y, dock.w, dock.h]));
    assert_eq!(start_scene.rects.len(), 1);
    assert!(start_scene.texts.is_empty());

    let mid_scene = docked_launcher_scene(&model, &theme, &anim_at(0.5, 0.5), &look, dock);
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

    let full_scene = docked_launcher_scene(&model, &theme, &anim_at(1.0, 1.0), &look, dock);
    let panel_full = &full_scene.rects[0];
    assert!((panel_full.x - end.x).abs() < 0.01);
    assert!((panel_full.y - end.y).abs() < 0.01);
    assert!((panel_full.w - end.w).abs() < 0.01);
    assert!((panel_full.h - end.h).abs() < 0.01);
    assert!(full_scene.rects.len() > 1);
    assert!(!full_scene.texts.is_empty());
    assert_eq!(
        full_scene.clip,
        Some([panel_full.x, panel_full.y, panel_full.w, panel_full.h])
    );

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
        assert!(
            rect.y >= chip_layout.mode_bar.y
                && rect.bottom() <= chip_layout.mode_bar.bottom() + 0.01
        );
    }
    assert!(
        chip_layout.home.x >= chip_layout.panel.x
            && chip_layout.home.right() <= chip_layout.panel.right()
    );
    assert_eq!(chip_layout.power_chips.len(), LAUNCHER_POWER_CHIPS.len());
    for pair in chip_layout.power_chips.windows(2) {
        assert!(pair[0].1.right() < pair[1].1.x);
    }
    for (_, chip) in &chip_layout.power_chips {
        assert!(
            chip.x >= chip_layout.search.x && chip.right() <= chip_layout.search.right() - 0.01
        );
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
    assert!(empty_scene
        .texts
        .iter()
        .any(|text| text.text.contains("No applications match")));
    assert!(empty_scene
        .rects
        .iter()
        .any(|rect| (rect.w - look.dp(58.0 * scale).max(24.0)).abs() < 0.01));
    assert!(empty_scene.texts.iter().any(|text| text.text == ">"));
}

#[test]
fn mode_tabs_fit_and_hit_every_tab_at_all_scales_and_narrow_widths() {
    let rows = vec![row(0, "Files", "", None, false)];
    for content_scale in [0.8, 1.0, 1.2, 1.4] {
        for width_kind in ["compact", "standard", "wide"] {
            let mut look = LookConfig::default();
            look.launcher.content_scale = content_scale;
            look.launcher.width = width_kind.to_owned();
            for (width, height) in [
                (320.0, 600.0),
                (360.0, 600.0),
                (480.0, 600.0),
                (960.0, 600.0),
            ] {
                for active in LauncherMode::TABS {
                    let mut model = sample_model(rows.clone(), Some(0));
                    model.width = width;
                    model.height = height;
                    model.mode = active;
                    model.query = active.prefix().to_owned();
                    model.total_matches = 112;
                    let layout = launcher_layout_for_model(&model, &look);
                    assert_eq!(layout.mode_tabs.len(), LauncherMode::TABS.len());
                    assert!(
                        layout.mode_tab_scale > 0.0 && layout.mode_tab_scale <= 1.0,
                        "scale {} {width_kind} {width}x{height} {active:?}: {}",
                        content_scale,
                        layout.mode_tab_scale
                    );
                    // Wide panels at normal widths need no fit scaling.
                    if width >= 960.0 && width_kind == "wide" {
                        assert_eq!(layout.mode_tab_scale, 1.0);
                    }
                    for pair in layout.mode_tabs.windows(2) {
                        assert!(
                            pair[0].1.right() <= pair[1].1.x + 0.01,
                            "tabs overlap: {:?} {:?}",
                            pair[0].1,
                            pair[1].1
                        );
                        assert!(pair[1].1.x > pair[0].1.x);
                    }
                    for (mode, rect) in &layout.mode_tabs {
                        assert!(
                            rect.x >= layout.panel.x && rect.right() <= layout.panel.right() + 0.01
                        );
                        assert!(
                            rect.y >= layout.mode_bar.y
                                && rect.bottom() <= layout.mode_bar.bottom() + 0.01
                        );
                        assert!(rect.w > 0.0 && rect.h > 0.0);
                        assert_eq!(
                            launcher_hit_look(&model, rect.cx(), rect.cy(), &look),
                            LauncherHit::Mode(*mode),
                            "{mode:?} centre must hit itself at scale {content_scale} {width}x{height}"
                        );
                    }
                    // The count readout keeps clear of the last tab.
                    let last = layout.mode_tabs.last().unwrap();
                    assert!(last.1.right() <= layout.mode_bar.right() + 0.01);
                    assert_eq!(
                        launcher_hit_look(&model, layout.home.cx(), layout.home.cy(), &look),
                        LauncherHit::Home
                    );
                }
            }
        }
    }
}

#[test]
fn commands_tab_pill_fits_its_measured_label() {
    let look = LookConfig::default();
    let metrics = LauncherRowMetrics::from_look(&look);
    let px = |value: f32| look.dp(value * metrics.scale);
    let label_size = (13.0 * metrics.scale * look.type_scale).round().max(1.0);
    let mut model = sample_model(vec![row(0, "Lock", "", None, false)], Some(0));
    model.mode = LauncherMode::Commands;
    model.query = ">".to_owned();
    let layout = launcher_layout_for_model(&model, &look);
    let (_, commands) = layout
        .mode_tabs
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Commands)
        .unwrap();
    let needed =
        px(12.0) + px(20.0) + px(7.0) + full_text_width("Commands", label_size, 0.2) + px(14.0);
    assert_eq!(layout.mode_tab_scale, 1.0);
    assert!(
        commands.w + 0.01 >= needed,
        "Commands pill {} narrower than its label needs {}",
        commands.w,
        needed
    );
    // And the flat 0.56em estimate really would have been too short.
    let flat = "Commands".chars().count() as f32 * label_size * TEXT_CHAR_WIDTH;
    assert!(full_text_width("Commands", label_size, 0.2) > flat + 2.0);
}

#[test]
fn tab_switch_slides_retargets_and_snaps_under_reduced_motion() {
    let look = LookConfig::default();
    let rows = vec![row(0, "Files", "", None, false)];
    let mut model = sample_model(rows.clone(), Some(0));

    let mut motion = LauncherMotion::new();
    motion.sync(&model, &look);
    let settled = motion.snapshot();
    assert_eq!(settled.tab_expansion(LauncherMode::Apps), Some(1.0));
    assert_eq!(settled.tab_expansion(LauncherMode::Commands), Some(0.0));
    assert_eq!(settled.content_slide_x, 0.0);
    assert_eq!(settled.content_fade, 1.0);

    // Apps -> Commands (forward): body enters from the right, tabs animate.
    model.mode = LauncherMode::Commands;
    motion.sync(&model, &look);
    let entered = motion.snapshot();
    assert!(
        entered.content_slide_x > 0.0,
        "forward entry from right: {}",
        entered.content_slide_x
    );
    assert_eq!(entered.content_fade, 0.0);
    assert_eq!(entered.tab_expansion(LauncherMode::Apps), Some(1.0));
    assert_eq!(entered.tab_expansion(LauncherMode::Commands), Some(0.0));
    assert!(motion.is_animating());

    for _ in 0..6 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    let commands_mid = mid.tab_expansion(LauncherMode::Commands).unwrap();
    assert!(
        commands_mid > 0.0 && commands_mid < 1.0,
        "commands {commands_mid}"
    );
    assert!(mid.tab_expansion(LauncherMode::Apps).unwrap() < 1.0);
    assert!(mid.content_slide_x < entered.content_slide_x && mid.content_slide_x > -2.0);
    assert!(mid.content_fade > 0.0 && mid.content_fade < 1.0);

    // Neighbours slide: Clipboard's animated x sits between its settled
    // Apps-mode and Commands-mode positions.
    let metrics = LauncherRowMetrics::from_look(&look);
    let mut apps_model = sample_model(rows.clone(), Some(0));
    apps_model.total_matches = model.total_matches;
    let apps_layout = launcher_layout_for_model(&apps_model, &look);
    let commands_layout = launcher_layout_for_model(&model, &look);
    let clip_x = |layout: &LauncherLayout| {
        layout
            .mode_tabs
            .iter()
            .find(|(mode, _)| *mode == LauncherMode::Clipboard)
            .unwrap()
            .1
            .x
    };
    let animated = launcher_animated_mode_tabs(
        &commands_layout,
        &look,
        &metrics,
        LauncherMode::Commands,
        &mid.tab_expansions,
    );
    let animated_clip = animated
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Clipboard)
        .unwrap()
        .1
        .x;
    assert!(
        animated_clip > clip_x(&apps_layout) - 0.01
            && animated_clip < clip_x(&commands_layout) + 0.01,
        "clipboard slides {animated_clip} between {} and {}",
        clip_x(&apps_layout),
        clip_x(&commands_layout)
    );
    assert!(clip_x(&commands_layout) > clip_x(&apps_layout));

    // Retarget mid-flight back to Apps: expansions keep their values, then
    // settle exactly on Apps.
    model.mode = LauncherMode::Apps;
    motion.sync(&model, &look);
    assert_eq!(
        motion.snapshot().tab_expansion(LauncherMode::Commands),
        Some(commands_mid)
    );
    assert!(
        motion.snapshot().content_slide_x < 0.0,
        "return enters from left"
    );
    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let back = motion.snapshot();
    assert_eq!(back.tab_expansion(LauncherMode::Apps), Some(1.0));
    assert_eq!(back.tab_expansion(LauncherMode::Commands), Some(0.0));
    assert_eq!(back.content_slide_x, 0.0);
    assert_eq!(back.content_fade, 1.0);
    assert!(!motion.is_animating());

    // Wrap-around: Power -> Apps travels forward (from the right), while a
    // direct jump Apps -> Power takes the short way back (from the left).
    let mut wrap = LauncherMotion::new();
    let mut power_model = sample_model(rows.clone(), Some(0));
    power_model.mode = LauncherMode::Power;
    wrap.sync(&power_model, &look);
    power_model.mode = LauncherMode::Apps;
    wrap.sync(&power_model, &look);
    assert!(wrap.snapshot().content_slide_x > 0.0);

    let mut jump = LauncherMotion::new();
    let mut apps_model = sample_model(rows.clone(), Some(0));
    jump.sync(&apps_model, &look);
    apps_model.mode = LauncherMode::Power;
    jump.sync(&apps_model, &look);
    assert!(jump.snapshot().content_slide_x < 0.0);

    // Reduced motion: sync then snap lands settled with no ripple alive.
    let mut reduced = LauncherMotion::new();
    let mut reduced_model = sample_model(rows.clone(), Some(0));
    reduced.sync(&reduced_model, &look);
    reduced_model.mode = LauncherMode::Commands;
    reduced.sync(&reduced_model, &look);
    reduced.start_tab_ripple(LauncherMode::Commands, 5.0, 5.0, 0.42, 0.16, 0.30);
    reduced.snap();
    let snapped = reduced.snapshot();
    assert_eq!(snapped.tab_expansion(LauncherMode::Commands), Some(1.0));
    assert_eq!(snapped.tab_expansion(LauncherMode::Apps), Some(0.0));
    assert_eq!(snapped.content_slide_x, 0.0);
    assert_eq!(snapped.content_fade, 1.0);
    assert_eq!(snapped.tab_ripple, None);
    assert!(!reduced.is_animating());
}

#[test]
fn tab_ripple_grows_fades_and_paints_a_masked_circle() {
    let look = LookConfig::default();
    let mut motion = LauncherMotion::new();
    let model = sample_model(vec![row(0, "Files", "", None, false)], Some(0));
    motion.sync(&model, &look);
    assert!(!motion.tab_ripple_active());
    motion.start_tab_ripple(LauncherMode::Commands, 10.0, 13.0, 0.42, 0.16, 0.30);
    assert!(motion.tab_ripple_active());
    let at_press = motion.snapshot();
    let ripple = at_press.tab_ripple.expect("ripple snapshot missing");
    assert_eq!(ripple.mode, LauncherMode::Commands);
    assert!((ripple.grow() - 0.1).abs() < 1e-6);
    assert_eq!(ripple.fade(), 0.0);

    motion.advance(0.21);
    let grown = motion.snapshot().tab_ripple.expect("ripple should persist");
    assert!(
        grown.grow() > 0.6 && grown.grow() < 1.0,
        "grow {}",
        grown.grow()
    );
    assert!(grown.fade() > 0.0 && grown.fade() < 1.0);
    assert!(motion.is_animating());

    for _ in 0..120 {
        motion.advance(1.0 / 120.0);
    }
    assert!(!motion.tab_ripple_active());
    assert_eq!(motion.snapshot().tab_ripple, None);

    // Painted: a masked circle rect on the pressed tab, under its icon.
    let mut anim = LauncherAnim::snap(&model);
    anim.tab_ripple = Some(LauncherTabRipple {
        mode: LauncherMode::Commands,
        dx: 10.0,
        dy: 13.0,
        elapsed: 0.1,
        grow_secs: 0.42,
        fade_delay_secs: 0.16,
        fade_secs: 0.30,
    });
    let scene = launcher_scene_animated_with_look(&model, &ThemePalette::default(), &anim, &look);
    let layout = launcher_layout_for_model(&model, &look);
    let (_, commands_rect) = layout
        .mode_tabs
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Commands)
        .unwrap();
    assert!(scene.rects.iter().any(|rect| {
        (rect.x - commands_rect.x).abs() < 0.01
            && (rect.y - commands_rect.y).abs() < 0.01
            && matches!(rect.mask, RectMask::Circle { center, .. } if (center.0 - 10.0).abs() < 0.01 && (center.1 - 13.0).abs() < 0.01)
            && rect.fill[3] > 0.0
            && rect.fill[3] <= 0.12 + 1e-6
    }));
}

#[test]
fn body_slide_offsets_body_text_but_not_the_tab_head() {
    let look = LookConfig::default();
    let model = sample_model(vec![row(0, "Files", "", None, false)], Some(0));
    let settled = launcher_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &LauncherAnim::snap(&model),
        &look,
    );
    let mut slid_anim = LauncherAnim::snap(&model);
    slid_anim.content_slide_x = 14.0;
    slid_anim.content_fade = 0.5;
    let slid =
        launcher_scene_animated_with_look(&model, &ThemePalette::default(), &slid_anim, &look);
    let text_x = |scene: &Scene, needle: &str| {
        scene
            .texts
            .iter()
            .find(|text| text.text == needle)
            .unwrap_or_else(|| panic!("{needle} missing"))
            .x
    };
    assert!((text_x(&slid, "Files") - text_x(&settled, "Files") - 14.0).abs() < 0.01);
    // The active tab label belongs to the head and does not move.
    assert!((text_x(&slid, "Apps") - text_x(&settled, "Apps")).abs() < 0.01);
    assert_eq!(settled.clip, slid.clip);
}

fn settle_motion(motion: &mut LauncherMotion) {
    for _ in 0..2400 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    assert!(!motion.is_animating());
}

#[test]
fn panel_size_springs_between_settled_sizes() {
    let look = LookConfig::default();
    let mut motion = LauncherMotion::new();
    motion.start_open();
    let few = sample_model(vec![row(0, "One", "", None, false)], Some(0));
    motion.sync(&few, &look);
    settle_motion(&mut motion);
    let settled_few = launcher_layout_for_model(&few, &look).panel;
    let snap = motion.snapshot();
    assert!((snap.panel_w.unwrap() - settled_few.w).abs() < 0.5);
    assert!((snap.panel_h.unwrap() - settled_few.h).abs() < 0.5);

    // A taller result list (as on a mode switch) grows the panel by spring.
    let many_rows: Vec<_> = (0..12)
        .map(|i| row(i, &format!("Row{i}"), "", None, false))
        .collect();
    let many = sample_model(many_rows, Some(0));
    let tall = launcher_layout_for_model(&many, &look).panel;
    assert!(
        tall.h > settled_few.h + 50.0,
        "fixture must resize the panel"
    );
    motion.sync(&many, &look);
    motion.advance(1.0 / 120.0);
    let mid = motion.snapshot();
    let mh = mid.panel_h.expect("panel morph active");
    assert!(
        mh > settled_few.h && mh < tall.h,
        "mid height {mh} between {} and {}",
        settled_few.h,
        tall.h
    );
    assert!(motion.is_animating());
    settle_motion(&mut motion);
    let done = motion.snapshot();
    assert!((done.panel_h.unwrap() - tall.h).abs() < 0.5);
    assert!((done.panel_w.unwrap() - tall.w).abs() < 0.5);
}

#[test]
fn outgoing_body_is_preserved_and_interrupted_transitions_do_not_pop() {
    let look = LookConfig::default();
    let apps = sample_model(vec![row(0, "AppsRow", "", None, false)], Some(0));
    let mut commands = sample_model(vec![row(0, "Lock", "", None, false)], Some(0));
    commands.mode = LauncherMode::Commands;
    commands.query = ">".to_owned();

    let mut motion = LauncherMotion::new();
    motion.start_open();
    motion.sync(&apps, &look);
    for _ in 0..80 {
        motion.advance(1.0 / 120.0);
    }
    assert!(motion.snapshot().outgoing.is_none());

    // Switch: outgoing is the previous Apps body at rest, incoming at entry.
    motion.sync(&commands, &look);
    let entered = motion.snapshot();
    let outgoing = entered.outgoing.expect("outgoing body missing");
    assert_eq!(outgoing.model.mode, LauncherMode::Apps);
    assert_eq!(outgoing.model.rows[0].name, "AppsRow");
    assert_eq!(outgoing.fade, 1.0);
    assert_eq!(outgoing.slide_x, 0.0);
    assert!(entered.content_slide_x > 0.0 && entered.content_fade == 0.0);

    // Both bodies are painted mid-transition: outgoing row text offset by
    // its (negative) slide, incoming row text by its positive slide.
    for _ in 0..5 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    let out_mid = mid
        .outgoing
        .as_ref()
        .expect("outgoing should persist mid-flight");
    assert!(out_mid.fade < 1.0 && out_mid.fade > 0.0);
    assert!(
        out_mid.slide_x < 0.0,
        "outgoing slides out left: {}",
        out_mid.slide_x
    );
    assert!(mid.content_slide_x > 0.0);
    let scene = launcher_scene_animated_with_look(&commands, &ThemePalette::default(), &mid, &look);
    let apps_text = scene
        .texts
        .iter()
        .find(|t| t.text == "AppsRow")
        .expect("outgoing row painted");
    let lock_text = scene
        .texts
        .iter()
        .find(|t| t.text == "Lock")
        .expect("incoming row painted");
    assert!(apps_text.x < lock_text.x);

    // Interrupt to Clipboard: the outgoing snapshot becomes the Commands
    // body, starting from exactly where its entry had reached.
    let before_interrupt = motion.snapshot();
    let mut clipboard = sample_model(vec![row(0, "ClipRow", "", None, false)], Some(0));
    clipboard.mode = LauncherMode::Clipboard;
    clipboard.query = ">clip".to_owned();
    motion.sync(&clipboard, &look);
    let interrupted = motion.snapshot();
    let out2 = interrupted.outgoing.expect("interrupted outgoing missing");
    assert_eq!(out2.model.mode, LauncherMode::Commands);
    assert_eq!(out2.model.rows[0].name, "Lock");
    assert!(
        (out2.fade - before_interrupt.content_fade).abs() < 1e-6,
        "outgoing fade {} continues incoming fade {} without a pop",
        out2.fade,
        before_interrupt.content_fade
    );
    assert!((out2.slide_x - before_interrupt.content_slide_x).abs() < 1e-6);
    assert!(
        interrupted.content_slide_x > 0.0,
        "forward interruption enters from right"
    );

    settle_motion(&mut motion);
    let settled = motion.snapshot();
    assert!(settled.outgoing.is_none());
    assert_eq!(settled.tab_expansion(LauncherMode::Clipboard), Some(1.0));
    assert_eq!(settled.content_fade, 1.0);
    assert_eq!(settled.content_slide_x, 0.0);

    // Interrupt back to the start also preserves expansion values.
    let mut motion = LauncherMotion::new();
    motion.sync(&apps, &look);
    motion.sync(&commands, &look);
    for _ in 0..4 {
        motion.advance(1.0 / 120.0);
    }
    let mid_expansion = motion.snapshot().tab_expansion(LauncherMode::Commands);
    motion.sync(&apps, &look);
    assert_eq!(
        motion.snapshot().tab_expansion(LauncherMode::Commands),
        mid_expansion
    );
    assert_eq!(
        motion.snapshot().outgoing.unwrap().model.mode,
        LauncherMode::Commands
    );
    settle_motion(&mut motion);
    assert_eq!(
        motion.snapshot().tab_expansion(LauncherMode::Apps),
        Some(1.0)
    );
}

#[test]
fn staggered_tab_entrance_assembles_in_order_and_snaps() {
    let look = LookConfig::default();
    let model = sample_model(vec![row(0, "Files", "", None, false)], Some(0));
    let mut motion = LauncherMotion::new();
    motion.start_open();
    motion.sync(&model, &look);
    let at_open = motion.snapshot();
    let apps = at_open
        .tab_entrance(LauncherMode::Apps)
        .expect("entrance present");
    let power = at_open
        .tab_entrance(LauncherMode::Power)
        .expect("entrance present");
    assert!(
        apps.1 <= 0.01 && power.1 <= 0.01,
        "opacity starts at zero: {apps:?} {power:?}"
    );
    assert!(apps.0 < 0.8 && power.0 < 0.8);

    // After ~200ms the first tab has largely arrived; the last is behind it.
    for _ in 0..24 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    let apps_mid = mid.tab_entrance(LauncherMode::Apps).unwrap_or((1.0, 1.0));
    let power_mid = mid.tab_entrance(LauncherMode::Power).unwrap_or((1.0, 1.0));
    assert!(
        apps_mid.1 > power_mid.1,
        "stagger: apps {} ahead of power {}",
        apps_mid.1,
        power_mid.1
    );
    assert!(motion.tab_animating());

    settle_motion(&mut motion);
    assert!(motion.snapshot().tab_entrance.is_empty());
    assert!(!motion.tab_animating());

    // Reduced motion: snap clears the entrance entirely.
    let mut reduced = LauncherMotion::new();
    reduced.start_open();
    reduced.sync(&model, &look);
    assert!(!reduced.snapshot().tab_entrance.is_empty());
    reduced.snap();
    assert!(reduced.snapshot().tab_entrance.is_empty());
    assert!(!reduced.tab_animating());
}

#[test]
fn tab_springs_respect_motion_scale() {
    let steps_to_expand = |motion_scale: f32| {
        let mut look = LookConfig::default();
        look.motion_scale = motion_scale;
        let mut model = sample_model(vec![row(0, "Files", "", None, false)], Some(0));
        let mut motion = LauncherMotion::new();
        motion.sync(&model, &look);
        model.mode = LauncherMode::Commands;
        motion.sync(&model, &look);
        let mut steps = 0;
        while steps < 2400 {
            motion.advance(1.0 / 120.0);
            steps += 1;
            if motion
                .snapshot()
                .tab_expansion(LauncherMode::Commands)
                .unwrap_or(0.0)
                > 0.99
            {
                break;
            }
        }
        steps
    };
    let fast = steps_to_expand(0.5);
    let normal = steps_to_expand(1.0);
    let slow = steps_to_expand(2.0);
    assert!(
        fast < normal,
        "scale 0.5 ({fast}) faster than 1.0 ({normal})"
    );
    assert!(
        slow > normal,
        "scale 2.0 ({slow}) slower than 1.0 ({normal})"
    );
}

#[test]
fn hit_testing_tracks_animated_tab_geometry() {
    let look = LookConfig::default();
    let metrics = LauncherRowMetrics::from_look(&look);
    let rows = vec![row(0, "Files", "", None, false)];
    let mut apps = sample_model(rows.clone(), Some(0));
    let mut commands = sample_model(rows, Some(0));
    commands.mode = LauncherMode::Commands;
    commands.query = ">".to_owned();
    apps.total_matches = commands.total_matches;

    // Settled snapshots agree with the settled hit test everywhere.
    let snap_anim = LauncherAnim::snap(&commands);
    let settled_layout = launcher_layout_for_model(&commands, &look);
    for (mode, rect) in &settled_layout.mode_tabs {
        assert_eq!(
            launcher_hit_animated_look(&commands, rect.cx(), rect.cy(), &look, &snap_anim),
            LauncherHit::Mode(*mode)
        );
    }

    // Mid-slide (Apps still half-expanded, Commands half-grown): the centre
    // of Commands' *animated* rect hits Commands, while its settled centre
    // (further right than the pill has reached) does not.
    let mut mid = LauncherAnim::snap(&commands);
    mid.tab_expansions = LauncherMode::TABS
        .iter()
        .map(|mode| {
            (
                *mode,
                match mode {
                    LauncherMode::Apps | LauncherMode::Commands => 0.5,
                    _ => 0.0,
                },
            )
        })
        .collect();
    let animated = launcher_animated_mode_tabs(
        &settled_layout,
        &look,
        &metrics,
        LauncherMode::Commands,
        &mid.tab_expansions,
    );
    let (_, animated_commands) = animated
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Commands)
        .unwrap();
    assert_eq!(
        launcher_hit_animated_look(
            &commands,
            animated_commands.cx(),
            animated_commands.cy(),
            &look,
            &mid
        ),
        LauncherHit::Mode(LauncherMode::Commands)
    );
    let (_, settled_commands) = settled_layout
        .mode_tabs
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Commands)
        .unwrap();
    assert!(
        animated_commands.right() < settled_commands.right() - 4.0,
        "animated right edge {} should lag settled {}",
        animated_commands.right(),
        settled_commands.right()
    );
    assert_ne!(
        launcher_hit_animated_look(
            &commands,
            settled_commands.right() - 2.0,
            settled_commands.cy(),
            &look,
            &mid
        ),
        LauncherHit::Mode(LauncherMode::Commands),
        "settled trailing edge must not hit a pill that has not grown there yet"
    );

    // Entrance scale shrinks the hittable rect about the tab centre.
    let apps_layout = launcher_layout_for_model(&apps, &look);
    let (_, apps_rect) = apps_layout
        .mode_tabs
        .iter()
        .find(|(mode, _)| *mode == LauncherMode::Apps)
        .unwrap();
    let mut entrance = LauncherAnim::snap(&apps);
    entrance.tab_entrance = vec![(LauncherMode::Apps, 0.5, 1.0)];
    let edge_x = apps_rect.x + 2.0;
    assert_eq!(
        launcher_hit_animated_look(&apps, edge_x, apps_rect.cy(), &look, &entrance),
        LauncherHit::Panel,
        "entrance-scaled pill must not claim its settled edge"
    );
    assert_eq!(
        launcher_hit_animated_look(&apps, apps_rect.cx(), apps_rect.cy(), &look, &entrance),
        LauncherHit::Mode(LauncherMode::Apps)
    );
}

fn picker_model(style: &str, count: usize, current: usize) -> WallpaperPickerModel {
    let mut config = bwliss_shell::launcher::WallpaperPickerConfig::default();
    config.style = style.to_owned();
    WallpaperPickerModel {
        config,
        items: (0..count)
            .map(|index| WallpaperPickerItem {
                result_index: index,
                name: format!("wall{index}"),
                thumb: None,
                applied: index == 1,
            })
            .collect(),
        current,
    }
}

#[test]
fn bento_slots_match_lucid_geometry() {
    let look = LookConfig::default();
    let picker = picker_model("bento", 11, 4);
    let metrics = wallpaper_picker_metrics(&picker.config, 11, 1920.0, 1080.0, &look);
    let area = Rect {
        x: 18.0,
        y: 100.0,
        w: 900.0,
        h: metrics.hero_h + 24.0,
    };
    let slots = wallpaper_picker_slots(&picker, area, metrics, None, 0.0, &look);
    let at = |offset: i32| {
        slots
            .iter()
            .find(|slot| slot.item_index as i32 - picker.current as i32 == offset)
            .unwrap()
    };
    let hero = at(0);
    assert!(hero.opacity > 0.99);
    assert!(
        (hero.rect.w - 900.0 * 0.34).abs() < 2.0,
        "hero share: {}",
        hero.rect.w
    );
    assert!((hero.rect.h - area.h).abs() < 0.01);
    // Prev column: two stacked halves at the left edge.
    let prev = at(-1);
    assert!((prev.rect.x - area.x).abs() < 0.01);
    assert!((prev.rect.w - 900.0 * 0.11).abs() < 2.0);
    // Next tiles descend in opacity and the far ones park off-stage.
    assert!(at(1).opacity > at(2).opacity);
    assert!(at(5).opacity > 0.8);
    assert_eq!(at(6).opacity, 0.0);
    assert_eq!(at(-3).opacity, 0.0);
    // The hero's right neighbour is full height, the subdivided columns
    // stack without overlap.
    assert!((at(1).rect.h - area.h).abs() < 0.01);
    assert!((at(2).rect.bottom() - at(3).rect.y).abs() <= 9.0);
    assert!((at(4).rect.bottom() - at(5).rect.y).abs() <= 9.0);
}

#[test]
fn strip_and_pills_slots_keep_current_visible() {
    let look = LookConfig::default();
    for style in ["strip", "pills"] {
        let picker = picker_model(style, 12, 5);
        let metrics = wallpaper_picker_metrics(&picker.config, 12, 1920.0, 1080.0, &look);
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: metrics.panel_w - 36.0,
            h: metrics.hero_h + 24.0,
        };
        let slots = wallpaper_picker_slots(&picker, area, metrics, None, 0.0, &look);
        let current = slots[picker.current];
        assert_eq!(current.opacity, 1.0, "{style}");
        assert!(
            current.rect.x >= area.x && current.rect.right() <= area.right() + 1.0,
            "{style} current card off-stage: {:?}",
            current.rect
        );
        assert!(
            slots
                .iter()
                .any(|slot| slot.item_index != picker.current && slot.opacity > 0.5),
            "{style} neighbours visible"
        );
    }
}

#[test]
fn tiles_slots_scroll_to_contain_current() {
    let look = LookConfig::default();
    let mut picker = picker_model("tiles", 20, 0);
    picker.config.tiles_rows = 2;
    let metrics = wallpaper_picker_metrics(&picker.config, 20, 1920.0, 1080.0, &look);
    let area = Rect {
        x: 0.0,
        y: 0.0,
        w: 500.0,
        h: metrics.tile * 2.0,
    };
    assert_eq!(wallpaper_tiles_scroll(&picker, area.w, metrics.cell_w), 0.0);
    picker.current = 18;
    let scroll = wallpaper_tiles_scroll(&picker, area.w, metrics.cell_w);
    assert!(scroll > 0.0);
    let slots = wallpaper_picker_slots(&picker, area, metrics, None, scroll, &look);
    let current = slots.iter().find(|slot| slot.item_index == 18).unwrap();
    assert!(
        current.rect.x >= area.x && current.rect.right() <= area.right() + 1.0,
        "current tile contained: {:?} in {:?}",
        current.rect,
        area
    );
    // Tiles flow top-to-bottom: 18 is column 9, row 0 at two rows.
    assert!((current.rect.y - area.y - 5.0).abs() < 6.0);
}

#[test]
fn picker_layout_sizes_panel_and_hits_cards() {
    let look = LookConfig::default();
    let mut model = sample_model(
        (0..6)
            .map(|index| row(index, &format!("wall{index}"), "", Some("wallpaper"), false))
            .collect(),
        Some(2),
    );
    model.mode = LauncherMode::Wallpapers;
    model.wallpaper_picker = Some(picker_model("bento", 6, 2));
    let layout = launcher_layout_for_model(&model, &look);
    // Picker panel is wider than the plain 560dp list panel.
    assert!(layout.panel.w > 600.0, "panel width {}", layout.panel.w);
    assert_eq!(layout.picker_slots.len(), 6);
    let hero = layout.picker_slots[picker_current(&model)];
    assert_eq!(
        launcher_hit_look(&model, hero.rect.cx(), hero.rect.cy(), &look),
        LauncherHit::Entry(hero.result_index)
    );
    // The settled scene paints image cards (bg tiles) for the picker.
    let scene = launcher_scene_animated_with_look(
        &model,
        &ThemePalette::default(),
        &LauncherAnim::snap(&model),
        &look,
    );
    assert!(
        scene.rects.len() > 10,
        "picker cards painted: {}",
        scene.rects.len()
    );
}

fn picker_current(model: &LauncherModel) -> usize {
    model.wallpaper_picker.as_ref().unwrap().current
}

#[test]
fn clipboard_empty_copy_fills_available_panel_width() {
    let title = "Clipboard history is off";
    let hint = "Install cliphist and what you copy is kept for you.";
    let mut model = sample_model(Vec::new(), None);
    model.width = 540.0;
    model.mode = LauncherMode::Clipboard;
    model.query = ">clip".to_owned();
    model.empty_label = Some(title.to_owned());
    model.empty_hint = Some(hint.to_owned());

    let scene = launcher_scene(&model);
    assert!(scene.texts.iter().any(|text| text.text == title));
    assert!(scene.texts.iter().any(|text| text.text == hint));
}

#[test]
fn clipboard_thumb_preview_and_copy_hint_paint() {
    let thumb = Arc::new(
        crate::icons::IconAsset::from_premultiplied_rgba(8, 6, vec![200u8; 8 * 6 * 4]).unwrap(),
    );
    let mut r = row(0, "Image", "PNG · 800×600 · 12 KiB", Some("image"), false);
    r.thumb = Some(Arc::clone(&thumb));
    r.trailing = Some("hint:Copy".to_owned());
    let model = sample_model(vec![r], Some(0));
    let scene = launcher_scene(&model);

    // The picture itself fills the badge.
    assert!(scene
        .images
        .iter()
        .any(|image| Arc::ptr_eq(&image.asset, &thumb)));
    // Selected clipboard rows advertise Copy, not Open.
    let hint = scene
        .texts
        .iter()
        .find(|text| text.text == "Copy")
        .expect("Copy hint missing");
    assert_eq!(hint.weight, 560);
    assert!(!scene.texts.iter().any(|text| text.text == "Open"));
    // Hint icon: Material Symbols Rounded at a bolder weight.
    let icon = scene
        .texts
        .iter()
        .find(|text| text.text == "keyboard_return")
        .expect("hint icon missing");
    assert_eq!(icon.weight, 600);
    assert_eq!(icon.icon_variant, crate::icons::IconVariant::Rounded);
}
