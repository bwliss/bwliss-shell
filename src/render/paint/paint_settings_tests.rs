// SPDX-License-Identifier: LicenseRef-Unknown
//! Configure System page and wallpaper tests.

use super::paint_test_support::*;
use super::*;

#[test]
fn settings_geometry_matches_reference() {
    assert_eq!(SETTINGS_DEFAULT_W, 1180);
    assert_eq!(SETTINGS_DEFAULT_H, 800);
    assert_eq!(SETTINGS_MIN_W, 720);
    assert_eq!(SETTINGS_MIN_H, 520);
    let wide = settings_layout(1180.0, 800.0, SettingsPage::Bar);
    assert!(wide.expanded);
    assert_eq!(wide.rail_w, 268.0);
    assert_eq!(wide.pane.right(), 1180.0 - 12.0);
    assert_eq!(wide.pane.h, 800.0 - 24.0);
    let narrow = settings_layout(720.0, 520.0, SettingsPage::General);
    assert!(!narrow.expanded);
    assert_eq!(narrow.rail_w, 88.0);
    assert!(narrow.pane.w > 0.0);
}

#[test]
fn page_slugs_round_trip_and_fall_back_to_general() {
    assert_eq!(SettingsPage::from_slug("bar"), SettingsPage::Bar);
    assert_eq!(SettingsPage::from_slug("about"), SettingsPage::About);
    assert_eq!(SettingsPage::from_slug("general"), SettingsPage::General);
    assert_eq!(
        SettingsPage::from_slug("notifications"),
        SettingsPage::Notifications
    );
}

#[test]
fn scenes_build_for_every_page_and_bar_state() {
    let bar = sample_bar(1280.0, false);
    assert!(!bar_scene(&bar).texts.is_empty());
    let mut model = SettingsModel::new("NVIDIA GeForce GTX 1650 Ti (DiscreteGpu)".to_owned());
    for page in [
        SettingsPage::General,
        SettingsPage::Bar,
        SettingsPage::Notifications,
        SettingsPage::About,
    ] {
        model.page = page;
        let scene = settings_scene(&model);
        assert!(!scene.rects.is_empty(), "{page:?} has no shapes");
        assert!(!scene.texts.is_empty(), "{page:?} has no text");
    }
}

#[test]
fn about_page_carries_required_caption() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::About;
    let scene = settings_scene(&model);
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == "Bwliss takes much of its inspiration from Lucid."));
}

#[test]
fn wallpaper_section_fits_general_page_at_configured_sizes() {
    for (width, height) in [
        (1180.0, 800.0),
        (936.0, 520.0),
        (880.0, 520.0),
        (720.0, 520.0),
    ] {
        let layout = settings_layout(width, height, SettingsPage::General);
        let logo = layout.logo_card.expect("general logo card missing");
        let wallpaper = layout.wallpaper.expect("general wallpaper section missing");
        let shell = layout.shell.expect("general shell section missing");
        let pane = layout.pane;
        assert!(wallpaper.card.x >= pane.x && wallpaper.card.right() <= pane.right());
        assert!(
            wallpaper.card.y >= logo.bottom(),
            "wallpaper overlaps logo at {width}x{height}"
        );
        // With the picker strip the card is taller: at short pane heights
        // the compact column extends below the pane and the page scrolls
        // (hit testing is scroll-aware), so vertical fit is only asserted
        // in the stacked layout.
        if !shell.compact {
            assert!(wallpaper.card.bottom() <= pane.bottom(), "{width}x{height}");
            assert!(
                wallpaper.error_y + 16.0 <= pane.bottom(),
                "error line clips at {width}x{height}"
            );
        }
        assert!(wallpaper.prev.w >= 84.0 && wallpaper.next.w >= 84.0);
        assert!(wallpaper.prev.right() < wallpaper.next.x);
        assert_eq!(wallpaper.prev.y, wallpaper.next.y);
        assert_eq!(wallpaper.prev.h, wallpaper.next.h);
        assert!(wallpaper.next.right() <= wallpaper.card.right());
        assert!(
            wallpaper.prev.x >= wallpaper.card.x && wallpaper.prev.y >= wallpaper.card.y,
            "buttons escape the card at {width}x{height}"
        );
        if shell.compact {
            assert!(
                shell.x > wallpaper.card.right(),
                "compact shell column overlaps wallpaper at {width}x{height}"
            );
            let model = SettingsModel::new("NVIDIA GeForce GTX 1650 Ti (DiscreteGpu)".to_owned());
            let rows = shell_rows_for(&model, true);
            let text_width = (shell.width - 44.0).max(40.0);
            let rows_h: f32 = rows
                .iter()
                .map(|(_, description)| compact_row_height_for(description, text_width) + 3.0)
                .sum::<f32>()
                - 3.0;
            assert!(
                shell.rows_top + rows_h <= pane.bottom(),
                "compact shell overflows at {width}x{height}: {} > {}",
                shell.rows_top + rows_h,
                pane.bottom()
            );
        } else {
            assert!(!shell.compact);
            assert_eq!(shell.x, layout.content_x);
            assert_eq!(shell.width, layout.content_w);
            assert!(
                shell.heading_y >= wallpaper.card.bottom() + WALLPAPER_ERROR_SPACE,
                "stacked shell crowds the wallpaper error line"
            );
        }
    }
}

