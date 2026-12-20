// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop media gestures, widget hit regions, smooth hover states and Lucid
//! edit-mode input glue.
#![allow(dead_code)]

use super::desktop::{
    apply_layout, builtin_preset, desktop_layout, make_user_preset, menu_hit, menu_layout,
    panel_layout, preset_cards, snapshot_cards,
    toolbar_layout, DesktopMenuState, DesktopRow, Ghost, MarqueeState, MenuHit, MenuState,
    PanelHit, PanelState, PanelTab, Reveal, RouteResult, ToolbarTool, UiAction,
    CURVE_DEFAULT_SPATIAL, CURVE_EMPHASIZED_ACCEL, CURVE_EMPHASIZED_DECEL, CURVE_IN_CUBIC,
    CURVE_OUT_CUBIC, DUR_DESKTOP_ENTER, DUR_DESKTOP_EXIT, DUR_GHOST_LIFT, DUR_GHOST_OUT,
    DUR_MENU_ENTER, DUR_MENU_EXIT, DUR_PANEL_ENTER, DUR_PANEL_EXIT, DUR_SHADE,
};
use super::{cubic_bezier_ease, curve_standard, spatial_duration_secs, LookConfig, WidgetDrawList};
use bwliss_shell::widget_paint::{
    ButtonMotion, MediaControl, MediaTarget, WidgetAction, WidgetTarget,
};
use bwliss_shell::widgets::{
    free_spot, remove_badge_rect, screen_fit_scale, EditHit, OptionValue, WidgetBoard,
    WidgetEditState, WidgetKind, MAX_WIDGETS,
};
use crate::render::paint::Rect;
use std::path::PathBuf;

type Target = (String, MediaTarget);
type WidgetTargetEntry = (String, WidgetTarget);

/// Result of one pointer release: the media button (if any) and the generic
/// widget action (if any) both fire from the same press/release pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetRelease {
    pub media: Option<MediaControl>,
    pub widget: Option<WidgetAction>,
    pub uid: Option<String>,
}

/// A left/right press that may become a card drag (Lucid's drag area and
/// right-drag menu area share one threshold dance).
#[derive(Clone, Debug)]
pub struct PressDrag {
    pub uid: String,
    pub press: (f32, f32),
    pub moved: bool,
    pub via_right: bool,
    pub started: bool,
    pub resize: bool,
    /// Board position/size at press, for moved detection and undo.
    pub home_wx: f32,
    pub home_wy: f32,
    pub home_bw: f32,
    pub home_bh: f32,
    pub board_before: WidgetBoard,
    pub raised_changed: bool,
}

/// Keyboard input for the desktop layer, mapped by the wayland glue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopKey {
    Escape,
    Enter,
    Tab { back: bool },
    Up,
    Down,
    Home,
    End,
    Left,
    Right,
    Space,
    Backspace,
    Delete,
    CtrlZ,
    CtrlF,
    Char(char),
    Other,
}

#[derive(Default)]
pub struct WidgetInput {
    targets: Vec<Target>,
    hover: Option<Target>,
    pressed: Option<Target>,
    pub preview: Option<f64>,
    pub buttons: Vec<(String, MediaControl, ButtonMotion)>,
    transitions: Vec<Transition>,
    widget_targets: Vec<WidgetTargetEntry>,
    hover_widget: Option<WidgetTargetEntry>,
    pressed_widget: Option<WidgetTargetEntry>,
    pending_widget_action: Option<(String, WidgetAction)>,
    hover_progress: f32,
    hover_target: f32,
    edit: WidgetEditState,
    // Desktop sheets and immersive chrome (Lucid WidgetMenu/Panel/Menu).
    pub menu: Option<MenuState>,
    pub panel: PanelState,
    pub desktop_menu: DesktopMenuState,
    pub marquee: Option<MarqueeState>,
    pub press_drag: Option<PressDrag>,
    pub shade: Reveal,
    /// Photo frame click-through state `(uid, index)` (session only).
    pub photo_next: std::collections::HashMap<String, usize>,
    /// Live GitHub username edit `(uid, buffer)`.
    pub text_edit: Option<(String, String)>,
    text_press: bool,
    pub spot_uid: Option<String>,
    spot_timer: f32,
    /// Delayed desktop-menu action `(id, authored ms left)`.
    pending_desktop: Option<(String, f32)>,
    pub pending_desktop_ready: Option<String>,
    /// Interface scale for sheet geometry (`LookConfig.ui_scale`).
    pub ui_scale: f32,
    /// Reserved strips `[left, top, right, bottom]` from the last sync.
    pub reserved: [f32; 4],
    pub bar_bottom: bool,
    pub top_clear: f32,
    pub bottom_clear: f32,
    /// Panel behaviour switches, synced from preferences by the glue:
    /// `[widgetsSnap, widgetsPinAll, widgetsAbove, widgetsHideFullscreen]`.
    pub behaviors: [bool; 4],
    /// Full-screen desktop field grabs empty-desktop presses.
    pub desktop_field: bool,
    pub toolbar_pressed: Option<ToolbarTool>,
    pub toolbar_hover: Option<ToolbarTool>,
    pub badge_hover: Option<String>,
    badge_pressed: Option<String>,
}

