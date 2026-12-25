// SPDX-License-Identifier: LicenseRef-Unknown
//! Translate widget display lists into scenes and pointer targets.
#![allow(dead_code)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bwliss_shell::look::LookConfig;
use bwliss_shell::media_art::MediaArtResolver;
use bwliss_shell::shapes::{Cubic, MaterialShape, ShapeGeometry};
use bwliss_shell::status::{
    BatteryStatus, MediaStatus, NetworkStatus, PlaybackState, SystemStatus,
};
use bwliss_shell::theme::ThemePalette;
use bwliss_shell::widget_paint::{
    lucid_at_tone, lucid_container_fill, lucid_secondary, lucid_tertiary, lucid_tone_of,
    media_track_key, media_track_shape_for, paint_board, DrawItem, MediaAnimation, PaintContext,
    Rgba, TextAnchor, WidgetAction, WidgetDrawList,
};
use bwliss_shell::widgets::{
    photo_pick, rgb_to_hex, sanitize_github_user, BatteryInfo, GithubDay, GithubError,
    GithubReport, GithubStatus, MediaInfo, NetworkInfo, ShortcutApp, TodoItem, ToggleInfo,
    VisualiserData, WidgetBoard, WidgetData, WidgetKind, MAX_GITHUB_BYTES, MAX_GITHUB_DAYS,
    PALETTE_SCHEME_STEPS, PALETTE_TONES, VISUALISER_MAX_BANDS,
};

use crate::render::{
    icon_vcenter, FontFamily, RectItem, RectMask, Scene, TextAnchor as SceneTextAnchor,
};

pub use desktop::{DesktopRow, RouteResult, UiAction};
pub use input::icons::{IconConfirmAction, IconLeaving};
pub use input::DesktopKey;

pub use github_fetch::*;
pub use live_data::*;
pub use visualiser::*;
pub use weather_fetch::*;

mod calendar;
mod cover;
pub(crate) mod desktop;
mod github_fetch;
mod icons;
mod input;
mod live_data;
mod sheet;
#[cfg(test)]
mod tests;
pub mod todo_anim;
mod visualiser;
mod weather_fetch;

pub const WIDGET_LAYER_NAMESPACE: &str = "bwliss-widgets";
/// Sheets surface (panel/toolbar) on its own Overlay layer so the
/// compositor frosts the desktop widgets beneath it (same-surface
/// content can't be backdrop-blurred by the compositor).
pub const WIDGET_SHEETS_LAYER_NAMESPACE: &str = "bwliss-widgets-sheets";
/// Popup menu surface (desktop menu, widget menu, inline editor
/// dropdowns and colour popup) mapped above the sheets surface so the
/// compositor blurs the sheets and widgets behind every menu.
pub const WIDGET_POPUP_LAYER_NAMESPACE: &str = "bwliss-widgets-popups";
/// Desktop marquee (click-drag selection box) on its own Overlay layer.
/// KitWM hardcodes this namespace as never-blurred: the box must stay a
/// crisp translucent fill, not a frosted patch like the sheets. It also
/// keeps an empty input region, so it never steals the drag itself.
pub const WIDGET_SELECTION_LAYER_NAMESPACE: &str = "bwliss-widgets-selection";
pub const WIDGET_WEATHER_INTERVAL: Duration = Duration::from_secs(10);
pub const WIDGET_SYSTEM_INTERVAL: Duration = Duration::from_secs(2);
pub const WIDGET_GITHUB_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const WIDGET_VISUALISER_INTERVAL: Duration = Duration::from_millis(55);
const MAX_FALLBACK_DEPTH: u8 = 4;
const MAX_GITHUB_HTML_BYTES: u64 = 4 * 1024 * 1024;

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}
const CAVA_MIN_BANDS: usize = 8;

/// Translates widget paint output into Bwliss scenes and owns the bounded icon
/// cache used for widget glyphs. Scene creation happens only on dirty frames.
pub struct WidgetAdapter {
    pub input: input::WidgetInput,
    pub calendar: calendar::CalendarInput,
    /// Output names for the options sheet's Screen section, set by the
    /// wayland glue before each build.
    pub screens: Vec<String>,
    /// Cards are not painted (widgets disabled or fullscreen-hidden);
    /// sheets above an empty board still paint.
    pub board_hidden: bool,
    media_art: MediaArtResolver,
    covers: cover::CoverCache,
    overlays: cover::OverlayCache,
    desktop_theme_icons: glint::icons::IconCache,
    desktop_icon_theme: Option<String>,
    pub thumbnails: glint::thumbnails::Thumbnails,
    github: GithubFetcher,
    visualiser: VisualiserSampler,
    loading_t: f32,
    frame_seconds: f32,
    fallback_ink: Rgba,
    pub todo_anims: std::collections::HashMap<String, todo_anim::TodoWidgetAnim>,
}

impl WidgetAdapter {
    pub fn new() -> Self {
        Self {
            input: input::WidgetInput::default(),
            calendar: calendar::CalendarInput::default(),
            screens: Vec::new(),
            board_hidden: false,
            media_art: MediaArtResolver::new(256),
            covers: cover::CoverCache::default(),
            overlays: cover::OverlayCache::default(),
            desktop_theme_icons: Default::default(),
            desktop_icon_theme: None,
            thumbnails: Default::default(),
            github: GithubFetcher::default(),
            visualiser: VisualiserSampler::default(),
            loading_t: 0.0,
            frame_seconds: 0.0,
            fallback_ink: [1.0, 1.0, 1.0, 0.65],
            todo_anims: std::collections::HashMap::new(),
        }
    }

    /// Records the output names for sheet geometry beside the primary.
    pub fn set_screens(&mut self, screens: Vec<String>) {
        self.screens = screens;
    }