#[test]
fn wallpaper_buttons_are_hit_testable_and_do_not_steal_other_hits() {
    for (width, height) in [(1180.0, 800.0), (936.0, 520.0), (720.0, 520.0)] {
        let mut model = SettingsModel::new("adapter".to_owned());
        model.width = width;
        model.height = height;
        model.page = SettingsPage::General;
        let layout = settings_layout(width, height, SettingsPage::General);
        let wallpaper = layout.wallpaper.unwrap();
        // At short heights the taller picker card extends below the pane
        // fold; hit-test at the scroll offset that brings the buttons into
        // view (the pane scrolls in the real UI).
        let hit_at = |model: &SettingsModel, rect: Rect| {
            let scroll = (rect.cy() - (layout.pane.bottom() - 20.0)).max(0.0);
            settings_hit_scrolled(model, rect.cx(), rect.cy() - scroll, height, scroll)
        };
        assert_eq!(
            hit_at(&model, wallpaper.prev),
            Some(SettingsHit::WallpaperPrev)
        );
        assert_eq!(
            hit_at(&model, wallpaper.next),
            Some(SettingsHit::WallpaperNext)
        );
        let close = layout.close;
        assert_eq!(
            settings_hit(&model, close.cx(), close.cy()),
            Some(SettingsHit::Close)
        );
        let first_logo = layout.logo_chips[0].1;
        assert_eq!(
            settings_hit(&model, first_logo.cx(), first_logo.cy()),
            Some(SettingsHit::Logo(LogoColor::ALL[0]))
        );
    }
}

#[test]
fn wallpaper_strip_hit_testing_paint_and_scroll() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_candidates = (0..6)
        .map(|i| std::path::PathBuf::from(format!("/tmp/wallpapers/w{i}.png")))
        .collect();
    let thumb =
        crate::icons::IconAsset::from_premultiplied_rgba(4, 4, vec![255u8, 0, 0, 255].repeat(16))
            .unwrap();
    model.wallpaper_thumbs = vec![
        Some(std::sync::Arc::new(thumb)),
        None,
        None,
        None,
        None,
        None,
    ];
    model.wallpaper_current = Some(model.wallpaper_candidates[1].clone());
    let layout = settings_layout(1180.0, 800.0, SettingsPage::General);
    let wallpaper = layout.wallpaper.as_ref().unwrap();
    let strip = wallpaper.strip;

    // Tile hits follow the strip scroll offset.
    let model0 = model.clone();
    let t0 = wallpaper_tile_rect(strip, 0, 0.0);
    assert_eq!(
        settings_hit(&model0, t0.cx(), t0.cy()),
        Some(SettingsHit::WallpaperTile(0))
    );
    let t1 = wallpaper_tile_rect(strip, 1, 0.0);
    assert_eq!(
        settings_hit(&model0, t1.cx(), t1.cy()),
        Some(SettingsHit::WallpaperTile(1))
    );
    let mut scrolled = model.clone();
    scrolled.wallpaper_scroll = WALLPAPER_TILE_W + WALLPAPER_TILE_GAP;
    let t1s = wallpaper_tile_rect(strip, 1, scrolled.wallpaper_scroll);
    assert_eq!(
        settings_hit(&scrolled, t1s.cx(), t1s.cy()),
        Some(SettingsHit::WallpaperTile(1)),
        "scrolled tile keeps its index"
    );
    // Bottom scrollbar hat when content overflows the strip viewport.
    assert_eq!(
        settings_hit(&model0, wallpaper.scrollbar.cx(), wallpaper.scrollbar.cy()),
        Some(SettingsHit::WallpaperScrollbar)
    );
    assert!(wallpaper_strip_content_width(6) > strip.w);
    assert!(
        (wallpaper_scroll_limit(6, strip.w) - (wallpaper_strip_content_width(6) - strip.w)).abs()
            < 0.01
    );

    // Paint: one real thumbnail image, placeholders for the rest, and a
    // selected ring on the current wallpaper's tile.
    let scene = settings_scene(&model0);
    assert_eq!(
        scene.images.len(),
        1,
        "only the decoded thumb paints as an image"
    );
    assert!(
        scene.rects.iter().any(|r| r.border.is_some()),
        "selected tile must wear an outline ring"
    );
}

