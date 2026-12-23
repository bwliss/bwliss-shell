// SPDX-License-Identifier: LicenseRef-Unknown
//! Pure layout, pointer state and painting for Windows-like dock previews.

use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const DOCK_PREVIEW_CLOSED_SCALE: f32 = 0.92;
pub const DOCK_PREVIEW_DELAY_MS: f32 = 450.0;
pub const DOCK_PREVIEW_ENTER_MS: f32 = 180.0;
pub const DOCK_PREVIEW_EXIT_MS: f32 = 140.0;
pub const DOCK_PREVIEW_LEAVE_GRACE_MS: f32 = 280.0;

const CARD_WIDTH: f32 = 188.0;
const THUMB_HEIGHT: f32 = 106.0;
const FOOTER_HEIGHT: f32 = 46.0;
const PANEL_PADDING: f32 = 12.0;
const CARD_GAP: f32 = 12.0;
const SCREEN_MARGIN: f32 = 8.0;
const DOCK_GAP: f32 = 10.0;
const CLOSE_SIZE: f32 = 28.0;
const CLOSE_INSET: f32 = 7.0;
const CLOSE_HIT_SIZE: f32 = 34.0;

/// One actual window preview card.
#[derive(Clone, Debug)]
pub struct DockPreviewCard {
    pub window_id: u64,
    pub title: String,
    /// First workspace tag assigned to the window, when known.
    pub workspace: Option<u32>,
    pub focused: bool,
    pub minimized: bool,
    /// Latest live capture for this window, if one has arrived.
    pub thumbnail: Option<Arc<IconAsset>>,
}