    /// Paints the board for one screen using Lucid's glass alpha and corner
    /// scale from the active look configuration.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_draw_lists(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
    ) -> Vec<WidgetDrawList> {
        self.paint_draw_lists_animated(
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            None,
        )
    }

    /// Paints the board with a frame of media motion supplied by the caller.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_draw_lists_animated(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        media_animation: Option<MediaAnimation>,
    ) -> Vec<WidgetDrawList> {
        self.input.sync_look(look);
        self.fallback_ink = rgba(theme.on_surface_variant, 0.7);
        self.input.edit_state_mut().set_screen_name(screen_name);
        self.input.edit_state_mut().screen_w = screen_w;
        self.input.edit_state_mut().screen_h = screen_h;
        let photo_overrides: Vec<(String, usize)> = self
            .input
            .photo_next
            .iter()
            .map(|(uid, index)| (uid.clone(), *index))
            .collect();
        let toggle_morphs: Vec<(String, f32)> = data
            .toggles
            .iter()
            .map(|t| {
                let target = if t.on { 1.0 } else { 0.0 };
                let value = self
                    .input
                    .control_spring(format!("toggle:{}", t.key), target);
                (t.key.to_owned(), value)
            })
            .collect();
        let reduced = glint::motion::reduced_motion_requested();
        let mut todo_states = Vec::new();
        for inst in &board.instances {
            if inst.kind != WidgetKind::Todo {
                continue;
            }
            let anim = self.todo_anims.entry(inst.uid.clone()).or_default();
            anim.sync_items(&inst.opts.todo_items, reduced);
            let hovered_row = if self.input.hovered_widget_uid() == Some(inst.uid.as_str()) {
                match self.input.hovered_action() {
                    Some(WidgetAction::TodoToggle(a) | WidgetAction::TodoDelete(a)) => Some(a),
                    _ => None,
                }
            } else {
                None
            };
            anim.set_hovered_row(hovered_row);
            let open_count = inst.opts.todo_items.len().saturating_sub(
                bwliss_shell::widgets::TodoItem::done_count(&inst.opts.todo_items),
            );
            todo_states.push((
                inst.uid.clone(),
                anim.paint_state(open_count, (inst.bw * inst.zoom).max(120.0)),
            ));
        }
        let mut ctx = PaintContext::new(theme, data, screen_w, screen_h);
        ctx.toggle_morphs = toggle_morphs;
        ctx.todo_states = todo_states;
        ctx.photo_overrides = &photo_overrides;
        ctx.media_animation = media_animation;
        ctx.buttons = &self.input.buttons;
        ctx.calendar = self.calendar.view();
        ctx.surface_alpha = if look.glass_alpha.is_finite() {
            look.glass_alpha.clamp(0.0, 1.0)
        } else {
            0.86
        };
        ctx.corner_scale = if look.corner_scale.is_finite() {
            look.corner_scale.clamp(0.0, 1.5)
        } else {
            1.0
        };
        ctx.screen_name = screen_name;
        ctx.primary_screen = primary_screen;
        // Lucid `ShadowText` weights only apply as Flex variable axes:
        // resolve the persisted family the way the renderer does. The
        // brand bundle is always loaded by the renderer, so it counts
        // as loaded here.
        let resolved_family =
            bwliss_shell::typography::resolve_sans_family(&look.font_family, true);
        ctx.shadow_text_flex = bwliss_shell::typography::is_flex_family(&resolved_family, true);
        ctx.surface_tint = look.surface_tint;
        ctx.pill_darkness = look.surface_darkness;
        ctx.accent_punch = look.accent_punch;
        ctx.loading_t = self.loading_t;
        ctx.frame_seconds = self.frame_seconds;
        ctx.hovered_uid = self.input.hovered_widget_uid();
        ctx.hovered_action = self.input.hovered_action();
        ctx.hover_progress = self.input.hover_progress();
        ctx.edit_menu_uid = self.input.menu_uid();
        ctx.edit_drag_uid = self.input.edit_state().drag_uid();
        ctx.edit_panel_open = self.input.panel_up();
        ctx.badge_hover_uid = self.input.badge_hover.as_deref();
        ctx.lock_all = self.input.edit_state().lock_all;
        ctx.edit_selection = &self.input.edit_state().selection;
        ctx.spot_uid = self.input.spot_uid.as_deref();
        ctx.editing_user = self
            .input
            .text_edit
            .as_ref()
            .map(|(uid, text)| (uid.as_str(), text.as_str()));
        ctx.editing_cursor = self.input.text_edit_cursor;
        ctx.editing_anchor = self.input.text_edit_anchor;
        if self.input.immersive() {
            ctx.edit_active = true;
            ctx.edit_selected = self.input.edit_state().selected.as_deref();
            ctx.edit_guides = self.input.edit_guides();
        }
        if self.board_hidden {
            Vec::new()
        } else {
            paint_board(board, &ctx)
        }
    }

    /// Paints and translates a board in one call. Palette/glass/corner changes
    /// are inputs to this call; callers invoke it only when dirty.
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        scale: f32,
    ) -> Scene {
        self.build_scene_animated(
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            scale,
            None,
        )
    }

    /// Paints and translates a board using `media_animation` for the current
    /// frame of track/transport/progress motion.
    #[allow(clippy::too_many_arguments)]
    pub fn build_scene_animated(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        scale: f32,
        media_animation: Option<MediaAnimation>,
    ) -> Scene {
        let (mut base, overlays) = self.build_layers_animated(
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            scale,
            media_animation,
        );
        // Single-scene merge for off-GPU callers: layer order is kept
        // within each primitive batch (real scissor layering needs
        // `build_layers_animated` + `render_layers`).
        for overlay in overlays {
            base.rects.extend(overlay.rects);
            base.shapes.extend(overlay.shapes);
            base.images.extend(overlay.images);
            base.texts.extend(overlay.texts);
        }
        base
    }

    /// Returns `(base, toolbar_scene, panel_chrome, panel_pages, panel_top)`
    /// — the panel paints in three scenes so each gets its own hardware
    /// scissor (see `sheet::paint_panel`).
    ///
    /// Backdrop blur is compositor-controlled: widget cards, the widget
    /// panel and the right-click menus paint translucent glass only, and
    /// KitWM frosts behind their alpha (layer Glass). The previous
    /// in-app path cloned the whole desktop scene and ran a clipped
    /// blur per frame — the drag lag (and occasional blur-pass crash)
    /// this replaces.
    #[allow(clippy::too_many_arguments)]
    pub fn build_layers(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        scale: f32,
        media_animation: Option<MediaAnimation>,
    ) -> (Scene, Scene, Scene, Scene, Scene, Scene, Scene) {
        let lists = self.paint_draw_lists_animated(
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            media_animation,
        );
        let mut base = self.scene_from_draw_lists(&lists, screen_w, screen_h, scale);
        // Desktop icons paint under the widgets (and under the edit
        // shade/dim spliced ahead of them below).
        let icons = self.paint_desktop_icons_scene(
            board,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            scale,
        );
        base.rects.splice(0..0, icons.rects);
        base.shapes.splice(0..0, icons.shapes);
        base.images.splice(0..0, icons.images);
        base.texts.splice(0..0, icons.texts);
        self.input.prune_missing(board);
        let surface_alpha = if look.glass_alpha.is_finite() {
            look.glass_alpha.clamp(0.0, 1.0)
        } else {
            0.86
        };
        let mut under = Scene::new([0.0, 0.0, 0.0, 0.0]);
        sheet::paint_shade(
            &mut under,
            theme,
            self.input.shade.value,
            screen_w,
            screen_h,
        );
        sheet::paint_panel_dim(
            &mut under,
            theme,
            self.input.panel.reveal.value,
            look.blur > 0.0,
            screen_w,
            screen_h,
        );
        base.rects.splice(0..0, under.rects);

        // The marquee paints into its own scene on the dedicated
        // selection surface (see WIDGET_SELECTION_LAYER_NAMESPACE):
        // KitWM never blurs that surface, unlike the sheets frost.
        let mut selection = Scene::new([0.0, 0.0, 0.0, 0.0]);
        if let Some(marquee) = &self.input.marquee {
            if marquee.dragging {
                sheet::paint_marquee(&mut selection, theme, marquee.rect());
            }
        }
        let mut toolbar = Scene::new([0.0, 0.0, 0.0, 0.0]);
        sheet::paint_toolbar(
            self,
            &mut toolbar,
            board,
            theme,
            screen_w,
            screen_h,
            surface_alpha,
        );

        // Panel layers: chrome below, clipped paged content, then the
        // footer/menus layer. `render_layers` scissors each one; merging
        // them into a single scene would batch all pane text over the
        // footer band (the old "footer is not opaque" bug).
        let mut overlay = Scene::new([0.0, 0.0, 0.0, 0.0]);
        let mut pages = Scene::new([0.0, 0.0, 0.0, 0.0]);
        let mut top = Scene::new([0.0, 0.0, 0.0, 0.0]);
        sheet::paint_panel(
            self,
            &mut overlay,
            &mut pages,
            &mut top,
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            surface_alpha,
        );
        // The drag ghost belongs with the desktop widgets (same surface),
        // not the sheets layer above them.
        sheet::paint_ghost(self, &mut base, board, data, theme, look, surface_alpha);
        let screens = self.screens.clone();
        let mut popup = Scene::new([0.0, 0.0, 0.0, 0.0]);
        sheet::paint_menu(
            self,
            &mut popup,
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            &screens,
            screen_name,
            surface_alpha,
        );
        sheet::paint_desktop_menu(self, &mut popup, theme, screen_w, screen_h, surface_alpha);
        self.paint_icon_confirm_scene(&mut popup, theme, screen_w, screen_h);
        (base, toolbar, overlay, pages, top, popup, selection)
    }

    /// Returns `(desktop_widgets, sheets_overlay_layers)` — the sheets
    /// scenes bottom-to-top (toolbar, panel chrome, clipped panel pages,
    /// footer/menus) for a single `Renderer::render_layers` submission.
    #[allow(clippy::too_many_arguments)]
    pub fn build_layers_animated(
        &mut self,
        board: &WidgetBoard,
        data: &WidgetData,
        theme: &ThemePalette,
        look: &LookConfig,
        screen_w: f32,
        screen_h: f32,
        screen_name: &str,
        primary_screen: bool,
        scale: f32,
        media_animation: Option<MediaAnimation>,
    ) -> (Scene, Vec<Scene>) {
        let (base, toolbar, overlay, pages, top, popup, selection) = self.build_layers(
            board,
            data,
            theme,
            look,
            screen_w,
            screen_h,
            screen_name,
            primary_screen,
            scale,
            media_animation,
        );
        let is_nonempty = |s: &Scene| {
            !s.rects.is_empty()
                || !s.shapes.is_empty()
                || !s.images.is_empty()
                || !s.texts.is_empty()
        };
        let mut layers = Vec::new();
        for scene in [toolbar, overlay, pages, top, popup, selection] {
            if is_nonempty(&scene) {
                layers.push(scene);
            }
        }
        (base, layers)
    }

    /// Converts display lists to a transparent Bwliss scene. Lists are painted
    /// in ascending `z_order` (stable for equal keys); list visibility and
    /// screen bounds are enforced without adding unsupported clipping.
    pub fn scene_from_draw_lists(
        &mut self,
        lists: &[WidgetDrawList],
        screen_w: f32,
        screen_h: f32,
        _scale: f32,
    ) -> Scene {
        let mut scene = Scene::new([0.0, 0.0, 0.0, 0.0]);
        let screen_w = if screen_w.is_finite() && screen_w > 0.0 {
            screen_w
        } else {
            f32::NAN
        };
        let screen_h = if screen_h.is_finite() && screen_h > 0.0 {
            screen_h
        } else {
            f32::NAN
        };
        let mut ordered: Vec<&WidgetDrawList> = lists
            .iter()
            .filter(|list| list.visible && list_onscreen(list, screen_w, screen_h))
            .collect();
        ordered.sort_by_key(|list| list.z_order);
        self.input.update_targets(&ordered);
        self.calendar.update_targets(&ordered);
        let scale = if _scale.is_finite() && _scale > 0.0 {
            _scale
        } else {
            1.0
        };
        for list in ordered {
            // Lucid's only mono widget face: Fetch terminal.
            let mono_text = list.kind == WidgetKind::Fetch && list.variant == "terminal";
            let media_fallback = (list.kind == WidgetKind::Media).then_some(self.fallback_ink);
            let mut image_rects: Vec<(f32, f32, f32, f32)> = Vec::new();
            for item in &list.items {
                match item {
                    DrawItem::Image { x, y, w, h, .. } => {
                        if rect_onscreen(*x, *y, *w, *h, screen_w, screen_h) {
                            image_rects.push((*x, *y, *w, *h));
                        }
                        self.push_item(
                            &mut scene,
                            item,
                            screen_w,
                            screen_h,
                            0,
                            mono_text,
                            media_fallback,
                        );
                    }
                    DrawItem::MorphImage { x, y, w, h, .. } => {
                        if rect_onscreen(*x, *y, *w, *h, screen_w, screen_h) {
                            image_rects.push((*x, *y, *w, *h));
                        }
                        self.push_item(
                            &mut scene,
                            item,
                            screen_w,
                            screen_h,
                            0,
                            mono_text,
                            media_fallback,
                        );
                    }
                    DrawItem::Polygon { points, fill, .. }
                        if polygon_overlaps_any(points, &image_rects) =>
                    {
                        if !self.push_overlay_polygon(
                            &mut scene, points, *fill, screen_w, screen_h, scale,
                        ) {
                            self.push_item(
                                &mut scene,
                                item,
                                screen_w,
                                screen_h,
                                0,
                                mono_text,
                                media_fallback,
                            );
                        }
                    }
                    _ => self.push_item(
                        &mut scene,
                        item,
                        screen_w,
                        screen_h,
                        0,
                        mono_text,
                        media_fallback,
                    ),
                }
            }
        }
        scene
    }

    // ------------------------------------------------------------------
    // Additive wayland glue: pointer regions, actions, edit mode, sources
    // ------------------------------------------------------------------

    /// All pointer regions (media buttons, widget actions/tiles/day cells and
    /// calendar card) for `wl_surface.set_input_region`.
    pub fn input_regions(&self) -> Vec<[i32; 4]> {
        let mut rects = self.input.regions();
        for rect in self.calendar.regions() {
            if !rects.contains(&rect) {
                rects.push(rect);
            }
        }
        rects
    }

    /// Regions for the desktop-widgets (Bottom) surface. This surface
    /// keeps the full `regions()` semantics: the desktop-field grab
    /// (bare-desktop presses for the context menu / deselect) and
    /// edit-mode grabs route here. Sheets have their own Overlay
    /// surface above it, which wins input while a sheet is open, so
    /// the overlapping fullscreen conditions on this surface are
    /// harmless.
    pub fn widget_input_regions(&self) -> Vec<[i32; 4]> {
        self.input_regions()
    }

    /// Regions for the sheets surface (panel/menus/toolbar/drag grab).
    pub fn sheet_regions(&self) -> Vec<[i32; 4]> {
        self.input.sheet_regions()
    }

    pub fn edit_active(&self) -> bool {
        self.input.edit_active()
    }

    pub fn enable_edit_mode(&mut self, board: &WidgetBoard, screen_w: f32, screen_h: f32) {
        self.input.enable_edit_mode(board, screen_w, screen_h);
    }

    pub fn disable_edit_mode(&mut self, board: &mut WidgetBoard) -> bool {
        self.input.disable_edit_mode(board)
    }

    pub fn set_edit_mode(
        &mut self,
        board: &mut WidgetBoard,
        active: bool,
        screen_w: f32,
        screen_h: f32,
    ) -> bool {
        self.input.set_edit_mode(active, board, screen_w, screen_h)
    }

    pub fn select_widget(&mut self, board: &mut WidgetBoard, uid: Option<&str>) -> bool {
        self.input.edit_select(board, uid)
    }

    pub fn configure_widget(&mut self, uid: Option<&str>) -> bool {
        self.input.edit_configure(uid)
    }

    pub fn edit_press(
        &mut self,
        board: &mut WidgetBoard,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> bwliss_shell::widgets::EditHit {
        self.input.edit_press(board, x, y, screen_w, screen_h)
    }

    pub fn edit_motion(&mut self, board: &mut WidgetBoard, x: f32, y: f32) -> bool {
        self.input.edit_motion(board, x, y)
    }

    pub fn edit_release(&mut self, board: &WidgetBoard) -> bool {
        self.input.edit_release(board)
    }

    pub fn edit_add_widget(
        &mut self,
        board: &mut WidgetBoard,
        kind: WidgetKind,
        variant: &str,
        x: f32,
        y: f32,
        screen_name: &str,
    ) -> Option<String> {
        self.input
            .edit_add_widget(board, kind, variant, x, y, screen_name)
    }

    pub fn edit_remove_widget(&mut self, board: &mut WidgetBoard, uid: &str) -> bool {
        self.input.edit_remove_widget(board, uid)
    }

    pub fn edit_set_option(
        &mut self,
        board: &mut WidgetBoard,
        uid: &str,
        key: &str,
        value: &str,
    ) -> bool {
        self.input.edit_set_option(board, uid, key, value)
    }

    pub fn save_board(&mut self, board: &WidgetBoard) -> Result<PathBuf, String> {
        self.input.edit_save(board)
    }

    pub fn save_board_to(&mut self, board: &WidgetBoard, path: &Path) -> Result<(), String> {
        self.input.edit_save_to(board, path)
    }

    pub fn release_pointer(&mut self, x: f32, y: f32) -> input::WidgetRelease {
        self.input.release_pointer(x, y)
    }

    pub fn take_widget_action(&mut self) -> Option<(String, WidgetAction)> {
        self.input.take_widget_action()
    }

    pub fn context_target(&self, x: f32, y: f32) -> Option<(String, WidgetAction)> {
        self.input.context_target(x, y)
    }

    /// Forces a live GitHub contributions fetch for `user` (background thread,
    /// bounded output, graceful cache/offline fallback).
    pub fn request_github(&mut self, user: &str) -> bool {
        self.github.request(user)
    }

    /// Throttled request used by polling loops (30 minute Lucid cadence).
    pub fn ensure_github(&mut self, board: &WidgetBoard) -> bool {
        let Some(user) = board.github_user() else {
            return false;
        };
        self.github.ensure_recent(user)
    }

    /// Advances the shared loading-indicator phase (shape steps).
    pub fn advance_loading(&mut self, dt: f32) {
        self.loading_t = (self.loading_t + dt.max(0.0) / 0.65) % 7.0;
        self.frame_seconds = (self.frame_seconds + dt.max(0.0)) % 3600.0;
    }

    /// Advances all To-do / Up next spring animations.
    pub fn advance_todo_anims(&mut self, dt: f32, reduced: bool) -> bool {
        let mut active = false;
        for anim in self.todo_anims.values_mut() {
            active |= anim.advance(dt, reduced);
        }
        active
    }

    /// Drains finished GitHub fetches into `data.github`.
    pub fn poll_github(&mut self, data: &mut WidgetData) -> bool {
        let mut changed = false;
        while let Some(update) = self.github.poll() {
            if update.status != data.github {
                data.github = update.status;
                changed = true;
            }
        }
        changed
    }

    /// Starts/restarts the shared cava process and applies new bar values to
    /// `data.visualiser`. Safe to call every frame while visualisers are on
    /// screen; does nothing and returns false if cava is unavailable.
    pub fn poll_visualiser(&mut self, data: &mut WidgetData, bands: usize, now: Instant) -> bool {
        let mut changed = false;
        if self.visualiser.ensure_running(bands) {
            // Process is up (or already running at this band count).
        }
        if let Some(next) = self.visualiser.poll(now) {
            changed |= data.apply_visualiser(next);
        }
        changed
    }

    pub fn stop_visualiser(&mut self) {
        self.visualiser.stop();
    }

    pub fn stop_sources(&mut self) {
        self.visualiser.stop();
    }

    fn push_overlay_polygon(
        &mut self,
        scene: &mut Scene,
        points: &[(f32, f32)],
        fill: Rgba,
        screen_w: f32,
        screen_h: f32,
        scale: f32,
    ) -> bool {
        if !polygon_onscreen(points, 0.0, screen_w, screen_h) {
            return false;
        }
        let Some((x0, y0, x1, y1)) = points_bounds(points, 0.0) else {
            return false;
        };
        let (w, h) = (x1 - x0, y1 - y0);
        if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
            return false;
        }
        let Some(asset) = self.overlays.polygon(points, fill, scale) else {
            return false;
        };
        scene.image(x0, y0, w, h, asset, 1.0);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn push_media_placeholder(
        &self,
        scene: &mut Scene,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgba,
        alpha: f32,
    ) {
        let size = (w.min(h) * 0.34).max(1.0);
        scene.text_anchored(
            x + w * 0.5,
            icon_vcenter(y + h * 0.5, size),
            "music_note",
            size,
            400,
            [color[0], color[1], color[2], color[3] * alpha],
            FontFamily::Icons,
            SceneTextAnchor::Center,
        );
        if let Some(text) = scene.texts.last_mut() {
            text.symbol_filled = true;
        }
    }

    fn push_item(
        &mut self,
        scene: &mut Scene,
        item: &DrawItem,
        screen_w: f32,
        screen_h: f32,
        depth: u8,
        mono_text: bool,
        media_fallback: Option<Rgba>,
    ) {
        if depth > MAX_FALLBACK_DEPTH {
            return;
        }
        match item {
            DrawItem::LoadingIndicator {
                cx,
                cy,
                size,
                t,
                color,
                container,
            } => {
                if *size > 0.0
                    && rect_onscreen(
                        cx - size * 0.5,
                        cy - size * 0.5,
                        *size,
                        *size,
                        screen_w,
                        screen_h,
                    )
                {
                    scene.loading_indicator(*cx, *cy, *size, *t, *color, *container);
                }
            }
            DrawItem::Checkbox {
                cx,
                cy,
                size,
                state,
                accent,
                on_accent,
                outline,
            } => {
                let pad = size * 1.4;
                if *size > 0.0
                    && rect_onscreen(cx - pad, cy - pad, pad * 2.0, pad * 2.0, screen_w, screen_h)
                {
                    glint::checkbox::paint_expressive_checkbox_state(
                        scene, *cx, *cy, *size, *state, *accent, *on_accent, *outline,
                    );
                }
            }
            DrawItem::TileFill {
                bounds,
                radius,
                fraction,
                fill,
            } => {
                let (x, y, w, h) = (bounds.x, bounds.y, bounds.w, bounds.h);
                if rect_onscreen(x, y, w, h, screen_w, screen_h) {
                    let len = scene.rects.len();
                    scene.round_rect(x, y, w, h, *radius, *fill);
                    if let Some(rect) = scene.rects.get_mut(len) {
                        if *fraction < 1.0 {
                            rect.mask = RectMask::FillFromBottom(*fraction);
                        }
                    }
                }
            }
            DrawItem::Rect {
                x,
                y,
                w,
                h,
                radii,
                fill,
                border,
            } => {
                if rect_onscreen(*x, *y, *w, *h, screen_w, screen_h) {
                    push_rect(scene, *x, *y, *w, *h, *radii, *fill, *border);
                }
            }
            DrawItem::Text {
                x,
                y,
                text,
                size,
                weight,
                color,
                anchor,
                max_width,
                shadow_text,
                tabular,
                tracking_em,
                glow,
            } => {
                if text.is_empty()
                    || !(x.is_finite() && y.is_finite() && size.is_finite())
                    || *size <= 0.0
                    || *weight == 0
                {
                    return;
                }
                let color = sanitize_color(*color);
                if color[3] <= 0.0 {
                    return;
                }
                if !text_onscreen(*x, *y, text, *size, *anchor, *max_width, screen_w, screen_h) {
                    return;
                }
                let scene_anchor = match anchor {
                    TextAnchor::Start => SceneTextAnchor::Start,
                    TextAnchor::Center => SceneTextAnchor::Center,
                    TextAnchor::End => SceneTextAnchor::End,
                };
                // `max_width` is already folded into the string by widget_paint's
                // `fit_text`; scene text items are single-line, so applying it as
                // a wrap width here would risk an unwanted second line.
                let _ = max_width;
                // Lucid LText/ShadowText always use `Theme.fontFamily`
                // (the configured sans): tabular figures are `tnum` on
                // that sans, never a mono/display switch. The one mono
                // exception in Lucid is the Fetch terminal variant
                // (`font.family: "monospace"` in FetchWidget.qml).
                let family = if mono_text {
                    FontFamily::Mono
                } else {
                    FontFamily::Sans
                };
                let _ = (*shadow_text, *tabular);
                scene.text_anchored_styled(
                    *x,
                    *y,
                    text.clone(),
                    *size,
                    *weight,
                    color,
                    family,
                    scene_anchor,
                    *tabular,
                    *tracking_em,
                );
                if let Some(glow) = glow {
                    if let Some(item) = scene.texts.last_mut() {
                        item.glow = Some(glint::render::TextGlow {
                            color: sanitize_color(glow.color),
                            radius: glow.radius.max(0.0),
                            intensity: glow.intensity.clamp(0.0, 4.0),
                        });
                    }
                }
            }
            DrawItem::Icon {
                name,
                x,
                y,
                size,
                color,
                alpha,
            } => {
                if !(x.is_finite() && y.is_finite() && size.is_finite())
                    || *size <= 0.0
                    || !alpha.is_finite()
                    || *alpha <= 0.0
                {
                    return;
                }
                let base = sanitize_color(*color);
                if base[3] <= 0.0 {
                    return;
                }
                if !rect_onscreen(*x, *y, *size, *size, screen_w, screen_h) {
                    return;
                }
                let color = [base[0], base[1], base[2], alpha.clamp(0.0, 1.0) * base[3]];
                scene.text(
                    *x,
                    icon_vcenter(*y + *size * 0.5, *size),
                    *name,
                    *size,
                    400,
                    color,
                    FontFamily::Icons,
                );
                if let Some(symbol) = scene.texts.last_mut() {
                    // Lucid glance fills its weather glyphs (WeatherIcon
                    // parts) and its context icon (`Icon { fill: 1 }`);
                    // the outline variants wash out on a light wallpaper.
                    symbol.symbol_filled = matches!(
                        *name,
                        "play_arrow"
                            | "pause"
                            | "skip_previous"
                            | "skip_next"
                            | "music_note"
                            | "wb_sunny"
                            | "bedtime"
                            | "partly_cloudy_day"
                            | "partly_cloudy_night"
                            | "cloud"
                            | "foggy"
                            | "rainy"
                            | "weather_snowy"
                            | "thunderstorm"
                            | "event"
                            | "timer"
                            | "self_improvement"
                            | "battery_alert"
                            | "wb_twilight"
                            | "umbrella"
                    );
                }
            }
            DrawItem::Image {
                x,
                y,
                w,
                h,
                source,
                shape,
                corner,
                alpha,
            } => {
                if *x < 0.0
                    || *y < 0.0
                    || !(*x).is_finite()
                    || !(*y).is_finite()
                    || !(*w).is_finite()
                    || !(*h).is_finite()
                    || *w <= 0.0
                    || *h <= 0.0
                    || !alpha.is_finite()
                    || *alpha <= 0.0
                    || source.trim().is_empty()
                {
                    return;
                }
                if rect_onscreen(*x, *y, *w, *h, screen_w, screen_h) {
                    let mut drawn = false;
                    if let Some(asset) = self.media_art.resolve(source) {
                        if let Some(shape) = shape
                            .as_deref()
                            .and_then(bwliss_shell::shapes::MaterialShape::from_id)
                        {
                            if let Some(cover) = self.covers.resolve(&asset, shape) {
                                scene.image(*x, *y, *w, *h, cover, alpha.clamp(0.0, 1.0));
                                drawn = true;
                            }
                        } else {
                            let radius = if corner.is_finite() && *corner > 0.0 {
                                (*corner).min(w.min(*h) * 0.5)
                            } else {
                                0.0
                            };
                            scene.image_rounded(
                                *x,
                                *y,
                                *w,
                                *h,
                                radius,
                                asset,
                                alpha.clamp(0.0, 1.0),
                            );
                            drawn = true;
                        }
                    }
                    if !drawn {
                        if let Some(color) = media_fallback {
                            self.push_media_placeholder(
                                scene,
                                *x,
                                *y,
                                *w,
                                *h,
                                color,
                                alpha.clamp(0.0, 1.0),
                            );
                        }
                    }
                }
            }
            DrawItem::MorphImage {
                x,
                y,
                w,
                h,
                source,
                shape_from,
                shape_to,
                morph,
                alpha,
            } => {
                if *x < 0.0
                    || *y < 0.0
                    || !(*x).is_finite()
                    || !(*y).is_finite()
                    || !(*w).is_finite()
                    || !(*h).is_finite()
                    || *w <= 0.0
                    || *h <= 0.0
                    || !alpha.is_finite()
                    || *alpha <= 0.0
                    || !morph.is_finite()
                    || source.trim().is_empty()
                {
                    return;
                }
                if rect_onscreen(*x, *y, *w, *h, screen_w, screen_h) {
                    let mut drawn = false;
                    if let Some(asset) = self.media_art.resolve(source) {
                        let from = MaterialShape::from_id(shape_from);
                        let to = MaterialShape::from_id(shape_to);
                        if let (Some(from), Some(to)) = (from, to) {
                            if let Some(cover) = self.covers.resolve_morph(&asset, from, to, *morph)
                            {
                                scene.image(*x, *y, *w, *h, cover, alpha.clamp(0.0, 1.0));
                                drawn = true;
                            }
                        }
                    }
                    if !drawn {
                        if let Some(color) = media_fallback {
                            self.push_media_placeholder(
                                scene,
                                *x,
                                *y,
                                *w,
                                *h,
                                color,
                                alpha.clamp(0.0, 1.0),
                            );
                        }
                    }
                }
            }
            DrawItem::Polygon {
                points,
                fill,
                fallback,
            } => {
                let fill = sanitize_color(*fill);
                let emitted = fill[3] > 0.0
                    && polygon_onscreen(points, 0.0, screen_w, screen_h)
                    && push_polygon_shape(scene, points, fill);
                if !emitted {
                    if let Some(fallback) = fallback {
                        self.push_item(
                            scene,
                            fallback,
                            screen_w,
                            screen_h,
                            depth + 1,
                            mono_text,
                            media_fallback,
                        );
                    }
                }
            }
            DrawItem::Polyline {
                points,
                width,
                color,
                closed,
                fill,
                fallback,
            } => {
                let color = sanitize_color(*color);
                let fill = fill
                    .map(sanitize_color)
                    .filter(|fill| fill[3] > 0.0 && points.len() >= 3);
                let stroke_ok = color[3] > 0.0 && width.is_finite() && *width > 0.0;
                let has_fill = fill.is_some();
                let emitted = if points.len() >= 2
                    && (stroke_ok || has_fill)
                    && polyline_onscreen(
                        points,
                        if stroke_ok { *width } else { 0.0 },
                        screen_w,
                        screen_h,
                    ) {
                    push_polyline(
                        scene,
                        points,
                        if stroke_ok { *width } else { 0.0 },
                        color,
                        *closed,
                        fill,
                    )
                } else {
                    false
                };
                if !emitted {
                    if let Some(fallback) = fallback {
                        self.push_item(
                            scene,
                            fallback,
                            screen_w,
                            screen_h,
                            depth + 1,
                            mono_text,
                            media_fallback,
                        );
                    }
                }
            }
        }
    }
}

