// SPDX-License-Identifier: LicenseRef-Unknown
//! Expressive shape and typography helper tests.

use super::*;

#[test]
fn expressive_shapes_selected_colours_weights_and_focus_rings_apply() {
    let palette = Palette::default();
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    let layout = settings_layout(model.width, model.height, model.page);
    let scene = settings_scene(&model);
    let pane_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - layout.pane.x).abs() < 1e-4
                && (rect.y - layout.pane.y).abs() < 1e-4
                && (rect.w - layout.pane.w).abs() < 1e-4
                && (rect.h - layout.pane.h).abs() < 1e-4
        })
        .expect("pane surface missing");
    assert_eq!(pane_rect.radii, [PANE_RADIUS; 4]);
    let card = layout.logo_card.unwrap();
    let card_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - card.x).abs() < 1e-4
                && (rect.y - card.y).abs() < 1e-4
                && (rect.w - card.w).abs() < 1e-4
                && rect.fill == palette.container_high
        })
        .expect("logo card missing");
    assert_eq!(card_rect.radii, [SHAPE_L_INC; 4]);

    let (selected_choice, selected_chip) = layout.logo_chips[0];
    assert_eq!(selected_choice, model.logo_color);
    let selected_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - selected_chip.x).abs() < 1e-4
                && (rect.y - selected_chip.y).abs() < 1e-4
                && rect.fill == palette.secondary_container
        })
        .expect("selected chip missing");
    assert!((selected_rect.radii[0] - LOGO_CHIP_H * 0.5).abs() < 0.01);
    assert_eq!(LOGO_CHIP_H, 32.0);
    let unselected_chip = layout.logo_chips[1].1;
    let unselected_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - unselected_chip.x).abs() < 1e-4
                && (rect.y - unselected_chip.y).abs() < 1e-4
                && rect.border.is_some()
        })
        .expect("unselected chip outline missing");
    assert!((unselected_rect.radii[0] - SHAPE_S).abs() < 0.01);

    // The page header is the HeadlineMedium type role (not a hardcoded
    // 24px/600), sized through the active palette's type scale.
    let header_size = palette.role_size(TypeRole::HeadlineMedium);
    let header = scene
        .texts
        .iter()
        .find(|text| text.text == "General" && (text.size - header_size).abs() < 1e-4)
        .unwrap();
    assert_eq!(header.weight, TypeRole::HeadlineMedium.weight());
    let active_nav = scene
        .texts
        .iter()
        .find(|text| text.text == "General" && (text.size - 14.0).abs() < 1e-4)
        .unwrap();
    assert_eq!(active_nav.color, palette.secondary);

    model.page = SettingsPage::About;
    let about = settings_scene(&model);
    let hero_size = palette.role_size(TypeRole::DisplayMedium);
    let hero = about
        .texts
        .iter()
        .find(|text| text.text == "Bwliss" && (text.size - hero_size).abs() < 1e-4)
        .unwrap();
    assert_eq!(hero.weight, TypeRole::DisplayMedium.weight());

    model.page = SettingsPage::General;
    model.keyboard_focus = true;
    let focused = settings_scene(&model);
    let wallpaper = layout.wallpaper.unwrap();
    assert!(focused.rects.iter().any(|rect| {
        (rect.x - (wallpaper.next.x - 2.0)).abs() < 1e-4
            && (rect.y - (wallpaper.next.y - 2.0)).abs() < 1e-4
            && rect.border == Some((2.0, palette.secondary))
    }));
    assert!(focused.rects.iter().any(|rect| {
        (rect.x - wallpaper.next.x).abs() < 1e-4
            && (rect.y - wallpaper.next.y).abs() < 1e-4
            && rect.fill == with_alpha(palette.on_primary, STATE_FOCUS)
    }));
    assert!(focused.rects.iter().any(|rect| {
        (rect.x - (selected_chip.x - 2.0)).abs() < 1e-4
            && (rect.y - (selected_chip.y - 2.0)).abs() < 1e-4
            && rect.border == Some((2.0, palette.secondary))
    }));

    model.page = SettingsPage::Bar;
    let bar_scene = settings_scene(&model);
    let bar_layout = settings_layout(model.width, model.height, model.page);
    let switch = bar_layout.compact_switch.unwrap();
    assert!(bar_scene.rects.iter().any(|rect| {
        (rect.x - (switch.x - 3.0)).abs() < 1e-4
            && (rect.y - (switch.y - 3.0)).abs() < 1e-4
            && rect.border == Some((2.0, palette.secondary))
    }));

    let mut rows_model = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: String::new(),
        mode: LauncherMode::Apps,
        rows: vec![LauncherRow {
            icon: None,
            thumb: None,
            result_index: 0,
            name: "Application".to_owned(),
            comment: String::new(),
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
        error: None,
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
    rows_model.query = "app".to_owned();
    let launcher = launcher_scene(&rows_model);
    let first_row_y = launcher_layout(rows_model.width, rows_model.height, &rows_model.rows)
        .row_rects[0]
        .1
        .y;
    let selected_row = launcher
        .rects
        .iter()
        .find(|rect| {
            rect.fill == with_alpha(palette.secondary_container, 0.65)
                && (rect.y - first_row_y).abs() < 0.01
        })
        .expect("selected launcher row missing");
    assert_eq!(selected_row.radii, [selected_row.h / 2.; 4]);
}

#[test]
fn line_height_helper_is_used_for_text_centering() {
    assert!(
        (text_vcenter(50.0, 20.0) - (50.0 - crate::render::line_height(20.0) * 0.5)).abs() < 1e-6
    );
}