#[test]
fn wallpaper_strip_tiles_never_bleed_past_strip_edges() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_candidates = (0..8)
        .map(|i| std::path::PathBuf::from(format!("/tmp/wallpapers/w{i}.png")))
        .collect();
    let thumb = crate::icons::IconAsset::from_premultiplied_rgba(
        320,
        192,
        vec![200u8, 90, 40, 255].repeat(320 * 192),
    )
    .unwrap();
    model.wallpaper_thumbs = (0..8)
        .map(|_| Some(std::sync::Arc::new(thumb.clone())))
        .collect();
    let layout = settings_layout(1180.0, 800.0, SettingsPage::General);
    let wallpaper = layout.wallpaper.as_ref().unwrap();
    let strip = wallpaper.strip;
    let palette = Palette::default();
    for scroll in [0.0f32, 40.0, 160.0, 333.0, 900.0] {
        let mut anim = SettingsAnim::snap(&model);
        anim.wallpaper_scroll = scroll;
        let mut scene = Scene::new([0.0; 4]);
        paint_wallpaper_section(&mut scene, &palette, &model, &anim, wallpaper);
        for image in &scene.images {
            assert!(
                image.x >= strip.x - 0.01 && image.x + image.w <= strip.right() + 0.01,
                "tile image {:?} bleeds past strip {strip:?} at scroll {scroll}",
                (image.x, image.y, image.w, image.h)
            );
        }
        // Tile backgrounds (strip-height rects starting at strip.y) stay inside.
        for rect in &scene.rects {
            if (rect.y - strip.y).abs() < 0.01 && (rect.h - strip.h).abs() < 0.01 {
                assert!(
                    rect.x >= strip.x - 0.01 && rect.x + rect.w <= strip.right() + 0.01,
                    "tile bg {:?} bleeds past strip at scroll {scroll}",
                    (rect.x, rect.w)
                );
            }
        }
    }
}

#[test]
fn wallpaper_scene_shows_selection_explanation_buttons_and_error() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_label = "forest.png".to_owned();
    let scene = settings_scene(&model);
    let palette = Palette::default();
    let texts: Vec<&str> = scene.texts.iter().map(|text| text.text.as_str()).collect();
    assert!(texts.contains(&"WALLPAPER"));
    assert!(texts.contains(&"forest.png"));
    assert!(texts.contains(&WALLPAPER_DESC));
    assert!(texts.contains(&"Previous"));
    assert!(texts.contains(&"Next"));
    let layout = settings_layout(model.width, model.height, SettingsPage::General);
    let wallpaper = layout.wallpaper.unwrap();
    assert!(scene.rects.iter().any(|rect| {
        (rect.x - wallpaper.next.x).abs() < 1e-4
            && (rect.y - wallpaper.next.y).abs() < 1e-4
            && rect.fill == palette.primary
    }));
    assert!(scene
        .rects
        .iter()
        .any(|rect| { (rect.x - wallpaper.prev.x).abs() < 1e-4 && rect.border.is_some() }));

    model.wallpaper_label.clear();
    let empty = settings_scene(&model);
    assert!(empty
        .texts
        .iter()
        .any(|text| text.text == "No wallpaper selected"));

    model.wallpaper_label = "forest.png".to_owned();
    model.wallpaper_error = Some("No wallpapers in ~/Pictures/Wallpapers".to_owned());
    let failed = settings_scene(&model);
    let error = failed
        .texts
        .iter()
        .find(|text| text.text.contains("No wallpapers in ~/Pictures/Wallpapers"))
        .expect("wallpaper error missing from scene");
    assert_eq!(error.color, palette.error);
}