impl Default for WidgetAdapter {
    fn default() -> Self {
        Self::new()
    }
}

fn sanitize_color(color: [f32; 4]) -> [f32; 4] {
    let channel = |value: f32| {
        if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    ]
}

fn push_rect(
    scene: &mut Scene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radii: [f32; 4],
    fill: Rgba,
    border: Option<(f32, Rgba)>,
) {
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return;
    }
    let fill = sanitize_color(fill);
    let border = border.and_then(|(width, color)| {
        let color = sanitize_color(color);
        (width.is_finite() && width > 0.0 && color[3] > 0.0).then_some((width.max(0.0), color))
    });
    if fill[3] <= 0.0 && border.is_none() {
        return;
    }
    let limit = (w.min(h) * 0.5).max(0.0);
    let radii = radii.map(|r| {
        if r.is_finite() {
            r.clamp(0.0, limit)
        } else {
            0.0
        }
    });
    match border {
        None => {
            scene.round_rect_radii(x, y, w, h, radii, fill);
        }
        Some((width, color)) => {
            let uniform = radii.iter().all(|r| (*r - radii[0]).abs() <= 1e-4);
            if uniform {
                scene.outlined_round_rect(x, y, w, h, radii[0], width, fill, color);
            } else {
                scene.rects.push(RectItem {
                    x,
                    y,
                    w,
                    h,
                    radii,
                    fill,
                    border: Some((width, color)),
                    mask: RectMask::None,
                });
            }
        }
    }
}

