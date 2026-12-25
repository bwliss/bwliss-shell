// SPDX-License-Identifier: LicenseRef-Unknown
//! Expressive shape and typography helper tests.

use super::*;

#[test]
fn expressive_shapes_selected_colours_weights_and_focus_rings_apply() {
    let mut model = SettingsModel::new("adapter".to_owned());
    // Scene glass follows the model's (snapped, locked-level) look.
    let palette =
        Palette::from_theme_with_glass(&ThemePalette::default(), model.pref_look.glass_alpha);
    // Appearance page owns the logo chips; General owns the wallpaper picker.
    model.page = SettingsPage::Appearance;
    let layout = settings_layout(model.width, model.height, model.page);
    let scene = settings_scene(&model);
    let card = layout.logo_card.unwrap();
    let card_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.x - card.x).abs() < 1e-4
                && (rect.y - card.y).abs() < 1e-4
                && (rect.w - card.w).abs() < 1e-4
                && rect.fill == palette.with_blur(palette.container_high)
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

    model.keyboard_focus = true;
    let focused_app = settings_scene(&model);
    assert!(focused_app.rects.iter().any(|rect| {
        (rect.x - (selected_chip.x - 2.0)).abs() < 1e-4
            && (rect.y - (selected_chip.y - 2.0)).abs() < 1e-4
            && rect.border == Some((2.0, palette.secondary))
    }));

    model.page = SettingsPage::General;
    let wp_layout = settings_layout(model.width, model.height, model.page);
    let focused = settings_scene(&model);
    let wallpaper = wp_layout.wallpaper.unwrap();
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

    // Appearance page header/nav use the shared type roles and accent ink.
    model.keyboard_focus = false;
    model.page = SettingsPage::Appearance;
    let appearance_scene = settings_scene(&model);
    let header_size = palette.role_size(TypeRole::HeadlineMedium);
    let header = appearance_scene
        .texts
        .iter()
        .find(|text| text.text == "Appearance" && (text.size - header_size).abs() < 1e-4)
        .unwrap();
    assert_eq!(header.weight, TypeRole::HeadlineMedium.weight());
    let active_nav = appearance_scene
        .texts
        .iter()
        .find(|text| text.text == "Appearance" && (text.size - 14.0).abs() < 1e-4)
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

    model.page = SettingsPage::Bar;
    let bar_scene = settings_scene(&model);
    let bar_layout = settings_layout(model.width, model.height, model.page);
    assert!(
        bar_layout.preview.is_some(),
        "bar page lost its preview card"
    );
    assert!(bar_scene.texts.iter().any(|text| text.text == "PREVIEW"));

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