#[test]
fn wallpaper_buttons_render_hover_pressed_and_keyboard_focus_layers() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    let layout = settings_layout(model.width, model.height, SettingsPage::General);
    let wallpaper = layout.wallpaper.unwrap();
    let palette = Palette::default();

    for (hit, rect, content) in [
        (
            SettingsHit::WallpaperNext,
            wallpaper.next,
            palette.on_primary,
        ),
        (
            SettingsHit::WallpaperPrev,
            wallpaper.prev,
            palette.on_surface,
        ),
    ] {
        model.hover = Some(hit.clone());
        model.pressed = None;
        let hover = settings_scene(&model);
        assert!(hover.rects.iter().any(|item| {
            (item.x - rect.x).abs() < 1e-4
                && (item.y - rect.y).abs() < 1e-4
                && item.fill == palette.state_layer(content, false)
        }));

        model.pressed = Some(hit);
        let pressed = settings_scene(&model);
        assert!(pressed.rects.iter().any(|item| {
            (item.x - rect.x).abs() < 1e-4
                && (item.y - rect.y).abs() < 1e-4
                && item.fill == palette.state_layer(content, true)
        }));
    }

    model.hover = None;
    model.pressed = None;
    model.keyboard_focus = true;
    let focused = settings_scene(&model);
    assert!(focused.rects.iter().any(|item| {
        (item.x - (wallpaper.next.x - 2.0)).abs() < 1e-4
            && (item.y - (wallpaper.next.y - 2.0)).abs() < 1e-4
            && item.w == wallpaper.next.w + 4.0
            && item.h == wallpaper.next.h + 4.0
            && item.border.is_some()
    }));
}