fn normalized_polygon(points: &[(f32, f32)]) -> Option<(f32, f32, f32, f32, ShapeGeometry)> {
    if points.len() < 3 || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(x, y) in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    if !(w.is_finite() && h.is_finite()) || w <= 1e-5 || h <= 1e-5 {
        return None;
    }
    let mut cubics = Vec::with_capacity(points.len());
    let mut sum = [0.0f32; 2];
    for (index, &(x, y)) in points.iter().enumerate() {
        let a = ((x - min_x) / w, (y - min_y) / h);
        let (bx, by) = points[(index + 1) % points.len()];
        let b = ((bx - min_x) / w, (by - min_y) / h);
        sum[0] += a.0;
        sum[1] += a.1;
        if (a.0 - b.0).abs() > 1e-8 || (a.1 - b.1).abs() > 1e-8 {
            cubics.push(Cubic::straight_line(a.0, a.1, b.0, b.1));
        }
    }
    if cubics.is_empty() {
        return None;
    }
    let count = points.len() as f32;
    let center = [sum[0] / count, sum[1] / count];
    Some((min_x, min_y, w, h, ShapeGeometry::new(cubics, center)))
}

fn push_polygon_shape(scene: &mut Scene, points: &[(f32, f32)], fill: Rgba) -> bool {
    let fill = sanitize_color(fill);
    if fill[3] <= 0.0 {
        return false;
    }
    let Some((x, y, w, h, geometry)) = normalized_polygon(points) else {
        return false;
    };
    scene.shape_outline(x, y, w, h, Arc::new(geometry), fill);
    true
}