/// Input to the pure preview layout and painter.
#[derive(Clone, Debug)]
pub struct DockPreviewModel {
    /// Logical output width.
    pub width: f32,
    /// Logical output height.
    pub height: f32,
    pub app_name: String,
    pub app_icon: Option<Arc<IconAsset>>,
    pub cards: Vec<DockPreviewCard>,
    /// Screen x of the hovered dock icon's centre.
    pub anchor_x: f32,
    /// Screen y of the dock panel's top edge.
    pub dock_top: f32,
    pub hover: Option<usize>,
    pub close_hover: Option<usize>,
    pub pressed: Option<DockPreviewHit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPreviewHit {
    Card(usize),
    Close(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockPreviewLayout {
    pub panel: Rect,
    /// Transparent hover bridge spanning the gap to the dock panel.
    pub bridge: Rect,
    pub cards: Vec<Rect>,
    pub thumbs: Vec<Rect>,
    pub close: Vec<Rect>,
    pub close_hit: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPreviewPointerEvent {
    Pointer(Option<DockPreviewHit>),
    Leave,
    PressLeft(Option<DockPreviewHit>),
    ReleaseLeft(Option<DockPreviewHit>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockPreviewPointerState {
    pub hover: Option<usize>,
    pub close_hover: Option<usize>,
    pub pressed: Option<DockPreviewHit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPreviewAction {
    Activate(usize),
    Close(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockPreviewPointerOutcome {
    pub changed: bool,
    pub action: Option<DockPreviewAction>,
}

fn set_hover(
    state: &mut DockPreviewPointerState,
    hit: Option<DockPreviewHit>,
) {
    match hit {
        Some(DockPreviewHit::Card(index)) => {
            state.hover = Some(index);
            state.close_hover = None;
        }
        Some(DockPreviewHit::Close(index)) => {
            state.hover = Some(index);
            state.close_hover = Some(index);
        }
        None => {
            state.hover = None;
            state.close_hover = None;
        }
    }
}

pub fn apply_dock_preview_pointer(
    state: &mut DockPreviewPointerState,
    event: DockPreviewPointerEvent,
) -> DockPreviewPointerOutcome {
    let previous = *state;
    let mut action = None;
    match event {
        DockPreviewPointerEvent::Pointer(hit) => set_hover(state, hit),
        DockPreviewPointerEvent::Leave => {
            state.hover = None;
            state.close_hover = None;
            state.pressed = None;
        }
        DockPreviewPointerEvent::PressLeft(hit) => {
            set_hover(state, hit);
            state.pressed = hit;
        }
        DockPreviewPointerEvent::ReleaseLeft(hit) => {
            let pressed = state.pressed.take();
            set_hover(state, hit);
            if pressed.is_some() && pressed == hit {
                action = match hit {
                    Some(DockPreviewHit::Close(index)) => Some(DockPreviewAction::Close(index)),
                    Some(DockPreviewHit::Card(index)) => Some(DockPreviewAction::Activate(index)),
                    None => None,
                };
            }
        }
    }
    DockPreviewPointerOutcome {
        changed: previous != *state,
        action,
    }
}

pub fn dock_preview_delay_ms(look: &LookConfig, reduced: bool) -> f32 {
    if reduced {
        0.0
    } else {
        look.ms(DOCK_PREVIEW_DELAY_MS)
    }
}

pub fn dock_preview_enter_ms(look: &LookConfig) -> f32 {
    look.ms(DOCK_PREVIEW_ENTER_MS)
}

pub fn dock_preview_exit_ms(look: &LookConfig) -> f32 {
    look.ms(DOCK_PREVIEW_EXIT_MS)
}

pub fn dock_preview_leave_grace_ms(look: &LookConfig) -> f32 {
    look.ms(DOCK_PREVIEW_LEAVE_GRACE_MS)
}

pub fn dock_preview_segment_transform(
    from_alpha: f32,
    from_scale: f32,
    opening: bool,
    t: f32,
) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let eased = if opening {
        crate::render::paint::cubic_bezier_ease(t, 0.05, 0.7, 0.1, 1.0)
    } else {
        crate::render::paint::cubic_bezier_ease(t, 0.3, 0.0, 0.8, 0.15)
    };
    let (to_alpha, to_scale) = if opening {
        (1.0, 1.0)
    } else {
        (0.0, DOCK_PREVIEW_CLOSED_SCALE)
    };
    (
        from_alpha + (to_alpha - from_alpha) * eased,
        from_scale + (to_scale - from_scale) * eased,
    )
}

pub fn dock_preview_layout(model: &DockPreviewModel, look: &LookConfig) -> DockPreviewLayout {
    let width = model.width.max(1.0);
    let height = model.height.max(1.0);
    let count = model.cards.len();
    let pad = look.dp(PANEL_PADDING);
    let gap = look.dp(CARD_GAP);
    let margin = look.dp(SCREEN_MARGIN);
    let footer_h = look.dp(FOOTER_HEIGHT);
    let thumb_h = look.dp(THUMB_HEIGHT);
    let card_h = thumb_h + footer_h;
    let available = (width - margin * 2.0 - pad * 2.0).max(look.dp(120.0));
    let card_w = look
        .dp(CARD_WIDTH)
        .min(available)
        .max(look.dp(120.0).min(available).max(1.0));
    let per_row = (((available + gap) / (card_w + gap)).floor() as usize)
        .max(1)
        .min(count.max(1));
    let cols = per_row.min(count.max(1));
    let rows = if count == 0 { 0 } else { count.div_ceil(cols) };
    let panel_w = if count == 0 {
        pad * 2.0
    } else {
        cols as f32 * card_w + (cols.saturating_sub(1)) as f32 * gap + pad * 2.0
    };
    let panel_h = if count == 0 {
        pad * 2.0
    } else {
        rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap + pad * 2.0
    };
    let max_x = (width - panel_w - margin).max(margin);
    let panel_x = (model.anchor_x - panel_w * 0.5).clamp(margin.min(max_x), max_x);
    let dock_gap = look.dp(DOCK_GAP);
    let max_y = (height - panel_h - margin).max(margin);
    let panel_y = (model.dock_top - dock_gap - panel_h).clamp(margin.min(max_y), max_y);
    let panel = Rect {
        x: panel_x,
        y: panel_y,
        w: panel_w,
        h: panel_h,
    };
    let bridge_h = (model.dock_top - panel.bottom()).max(0.0);
    let bridge_w = look.dp(96.0).min(panel_w);
    let bridge_x = (model.anchor_x - bridge_w * 0.5)
        .clamp(panel.x, (panel.right() - bridge_w).max(panel.x));
    let bridge = Rect {
        x: bridge_x,
        y: panel.bottom(),
        w: bridge_w,
        h: bridge_h,
    };
    let close_size = look.dp(CLOSE_SIZE).min(thumb_h * 0.4).max(12.0);
    let close_inset = look.dp(CLOSE_INSET);
    let close_hit_size = look.dp(CLOSE_HIT_SIZE).max(close_size);
    let radius = look.rad(14.0).max(6.0);
    let _ = radius;
    let mut cards = Vec::with_capacity(count);
    let mut thumbs = Vec::with_capacity(count);
    let mut close = Vec::with_capacity(count);
    let mut close_hit = Vec::with_capacity(count);
    for index in 0..count {
        let col = index % cols;
        let row = index / cols;
        let x = panel.x + pad + col as f32 * (card_w + gap);
        let y = panel.y + pad + row as f32 * (card_h + gap);
        let card = Rect {
            x,
            y,
            w: card_w,
            h: card_h,
        };
        let thumb = Rect {
            x,
            y,
            w: card_w,
            h: thumb_h,
        };
        let close_rect = Rect {
            x: thumb.right() - close_inset - close_size,
            y: thumb.y + close_inset,
            w: close_size,
            h: close_size,
        };
        let mut hit_x = close_rect.cx() - close_hit_size * 0.5;
        let mut hit_y = close_rect.cy() - close_hit_size * 0.5;
        let hit_w = close_hit_size.min(thumb.w);
        let hit_h = close_hit_size.min(thumb.h);
        hit_x = hit_x.clamp(thumb.x, (thumb.right() - hit_w).max(thumb.x));
        hit_y = hit_y.clamp(thumb.y, (thumb.bottom() - hit_h).max(thumb.y));
        cards.push(card);
        thumbs.push(thumb);
        close.push(close_rect);
        close_hit.push(Rect {
            x: hit_x,
            y: hit_y,
            w: hit_w,
            h: hit_h,
        });
    }
    DockPreviewLayout {
        panel,
        bridge,
        cards,
        thumbs,
        close,
        close_hit,
    }
}

/// Close wins over activation whenever the two hit regions overlap.
pub fn dock_preview_hit(layout: &DockPreviewLayout, x: f32, y: f32) -> Option<DockPreviewHit> {
    for (index, rect) in layout.close_hit.iter().enumerate() {
        if rect.contains(x, y) {
            return Some(DockPreviewHit::Close(index));
        }
    }
    for (index, rect) in layout.cards.iter().enumerate() {
        if rect.contains(x, y) {
            return Some(DockPreviewHit::Card(index));
        }
    }
    None
}

pub fn dock_preview_input_rects(layout: &DockPreviewLayout) -> Vec<Rect> {
    let mut rects = vec![layout.panel];
    if layout.bridge.w > 0.0 && layout.bridge.h > 0.0 {
        rects.push(layout.bridge);
    }
    rects
}

fn workspace_label(card: &DockPreviewCard) -> String {
    let base = match card.workspace {
        Some(tag) => format!("Workspace {tag}"),
        None => "Window".to_owned(),
    };
    if card.minimized {
        format!("Minimized · {base}")
    } else {
        base
    }
}

fn scale_rect_about(rect: Rect, cx: f32, cy: f32, scale: f32) -> Rect {
    let w = rect.w * scale;
    let h = rect.h * scale;
    Rect {
        x: cx + (rect.x - cx) * scale,
        y: cy + (rect.y - cy) * scale,
        w,
        h,
    }
}

fn white_pixel_asset() -> Arc<IconAsset> {
    static ASSET: OnceLock<Arc<IconAsset>> = OnceLock::new();
    Arc::clone(ASSET.get_or_init(|| {
        Arc::new(
            IconAsset::from_premultiplied_rgba(1, 1, vec![255, 255, 255, 255])
                .expect("1x1 white asset"),
        )
    }))
}

fn paint_tinted_round(
    scene: &mut Scene,
    rect: Rect,
    radius: f32,
    color: Rgba,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    scene.image_rounded(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        white_pixel_asset(),
        alpha,
    );
    scene.tint_last_image([color[0], color[1], color[2], 1.0], 1.0, false);
}

fn rounded_sdf(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = px.abs() - (half_w - radius).max(0.0);
    let qy = py.abs() - (half_h - radius).max(0.0);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

fn ring_mask(width: f32, height: f32, radius: f32, border: f32) -> Arc<IconAsset> {
    type Key = (u32, u32, u32, u32);
    let w = width.round().max(1.0) as u32;
    let h = height.round().max(1.0) as u32;
    let key = (
        w,
        h,
        (radius.max(0.0) * 10.0).round() as u32,
        (border.max(0.0) * 10.0).round() as u32,
    );
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<IconAsset>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(asset) = guard.get(&key) {
            return Arc::clone(asset);
        }
    }
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let radius = (key.2 as f32 / 10.0).min(half_w).min(half_h);
    let border = (key.3 as f32 / 10.0).min(radius);
    let inner_hw = (half_w - border).max(0.0);
    let inner_hh = (half_h - border).max(0.0);
    let inner_r = (radius - border).max(0.0);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut coverage = 0.0_f32;
            for sy in [0.25_f32, 0.75] {
                for sx in [0.25_f32, 0.75] {
                    let px = x as f32 + sx - half_w;
                    let py = y as f32 + sy - half_h;
                    let outer = rounded_sdf(px, py, half_w, half_h, radius);
                    let inner = rounded_sdf(px, py, inner_hw, inner_hh, inner_r);
                    if outer <= 0.0 && inner >= 0.0 {
                        coverage += 0.25;
                    }
                }
            }
            let a = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            let off = ((y * w + x) * 4) as usize;
            pixels[off..off + 4].copy_from_slice(&[a, a, a, a]);
        }
    }
    let asset = Arc::new(
        IconAsset::from_premultiplied_rgba(w, h, pixels).expect("ring mask asset"),
    );
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, Arc::clone(&asset));
    }
    asset
}

fn paint_tinted_ring(
    scene: &mut Scene,
    rect: Rect,
    radius: f32,
    border: f32,
    color: Rgba,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 || border <= 0.0 || rect.w <= border * 2.0 || rect.h <= border * 2.0 {
        return;
    }
    let asset = ring_mask(rect.w, rect.h, radius, border);
    scene.image(rect.x, rect.y, rect.w, rect.h, asset, alpha);
    scene.tint_last_image([color[0], color[1], color[2], 1.0], 1.0, false);
}

pub fn dock_preview_scene(
    model: &DockPreviewModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim_alpha: f32,
    anim_scale: f32,
) -> Scene {
    let mut scene = Scene::new(hex(0x000000, 0.0));
    if model.cards.is_empty() {
        return scene;
    }
    let layout = dock_preview_layout(model, look);
    let palette = Palette::from_theme_with_look(theme, look);
    let panel = layout.panel;
    let panel_radius = look.rad(22.0).max(10.0);
    let shadow = rgba(theme.shadow, 1.0);
    for (dy, sigma, alpha) in [
        (look.dp(6.0), look.dp(18.0), 0.18),
        (look.dp(2.0), look.dp(4.5), 0.22),
    ] {
        scene.soft_shadow_round_rect(
            panel.x,
            panel.y + dy,
            panel.w,
            panel.h,
            panel_radius,
            sigma,
            with_alpha(shadow, alpha),
        );
    }
    scene.outlined_round_rect(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        panel_radius,
        look.dp(1.0),
        with_alpha(palette.container_high, 0.97),
        with_alpha(palette.outline_variant, 0.55),
    );

    let thumb_radius = look.rad(14.0).max(6.0);
    let title_size = look.fs(12.5).max(10.0);
    let subtitle_size = look.fs(10.5).max(9.0);
    let close_glyph = look.dp(15.0).max(10.0);
    let fallback_icon = look.dp(44.0);

    for (index, card) in model.cards.iter().enumerate() {
        let Some(&thumb) = layout.thumbs.get(index) else {
            continue;
        };
        let Some(&close_rect) = layout.close.get(index) else {
            continue;
        };
        let hovered = model.hover == Some(index);
        let close_hovered = model.close_hover == Some(index);
        let pressed_close = model.pressed == Some(DockPreviewHit::Close(index));
        let pressed_card = model.pressed == Some(DockPreviewHit::Card(index));
        let hover_scale = if hovered { 1.03 } else { 1.0 };
        let shown = scale_rect_about(thumb, thumb.cx(), thumb.cy(), hover_scale);
        let radius = thumb_radius * hover_scale;
        scene.round_rect(
            shown.x,
            shown.y,
            shown.w,
            shown.h,
            radius,
            with_alpha(palette.container_lowest, 1.0),
        );
        if let Some(asset) = &card.thumbnail {
            scene.image_rounded(
                shown.x,
                shown.y,
                shown.w,
                shown.h,
                radius,
                Arc::clone(asset),
                1.0,
            );
            scene.cover_crop_last_image();
        } else if let Some(icon) = &model.app_icon {
            let size = fallback_icon.min(shown.w * 0.42).min(shown.h * 0.6);
            scene.image(
                shown.cx() - size * 0.5,
                shown.cy() - size * 0.5,
                size,
                size,
                Arc::clone(icon),
                1.0,
            );
        } else {
            let side = fallback_icon.min(shown.w * 0.42).min(shown.h * 0.6);
            let box_rect = Rect {
                x: shown.cx() - side * 0.5,
                y: shown.cy() - side * 0.5,
                w: side,
                h: side,
            };
            scene.round_rect(
                box_rect.x,
                box_rect.y,
                box_rect.w,
                box_rect.h,
                look.rad(12.0).max(6.0),
                with_alpha(palette.primary, 0.16),
            );
            let letter = dock_monogram(&model.app_name);
            let letter_size = (side * 0.46).max(12.0);
            scene.text_anchored(
                box_rect.cx(),
                text_vcenter(box_rect.cy(), letter_size),
                letter,
                letter_size,
                600,
                palette.primary,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        let highlight = if pressed_card { 0.11 } else if hovered { 0.06 } else { 0.0 };
        if highlight > 0.0 {
            paint_tinted_round(
                &mut scene,
                shown,
                radius,
                palette.on_surface,
                highlight,
            );
        }
        if card.focused && !hovered {
            paint_tinted_ring(
                &mut scene,
                shown,
                radius,
                look.dp(1.5).max(1.0),
                palette.primary,
                0.45,
            );
        }
        if hovered || close_hovered {
            paint_tinted_ring(
                &mut scene,
                shown,
                radius,
                look.dp(2.0).max(1.5),
                palette.primary,
                1.0,
            );
            let button = scale_rect_about(close_rect, thumb.cx(), thumb.cy(), hover_scale);
            let button = if pressed_close {
                scale_rect_about(button, button.cx(), button.cy(), 0.92)
            } else {
                button
            };
            let (fill, fill_alpha) = if close_hovered {
                (
                    palette.error,
                    if pressed_close { 0.82 } else { 1.0 },
                )
            } else {
                (palette.container_highest, 0.92)
            };
            paint_tinted_round(&mut scene, button, button.w * 0.5, fill, fill_alpha);
            paint_tinted_ring(
                &mut scene,
                button,
                button.w * 0.5,
                look.dp(1.0).max(1.0),
                palette.outline_variant,
                0.5,
            );
            let glyph_color = if close_hovered {
                rgba(theme.on_error, 1.0)
            } else {
                palette.on_surface
            };
            let icon = (close_glyph * button.w / close_rect.w.max(1.0)).max(8.0);
            scene.text_anchored(
                button.cx(),
                crate::render::icon_vcenter(button.cy(), icon),
                "close",
                icon,
                500,
                glyph_color,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }

        let footer_w = thumb.w - look.dp(4.0);
        let title = full_capped_text(card.title.trim(), footer_w, title_size);
        let title_y = thumb.bottom() + look.dp(7.0);
        let title_color = if hovered {
            palette.on_surface
        } else {
            palette.on_surface_variant
        };
        scene.text_anchored(
            thumb.cx(),
            text_vcenter(title_y + title_size * 0.65, title_size),
            title,
            title_size,
            560,
            title_color,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        let subtitle = full_capped_text(&workspace_label(card), footer_w, subtitle_size);
        let subtitle_y = title_y + title_size * 1.3 + look.dp(1.0);
        scene.text_anchored(
            thumb.cx(),
            text_vcenter(subtitle_y + subtitle_size * 0.65, subtitle_size),
            subtitle,
            subtitle_size,
            420,
            with_alpha(palette.on_surface_variant, 0.78),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }

    let alpha = anim_alpha.clamp(0.0, 1.0);
    let scale = if anim_scale.is_finite() {
        anim_scale.clamp(0.05, 1.25)
    } else {
        1.0
    };
    if alpha <= 0.0 {
        return Scene::new(hex(0x000000, 0.0));
    }
    if (alpha - 1.0).abs() < 1e-4 && (scale - 1.0).abs() < 1e-4 {
        return scene;
    }
    let origin = (panel.cx(), panel.bottom());
    let mut out = Scene::new(hex(0x000000, 0.0));
    out.append_scaled_transformed(&scene, origin, scale, (0.0, 0.0), alpha);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(w: u32, h: u32) -> Arc<IconAsset> {
        Arc::new(
            IconAsset::from_premultiplied_rgba(w, h, vec![255; (w * h * 4) as usize])
                .expect("valid asset"),
        )
    }

    fn model(cards: usize) -> DockPreviewModel {
        DockPreviewModel {
            width: 1280.0,
            height: 800.0,
            app_name: "Files".to_owned(),
            app_icon: Some(asset(4, 4)),
            cards: (0..cards)
                .map(|index| DockPreviewCard {
                    window_id: index as u64 + 1,
                    title: format!("Window {}", index + 1),
                    workspace: Some(index as u32 + 1),
                    focused: index == 0,
                    minimized: false,
                    thumbnail: None,
                })
                .collect(),
            anchor_x: 640.0,
            dock_top: 780.0,
            hover: None,
            close_hover: None,
            pressed: None,
        }
    }

    #[test]
    fn layout_centres_above_anchor_and_clamps_to_edges() {
        let look = LookConfig::default();
        let center = dock_preview_layout(&model(2), &look);
        assert!(center.panel.cx() > 630.0 && center.panel.cx() < 650.0);
        assert!(center.panel.bottom() < 780.0);
        assert_eq!(center.cards.len(), 2);
        assert_eq!(center.close.len(), 2);
        assert_eq!(center.bridge.h, 780.0 - center.panel.bottom());
        for (index, thumb) in center.thumbs.iter().enumerate() {
            let close = center.close[index];
            assert!(close.x > thumb.cx() && close.y < thumb.cy());
            assert!(close.right() <= thumb.right() && close.y >= thumb.y);
            let hit = center.close_hit[index];
            assert!(hit.contains(close.cx(), close.cy()));
        }
        let mut left = model(2);
        left.anchor_x = 4.0;
        let l = dock_preview_layout(&left, &look);
        assert!(l.panel.x >= look.dp(SCREEN_MARGIN));
        let mut right = model(2);
        right.anchor_x = 1276.0;
        let r = dock_preview_layout(&right, &look);
        assert!(r.panel.right() <= 1280.0 - look.dp(SCREEN_MARGIN) + 0.01);
    }

    #[test]
    fn layout_wraps_many_windows_into_rows_within_screen() {
        let look = LookConfig::default();
        let layout = dock_preview_layout(&model(7), &look);
        assert!(layout.panel.x >= look.dp(SCREEN_MARGIN) - 0.01);
        assert!(layout.panel.right() <= 1280.0 - look.dp(SCREEN_MARGIN) + 0.01);
        let first_row_y = layout.cards[0].y;
        assert!(layout.cards.iter().any(|card| card.y > first_row_y + 1.0));
        assert_eq!(layout.cards.len(), 7);
    }

    #[test]
    fn close_hit_has_priority_over_card_activation() {
        let look = LookConfig::default();
        let layout = dock_preview_layout(&model(2), &look);
        let close = layout.close_hit[1];
        assert_eq!(
            dock_preview_hit(&layout, close.cx(), close.cy()),
            Some(DockPreviewHit::Close(1))
        );
        let card = layout.cards[1];
        assert_eq!(
            dock_preview_hit(&layout, card.x + look.dp(12.0), card.cy()),
            Some(DockPreviewHit::Card(1))
        );
        assert_eq!(dock_preview_hit(&layout, layout.panel.x - 10.0, layout.panel.y), None);
        let rects = dock_preview_input_rects(&layout);
        assert_eq!(rects.first().copied(), Some(layout.panel));
        assert_eq!(rects.len(), 2);
    }

    #[test]
    fn pointer_state_reveals_close_on_hover_and_never_activates_on_close() {
        let mut state = DockPreviewPointerState::default();
        let motion = apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::Pointer(Some(DockPreviewHit::Card(0))),
        );
        assert!(motion.changed && motion.action.is_none());
        assert_eq!(state.hover, Some(0));
        assert_eq!(state.close_hover, None);

        let on_close = apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::Pointer(Some(DockPreviewHit::Close(0))),
        );
        assert!(on_close.changed);
        assert_eq!(state.close_hover, Some(0));

        apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::PressLeft(Some(DockPreviewHit::Close(0))),
        );
        let released = apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::ReleaseLeft(Some(DockPreviewHit::Close(0))),
        );
        assert_eq!(released.action, Some(DockPreviewAction::Close(0)));
        assert_eq!(state.pressed, None);

        // A press that starts on the card and releases over its close
        // button must neither activate nor close.
        apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::PressLeft(Some(DockPreviewHit::Card(1))),
        );
        let moved = apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::ReleaseLeft(Some(DockPreviewHit::Close(1))),
        );
        assert_eq!(moved.action, None);

        // A normal card click activates that exact card.
        apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::PressLeft(Some(DockPreviewHit::Card(1))),
        );
        let activate = apply_dock_preview_pointer(
            &mut state,
            DockPreviewPointerEvent::ReleaseLeft(Some(DockPreviewHit::Card(1))),
        );
        assert_eq!(activate.action, Some(DockPreviewAction::Activate(1)));

        let leave = apply_dock_preview_pointer(&mut state, DockPreviewPointerEvent::Leave);
        assert!(leave.changed);
        assert_eq!(state.hover, None);
        assert_eq!(state.pressed, None);
    }

    #[test]
    fn scene_renders_thumbnails_fallback_titles_and_hover_close() {
        let look = LookConfig::default();
        let theme = ThemePalette::default();
        let mut m = model(2);
        m.cards[1].thumbnail = Some(asset(16, 9));
        m.cards[1].minimized = true;
        m.hover = Some(1);
        m.close_hover = Some(1);
        let scene = dock_preview_scene(&m, &theme, &look, 1.0, 1.0);
        assert!(scene.images.len() >= 2, "fallback icon + live thumbnail");
        assert!(scene.texts.iter().any(|t| t.text == "Window 1"));
        assert!(scene.texts.iter().any(|t| t.text == "Window 2"));
        assert!(scene
            .texts
            .iter()
            .any(|t| t.text == "Minimized · Workspace 2"));
        assert!(scene
            .texts
            .iter()
            .any(|t| t.text == "close" && t.family == FontFamily::Icons));

        m.hover = None;
        m.close_hover = None;
        let idle = dock_preview_scene(&m, &theme, &look, 1.0, 1.0);
        assert!(!idle
            .texts
            .iter()
            .any(|t| t.text == "close" && t.family == FontFamily::Icons));
    }

    #[test]
    fn animation_segment_and_presence_are_bounded() {
        let look = LookConfig::default();
        let (a0, s0) =
            dock_preview_segment_transform(0.0, DOCK_PREVIEW_CLOSED_SCALE, true, 0.0);
        assert_eq!((a0, s0), (0.0, DOCK_PREVIEW_CLOSED_SCALE));
        let (a1, s1) = dock_preview_segment_transform(0.0, DOCK_PREVIEW_CLOSED_SCALE, true, 1.0);
        assert_eq!((a1, s1), (1.0, 1.0));
        let (ae, se) = dock_preview_segment_transform(1.0, 1.0, false, 1.0);
        assert_eq!((ae, se), (0.0, DOCK_PREVIEW_CLOSED_SCALE));
        assert!(dock_preview_delay_ms(&look, true) == 0.0);
        assert!(dock_preview_leave_grace_ms(&look) > DOCK_PREVIEW_EXIT_MS * 0.5);
    }
}
