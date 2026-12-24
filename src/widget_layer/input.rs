// SPDX-License-Identifier: LicenseRef-Unknown
//! Desktop media gestures, widget hit regions, smooth hover states and Lucid
//! edit-mode input glue.
#![allow(dead_code)]

use super::desktop::{
    apply_layout, builtin_preset, desktop_layout, make_user_preset, menu_hit, menu_layout,
    panel_layout, preset_cards, snapshot_cards, toolbar_layout, DesktopMenuState, DesktopRow,
    Ghost, MarqueeState, MenuHit, MenuState, PanelHit, PanelState, PanelTab, Reveal, RouteResult,
    ToolbarTool, UiAction, CURVE_DEFAULT_SPATIAL, CURVE_EMPHASIZED_ACCEL, CURVE_EMPHASIZED_DECEL,
    CURVE_IN_CUBIC, CURVE_OUT_CUBIC, DUR_DESKTOP_ENTER, DUR_DESKTOP_EXIT, DUR_GHOST_LIFT,
    DUR_GHOST_OUT, DUR_MENU_ENTER, DUR_MENU_EXIT, DUR_PANEL_ENTER, DUR_PANEL_EXIT, DUR_SHADE,
};
use super::{cubic_bezier_ease, curve_standard, spatial_duration_secs, LookConfig, WidgetDrawList};
use crate::render::paint::Rect;
use bwliss_shell::widget_paint::{
    ButtonMotion, MediaControl, MediaTarget, WidgetAction, WidgetTarget,
};
use bwliss_shell::widgets::{
    free_spot, remove_badge_rect, screen_fit_scale, todo_items_to_opt, EditHit, OptionValue,
    TodoItem, WidgetBoard, WidgetEditState, WidgetKind, MAX_TODO_ITEMS, MAX_TODO_TEXT, MAX_WIDGETS,
};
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
    ShiftDelete,
    CtrlZ,
    CtrlY,
    CtrlF,
    CtrlA,
    CtrlC,
    CtrlX,
    CtrlV,
    LeftShift,
    RightShift,
    HomeShift,
    EndShift,
    WordLeft,
    WordRight,
    WordLeftShift,
    WordRightShift,
    WordBackspace,
    WordDelete,
    Char(char),
    Other,
}

/// Which inline text field `text_edit` currently holds (Lucid `editUid`
/// fields: GitHub username, Notes body, Todo adder).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFieldKind {
    #[default]
    GithubUser,
    Notes,
    TodoAdd,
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
    /// Live inline field edit `(uid, buffer)`; `text_kind` says which field.
    pub text_edit: Option<(String, String)>,
    pub text_kind: TextFieldKind,
    /// Shared edit caret/anchor byte indices into the active inline buffer.
    pub text_edit_cursor: usize,
    pub text_edit_anchor: usize,
    pub text_edit_history: glint::text_input::TextEditHistory,
    /// Clipboard snapshot supplied by the Wayland glue before routing Ctrl+V.
    pub clipboard: String,
    text_press: bool,
    /// Active pointer drag selection for the inline field / panel search.
    pub text_drag: bool,
    pub panel_search_drag: bool,
    pub spot_uid: Option<String>,
    spot_timer: f32,
    /// Placed-row hover owns the current spot (refreshed while hovered).
    spot_row: Option<String>,
    /// Delayed desktop-menu action `(id, authored ms left)`.
    pending_desktop: Option<(String, f32)>,
    pub pending_desktop_ready: std::collections::VecDeque<String>,
    /// Interface scale for sheet geometry (`LookConfig.ui_scale`).
    pub ui_scale: f32,
    /// Reserved strips `[left, top, right, bottom]` from the last sync.
    pub reserved: [f32; 4],
    pub bar_bottom: bool,
    pub top_clear: f32,
    pub bottom_clear: f32,
    /// Panel behaviour switches, synced from preferences by the glue:
    /// `[widgetsSnap, widgetsPinAll, widgetsHideFullscreen]`.
    pub behaviors: [bool; 3],
    /// Full-screen desktop field grabs empty-desktop presses.
    pub desktop_field: bool,
    pub surface_undo_at: Option<std::time::Instant>,
    pub surface_changed: bool,
    pub toolbar_pressed: Option<ToolbarTool>,
    pub toolbar_hover: Option<ToolbarTool>,
    pub badge_hover: Option<String>,
    badge_pressed: Option<String>,
    /// Per-control springs for smooth switch thumbs and sliding button-group pills.
    pub control_springs: std::collections::HashMap<String, glint::motion::Spring>,
    // ---- Desktop icons (Lucid `DesktopIcons`) --------------------------
    /// Scanned desktop contents (Home, Trash, Desktop folder), refreshed
    /// by [`WidgetInput::refresh_icons`] when the scan stamp changes.
    pub icons: Vec<bwliss_shell::desktop_icons::DesktopIconItem>,
    pub icons_hidden: bool,
    /// Hide the Home / Trash specials (preferences, synced by the glue;
    /// negative flags so the derived default shows everything).
    pub icon_hide_home: bool,
    pub icon_hide_trash: bool,
    /// Animation off (preference or reduced motion); default is on.
    pub icon_animate_off: bool,
    /// Per-icon lively state: appearance wave, selection/hover easing.
    pub icon_anims: std::collections::HashMap<String, icons::IconAnim>,
    /// Cross-app drag preview hovering the desktop.
    pub icon_drop_preview: Option<icons::IconDropPreview>,
    /// Icons gliding to their auto-arranged grid slots.
    pub icon_moves: std::collections::HashMap<String, icons::IconMove>,
    /// Icons on their way out (flying into the Trash, fading away).
    pub icon_leaving: Vec<icons::IconLeaving>,
    /// Per-tile "gulp" pulses (key -> seconds in), after receiving an
    /// icon / being emptied.
    pub icon_gulps: std::collections::HashMap<String, f32>,
    pub icon_selected: std::collections::BTreeSet<String>,
    pub icon_hover: Option<String>,
    pub icon_pressed: Option<String>,
    /// Dragged tile top-lefts as screen fractions, persisted by the
    /// glue-side file in `icons` (loaded lazily on first placement).
    pub icon_positions: bwliss_shell::desktop_icons::IconPositions,
    pub icon_positions_loaded: bool,
    /// In-flight icon drag (candidate until it passes the slop).
    pub icon_drag: Option<icons::IconDrag>,
    /// Icon whose context menu is open (rows built by the glue).
    pub icon_menu_key: Option<String>,
    /// Last icon press `(key, instant)` for double-click detection.
    pub icon_click: Option<(String, std::time::Instant)>,
    /// Measured wallpaper lightness grid for label ink (see
    /// `bwliss_shell::desktop_icons::luma_at`); `None` until measured.
    pub icon_luma: Option<bwliss_shell::desktop_icons::LumaGrid>,
    pub icon_luma_key: String,
    icon_luma_rx:
        Option<std::sync::mpsc::Receiver<(String, Option<bwliss_shell::desktop_icons::LumaGrid>)>>,
    icon_stamp: u64,
    icon_poll: f32,
    /// Current wallpaper path, set by the glue each frame; measured
    /// for label lightness when it changes.
    pub icon_wallpaper: Option<std::path::PathBuf>,
    /// Pending permanent-delete confirmation (desktop icons).
    pub icon_confirm: Option<icons::IconConfirm>,
}