fn push_polyline(
    scene: &mut Scene,
    points: &[(f32, f32)],
    width: f32,
    color: Rgba,
    closed: bool,
    fill: Option<Rgba>,
) -> bool {
    let mut emitted = false;
    if let Some(fill) = fill {
        if points.len() >= 3 {
            emitted |= push_polygon_shape(scene, points, fill);
        }
    }
    if color[3] <= 0.0 || width <= 0.0 || points.len() < 2 {
        return emitted;
    }
    let segments = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    let half = width * 0.5;
    for index in 0..segments {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) {
            continue;
        }
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt();
        if !len.is_finite() || len <= 1e-4 {
            continue;
        }
        let nx = -dy / len * half;
        let ny = dx / len * half;
        let quad = [
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
        ];
        emitted |= push_polygon_shape(scene, &quad, color);
    }
    // Round joins and caps: a disc of half-width radius at every vertex
    // fills the wedge gaps between segment quads and rounds open ends
    // (Lucid strokes use round line caps/joins).
    for (index, p) in points.iter().enumerate() {
        let joint = closed || (index > 0 && index + 1 < points.len());
        let cap = !closed && (index == 0 || index + 1 == points.len());
        if (joint || cap) && p.0.is_finite() && p.1.is_finite() {
            scene.circle(p.0, p.1, half, color);
        }
    }
    emitted
}