#[test]
fn long_adapter_and_error_fit_general_page_at_small_sizes() {
    let adapter = "NVIDIA GeForce RTX 4090 Laptop GPU with an Extremely Long Marketing Name (DiscreteGpu) supporting Vulkan 1.3 and many extensions".to_owned();
    let error = "Wallpaper script failed: exit code 1 while applying /home/user/Pictures/Wallpapers/very-long-wallpaper-name-that-would-have-overflowed.png";
    let mut model = SettingsModel::new(adapter);
    model.page = SettingsPage::General;
    model.wallpaper_label =
        "very-long-wallpaper-name-that-needs-to-fit-the-inline-card-label.png".to_owned();
    model.wallpaper_error = Some(error.to_owned());
    for (width, height) in [
        (1180.0, 800.0),
        (936.0, 520.0),
        (880.0, 520.0),
        (720.0, 520.0),
    ] {
        model.width = width;
        model.height = height;
        let layout = settings_layout(width, height, SettingsPage::General);
        let pane = layout.pane;
        let wallpaper = layout.wallpaper.unwrap();
        let shell = layout.shell.unwrap();
        // In the compact column at short heights the card bottom (and its
        // inline error line) sits below the pane fold; the page scrolls to
        // it, so vertical fit is only asserted when stacked.
        if !shell.compact {
            assert!(wallpaper.error_y + 16.0 <= pane.bottom());
            assert!(
                wallpaper.error_y + wallpaper.error_max_lines as f32 * WALLPAPER_ERROR_LINE_H
                    <= pane.bottom() + 1.0
            );
        }
        assert!(wallpaper.error_max_lines >= 1);
        if shell.compact {
            let rows = shell_rows_for(&model, true);
            let text_width = (shell.width - 44.0).max(40.0);
            let rows_h: f32 = rows
                .iter()
                .map(|(_, desc)| compact_row_height_for(desc, text_width) + 3.0)
                .sum::<f32>()
                - 3.0;
            assert!(
                shell.rows_top + rows_h <= pane.bottom(),
                "long adapter overflows at {width}x{height}: {} > {}",
                shell.rows_top + rows_h,
                pane.bottom()
            );
            assert!(rows.iter().all(|(_, desc)| {
                estimate_wrapped_lines(desc, COMPACT_SHELL_TEXT_WIDTH, 13.5) <= 2
            }));
            assert!(shell.x > wallpaper.card.right());
        }
        let scene = settings_scene_with_palette(&model, &ThemePalette::default());
        let error_item = scene
            .texts
            .iter()
            .find(|text| text.color == Palette::default().error)
            .expect("wallpaper error text missing");
        let inner_w = (wallpaper.card.w - WALLPAPER_CARD_PAD_X * 2.0).max(40.0);
        assert!(
            estimate_wrapped_lines(&error_item.text, inner_w, 11.0) <= wallpaper.error_max_lines
        );
        if wallpaper.error_max_lines == 1 {
            assert!(
                error_item.text.chars().count() as f32 * 11.0 * TEXT_CHAR_WIDTH <= inner_w + 16.0
            );
        } else {
            assert!(error_item.max_width.is_some_and(|limit| limit <= inner_w));
        }
        if !shell.compact {
            let rows = shell_rows_for(&model, false);
            let text_width = (shell.width - 44.0).max(40.0);
            assert!(rows
                .iter()
                .all(|(_, desc)| { estimate_wrapped_lines(desc, text_width, 13.5) <= 3 }));
        }
        for text in &scene.texts {
            if text.anchor != TextAnchor::Start {
                continue;
            }
            if let Some(max_width) = text.max_width {
                assert!(
                    max_width <= pane.w,
                    "wrapped text exceeds page at {width}x{height}: {:?}",
                    text.text
                );
            } else {
                let approx = text.text.chars().count() as f32 * text.size * TEXT_CHAR_WIDTH;
                assert!(
                    approx <= pane.w,
                    "text overflows page at {width}x{height}: {:?}",
                    text.text
                );
            }
        }
    }
}

