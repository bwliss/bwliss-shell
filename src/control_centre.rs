// SPDX-License-Identifier: MPL-2.0
//! Native Lucid-style Control Centre painted into a transparent overlay.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bwliss_shell::design::{STATE_HOVER, STATE_PRESSED};
use bwliss_shell::icons::IconAsset;
use bwliss_shell::look::LookConfig;
use bwliss_shell::shapes::MaterialShape;
use bwliss_shell::status::{BatteryStatus, MediaStatus, PlaybackState};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widgets::SystemInfo;

use crate::render::paint::Rect;
use crate::render::{line_height, text_vcenter, with_alpha, FontFamily, Rgba, Scene, TextAnchor};

mod commands;
mod panels;
mod studio;
mod views;
mod views_paint;
#[allow(unused_imports)]
pub use commands::*;
pub use panels::*;
pub use studio::*;
pub use views::*;
pub use views_paint::{paint_studio_context_overlay, paint_studio_drag_overlay};

mod anim;
mod helpers;
mod model;
mod paint;

#[allow(unused_imports)]
pub use anim::*;
#[allow(unused_imports)]
pub use helpers::*;
#[allow(unused_imports)]
pub use model::*;
#[allow(unused_imports)]
pub use paint::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a graphics adapter and BWLISS_PROOF_DIR"]
    fn render_studio_proofs() {
        let dir = std::path::PathBuf::from(std::env::var_os("BWLISS_PROOF_DIR").unwrap());
        let mut renderer = crate::render::Renderer::new_embedded().unwrap();
        renderer.set_font_family("Allo Variable");
        let mut look = LookConfig::default();
        let theme = ThemePalette::default();
        for (name, width, height, preset, scale) in [
            ("column", 1280, 800, PanelPreset::Column, 1.0),
            ("pair", 1280, 800, PanelPreset::Pair, 1.0),
            ("wide", 1920, 1080, PanelPreset::Wide, 0.85),
            ("small", 400, 660, PanelPreset::Column, 1.0),
        ] {
            let mut model = sample_model();
            model.screen_w = width as f32;
            model.screen_h = height as f32;
            model.date = "Saturday, 26 December".into();
            model.uptime = "Up for 3 hours".into();
            model.brightness_percent = 65;
            model.panel.apply_preset(preset);
            model.open_view(ControlCentreView::Studio);
            look.ui_scale = scale;
            if name == "small" {
                model.scroll = 10000.0;
            }
            let scene = control_centre_scene(&model, &theme, &look);
            let panel = control_centre_layout(&model, &look).panel;
            let mut frame = Scene::new([0.0; 4]);
            frame.append_transformed(&scene, (12.0 - panel.x, 12.0 - panel.y), 1.0);
            frame.clip = Some([12.0, 12.0, panel.w, panel.h]);
            renderer
                .render_to_image(
                    &frame,
                    panel.w.ceil() as u32 + 24,
                    panel.h.ceil() as u32 + 24,
                )
                .unwrap()
                .save_png(dir.join(format!("{name}.png")))
                .unwrap();
        }
    }
    #[test]
    fn studio_uses_live_blocks_and_intercepts_their_actions() {
        let mut look = LookConfig::default();
        look.system_header_buttons = "edit,settings,lock,suspend,power".to_owned();
        let theme = ThemePalette::default();
        for width in [380.0, 1100.0, 1920.0] {
            for preset in PanelPreset::ALL {
                let mut model = sample_model();
                model.system_header_buttons = look.system_header_buttons.clone();
                model.screen_w = width;
                model.screen_h = 1440.0;
                model.panel.apply_preset(preset);
                let main = control_centre_layout(&model, &look);
                let live = control_centre_scene(&model, &theme, &look);
                model.open_view(ControlCentreView::Studio);
                let layout = control_centre_layout(&model, &look);
                let studio = layout.subview.studio.as_ref().unwrap();
                let page = &studio.preview;
                assert_eq!(main.panel.w, page.panel.w);
                assert!((main.panel.h - page.panel.h).abs() < 0.1);
                let offset = (page.panel.x - main.panel.x, page.panel.y - main.panel.y);
                let editor = control_centre_scene(&model, &theme, &look);
                for item in &live.texts {
                    assert!(
                        editor.texts.iter().any(|t| t.text == item.text
                            && (item.x + offset.0 - t.x).abs() < 0.1
                            && (item.y + offset.1 - t.y).abs() < 0.1),
                        "missing {}",
                        item.text
                    );
                }
                let blocks = &main.custom.as_ref().unwrap().blocks;
                assert_eq!(studio.grid_cells.len(), blocks.len());
                for (block, &(index, cell)) in blocks.iter().zip(&studio.grid_cells) {
                    assert_eq!(model.panel.blocks[index], block.kind);
                    assert!((cell.x - block.rect.x - offset.0).abs() < 0.1);
                    assert!((cell.y - block.rect.y - offset.1).abs() < 0.1);
                    assert_eq!(
                        hit_control_centre_target(&model, &layout, cell.cx(), cell.cy()),
                        ControlCentreTarget::Studio(StudioAction::SelectBlock(index))
                    );
                }
                assert_eq!(
                    hit_control_centre_target(&model, &layout, studio.done.cx(), studio.done.cy()),
                    ControlCentreTarget::Back
                );
            }
        }
    }

    #[test]
    fn studio_drag_is_reversible_and_selection_preserves_redo() {
        let look = LookConfig::default();
        for preset in PanelPreset::ALL {
            let mut model = sample_model();
            model.screen_w = 1920.0;
            model.panel.apply_preset(preset);
            model.open_view(ControlCentreView::Studio);
            let before = model.panel.clone();
            let layout = control_centre_layout(&model, &look);
            let studio = layout.subview.studio.as_ref().unwrap();
            let (index, cell) = studio.grid_cells[0];
            let other = studio.grid_cells[1].1;
            model.start_studio_drag(studio, index, cell.cx(), cell.cy(), &look);
            let drop_y = other.bottom() - 2.0;
            model.update_studio_drag(studio, other.cx(), drop_y, &look);
            let drag = model.studio_drag.as_ref().unwrap();
            assert!(drag.draft_panel(&before).is_some());
            let floating = drag.floating_rect();
            assert!((floating.cx() - other.cx()).abs() < 0.01);
            assert!((floating.cy() - drop_y).abs() < 0.01);
            let mut overlay = Scene::new([0.0; 4]);
            paint_studio_drag_overlay(
                &mut overlay,
                &model,
                &ThemePalette::default(),
                &look,
                &ControlCentreAnim::snap(&model),
            );
            assert!(overlay.rects.len() > 2);
            assert!((overlay.rects[1].x - floating.x).abs() < 0.01);
            assert!((overlay.rects[1].y - floating.y).abs() < 0.01);
            assert_eq!(model.panel, before);
            let preview = control_centre_layout(&model, &look);
            let draft = preview
                .subview
                .studio
                .as_ref()
                .unwrap()
                .draft
                .as_ref()
                .unwrap();
            if preset == PanelPreset::Column {
                let other_kind = before.blocks[studio.grid_cells[1].0];
                let (.., destination) = draft
                    .cells
                    .iter()
                    .find(|(kind, _)| *kind == other_kind)
                    .unwrap();
                let id = other_kind as u64;
                let mut anim = ControlCentreAnim::snap(&model);
                anim.advance_studio_board(&model, &layout, 0.0, false);
                let initial_y = anim.studio_board.rect_for(id).unwrap()[1];
                anim.advance_studio_board(&model, &preview, 0.016, false);
                let animated_y = anim.studio_board.rect_for(id).unwrap()[1];
                assert!((initial_y - destination.y).abs() > 1.0);
                assert!((animated_y - destination.y).abs() < (initial_y - destination.y).abs());
                assert!(anim.studio_board.lift_for(before.blocks[index] as u64) > 0.0);
            }
            model.update_studio_drag(studio, cell.cx(), cell.cy(), &look);
            assert!(model
                .studio_drag
                .as_ref()
                .unwrap()
                .draft_panel(&before)
                .is_none());
            model.update_studio_drag(studio, other.cx(), drop_y, &look);
            model.finish_studio_drag(false);
            assert_ne!(model.panel, before);
            for kind in before.blocks.iter().copied() {
                let old = before.spot(kind);
                let new = model.panel.spot(kind);
                assert_eq!((old.w, old.h, old.lie), (new.w, new.h, new.lie));
            }
            assert_eq!(model.studio_undo.len(), 1);
            model.activate_target(ControlCentreTarget::Studio(StudioAction::Undo));
            assert_eq!(model.panel, before);
            model.start_studio_drag(studio, index, cell.cx(), cell.cy(), &look);
            model.finish_studio_drag(false);
            assert_eq!(model.studio_tab, StudioTab::Sliders);
            assert_eq!(model.studio_redo.len(), 1);
            model.start_studio_drag(studio, index, cell.cx(), cell.cy(), &look);
            model.update_studio_drag(studio, studio.preview.panel.x - 32.0, drop_y, &look);
            assert!(model
                .studio_drag
                .as_ref()
                .unwrap()
                .draft_panel(&before)
                .is_none());
            model.finish_studio_drag(false);
            assert_eq!(model.panel, before);
            assert_eq!(model.studio_redo.len(), 1);
            model.start_studio_drag(
                studio,
                index,
                cell.right() - 2.0,
                cell.bottom() - 2.0,
                &look,
            );
            model.update_studio_drag(studio, cell.right() + 64.0, cell.bottom() + 32.0, &look);
            let drag = model.studio_drag.as_ref().unwrap();
            assert!(drag.resizing && drag.draft_panel(&before).is_some());
            assert_eq!(model.panel, before);
            model.finish_studio_drag(true);
            assert_eq!(model.panel, before);
            assert_eq!(model.studio_redo.len(), 1);
        }
    }

    #[test]
    fn tile_properties_find_the_matching_row_and_removed_defaults_can_return() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.open_view(ControlCentreView::Studio);
        let layout = control_centre_layout(&model, &look);
        let studio = layout.subview.studio.unwrap();
        let (tile, small) = studio
            .preview
            .custom
            .as_ref()
            .unwrap()
            .blocks
            .iter()
            .flat_map(|b| &b.small_tiles)
            .last()
            .unwrap();
        let i = tile.tile_index;
        let block = model
            .panel
            .block_index(ControlCentreBlockKind::Tiles)
            .unwrap();
        model.start_studio_drag(&studio, block, small.cell.cx(), small.cell.cy(), &look);
        model.finish_studio_drag(false);
        assert!(control_centre_layout(&model, &look)
            .subview
            .studio
            .unwrap()
            .context
            .is_none());
        model.open_studio_properties(&studio, block, small.cell.cx(), small.cell.cy());
        assert_eq!(model.studio_selected_tile, Some(i));
        let drawer = control_centre_layout(&model, &look)
            .subview
            .studio
            .unwrap()
            .context
            .unwrap();
        assert!(drawer.tile_rows.iter().any(|row| row.index == i));
        let before = model.panel.clone();
        model.activate_target(ControlCentreTarget::Studio(StudioAction::RemoveTile(i)));
        let drawer = control_centre_layout(&model, &look)
            .subview
            .studio
            .unwrap()
            .context
            .unwrap();
        let (idx, _, _) = &drawer.restore_tiles[0];
        model.activate_target(ControlCentreTarget::Studio(StudioAction::RestoreTile(*idx)));
        assert_eq!(model.panel, before);
    }

    #[test]
    fn short_output_scrolls_to_the_last_editor_control() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.screen_w = 390.0;
        model.screen_h = 540.0;
        model.open_view(ControlCentreView::Studio);
        let top = control_centre_layout(&model, &look);
        assert!(top.panel.bottom() <= model.screen_h);
        assert!(top.max_scroll > 0.0);
        model.scroll = top.max_scroll;
        let bottom = control_centre_layout(&model, &look);
        let studio = bottom.subview.studio.as_ref().unwrap();
        let i = model
            .panel
            .block_index(ControlCentreBlockKind::Tiles)
            .unwrap();
        model.open_studio_properties(studio, i, 0.0, 0.0);
        let bottom = control_centre_layout(&model, &look);
        let add = bottom
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap()
            .add_tile;
        assert_eq!(
            hit_control_centre_target(&model, &bottom, add.cx(), add.cy()),
            ControlCentreTarget::Studio(StudioAction::AddCustomTile)
        );
        model.back();
        assert_eq!(model.scroll, 0.0);
    }

    #[test]
    fn slides_share_an_edge_across_widths_and_reverse_without_jumping() {
        let mut model = sample_model();
        let mut look = LookConfig::default();
        model.panel.apply_preset(PanelPreset::Wide);
        for position in ["top", "bottom"] {
            look.bar.position = position.into();
            model.anchor.as_mut().unwrap().y = if position == "bottom" { 750.0 } else { 8.0 };
            for page in [
                ControlCentreView::Audio,
                ControlCentreView::Studio,
                ControlCentreView::Wifi,
            ] {
                model.open_view(ControlCentreView::Main);
                let from = control_centre_layout(&model, &look).panel;
                let mut anim = ControlCentreAnim::snap(&model);
                model.open_view(page);
                let to = control_centre_layout(&model, &look).panel;
                for t in [0.0, 0.2, 0.5, 0.9, 1.0] {
                    let (viewport, a, b) = slide_geometry(from, to, t, false);
                    assert!((a + from.w - b).abs() < 0.01);
                    assert!(a <= viewport.x + 0.01 && b + to.w >= viewport.right() - 0.01);
                    let (rev, rb, ra) = slide_geometry(to, from, 1.0 - t, true);
                    assert!(
                        (rev.y - viewport.y).abs() < 0.01
                            && (rb - b).abs() < 0.01
                            && (ra - a).abs() < 0.01
                    );
                }
                anim.advance(&model, 0.025, &look, false);
                let old = anim.view_eased();
                model.back();
                anim.advance(&model, 0.0, &look, false);
                assert!((old + anim.view_eased() - 1.0).abs() < 0.002);
                anim.advance(&model, 0.016, &look, true);
                assert!(anim.is_settled());
            }
        }
    }

    #[test]
    fn wide_layout_seeks_the_painted_track_and_grabs_the_handle_edges() {
        let mut model = sample_model();
        model.panel.apply_preset(PanelPreset::Wide);
        let look = LookConfig::default();
        let layout = control_centre_layout(&model, &look);
        let track = layout.active_media().progress;
        assert_eq!(
            hit_control_centre_target(&model, &layout, track.cx(), track.cy()),
            ControlCentreTarget::Main(ControlCentreHit::MediaSeek)
        );
        let s = &layout.custom.as_ref().unwrap().blocks[0].sliders[0];
        let r = s.layout.track;
        assert_eq!(
            hit_control_centre_target(&model, &layout, r.right() + 3.0, r.cy()),
            ControlCentreTarget::Slider(s.slider)
        );
        model.dragging_ext = Some(s.slider);
        let scene = control_centre_scene(&model, &ThemePalette::default(), &look);
        assert_eq!(scene.texts.iter().filter(|t| t.text == "0%").count(), 1);
    }

    fn sample_model() -> ControlCentreModel {
        let mut model = ControlCentreModel::new(1280.0, 800.0);
        model.anchor = Some(Rect {
            x: 1040.0,
            y: 12.0,
            w: 180.0,
            h: 35.0,
        });
        model.volume_percent = 35;
        model.volume_muted = false;
        model.volume_available = true;
        model.mic_percent = 80;
        model.mic_muted = true;
        model.mic_available = true;
        model.wifi_enabled = Some(true);
        model.wifi_label = "Home Network".to_owned();
        model.wifi_signal = 72;
        model.bluetooth_enabled = Some(true);
        model.bluetooth_connected = 1;
        model.dnd = true;
        model.media = Some(MediaStatus {
            player: "Spotify".to_owned(),
            status: PlaybackState::Playing,
            title: "Song".to_owned(),
            artist: "Artist".to_owned(),
            art_url: None,
            position_ms: Some(65_000),
            length_ms: Some(180_000),
        });
        model.system = SystemInfo {
            cpu: 0.42,
            ram: 0.61,
            disk: 0.33,
            temp_c: Some(52.0),
            ram_used_gb: 9.8,
            ram_total_gb: 16.0,
            disk_free_gb: 210.0,
            disk_total_gb: 512.0,
            ..SystemInfo::default()
        };
        model.battery = Some(BatteryStatus {
            percent: 73,
            charging: false,
            present: true,
        });
        model
    }

    #[test]
    fn gauge_arc_shares_track_bounds_and_uses_analytic_mask() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let model = sample_model();
        let readings = gauge_readings(&model);
        let layout = GaugeLayout {
            cell: Rect {
                x: 10.0,
                y: 10.0,
                w: 200.0,
                h: 80.0,
            },
            ring: Rect {
                x: 90.0,
                y: 10.0,
                w: 42.0,
                h: 42.0,
            },
        };
        let mut scene = Scene::new([0.0; 4]);
        paint_gauge(&mut scene, &layout, &readings[0], &model, &theme, &look);
        let track = &scene.rects[0];
        let arc = &scene.rects[1];
        assert_eq!(
            (arc.x, arc.y, arc.w, arc.h),
            (track.x, track.y, track.w, track.h),
            "filled arc must share the track's outer bounds"
        );
        let (track_w, _) = track.border.expect("track stroke");
        let (arc_w, _) = arc.border.expect("arc stroke");
        assert!(
            (track_w - arc_w).abs() < 1e-6,
            "track {track_w} vs arc {arc_w}"
        );
        match arc.mask {
            glint::render::RectMask::RingArc { start, sweep } => {
                assert!((start + PI * 0.5).abs() < 1e-5);
                assert!((sweep - TAU * readings[0].value).abs() < 1e-5);
            }
            other => panic!("expected analytic RingArc, got {other:?}"),
        }
    }

    #[test]
    fn layout_hangs_below_anchor_and_stays_inside_output() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        assert!(
            (layout.panel.w - look.dp(PANEL_MAX_WIDTH).min(1280.0 - look.dp(17.0) * 2.0)).abs()
                < 0.01
        );
        assert!(layout.panel.x >= look.dp(17.0).max(8.0));
        assert!(layout.panel.right() <= 1280.0 - look.dp(17.0).max(8.0) + 0.01);
        assert!(layout.panel.y >= 12.0 + 35.0);
        assert!(layout.panel.bottom() <= 800.0);
        assert!(layout.close.x >= layout.header.x);
        assert!(layout.close.right() <= layout.header.right() + 0.01);
        assert!(layout.volume.track.w > 20.0);
        // The icon is inset in the track (Lucid Slider), not a separate column.
        assert!(layout.volume.icon.x >= layout.volume.track.x);
        assert!(layout.volume.icon.right() > layout.volume.track.x);
        assert!(layout.volume.track.right() <= layout.volume.value.x + 0.01);
        assert!(layout
            .volume
            .foot
            .is_some_and(|foot| foot.x >= layout.volume.track.right()));
        assert!(layout.volume.row.y > layout.brightness.row.bottom());
        assert!(layout.sliders_card.bottom() >= layout.volume.row.bottom());
        assert!(layout.bigtiles.y >= layout.sliders_card.bottom());
        assert!(layout.tiles.y >= layout.bigtiles.bottom());
        assert!(layout.media.card.y >= layout.tiles.bottom());
        assert!(layout.gauges.y >= layout.media.card.bottom());
        assert!(layout.gauges.bottom() <= layout.panel.bottom() + 0.01);
        assert!(
            layout.actions.y >= layout.header.y
                && layout.actions.bottom() <= layout.header.bottom()
        );
        assert!(layout.wifi.rect.right() <= layout.bluetooth.rect.x);
        for pair in layout.gauges_layout.windows(2) {
            assert!(pair[0].ring.right() <= pair[1].ring.x);
        }
        for pair in layout.quick.windows(2) {
            assert!(pair[0].rect.right() <= pair[1].rect.x);
        }
    }

    #[test]
    fn layout_shrinks_on_narrow_outputs() {
        let look = LookConfig::default();
        let mut model = ControlCentreModel::new(320.0, 600.0);
        model.anchor = Some(Rect {
            x: 200.0,
            y: 10.0,
            w: 100.0,
            h: 30.0,
        });
        let layout = control_centre_layout(&model, &look);
        assert!(layout.panel.x >= look.dp(17.0).max(8.0) - 0.01);
        assert!(layout.panel.right() <= 320.0 - look.dp(17.0).max(8.0) + 0.01);
        assert!(layout.panel.w <= 320.0 - look.dp(17.0).max(8.0) * 2.0 + 0.01);
        assert!(layout.media.card.right() <= layout.panel.right());
    }

    #[test]
    fn hit_testing_routes_every_control_and_barrier() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        let center = |rect: Rect| (rect.cx(), rect.cy());

        assert_eq!(
            hit_control_centre(&layout, 0.0, 0.0),
            ControlCentreHit::Outside
        );
        assert_eq!(
            hit_control_centre(&layout, layout.panel.x + 2.0, layout.panel.y + 2.0),
            ControlCentreHit::Panel
        );
        let (x, y) = center(layout.volume.icon);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Slider(SliderKind::Volume)
        );
        let (x, y) = center(layout.volume.bar);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Slider(SliderKind::Volume)
        );
        let (x, y) = center(layout.brightness.icon);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Slider(SliderKind::Brightness)
        );
        let (x, y) = center(layout.brightness.bar);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Slider(SliderKind::Brightness)
        );
        let (x, y) = center(layout.wifi.rect);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Tile(ControlTile::Wifi)
        );
        let (x, y) = center(layout.bluetooth.rect);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Tile(ControlTile::Bluetooth)
        );
        let (x, y) = center(layout.dnd.cell);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Tile(ControlTile::Dnd)
        );
        let (x, y) = center(layout.mic_tile.cell);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Tile(ControlTile::Mic)
        );
        let (x, y) = center(layout.sound_tile.cell);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::Tile(ControlTile::Sound)
        );
        let (x, y) = center(layout.media.play);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::MediaPlayPause
        );
        let (x, y) = center(layout.media.previous);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::MediaPrevious
        );
        let (x, y) = center(layout.media.next);
        assert_eq!(
            hit_control_centre(&layout, x, y),
            ControlCentreHit::MediaNext
        );
        for quick in &layout.quick {
            let (x, y) = center(quick.rect);
            assert_eq!(
                hit_control_centre(&layout, x, y),
                ControlCentreHit::Quick(quick.action)
            );
        }
    }

    #[test]
    fn slider_value_maps_bar_edges_and_center() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        for kind in [SliderKind::Brightness, SliderKind::Volume] {
            let bar = match kind {
                SliderKind::Volume => layout.volume.bar,
                SliderKind::Brightness => layout.brightness.bar,
            };
            assert_eq!(slider_value_at(&layout, kind, bar.x), 0);
            assert_eq!(slider_value_at(&layout, kind, bar.cx()), 50);
            assert_eq!(slider_value_at(&layout, kind, bar.right()), 100);
            assert_eq!(slider_value_at(&layout, kind, bar.x - 30.0), 0);
            assert_eq!(slider_value_at(&layout, kind, bar.right() + 30.0), 100);
        }
    }

    #[test]
    fn scene_paints_default_blocks_and_expressive_shapes() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|text| text.text.as_str()).collect();
        for expected in [
            "Control Centre",
            "Wi-Fi",
            "Home Network",
            "Bluetooth",
            "1 device",
            "Silence",
            "Awake",
            "Dark",
            "Mic",
            "Session",
            "Song",
            "Artist",
            "CPU",
            "Memory",
            "Disk",
            "Battery",
            "73",
            "settings",
            "lock",
            "edit",
            "power_settings_new",
        ] {
            assert!(texts.contains(&expected), "missing scene text {expected:?}");
        }
        // Plain Lucid sliders show no persistent percentage; the value
        // appears in the drag bubble while pressed (CcLyingSlider).
        assert!(
            !texts.contains(&"0%"),
            "plain sliders must not paint a persistent percentage"
        );
        let mut dragging_model = sample_model();
        dragging_model.dragging = Some(SliderKind::Brightness);
        let dragging_scene = control_centre_scene(&dragging_model, &theme, &look);
        assert!(
            dragging_scene.texts.iter().any(|text| text.text == "0%"),
            "dragging the brightness slider must show its value bubble"
        );
        assert!(!scene.shapes.is_empty(), "tile morphs use Material shapes");
        assert!(scene
            .texts
            .iter()
            .any(|text| text.family == FontFamily::Icons && text.text == "skip_previous"));
        assert!(scene.clear == [0.0; 4]);
    }

    #[test]
    fn scene_handles_idle_and_armed_state() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = ControlCentreModel::new(1280.0, 800.0);
        model.armed_power_off = true;
        let layout = control_centre_layout(&model, &look);
        assert!(!layout.media.enabled);
        assert_eq!(
            hit_control_centre(&layout, layout.media.play.cx(), layout.media.play.cy()),
            ControlCentreHit::Panel
        );
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|text| text.text.as_str()).collect();
        assert!(texts.contains(&"Nothing playing"));
        assert!(texts.contains(&"Again?"));
        assert!(texts.contains(&"No battery"));
        assert!(texts.contains(&"Off"));
    }

    #[test]
    fn shape_morph_uses_checked_progress_and_rotation() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model
            .panel
            .block_styles
            .insert("tiles".to_owned(), "shapes".to_owned());
        model
            .panel
            .block_styles
            .insert("bigtiles".to_owned(), "shapes".to_owned());
        let scene = control_centre_scene(&model, &theme, &look);
        let has_morph = scene.shapes.iter().any(|shape| match &shape.source {
            crate::render::ShapeSource::Morph { from, to, progress } => {
                *from == MaterialShape::Circle && *to != MaterialShape::Circle && *progress == 1.0
            }
            _ => false,
        });
        assert!(
            has_morph,
            "checked tiles morph from circle to their lit shape"
        );
        assert!(scene
            .shapes
            .iter()
            .any(|shape| shape.rotation == 0.0 || shape.rotation == -60.0));
    }

    #[test]
    fn wifi_and_bluetooth_subtitles_cover_radio_states() {
        let mut model = ControlCentreModel::new(1280.0, 800.0);
        assert_eq!(model.wifi_subtitle(), "Off");
        assert_eq!(model.bluetooth_subtitle(), "Off");
        model.wifi_enabled = Some(true);
        assert_eq!(model.wifi_subtitle(), "Disconnected");
        model.wifi_label = "Cafe".to_owned();
        model.wifi_signal = 140;
        assert_eq!(model.wifi_subtitle(), "Connected");
        model.wifi_hide_name = false;
        assert_eq!(model.wifi_subtitle(), "Cafe");
        model.wifi_wired = true;
        model.wifi_enabled = Some(false);
        assert_eq!(model.wifi_subtitle(), "Ethernet");
        model.bluetooth_enabled = Some(true);
        assert_eq!(model.bluetooth_subtitle(), "On");
        model.bluetooth_connected = 2;
        assert_eq!(model.bluetooth_subtitle(), "2 devices");
        model.bluetooth_enabled = None;
        assert_eq!(model.bluetooth_subtitle(), "Unavailable");
    }

    #[test]
    fn wifi_subview_scans_connects_password_and_disconnects() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_enabled = Some(true);
        model.wifi_networks = vec![
            WifiNetwork {
                ssid: "Home Net".to_owned(),
                signal: 82,
                secured: false,
                connected: true,
                known: true,
                connecting: false,
                auto_connect: true,
                security: String::new(),
            },
            WifiNetwork::new("Secret", 55, true),
        ];
        model.open_view(ControlCentreView::Wifi);
        let layout = control_centre_layout(&model, &look);
        assert_eq!(layout.view, ControlCentreView::Wifi);
        assert!(layout.subview.toggle.is_some());
        assert!(layout.subview.scan.is_some());
        assert_eq!(layout.subview.rows.len(), 2);

        let toggle = layout.subview.toggle.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, toggle.cx(), toggle.cy()),
            ControlCentreTarget::SubviewToggle
        );
        let cmd = model.activate_target(ControlCentreTarget::SubviewToggle);
        assert_eq!(cmd, Some(ControlCentreCommand::WifiRadio(false)));
        assert_eq!(model.wifi_enabled, Some(false));
        model.wifi_enabled = Some(true);

        let scan = layout.subview.scan.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, scan.cx(), scan.cy()),
            ControlCentreTarget::WifiScan
        );
        assert_eq!(
            model.activate_target(ControlCentreTarget::WifiScan),
            Some(ControlCentreCommand::WifiScan)
        );
        assert!(model.wifi_scanning);

        // Secured unknown network opens the password prompt instead of connecting.
        let row_secret = layout.subview.rows[1];
        assert_eq!(
            hit_control_centre_target(
                &model,
                &layout,
                row_secret.rect.x + 20.0,
                row_secret.rect.cy()
            ),
            ControlCentreTarget::WifiNetwork(1)
        );
        assert_eq!(
            model.activate_target(ControlCentreTarget::WifiNetwork(1)),
            None
        );
        assert_eq!(
            model.wifi_password.as_ref().map(|p| p.ssid.as_str()),
            Some("Secret")
        );
        let layout = control_centre_layout(&model, &look);
        let password = layout.subview.password.expect("password card laid out");
        assert_eq!(
            hit_control_centre_target(&model, &layout, password.input.cx(), password.input.cy()),
            ControlCentreTarget::WifiPasswordField
        );
        assert_eq!(
            hit_control_centre_target(&model, &layout, password.reveal.cx(), password.reveal.cy()),
            ControlCentreTarget::WifiPasswordReveal
        );
        assert!(model.push_password_char('s'));
        assert!(model.push_password_char('e'));
        assert!(model.push_password_char('c'));
        assert_eq!(model.wifi_password.as_ref().unwrap().masked(), "•••");
        assert_eq!(
            hit_control_centre_target(&model, &layout, password.submit.cx(), password.submit.cy()),
            ControlCentreTarget::WifiPasswordSubmit
        );
        let cmd = model.activate_target(ControlCentreTarget::WifiPasswordSubmit);
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::WifiConnect {
                ssid: "Secret".to_owned(),
                password: Some("sec".to_owned()),
                hidden: false,
            })
        );
        assert!(model.wifi_password.is_none());

        // Connected network: tap disconnects, secondary forgets.
        let layout = control_centre_layout(&model, &look);
        let row_home = layout.subview.rows[0];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row_home.rect.x + 20.0, row_home.rect.cy()),
            ControlCentreTarget::WifiNetwork(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::WifiNetwork(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::WifiDisconnect {
                ssid: "Home Net".to_owned()
            })
        );
        let forget = row_home.secondary.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, forget.cx(), forget.cy()),
            ControlCentreTarget::WifiForget(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::WifiForget(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::WifiForget {
                ssid: "Home Net".to_owned()
            })
        );
    }

    #[test]
    fn bluetooth_subview_pairs_connects_disconnects_and_forgets() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.bluetooth_enabled = Some(true);
        model.bluetooth_devices = vec![BluetoothDevice::new(
            "AA:BB:CC:DD:EE:FF",
            "Headphones",
            false,
        )];
        model.open_view(ControlCentreView::Bluetooth);
        let layout = control_centre_layout(&model, &look);
        let row = layout.subview.rows[0];
        let secondary = row.secondary.unwrap();

        assert_eq!(
            hit_control_centre_target(&model, &layout, secondary.cx(), secondary.cy()),
            ControlCentreTarget::BluetoothPair(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::BluetoothPair(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::BluetoothPair {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            })
        );
        assert!(model.bluetooth_devices[0].pairing);

        model.bluetooth_devices[0].pairing = false;
        model.bluetooth_devices[0].paired = true;
        let layout = control_centre_layout(&model, &look);
        let secondary = layout.subview.rows[0].secondary.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, secondary.cx(), secondary.cy()),
            ControlCentreTarget::BluetoothConnect(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::BluetoothConnect(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::BluetoothConnect {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            })
        );
        assert!(model.bluetooth_devices[0].connecting);

        model.bluetooth_devices[0].connecting = false;
        model.bluetooth_devices[0].connected = true;
        let layout = control_centre_layout(&model, &look);
        let secondary = layout.subview.rows[0].secondary.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, secondary.cx(), secondary.cy()),
            ControlCentreTarget::BluetoothDisconnect(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::BluetoothDisconnect(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::BluetoothDisconnect {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            })
        );
        let tertiary = layout.subview.rows[0].tertiary.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, tertiary.cx(), tertiary.cy()),
            ControlCentreTarget::BluetoothForget(0)
        );
        let cmd = model.activate_target(ControlCentreTarget::BluetoothForget(0));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::BluetoothForget {
                address: "AA:BB:CC:DD:EE:FF".to_owned()
            })
        );
        assert!(!model.bluetooth_devices[0].paired);
    }

    #[test]
    fn audio_panel_selects_sinks_and_controls_app_streams() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.audio_outputs = vec![
            AudioSink {
                id: "41".to_owned(),
                name: "speaker".to_owned(),
                label: "Speakers".to_owned(),
                is_default: true,
                volume: 60,
                muted: false,
                available: true,
            },
            AudioSink {
                id: "42".to_owned(),
                name: "headphones".to_owned(),
                label: "Headphones".to_owned(),
                is_default: false,
                volume: 40,
                muted: false,
                available: true,
            },
        ];
        model.audio_streams = vec![AudioStream {
            id: "77".to_owned(),
            app: "Firefox".to_owned(),
            media: "Video".to_owned(),
            is_output: true,
            volume: 80,
            muted: false,
            target: None,
        }];
        model.open_view(ControlCentreView::Audio);
        let layout = control_centre_layout(&model, &look);
        assert_eq!(layout.subview.rows.len(), 2);
        assert_eq!(layout.subview.sliders.len(), 1);
        let row = layout.subview.rows[1];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row.rect.x + 10.0, row.rect.cy()),
            ControlCentreTarget::AudioSink(1)
        );
        let cmd = model.activate_target(ControlCentreTarget::AudioSink(1));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::AudioSetDefaultSink {
                id: "42".to_owned(),
                name: "headphones".to_owned()
            })
        );
        assert!(model.audio_outputs[1].is_default);
        assert!(!model.audio_outputs[0].is_default);

        let slider = layout.subview.sliders[0];
        assert_eq!(
            hit_control_centre_target(&model, &layout, slider.icon.cx(), slider.icon.cy()),
            ControlCentreTarget::SliderIcon(ControlCentreSlider::Stream(0))
        );
        let cmd = model.activate_target(ControlCentreTarget::SliderIcon(
            ControlCentreSlider::Stream(0),
        ));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::VolumeMute {
                target: AudioVolumeTarget::Stream("77".to_owned()),
                muted: true
            })
        );
        assert!(model.audio_streams[0].muted);

        assert_eq!(
            hit_control_centre_target(&model, &layout, slider.bar.cx(), slider.bar.cy()),
            ControlCentreTarget::Slider(ControlCentreSlider::Stream(0))
        );
        let cmd = model.drag_slider_to(
            &layout,
            ControlCentreSlider::Stream(0),
            slider.bar.right(),
            slider.bar.cy(),
        );
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::VolumeSet {
                target: AudioVolumeTarget::Stream("77".to_owned()),
                percent: 100
            })
        );
        assert_eq!(model.audio_streams[0].volume, 100);
    }

    #[test]
    fn power_actions_confirm_and_profiles_pick() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.open_view(ControlCentreView::Power);
        let layout = control_centre_layout(&model, &look);
        let row = layout.subview.rows[4];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row.rect.cx(), row.rect.cy()),
            ControlCentreTarget::PowerAction(PowerActionKind::Shutdown)
        );
        assert_eq!(
            model.activate_target(ControlCentreTarget::PowerAction(PowerActionKind::Shutdown)),
            None
        );
        assert_eq!(model.power_armed, Some(PowerActionKind::Shutdown));
        assert_eq!(
            model.activate_target(ControlCentreTarget::PowerAction(PowerActionKind::Shutdown)),
            Some(ControlCentreCommand::PowerAction(PowerActionKind::Shutdown))
        );
        assert!(model.power_armed.is_none());
        assert_eq!(
            model.activate_target(ControlCentreTarget::PowerAction(PowerActionKind::Lock)),
            Some(ControlCentreCommand::PowerAction(PowerActionKind::Lock))
        );

        model.open_view(ControlCentreView::PowerProfile);
        model.power_profiles = vec![
            PowerProfile::PowerSaver,
            PowerProfile::Balanced,
            PowerProfile::Performance,
        ];
        let layout = control_centre_layout(&model, &look);
        assert_eq!(layout.subview.rows.len(), 3);
        let row = layout.subview.rows[2];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row.rect.x + 12.0, row.rect.cy()),
            ControlCentreTarget::PowerProfile(PowerProfile::Performance)
        );
        let cmd =
            model.activate_target(ControlCentreTarget::PowerProfile(PowerProfile::Performance));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::SetPowerProfile(
                PowerProfile::Performance
            ))
        );
        assert_eq!(model.power_profile, PowerProfile::Performance);
    }

    #[test]
    fn night_light_toggle_warmth_and_schedule() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.night_light_available = true;
        model.open_view(ControlCentreView::NightLight);
        let layout = control_centre_layout(&model, &look);
        let toggle = layout.subview.toggle.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, toggle.cx(), toggle.cy()),
            ControlCentreTarget::SubviewToggle
        );
        let cmd = model.activate_target(ControlCentreTarget::SubviewToggle);
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::SetNightLight {
                active: true,
                temperature_k: 4000
            })
        );
        assert!(model.night_light_active);
        let slider = layout.subview.sliders[0];
        assert_eq!(
            hit_control_centre_target(&model, &layout, slider.bar.x, slider.bar.cy()),
            ControlCentreTarget::Slider(ControlCentreSlider::NightLightTemperature)
        );
        let cmd = model.drag_slider_to(
            &layout,
            ControlCentreSlider::NightLightTemperature,
            slider.bar.right(),
            slider.bar.cy(),
        );
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::SetNightLight {
                active: true,
                temperature_k: 2000
            })
        );
        assert_eq!(model.night_light_temperature, 2000);
        let row = layout.subview.rows[1];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row.rect.x + 8.0, row.rect.cy()),
            ControlCentreTarget::NightLightSchedule(NightLightSchedule::Sun)
        );
        assert_eq!(
            model.activate_target(ControlCentreTarget::NightLightSchedule(
                NightLightSchedule::Sun
            )),
            Some(ControlCentreCommand::SetNightLightSchedule(
                NightLightSchedule::Sun
            ))
        );
        let footer = layout.subview.footer.unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &layout, footer.cx(), footer.cy()),
            ControlCentreTarget::OpenSettings
        );
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"Night light"));
        assert!(texts.contains(&"Cooler"));
        assert!(texts.contains(&"Warmer"));
        assert!(texts.contains(&"By hand"));
        assert!(texts.contains(&"Sunset to sunrise"));
        assert!(texts.iter().any(|t| t.contains("2000 K")));
    }

    #[test]
    fn wifi_name_shown_in_wifi_tab_but_hidden_on_home_tile() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.wifi_hide_name = true;
        model.wifi_enabled = Some(true);
        model.wifi_label = "HomeNet".to_owned();
        let mut connected = WifiNetwork::new("HomeNet", 80, true);
        connected.connected = true;
        model.wifi_networks = vec![connected];

        // Home tile: SSID hidden behind the bare status.
        let home = control_centre_scene(&model, &theme, &look);
        assert!(
            !home.texts.iter().any(|t| t.text == "HomeNet"),
            "home tile must not show the SSID when hide-name is on"
        );

        // Wi-Fi tab: the connected network's name is always visible.
        model.open_view(ControlCentreView::Wifi);
        let tab = control_centre_scene(&model, &theme, &look);
        assert!(
            tab.texts.iter().any(|t| t.text == "HomeNet"),
            "wifi tab must show the SSID even with hide-name on"
        );
    }

    #[test]
    fn weather_network_and_agenda_subviews_paint_and_back_navigates() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.weather = Some(WeatherReport {
            temp_c: 18,
            temp_f: 64,
            code: 2,
            is_day: true,
            place: "Lisbon".to_owned(),
            high_c: Some(22),
            high_f: Some(72),
            low_c: Some(13),
            low_f: Some(55),
            hours: vec![WeatherHour {
                label: "Now".to_owned(),
                temp_c: 18,
                temp_f: 64,
                code: 2,
                is_day: true,
            }],
            days: vec![WeatherDay {
                label: "Tue".to_owned(),
                high_c: 23,
                high_f: 73,
                low_c: 14,
                low_f: 57,
                code: 61,
            }],
        });
        model.network_stats = Some(NetworkStats {
            interface: "wlan0".to_owned(),
            down_bps: 2_097_152,
            up_bps: 65_536,
            down_history: vec![1000, 2_000_000],
            up_history: vec![100, 60_000],
            ..NetworkStats::default()
        });
        model.agenda = vec![AgendaEntry::new(
            "alarm",
            "Standup",
            "09:30",
            "in 12 min",
            false,
        )];

        model.open_view(ControlCentreView::Weather);
        let layout = control_centre_layout(&model, &look);
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"Weather"));
        assert!(texts.contains(&"18°"));
        assert!(texts.iter().any(|t| t.contains("Lisbon")));
        assert!(texts.contains(&"Now"));
        assert!(texts.contains(&"Tue"));
        let back = layout.subview.back;
        assert_eq!(
            hit_control_centre_target(&model, &layout, back.cx(), back.cy()),
            ControlCentreTarget::Back
        );
        assert_eq!(model.activate_target(ControlCentreTarget::Back), None);
        assert_eq!(model.view, ControlCentreView::Main);

        model.open_view(ControlCentreView::Network);
        let layout = control_centre_layout(&model, &look);
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"Network"));
        assert!(texts.contains(&"Down"));
        assert!(texts.contains(&"2.0 MB/s"));
        assert!(texts.contains(&"wlan0"));
        let row = layout.subview.rows[0];
        assert_eq!(
            hit_control_centre_target(&model, &layout, row.rect.cx(), row.rect.cy()),
            ControlCentreTarget::OpenView(ControlCentreView::Wifi)
        );

        model.open_view(ControlCentreView::Agenda);
        let _layout = control_centre_layout(&model, &look);
        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"Up next"));
        assert!(texts.contains(&"Standup"));
        assert!(texts.contains(&"09:30"));
    }

    #[test]
    fn keyboard_navigation_adjusts_sliders_backs_and_closes() {
        let look = LookConfig::default();
        let mut model = sample_model();
        let layout = control_centre_layout(&model, &look);

        assert_eq!(
            hit_control_centre_target(&model, &layout, 0.0, 0.0),
            ControlCentreTarget::Outside
        );
        let out = model.handle_key(ControlCentreKey::Tab, &layout);
        assert!(out.handled && out.changed);
        // The configurable column focuses in block order: brightness first.
        assert_eq!(
            model.focus,
            Some(ControlCentreTarget::Slider(ControlCentreSlider::Brightness))
        );
        model.handle_key(ControlCentreKey::Tab, &layout);
        assert_eq!(
            model.focus,
            Some(ControlCentreTarget::Slider(ControlCentreSlider::Volume))
        );
        let out = model.handle_key(ControlCentreKey::Right, &layout);
        assert_eq!(
            out.command,
            Some(ControlCentreCommand::VolumeSet {
                target: AudioVolumeTarget::MasterSink,
                percent: 40
            })
        );
        assert_eq!(model.volume_percent, 40);
        let out = model.handle_key(ControlCentreKey::Left, &layout);
        assert_eq!(model.volume_percent, 35);
        assert_eq!(
            out.command,
            Some(ControlCentreCommand::VolumeSet {
                target: AudioVolumeTarget::MasterSink,
                percent: 35
            })
        );
        model.handle_key(ControlCentreKey::Tab, &layout);
        assert_eq!(
            model.focus,
            Some(ControlCentreTarget::Main(ControlCentreHit::Tile(
                ControlTile::Wifi
            )))
        );
        let out = model.handle_key(ControlCentreKey::Escape, &layout);
        assert!(out.close && out.handled);
        assert_eq!(model.view, ControlCentreView::Main);

        model.open_view(ControlCentreView::Wifi);
        let layout = control_centre_layout(&model, &look);
        let out = model.handle_key(ControlCentreKey::Escape, &layout);
        assert!(out.handled && out.changed && !out.close);
        assert_eq!(model.view, ControlCentreView::Main);
    }

    #[test]
    fn panel_studio_custom_layout_renders_standing_sliders_and_custom_tiles() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.brightness_available = true;
        model.brightness_percent = 40;
        let mut panel = PanelConfig::default();
        let mut selected = None;
        assert!(apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::ToggleLie(0)
        ));
        assert!(apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::ToggleSlider(SliderRole::Mic)
        ));
        let key = panel.add_custom_tile();
        assert_eq!(key, "own1");
        let custom_index = panel.tiles.len() - 1;
        panel.set_custom_tile(custom_index, "Lamp", "lightbulb", "lamp on", "lamp off", "");
        assert!(apply_studio_action(
            &mut panel,
            &mut selected,
            &StudioAction::MoveBlockDown(0)
        ));
        model.panel = panel;
        model.custom_tile_states = vec![false; model.panel.tiles.len()];

        let layout = control_centre_layout(&model, &look);
        let custom = layout.custom.as_ref().expect("custom main layout built");
        assert!(custom
            .blocks
            .iter()
            .any(|b| b.kind == ControlCentreBlockKind::Sliders));
        let sliders_block = custom
            .blocks
            .iter()
            .find(|b| b.kind == ControlCentreBlockKind::Sliders)
            .unwrap();
        assert!(sliders_block.sliders.iter().all(|s| s.vertical));
        let entry = sliders_block.sliders[0];
        assert_eq!(
            hit_control_centre_target(
                &model,
                &layout,
                entry.layout.bar.cx(),
                entry.layout.bar.cy()
            ),
            ControlCentreTarget::Slider(entry.slider)
        );
        let percent_top = control_centre_slider_value_at(
            &layout,
            entry.slider,
            entry.layout.bar.cx(),
            entry.layout.bar.y,
        )
        .unwrap();
        let percent_bottom = control_centre_slider_value_at(
            &layout,
            entry.slider,
            entry.layout.bar.cx(),
            entry.layout.bar.bottom(),
        )
        .unwrap();
        assert!(percent_top >= 95);
        assert!(percent_bottom <= 5);

        let scene = control_centre_scene(&model, &theme, &look);
        let texts: Vec<&str> = scene.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(
            texts.iter().any(|t| t.contains("Lamp")),
            "custom tile painted"
        );
        // Standing sliders show their value only in the drag bubble
        // (CcStandingSlider), never as a persistent readout.
        assert!(
            !texts.contains(&"40%"),
            "standing sliders must not paint a persistent percentage"
        );
        model.dragging_ext = Some(entry.slider);
        let dragging_scene = control_centre_scene(&model, &theme, &look);
        assert!(
            dragging_scene.texts.iter().any(|text| text.text == "40%"),
            "dragging the standing slider must show its value bubble"
        );
        model.dragging_ext = None;
        assert!(texts.contains(&"Silence")); // block order moved tiles upward

        // Toggle the custom tile and confirm a command is produced.
        let cmd = model.activate_target(ControlCentreTarget::CustomTile(custom_index));
        assert_eq!(
            cmd,
            Some(ControlCentreCommand::RunCustomTile {
                command: "lamp on".to_owned()
            })
        );
        assert!(model.custom_tile_states[custom_index]);
    }

    #[test]
    fn lucid_live_grid_places_network_and_power_side_by_side() {
        let look = LookConfig::default();
        let mut model = sample_model();
        // The live Lucid prefs shape: network and power three columns
        // wide at the foot, everything else six across.
        model.panel = PanelConfig::from_lucid_value(&serde_json::json!({
            "systemBlocks": "sliders,bigtiles,tiles,media,network,power",
            "systemSliders": "brightness,volume",
            "systemInfo": "ram",
            "systemTiles": "dnd,awake,dark,airplane,location,mic,capture,record,picker,keyboard,timer,session",
            "systemBigTiles": "wifi,bluetooth",
            "systemBlockCards": true,
            "systemGrid": {
                "sliders": {"x":0,"y":0,"w":6,"h":1,"lie":true},
                "bigtiles": {"x":0,"y":5,"w":6,"h":1,"lie":true},
                "tiles": {"x":0,"y":9,"w":6,"h":1,"lie":true},
                "media": {"x":0,"y":15,"w":6,"h":1,"lie":true},
                "power": {"x":0,"y":23,"w":3,"h":1,"lie":true},
                "network": {"x":3,"y":18,"w":3,"h":1,"lie":true}
            }
        }));
        assert!(model.panel.grid_laid_out());
        model.power_profiles = vec![
            PowerProfile::PowerSaver,
            PowerProfile::Balanced,
            PowerProfile::Performance,
        ];
        let layout = control_centre_layout(&model, &look);
        let custom = layout.custom.as_ref().expect("grid main layout built");
        let block = |kind: ControlCentreBlockKind| {
            custom
                .blocks
                .iter()
                .find(|b| b.kind == kind)
                .unwrap_or_else(|| panic!("{kind:?} block laid out"))
        };
        let power = block(ControlCentreBlockKind::Power);
        let network = block(ControlCentreBlockKind::Network);
        // Side by side at the foot: same top, same height, power left.
        assert!((power.rect.y - network.rect.y).abs() < 0.01);
        assert!((power.rect.h - network.rect.h).abs() < 0.01);
        assert!(power.rect.right() <= network.rect.x);
        assert!((power.rect.w - network.rect.w).abs() < 0.01);
        let media = block(ControlCentreBlockKind::Media);
        assert!(media.rect.bottom() <= power.rect.y);
        // Six small tiles to a row on the six-wide tiles block.
        let tiles = block(ControlCentreBlockKind::Tiles);
        assert_eq!(tiles.small_tiles.len(), 12);
        let first_row_y = tiles.small_tiles[0].1.shape_rect.y;
        let first_row = tiles
            .small_tiles
            .iter()
            .filter(|(_, s)| (s.shape_rect.y - first_row_y).abs() < 0.01)
            .count();
        assert_eq!(first_row, 6);
        // Power buttons: three across inside the left foot card.
        assert_eq!(power.power_buttons.len(), 3);
        for (_, btn) in &power.power_buttons {
            assert!(btn.x >= power.rect.x && btn.right() <= power.rect.right());
        }
    }

    #[test]
    fn default_tiles_lay_out_six_to_a_row() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        let custom = layout.custom.as_ref().expect("custom layout for defaults");
        let tiles = custom
            .blocks
            .iter()
            .find(|b| b.kind == ControlCentreBlockKind::Tiles)
            .expect("tiles block");
        assert_eq!(tiles.small_tiles.len(), 12);
        let first_row_y = tiles.small_tiles[0].1.shape_rect.y;
        let first_row = tiles
            .small_tiles
            .iter()
            .filter(|(_, s)| (s.shape_rect.y - first_row_y).abs() < 0.01)
            .count();
        assert_eq!(first_row, 6);
    }

    #[test]
    fn subview_studio_hits_map_to_editor_actions() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.open_view(ControlCentreView::Studio);
        let layout = control_centre_layout(&model, &look);
        let studio = layout.subview.studio.as_ref().expect("studio layout");
        let preset = studio.preset_buttons[1];
        assert_eq!(
            hit_control_centre_target(&model, &layout, preset.1.cx(), preset.1.cy()),
            ControlCentreTarget::Studio(StudioAction::Preset(PanelPreset::Pair))
        );
        assert!(studio.context.is_none());
        model.open_studio_properties(studio, 0, 0.0, 0.0);
        let properties = control_centre_layout(&model, &look);
        assert_eq!(properties.panel, layout.panel);
        let insp = properties
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap()
            .inspector
            .as_ref()
            .unwrap();
        assert_eq!(
            hit_control_centre_target(&model, &properties, insp.up.cx(), insp.up.cy()),
            ControlCentreTarget::Studio(StudioAction::MoveBlockUp(0))
        );
        assert_eq!(
            hit_control_centre_target(&model, &properties, insp.down.cx(), insp.down.cy()),
            ControlCentreTarget::Studio(StudioAction::MoveBlockDown(0))
        );
        assert_eq!(
            hit_control_centre_target(&model, &properties, insp.lie.cx(), insp.lie.cy()),
            ControlCentreTarget::Studio(StudioAction::ToggleLie(0))
        );
        assert_eq!(
            hit_control_centre_target(&model, &layout, studio.reset.cx(), studio.reset.cy()),
            ControlCentreTarget::Studio(StudioAction::ResetLayout)
        );
        assert_eq!(studio.header_buttons.len(), 5);
        for &(action, enabled, rect) in &studio.header_buttons {
            let expected = configure_system::prefs_schema::header_button_enabled(
                &model.system_header_buttons,
                action.token(),
            );
            assert_eq!(enabled, expected);
            assert_eq!(
                hit_control_centre_target(&model, &layout, rect.cx(), rect.cy()),
                ControlCentreTarget::Studio(StudioAction::ToggleHeaderButton(action))
            );
            assert_eq!(
                hit_control_centre_target(&model, &layout, rect.right() + 1.0, rect.y - 1.0),
                ControlCentreTarget::Studio(StudioAction::ToggleHeaderButton(action))
            );
        }
        let index = model
            .panel
            .block_index(ControlCentreBlockKind::Tiles)
            .unwrap();
        model.open_studio_properties(studio, index, 0.0, 0.0);
        let tiles_layout = control_centre_layout(&model, &look);
        let tiles_studio = tiles_layout
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap();
        assert_eq!(
            hit_control_centre_target(
                &model,
                &tiles_layout,
                tiles_studio.add_tile.cx(),
                tiles_studio.add_tile.cy()
            ),
            ControlCentreTarget::Studio(StudioAction::AddCustomTile)
        );
        model.close_studio_tools();
        // Back button returns to main.
        assert_eq!(
            hit_control_centre_target(
                &model,
                &layout,
                layout.subview.back.cx(),
                layout.subview.back.cy()
            ),
            ControlCentreTarget::Back
        );
    }

    #[test]
    fn studio_undo_redo_and_bento_reflow_work() {
        let mut model = sample_model();
        model.open_view(ControlCentreView::Studio);
        let original = model.panel.clone();
        model.activate_target(ControlCentreTarget::Studio(StudioAction::Preset(
            PanelPreset::Wide,
        )));
        assert_ne!(model.panel, original);
        assert_eq!(model.studio_undo.len(), 1);
        model.activate_target(ControlCentreTarget::Studio(StudioAction::Undo));
        assert_eq!(model.panel, original);
        assert_eq!(model.studio_redo.len(), 1);
        model.activate_target(ControlCentreTarget::Studio(StudioAction::Redo));
        assert!(!model.panel.spot(ControlCentreBlockKind::Sliders).lie);
    }

    #[test]
    fn mic_slider_icon_has_no_mute_hitbox() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.panel.sliders = vec![SliderRole::Brightness, SliderRole::Volume, SliderRole::Mic];
        model.panel.apply_preset(PanelPreset::Wide);
        let layout = control_centre_layout(&model, &look);
        let custom = layout.custom.as_ref().expect("custom layout");
        let sliders = custom
            .blocks
            .iter()
            .find(|b| b.kind == ControlCentreBlockKind::Sliders)
            .expect("sliders block");
        let mic = sliders
            .sliders
            .iter()
            .find(|s| s.slider == ControlCentreSlider::Mic)
            .expect("mic slider");
        let hit = hit_control_centre_target(
            &model,
            &layout,
            mic.layout.icon.cx(),
            mic.layout.icon.cy(),
        );
        assert_ne!(hit, ControlCentreTarget::SliderIcon(ControlCentreSlider::Mic));
    }

    #[test]
    fn big_tiles_animate_toggle_springs_and_stay_unsettled_until_done() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_enabled = Some(false);
        model.bluetooth_enabled = Some(false);
        model.dnd = false;
        let mut anim = ControlCentreAnim::snap(&model);
        assert_eq!(anim.tile_blend("wifi", false), 0.0);
        assert_eq!(anim.tile_blend("dnd", false), 0.0);

        model.wifi_enabled = Some(true);
        model.bluetooth_enabled = Some(true);
        model.dnd = true;
        let active = anim.advance(&model, 0.06, &look, false);
        assert!(active);
        assert!(!anim.is_settled());
        let wifi_mid = anim.tile_blend("wifi", true);
        let bt_mid = anim.tile_blend("bluetooth", true);
        let dnd_mid = anim.tile_blend("dnd", true);
        assert!(wifi_mid > 0.05 && wifi_mid < 1.0, "wifi_mid={wifi_mid}");
        assert!(bt_mid > 0.05 && bt_mid < 1.0, "bt_mid={bt_mid}");
        assert!(dnd_mid > 0.05 && dnd_mid < 1.0, "dnd_mid={dnd_mid}");
        assert!(anim.tile_pop("wifi") > 0.0);

        for _ in 0..80 {
            anim.advance(&model, 0.016, &look, false);
        }
        assert!((anim.tile_blend("wifi", true) - 1.0).abs() < 0.01);
        assert!((anim.tile_blend("dnd", true) - 1.0).abs() < 0.01);
    }

    #[test]
    fn studio_hover_badges_custom_tiles_top_and_size_limits() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.open_view(ControlCentreView::Studio);
        let custom_key = model.panel.add_custom_tile();
        let custom_idx = model.panel.tile_index(&custom_key).unwrap();
        model.panel.tiles[custom_idx].label = "VPN Toggle".into();

        // Size limits clamp absurd widths/heights.
        let clamped = PanelConfig::clamp_spot(
            ControlCentreBlockKind::Media,
            PanelGridSpot {
                x: 0,
                y: 0,
                w: 16,
                h: 12,
                lie: true,
            },
        );
        assert_eq!((clamped.w, clamped.h), (10, 4));
        let min_clamped = PanelConfig::clamp_spot(
            ControlCentreBlockKind::Sliders,
            PanelGridSpot {
                x: 0,
                y: 0,
                w: 1,
                h: 1,
                lie: false,
            },
        );
        assert_eq!((min_clamped.w, min_clamped.h), (2, 2));

        // Opening the gallery and switching to Tiles pins custom tiles at the top.
        model.activate_target(ControlCentreTarget::Studio(StudioAction::ToggleLibrary));
        model.activate_target(ControlCentreTarget::Studio(StudioAction::SetTab(
            StudioTab::Tiles,
        )));
        let lib_layout = control_centre_layout(&model, &look);
        let ctx = lib_layout
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap();
        assert_eq!(ctx.tab_buttons.len(), 4);
        assert_eq!(ctx.tile_rows[0].index, custom_idx);

        // Hovering a widget exposes both the `×` remove badge and `edit` badge.
        model.close_studio_tools();
        model.hover_target = Some(ControlCentreTarget::Studio(StudioAction::SelectBlock(0)));
        let layout = control_centre_layout(&model, &look);
        let studio = layout.subview.studio.as_ref().unwrap();
        let cell = studio.grid_cells[0].1;
        let rem = studio::studio_remove_badge_sz(cell, studio.badge_size);
        let ed = studio::studio_edit_badge_sz(cell, studio.badge_size);
        assert_eq!(
            hit_control_centre_target(&model, &layout, rem.cx(), rem.cy()),
            ControlCentreTarget::Studio(StudioAction::RemoveBlock(0))
        );
        assert_eq!(
            hit_control_centre_target(&model, &layout, ed.cx(), ed.cy()),
            ControlCentreTarget::Studio(StudioAction::OpenProperties(0))
        );

        // Opening Widget properties on Tiles with custom tiles must keep scroll at 0
        // and show the custom tile first.
        let tiles_block_idx = model
            .panel
            .block_index(ControlCentreBlockKind::Tiles)
            .unwrap();
        model.activate_target(ControlCentreTarget::Studio(StudioAction::OpenProperties(
            tiles_block_idx,
        )));
        assert_eq!(model.studio_tile_scroll, 0);
        let props_layout = control_centre_layout(&model, &look);
        let props_ctx = props_layout
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap();
        assert_eq!(props_ctx.tile_rows[0].index, custom_idx);
        assert!(props_ctx.tile_scrollbar.is_some());
        assert!(props_ctx.tile_max_scroll > 0.0);
        let y0 = props_ctx.tile_rows[0].rect.y;
        model.studio_tile_scroll_px = 20.0;
        let scrolled_layout = control_centre_layout(&model, &look);
        let scrolled_ctx = scrolled_layout
            .subview
            .studio
            .as_ref()
            .unwrap()
            .context
            .as_ref()
            .unwrap();
        assert!((scrolled_ctx.tile_rows[0].rect.y - (y0 - 20.0)).abs() < 0.01);
    }

    #[test]
    fn morph_differs_between_full_bar_and_floating_pill() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        let start = control_centre_morph(&model, &layout, &look, 0.0, false, false);
        let end = control_centre_morph(&model, &layout, &look, 5.0, false, false);
        assert!(start.panel.w < end.panel.w + 0.01);
        assert!(start.radius <= end.radius);
        assert!(start.content_alpha < 0.01);
        assert!((end.progress - 1.0).abs() < 0.001);
        assert!((end.panel.x - layout.panel.x).abs() < 0.01);
        assert!((end.panel.y - layout.panel.y).abs() < 0.01);
        assert!((end.radius - layout.radius).abs() < 0.01);
        assert!(start.blur > end.blur);
        let anchor = model.anchor.unwrap();
        assert!((start.panel.y - anchor.y).abs() < 0.01);
        assert!((start.panel.h - anchor.h).abs() < 0.01);

        let mut full_look = LookConfig::default();
        full_look.bar.style = "full".to_owned();
        full_look.bar.popup_mode = false;
        let full_layout = control_centre_layout(&model, &full_look);
        let full_start = control_centre_morph(&model, &full_layout, &full_look, 0.0, false, false);
        let full_end = control_centre_morph(&model, &full_layout, &full_look, 5.0, false, false);
        // Full bar morphs from the anchor pill too (right-pinned),
        // like the notifications shade — not a full-width unfold.
        assert!((full_start.panel.w - anchor.w).abs() < 0.01);
        assert!((full_start.panel.x + full_start.panel.w - (anchor.x + anchor.w)).abs() < 0.01);
        assert!(full_start.panel.h < full_end.panel.h);
        assert!((full_end.panel.h - full_layout.panel.h).abs() < 0.01);
        assert!((full_end.radius - full_layout.radius).abs() < 0.01);

        full_look.bar.popup_mode = true;
        let popup_layout = control_centre_layout(&model, &full_look);
        let popup_start =
            control_centre_morph(&model, &popup_layout, &full_look, 0.0, false, false);
        assert!((popup_start.panel.w - anchor.w).abs() < 0.01);
        assert!((popup_start.panel.h - anchor.h).abs() < 0.01);

        let theme = ThemePalette::default();
        let anim = ControlCentreAnim::snap(&model);
        let mid_morph = control_centre_morph(&model, &layout, &look, 0.08, false, false);
        assert!(mid_morph.progress > 0.0 && mid_morph.progress < 1.0);
        // Content fade: held at zero through the 70ms delay, then
        // 180ms cubic-out (snappier than the shade's by design).
        let delay_s = look.bar_ms(70.0) / 1000.0;
        let at_delay = control_centre_morph(&model, &layout, &look, delay_s, false, false);
        assert_eq!(at_delay.content_alpha, 0.0);
        let fade_mid = control_centre_morph(
            &model,
            &layout,
            &look,
            delay_s + look.bar_ms(90.0) / 1000.0,
            false,
            false,
        );
        assert!(
            (fade_mid.content_alpha - 0.875).abs() < 0.02,
            "cubic-out fade midpoint: {}",
            fade_mid.content_alpha
        );
        // Exit mirrors the shade: (1-e)^1.4 fade on the accel curve.
        let exit_mid = control_centre_morph(
            &model,
            &layout,
            &look,
            look.bar_ms(165.0) / 1000.0,
            true,
            false,
        );
        assert!(exit_mid.content_alpha > 0.0 && exit_mid.content_alpha < 0.5);
        assert!(exit_mid.blur > look.dp(5.0));
        let mid = control_centre_scene_morph(&model, &theme, &look, &anim, 0.08, false, false);
        assert_eq!(mid.clear, [0.0; 4]);
        let done = control_centre_scene_morph(&model, &theme, &look, &anim, 5.0, false, false);
        assert!(done.texts.iter().any(|t| t.text == "Control Centre"));

        let closed = control_centre_morph(&model, &layout, &look, 5.0, true, false);
        assert!((closed.progress - 0.0).abs() < 0.01);
    }

    #[test]
    fn anim_advances_view_progress_and_subview_switch() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.open_view(ControlCentreView::Wifi);
        model.wifi_enabled = Some(true);
        let mut anim = ControlCentreAnim::snap(&model);
        assert_eq!(anim.view_progress(), 1.0);
        assert_eq!(anim.subview_switch(), 1.0);
        model.wifi_enabled = Some(false);
        model.bluetooth_enabled = Some(false);
        model.open_view(ControlCentreView::Bluetooth);
        let active = anim.advance(&model, 0.016, &look, false);
        assert!(active);
        assert!(anim.view_progress() < 1.0);
        assert!(anim.subview_switch() < 1.0);
        for _ in 0..240 {
            anim.advance(&model, 0.016, &look, false);
        }
        assert!((anim.view_progress() - 1.0).abs() < 0.01);
        assert!(anim.is_settled());
        let snapped = ControlCentreAnim::snap(&model);
        assert_eq!(snapped.view_progress(), 1.0);
        // Reduced motion settles immediately.
        model.open_view(ControlCentreView::NightLight);
        let mut reduced = ControlCentreAnim::snap(&model);
        let active = reduced.advance(&model, 0.016, &look, true);
        assert!(active || reduced.view_progress() == 1.0);
        assert_eq!(reduced.view_progress(), 1.0);
    }
    #[test]
    fn power_profile_selection_blend_animates_between_segments() {
        let look = LookConfig::default();
        let mut model = sample_model();
        model.power_profiles = vec![
            PowerProfile::PowerSaver,
            PowerProfile::Balanced,
            PowerProfile::Performance,
        ];
        let mut anim = ControlCentreAnim::snap(&model);
        let before = model.power_profile;
        assert_eq!(anim.power_sel_for(before, true), 1.0);
        model.power_profile = PowerProfile::Performance;
        assert!(anim.advance(&model, 0.016, &look, false));
        let mid_new = anim.power_sel_for(PowerProfile::Performance, true);
        let mid_old = anim.power_sel_for(before, false);
        assert!(mid_new > 0.0 && mid_new < 1.0, "incoming blend {mid_new}");
        assert!(mid_old > 0.0 && mid_old < 1.0, "outgoing blend {mid_old}");
        for _ in 0..240 {
            anim.advance(&model, 0.016, &look, false);
        }
        assert_eq!(anim.power_sel_for(PowerProfile::Performance, true), 1.0);
        assert_eq!(anim.power_sel_for(before, false), 0.0);
    }

    #[test]
    fn press_ripple_is_baked_into_parent_element() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut model = sample_model();
        model.wifi_hide_name = false;
        let layout = control_centre_layout(&model, &look);
        let target = ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Wifi));
        let candidates = ripple_rect_candidates(&model, &layout, &target, &look);
        assert!(
            !candidates.is_empty(),
            "wifi tile must have a ripple candidate"
        );
        let (rect, _) = candidates[0];

        let mut anim = ControlCentreAnim::snap(&model);
        anim.start_ripple(target.clone(), 0, (5.0, 6.0), &look);
        assert!(anim.ripple_active());
        assert!(!anim.is_settled());

        // Settled morph: ripple rect sits on the wifi tile bubble.
        let scene = control_centre_scene_morph(&model, &theme, &look, &anim, 5.0, false, false);
        let ripple = scene
            .rects
            .iter()
            .find(|r| matches!(r.mask, glint::render::RectMask::Circle { center, .. } if center == (5.0, 6.0)))
            .unwrap_or_else(|| {
                let masks: Vec<String> = scene
                    .rects
                    .iter()
                    .filter_map(|r| match r.mask {
                        glint::render::RectMask::None => None,
                        other => Some(format!("{other:?} at {},{} {}x{}", r.x, r.y, r.w, r.h)),
                    })
                    .collect();
                panic!("baked wifi-tile ripple missing; masks={masks:?} ripple={:?}", anim.ripple)
            });
        assert!(
            (ripple.x - rect.x).abs() < 0.01 && (ripple.y - rect.y).abs() < 0.01,
            "ripple {ripple:?} must sit on parent {rect:?}"
        );

        // Tween advances with the anim tick and clears; reduced snaps all.
        assert!(anim.advance(&model, 0.05, &look, false));
        assert!(anim.ripple_active());
        let _ = anim.advance(&model, 0.05, &look, true);
        assert!(
            !anim.ripple_active(),
            "reduced advance must snap the ripple off"
        );
        // Candidate resolution is stable/priority-ordered for press reuse.
        let via_point = ripple_rect_for_target(
            &model,
            &layout,
            &target,
            (rect.x + 1.0, rect.y + 1.0),
            &look,
        );
        assert_eq!(via_point.map(|(r, _)| r), Some(rect));
    }

    #[test]
    fn password_edit_caret_selection_and_limit() {
        let mut model = ControlCentreModel::new(1280.0, 800.0);
        model.wifi_enabled = Some(true);
        model.wifi_networks = vec![WifiNetwork::new("Secret", 55, true)];
        model.open_view(ControlCentreView::Wifi);
        assert_eq!(
            model.activate_target(ControlCentreTarget::WifiNetwork(0)),
            None
        );
        let mut edit = model.password_edit().expect("password prompt open");
        edit.apply_paste("secret");
        assert!(model.store_password_edit(edit));
        assert_eq!(model.wifi_password.as_ref().unwrap().input, "secret");
        let mut edit = model.password_edit().unwrap();
        edit.set_cursor(2, false);
        assert!(!model.store_password_edit(edit));
        assert_eq!(model.wifi_password.as_ref().unwrap().input_cursor, 2);
        let mut edit = model.password_edit().unwrap();
        edit.select_all();
        let out = edit.apply_key(
            &glint::text_input::TextInputKey::Insert("x".into()),
            false,
            false,
        );
        assert!(out.changed);
        assert!(model.store_password_edit(edit));
        assert_eq!(model.wifi_password.as_ref().unwrap().input, "x");
        assert_eq!(model.wifi_password.as_ref().unwrap().input_cursor, 1);
        assert!(model.wifi_password.as_ref().unwrap().error.is_none());
        // Clearing / setting input keeps cursor at the end.
        assert!(model.set_password_input("abc"));
        assert_eq!(model.password_edit().unwrap().cursor(), 3);
        assert!(model.push_password_char('d'));
        assert_eq!(model.password_edit().unwrap().cursor(), 4);
        assert!(model.pop_password_char());
        assert_eq!(model.password_edit().unwrap().cursor(), 3);
    }
}
