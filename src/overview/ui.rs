// SPDX-License-Identifier: MPL-2.0
//! Overview scene construction helpers and their tests.

use super::*;
use crate::render::icon_vcenter;

/// Pictures the panel is drawn with, as far as they are loaded yet.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverviewPictures<'a> {
    pub wallpaper: Option<&'a Arc<IconAsset>>,
    /// Window contents by window id.
    pub windows: Option<&'a HashMap<u64, Arc<IconAsset>>>,
    /// App icons by window id.
    pub icons: Option<&'a HashMap<u64, Arc<IconAsset>>>,
}

#[derive(Clone, Debug)]
pub struct OverviewUi {
    /// Drawn in order. Within one scene pictures always cover rectangles.
    pub layers: Vec<Scene>,
    pub layout: OverviewLayout,
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect {
        x: lerp(a.x, b.x, t),
        y: lerp(a.y, b.y, t),
        w: lerp(a.w, b.w, t).max(1.0),
        h: lerp(a.h, b.h, t).max(1.0),
    }
}

fn outline(scene: &mut Scene, rect: Rect, radius: f32, width: f32, color: Rgba) {
    scene.outlined_round_rect(
        rect.x, rect.y, rect.w, rect.h, radius, width, [0.0; 4], color,
    );
}

pub fn build_overview_ui(
    state: &OverviewState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
    pictures: OverviewPictures<'_>,
) -> OverviewUi {
    let layout = overview_layout(state, look, width, height, now_ms);
    let frame = layout.frame;
    let mut back = Scene::new([0.0; 4]);
    if frame.card_alpha <= 0.001 {
        return OverviewUi {
            layers: vec![back],
            layout,
        };
    }

    // The panel grows out of its bar module and its content zooms along with it.
    let settled = layout.card;
    let edge = Rect {
        x: settled.x + settled.w * 0.04,
        y: if state.from_bottom {
            settled.bottom() - settled.h * 0.86
        } else {
            settled.y
        },
        w: settled.w * 0.92,
        h: settled.h * 0.86,
    };
    let card = lerp_rect(state.anchor.unwrap_or(edge), settled, frame.morph);
    let settled_radius = look.rad(28.0);
    let radius = match state.anchor {
        Some(anchor) => lerp(anchor.h * 0.5, settled_radius, frame.morph.clamp(0.0, 1.0)),
        None => settled_radius,
    }
    .clamp(0.0, card.w.min(card.h) * 0.5);
    let radii = look.bar_panel_radii(radius, (card.x, card.right()), None);
    back.outlined_round_rect_radii(
        card.x,
        card.y,
        card.w,
        card.h,
        radii,
        1.0,
        rgba(
            theme.surface_container,
            look.glass_alpha.clamp(0.42, 0.94) * frame.card_alpha,
        ),
        rgba(theme.outline_variant, 0.50 * frame.card_alpha),
    );

    let zoom = (card.w / settled.w).min(card.h / settled.h);
    let shift = (card.cx() - settled.cx(), card.cy() - settled.cy());
    let place = |onto: &mut Scene, scene: &Scene, alpha: f32| {
        onto.append_scaled_transformed(scene, (settled.cx(), settled.cy()), zoom, shift, alpha);
    };

    let alpha = frame.content_alpha;
    let mut tiles = Scene::new([0.0; 4]);
    if state.model.multi_display {
        let size = look.fs(12.0).max(9.0);
        for group in layout.groups.iter().filter(|group| !group.label.is_empty()) {
            tiles.text(
                group.heading.x,
                text_vcenter(group.heading.cy(), size),
                group.label.clone(),
                size,
                550,
                rgba(theme.on_surface_variant, alpha),
                FontFamily::Sans,
            );
        }
    }

    let tile_radius = look.rad(16.0).min(layout.tile_h * 0.2);
    let window_radius = look.rad(10.0).min(layout.tile_h * 0.12);
    let mut outlines = Scene::new([0.0; 4]);
    let mut windows = Vec::new();
    for tile in &layout.tiles {
        let grow = state.tile_growth(tile.index) * look.dp(3.0);
        let rect = Rect {
            x: tile.tile.x - grow,
            y: tile.tile.y - grow * tile.tile.h / tile.tile.w,
            w: tile.tile.w + grow * 2.0,
            h: tile.tile.h * (1.0 + grow * 2.0 / tile.tile.w),
        };
        // The wallpaper is darkened by letting the black behind it through.
        let lit = if tile.drop_target || tile.hovered {
            0.95
        } else {
            0.78
        };
        if let Some(wallpaper) = pictures.wallpaper.filter(|_| !tile.plus) {
            tiles.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                tile_radius,
                rgba([0; 3], alpha),
            );
            tiles.image_rounded(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                tile_radius,
                Arc::clone(wallpaper),
                lit * alpha,
            );
            tiles.cover_crop_last_image();
        } else {
            tiles.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                tile_radius,
                rgba(theme.surface_container_highest, lit * alpha),
            );
        }
        if tile.plus {
            let size = (rect.h * 0.34).clamp(14.0, look.dp(34.0));
            outlines.text_anchored(
                rect.cx(),
                icon_vcenter(rect.cy(), size),
                "add",
                size,
                400,
                rgba(theme.on_surface_variant, alpha),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        if tile.drop_target || tile.selected {
            outline(
                &mut outlines,
                rect,
                tile_radius,
                look.dp(3.0),
                rgba(theme.primary, alpha),
            );
        } else if tile.active {
            outline(
                &mut outlines,
                rect,
                tile_radius,
                look.dp(3.0),
                rgba([0; 3], 0.85 * alpha),
            );
        }
        windows.extend(&tile.windows);
    }

    // Windows on their way to another place pass over the others.
    let (moving, resting): (Vec<&WindowLayout>, Vec<_>) = windows.into_iter().partition(|window| {
        let shown = state.shown_rect(window);
        window.dragged
            || (shown.x - window.rect.x).abs() + (shown.y - window.rect.y).abs() > 1.0
    });
    let mut layers = vec![back];
    let mut content = Scene::new([0.0; 4]);
    place(&mut content, &tiles, 1.0);
    layers.push(content);
    for (group, outlines) in [(resting, outlines), (moving, Scene::new([0.0; 4]))] {
        let mut pictures_scene = Scene::new([0.0; 4]);
        let mut outlines = outlines;
        for window in group {
            paint_window(
                &mut pictures_scene,
                &mut outlines,
                window,
                state.shown_rect(window),
                window_radius,
                alpha,
                state.picture_alpha(window.id),
                theme,
                look,
                pictures,
            );
        }
        for scene in [pictures_scene, outlines] {
            if scene.rects.is_empty() && scene.images.is_empty() && scene.texts.is_empty() {
                continue;
            }
            let mut placed = Scene::new([0.0; 4]);
            place(&mut placed, &scene, 1.0);
            layers.push(placed);
        }
    }
    OverviewUi { layers, layout }
}