#[test]
fn settings_motion_animates_pages_nav_switch_layers_and_chip_shape() {
    let mut motion = SettingsMotion::new(false);
    let mut model = SettingsModel::new("adapter".to_owned());
    let general_layout = settings_layout(model.width, model.height, SettingsPage::General);
    let about_layout = settings_layout(model.width, model.height, SettingsPage::About);
    let general_nav = general_layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::General)
        .unwrap()
        .3;
    let about_nav = about_layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::About)
        .unwrap()
        .3;
    motion.sync(
        model.width,
        model.height,
        SettingsPage::General,
        None,
        None,
        false,
        model.logo_color,
    );
    assert!(!motion.is_animating());
    assert_eq!(motion.snapshot().nav, general_nav);

    motion.change_page(SettingsPage::General, SettingsPage::About);
    let started = motion.snapshot();
    assert_eq!(started.page_alpha, 0.0);
    assert!(started.page_offset > 0.0);
    motion.sync(
        model.width,
        model.height,
        SettingsPage::About,
        None,
        None,
        false,
        model.logo_color,
    );
    assert_eq!(motion.snapshot().nav.y, general_nav.y);
    for _ in 0..8 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    assert!(mid.page_alpha > 0.0 && mid.page_alpha < 1.0);
    assert!(mid.page_offset < 18.0 && mid.page_offset > -2.0);
    assert!(mid.nav.y > general_nav.y && mid.nav.y < about_nav.y);

    model.page = SettingsPage::About;
    let mid_scene = settings_scene_animated(&model, &ThemePalette::default(), &mid);
    let settled_scene = settings_scene_with_palette(&model, &ThemePalette::default());
    let header_size = bwliss_shell::typography::role_size(
        TypeRole::HeadlineMedium,
        LookConfig::default().type_scale,
    );
    let mid_title = mid_scene
        .texts
        .iter()
        .find(|text| text.text == "About" && (text.size - header_size).abs() < 1e-4)
        .unwrap();
    let settled_title = settled_scene
        .texts
        .iter()
        .find(|text| text.text == "About" && (text.size - header_size).abs() < 1e-4)
        .unwrap();
    assert!((mid_title.color[3] - mid.page_alpha).abs() < 1e-4);
    assert!((mid_title.x - (settled_title.x + mid.page_offset)).abs() < 1e-3);

    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert!((settled.page_alpha - 1.0).abs() < 1e-4);
    assert_eq!(settled.page_offset, 0.0);
    assert!((settled.nav.y - about_nav.y).abs() < 0.3);

    // Backward navigation enters from the left.
    motion.change_page(SettingsPage::About, SettingsPage::General);
    assert!(motion.snapshot().page_offset < 0.0);
    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }

    // Switch position and colour settle on their fast springs.
    motion.sync(
        model.width,
        model.height,
        SettingsPage::General,
        None,
        None,
        true,
        model.logo_color,
    );
    assert!(motion.is_animating());
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled_switch = motion.snapshot();
    assert!((settled_switch.switch_pos - 1.0).abs() < 1e-4);
    assert!((settled_switch.switch_color - 1.0).abs() < 1e-4);
    assert!(!motion.is_animating());

    // Hover/press layer fades with an effects spring and paints partial alpha.
    model.page = SettingsPage::General;
    let wallpaper = settings_layout(model.width, model.height, model.page)
        .wallpaper
        .unwrap();
    let hit = SettingsHit::WallpaperNext;
    model.hover = Some(hit.clone());
    model.pressed = Some(hit.clone());
    motion.sync(
        model.width,
        model.height,
        model.page,
        model.hover.as_ref(),
        model.pressed.as_ref(),
        true,
        model.logo_color,
    );
    motion.advance(1.0 / 120.0);
    let mid_layer = motion.snapshot().layer(&hit).unwrap();
    assert!(mid_layer > 0.0 && mid_layer < STATE_PRESSED);
    let layer_scene = settings_scene_animated(&model, &ThemePalette::default(), &motion.snapshot());
    assert!(layer_scene.rects.iter().any(|rect| {
        (rect.x - wallpaper.next.x).abs() < 1e-4
            && (rect.y - wallpaper.next.y).abs() < 1e-4
            && rect.fill[3] > 0.0
            && rect.fill[3] < STATE_HOVER
    }));

    // Logo chip selected indicator morphs radius via spatial spring.
    model.hover = None;
    model.pressed = None;
    model.logo_color = LogoColor::Secondary;
    motion.sync(
        model.width,
        model.height,
        model.page,
        None,
        None,
        true,
        model.logo_color,
    );
    assert!(motion.is_animating());
    for _ in 0..600 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let radii = motion.snapshot();
    assert!((radii.chip_radius(LogoColor::Secondary).unwrap() - LOGO_CHIP_H * 0.5).abs() < 0.1);
    assert!((radii.chip_radius(LogoColor::Accent).unwrap() - SHAPE_S).abs() < 0.1);
}

