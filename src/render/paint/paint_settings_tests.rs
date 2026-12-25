// SPDX-License-Identifier: MPL-2.0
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
fn page_slugs_round_trip_and_fold_to_hosts() {
    assert_eq!(SettingsPage::from_slug("bar"), SettingsPage::Bar);
    assert_eq!(SettingsPage::from_slug("about"), SettingsPage::About);
    assert_eq!(SettingsPage::from_slug("general"), SettingsPage::General);
    assert_eq!(SettingsPage::from_slug("glass"), SettingsPage::Appearance);
    assert_eq!(
        SettingsPage::from_slug("environment"),
        SettingsPage::Environment
    );
    assert_eq!(SettingsPage::from_slug("dock"), SettingsPage::Dock);
    assert_eq!(
        SettingsPage::from_slug("contextmenus"),
        SettingsPage::Titlebar
    );
    assert_eq!(SettingsPage::from_slug("keybinds"), SettingsPage::Input);
    assert_eq!(SettingsPage::from_slug("idle"), SettingsPage::Power);
    assert_eq!(
        SettingsPage::from_slug("notifications"),
        SettingsPage::Notifications
    );
    assert_eq!(
        SettingsPage::from_slug("unknown-page"),
        SettingsPage::Appearance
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
        let wallpaper = layout.wallpaper.expect("general wallpaper section missing");
        let pane = layout.pane;
        assert!(wallpaper.card.x >= pane.x && wallpaper.card.right() <= pane.right());
        assert_eq!(wallpaper.card.w, layout.content_w, "{width}x{height}");
        assert_eq!(wallpaper.card.x, layout.content_x, "{width}x{height}");
        assert!(wallpaper.prev.w >= 84.0 && wallpaper.next.w >= 84.0);
        assert!(wallpaper.prev.right() < wallpaper.next.x);
        assert_eq!(wallpaper.prev.y, wallpaper.next.y);
        assert_eq!(wallpaper.prev.h, wallpaper.next.h);
        assert!(wallpaper.next.right() <= wallpaper.card.right());
        assert!(
            wallpaper.prev.x >= wallpaper.card.x && wallpaper.prev.y >= wallpaper.card.y,
            "buttons escape the card at {width}x{height}"
        );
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
        let mut app_model = model.clone();
        app_model.page = SettingsPage::Appearance;
        let app_layout = settings_layout(width, height, SettingsPage::Appearance);
        let first_logo = app_layout.logo_chips[0].1;
        assert_eq!(
            settings_hit(&app_model, first_logo.cx(), first_logo.cy()),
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
    assert_eq!(
        (t0.cx() - strip.cx()).abs() < 0.01,
        true,
        "first tile centers at scroll 0"
    );
    let expected_limit = 5.0 * (WALLPAPER_TILE_W + WALLPAPER_TILE_GAP);
    assert!(
        (wallpaper_scroll_limit(6, strip.w) - expected_limit).abs() < 0.01,
        "scroll limit must center the last tile"
    );
    let t5_end = wallpaper_tile_rect(strip, 5, expected_limit);
    assert!(
        (t5_end.cx() - strip.cx()).abs() < 0.01,
        "last tile centers at max scroll"
    );

    // Paint: only the decoded thumb paints as a perspective 3D card, placeholders
    // for the rest, and a selected ring on the current wallpaper's tile.
    let scene = settings_scene(&model0);
    assert!(
        !scene.card3ds.is_empty(),
        "the decoded thumb must paint as a 3D card"
    );
    let first_asset = &scene.card3ds[0].asset;
    assert!(
        scene.card3ds.iter().all(|card| std::sync::Arc::ptr_eq(&card.asset, first_asset)),
        "only the decoded thumb asset may paint as 3D cards"
    );
    assert!(
        scene.rects.iter().any(|r| r.border.is_some()),
        "selected tile must wear an outline ring"
    );
}

#[test]
fn wallpaper_3d_cards_face_center_and_vertical_scroll_uses_vertical_limit() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_candidates = (0..8)
        .map(|i| std::path::PathBuf::from(format!("/tmp/wallpapers/w{i}.png")))
        .collect();
    let thumb = crate::icons::IconAsset::from_premultiplied_rgba(
        64,
        36,
        vec![120u8, 160, 220, 255].repeat(64 * 36),
    )
    .unwrap();
    model.wallpaper_thumbs = (0..8)
        .map(|_| Some(std::sync::Arc::new(thumb.clone())))
        .collect();

    // Horizontal: left card tilts positively (normal +X), right card negatively (normal -X).
    let layout_h = settings_layout(1180.0, 800.0, SettingsPage::General);
    let wp_h = layout_h.wallpaper.as_ref().unwrap();
    let mut anim_h = SettingsAnim::snap(&model);
    anim_h.wallpaper_scroll = wallpaper_scroll_limit(8, wp_h.strip.w) * 0.5;
    let mut scene_h = Scene::new([0.0; 4]);
    paint_wallpaper_section(&mut scene_h, &Palette::default(), &model, &anim_h, wp_h);
    let cx = wp_h.strip.cx();
    let left = scene_h.card3ds.iter().find(|c| c.center[0] < cx - 80.0).expect("left card");
    let right = scene_h.card3ds.iter().find(|c| c.center[0] > cx + 80.0).expect("right card");
    assert!(left.rot_y > 0.0 && left.basis().2[0] > 0.0, "left wing must face center");
    assert!(right.rot_y < 0.0 && right.basis().2[0] < 0.0, "right wing must face center");
    assert!(left.blur > 0.0 && right.blur > 0.0, "off-center wings must blur");
    assert!(left.dim_far > left.dim_near, "wings must dim gradiently outward");

    // Vertical: index 0 centers at scroll 0 and index 7 centers at limit.
    model.pref_extra.insert(
        "wallpaperScrollAxis".to_owned(),
        serde_json::Value::String("vertical".to_owned()),
    );
    let layout_v = wallpaper_content_layout(&model, 900.0);
    let wp_v = layout_v.wallpaper.as_ref().unwrap();
    let limit_v = wallpaper_scroll_limit_for(&model, wp_v.strip);
    let expected_v = wallpaper_vertical_scroll_limit(8, wallpaper_vertical_step());
    assert!((wallpaper_scroll_to_vertical(limit_v) - expected_v).abs() < 0.05);
    let first_v = wallpaper_vertical_tile_rect(
        wp_v.strip,
        0,
        VERTICAL_TILE_W_SETTINGS,
        VERTICAL_TILE_H_SETTINGS,
        wallpaper_vertical_step(),
        0.0,
    );
    let last_v = wallpaper_vertical_tile_rect(
        wp_v.strip,
        7,
        VERTICAL_TILE_W_SETTINGS,
        VERTICAL_TILE_H_SETTINGS,
        wallpaper_vertical_step(),
        wallpaper_scroll_to_vertical(limit_v),
    );
    assert!((first_v.cy() - wp_v.strip.cy()).abs() < 0.05);
    assert!((last_v.cy() - wp_v.strip.cy()).abs() < 0.05);
    let metrics = settings_wallpaper_scrollbar_metrics(&model, &layout_v, 0.0)
        .expect("vertical scrollbar metrics");
    assert!(metrics.track.h > metrics.track.w, "vertical scrollbar track must be tall");
}

#[test]
fn wallpaper_content_layout_is_the_painted_strip_at_every_window_height() {
    // Regression: drag/wheel geometry used to build the strip layout at
    // the *window* height while painting used the content height
    // (max(h, 900)). Tile height depends on that height, so at e.g.
    // 1180x700 the drag track/limit did not match the painted thumb —
    // grabbing it jumped the strip most of the way to the end. The
    // strip is also full-width stacked at every height now (no shell
    // column beside it), which this asserts directly below.
    for (w, h) in [
        (1180.0, 800.0),
        (1180.0, 700.0),
        (1000.0, 750.0),
        (1400.0, 800.0),
    ] {
        let mut model = SettingsModel::new("adapter".to_owned());
        model.page = SettingsPage::General;
        model.width = w;
        model.height = h;
        model.wallpaper_candidates = (0..36)
            .map(|i| std::path::PathBuf::from(format!("/tmp/w{i}.png")))
            .collect();
        let painted = with_pref_layout(
            settings_layout_for(&model, h.max(900.0), model.page),
            &model,
        );
        let geometry = wallpaper_content_layout(&model, h.max(900.0));
        assert_eq!(
            geometry
                .wallpaper
                .as_ref()
                .map(|wp| (wp.card, wp.strip, wp.scrollbar)),
            painted
                .wallpaper
                .as_ref()
                .map(|wp| (wp.card, wp.strip, wp.scrollbar)),
            "strip geometry diverges from paint at {w}x{h}"
        );
        let wp = geometry.wallpaper.as_ref().unwrap();
        assert!(
            (wp.strip.x - (wp.card.x + WALLPAPER_STRIP_INSET_X)).abs() < 1e-4
                && (wp.strip.w - (wp.card.w - WALLPAPER_STRIP_INSET_X * 2.0)).abs() < 1e-4,
            "strip not full-width at {w}x{h}: strip {:?} card {:?}",
            wp.strip,
            wp.card
        );
    }
}

#[test]
fn wallpaper_scrollbar_hit_pad_grabs_near_thumb_without_stealing_neighbours() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_candidates = (0..6)
        .map(|i| std::path::PathBuf::from(format!("/tmp/w{i}.png")))
        .collect();
    let content_height = model.height.max(900.0);
    let layout = wallpaper_content_layout(&model, content_height);
    let wallpaper = layout.wallpaper.as_ref().unwrap();
    let sb = wallpaper.scrollbar;
    let hit = |x: f32, y: f32| settings_hit_scrolled(&model, x, y, content_height, 0.0);
    // On the track itself.
    assert_eq!(hit(sb.cx(), sb.cy()), Some(SettingsHit::WallpaperScrollbar));
    // A few px above/below the thin painted thumb still grab it (the
    // reported "cursor far from the bar" miss), inside the layout gaps.
    assert_eq!(
        hit(sb.cx(), sb.y - 3.0),
        Some(SettingsHit::WallpaperScrollbar)
    );
    assert_eq!(
        hit(sb.cx(), sb.bottom() + 7.0),
        Some(SettingsHit::WallpaperScrollbar)
    );
    // Neighbours keep their hits: tiles above, buttons below.
    let tile = wallpaper_tile_rect(wallpaper.strip, 0, 0.0);
    assert_eq!(
        hit(tile.cx(), tile.cy()),
        Some(SettingsHit::WallpaperTile(0))
    );
    assert_eq!(
        hit(wallpaper.prev.cx(), wallpaper.prev.cy()),
        Some(SettingsHit::WallpaperPrev)
    );
    assert_eq!(
        hit(wallpaper.next.cx(), wallpaper.next.cy()),
        Some(SettingsHit::WallpaperNext)
    );
}