fn screen_active(screen_w: f32, screen_h: f32) -> bool {
    screen_w.is_finite() && screen_h.is_finite() && screen_w > 0.0 && screen_h > 0.0
}

fn box_onscreen(x0: f32, y0: f32, x1: f32, y1: f32, screen_w: f32, screen_h: f32) -> bool {
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return false;
    }
    if !screen_active(screen_w, screen_h) {
        return true;
    }
    x1 > 0.0 && y1 > 0.0 && x0 < screen_w && y0 < screen_h
}

fn rect_onscreen(x: f32, y: f32, w: f32, h: f32, screen_w: f32, screen_h: f32) -> bool {
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return false;
    }
    box_onscreen(x, y, x + w, y + h, screen_w, screen_h)
}

fn list_onscreen(list: &WidgetDrawList, screen_w: f32, screen_h: f32) -> bool {
    let bounds = list.bounds;
    rect_onscreen(bounds.x, bounds.y, bounds.w, bounds.h, screen_w, screen_h)
}

fn text_onscreen(
    x: f32,
    y: f32,
    text: &str,
    size: f32,
    anchor: TextAnchor,
    max_width: Option<f32>,
    screen_w: f32,
    screen_h: f32,
) -> bool {
    let approx_w = max_width
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or_else(|| text.chars().count() as f32 * size * 0.65);
    let left = match anchor {
        TextAnchor::Start => x,
        TextAnchor::Center => x - approx_w * 0.5,
        TextAnchor::End => x - approx_w,
    };
    box_onscreen(
        left,
        y,
        left + approx_w,
        y + size * 1.32,
        screen_w,
        screen_h,
    )
}