#[derive(Default)]
struct Transition {
    start: ButtonMotion,
    end: ButtonMotion,
    elapsed: f32,
}

// Responsibility modules for the WidgetInput impl (methods stay inherent).
mod edit;
pub(super) mod icons;
mod menus;
mod pointer;
mod routing;
mod state;
mod text;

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
    use bwliss_shell::widget_paint::WidgetBounds;
    use bwliss_shell::widgets::Tone;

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
        let bounds = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
        let mut input = WidgetInput::default();
        feed_targets(&mut input, &clock, bounds);
        let (cx, cy) = (bounds.cx(), bounds.cy());
        let screens = desk_screens();

        // Drag: press, move, release — card follows, click suppressed.
        let pressed = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(pressed.consumed);
        assert!(input.press_drag.is_some());
        let moved_route = input.route_motion(
            &mut board,
            cx + 120.0,
            cy + 80.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(moved_route.consumed);
        let released = input.release_left(
            &mut board,
            cx + 120.0,
            cy + 80.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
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
            Rect {
                x: layout.x,
                y: layout.y,
                w: layout.w,
                h: layout.h,
            },
        );
        let _ = input.press_left(
            &mut board, cx2, cy2, 1920.0, 1080.0, &screens, "DP-1", false,
        );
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
        let layout = input
            .menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1")
            .unwrap();
        let tile = layout
            .style_tiles
            .iter()
            .find(|(id, _, _)| id == "analog")
            .map(|(_, rect, _)| *rect)
            .unwrap();
        let _ = input.press_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let done = input.release_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(done.board_changed);
        assert_eq!(board.instance(&clock).unwrap().variant, "analog");
        assert!(input.menu.is_some());

        // Tone swatch: primary.
        let layout = input
            .menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1")
            .unwrap();
        let swatch = layout
            .tones
            .iter()
            .find(|(tone, _)| *tone == Tone::Primary)
            .map(|(_, rect)| *rect)
            .unwrap();
        let _ = input.press_left(
            &mut board,
            swatch.cx(),
            swatch.y + 22.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let _ = input.release_left(
            &mut board,
            swatch.cx(),
            swatch.y + 22.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(board.instance(&clock).unwrap().opts.tone, Tone::Primary);

        // Bool option: seconds on for analog.
        let layout = input
            .menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1")
            .unwrap();
        let row = layout
            .bools
            .iter()
            .find(|(key, _, _)| key == "seconds")
            .map(|(_, row, _)| *row)
            .expect("seconds bool row for analog");
        let _ = input.press_left(
            &mut board,
            row.cx(),
            row.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let _ = input.release_left(
            &mut board,
            row.cx(),
            row.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(board.instance(&clock).unwrap().opts.seconds);

        // Duplicate spawns a fresh card and closes the sheet.
        let layout = input
            .menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1")
            .unwrap();
        let dup = layout.duplicate;
        let count_before = board.instances.len();
        let _ = input.press_left(
            &mut board,
            dup.cx(),
            dup.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let _ = input.release_left(
            &mut board,
            dup.cx(),
            dup.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(board.instances.len(), count_before + 1);
        assert!(!input.menu.as_ref().is_some_and(|menu| menu.open));

        // Reopen and remove the original.
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        let layout = input
            .menu_layout_for(&board, 1920.0, 1080.0, &screens, "DP-1")
            .unwrap();
        let remove = layout.remove;
        let _ = input.press_left(
            &mut board,
            remove.cx(),
            remove.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let _ = input.release_left(
            &mut board,
            remove.cx(),
            remove.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(board.instance(&clock).is_none());
    }

    #[test]
    fn locked_card_right_drag_never_moves_but_menu_still_opens() {
        let (mut board, clock, _) = desk_board();
        board.set_pinned(&clock, true);
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let (cx, cy) = center_of(&board, &clock);
        let home = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.route_motion(
            &mut board,
            cx + 150.0,
            cy + 90.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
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
        let released =
            input.release_left(&mut board, x + 100.0, y, 1920.0, 1080.0, &screens, "DP-1");
        assert!(released.consumed);
        assert!(board.instance(&vis).unwrap().bw > 400.0);
    }

    #[test]
    fn panel_add_ghost_drop_and_behaviour_toggle() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        input.behaviors = [true, false, false];
        let screens = desk_screens();
        let opened = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        assert!(opened.consumed);
        assert!(input.panel_up() && input.edit_active());
        assert!(input.panel.search_focus);

        // Click-add a digital clock from the gallery.
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let tile = layout
            .tiles
            .iter()
            .find(|(kind, variant, _)| *kind == WidgetKind::Clock && variant == "digital")
            .map(|(_, _, rect)| *rect)
            .unwrap();
        let before = board.instances.len();
        let _ = input.press_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let added = input.release_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(added.board_changed);
        assert_eq!(board.instances.len(), before + 1);
        assert!(input.spot_uid.is_some());

        // Drag-carry a media card out and drop it at the pointer.
        input.panel.category = Some(WidgetKind::Media);
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let tile = layout
            .tiles
            .iter()
            .find(|(kind, variant, _)| *kind == WidgetKind::Media && variant == "card")
            .map(|(_, _, rect)| *rect)
            .unwrap();
        let before = board.instances.len();
        let _ = input.press_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let _ = input.route_motion(
            &mut board,
            tile.cx() + 500.0,
            tile.cy() + 240.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(input
            .panel
            .ghost
            .as_ref()
            .is_some_and(|ghost| ghost.carried));
        let dropped = input.release_left(
            &mut board,
            tile.cx() + 500.0,
            tile.cy() + 240.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(dropped.board_changed);
        assert_eq!(board.instances.len(), before + 1);
        assert!(board
            .instances
            .iter()
            .any(|inst| inst.kind == WidgetKind::Media));

        // Behaviour toggle flips locally and asks the glue to persist.
        let _ = input.press_left(
            &mut board,
            layout.done_btn.x + 4.0,
            layout.done_btn.y + 4.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        // (Done would close; reopen to test the switch instead.)
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        input.panel.tab = PanelTab::Placed;
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let (key, _, _) = &layout.behaviors[0];
        assert_eq!(key, "widgetsSnap");
        let row = layout.behaviors[0].1;
        let _ = input.press_left(
            &mut board,
            row.cx(),
            row.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let toggled = input.release_left(
            &mut board,
            row.cx(),
            row.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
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
                super::super::desktop::DesktopRow::new(
                    "wallpaper",
                    "Change Wallpaper",
                    "wallpaper",
                ),
            ],
        );
        let (consumed, _) = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert_eq!(input.desktop_menu.lit, Some(0));
        let (consumed, _) = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert_eq!(input.desktop_menu.lit, Some(1));
        let (consumed, _) = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert!(!input.desktop_menu.open);
        assert!(input.take_pending_desktop_action().is_none());
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..20 {
            input.advance(0.016, &look, false);
        }
        assert_eq!(
            input.take_pending_desktop_action().as_deref(),
            Some("wallpaper")
        );
    }

    #[test]
    fn marquee_selects_group_and_drag_moves_together() {
        let (mut board, clock, vis) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.press_left(
            &mut board, 50.0, 50.0, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        let _ = input.route_motion(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        let selected = input.edit_state().selection.clone();
        assert!(
            selected.contains(&clock) && selected.contains(&vis),
            "{selected:?}"
        );
        let _ = input.release_left(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");

        let (cx, cy) = center_of(&board, &clock);
        let clock_home = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );
        let vis_home = (
            board.instance(&vis).unwrap().wx,
            board.instance(&vis).unwrap().wy,
        );
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 60.0,
            cy + 40.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.release_left(
            &mut board,
            cx + 60.0,
            cy + 40.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            (clock_home.0 + 60.0, clock_home.1 + 40.0)
        );
        assert_eq!(
            (
                board.instance(&vis).unwrap().wx,
                board.instance(&vis).unwrap().wy
            ),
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
        let (consumed, _) = input.route_key(
            &mut board,
            DesktopKey::Escape,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert!(!input.menu.as_ref().is_some_and(|menu| menu.open));
        // Let the sheet finish fading so the next Escape reaches the panel.
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..20 {
            input.advance(0.016, &look, false);
        }
        assert!(input.menu.is_none());

        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        let (consumed, _) = input.route_key(
            &mut board,
            DesktopKey::Escape,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert!(!input.panel.open);
        assert!(input.edit_active());

        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::Escape,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert!(route
            .actions
            .iter()
            .any(|action| *action == UiAction::ExitImmersive));
    }

    #[test]
    fn github_username_inline_edit_commits_on_enter() {
        let mut board = WidgetBoard::default();
        let gh = board
            .add_widget(WidgetKind::Github, "year", 100.0, 100.0, "")
            .unwrap();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == gh)
            .unwrap();
        let bounds = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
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
        let route = input.press_left(
            &mut board,
            bounds.cx(),
            bounds.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(route.consumed);
        assert!(input.text_editing());
        for ch in "octocat".chars() {
            let (consumed, _) = input.route_key(
                &mut board,
                DesktopKey::Char(ch),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
            assert!(consumed);
        }
        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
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
        let home = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.release_left(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_ne!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            home
        );
        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlZ,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed);
        assert!(route.board_changed);
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            home
        );
    }

    #[test]
    fn desktop_menu_entry_index_counts_preceding_dividers() {
        let mut menu = super::super::desktop::DesktopMenuState::default();
        menu.rows = vec![
            super::super::desktop::DesktopRow::new("widgets", "Widgets", "widgets"),
            super::super::desktop::DesktopRow::new("wallpaper", "Change Wallpaper", "wallpaper"),
            super::super::desktop::DesktopRow::new("edit", "Edit Desktop", "edit").with_divider(),
            super::super::desktop::DesktopRow::new("settings", "Settings", "settings")
                .with_divider(),
        ];
        menu.sync_menu();
        for (row_idx, row) in menu.rows.iter().enumerate() {
            let entry_idx = menu.entry_for_row(row_idx);
            assert_eq!(
                menu.menu.core().id_at(entry_idx).map(String::as_str),
                Some(row.id.as_str())
            );
        }
    }

    #[test]
    fn desktop_menu_up_and_end_wrap_to_last_row() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        input.open_desktop_menu(
            (1700.0, 900.0),
            vec![
                super::super::desktop::DesktopRow::new("widgets", "Widgets", "widgets"),
                super::super::desktop::DesktopRow::new(
                    "wallpaper",
                    "Change Wallpaper",
                    "wallpaper",
                ),
                super::super::desktop::DesktopRow::new("settings", "Settings", "settings"),
            ],
        );
        let (_c, _) = input.route_key(&mut board, DesktopKey::Up, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.desktop_menu.lit, Some(2));
        let (_c, _) = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.desktop_menu.lit, Some(0));
        let (_c, _) = input.route_key(
            &mut board,
            DesktopKey::End,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.desktop_menu.lit, Some(2));
        let (_c, _) = input.route_key(
            &mut board,
            DesktopKey::Home,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.desktop_menu.lit, Some(0));
        let (_c, _) = input.route_key(&mut board, DesktopKey::Up, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.desktop_menu.lit, Some(2));
    }

    #[test]
    fn desktop_menu_second_choice_flushes_first() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let rows = || {
            vec![
                super::super::desktop::DesktopRow::new("widgets", "Widgets", "widgets"),
                super::super::desktop::DesktopRow::new(
                    "wallpaper",
                    "Change Wallpaper",
                    "wallpaper",
                ),
            ]
        };
        input.open_desktop_menu((1700.0, 900.0), rows());
        let _ = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        // Reopen and choose again before the fade delay elapses.
        input.open_desktop_menu((1700.0, 900.0), rows());
        let _ = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Down,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(
            input.take_pending_desktop_action().as_deref(),
            Some("widgets")
        );
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..20 {
            input.advance(0.016, &look, false);
        }
        assert_eq!(
            input.take_pending_desktop_action().as_deref(),
            Some("wallpaper")
        );
    }

    #[test]
    fn right_press_empty_and_additive_marquee_clear_selection() {
        let (mut board, clock, vis) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        // Marquee both cards.
        let _ = input.press_left(
            &mut board, 50.0, 50.0, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        let _ = input.route_motion(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        let _ = input.release_left(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.edit_state().selection.len(), 2);
        // Right press on bare desktop lets the selection go.
        let route = input.press_right(&mut board, 1700.0, 900.0, 1920.0, 1080.0, "DP-1");
        assert_eq!(route.desktop_menu_at, Some((1700.0, 900.0)));
        assert!(input.edit_state().selection.is_empty());
        // Additive marquee replaces too (press clears first).
        let _ = input.press_left(
            &mut board, 50.0, 50.0, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        let _ = input.route_motion(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        let _ = input.release_left(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.edit_state().selection.len(), 2);
        let _ = input.press_left(
            &mut board, 550.0, 50.0, 1920.0, 1080.0, &screens, "DP-1", true,
        );
        let _ = input.route_motion(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        let _ = input.release_left(&mut board, 1100.0, 350.0, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.edit_state().selection, vec![vis.clone()]);
        let _ = clock;
    }

    #[test]
    fn panel_wheel_clamps_and_tabs_keep_their_scroll() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let look = LookConfig::from_parts(Default::default(), 0.0);
        input.sync_look(&look);
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let (px, py) = (layout.sheet.x + 100.0, layout.panes.y + 100.0);
        for _ in 0..200 {
            assert!(input.route_wheel(&board, px, py, 1920.0, 1080.0, &screens, "DP-1", -1.0, 0.0));
        }
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let max_scroll = (layout.content_h - layout.panes.h).max(0.0);
        assert!(max_scroll > 0.0);
        // Wheels move the target; the offset eases toward it per tick
        // (snapped immediately under reduced motion).
        assert_eq!(input.panel.scroll_target, max_scroll);
        input.advance(0.016, &look, true);
        assert_eq!(input.panel.scroll, max_scroll);
        // Extra wheels stay clamped (no runaway past the content end).
        let _ = input.route_wheel(&board, px, py, 1920.0, 1080.0, &screens, "DP-1", -1.0, 0.0);
        input.advance(0.016, &look, true);
        assert_eq!(input.panel.scroll, max_scroll);
        // Tab away and back: each pane keeps its own scroll.
        let add_scroll = input.panel.scroll;
        let _ = input.route_key(
            &mut board,
            DesktopKey::Tab { back: false },
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.tab, PanelTab::Placed);
        let _ = input.route_key(
            &mut board,
            DesktopKey::Tab { back: true },
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.tab, PanelTab::Add);
        assert_eq!(input.panel.scroll, add_scroll);
    }

    #[test]
    fn tap_slop_lets_wiggle_click_but_returned_drag_still_suppresses() {
        let (mut board, clock, _) = desk_board();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == clock)
            .unwrap();
        let bounds = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
        let mut input = WidgetInput::default();
        feed_targets(&mut input, &clock, bounds);
        let screens = desk_screens();
        let (cx, cy) = (bounds.cx(), bounds.cy());
        let home = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );

        // Wiggle inside the slop: card stays, release is a click.
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 2.0,
            cy + 2.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            home
        );
        let released = input.release_left(
            &mut board,
            cx + 2.0,
            cy + 2.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(!released.consumed);
        let _ = input.release_pointer(cx + 2.0, cy + 2.0);
        assert_eq!(
            input.take_widget_action(),
            Some((clock.clone(), WidgetAction::Clock))
        );

        // Drag out and back to the press point: the tap stays suppressed.
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 60.0,
            cy + 40.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_motion(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1");
        let released = input.release_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1");
        assert!(released.consumed && released.suppress_click);
        assert!(input.take_widget_action().is_none());
    }

    #[test]
    fn menu_open_ctrlz_undoes_and_fading_menu_lets_presses_through() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let home = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );
        input.enable_edit_mode(&board, 1920.0, 1080.0);
        let (cx, cy) = center_of(&board, &clock);
        // Move the card (records an undo step), then open its sheet.
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.release_left(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
        // Ctrl+Z reaches the edit underneath the open sheet.
        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlZ,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed && route.board_changed);
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            home
        );
        // A fading sheet takes no input: the press starts a card drag.
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
        input.close_menu();
        assert!(input.menu.is_some());
        let route = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(route.consumed);
        assert!(input.press_drag.is_some());
    }

    #[test]
    fn done_exits_edit_but_panel_stays_and_ctrlz_gates() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_left(&mut board, cx, cy, 1920.0, 1080.0, &screens, "DP-1", false);
        let _ = input.route_motion(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.release_left(
            &mut board,
            cx + 90.0,
            cy + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let moved = (
            board.instance(&clock).unwrap().wx,
            board.instance(&clock).unwrap().wy,
        );
        // What the glue does on Done (minus closing the panel).
        assert!(input.disable_edit_mode(&mut board));
        assert!(input.panel_up());
        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlZ,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed && !route.board_changed);
        assert_eq!(
            (
                board.instance(&clock).unwrap().wx,
                board.instance(&clock).unwrap().wy
            ),
            moved
        );
    }

    #[test]
    fn panel_search_space_select_all_and_enter_adds() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        assert!(input.panel.search_focus);
        for ch in "sticky".chars() {
            let _ = input.route_key(
                &mut board,
                DesktopKey::Char(ch),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
        }
        let _ = input.route_key(
            &mut board,
            DesktopKey::Space,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        for ch in "memo".chars() {
            let _ = input.route_key(
                &mut board,
                DesktopKey::Char(ch),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
        }
        assert_eq!(input.panel.query, "sticky memo");
        // Ctrl+F selects all: the next letter replaces, Backspace clears.
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlF,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Char('c'),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "c");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlF,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Backspace,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "");
        // Enter puts out the first match.
        let _ = input.route_key(
            &mut board,
            DesktopKey::Char('c'),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let before = board.instances.len();
        let (_c, route) = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(route.board_changed);
        assert_eq!(board.instances.len(), before + 1);
    }

    #[test]
    fn placed_row_hover_spots_card_until_pointer_leaves() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        input.panel.switch_tab(PanelTab::Placed);
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..40 {
            input.advance(0.016, &look, false);
        }
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let row = layout
            .rows
            .iter()
            .find(|(uid, _, _, _)| uid == &clock)
            .map(|(_, row, _, _)| *row)
            .unwrap();
        let _ = input.route_motion(
            &mut board,
            row.cx(),
            row.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.spot_uid.as_deref(), Some(clock.as_str()));
        // Stationary hover keeps the spot lit across frames.
        for _ in 0..10 {
            input.advance(0.2, &look, false);
        }
        assert_eq!(input.spot_uid.as_deref(), Some(clock.as_str()));
        let _ = input.route_motion(&mut board, 1700.0, 900.0, 1920.0, 1080.0, &screens, "DP-1");
        assert!(input.spot_uid.is_none());
    }

    #[test]
    fn doomed_layout_only_gates_the_layouts_tab() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        input.panel.doomed = Some(("layout-1".to_string(), "Layout 1".to_string()));
        input.panel.switch_tab(PanelTab::Add);
        let layout =
            super::super::desktop::panel_layout(&input.panel, &board, 1920.0, 1080.0, 1.0, "DP-1");
        let tile = layout.tiles.first().map(|(_, _, rect)| *rect).unwrap();
        let route = input.press_left(
            &mut board,
            tile.cx(),
            tile.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(route.consumed);
        assert!(input.panel.tile_press.is_some());
    }

    fn github_field(board: &mut WidgetBoard) -> (WidgetInput, String, Rect) {
        let gh = board
            .add_widget(WidgetKind::Github, "year", 100.0, 100.0, "")
            .unwrap();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == gh)
            .unwrap();
        let bounds = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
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
        (input, gh, bounds)
    }

    #[test]
    fn github_field_validator_empty_enter_and_discard_fallthrough() {
        let screens = desk_screens();
        // Validator: only letters, digits and hyphens survive, 39 max.
        {
            let mut board = WidgetBoard::default();
            let (mut input, gh, bounds) = github_field(&mut board);
            let _ = input.press_left(
                &mut board,
                bounds.cx(),
                bounds.cy(),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
                false,
            );
            assert!(input.text_editing());
            for ch in "a/b c_d!e-f".chars() {
                let _ = input.route_key(
                    &mut board,
                    DesktopKey::Char(ch),
                    1920.0,
                    1080.0,
                    &screens,
                    "DP-1",
                );
            }
            let _ = input.route_key(
                &mut board,
                DesktopKey::Enter,
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
            assert_eq!(board.instance(&gh).unwrap().opts.user, "abcde-f");
        }
        // Empty Enter keeps the old name.
        {
            let mut board = WidgetBoard::default();
            let (mut input, gh, bounds) = github_field(&mut board);
            board.set_option(&gh, "user", "octocat");
            let _ = input.press_left(
                &mut board,
                bounds.cx(),
                bounds.cy(),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
                false,
            );
            let _ = input.route_key(
                &mut board,
                DesktopKey::End,
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
            for _ in 0..7 {
                let _ = input.route_key(
                    &mut board,
                    DesktopKey::Backspace,
                    1920.0,
                    1080.0,
                    &screens,
                    "DP-1",
                );
            }
            let (_c, route) = input.route_key(
                &mut board,
                DesktopKey::Enter,
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
            assert!(!route.board_changed);
            assert_eq!(board.instance(&gh).unwrap().opts.user, "octocat");
        }
        // Clicking away discards the draft and the press continues.
        {
            let mut board = WidgetBoard::default();
            let (mut input, gh, bounds) = github_field(&mut board);
            board.set_option(&gh, "user", "octocat");
            let _ = input.press_left(
                &mut board,
                bounds.cx(),
                bounds.cy(),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
                false,
            );
            for ch in "xyz".chars() {
                let _ = input.route_key(
                    &mut board,
                    DesktopKey::Char(ch),
                    1920.0,
                    1080.0,
                    &screens,
                    "DP-1",
                );
            }
            let route = input.press_left(
                &mut board, 1700.0, 900.0, 1920.0, 1080.0, &screens, "DP-1", false,
            );
            assert!(route.consumed);
            assert!(!input.text_editing());
            assert!(input.marquee.is_some());
            assert_eq!(board.instance(&gh).unwrap().opts.user, "octocat");
        }
    }

    fn typed_target_input(
        board: &WidgetBoard,
        uid: &str,
        action: WidgetAction,
        bounds: Rect,
    ) -> WidgetInput {
        let mut input = WidgetInput::default();
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = uid.to_string();
        list.widget_targets = vec![bwliss_shell::widget_paint::WidgetTarget {
            action,
            bounds: bwliss_shell::widget_paint::WidgetBounds {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
            },
        }];
        input.update_targets(&[&list]);
        let _ = board;
        input
    }

    fn type_text(input: &mut WidgetInput, board: &mut WidgetBoard, text: &str) {
        let screens = desk_screens();
        for ch in text.chars() {
            let key = if ch == ' ' {
                DesktopKey::Space
            } else {
                DesktopKey::Char(ch)
            };
            let _ = input.route_key(&mut *board, key, 1920.0, 1080.0, &screens, "DP-1");
        }
    }

    #[test]
    fn widget_menu_keyboard_moves_home_end_and_activates() {
        let (mut board, clock, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        let screens = desk_screens();
        let (cx, cy) = center_of(&board, &clock);
        let _ = input.press_right(&mut board, cx, cy, 1920.0, 1080.0, "DP-1");
        let _ = input.release_right(&mut board, cx, cy);
        assert_eq!(input.menu_uid(), Some(clock.as_str()));
        let look = LookConfig::from_parts(Default::default(), 0.0);
        for _ in 0..40 {
            input.advance(0.016, &look, false);
        }
        let key = |input: &mut WidgetInput, board: &mut WidgetBoard, k: DesktopKey| {
            input.route_key(&mut *board, k, 1920.0, 1080.0, &screens, "DP-1")
        };
        // Down walks Lock, Close, first variant face.
        let _ = key(&mut input, &mut board, DesktopKey::Down);
        assert_eq!(input.menu.as_ref().unwrap().hover, Some(MenuHit::Lock));
        let _ = key(&mut input, &mut board, DesktopKey::Down);
        assert_eq!(input.menu.as_ref().unwrap().hover, Some(MenuHit::Close));
        let _ = key(&mut input, &mut board, DesktopKey::Down);
        assert_eq!(
            input.menu.as_ref().unwrap().hover,
            Some(MenuHit::Variant("digital".to_string()))
        );
        // End/Home jump to the last/first targets without activating.
        let _ = key(&mut input, &mut board, DesktopKey::End);
        assert_eq!(input.menu.as_ref().unwrap().hover, Some(MenuHit::Remove));
        let _ = key(&mut input, &mut board, DesktopKey::Home);
        assert_eq!(input.menu.as_ref().unwrap().hover, Some(MenuHit::Lock));
        // Back to the variant face (Lock -> Close -> digital) and activate.
        let _ = key(&mut input, &mut board, DesktopKey::Down);
        let _ = key(&mut input, &mut board, DesktopKey::Down);
        let (consumed, route) = key(&mut input, &mut board, DesktopKey::Enter);
        assert!(consumed && route.board_changed);
        assert_eq!(board.instance(&clock).unwrap().variant, "digital");
        assert!(input.menu.is_some());
        let _ = key(&mut input, &mut board, DesktopKey::Escape);
        assert!(!input.menu.as_ref().is_some_and(|menu| menu.open));
    }

    #[test]
    fn notes_inline_edit_saves_per_keystroke_and_escape_finishes() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let notes = board
            .add_widget(WidgetKind::Notes, "sticky", 100.0, 100.0, "")
            .unwrap();
        board.set_option(&notes, "text", "old");
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == notes)
            .unwrap();
        let bounds = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
        let mut input = typed_target_input(&board, &notes, WidgetAction::NotesEdit, bounds);
        let _ = input.press_left(
            &mut board,
            bounds.cx(),
            bounds.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(input.text_editing());
        assert_eq!(input.text_kind, TextFieldKind::Notes);
        type_text(&mut input, &mut board, "abc");
        let _ = input.route_key(
            &mut board,
            DesktopKey::Space,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        type_text(&mut input, &mut board, "d");
        assert_eq!(board.instance(&notes).unwrap().opts.note_text, "oldabc \nd");
        assert!(board.instance(&notes).unwrap().opts.note_edited_ms > 0);
        let _ = input.route_key(
            &mut board,
            DesktopKey::Escape,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(!input.text_editing());
        assert_eq!(board.instance(&notes).unwrap().opts.note_text, "oldabc \nd");
        // Click-away keeps the text and the press still lands (marquee).
        let _ = input.press_left(
            &mut board,
            bounds.cx(),
            bounds.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        type_text(&mut input, &mut board, "!");
        let route = input.press_left(
            &mut board, 1700.0, 900.0, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        assert!(route.consumed);
        assert!(!input.text_editing());
        assert!(input.marquee.is_some());
        assert_eq!(
            board.instance(&notes).unwrap().opts.note_text,
            "oldabc \nd!"
        );
    }

    #[test]
    fn todo_adder_enter_adds_escape_clears_card_press_keeps_draft() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let todo = board
            .add_widget(
                WidgetKind::Todo,
                WidgetKind::Todo.default_variant(),
                100.0,
                100.0,
                "",
            )
            .unwrap();
        board.set_option(
            &todo,
            "items",
            &todo_items_to_opt(&[TodoItem {
                text: "first".to_string(),
                done: false,
            }]),
        );
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == todo)
            .unwrap();
        let card = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
        let adder = Rect {
            x: card.x + 8.0,
            y: card.bottom() - 50.0,
            w: card.w - 16.0,
            h: 44.0,
        };
        let mut input = typed_target_input(&board, &todo, WidgetAction::TodoAdd, adder);
        let _ = input.press_left(
            &mut board,
            adder.cx(),
            adder.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(input.text_editing());
        assert_eq!(input.text_kind, TextFieldKind::TodoAdd);
        type_text(&mut input, &mut board, "second task");
        let (consumed, route) = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(consumed && route.board_changed);
        let items = &board.instance(&todo).unwrap().opts.todo_items;
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].text, "second task");
        assert!(!items[1].done);
        // Enter keeps the adder open with an empty draft.
        assert!(input.text_editing());
        type_text(&mut input, &mut board, "third");
        // A press on the card itself keeps the draft session (Lucid blur
        // only happens off-card); the press still starts a drag candidate.
        let _ = input.press_left(
            &mut board,
            card.cx(),
            card.y + 30.0,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(input.text_editing());
        // Escape clears the draft and ends editing.
        let _ = input.route_key(
            &mut board,
            DesktopKey::Escape,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(!input.text_editing());
        assert_eq!(board.instance(&todo).unwrap().opts.todo_items.len(), 2);
    }

    #[test]
    fn todo_delete_target_wins_over_row_toggle() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let todo = board
            .add_widget(
                WidgetKind::Todo,
                WidgetKind::Todo.default_variant(),
                100.0,
                100.0,
                "",
            )
            .unwrap();
        let layout = board
            .layouts(1920.0, 1080.0, 1.0)
            .into_iter()
            .find(|layout| layout.uid == todo)
            .unwrap();
        let card = Rect {
            x: layout.x,
            y: layout.y,
            w: layout.w,
            h: layout.h,
        };
        let del = Rect {
            x: card.right() - 30.0,
            y: card.y + 60.0,
            w: 24.0,
            h: 24.0,
        };
        let mut input = WidgetInput::default();
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = todo.clone();
        list.widget_targets = vec![
            bwliss_shell::widget_paint::WidgetTarget {
                action: WidgetAction::TodoToggle(0),
                bounds: bwliss_shell::widget_paint::WidgetBounds {
                    x: card.x,
                    y: card.y,
                    w: card.w,
                    h: card.h,
                },
            },
            bwliss_shell::widget_paint::WidgetTarget {
                action: WidgetAction::TodoDelete(0),
                bounds: bwliss_shell::widget_paint::WidgetBounds {
                    x: del.x,
                    y: del.y,
                    w: del.w,
                    h: del.h,
                },
            },
        ];
        input.update_targets(&[&list]);
        assert_eq!(
            input.context_target(del.cx(), del.cy()),
            Some((todo.clone(), WidgetAction::TodoDelete(0)))
        );
        let _ = input.press_left(
            &mut board,
            del.cx(),
            del.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        let released = input.release_left(
            &mut board,
            del.cx(),
            del.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(!released.consumed);
        let _ = input.release_pointer(del.cx(), del.cy());
        assert_eq!(
            input.take_widget_action(),
            Some((todo.clone(), WidgetAction::TodoDelete(0)))
        );
    }

    #[test]
    fn bar_toolbar_tool_keeps_edit_open_and_opens_options() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        input.sync_look(&LookConfig::from_parts(Default::default(), 0.0));
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        assert!(input.panel_up() && input.edit_active());
        let layout = super::super::desktop::toolbar_layout(
            1920.0,
            1080.0,
            input.scale(),
            input.bar_bottom,
            input.top_clear,
            input.bottom_clear,
            false,
            false,
        );
        let bar = layout
            .tools
            .iter()
            .find(|(tool, _)| *tool == ToolbarTool::Bar)
            .map(|(_, rect)| *rect)
            .unwrap();
        let _ = input.press_left(
            &mut board,
            bar.cx(),
            bar.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert_eq!(input.toolbar_pressed, Some(ToolbarTool::Bar));
        let route = input.release_left(
            &mut board,
            bar.cx(),
            bar.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(route.consumed);
        assert!(route.actions.contains(&UiAction::SurfaceOptions("bar")));
        assert!(input.edit_active());
        assert!(!input.panel_up());
    }

    #[test]
    fn panel_search_selection_clipboard_navigation_and_undo() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        for ch in "Alpha beta".chars() {
            let _ = input.route_key(
                &mut board,
                DesktopKey::Char(ch),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
        }
        assert_eq!(input.panel.query, "alpha beta");
        assert_eq!(input.panel_query_edit().cursor(), input.panel.query.len());
        // Ctrl+A selects all; Ctrl+C copies selection without changing text.
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlA,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(input.panel_query_edit().has_selection());
        let (_, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlC,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(route.clipboard_copy.as_deref(), Some("alpha beta"));
        // Ctrl+V replaces the selection with clipboard text (lowercased).
        input.clipboard = "One Two".to_owned();
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlV,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "one two");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlZ,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "alpha beta");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlY,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "one two");
        // Word navigation, selection and deletion.
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlA,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        input.clipboard = "alpha beta gamma".to_owned();
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlV,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::WordLeft,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel_query_edit().cursor(), 11);
        let _ = input.route_key(
            &mut board,
            DesktopKey::WordLeftShift,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel_query_edit().selected_text(), "beta ");
        let _ = input.route_key(
            &mut board,
            DesktopKey::Backspace,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "alpha gamma");
        let _ = input.route_key(
            &mut board,
            DesktopKey::WordBackspace,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "gamma");
        let _ = input.route_key(
            &mut board,
            DesktopKey::Home,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::WordDelete,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.panel.query, "");
    }

    #[test]
    fn github_inline_field_selection_clipboard_validation_and_undo() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let (mut input, _gh, bounds) = github_field(&mut board);
        let _ = input.press_left(
            &mut board,
            bounds.cx(),
            bounds.cy(),
            1920.0,
            1080.0,
            &screens,
            "DP-1",
            false,
        );
        assert!(input.text_editing());
        for ch in "abc-def".chars() {
            let _ = input.route_key(
                &mut board,
                DesktopKey::Char(ch),
                1920.0,
                1080.0,
                &screens,
                "DP-1",
            );
        }
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlA,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let (_, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlC,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(route.clipboard_copy.as_deref(), Some("abc-def"));
        input.clipboard = "new-user!".to_owned();
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlV,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "new-user");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlZ,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "abc-def");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlY,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "new-user");
        // Inline navigation and selection.
        let _ = input.route_key(
            &mut board,
            DesktopKey::Home,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Right,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::LeftShift,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "n");
        let _ = input.route_key(
            &mut board,
            DesktopKey::Delete,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "ew-user");
        // Uncommitted GitHub text stays in the live edit until Enter.
        let _ = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert!(!input.text_editing());
    }

    #[test]
    fn notes_inline_clipboard_selection_and_newline_navigation() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let notes = board
            .add_widget(WidgetKind::Notes, "sticky", 100.0, 100.0, "")
            .unwrap();
        let mut input = WidgetInput::default();
        input.focus_field(TextFieldKind::Notes, notes.clone(), "old".to_owned());
        assert!(input.text_editing());
        input.clipboard = "a\nb".to_owned();
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlV,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "olda\nb");
        assert_eq!(board.instance(&notes).unwrap().opts.note_text, "olda\nb");
        let _ = input.route_key(
            &mut board,
            DesktopKey::Home,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::WordRightShift,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let (_, route) = input.route_key(
            &mut board,
            DesktopKey::CtrlC,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(route.clipboard_copy.as_deref(), Some("olda"));
        let _ = input.route_key(
            &mut board,
            DesktopKey::End,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Enter,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "olda\nb\n");
        assert_eq!(board.instance(&notes).unwrap().opts.note_text, "olda\nb\n");
        let _ = input.route_key(
            &mut board,
            DesktopKey::CtrlA,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        let _ = input.route_key(
            &mut board,
            DesktopKey::Backspace,
            1920.0,
            1080.0,
            &screens,
            "DP-1",
        );
        assert_eq!(input.inline_text_edit().unwrap().text(), "");
    }

    fn inline_target_input(
        _board: &WidgetBoard,
        uid: &str,
        action: WidgetAction,
        bounds: Rect,
    ) -> WidgetInput {
        let mut input = WidgetInput::default();
        let mut list = super::super::tests::fixture_list(vec![], 0, true);
        list.uid = uid.to_string();
        list.widget_targets = vec![bwliss_shell::widget_paint::WidgetTarget {
            action,
            bounds: bwliss_shell::widget_paint::WidgetBounds {
                x: bounds.x,
                y: bounds.y,
                w: bounds.w,
                h: bounds.h,
            },
        }];
        input.update_targets(&[&list]);
        input
    }

    #[test]
    fn panel_search_click_drag_selects_text() {
        let (mut board, _, _) = desk_board();
        let mut input = WidgetInput::default();
        let screens = desk_screens();
        let _ = input.open_panel(&mut board, 1920.0, 1080.0, "DP-1");
        type_text(&mut input, &mut board, "sticky memo");
        let layout = panel_layout(&input.panel, &board, 1920.0, 1080.0, input.scale(), "DP-1");
        let (text_x, _, size) = super::text::panel_search_text_metrics(&layout, input.scale())
            .expect("panel search metrics");
        let width = |text: &str| bwliss_shell::widget_paint::text_width(text, size, 400);
        let press_x = text_x + width("sticky ");
        let drag_x = text_x + width("sticky memo");
        let y = layout.search.cy();
        let press = input.press_left(
            &mut board, press_x, y, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        assert!(press.consumed);
        assert!(input.panel_search_drag);
        assert_eq!(input.panel_query_edit().cursor(), 7);
        assert!(!input.panel_query_edit().has_selection());
        let motion = input.route_motion(&mut board, drag_x, y, 1920.0, 1080.0, &screens, "DP-1");
        assert!(motion.consumed);
        assert_eq!(input.panel_query_edit().selected_text(), "memo");
        let release = input.release_left(&mut board, drag_x, y, 1920.0, 1080.0, &screens, "DP-1");
        assert!(release.consumed);
        assert!(!input.panel_search_drag);
        assert_eq!(input.panel_query_edit().selected_text(), "memo");
    }

    #[test]
    fn github_inline_click_places_caret_and_drag_selects() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let (mut input, gh, _bounds) = github_field(&mut board);
        board.set_option(&gh, "user", "octocat");
        let layout = board.layout_of(board.instance(&gh).unwrap(), 1920.0, 1080.0, 1.0);
        let zoom = layout.effective_zoom();
        let laid = board.laid_scale;
        let u = |v: f32| (v * laid).round();
        let size = u(13.0);
        let width = |text: &str| bwliss_shell::widget_paint::text_width(text, size, 420);
        let pill_w = ((layout.body_w - u(40.0)).max(1.0)).min(u(240.0)).max(1.0);
        let _ = pill_w;
        let left = layout.body_w * 0.5 - width("octocat") * 0.5;
        let cy = layout.body_h * 0.5;
        let screen = |lx: f32, ly: f32| (layout.x + lx * zoom, layout.y + ly * zoom);
        let (px, py) = screen(left + width("octo"), cy);
        let press = input.press_left(&mut board, px, py, 1920.0, 1080.0, &screens, "DP-1", false);
        assert!(press.consumed);
        assert!(input.text_editing());
        assert_eq!(input.inline_text_edit().unwrap().cursor(), 4);
        assert!(!input.inline_text_edit().unwrap().has_selection());
        let (dx, dy) = screen(left + width("octocat"), cy);
        let motion = input.route_motion(&mut board, dx, dy, 1920.0, 1080.0, &screens, "DP-1");
        assert!(motion.consumed);
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "cat");
        let release = input.release_left(&mut board, dx, dy, 1920.0, 1080.0, &screens, "DP-1");
        assert!(release.consumed);
        assert!(!input.text_drag);
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "cat");
    }

    #[test]
    fn todo_inline_click_and_drag_select_draft() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let todo = board
            .add_widget(
                WidgetKind::Todo,
                WidgetKind::Todo.default_variant(),
                100.0,
                100.0,
                "",
            )
            .unwrap();
        let layout0 = board.layout_of(board.instance(&todo).unwrap(), 1920.0, 1080.0, 1.0);
        let bounds = Rect {
            x: layout0.x,
            y: layout0.y,
            w: layout0.w,
            h: layout0.h,
        };
        let mut input = inline_target_input(&board, &todo, WidgetAction::TodoAdd, bounds);
        let zoom = layout0.effective_zoom();
        let laid = board.laid_scale;
        let u = |v: f32| (v * laid).round();
        let size = u(14.0);
        let width = |text: &str| bwliss_shell::widget_paint::text_width(text, size, 420);
        let x_local = u(10.0);
        let w_local = (layout0.body_w - x_local * 2.0).max(1.0);
        let h_local = u(44.0);
        let y_local = layout0.body_h - u(10.0) - h_local + h_local * 0.5;
        let text_x = x_local + u(44.0);
        let _ = w_local;
        let screen = |lx: f32, ly: f32| (layout0.x + lx * zoom, layout0.y + ly * zoom);
        let (start_x, start_y) = screen(text_x, y_local);
        let press = input.press_left(
            &mut board, start_x, start_y, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        assert!(press.consumed);
        assert!(input.text_editing());
        type_text(&mut input, &mut board, "abc");
        let (click_x, click_y) = screen(text_x + width("a"), y_local);
        let press = input.press_left(
            &mut board, click_x, click_y, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        assert!(press.consumed);
        assert_eq!(input.inline_text_edit().unwrap().cursor(), 1);
        let (drag_x, drag_y) = screen(text_x + width("abc"), y_local);
        let _ = input.route_motion(&mut board, drag_x, drag_y, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "bc");
        let _ = input.release_left(&mut board, drag_x, drag_y, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "bc");
    }

    #[test]
    fn notes_inline_click_across_lines_and_drag_selects() {
        let screens = desk_screens();
        let mut board = WidgetBoard::default();
        let notes = board
            .add_widget(WidgetKind::Notes, "sticky", 100.0, 100.0, "")
            .unwrap();
        let text = "alpha beta\ngamma delta";
        board.set_option(&notes, "text", text);
        let layout0 = board.layout_of(board.instance(&notes).unwrap(), 1920.0, 1080.0, 1.0);
        let bounds = Rect {
            x: layout0.x,
            y: layout0.y,
            w: layout0.w,
            h: layout0.h,
        };
        let mut input = inline_target_input(&board, &notes, WidgetAction::NotesEdit, bounds);
        let zoom = layout0.effective_zoom();
        let laid = board.laid_scale;
        let u = |v: f32| (v * laid).round();
        let size = u(17.0);
        let weight = 480;
        let width = |text: &str| bwliss_shell::widget_paint::text_width(text, size, weight);
        let pad = u(20.0);
        let lh = 1.32 * size;
        let top = pad;
        let screen = |lx: f32, ly: f32| (layout0.x + lx * zoom, layout0.y + ly * zoom);
        let second_y = top + lh * 1.0 + lh * 0.5;
        let (click_x, click_y) = screen(pad + width("gamma "), second_y);
        let press = input.press_left(
            &mut board, click_x, click_y, 1920.0, 1080.0, &screens, "DP-1", false,
        );
        assert!(press.consumed);
        assert!(input.text_editing());
        assert_eq!(input.text_kind, TextFieldKind::Notes);
        let expected = text.find("delta").unwrap();
        assert_eq!(input.inline_text_edit().unwrap().cursor(), expected);
        let (drag_x, drag_y) = screen(pad + width("gamma delta"), second_y);
        let _ = input.route_motion(&mut board, drag_x, drag_y, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "delta");
        let _ = input.release_left(&mut board, drag_x, drag_y, 1920.0, 1080.0, &screens, "DP-1");
        assert_eq!(input.inline_text_edit().unwrap().selected_text(), "delta");
    }
}