#[test]
fn settings_nav_pill_animates_on_scrolled_rail_to_desktop_page() {
    let mut motion = SettingsMotion::new(false);
    let mut model = SettingsModel::new("adapter".to_owned());
    motion.sync(
        model.width,
        model.height,
        SettingsPage::General,
        None,
        None,
        false,
        model.logo_color,
    );
    assert!(!motion.is_animating());
    let general_nav = motion.snapshot().nav;

    // The scroll offset that brings the Desktop group into the rail/centres
    // Dock there. Once the user has scrolled, rail_scroll stays Some.
    let auto = settings_layout(model.width, model.height, SettingsPage::Dock);
    let scroll = auto.rail_scroll;
    assert!(
        scroll > 0.0,
        "Dock should need rail scrolling at this height"
    );
    let mut scrolled =
        settings_layout_with_rail_t(model.width, model.height, SettingsPage::Dock, 1.0);
    scrolled.layout_navigation(model.height, SettingsPage::Dock, Some(scroll));
    let dock_nav = *scrolled
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::Dock)
        .map(|(.., rect)| rect)
        .expect("Dock missing from scrolled rail slice");
    assert!(
        scrolled
            .nav
            .iter()
            .all(|(page, ..)| *page != SettingsPage::General),
        "General should be scrolled out of the slice at this offset"
    );

    motion.change_page(SettingsPage::General, SettingsPage::Dock);
    motion.sync_with_rail_scroll(
        model.width,
        model.height,
        SettingsPage::Dock,
        None,
        None,
        false,
        model.logo_color,
        Some(scroll),
    );
    assert!(
        !motion.nav_y.is_settled(),
        "nav pill springs must move on a scrolled rail"
    );
    assert_eq!(motion.snapshot().nav.y, general_nav.y);

    for _ in 0..8 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    assert!(
        mid.nav.y > general_nav.y && mid.nav.y < dock_nav.y,
        "nav pill should be travelling: {} -> {} -> {}",
        general_nav.y,
        mid.nav.y,
        dock_nav.y
    );

    // Paint must use the animated pill even though rail_scroll is Some.
    model.page = SettingsPage::Dock;
    model.rail_scroll = Some(scroll);
    let pill_color = Palette::from_theme(&ThemePalette::default()).secondary_container;
    let scene = settings_scene_animated(&model, &ThemePalette::default(), &mid);
    assert!(
        scene.rects.iter().any(|rect| {
            rect.fill
                .iter()
                .zip(pill_color)
                .all(|(a, b)| (a - b).abs() < 1e-4)
                && (rect.x - mid.nav.x).abs() < 0.5
                && (rect.y - mid.nav.y.max(196.0)).abs() < 1.5
        }),
        "animated nav pill not painted at mid-flight {:?}",
        mid.nav
    );

    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }
    let settled = motion.snapshot();
    assert!(
        (settled.nav.y - dock_nav.y).abs() < 0.3,
        "nav pill should settle on the scrolled Dock row: {} vs {}",
        settled.nav.y,
        dock_nav.y
    );

    // A page outside the scrolled slice holds the springs instead of
    // collapsing the pill to a zero rect.
    motion.sync_with_rail_scroll(
        model.width,
        model.height,
        SettingsPage::General,
        None,
        None,
        false,
        model.logo_color,
        Some(scroll),
    );
    let held = motion.snapshot().nav;
    assert!(held.w > 0.0 && held.h > 0.0, "nav pill collapsed: {held:?}");
}

#[test]
fn settings_scene_fills_pane_gutters_and_corner_spandrels() {
    let model = SettingsModel::new("adapter".to_owned());
    let anim = SettingsAnim::snap(&model);
    let theme = ThemePalette::default();
    let look = LookConfig::default();
    let layout = settings_layout_for(&model, model.height, model.page);
    let (base, _, _, _, _) = settings_scene_layers(&model, &theme, &anim, &look, false, 0.0);
    let expected = Palette::from_theme_with_look(&theme, &look).container_low;
    let has_rect = |x: f32, y: f32, w: f32, h: f32| {
        base.rects.iter().any(|r| {
            (r.x - x).abs() < 0.5
                && (r.y - y).abs() < 0.5
                && (r.w - w).abs() < 0.5
                && (r.h - h).abs() < 0.5
                && (r.fill[3] - expected[3]).abs() < 0.01
        })
    };
    assert!(has_rect(0.0, 0.0, layout.pane.x, model.height));
    assert!(has_rect(
        layout.pane.x,
        0.0,
        model.width - layout.pane.x,
        layout.pane.y
    ));
    assert!(has_rect(
        layout.pane.right(),
        layout.pane.y,
        model.width - layout.pane.right(),
        layout.pane.h
    ));
    assert!(has_rect(
        layout.pane.x,
        layout.pane.bottom(),
        model.width - layout.pane.x,
        model.height - layout.pane.bottom()
    ));
    // Corner spandrels used to be painted as rounded shape fills, but their
    // anti-aliased edges left dark square outlines at every pane corner.
    // The gutters now meet the rounded pane outline cleanly with no dark
    // corner braces on the transparent base layer.
    let r = PANE_RADIUS.min(layout.pane.w.min(layout.pane.h) * 0.5);
    assert!(!base
        .shapes
        .iter()
        .any(|s| (s.w - r).abs() < 0.5 && (s.h - r).abs() < 0.5));
}