fn points_bounds(points: &[(f32, f32)], expand: f32) -> Option<(f32, f32, f32, f32)> {
    if points.is_empty() || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(x, y) in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    Some((
        min_x - expand,
        min_y - expand,
        max_x + expand,
        max_y + expand,
    ))
}

fn polygon_onscreen(points: &[(f32, f32)], expand: f32, screen_w: f32, screen_h: f32) -> bool {
    let Some((x0, y0, x1, y1)) = points_bounds(points, expand) else {
        return false;
    };
    box_onscreen(x0, y0, x1, y1, screen_w, screen_h)
}

fn polygon_overlaps_any(points: &[(f32, f32)], rects: &[(f32, f32, f32, f32)]) -> bool {
    let Some((px0, py0, px1, py1)) = points_bounds(points, 0.0) else {
        return false;
    };
    rects
        .iter()
        .any(|&(x, y, w, h)| px1 > x && px0 < x + w && py1 > y && py0 < y + h)
}

fn polyline_onscreen(points: &[(f32, f32)], width: f32, screen_w: f32, screen_h: f32) -> bool {
    polygon_onscreen(points, width.max(0.0) * 0.5, screen_w, screen_h)
}

pub fn has_visible_draws(lists: &[WidgetDrawList]) -> bool {
    lists
        .iter()
        .any(|list| list.visible && !list.items.is_empty())
}

fn cache_base_home() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let home = PathBuf::from(home);
    if home.is_absolute() {
        Some(home.join(".cache"))
    } else {
        None
    }
}
// ---------------------------------------------------------------------------
// Media motion scheduling (track shape, play button morph, live progress)
// ---------------------------------------------------------------------------

fn cubic_bezier_ease(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x = if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bezier = |t: f32, a: f32, b: f32| {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * a + 3.0 * inv * t * t * b + t * t * t
    };
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if bezier(mid, x1, x2) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier((lo + hi) * 0.5, y1, y2)
}

/// Lucid `Theme.curveStandard = [0.2, 0, 0, 1, 1, 1]`.
fn curve_standard(x: f32) -> f32 {
    cubic_bezier_ease(x, 0.2, 0.0, 0.0, 1.0)
}

fn out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn spatial_duration_secs(look: &LookConfig, base_ms: f32, reduced: bool) -> f32 {
    if reduced {
        return 0.0;
    }
    let ms = look.ms(base_ms);
    if ms.is_finite() && ms > 0.0 {
        ms / 1000.0
    } else {
        0.0
    }
}

/// Owns Lucid's media widget continuity state: the track's shape morph, the
/// play button's circle/square morph, interpolated playback position with the
/// 320 ms seek jump, and the flowing progress-wave clock.
#[derive(Clone, Debug)]
pub struct MediaAnimator {
    initialized: bool,
    track_key: String,
    target_shape: MaterialShape,
    shown_shape: MaterialShape,
    shape_from: MaterialShape,
    shape_to: MaterialShape,
    shape_morph: f32,
    shape_elapsed: f32,
    shape_duration: f32,
    shape_active: bool,
    playing: bool,
    play_value: f32,
    play_from: f32,
    play_to: f32,
    play_elapsed: f32,
    play_duration: f32,
    play_active: bool,
    duration: f64,
    live_pos: f64,
    display_pos: f64,
    reported_pos: f64,
    jump_offset: f64,
    jump_elapsed: f32,
    jump_duration: f32,
    jump_active: bool,
    wave_time: f32,
    pending_snap: bool,
    progress_enabled: bool,
}

impl MediaAnimator {
    pub fn new() -> Self {
        Self {
            initialized: false,
            track_key: String::new(),
            target_shape: MaterialShape::Cookie9Sided,
            shown_shape: MaterialShape::Cookie9Sided,
            shape_from: MaterialShape::Cookie9Sided,
            shape_to: MaterialShape::Cookie9Sided,
            shape_morph: 0.0,
            shape_elapsed: 0.0,
            shape_duration: 0.0,
            shape_active: false,
            playing: false,
            play_value: 0.0,
            play_from: 0.0,
            play_to: 0.0,
            play_elapsed: 0.0,
            play_duration: 0.0,
            play_active: false,
            duration: 0.0,
            live_pos: 0.0,
            display_pos: 0.0,
            reported_pos: 0.0,
            jump_offset: 0.0,
            jump_elapsed: 0.0,
            jump_duration: 0.0,
            jump_active: false,
            wave_time: 0.0,
            pending_snap: false,
            progress_enabled: true,
        }
    }

    fn initialize(&mut self, media: Option<&MediaInfo>) {
        let key = media_track_key(media);
        let shape = media_track_shape_for(media);
        let playing = media.is_some_and(|media| media.playing);
        let duration = media
            .map(|media| media.duration_secs)
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(0.0);
        let position = media
            .map(|media| media.position_secs)
            .filter(|value| value.is_finite())
            .map(|value| value.max(0.0))
            .unwrap_or(0.0);
        self.initialized = true;
        self.track_key = key;
        self.target_shape = shape;
        self.shown_shape = shape;
        self.shape_from = shape;
        self.shape_to = shape;
        self.shape_morph = 0.0;
        self.shape_elapsed = 0.0;
        self.shape_duration = 0.0;
        self.shape_active = false;
        self.playing = playing;
        self.play_value = if playing { 1.0 } else { 0.0 };
        self.play_from = self.play_value;
        self.play_to = self.play_value;
        self.play_elapsed = 0.0;
        self.play_duration = 0.0;
        self.play_active = false;
        self.duration = duration;
        self.live_pos = position;
        self.display_pos = position;
        self.reported_pos = position;
        self.jump_offset = 0.0;
        self.jump_elapsed = 0.0;
        self.jump_duration = 0.0;
        self.jump_active = false;
        self.wave_time = 0.0;
        self.pending_snap = false;
    }