#[derive(Default)]
struct Transition {
    start: ButtonMotion,
    end: ButtonMotion,
    elapsed: f32,
}

// Responsibility modules for the WidgetInput impl (methods stay inherent).
mod state;
mod pointer;
mod edit;
mod menus;
mod routing;

fn bounds_region(b: bwliss_shell::widget_paint::WidgetBounds) -> [i32; 4] {
    let x = b.x.floor();
    let y = b.y.floor();
    [
        x as i32,
        y as i32,
        ((b.x + b.w).ceil() - x) as i32,
        ((b.y + b.h).ceil() - y) as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwliss_shell::widgets::Tone;
    use bwliss_shell::widget_paint::WidgetBounds;

    fn input() -> WidgetInput {
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        for (action, y) in [
            (MediaControl::Raise, 0.),
            (MediaControl::Toggle, 0.),
            (MediaControl::Seek, 40.),
        ] {
            list.targets.push(MediaTarget {
                action,
                bounds: WidgetBounds {
                    x: 10.,
                    y,
                    w: 100.,
                    h: 20.,
                },
            });
        }
        let mut input = WidgetInput::default();
        input.update_targets(&[&list]);
        input
    }

    #[test]
    fn topmost_button_requires_matching_release() {
        let mut input = input();
        input.press(20., 10.);
        assert_eq!(input.release(20., 10.), Some(MediaControl::Toggle));
        input.press(20., 10.);
        assert_eq!(input.release(20., 50.), None);
        input.press(20., 10.);
        input.leave();
        assert_eq!(input.release(20., 10.), None);
    }

    #[test]
    fn play_motion_reverses_and_reduced_motion_settles_immediately() {
        let mut input = input();
        let look = LookConfig::from_parts(Default::default(), 0.0);
        input.motion(25., 10.);
        assert!(input.advance(0.016, &look, false));
        assert!(input.animating());
        let hover = input.buttons[1].2.scale_delta;
        assert!(hover > 0.0);
        input.press(25., 10.);
        input.advance(0.016, &look, false);
        assert!(input.buttons[1].2.scale_delta < hover);
        input.advance(0.016, &look, true);
        assert_eq!(input.buttons[1].2.scale_delta, -0.08);
        assert!(!input.animating());
        input.leave();
        input.advance(0.016, &look, true);
        assert_eq!(input.buttons[1].2.scale_delta, 0.0);
    }

    #[test]
    fn scrub_clamps_and_track_change_cancels() {
        let mut input = input();
        input.press(60., 50.);
        assert_eq!(input.preview, Some(0.5));
        input.motion(-20., 90.);
        assert_eq!(input.preview, Some(0.0));
        assert_eq!(input.release(140., 90.), Some(MediaControl::Seek));
        assert_eq!(input.preview, Some(1.0));
        input.press(60., 50.);
        input.cancel();
        assert_eq!(input.release(60., 50.), None);
        assert_eq!(input.preview, None);
    }

    #[test]
    fn widget_targets_regions_and_actions_flow_through_release() {
        use bwliss_shell::widget_paint::{WidgetAction, WidgetBounds, WidgetTarget};
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.widget_targets = vec![
            WidgetTarget {
                action: WidgetAction::Card,
                bounds: WidgetBounds {
                    x: 0.,
                    y: 0.,
                    w: 200.,
                    h: 200.,
                },
            },
            WidgetTarget {
                action: WidgetAction::Clock,
                bounds: WidgetBounds {
                    x: 10.,
                    y: 10.,
                    w: 50.,
                    h: 50.,
                },
            },
            WidgetTarget {
                action: WidgetAction::GithubDay {
                    year: 2026,
                    month: 12,
                    day: 18,
                },
                bounds: WidgetBounds {
                    x: 100.,
                    y: 100.,
                    w: 20.,
                    h: 20.,
                },
            },
        ];
        let mut input = WidgetInput::default();
        input.update_targets(&[&list]);
        let regions = input.regions();
        assert_eq!(regions.len(), 3);
        assert!(regions.contains(&[10, 10, 50, 50]));
        assert_eq!(input.widget_regions().len(), 3);

        input.motion(20., 20.);
        assert_eq!(
            input.hovered_widget(),
            Some(("fixture", WidgetAction::Clock))
        );
        assert_eq!(input.hovered_action(), Some(WidgetAction::Clock));
        input.press(20., 20.);
        let released = input.release_pointer(20., 20.);
        assert_eq!(released.widget, Some(WidgetAction::Clock));
        assert_eq!(released.uid.as_deref(), Some("fixture"));
        assert_eq!(
            input.take_widget_action(),
            Some(("fixture".to_string(), WidgetAction::Clock))
        );
        assert!(input.take_widget_action().is_none());

        // Releasing off the target cancels the action.
        input.press(20., 20.);
        assert_eq!(input.release_widget(150., 150.).is_some(), false);

        // Right-click context target and secondary release.
        assert_eq!(
            input.context_target(110., 110.),
            Some((
                "fixture".to_string(),
                WidgetAction::GithubDay {
                    year: 2026,
                    month: 12,
                    day: 18
                }
            ))
        );
        assert!(input.secondary_press(110., 110.).is_some());
        assert!(input.secondary_release(110., 110.).is_some());
        assert!(input.secondary_release(110., 110.).is_none());

        // Media controls layered over the card win the press.
        list.targets.push(MediaTarget {
            action: MediaControl::Toggle,
            bounds: WidgetBounds {
                x: 10.,
                y: 10.,
                w: 50.,
                h: 50.,
            },
        });
        input.update_targets(&[&list]);
        input.press(20., 20.);
        let both = input.release_pointer(20., 20.);
        assert_eq!(both.media, Some(MediaControl::Toggle));
        assert_eq!(both.widget, None);
    }

    #[test]
    fn hover_state_animates_smoothly_and_snaps_when_reduced() {
        use bwliss_shell::widget_paint::{WidgetAction, WidgetBounds, WidgetTarget};
        let look = LookConfig::from_parts(Default::default(), 0.0);
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.widget_targets.push(WidgetTarget {
            action: WidgetAction::Clock,
            bounds: WidgetBounds {
                x: 0.,
                y: 0.,
                w: 100.,
                h: 100.,
            },
        });
        let mut input = WidgetInput::default();
        input.update_targets(&[&list]);
        input.motion(50., 50.);
        assert!(input.advance(0.016, &look, false));
        assert!(input.hover_progress() > 0.0 && input.hover_progress() < 1.0);
        assert!(input.animating());
        input.advance(0.016, &look, true);
        assert_eq!(input.hover_progress(), 1.0);
        assert!(!input.animating());
        input.leave();
        assert!(input.advance(0.016, &look, true));
        assert_eq!(input.hover_progress(), 0.0);
        assert!(!input.animating());
    }

    #[test]
    fn edit_glue_selects_drags_saves_and_grabs_full_screen() {
        use bwliss_shell::widgets::{EditHit, WidgetBoard, WidgetKind};
        let mut board = WidgetBoard::default();
        let uid = board
            .add_widget(WidgetKind::Visualiser, "bars", 100.0, 100.0, "")
            .unwrap();
        let expected = uid.clone();
        let mut input = WidgetInput::default();
        input.enable_edit_mode(&board, 1920.0, 1080.0);
        assert!(input.edit_active());
        assert_eq!(input.regions(), vec![[0, 0, 1920, 1080]]);
        let hit = input.edit_press(&mut board, 200.0, 150.0, 1920.0, 1080.0);
        assert!(matches!(hit, EditHit::Widget { ref uid, locked: false } if uid == &expected));
        assert!(input.edit_motion(&mut board, 300.0, 200.0));
        assert!(input.edit_release(&board));
        assert_eq!(board.instance(&uid).unwrap().wx, 200.0);
        assert_eq!(board.instance(&uid).unwrap().wy, 150.0);
        assert_eq!(input.edit_state().selected.as_deref(), Some(uid.as_str()));
        assert!(input.edit_select(&mut board, None));
        assert!(input.edit_select(&mut board, Some(&uid)));
        assert!(input.edit_set_option(&mut board, &uid, "tint", "mono"));
        let seq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("bwliss-input-edit-{}-{seq}", std::process::id()));
        let path = dir.join("widgets.json");
        input.edit_save_to(&board, &path).unwrap();
        assert_eq!(
            WidgetBoard::load_from(&path).unwrap().instances,
            board.instances
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(input.disable_edit_mode(&mut board));
        assert!(!input.edit_active());
        assert!(input.hovered_widget().is_none());
    }

    fn desk_board() -> (WidgetBoard, String, String) {
        let mut board = WidgetBoard::default();
        let clock = board
            .add_widget(WidgetKind::Clock, "stack", 100.0, 100.0, "")
            .unwrap();
        let vis = board
            .add_widget(WidgetKind::Visualiser, "bars", 600.0, 100.0, "")
            .unwrap();
        board.set_size(&vis, 400.0, 100.0);
        (board, clock, vis)
    }

    fn center_of(board: &WidgetBoard, uid: &str) -> (f32, f32) {
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == uid)
            .unwrap();
        (layout.x + layout.w * 0.5, layout.y + layout.h * 0.5)
    }

    fn desk_screens() -> Vec<String> {
        vec!["DP-1".to_string()]
    }

    fn feed_targets(input: &mut WidgetInput, uid: &str, bounds: Rect) {
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = uid.to_string();
        list.widget_targets = vec![bwliss_shell::widget_paint::WidgetTarget {
            action: WidgetAction::Clock,
            bounds: bwliss_shell::widget_paint::WidgetBounds {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
            },
        }];
        input.update_targets(&[&list]);
    }

    #[test]
    fn left_drag_moves_card_and_click_without_travel_still_fires() {
        let (mut board, clock, _) = desk_board();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == clock)
            .unwrap();
        let bounds = Rect { x: layout.x, y: layout.y, w: layout.w, h: layout.h };
        let mut input = WidgetInput::default();
        feed_targets(&mut input, &clock, bounds);
        let (cx, cy) = (bounds.cx(), bounds.cy());
        let screens = desk_screens();

        // Drag: press, move, release — card follows, click suppressed.
        let pressed = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(pressed.consumed);
        assert!(input.press_drag.is_some());
        let moved_route = input.route_motion(&mut board, cx + 120.0, cy + 80.0, 1920.0, 1080.0, &screens, "DP-1");
        assert!(moved_route.consumed);
        let released = input.release_left(&mut board, cx + 120.0, cy + 80.0, 1920.0, 1080.0, &screens, "DP-1");
        assert!(released.consumed && released.suppress_click);
        let inst = board.instance(&clock).unwrap();
        assert_eq!((inst.wx, inst.wy), (220.0, 180.0));
        assert!(input.take_widget_action().is_none());

        // Click without travel: release falls through to the action.
        let (cx2, cy2) = center_of(&board, &clock);
        // Targets still describe the pre-drag rect; refresh them.
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == clock)
            .unwrap();
        feed_targets(
            &mut input,
            &clock,
            Rect { x: layout.x, y: layout.y, w: layout.w, h: layout.h },
        );
        let _ = input.press_left(&mut board, cx2, cy2, 1920.0, 1080.0, &screens, "DP-1", false);
        let clicked = input.release_left(&mut board, cx2, cy2, 1920.0, 1080.0, &screens, "DP-1");
        assert!(!clicked.consumed);
        let _ = input.release_pointer(cx2, cy2);
        assert_eq!(
            input.take_widget_action(),
            Some((clock.clone(), WidgetAction::Clock))
        );
    }

    #[test]
    fn media_press_never_starts_a_drag() {
        let (mut board, clock, _) = desk_board();
        let (cx, cy) = center_of(&board, &clock);
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = clock.clone();
        list.targets.push(bwliss_shell::widget_paint::MediaTarget {
            action: MediaControl::Toggle,
            bounds: bwliss_shell::widget_paint::WidgetBounds {
                x: cx - 20.0,
                y: cy - 10.0,
                w: 40.0,
                h: 20.0,
            },
        });
        let mut input = WidgetInput::default();
        input.update_targets(&[&list]);
        let screens = desk_screens();
        let route = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(route.consumed);
        assert!(input.press_drag.is_none());
        let released = input.release_pointer(cx, cy);
        assert_eq!(released.media, Some(MediaControl::Toggle));
    }

    #[test]
    fn right_click_menu_edits_variant_tone_bool_duplicate_and_remove() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        let screens = desk_screens();
        let (cx, cy) = center_of(&board, &clock);

        // Still right press toggles the sheet at the press point.
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        assert!(input.press_drag.as_ref().is_some_and(|drag| drag.via_right));
        let opened = input.release_right(&mut board, cx, cy);
        assert!(opened.consumed);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
        // Let the sheet finish its open animation (height settles at 1.0).
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..40 {
            input.advance(0.016, &look, false);
        }

        // Variant face: stack -> analog, sheet stays open.
        let layout = input.menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1").unwrap();
        let tile = layout
            .style_tiles
            .iter()
            .find(|(id, _, _)| id == "analog")
            .map(|(_, rect, _)| *rect)
            .unwrap();
        let _ = input.press_left(&mut board, tile.cx(), tile.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let done = input.release_left(&mut board, tile.cx(), tile.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert!(done.board_changed);
        assert_eq!(board.instance(&clock).unwrap().variant, "analog");
        assert!(input.menu.is_some());

        // Tone swatch: primary.
        let layout = input.menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1").unwrap();
        let swatch = layout
            .tones
            .iter()
            .find(|(tone, _)| *tone == Tone::Primary)
            .map(|(_, rect)| *rect)
            .unwrap();
        let _ = input.press_left(&mut board, swatch.cx(), swatch.y + 22.0, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.release_left(&mut board, swatch.cx(), swatch.y + 22.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(board.instance(&clock).unwrap().opts.tone, Tone::Primary);

        // Bool option: seconds on for analog.
        let layout = input.menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1").unwrap();
        let row = layout
            .bools
            .iter()
            .find(|(key, _, _)| key == "seconds")
            .map(|(_, row, _)| *row)
            .expect("seconds bool row for analog");
        let _ = input.press_left(&mut board, row.cx(), row.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.release_left(&mut board, row.cx(), row.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert!(board.instance(&clock).unwrap().opts.seconds);

        // Duplicate spawns a fresh card and closes the sheet.
        let layout = input.menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1").unwrap();
        let dup = layout.duplicate;
        let count_before = board.instances.len();
        let _ = input.press_left(&mut board, dup.cx(), dup.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.release_left(&mut board, dup.cx(), dup.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(board.instances.len(), count_before + 1);
        assert!(!input.menu.as_ref().is_some_and(|menu| menu.open));

        // Reopen and remove the original.
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        let layout = input.menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1").unwrap();
        let remove = layout.remove;
        let _ = input.press_left(&mut board, remove.cx(), remove.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.release_left(&mut board, remove.cx(), remove.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert!(board.instance(&clock).is_none());
    }

    #[test]
    fn locked_card_right_drag_never_moves_but_menu_still_opens() {
        let (mut board, clock, _) = desk_board();
        board.set_pinned(&clock, true);
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let (cx, cy) = center_of(&board, &clock);
        let home = (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.route_motion(&mut board, cx + 150.0, cy + 90.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(
            (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy),
            home
        );
        let _ = input.release_right(&mut board, cx + 150.0, cy + 90.0);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
    }

    #[test]
    fn resize_grip_strip_starts_resize_without_selection() {
        let (mut board, _, vis) = desk_board();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == vis)
            .unwrap();
        let (x, y) = (layout.x + layout.w - 4.0, layout.y + layout.h * 0.5);
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let pressed = input.press_left(&mut board, x, y, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(pressed.consumed);
        assert!(input.press_drag.as_ref().is_some_and(|drag| drag.resize));
        let _ = input.route_motion(&mut board, x + 100.0, y, 1920.0, 1080.0, &screens, "DP-1");
        let released = input.release_left(&mut board, x + 100.0, y, 1920.0, 1080.0, &screens, "DP-1");
        assert!(released.consumed);
        assert!(board.instance(&vis).unwrap().bw > 400.0);
    }

    #[test]
    fn panel_add_ghost_drop_and_behaviour_toggle() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        input.behaviors = [true, false, false, false];
        let screens = desk_screens();
        let opened = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        assert!(opened.consumed);
        assert!(input.panel_up() && input.edit_active());
        assert!(input.panel.search_focus);

        // Click-add a digital clock from the gallery.
        let layout = super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let tile = layout
            .tiles
            .iter()
            .find(|(kind, variant, _)| *kind == WidgetKind::Clock && variant == "digital")
            .map(|(_, _, rect)| *rect)
            .unwrap();
        let before = board.instances.len();
        let _ = input.press_left(&mut board, tile.cx(), tile.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let added = input.release_left(&mut board, tile.cx(), tile.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert!(added.board_changed);
        assert_eq!(board.instances.len(), before + 1);
        assert!(input.spot_uid.is_some());

        // Drag-carry a media card out and drop it at the pointer.
        input.panel.category = Some(WidgetKind::Media);
        let layout = super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let tile = layout
            .tiles
            .iter()
            .find(|(kind, variant, _)| *kind == WidgetKind::Media && variant == "card")
            .map(|(_, _, rect)| *rect)
            .unwrap();
        let before = board.instances.len();
        let _ = input.press_left(&mut board, tile.cx(), tile.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(&mut board, tile.cx() + 500.0, tile.cy() + 240.0, 1920.0, 1080.0, &screens, "DP-1");
        assert!(input.panel.ghost.as_ref().is_some_and(|ghost| ghost.carried));
        let dropped = input.release_left(&mut board, tile.cx() + 500.0, tile.cy() + 240.0, 1920.0, 1080.0, &screens, "DP-1");
        assert!(dropped.board_changed);
        assert_eq!(board.instances.len(), before + 1);
        assert!(board
            .instances
            .iter()
            .any(|inst| inst.kind == WidgetKind::Media));

        // Behaviour toggle flips locally and asks the glue to persist.
        let _ = input.press_left(&mut board, layout.done_btn.x + 4.0, layout.done_btn.y + 4.0, 1920.0, 1080.0, &screens, "DP-1", false);
        // (Done would close; reopen to test the switch instead.)
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        input.panel.tab = PanelTab::Placed;
        let layout = super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let (key, _, _) = &layout.behaviors[0];
        assert_eq!(key, "widgetsSnap");
        let row = layout.behaviors[0].1;
        let _ = input.press_left(&mut board, row.cx(), row.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        let toggled = input.release_left(&mut board, row.cx(), row.cy(), 1920.0, 1080.0, &screens, "DP-1");
        assert!(!input.behaviors[0]);
        assert!(toggled
            .actions
            .iter()
            .any(|action| *action == UiAction::BehaviorToggle("widgetsSnap")));
        let _ = clock;
    }

    #[test]
    fn desktop_menu_keyboard_queues_action_after_fade_delay() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let route = input.press_right(&mut board, 1700.0, 900.0, 1920.0, 1080.0, "DP-1");
        assert_eq!(route.desktop_menu_at, Some((1700.0, 900.0)));
        input.open_desktop_menu(
            (1700.0, 900.0),
            vec![
                super::super::desktop::DesktopRow::new("widgets", "Widgets", "widgets"),
                super::super::desktop::DesktopRow::new("wallpaper", "Change Wallpaper", "wallpaper"),
            ],
        );
        let (consumed, _) = input.route_key(&mut board, DesktopKey::Down, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert_eq!(input.desktop_menu.lit, Some(0));
        let (consumed, _) = input.route_key(&mut board, DesktopKey::Down, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert_eq!(input.desktop_menu.lit, Some(1));
        let (consumed, _) = input.route_key(&mut board, DesktopKey::Enter, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(!input.desktop_menu.open);
        assert!(input.take_pending_desktop_action().is_none());
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..20 {
            input.advance(0.016, &look, false);
        }
        assert_eq!(input.take_pending_desktop_action().as_deref(), Some("wallpaper"));
    }

    #[test]
    fn marquee_selects_group_and_drag_moves_together() {
        let (mut board, clock, vis) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.press_left(&mut board, 50.0, 50.0, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        let selected = input.edit_state().selection.clone();
        assert!(selected.contains(&clock) && selected.contains(&vis), "{selected:?}");
        let _ = input.release_left(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");

        let (cx, cy) = center_of(&board, &clock);
        let clock_home = (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy);
        let vis_home = (board.instance(&vis).unwrap().wx, board.instance(&vis).unwrap().wy);
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(&mut board, cx + 60.0, cy + 40.0, 1920.0, 1080.0, &screens, "DP-1");
        let _ = input.release_left(&mut board, cx + 60.0, cy + 40.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(
            (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy),
            (clock_home.0 + 60.0, clock_home.1 + 40.0)
        );
        assert_eq!(
            (board.instance(&vis).unwrap().wx, board.instance(&vis).unwrap().wy),
            (vis_home.0 + 60.0, vis_home.1 + 40.0)
        );
    }

    #[test]
    fn escape_chain_closes_menu_then_panel_then_exits_immersive() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
        let (consumed, _) = input.route_key(&mut board, DesktopKey::Escape, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(!input.menu.as_ref().is_some_and(|menu| menu.open));
        // Let the sheet finish fading so the next Escape reaches the panel.
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..20 {
            input.advance(0.016, &look, false);
        }
        assert!(input.menu.is_none());

        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        let (consumed, _) = input.route_key(&mut board, DesktopKey::Escape, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(!input.panel.open);
        assert!(input.edit_active());

        let (consumed, route) = input.route_key(&mut board, DesktopKey::Escape, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(route
            .actions
            .iter()
            .any(|action| *action == UiAction::ExitImmersive));
    }

    #[test]
    fn github_username_inline_edit_commits_on_enter() {
        let mut board = WidgetBoard::default();
        let gh = board.add_widget(WidgetKind::Github, "year", 100.0, 100.0, "").unwrap();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == gh)
            .unwrap();
        let bounds = Rect { x: layout.x, y: layout.y, w: layout.w, h: layout.h };
        let mut input = WidgetInput::default();
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = gh.clone();
        list.widget_targets = vec![bwliss_shell::widget_paint::WidgetTarget {
            action: WidgetAction::GithubEditUser,
            bounds: bwliss_shell::widget_paint::WidgetBounds {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
            },
        }];
        input.update_targets(&[&list]);
        let screens = desk_screens();
        let route = input.press_left(&mut board, bounds.cx(), bounds.cy(), 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(route.consumed);
        assert!(input.text_editing());
        for ch in "octocat".chars() {
            let (consumed, _) = input.route_key(&mut board, DesktopKey::Char(ch), 1920.0, 1080.0, &screens, "DP-1");
            assert!(consumed);
        }
        let (consumed, route) = input.route_key(&mut board, DesktopKey::Enter, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(!input.text_editing());
        assert_eq!(board.instance(&gh).unwrap().opts.user, "octocat");
        assert!(route.actions.iter().any(|action| matches!(
            action,
            UiAction::GithubUserCommitted(user) if user == "octocat"
        )));
    }

    #[test]
    fn undo_restores_board_after_panel_drag() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        let home = (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy);
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(&mut board, cx + 90.0, cy + 30.0, 1920.0, 1080.0, &screens, "DP-1");
        let _ = input.release_left(&mut board, cx + 90.0, cy + 30.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_ne!(
            (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy),
            home
        );
        let (consumed, route) = input.route_key(&mut board, DesktopKey::CtrlZ, 1920.0, 1080.0, &screens, "DP-1");
        assert!(consumed);
        assert!(route.board_changed);
        assert_eq!(
            (board.instance(&clock).unwrap().wx, board.instance(&clock).unwrap().wy),
            home
        );
    }

}
