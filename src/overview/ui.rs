// SPDX-License-Identifier: LicenseRef-Unknown
//! Overview scene construction helpers and their tests.

use super::*;
use crate::render::icon_vcenter;

#[derive(Clone, Copy, Debug, Default)]
pub struct OverviewSnapshots<'a> {
    pub workspaces: Option<&'a HashMap<u32, Arc<IconAsset>>>,
    pub windows: Option<&'a HashMap<u64, Arc<IconAsset>>>,
}

#[derive(Clone, Debug)]
pub struct OverviewUi {
    pub scene: Scene,
    /// When morphing (`reveal < 0.999`), the card content clipped cleanly to
    /// the morphing pill shape, composited as a layer above `scene`.
    pub clipped_content: Option<Scene>,
    /// Drag ghost drawn above `clipped_content` so it never clips.
    pub ghost: Option<Scene>,
    pub layout: OverviewLayout,
    pub frame: OverviewFrame,
    pub blur_radius: f32,
    /// Card region (screen coordinates) for backdrop blur.
    pub blur_region: Rect,
}

impl OverviewUi {
    pub fn hit_test(&self, x: f32, y: f32) -> OverviewHit {
        self.layout.hit_test(x, y)
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        f32::from(rgb[0]) / 255.0,
        f32::from(rgb[1]) / 255.0,
        f32::from(rgb[2]) / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, color[3] * alpha.clamp(0.0, 1.0))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".into();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn scaled_rect(rect: Rect, origin: (f32, f32), scale: f32) -> Rect {
    Rect {
        x: origin.0 + (rect.x - origin.0) * scale,
        y: origin.1 + (rect.y - origin.1) * scale,
        w: rect.w * scale,
        h: rect.h * scale,
    }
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

/// Paints the overview overlay with entrance/exit frames, backdrop scrim,
/// workspace tiles, clamped window previews, drag ghost and hit targets.
pub fn build_overview_ui(
    state: &OverviewState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
) -> OverviewUi {
    build_overview_ui_with_snapshots(
        state,
        theme,
        look,
        width,
        height,
        now_ms,
        OverviewSnapshots::default(),
    )
}

/// Paints the overview overlay using pre-composited workspace thumbnails and
/// framed per-window captures supplied by `kit_window_export_v1`.
pub fn build_overview_ui_with_snapshots(
    state: &OverviewState,
    theme: &ThemePalette,
    look: &LookConfig,
    width: f32,
    height: f32,
    now_ms: u64,
    snapshots: OverviewSnapshots<'_>,
) -> OverviewUi {
    let layout = overview_layout(state, look, width, height, now_ms);
    let frame = layout.frame;
    let width = layout.screen_w;
    let height = layout.screen_h;
    let reveal = frame.reveal.clamp(0.0, 1.0);
    let mut scene = Scene::new([0.0; 4]);
    let theme = *theme;

    scene.vignette(
        0.0,
        0.0,
        width,
        height,
        color_alpha(rgba(theme.scrim, 1.0), frame.scrim_alpha),
        0.80,
    );
    if reveal <= 0.001 {
        return OverviewUi {
            scene,
            clipped_content: None,
            ghost: None,
            layout: layout.clone(),
            frame,
            blur_radius: 0.0,
            blur_region: layout.card,
        };
    }

    let settled_radius = look.rad(28.0);
    let morph_t = frame.morph;
    let (card, card_radius) = if let Some(anchor) = state.anchor {
        let anchor_radius = (anchor.h * 0.5).max(8.0);
        let morphed = lerp_rect(anchor, layout.card, morph_t);
        let r = lerp(anchor_radius, settled_radius, morph_t.clamp(0.0, 1.0));
        (morphed, r.min(morphed.w.min(morphed.h) * 0.5))
    } else {
        let scaled = scaled_rect(
            Rect {
                x: layout.card.x,
                y: layout.card.y + frame.y_offset,
                w: layout.card.w,
                h: layout.card.h,
            },
            (layout.card.cx(), layout.card.cy()),
            frame.card_scale,
        );
        (scaled, settled_radius)
    };
    let card_alpha = frame.card_alpha.clamp(0.0, 1.0);
    // Keep the card translucent enough for compositor blur to shine through,
    // with a brief primary-tinted rim while morphing out of the bar pill.
    let glass = look.glass_alpha.clamp(0.42, 0.90);
    let morph_glow = if state.anchor.is_some() && reveal < 0.99 {
        (1.0 - reveal).clamp(0.0, 1.0) * (reveal / 0.14).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let card_fill = color_alpha(
        rgba(theme.surface_container, 1.0),
        (glass + 0.18 * morph_glow).clamp(0.0, 0.96) * card_alpha,
    );
    let base_border = color_alpha(rgba(theme.outline_variant, 1.0), 0.50 * card_alpha);
    let card_border = if morph_glow > 0.01 {
        let p = rgba(theme.primary, 1.0);
        let t = (morph_glow * 0.85).clamp(0.0, 1.0);
        [
            lerp(base_border[0], p[0], t),
            lerp(base_border[1], p[1], t),
            lerp(base_border[2], p[2], t),
            lerp(base_border[3], 0.92 * card_alpha, t),
        ]
    } else {
        base_border
    };
    let border_w = 1.0 + 1.0 * morph_glow;
    scene.outlined_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        card_radius,
        border_w,
        card_fill,
        card_border,
    );

    let content_alpha = frame.content_alpha.clamp(0.0, 1.0);
    let mut content = Scene::new([0.0; 4]);

    // Header bar: title + hovered window / summary + Esc hint.
    if content_alpha > 0.005 {
        let head = layout.header;
        let title_size = look.fs(13.5).max(11.0);
        content.text(
            head.x + look.dp(2.0),
            text_vcenter(head.cy(), title_size),
            "Workspaces".to_owned(),
            title_size,
            700,
            color_alpha(rgba(theme.on_surface, 1.0), 0.95 * content_alpha),
            FontFamily::Display,
        );
        let hint_text = "Esc";
        let hint_size = look.fs(10.0).max(8.5);
        let hint_w = look.dp(34.0).max(28.0);
        let hint_h = look.dp(20.0).max(16.0);
        let hint_x = head.right() - hint_w;
        let hint_y = head.cy() - hint_h * 0.5;
        content.outlined_round_rect(
            hint_x,
            hint_y,
            hint_w,
            hint_h,
            hint_h * 0.5,
            1.0,
            color_alpha(
                rgba(theme.surface_container_highest, 1.0),
                0.65 * content_alpha,
            ),
            color_alpha(rgba(theme.outline_variant, 1.0), 0.45 * content_alpha),
        );
        content.text_anchored(
            hint_x + hint_w * 0.5,
            text_vcenter(head.cy(), hint_size),
            hint_text.to_owned(),
            hint_size,
            600,
            color_alpha(rgba(theme.on_surface_variant, 1.0), 0.9 * content_alpha),
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let status = if let Some(win_id) = state.hovered_window {
            state
                .effective_windows()
                .into_iter()
                .find(|w| w.id == win_id)
                .map(|w| {
                    if !w.title.trim().is_empty() {
                        w.title
                    } else {
                        w.app_id
                    }
                })
                .unwrap_or_default()
        } else {
            let count = state.model.windows.len();
            if count == 0 {
                "No open windows".to_owned()
            } else if count == 1 {
                "1 window".to_owned()
            } else {
                format!("{count} windows")
            }
        };
        if !status.is_empty() {
            let status_size = look.fs(11.0).max(9.5);
            let max_w = (head.w - hint_w - look.dp(120.0)).max(40.0);
            let max_chars = (max_w / (status_size * 0.56)).floor().max(4.0) as usize;
            content.text_anchored(
                hint_x - look.dp(10.0),
                text_vcenter(head.cy(), status_size),
                truncate_chars(&status, max_chars),
                status_size,
                500,
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.85 * content_alpha),
                FontFamily::Sans,
                TextAnchor::End,
            );
        }
    }

    // Group headings (multi-display only).
    if state.model.multi_display && content_alpha > 0.005 {
        let head_size = look.fs(12.0).max(9.0);
        for group in &layout.groups {
            if group.label.is_empty() {
                continue;
            }
            content.text(
                group.heading.x,
                text_vcenter(group.heading.cy(), head_size),
                group.label.clone(),
                head_size,
                550,
                color_alpha(rgba(theme.on_surface_variant, 1.0), content_alpha),
                FontFamily::Sans,
            );
        }
    }

    let label_size = look.fs(11.5).max(9.0).min(layout.label_height.max(9.0));
    let dragged_id = state.dragged_window();
    for tile in &layout.tiles {
        let alpha = (tile.enter * content_alpha).clamp(0.0, 1.0);
        if alpha <= 0.001 {
            continue;
        }
        let mut tile_scene = Scene::new([0.0; 4]);
        let preview = tile.preview;
        let radius = if tile.active || tile.selected {
            look.rad(16.0)
        } else {
            look.rad(13.0)
        };
        let fill = if tile.plus {
            color_alpha(rgba(theme.surface_container_low, 1.0), 0.62 * alpha)
        } else if tile.active || tile.selected {
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.78 * alpha)
        } else if tile.hovered {
            color_alpha(rgba(theme.surface_container_high, 1.0), 0.80 * alpha)
        } else {
            color_alpha(rgba(theme.surface_container_low, 1.0), 0.70 * alpha)
        };
        let selected_border = if tile.drop_target || tile.swap_target_any() {
            color_alpha(rgba(theme.primary, 1.0), alpha)
        } else if tile.selected {
            color_alpha(rgba(theme.primary, 1.0), 0.92 * alpha)
        } else if tile.hovered {
            color_alpha(rgba(theme.primary, 1.0), 0.62 * alpha)
        } else if tile.active {
            color_alpha(rgba(theme.primary, 1.0), 0.75 * alpha)
        } else {
            color_alpha(rgba(theme.outline_variant, 1.0), 0.36 * alpha)
        };
        let border_width = if tile.drop_target {
            2.5
        } else if tile.selected || tile.active {
            2.0
        } else if tile.hovered {
            1.5
        } else {
            1.0
        };
        tile_scene.outlined_round_rect(
            preview.x,
            preview.y,
            preview.w,
            preview.h,
            radius,
            border_width,
            fill,
            selected_border,
        );

        let has_drag_in_tile = dragged_id.is_some_and(|id| tile.windows.iter().any(|w| w.id == id));
        let ws_composite = tile
            .workspace
            .filter(|_| !has_drag_in_tile)
            .and_then(|ws| snapshots.workspaces.and_then(|m| m.get(&ws)));

        if tile.plus {
            let plus_size = (preview.h * 0.34).clamp(14.0, look.dp(34.0));
            tile_scene.text_anchored(
                preview.cx(),
                icon_vcenter(preview.cy(), plus_size),
                "add",
                plus_size,
                400,
                color_alpha(rgba(theme.on_surface_variant, 1.0), alpha),
                FontFamily::Icons,
                TextAnchor::Center,
            );
        } else if tile.windows.is_empty() {
            // Empty workspace: bold rounded Display numeral watermark.
            let ghost_size = (preview.h * 0.44).clamp(18.0, look.dp(54.0));
            tile_scene.text_rond(100.0);
            tile_scene.text_anchored(
                preview.cx(),
                text_vcenter(preview.cy(), ghost_size),
                tile.label.clone(),
                ghost_size,
                900,
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.24 * alpha),
                FontFamily::Display,
                TextAnchor::Center,
            );
            tile_scene.text_rond(0.0);
        } else if let Some(composite) = ws_composite {
            // Pre-composited static workspace snapshot with real decor, z-order
            // and exact screen alignment.
            let inset = 1.5;
            tile_scene.image_rounded(
                preview.x + inset,
                preview.y + inset,
                (preview.w - inset * 2.0).max(1.0),
                (preview.h - inset * 2.0).max(1.0),
                (radius - inset).max(2.0),
                Arc::clone(composite),
                alpha,
            );
            // Subtle hover/swap outline overlay over the active target window.
            for window in &tile.windows {
                if !window.hovered && !window.swap_target {
                    continue;
                }
                let rect = clamp_to(window.rect, preview, look.dp(3.0).max(1.0));
                if rect.w <= 1.0 || rect.h <= 1.0 {
                    continue;
                }
                let w_radius = look.dp(5.0).max(2.0).min(rect.w.min(rect.h) * 0.3);
                tile_scene.outlined_round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    w_radius,
                    if window.swap_target { 2.0 } else { 1.5 },
                    color_alpha(
                        rgba(
                            if window.swap_target {
                                theme.primary_container
                            } else {
                                theme.primary
                            },
                            1.0,
                        ),
                        if window.swap_target { 0.28 } else { 0.14 } * alpha,
                    ),
                    color_alpha(rgba(theme.primary, 1.0), 0.92 * alpha),
                );
            }
        } else {
            // Individual framed window captures (or sleek fallback cards when
            // a window hasn't been captured yet).
            let mut any_visible = false;
            for window in &tile.windows {
                let rect = clamp_to(window.rect, preview, look.dp(3.0).max(1.0));
                if rect.w <= 4.0 || rect.h <= 4.0 {
                    continue;
                }
                any_visible = true;
                let window_alpha = if window.dragged { 0.28 * alpha } else { alpha };
                let captured = snapshots.windows.and_then(|m| m.get(&window.id));
                if let Some(asset) = captured {
                    let w_radius = look.dp(4.0).max(2.0).min(rect.w.min(rect.h) * 0.25);
                    tile_scene.image_rounded(
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        w_radius,
                        Arc::clone(asset),
                        window_alpha,
                    );
                    if window.swap_target || window.hovered {
                        tile_scene.outlined_round_rect(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            w_radius,
                            if window.swap_target { 2.0 } else { 1.5 },
                            color_alpha(
                                rgba(theme.primary, 1.0),
                                if window.swap_target { 0.22 } else { 0.12 } * window_alpha,
                            ),
                            color_alpha(rgba(theme.primary, 1.0), 0.92 * window_alpha),
                        );
                    }
                    continue;
                }
                let window_fill = if window.swap_target {
                    color_alpha(rgba(theme.primary_container, 1.0), 0.92 * window_alpha)
                } else if window.hovered {
                    color_alpha(rgba(theme.surface_bright, 1.0), 0.98 * window_alpha)
                } else {
                    color_alpha(
                        rgba(theme.surface_container_highest, 1.0),
                        0.92 * window_alpha,
                    )
                };
                let window_border = if window.swap_target || window.hovered {
                    color_alpha(rgba(theme.primary, 1.0), window_alpha)
                } else {
                    color_alpha(rgba(theme.outline, 1.0), 0.48 * window_alpha)
                };
                let w_radius = look.dp(5.0).max(2.0).min(rect.w.min(rect.h) * 0.3);
                let w_border = if window.swap_target { 2.0 } else { 1.0 };
                tile_scene.outlined_round_rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    w_radius,
                    w_border,
                    window_fill,
                    window_border,
                );
                let title_size = look.dp(8.5).max(7.0);
                if rect.h >= line_height(title_size) + look.dp(8.0) && rect.w >= look.dp(28.0) {
                    let max_chars = ((rect.w - look.dp(10.0)) / (title_size * 0.56)).floor();
                    if max_chars >= 2.0 {
                        let label = if !window.app_id.trim().is_empty() {
                            &window.app_id
                        } else {
                            &window.title
                        };
                        tile_scene.text_anchored(
                            rect.cx(),
                            text_vcenter(rect.cy(), title_size),
                            truncate_chars(label, max_chars as usize),
                            title_size,
                            550,
                            color_alpha(rgba(theme.on_surface, 1.0), 0.85 * window_alpha),
                            FontFamily::Sans,
                            TextAnchor::Center,
                        );
                    }
                }
            }
            if !any_visible {
                let ghost_size = (preview.h * 0.44).clamp(18.0, look.dp(54.0));
                tile_scene.text_rond(100.0);
                tile_scene.text_anchored(
                    preview.cx(),
                    text_vcenter(preview.cy(), ghost_size),
                    tile.label.clone(),
                    ghost_size,
                    900,
                    color_alpha(rgba(theme.on_surface_variant, 1.0), 0.24 * alpha),
                    FontFamily::Display,
                    TextAnchor::Center,
                );
                tile_scene.text_rond(0.0);
            }
        }

        // Tile label under the preview: active workspace gets a primary pill.
        let label = if tile.plus {
            "New workspace".to_owned()
        } else if state.model.multi_display {
            format!("Workspace {}", tile.workspace.unwrap_or(0))
        } else {
            tile.label.clone()
        };
        let max_chars = ((tile.label_rect.w - look.dp(6.0)) / (label_size * 0.55))
            .floor()
            .max(1.0) as usize;
        let label = truncate_chars(&label, max_chars);
        if tile.active && !tile.plus {
            let pill_w = (label.chars().count() as f32 * label_size * 0.65 + look.dp(12.0))
                .max(tile.label_rect.h + look.dp(6.0))
                .min(tile.label_rect.w);
            let pill_h = tile.label_rect.h.max(look.dp(14.0));
            tile_scene.round_rect(
                tile.label_rect.cx() - pill_w * 0.5,
                tile.label_rect.cy() - pill_h * 0.5,
                pill_w,
                pill_h,
                pill_h * 0.5,
                color_alpha(rgba(theme.primary, 1.0), alpha),
            );
            tile_scene.text_rond(100.0);
            tile_scene.text_anchored(
                tile.label_rect.cx(),
                text_vcenter(tile.label_rect.cy(), label_size),
                label,
                label_size,
                750,
                color_alpha(rgba(theme.on_primary, 1.0), alpha),
                FontFamily::Display,
                TextAnchor::Center,
            );
            tile_scene.text_rond(0.0);
        } else {
            let label_color = if tile.selected {
                color_alpha(rgba(theme.primary, 1.0), alpha)
            } else {
                color_alpha(rgba(theme.on_surface_variant, 1.0), 0.9 * alpha)
            };
            tile_scene.text_rond(100.0);
            tile_scene.text_anchored(
                tile.label_rect.cx(),
                text_vcenter(tile.label_rect.cy(), label_size),
                label,
                label_size,
                if tile.selected { 700 } else { 550 },
                label_color,
                FontFamily::Display,
                TextAnchor::Center,
            );
            tile_scene.text_rond(0.0);
        }
        // Subtle occupied dot to the right of the label for non-empty tiles.
        if !tile.windows.is_empty() && !tile.plus && !state.model.multi_display {
            let dot_r = look.dp(2.5).max(2.0);
            tile_scene.round_rect(
                tile.preview.right() - dot_r * 2.0 - look.dp(4.0),
                tile.label_rect.cy() - dot_r,
                dot_r * 2.0,
                dot_r * 2.0,
                dot_r,
                color_alpha(
                    rgba(
                        if tile.active {
                            theme.primary
                        } else {
                            theme.on_surface_variant
                        },
                        1.0,
                    ),
                    0.7 * alpha,
                ),
            );
        }
        let grow = state.tile_growth(tile.index);
        let scale = 1.0 + grow * (look.dp(10.0) / preview.w.max(1.0)).min(0.065);
        content.append_scaled_transformed(
            &tile_scene,
            (preview.cx(), preview.cy()),
            scale,
            (0.0, 0.0),
            1.0,
        );
    }

    // Clip card content to the morphing rounded pill while opening/closing so
    // tiles never spill past the rounded corners. At rest (`reveal >= 0.999`)
    // merge directly into `scene` for a single pass.
    let clipped_content = if reveal < 0.999 {
        let clip = BlurClip {
            rect: [card.x, card.y, card.w, card.h],
            radius: card_radius,
            feather: 0.0,
        };
        Some(content.clipped_rounded(0.0, clip))
    } else {
        scene.append_transformed(&content, (0.0, 0.0), 1.0);
        None
    };

    // Dragged window ghost under the pointer (uses captured window asset when
    // available for a tactile, real-window drag feel).
    let mut ghost_scene = Scene::new([0.0; 4]);
    let mut has_ghost = false;
    if let (Some(window_id), Some((px, py))) = (state.dragged_window(), state.drag_pointer()) {
        if let Some(window) = state.effective_windows().iter().find(|w| w.id == window_id) {
            has_ghost = true;
            let base = layout
                .tiles
                .first()
                .map(|t| t.preview)
                .unwrap_or(layout.card);
            let ghost_w = (base.w * 0.42)
                .clamp(look.dp(100.0), look.dp(240.0))
                .min(base.w.max(1.0));
            let ghost_h = (ghost_w / window.w.max(1.0) * window.h.max(1.0))
                .clamp(look.dp(56.0), base.h.max(look.dp(56.0)))
                .min(base.h.max(56.0));
            let ghost = Rect {
                x: px - ghost_w * 0.5,
                y: py - ghost_h * 0.5,
                w: ghost_w,
                h: ghost_h,
            };
            let (target_tile, swap) = state.drag_target().unwrap_or((None, None));
            let border = if swap.is_some() || target_tile.is_some() {
                rgba(theme.primary, 1.0)
            } else {
                rgba(theme.outline, 1.0)
            };
            if let Some(asset) = snapshots.windows.and_then(|m| m.get(&window_id)) {
                ghost_scene.image_rounded(
                    ghost.x,
                    ghost.y,
                    ghost.w,
                    ghost.h,
                    look.dp(8.0),
                    Arc::clone(asset),
                    0.96,
                );
                ghost_scene.outlined_round_rect(
                    ghost.x,
                    ghost.y,
                    ghost.w,
                    ghost.h,
                    look.dp(8.0),
                    2.0,
                    [0.0; 4],
                    border,
                );
            } else {
                ghost_scene.outlined_round_rect(
                    ghost.x,
                    ghost.y,
                    ghost.w,
                    ghost.h,
                    look.dp(10.0),
                    2.0,
                    color_alpha(rgba(theme.surface_container_highest, 1.0), 0.94),
                    border,
                );
                let glyph = look.dp(18.0);
                ghost_scene.text_anchored(
                    ghost.x + look.dp(10.0) + glyph * 0.5,
                    icon_vcenter(ghost.cy(), glyph),
                    "select_window",
                    glyph,
                    400,
                    rgba(theme.on_surface, 1.0),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                let size = look.fs(10.0).max(8.0);
                let max_chars = ((ghost.w - glyph - look.dp(24.0)) / (size * 0.55))
                    .floor()
                    .max(1.0) as usize;
                ghost_scene.text(
                    ghost.x + look.dp(18.0) + glyph,
                    text_vcenter(ghost.cy(), size),
                    truncate_chars(&window.title, max_chars),
                    size,
                    550,
                    rgba(theme.on_surface, 1.0),
                    FontFamily::Sans,
                );
            }
        }
    }

    let ghost = if clipped_content.is_some() && has_ghost {
        Some(ghost_scene)
    } else {
        if has_ghost {
            scene.append_transformed(&ghost_scene, (0.0, 0.0), 1.0);
        }
        None
    };

    let blur_radius = frame.blur_radius;
    OverviewUi {
        scene,
        clipped_content,
        ghost,
        layout,
        frame,
        blur_radius,
        blur_region: card,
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
        // Partially offscreen window is clamped to monitor bounds: x=-500..300 -> 0..300.
        assert_eq!(ws1[0].clamped, [0.0, 0.0, 300.0, 200.0]);
        assert_eq!(ws1[0].norm[0], 0.0);
        assert!((ws1[0].norm[2] - 300.0 / 1920.0).abs() < 1e-6);
        // Huge window fills the monitor.
        assert_eq!(ws1[1].clamped, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(ws1[1].norm, [0.0, 0.0, 1.0, 1.0]);
        // Invalid/NaN windows are skipped (zero size / fallback w>0 for NaN x but y)
        let ws2 = &model.tiles[1].windows;
        assert!(ws2.iter().all(|w| w.id != 3));
        // A window fully outside produces no preview.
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
        // Window 4 on workspace 3 appears under the right panel tile.
        let ws3 = split.tile_for_workspace(3).unwrap();
        assert_eq!(ws3.windows.len(), 1);
        assert_eq!(ws3.windows[0].id, 4);

        let shared =
            OverviewModel::from_windows(&windows, &monitors, 1, 4).with_workspaces_split(false);
        assert!(!shared.workspaces_split);
        assert_eq!(shared.groups.len(), 2);
        assert!(shared.groups.iter().all(|g| g.plus.is_some()));
        // Shared mode shows existing workspaces (listed on a display, holding
        // a window, or active) plus one "+" tile per display.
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
        assert!(layout.tile_w > 24.0 && layout.preview_h > 16.0);
        // No overlapping tiles.
        for (i, a) in layout.tiles.iter().enumerate() {
            for b in layout.tiles.iter().skip(i + 1) {
                let overlap = a.tile.x < b.tile.right()
                    && b.tile.x < a.tile.right()
                    && a.tile.y < b.tile.bottom()
                    && b.tile.y < a.tile.bottom();
                assert!(!overlap, "tiles {i} and {} overlap", b.index);
            }
        }
        // Window previews stay inside their tile preview.
        for tile in &layout.tiles {
            for window in &tile.windows {
                assert!(window.rect.x >= tile.preview.x - 0.01);
                assert!(window.rect.y >= tile.preview.y - 0.01);
                assert!(window.rect.right() <= tile.preview.right() + 0.01);
                assert!(window.rect.bottom() <= tile.preview.bottom() + 0.01);
            }
        }
        // Hit testing.
        let ws2 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(2))
            .unwrap();
        assert_eq!(
            layout.hit_test(ws2.label_rect.cx(), ws2.label_rect.cy()),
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
        // Active workspace 1 is selected initially.
        assert_eq!(
            state.model.tiles[state.selected.unwrap()].workspace,
            Some(1)
        );
        let start = state.selected.unwrap();
        state.move_selection(1, 0, &layout);
        assert_ne!(state.selected, Some(start));
        state.move_selection(-1, 0, &layout);
        assert_eq!(state.selected, Some(start));
        // Wrap around backwards.
        state.move_selection(-1, 0, &layout);
        assert_eq!(state.selected, layout.visual_order.last().copied());
        // Vertical navigation reaches another row when the grid wraps.
        let mut wide_windows = windows.clone();
        wide_windows.truncate(3);
        let model = model_from_windows(&wide_windows, &[monitor()], 1, 6);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1600.0, 900.0, 500);
        state.select(0);
        state.move_selection(0, 1, &layout);
        // Either moved to a tile on the next row or stayed on the same row if single row.
        assert!(state.selected.is_some());
        // Activating a workspace emits FocusWorkspace and closes.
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
        // Small movement below threshold does nothing.
        assert_eq!(
            state.pointer_move(start.0 + 1.0, start.1, &layout, 110),
            DragOutcome::None
        );
        // Move over workspace 3 tile (other monitor, empty area).
        let target = (ws3_tile.preview.x + 8.0, ws3_tile.preview.y + 8.0);
        match state.pointer_move(target.0, target.1, &layout, 120) {
            DragOutcome::Dragging {
                window: id,
                target_tile,
                swap_window,
            } => {
                assert_eq!(id, window.id);
                assert_eq!(target_tile, Some(ws3_tile.index));
                assert_eq!(swap_window, None);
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
        // Effective windows and layout reflect the optimistic move.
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
    fn drag_swap_windows_and_release_cancellation() {
        let look = look();
        let windows = sample_windows();
        let model = model_from_windows(&windows, &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let layout = overview_layout(&state, &look, 1920.0, 1080.0, 500);
        let ws1 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let ws2 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(2))
            .unwrap();
        let win1 = &ws1.windows[0];
        let win2 = &ws2.windows[0];
        // Press and drag win1 onto win2's thumbnail -> swap.
        let a = (win1.rect.cx(), win1.rect.cy());
        let b = (win2.rect.cx(), win2.rect.cy());
        state.pointer_press(a.0, a.1, &layout, 10);
        match state.pointer_move(b.0, b.1, &layout, 20) {
            DragOutcome::Dragging {
                swap_window,
                target_tile,
                ..
            } => {
                assert_eq!(swap_window, Some(win2.id));
                assert_eq!(target_tile, Some(ws2.index));
            }
            other => panic!("expected dragging swap, got {other:?}"),
        }
        let outcome = state.pointer_release(b.0, b.1, &layout, 30);
        assert_eq!(
            outcome,
            DragOutcome::Swapped {
                a: win1.id,
                b: win2.id
            }
        );
        assert_eq!(state.pending_swaps.len(), 2);
        let effective = state.effective_windows();
        let moved1 = effective.iter().find(|w| w.id == win1.id).unwrap();
        let moved2 = effective.iter().find(|w| w.id == win2.id).unwrap();
        let orig1 = state
            .model
            .windows
            .iter()
            .find(|w| w.id == win1.id)
            .unwrap();
        let orig2 = state
            .model
            .windows
            .iter()
            .find(|w| w.id == win2.id)
            .unwrap();
        assert_eq!(
            [moved1.x, moved1.y, moved1.w, moved1.h],
            [orig2.x, orig2.y, orig2.w, orig2.h]
        );
        assert_eq!(
            [moved2.x, moved2.y, moved2.w, moved2.h],
            [orig1.x, orig1.y, orig1.w, orig1.h]
        );

        // Drag to same tile -> cancels with no outcome.
        let layout2 = overview_layout(&state, &look, 1920.0, 1080.0, 40);
        let ws1b = layout2
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let w = &ws1b.windows[0];
        state.pointer_press(w.rect.cx(), w.rect.cy(), &layout2, 50);
        state.pointer_move(w.rect.cx() + 20.0, w.rect.cy() + 20.0, &layout2, 60);
        assert_eq!(
            state.pointer_release(w.rect.cx() + 20.0, w.rect.cy() + 20.0, &layout2, 70),
            DragOutcome::None
        );
        // Click without drag reports Clicked.
        state.pointer_press(w.rect.cx(), w.rect.cy(), &layout2, 80);
        assert_eq!(
            state.pointer_release(w.rect.cx(), w.rect.cy(), &layout2, 90),
            DragOutcome::Clicked { window: w.id }
        );
        // Pending entries prune after timeout.
        assert!(state.prune_pending(10_000));
        assert!(state.pending_swaps.is_empty());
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
        let plus_rect = layout.tiles[plus_idx].preview;
        let ws1 = layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let win = &ws1.windows[0];
        state.pointer_press(win.rect.cx(), win.rect.cy(), &layout, 10);
        let target = (plus_rect.cx(), plus_rect.cy());
        state.pointer_move(target.0, target.1, &layout, 20);
        // New workspace id is the lowest unused (3 here since 1 and 2 exist).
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
        // Once the base model catches up, prune drops the pending move.
        if let Some(w) = state.model.windows.iter_mut().find(|w| w.id == 1) {
            w.workspace = 3;
        }
        assert!(state.prune_pending(40));
        assert!(state.pending_moves.is_empty());
        // Activation of plus tile emits NewWorkspace.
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
    fn entrance_exit_frames_stagger_and_scene() {
        let look = look();
        let theme = ThemePalette::default();
        let model = model_from_windows(&sample_windows(), &[monitor()], 1, 3);
        let mut state = OverviewState::new(model);
        assert_eq!(state.reveal_at(0, &look), 0.0);
        state.open_at(1_000);
        let f0 = state.frame(1_000, &look);
        assert_eq!(f0.reveal, 0.0);
        assert_eq!(f0.scrim_alpha, 0.0);
        assert!(f0.blur_radius == 0.0);
        let f_mid = state.frame(1_200, &look);
        assert!(f_mid.reveal > 0.0 && f_mid.reveal < 1.0);
        assert!(f_mid.blur_radius > 0.0);
        assert!(f_mid.card_scale < 1.0);
        let f_end = state.frame(1_700, &look);
        assert_eq!(f_end.reveal, 1.0);
        assert_eq!(f_end.scrim_alpha, state.frame(2000, &look).scrim_alpha);
        // Stagger: later visual ranks arrive later.
        let early = state.stagger(0.3, 0, 3);
        let late = state.stagger(0.3, 2, 3);
        assert!(early >= late);
        assert_eq!(state.stagger(1.0, 2, 3), 1.0);
        assert_eq!(state.stagger(0.0, 0, 3), 0.0);

        // Scene at full reveal has tiles, previews and hit targets.
        let ui = build_overview_ui(&state, &theme, &look, 1920.0, 1080.0, 2_000);
        assert!(!ui.scene.rects.is_empty());
        assert!(!ui.scene.texts.is_empty());
        assert!(ui.blur_radius > 0.0);
        let win = &ui.layout.tiles[1].windows[0];
        assert_eq!(
            ui.hit_test(win.rect.cx(), win.rect.cy()),
            OverviewHit::Window {
                tile: 1,
                window: win.id
            }
        );
        // Exit animation frame.
        state.close(2_100);
        assert!(!state.open);
        assert!(state.is_visible(2_150, &look));
        let exit = state.frame(2_150, &look);
        assert!(exit.reveal > 0.0 && exit.reveal < 1.0);
        assert!(state.reveal_at(2_500, &look) == 0.0);
    }

    #[test]
    fn multi_display_scene_and_group_headings() {
        let look = look();
        let theme = ThemePalette::default();
        let monitors = vec![
            OverviewMonitor::new("DP-1", "Left Panel", 1920.0, 1080.0)
                .with_workspaces([1, 2])
                .focused(true),
            OverviewMonitor::new("DP-2", "Right Panel", 1920.0, 1080.0).with_workspaces([3, 4]),
        ];
        let mut windows = sample_windows();
        windows.push(
            OverviewWindow::new(4, "Notes", "notes", 3, "DP-2").with_rect(0.0, 0.0, 800.0, 600.0),
        );
        let model = OverviewModel::from_windows(&windows, &monitors, 1, 4);
        let mut state = OverviewState::new(model);
        state.open_at(0);
        let ui = build_overview_ui(&state, &theme, &look, 1920.0, 1080.0, 1_000);
        assert_eq!(ui.layout.groups.len(), 2);
        assert!(ui.scene.texts.iter().any(|t| t.text == "Left Panel"));
        assert!(ui.scene.texts.iter().any(|t| t.text == "Right Panel"));
        assert!(ui.scene.texts.iter().any(|t| t.text == "Workspace 3"));
        // Cross-monitor drag ghost renders while dragging.
        let ws1 = ui
            .layout
            .tiles
            .iter()
            .find(|t| t.workspace == Some(1))
            .unwrap();
        let win = &ws1.windows[0];
        let mut state = state;
        let layout = ui.layout.clone();
        state.pointer_press(win.rect.cx(), win.rect.cy(), &layout, 10);
        state.pointer_move(win.rect.cx() + 50.0, win.rect.cy() + 10.0, &layout, 20);
        let ui = build_overview_ui(&state, &theme, &look, 1920.0, 1080.0, 300);
        // Mid-morph: scrim + morphing card in `scene`, rounded-clipped tiles
        // in `clipped_content`, and drag ghost in `ghost`.
        assert!(ui.scene.rects.len() >= 2);
        assert!(ui.clipped_content.is_some());
        assert!(ui.ghost.is_some());
        assert!(!ui.ghost.as_ref().unwrap().rects.is_empty());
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