    fn refresh_display(&mut self) {
        if self.jump_active && self.jump_duration > 0.0 {
            let t = (self.jump_elapsed / self.jump_duration).clamp(0.0, 1.0);
            let eased = out_cubic(t);
            self.display_pos = self.live_pos + self.jump_offset * f64::from(1.0 - eased);
        } else {
            self.display_pos = self.live_pos;
        }
    }

    /// Advances by `dt` seconds against the latest status snapshot. Returns
    /// whether any painted motion value changed and the widget scene should be
    /// rebuilt.
    pub fn advance(
        &mut self,
        dt: f32,
        media: Option<&MediaInfo>,
        look: &LookConfig,
        reduced_motion: bool,
        progress_enabled: bool,
    ) -> bool {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if !self.initialized {
            self.initialize(media);
            self.progress_enabled = progress_enabled;
            return true;
        }
        self.progress_enabled = progress_enabled;
        let mut changed = false;

        // Continue motion already in flight across `dt`, up to the instant of
        // the new snapshot.
        if self.playing && progress_enabled && dt > 0.0 {
            let previous = self.live_pos;
            let mut next = previous + f64::from(dt);
            if self.duration > 0.0 {
                next = next.min(self.duration);
            } else {
                next = 0.0;
            }
            self.live_pos = next.max(0.0);
            self.wave_time += dt;
            if (self.live_pos - previous).abs() > f64::EPSILON || dt > 0.0 {
                changed = true;
            }
        }
        if self.shape_active && dt > 0.0 {
            self.shape_elapsed += dt;
            let t = if self.shape_duration > 0.0 {
                (self.shape_elapsed / self.shape_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if t >= 1.0 {
                self.shown_shape = self.shape_to;
                self.shape_from = self.shape_to;
                self.shape_morph = 0.0;
                self.shape_active = false;
            } else {
                self.shape_morph = curve_standard(t);
            }
            changed = true;
        }
        if self.play_active && dt > 0.0 {
            self.play_elapsed += dt;
            let t = if self.play_duration > 0.0 {
                (self.play_elapsed / self.play_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if t >= 1.0 {
                self.play_value = self.play_to;
                self.play_active = false;
            } else {
                self.play_value =
                    self.play_from + (self.play_to - self.play_from) * curve_standard(t);
            }
            changed = true;
        }
        if self.jump_active && dt > 0.0 {
            self.jump_elapsed += dt;
            if self.jump_duration > 0.0 && self.jump_elapsed >= self.jump_duration {
                self.jump_active = false;
                self.jump_elapsed = self.jump_duration;
                self.jump_offset = 0.0;
            }
            changed = true;
        }
        self.refresh_display();

        // Reconcile with the latest media snapshot.
        let key = media_track_key(media);
        let playing = media.is_some_and(|media| media.playing);
        let duration = media
            .map(|media| media.duration_secs)
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(0.0);
        let position = media
            .map(|media| media.position_secs)
            .filter(|value| value.is_finite())
            .map(|value| value.max(0.0))
            .unwrap_or(0.0);
        let track_changed = key != self.track_key;
        let playing_changed = playing != self.playing;
        let duration_changed = (duration - self.duration).abs() > 1e-9;
        let position_changed = (position - self.reported_pos).abs() > 1e-9;

        if track_changed {
            self.track_key = key;
            changed = true;
            let target = media_track_shape_for(media);
            if target != self.target_shape {
                self.target_shape = target;
                self.shape_from = self.shown_shape;
                self.shape_to = target;
                self.shape_elapsed = 0.0;
                let duration = spatial_duration_secs(look, 650.0, reduced_motion);
                if duration <= 0.0 || self.shape_from == target {
                    self.shown_shape = target;
                    self.shape_from = target;
                    self.shape_to = target;
                    self.shape_morph = 0.0;
                    self.shape_active = false;
                } else {
                    self.shape_morph = 0.0;
                    self.shape_duration = duration;
                    self.shape_active = true;
                }
                changed = true;
            }
            self.pending_snap = true;
        }
        if playing_changed {
            self.playing = playing;
            self.play_from = self.play_value;
            self.play_to = if playing { 1.0 } else { 0.0 };
            self.play_elapsed = 0.0;
            let duration = spatial_duration_secs(look, 500.0, reduced_motion);
            if duration <= 0.0 || (self.play_to - self.play_from).abs() < 1e-6 {
                self.play_value = self.play_to;
                self.play_active = false;
            } else {
                self.play_duration = duration;
                self.play_active = true;
            }
            changed = true;
        }
        if track_changed || position_changed {
            let reported = position;
            let delta = (reported - self.live_pos).abs();
            let snap = self.pending_snap || delta < 1.5;
            if snap {
                self.live_pos = reported;
                self.display_pos = reported;
                self.jump_offset = 0.0;
                self.jump_elapsed = 0.0;
                self.jump_duration = 0.0;
                self.jump_active = false;
            } else {
                self.jump_offset = self.display_pos - reported;
                self.live_pos = reported;
                self.jump_elapsed = 0.0;
                let duration = spatial_duration_secs(look, 320.0, reduced_motion);
                if duration <= 0.0 {
                    self.jump_offset = 0.0;
                    self.jump_duration = 0.0;
                    self.jump_active = false;
                } else {
                    self.jump_duration = duration;
                    self.jump_active = true;
                }
            }
            self.reported_pos = reported;
            self.duration = duration;
            if self.duration > 0.0 && self.live_pos > self.duration {
                self.live_pos = self.duration;
            }
            self.pending_snap = false;
            changed = true;
        } else if duration_changed {
            self.duration = duration;
            if self.duration > 0.0 && self.live_pos > self.duration {
                self.live_pos = self.duration;
            }
            changed = true;
        }
        self.refresh_display();
        changed
    }

    pub fn accept_seek(&mut self, seconds: f64) {
        self.reported_pos = seconds;
        self.live_pos = seconds;
        self.display_pos = seconds;
        self.jump_active = false;
        self.pending_snap = true;
    }

    /// True while the widget layer needs a foreground frame loop for media.
    pub fn is_animating(&self) -> bool {
        self.shape_active
            || self.play_active
            || self.jump_active
            || (self.playing && self.progress_enabled)
    }

    /// Current frame snapshot handed to the widget painter.
    pub fn paint_animation(&self) -> Option<MediaAnimation> {
        if !self.initialized {
            return None;
        }
        Some(MediaAnimation {
            live_position_secs: self.display_pos,
            shape_from: self.shape_from,
            shape_to: self.shape_to,
            shape_morph: self.shape_morph,
            play_morph: self.play_value,
            wave_time_secs: self.wave_time,
        })
    }
}

impl Default for MediaAnimator {
    fn default() -> Self {
        Self::new()
    }
}