#[allow(clippy::too_many_arguments)]
fn paint_window(
    scene: &mut Scene,
    outlines: &mut Scene,
    window: &WindowLayout,
    rect: Rect,
    radius: f32,
    alpha: f32,
    picture_alpha: f32,
    theme: &ThemePalette,
    look: &LookConfig,
    pictures: OverviewPictures<'_>,
) {
    let radius = radius.min(rect.w.min(rect.h) * 0.3);
    let alpha = if window.dragged { alpha * 0.94 } else { alpha };
    let picture = pictures.windows.and_then(|windows| windows.get(&window.id));
    if picture.is_none() || picture_alpha < 1.0 {
        scene.round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            rgba(theme.surface_container_highest, 0.92 * alpha),
        );
    }
    if let Some(picture) = picture {
        scene.image_rounded(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            Arc::clone(picture),
            alpha * picture_alpha,
        );
    }
    let side = (rect.w.min(rect.h) * 0.36)
        .min(look.dp(44.0))
        .max(look.dp(12.0));
    if let Some(icon) = pictures.icons.and_then(|icons| icons.get(&window.id)) {
        scene.image(
            rect.cx() - side * 0.5,
            rect.cy() - side * 0.5,
            side,
            side,
            Arc::clone(icon),
            alpha,
        );
    }
    if window.dragged || window.focused || window.hovered {
        let strength = if window.dragged || window.focused {
            1.0
        } else {
            0.55
        };
        outline(
            outlines,
            rect,
            radius,
            look.dp(2.0).max(1.5),
            rgba(theme.primary, strength * alpha),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor() -> OverviewMonitor {
        OverviewMonitor::new("", "Display", 1920.0, 1080.0).focused(true)
    }

    fn sample_windows() -> Vec<OverviewWindow> {
        vec![
            OverviewWindow::new(1, "Editor", "code", 1, "").with_rect(0.0, 0.0, 960.0, 1080.0),
            OverviewWindow::new(2, "Browser", "firefox", 1, "")
                .with_rect(960.0, 0.0, 960.0, 1080.0),
            OverviewWindow::new(3, "Terminal", "kitty", 2, "")
                .with_rect(100.0, 100.0, 1000.0, 700.0),
        ]
    }

    fn look() -> LookConfig {
        let mut look = LookConfig::default();
        look.blur = 0.5;
        look.glass_alpha = 0.6;
        look
    }

    #[test]
    fn model_builds_tiles_and_clamps_geometry() {
        let windows = vec![
            OverviewWindow::new(1, "Offscreen", "app", 1, "")
                .with_rect(-500.0, -200.0, 800.0, 400.0),
            OverviewWindow::new(2, "Huge", "app", 1, "").with_rect(-100.0, -100.0, 5000.0, 5000.0),
            OverviewWindow::new(3, "Invalid", "app", 2, "").with_rect(0.0, 0.0, 0.0, 100.0),
            OverviewWindow::new(4, "NaN", "app", 2, "").with_rect(f32::NAN, 0.0, 100.0, 100.0),
        ];
        let model = model_from_windows(&windows, &[monitor()], 1, 4);
        assert_eq!(model.tiles.len(), 4);
        assert_eq!(model.tiles[0].workspace, Some(1));
        assert!(model.tiles[0].active);
        assert!(model.tiles[1].active == false);
        let ws1 = &model.tiles[0].windows;
        assert_eq!(ws1.len(), 2);

        assert_eq!(ws1[0].clamped, [0.0, 0.0, 300.0, 200.0]);
        assert_eq!(ws1[0].norm[0], 0.0);
        assert!((ws1[0].norm[2] - 300.0 / 1920.0).abs() < 1e-6);

        assert_eq!(ws1[1].clamped, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(ws1[1].norm, [0.0, 0.0, 1.0, 1.0]);

        let ws2 = &model.tiles[1].windows;
        assert!(ws2.iter().all(|w| w.id != 3));

        let far = vec![
            OverviewWindow::new(9, "Far", "app", 1, "").with_rect(5000.0, 5000.0, 100.0, 100.0)
        ];
        let model = model_from_windows(&far, &[monitor()], 1, 1);
        assert!(model.tiles[0].windows.is_empty());
        assert_eq!(model.free_workspace_id(), 2);
    }

    #[test]
    fn model_handles_multi_monitor_split_and_shared() {
        let monitors = vec![
            OverviewMonitor::new("DP-1", "Left Panel", 1920.0, 1080.0)
                .with_workspaces([1, 2])
                .focused(true),
            OverviewMonitor::new("HDMI-A-1", "Right Panel", 2560.0, 1440.0).with_workspaces([3, 4]),
        ];
        let mut windows = sample_windows();
        windows.push(
            OverviewWindow::new(4, "Notes", "notes", 3, "HDMI-A-1")
                .with_rect(0.0, 0.0, 800.0, 600.0),
        );
        let split = OverviewModel::from_windows(&windows, &monitors, 1, 4);
        assert!(split.multi_display);
        assert!(split.workspaces_split);
        assert_eq!(split.groups.len(), 2);
        assert_eq!(split.groups[0].key, "DP-1");
        assert_eq!(split.groups[0].slots.len(), 2);
        assert_eq!(split.groups[1].slots.len(), 2);
        assert!(split.groups.iter().all(|g| g.plus.is_none()));
        assert_eq!(split.tiles[0].monitor, "DP-1");
        assert_eq!(split.tiles[2].monitor, "HDMI-A-1");

        let ws3 = split.tile_for_workspace(3).unwrap();
        assert_eq!(ws3.windows.len(), 1);
        assert_eq!(ws3.windows[0].id, 4);

        let shared =
            OverviewModel::from_windows(&windows, &monitors, 1, 4).with_workspaces_split(false);
        assert!(!shared.workspaces_split);
        assert_eq!(shared.groups.len(), 2);
        assert!(shared.groups.iter().all(|g| g.plus.is_some()));

        let regular: Vec<u32> = shared.tiles.iter().filter_map(|t| t.workspace).collect();
        assert_eq!(regular, vec![1, 2, 3, 4]);
        let plus_tiles: Vec<&WorkspaceTileModel> = shared.tiles.iter().filter(|t| t.plus).collect();
        assert_eq!(plus_tiles.len(), 2);
        assert_eq!(shared.tiles.len(), 6);
    }

    #[test]
    fn layout_grid_and_hit_testing() {
        let look = look();
        let windows = sample_windows();
        let model = model_from_windows(&windows, &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        state.open_at(1_000);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 5_000);
        assert_eq!(layout.reveal, 1.0);
        assert_eq!(layout.tiles.len(), 3);
        assert_eq!(layout.visual_order.len(), 3);
        assert!(layout.card.x >= 0.0 && layout.card.right() <= 1920.0);
        assert!(layout.card.y >= 0.0 && layout.card.bottom() <= 1080.0);
        assert!(layout.tile_w > 24.0 && layout.tile_h > 16.0);

        for (i, a) in layout.tiles.iter().enumerate() {
            for b in layout.tiles.iter().skip(i + 1) {
                let overlap = a.tile.x < b.tile.right()
                    && b.tile.x < a.tile.right()
                    && a.tile.y < b.tile.bottom()
                    && b.tile.y < a.tile.bottom();
                assert!(!overlap, "tiles {i} and {} overlap", b.index);
            }
        }

        for tile in &layout.tiles {
            for window in &tile.windows {
                assert!(window.rect.x >= tile.tile.x - 0.01);
                assert!(window.rect.y >= tile.tile.y - 0.01);
                assert!(window.rect.right() <= tile.tile.right() + 0.01);
                assert!(window.rect.bottom() <= tile.tile.bottom() + 0.01);
            }
        }

        let ws2 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(2))
            .unwrap();
        assert_eq!(
            layout.hit_test(ws2.tile.x + 2.0, ws2.tile.y + 2.0),
            OverviewHit::Tile(ws2.index)
        );
        let win = &ws2.windows[0];
        assert_eq!(
            layout.hit_test(win.rect.cx(), win.rect.cy()),
            OverviewHit::Window {
                tile: ws2.index,
                window: win.id
            }
        );
        assert_eq!(
            layout.hit_test(layout.card.x + 1.0, layout.card.y + 1.0),
            OverviewHit::Card
        );
        assert_eq!(layout.hit_test(1.0, 1.0), OverviewHit::Backdrop);
    }

    #[test]
    fn keyboard_selection_moves_and_activates() {
        let look = look();
        let windows = sample_windows();
        let model = model_from_windows(&windows, &[monitor()], 1, 4);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1600.0, 900.0, 500);

        assert_eq!(
            state.model.tiles[state.selected.unwrap()].workspace,
            Some(1)
        );
        let start = state.selected.unwrap();
        state.move_selection(1, 0, &layout);
        assert_ne!(state.selected, Some(start));
        state.move_selection(-1, 0, &layout);
        assert_eq!(state.selected, Some(start));

        state.move_selection(-1, 0, &layout);
        assert_eq!(state.selected, layout.visual_order.last().copied());

        let mut wide_windows = windows.clone();
        wide_windows.truncate(3);
        let model = model_from_windows(&wide_windows, &[monitor()], 1, 6);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1600.0, 900.0, 500);
        state.select(0);
        state.move_selection(0, 1, &layout);

        assert!(state.selected.is_some());

        state.select(1);
        let outcome = state.activate_selection(&layout, 1_000);
        assert!(matches!(
            outcome,
            Some(OverviewOutcome::FocusWorkspace { .. })
        ));
        assert!(!state.open);
    }

    #[test]
    fn drag_window_between_workspaces_and_across_monitors() {
        let look = look();
        let monitors = vec![
            OverviewMonitor::new("DP-1", "Display 1", 1920.0, 1080.0)
                .with_workspaces([1, 2])
                .focused(true),
            OverviewMonitor::new("DP-2", "Display 2", 1920.0, 1080.0).with_workspaces([3, 4]),
        ];
        let windows = sample_windows();
        let model = OverviewModel::from_windows(&windows, &monitors, 1, 4);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);

        let ws1_tile = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let ws3_tile = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(3))
            .unwrap();
        let window = &ws1_tile.windows[0];
        let start = (window.rect.cx(), window.rect.cy());
        assert_eq!(
            state.pointer_press(start.0, start.1, &layout, 100),
            DragOutcome::Pressed { window: window.id }
        );

        assert_eq!(
            state.pointer_move(start.0 + 1.0, start.1, &layout, 110),
            DragOutcome::None
        );

        let target = (ws3_tile.tile.x + 8.0, ws3_tile.tile.y + 8.0);
        match state.pointer_move(target.0, target.1, &layout, 120) {
            DragOutcome::Dragging {
                window: id,
                target_tile,
            } => {
                assert_eq!(id, window.id);
                assert_eq!(target_tile, Some(ws3_tile.index));
            }
            other => panic!("expected dragging, got {other:?}"),
        }
        assert!(state.is_dragging());
        let outcome = state.pointer_release(target.0, target.1, &layout, 130);
        assert_eq!(
            outcome,
            DragOutcome::Moved {
                window: window.id,
                from_workspace: 1,
                to_workspace: 3,
                to_monitor: Some("DP-2".into()),
            }
        );
        assert!(!state.is_dragging());
        assert_eq!(state.pending_moves.len(), 1);
        assert_eq!(state.pending_moves[0].to_workspace, 3);

        let effective = state.effective_windows();
        let moved = effective.iter().find(|w| w.id == window.id).unwrap();
        assert_eq!(moved.workspace, 3);
        assert_eq!(moved.monitor, "DP-2");
        let layout2 = overview_layout(&state, &look, 1920.0, 1080.0, 600);
        let ws3_after = layout2
            .tiles
            .iter()
            .find(|t| t.workspace == Some(3))
            .unwrap();
        assert!(ws3_after.windows.iter().any(|w| w.id == window.id));
        let ws1_after = layout2
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        assert!(!ws1_after.windows.iter().any(|w| w.id == window.id));
    }

    #[test]
    fn dropping_onto_another_window_still_moves_and_same_tile_cancels() {
        let look = look();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let from = &layout.tiles[0].windows[0];
        let onto = &layout.tiles[1].windows[0];

        state.pointer_press(from.rect.cx(), from.rect.cy(), &layout, 10);
        state.pointer_move(onto.rect.cx(), onto.rect.cy(), &layout, 20);
        let dragged = state.drag_rect().unwrap();
        assert!((dragged.cx() - onto.rect.cx()).abs() < 0.01);
        state.advance(20, &look, false, &overview_layout(&state, &look, 1920.0, 1080.0, 500));
        assert_eq!(
            state.pointer_release(onto.rect.cx(), onto.rect.cy(), &layout, 30),
            DragOutcome::Moved {
                window: from.id,
                from_workspace: 1,
                to_workspace: 2,
                to_monitor: None,
            }
        );

        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let moved = layout.tiles[1]
            .windows
            .iter()
            .find(|window| window.id == from.id)
            .unwrap();
        assert_eq!(state.shown_rect(moved), dragged);
        assert!(state.advance(40, &look, false, &layout));
        for step in 0..60 {
            state.advance(60 + step * 16, &look, false, &layout);
        }
        assert_eq!(state.shown_rect(moved), moved.rect);

        let window = layout.tiles[1].windows.last().unwrap();
        let (x, y) = (window.rect.cx(), window.rect.cy());
        state.pointer_press(x, y, &layout, 50);
        state.pointer_move(x + 20.0, y + 20.0, &layout, 60);
        assert_eq!(
            state.pointer_release(x + 20.0, y + 20.0, &layout, 70),
            DragOutcome::None
        );
        state.pointer_press(x, y, &layout, 80);
        assert_eq!(
            state.pointer_release(x, y, &layout, 90),
            DragOutcome::Clicked { window: window.id }
        );
        assert!(state.prune_pending(10_000));
    }

    #[test]
    fn panel_sits_on_the_bar_edge_in_rows_of_five() {
        let look = look();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 10);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        state.inset = 42.0;
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 2_000);
        assert_eq!((layout.cols, layout.rows), (5, 2));
        assert_eq!(layout.card.y, 42.0);
        assert!(layout.card.w > 1920.0 * 0.9);
        state.from_bottom = true;
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 2_000);
        assert!((layout.card.bottom() - 1038.0).abs() <= 1.0);
        let small = overview_layout(&state, &look, 1920.0, 500.0, 2_000);
        assert!(small.card.y >= 0.0);
    }

    #[test]
    fn drag_to_plus_tile_creates_new_workspace_and_prune_on_real_state() {
        let look = look();
        let monitors = vec![
            OverviewMonitor::new("DP-1", "Display 1", 1920.0, 1080.0)
                .with_workspaces([1])
                .focused(true),
            OverviewMonitor::new("DP-2", "Display 2", 1920.0, 1080.0).with_workspaces([2]),
        ];
        let windows = vec![
            OverviewWindow::new(1, "Editor", "code", 1, "DP-1").with_rect(0.0, 0.0, 900.0, 800.0),
            OverviewWindow::new(2, "Browser", "firefox", 2, "DP-2")
                .with_rect(0.0, 0.0, 900.0, 800.0),
        ];
        let model =
            OverviewModel::from_windows(&windows, &monitors, 1, 2).with_workspaces_split(false);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let plus_idx = layout.tiles.iter().find(|t| t.plus).unwrap().index;
        let plus_rect = layout.tiles[plus_idx].tile;
        let ws1 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let win = &ws1.windows[0];
        state.pointer_press(win.rect.cx(), win.rect.cy(), &layout, 10);
        let target = (plus_rect.cx(), plus_rect.cy());
        state.pointer_move(target.0, target.1, &layout, 20);

        let outcome = state.pointer_release(target.0, target.1, &layout, 30);
        assert_eq!(
            outcome,
            DragOutcome::Moved {
                window: 1,
                from_workspace: 1,
                to_workspace: 3,
                to_monitor: Some("DP-1".into()),
            }
        );

        if let Some(w) = state.model.windows.iter_mut().find(|w| w.id == 1) {
            w.workspace = 3;
        }
        assert!(state.prune_pending(40));
        assert!(state.pending_moves.is_empty());

        let mut state = OverviewState::new(
            OverviewModel::from_windows(&windows, &monitors, 1, 2).with_workspaces_split(false),
        );
        state.open_at(0);
        let outcome = state.activate_tile(plus_idx, 100);
        assert_eq!(
            outcome,
            Some(OverviewOutcome::NewWorkspace {
                monitor: Some("DP-1".into()),
                workspace: 3,
            })
        );
        assert!(!state.open);
    }

    #[test]
    fn entrance_exit_frames_and_scene() {
        let look = look();
        let theme = ThemePalette::default();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        assert_eq!(state.reveal_at(0, &look), 0.0);
        state.open_at(1_000);
        let f0 = state.frame(1_000, &look);
        assert_eq!(f0.reveal, 0.0);
        let f_mid = state.frame(1_060, &look);
        assert!(f_mid.reveal > 0.0 && f_mid.reveal < 1.0);
        assert!(f_mid.morph > 0.0 && f_mid.morph < 1.0);
        let f_end = state.frame(1_700, &look);
        assert_eq!((f_end.reveal, f_end.morph), (1.0, 1.0));

        let pictures = OverviewPictures::default();
        let ui = build_overview_ui(&state, &theme, &look, 1920.0, 1080.0, 2_000, pictures);
        assert!(ui.layers.len() >= 3);
        assert!(ui.layers.iter().all(|layer| layer.texts.is_empty()));

        // Closing halfway through opening carries on from where the panel was.
        let opened = Instant::now();
        state.open_at_instant(5_000, opened, None, &look);
        state.opened_at = None;
        let before = state.frame(5_050, &look);
        state.close_at_instant(5_050, Instant::now(), &look);
        state.closed_at = None;
        let after = state.frame(5_050, &look);
        assert!((after.morph - before.morph).abs() < 0.01);
        assert!((after.content_alpha - before.content_alpha).abs() < 0.01);

        assert!(!state.open);
        assert!(state.is_visible(5_100, &look));
        let exit = state.frame(5_100, &look);
        assert!(exit.reveal > 0.0 && exit.reveal < 1.0);
        assert!(state.reveal_at(5_600, &look) == 0.0);
    }

    #[test]
    fn the_panel_moves_like_the_other_bar_popups() {
        let look = look();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        state.open_at(1_000);
        let face = Rect {
            x: 100.0,
            y: 100.0,
            w: 800.0,
            h: 400.0,
        };
        let shown = Instant::now();
        for ms in (20..look.bar_ms(OVERVIEW_OPEN_MS) as u64).step_by(20) {
            let popup = crate::wayland::app_helpers::panel_rect_morph(
                face,
                20.0,
                None,
                shown,
                None,
                shown + Duration::from_millis(ms),
                &look,
                false,
                true,
            );
            let frame = state.frame(1_000 + ms, &look);
            assert!((frame.morph - popup.openness).abs() < 0.01, "at {ms} ms");
            assert!((frame.content_alpha - popup.content_alpha).abs() < 0.01, "at {ms} ms");
        }
    }

    #[test]
    fn a_stall_holds_the_opening_instead_of_skipping_it() {
        let look = look();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        let start = Instant::now() - Duration::from_millis(300);
        state.open_at_instant(0, start, None, &look);
        assert!(state.keep_pace(Instant::now(), 0, &look).is_none());
        assert!(state.reveal_at(0, &look) < 0.1);
        state.opened_at = Some(Instant::now() - Duration::from_secs(5));
        let pace = state.keep_pace(Instant::now(), 0, &look).unwrap();
        assert_eq!(pace.frames, 1);
        assert!(pace.longest >= Duration::from_millis(300));
    }

    #[test]
    fn multi_display_has_group_headings() {
        let look = look();
        let theme = ThemePalette::default();
        let monitors = vec![
            OverviewMonitor::new("DP-1", "Left Panel", 1920.0, 1080.0)
                .with_workspaces([1, 2])
                .focused(true),
            OverviewMonitor::new("DP-2", "Right Panel", 1920.0, 1080.0).with_workspaces([3, 4]),
        ];
        let model = OverviewModel::from_windows(&sample_windows(), &monitors, 1, 4);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let pictures = OverviewPictures::default();
        let ui = build_overview_ui(&state, &theme, &look, 1920.0, 1080.0, 1_000, pictures);
        assert_eq!(ui.layout.groups.len(), 2);
        for label in ["Left Panel", "Right Panel"] {
            assert!(ui
                .layers
                .iter()
                .any(|layer| layer.texts.iter().any(|text| text.text == label)));
        }
    }

    #[test]
    fn hover_updates_state() {
        let look = look();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let ws2 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(2))
            .unwrap();
        let win = &ws2.windows[0];
        let hovered = state.set_hover(win.rect.cx(), win.rect.cy(), &layout);
        assert_eq!(hovered, Some(win.id));
        assert_eq!(state.hovered_tile, Some(ws2.index));
        assert_eq!(state.hovered_window, Some(win.id));
        let layout2 = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let hovered_layout_win = &layout2.tiles[ws2.index].windows[0];
        assert!(hovered_layout_win.hovered);
    }
}