#[test]
fn wallpaper_scrollbar_drag_preserves_the_grab_point() {
    let mut model = SettingsModel::new("adapter".to_owned());
    model.page = SettingsPage::General;
    model.wallpaper_candidates = (0..36)
        .map(|i| std::path::PathBuf::from(format!("/tmp/w{i}.png")))
        .collect();
    let content_height = model.height.max(900.0);
    let layout = wallpaper_content_layout(&model, content_height);
    let metrics =
        settings_wallpaper_scrollbar_metrics(&model, &layout, 1200.0).expect("scrollbar metrics");
    let limit = wallpaper_scroll_limit(36, layout.wallpaper.as_ref().unwrap().strip.w);
    let drag = |dx: f32| {
        wallpaper_scrollbar_drag_offset(1200.0, dx, metrics.track.w, metrics.thumb.w, limit)
    };
    // Pressing the thumb and not moving must not jump the strip
    // (re-centring the thumb on the pointer used to jump it).
    assert!(
        (drag(0.0) - 1200.0).abs() < 1e-3,
        "grab jumped to {}",
        drag(0.0)
    );
    // Full travel in either direction reaches exactly the ends.
    let travel = metrics.track.w - metrics.thumb.w;
    assert!(
        (drag(travel) - limit).abs() < 1e-3,
        "end {} vs limit {limit}",
        drag(travel)
    );
    assert_eq!(drag(-travel), 0.0);
    // Delta scales linearly with pointer travel, clamped at the ends.
    let mid = drag(travel * 0.1);
    assert!((mid - (1200.0 + limit * 0.1)).abs() < 1e-3, "mid {mid}");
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
        for card in &scene.card3ds {
            let bounds = card.projected_bounds().expect("card projected bounds");
            assert!(
                bounds[0] >= strip.x - 0.01
                    && bounds[0] + bounds[2] <= strip.right() + 0.01
                    && bounds[1] >= strip.y - 0.01
                    && bounds[1] + bounds[3] <= strip.bottom() + 0.01,
                "3D card bounds {bounds:?} bleed past strip {strip:?} at scroll {scroll}"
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
        assert!(wallpaper.error_max_lines >= 1);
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
    let mut motion = SettingsMotion::new();
    let mut model = SettingsModel::new("adapter".to_owned());
    let general_layout = settings_layout(model.width, model.height, SettingsPage::Appearance);
    let about_layout = settings_layout(model.width, model.height, SettingsPage::About);
    let general_nav = general_layout
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::Appearance)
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
        SettingsPage::Appearance,
        None,
        None,
        model.logo_color,
    );
    assert!(!motion.is_animating());
    assert_eq!(motion.snapshot().nav, general_nav);

    motion.change_page(SettingsPage::Appearance, SettingsPage::About);
    let started = motion.snapshot();
    assert_eq!(started.page_alpha, 0.0);
    assert!(started.page_offset > 0.0);
    motion.sync(
        model.width,
        model.height,
        SettingsPage::About,
        None,
        None,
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
    motion.change_page(SettingsPage::About, SettingsPage::Appearance);
    assert!(motion.snapshot().page_offset < 0.0);
    for _ in 0..1200 {
        if !motion.is_animating() {
            break;
        }
        motion.advance(1.0 / 120.0);
    }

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
fn settings_nav_pill_animates_on_scrolled_rail_to_last_page() {
    let mut motion = SettingsMotion::new();
    let mut model = SettingsModel::new("adapter".to_owned());
    motion.sync(
        model.width,
        model.height,
        SettingsPage::Appearance,
        None,
        None,
        model.logo_color,
    );
    assert!(!motion.is_animating());
    let appearance_nav = motion.snapshot().nav;

    // The scroll offset that brings the Shell group into the rail/centres
    // About there. Once the user has scrolled, rail_scroll stays Some.
    let auto = settings_layout(model.width, model.height, SettingsPage::About);
    let scroll = auto.rail_scroll;
    assert!(
        scroll > 0.0,
        "About should need rail scrolling at this height"
    );
    let mut scrolled =
        settings_layout_with_rail_t(model.width, model.height, SettingsPage::About, 1.0);
    scrolled.layout_navigation(model.height, SettingsPage::About, Some(scroll));
    let about_nav = *scrolled
        .nav
        .iter()
        .find(|(page, ..)| *page == SettingsPage::About)
        .map(|(.., rect)| rect)
        .expect("About missing from scrolled rail slice");
    assert!(
        scrolled
            .nav
            .iter()
            .all(|(page, ..)| *page != SettingsPage::Appearance),
        "Appearance should be scrolled out of the slice at this offset"
    );

    motion.change_page(SettingsPage::Appearance, SettingsPage::About);
    motion.sync_with_rail_scroll(
        model.width,
        model.height,
        SettingsPage::About,
        None,
        None,
        model.logo_color,
        Some(scroll),
    );
    assert!(
        !motion.nav_y.is_settled(),
        "nav pill springs must move on a scrolled rail"
    );
    assert_eq!(motion.snapshot().nav.y, appearance_nav.y);

    for _ in 0..8 {
        motion.advance(1.0 / 120.0);
    }
    let mid = motion.snapshot();
    assert!(
        mid.nav.y > appearance_nav.y && mid.nav.y < about_nav.y,
        "nav pill should be travelling: {} -> {} -> {}",
        appearance_nav.y,
        mid.nav.y,
        about_nav.y
    );

    // Paint must use the animated pill even though rail_scroll is Some.
    model.page = SettingsPage::About;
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
        (settled.nav.y - about_nav.y).abs() < 0.3,
        "nav pill should settle on the scrolled About row: {} vs {}",
        settled.nav.y,
        about_nav.y
    );

    // A page outside the scrolled slice holds the springs instead of
    // collapsing the pill to a zero rect.
    motion.sync_with_rail_scroll(
        model.width,
        model.height,
        SettingsPage::Appearance,
        None,
        None,
        model.logo_color,
        Some(scroll),
    );
    let held = motion.snapshot().nav;
    assert!(held.w > 0.0 && held.h > 0.0, "nav pill collapsed: {held:?}");
}

#[test]
fn settings_glass_has_one_continuous_base_without_corner_cutouts() {
    let model = SettingsModel::new("adapter".to_owned());
    let anim = SettingsAnim::snap(&model);
    let theme = ThemePalette::default();
    let look = LookConfig::default();
    let (base, _, _, _, _) = settings_scene_layers(&model, &theme, &anim, &look, false, 0.0);
    let background = base.rects.first().expect("window background");
    assert_eq!(
        (background.x, background.y, background.w, background.h),
        (0.0, 0.0, model.width, model.height)
    );
    assert_eq!(background.radii, [0.0; 4]);
    assert_eq!(background.fill[3], 0.76 + 0.18 * look.glass_alpha);
}
