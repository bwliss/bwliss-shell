// SPDX-License-Identifier: MPL-2.0
//! Lively Material 3 PanelStudio painting powered by `glint::bento::BentoSpringBoard`.

use super::super::{
    capped_text, ControlCentreAnim, ControlCentreBlockKind, CustomTileField, GaugeRole,
    PanelPreset, PanelStudioLayout, SliderRole, StudioAction, StudioInspectorLayout, StudioTab,
    StudioTileEditorLayout, StudioTileRowLayout,
};
use super::controls::{paint_icon_button, paint_small_chip};
use super::*;

pub fn paint_studio(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    let Some(studio) = layout.subview.studio.as_ref() else {
        return;
    };
    let sub = &layout.subview;

    // 1. Top Studio Action Bar: Presets + Cards + Undo/Redo + Reset
    for (preset, rect) in &studio.preset_buttons {
        let target = ControlCentreTarget::Studio(StudioAction::Preset(*preset));
        let active = match preset {
            PanelPreset::Column => model.panel.grid_is_columnar(),
            PanelPreset::Pair => {
                !model.panel.grid_is_columnar()
                    && model.panel.spot(ControlCentreBlockKind::Sliders).lie
            }
            PanelPreset::Wide => {
                !model.panel.grid_is_columnar()
                    && !model.panel.spot(ControlCentreBlockKind::Sliders).lie
            }
        };
        paint_small_chip(scene, *rect, preset.label(), model, &target, theme, look, active);
    }
    paint_small_chip(
        scene,
        studio.cards_toggle,
        "Cards",
        model,
        &ControlCentreTarget::Studio(StudioAction::ToggleCards),
        theme,
        look,
        model.panel.cards,
    );
    paint_studio_history_btn(
        scene,
        studio.undo,
        "undo",
        !model.studio_undo.is_empty(),
        model,
        &ControlCentreTarget::Studio(StudioAction::Undo),
        theme,
        look,
    );
    paint_studio_history_btn(
        scene,
        studio.redo,
        "redo",
        !model.studio_redo.is_empty(),
        model,
        &ControlCentreTarget::Studio(StudioAction::Redo),
        theme,
        look,
    );
    paint_small_chip(
        scene,
        studio.reset,
        "Reset",
        model,
        &ControlCentreTarget::Studio(StudioAction::ResetLayout),
        theme,
        look,
        false,
    );

    // 2. Hero Interactive Bento Canvas
    paint_bento_canvas(scene, model, theme, look, studio, anim);

    // 3. Selected Block Inspector Strip
    if let Some(insp) = studio.inspector.as_ref() {
        paint_studio_inspector(scene, model, theme, look, insp);
    }

    // 4. 4-Tab Library Bar
    paint_studio_tabs(scene, model, theme, look, studio);

    // 5. Active Library Drawer
    match model.studio_tab {
        StudioTab::Blocks => paint_blocks_drawer(scene, model, theme, look, studio),
        StudioTab::Sliders => paint_sliders_drawer(scene, model, theme, look, studio),
        StudioTab::Gauges => paint_gauges_drawer(scene, model, theme, look, studio),
        StudioTab::Tiles => {
            if let Some(editor) = studio.tile_editor.as_ref() {
                paint_custom_tile_editor(scene, model, theme, look, editor);
            } else {
                for row in &studio.tile_rows {
                    paint_studio_tile_row(scene, model, theme, look, row);
                }
                let add_target = ControlCentreTarget::Studio(StudioAction::AddCustomTile);
                paint_small_chip(
                    scene,
                    studio.add_tile,
                    "+ Custom tile",
                    model,
                    &add_target,
                    theme,
                    look,
                    false,
                );
                if let Some(up_r) = studio.tile_scroll_up {
                    paint_icon_button(
                        scene,
                        up_r,
                        "",
                        Some("expand_less"),
                        model,
                        &ControlCentreTarget::Studio(StudioAction::ScrollTiles(-1)),
                        theme,
                        look,
                    );
                }
                if let Some(dn_r) = studio.tile_scroll_down {
                    paint_icon_button(
                        scene,
                        dn_r,
                        "",
                        Some("expand_more"),
                        model,
                        &ControlCentreTarget::Studio(StudioAction::ScrollTiles(1)),
                        theme,
                        look,
                    );
                }
            }
        }
    }

    // 6. Status / Hint Footer
    let default_hint = if model.studio_tile_editor.is_some() {
        "Tab switches fields · Enter saves · Esc closes"
    } else {
        "Drag blocks to move · Drag corners to resize · Ctrl+Z to undo"
    };
    scene.text(
        sub.header.x + look.dp(4.0),
        studio.notice_y,
        model
            .studio_notice
            .as_deref()
            .map(|n| capped_text(n, sub.header.w - 8.0, look.fs(9.5).max(8.0)))
            .unwrap_or_else(|| capped_text(default_hint, sub.header.w - 8.0, look.fs(9.5).max(8.0))),
        look.fs(9.5).max(8.0),
        500,
        rgba(theme.on_surface_variant, 0.85),
        FontFamily::Sans,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_studio_history_btn(
    scene: &mut Scene,
    r: Rect,
    glyph: &str,
    enabled: bool,
    model: &ControlCentreModel,
    target: &ControlCentreTarget,
    theme: &ThemePalette,
    look: &LookConfig,
) {
    let radius = look.rad(10.0).max(6.0);
    scene.round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        radius,
        color_alpha(
            rgba(theme.surface_container_high, 1.0),
            if enabled { 0.85 } else { 0.35 },
        ),
    );
    if enabled {
        if let Some(alpha) = target_state(model, target) {
            scene.round_rect(r.x, r.y, r.w, r.h, radius, rgba(theme.on_surface, alpha));
        }
    }
    let icon_size = look.dp(15.0).max(12.0);
    draw_icon(
        scene,
        r,
        glyph,
        icon_size,
        rgba(theme.on_surface, if enabled { 0.92 } else { 0.32 }),
    );
}

fn paint_bento_canvas(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
    anim: &ControlCentreAnim,
) {
    let radius = look.rad(16.0).max(10.0);
    scene.outlined_round_rect(
        studio.grid_rect.x,
        studio.grid_rect.y,
        studio.grid_rect.w,
        studio.grid_rect.h,
        radius,
        1.0,
        color_alpha(rgba(theme.surface_container_low, 1.0), 0.72),
        color_alpha(rgba(theme.outline_variant, 1.0), 0.35),
    );

    // Subtle 16-column dot-matrix grid for crisp spatial orientation.
    let m = studio.grid_metrics;
    let cw = m.cell_w();
    let ch = m.cell_h();
    let dot_r = look.dp(1.25).max(1.0);
    let dot_col = rgba(theme.on_surface_variant, 0.22);
    for row in 0..=m.rows {
        let dy = m.y + f32::from(row) * ch;
        for col in (0..=m.cols).step_by(2) {
            let dx = m.x + f32::from(col) * cw;
            scene.circle(dx, dy, dot_r, dot_col);
        }
    }

    // Animated drop-target outline while dragging or resizing a block.
    if let Some(drag) = model.studio_drag.filter(|d| d.activated) {
        let [tx, ty, tw, th] =
            m.slot_rect(drag.preview_col, drag.preview_row, drag.preview_w, drag.preview_h);
        let r_card = look.rad(12.0).max(6.0);
        scene.outlined_round_rect(
            tx,
            ty,
            tw,
            th,
            r_card,
            2.0,
            color_alpha(rgba(theme.primary, 1.0), 0.14),
            color_alpha(rgba(theme.primary, 1.0), 0.85),
        );
    }

    // Paint settled/neighbor cards first, then the actively dragged card on top.
    let dragging_id = model.studio_drag.filter(|d| d.activated).map(|d| d.id);
    for pass in 0..2 {
        for &(index, layout_cell) in &studio.grid_cells {
            let is_dragged = dragging_id == Some(index as u64);
            if (pass == 0 && is_dragged) || (pass == 1 && !is_dragged) {
                continue;
            }
            let Some(kind) = model.panel.blocks.get(index).copied() else {
                continue;
            };
            let animated = anim
                .studio_board
                .rect_for(index as u64)
                .map(|[x, y, w, h]| rect(x, y, w, h))
                .unwrap_or(layout_cell);
            let lift = anim.studio_board.lift_for(index as u64);
            let sel_blend = anim.studio_board.select_for(index as u64);
            let card_rect = if is_dragged {
                if let Some(drag) = model.studio_drag {
                    match drag.mode {
                        glint::bento::BentoDragMode::Move { grab_dx, grab_dy } => {
                            let scale = 1.0 + 0.025 * lift;
                            let w = animated.w * scale;
                            let h = animated.h * scale;
                            let cx = (drag.pointer_x - grab_dx) + animated.w * 0.5;
                            let cy = (drag.pointer_y - grab_dy) + animated.h * 0.5 - look.dp(3.0) * lift;
                            rect(cx - w * 0.5, cy - h * 0.5, w, h)
                        }
                        glint::bento::BentoDragMode::Resize(_) => {
                            let [rx, ry, rw, rh] = m.slot_rect(
                                drag.preview_col,
                                drag.preview_row,
                                drag.preview_w,
                                drag.preview_h,
                            );
                            rect(rx, ry, rw, rh)
                        }
                    }
                } else {
                    animated
                }
            } else {
                animated
            };
            paint_bento_card(
                scene,
                model,
                theme,
                look,
                index,
                kind,
                card_rect,
                sel_blend,
                lift,
                is_dragged,
            );
        }
    }

    // Floating W × H pill badge during drag or resize.
    if let Some(drag) = model.studio_drag.filter(|d| d.activated) {
        let [tx, ty, tw, _] =
            m.slot_rect(drag.preview_col, drag.preview_row, drag.preview_w, drag.preview_h);
        let badge = format!("{} × {}", drag.preview_w, drag.preview_h);
        let fs = look.fs(10.0).max(8.5);
        let bw = look.dp(46.0).max(38.0);
        let bh = look.dp(20.0).max(16.0);
        let bx = (tx + tw - bw).clamp(studio.grid_rect.x + 4.0, studio.grid_rect.right() - bw - 4.0);
        let by = (ty - bh - 4.0).max(studio.grid_rect.y + 4.0);
        scene.round_rect(bx, by, bw, bh, bh * 0.5, rgba(theme.inverse_surface, 0.96));
        scene.text_anchored(
            bx + bw * 0.5,
            text_vcenter(by + bh * 0.5, fs),
            badge,
            fs,
            650,
            rgba(theme.inverse_on_surface, 1.0),
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_bento_card(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    index: usize,
    kind: ControlCentreBlockKind,
    cell: Rect,
    sel_blend: f32,
    lift: f32,
    is_dragged: bool,
) {
    let selected = model.studio_selected == Some(index);
    let r = look.rad(12.0).max(6.0);
    let target = ControlCentreTarget::Studio(StudioAction::SelectBlock(index));

    // Soft elevation shadow while lifted or selected.
    if lift > 0.02 || is_dragged {
        let spread = look.dp(4.0) * lift.max(0.5);
        scene.round_rect(
            cell.x - spread * 0.4,
            cell.y + look.dp(4.0) * lift.max(0.5),
            cell.w + spread * 0.8,
            cell.h + spread * 0.4,
            r + 2.0,
            [0.0, 0.0, 0.0, 0.24 * lift.max(0.4)],
        );
    }

    let base_fill = if selected || sel_blend > 0.5 {
        color_alpha(rgba(theme.secondary_container, 1.0), 0.92)
    } else {
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.86)
    };
    let border_col = if selected || is_dragged {
        rgba(theme.primary, 0.95)
    } else {
        color_alpha(rgba(theme.outline_variant, 1.0), 0.45)
    };
    scene.outlined_round_rect(
        cell.x,
        cell.y,
        cell.w,
        cell.h,
        r,
        if selected || is_dragged { 1.8 } else { 1.0 },
        base_fill,
        border_col,
    );
    if let Some(alpha) = target_state(model, &target) {
        scene.round_rect(cell.x, cell.y, cell.w, cell.h, r, rgba(theme.on_surface, alpha * 0.45));
    }

    // Header label strip inside the card
    let pad = look.dp(6.0).max(4.0);
    let hdr_h = look.dp(15.0).max(12.0);
    let label_size = look.fs(9.0).max(7.5);
    let ink = if selected {
        rgba(theme.on_secondary_container, 1.0)
    } else {
        rgba(theme.on_surface, 0.92)
    };
    let icon_sz = look.dp(11.5).max(9.5);
    if cell.w >= look.dp(56.0) {
        draw_icon(
            scene,
            rect(cell.x + pad, cell.y + pad * 0.7, icon_sz, icon_sz),
            kind.icon(),
            icon_sz,
            rgba(theme.primary, 0.95),
        );
        scene.text(
            cell.x + pad + icon_sz + look.dp(3.0),
            text_vcenter(cell.y + pad * 0.7 + icon_sz * 0.5, label_size),
            capped_text(kind.label(), (cell.w - pad * 2.0 - icon_sz - 6.0).max(10.0), label_size),
            label_size,
            620,
            ink,
            FontFamily::Sans,
        );
    } else {
        draw_icon(scene, cell, kind.icon(), icon_sz * 1.2, rgba(theme.primary, 0.95));
    }

    // Live miniature Material 3 content preview inside the card body
    let body = rect(
        cell.x + pad,
        cell.y + pad + hdr_h,
        (cell.w - pad * 2.0).max(0.0),
        (cell.h - pad * 2.0 - hdr_h).max(0.0),
    );
    if body.w >= 16.0 && body.h >= 10.0 {
        paint_mini_block_preview(scene, model, theme, look, kind, body);
    }

    // Tactile bottom-right resize grip dots on selected/hovered card
    if (selected || model.hover_target.as_ref() == Some(&target)) && cell.w >= 26.0 && cell.h >= 22.0 {
        let grip = look.dp(8.0).max(6.0);
        let gx = cell.right() - grip - 2.0;
        let gy = cell.bottom() - grip - 2.0;
        let gcol = rgba(theme.primary, if is_dragged { 1.0 } else { 0.72 });
        scene.circle(gx + grip * 0.75, gy + grip * 0.75, 1.4, gcol);
        scene.circle(gx + grip * 0.25, gy + grip * 0.75, 1.4, gcol);
        scene.circle(gx + grip * 0.75, gy + grip * 0.25, 1.4, gcol);
    }
}

fn paint_mini_block_preview(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    kind: ControlCentreBlockKind,
    body: Rect,
) {
    let primary = rgba(theme.primary, 0.88);
    let track = color_alpha(rgba(theme.surface_container_highest, 1.0), 0.9);
    let pill = color_alpha(rgba(theme.tertiary_container, 1.0), 0.82);

    match kind {
        ControlCentreBlockKind::Sliders => {
            let lie = model.panel.spot(kind).lie;
            let count = model.panel.sliders.len().clamp(1, 3);
            if lie {
                let gap = 3.0;
                let h = ((body.h - gap * (count - 1) as f32) / count as f32).clamp(4.0, 10.0);
                for i in 0..count {
                    let y = body.y + i as f32 * (h + gap);
                    let frac = match i {
                        0 => 0.72,
                        1 => 0.48,
                        _ => 0.62,
                    };
                    scene.round_rect(body.x, y, body.w, h, h * 0.5, track);
                    scene.round_rect(body.x, y, (body.w * frac).max(h), h, h * 0.5, primary);
                }
            } else {
                let gap = 4.0;
                let w = ((body.w - gap * (count - 1) as f32) / count as f32).clamp(6.0, 16.0);
                for i in 0..count {
                    let x = body.x + i as f32 * (w + gap);
                    let frac = match i {
                        0 => 0.72,
                        1 => 0.52,
                        _ => 0.66,
                    };
                    scene.round_rect(x, body.y, w, body.h, w * 0.45, track);
                    let fh = (body.h * frac).max(w);
                    scene.round_rect(x, body.bottom() - fh, w, fh, w * 0.45, primary);
                }
            }
        }
        ControlCentreBlockKind::BigTiles => {
            let gap = 4.0;
            let w = ((body.w - gap) * 0.5).max(8.0);
            let h = body.h.min(look.dp(22.0));
            let y = body.cy() - h * 0.5;
            scene.round_rect(body.x, y, w, h, h * 0.45, primary);
            scene.round_rect(body.x + w + gap, y, w, h, h * 0.45, track);
        }
        ControlCentreBlockKind::Tiles => {
            let cols = ((body.w / look.dp(18.0)).floor() as usize).clamp(2, 6);
            let gap = 3.0;
            let sz = ((body.w - gap * (cols - 1) as f32) / cols as f32)
                .min(body.h)
                .clamp(6.0, 16.0);
            let y = body.cy() - sz * 0.5;
            for i in 0..cols {
                let x = body.x + i as f32 * (sz + gap);
                let col = if i % 3 == 0 { primary } else { track };
                scene.round_rect(x, y, sz, sz, sz * 0.42, col);
            }
        }
        ControlCentreBlockKind::Media => {
            let art = body.h.clamp(10.0, 26.0);
            scene.round_rect(body.x, body.cy() - art * 0.5, art, art, 4.0, pill);
            let tx = body.x + art + 5.0;
            let tw = (body.right() - tx - art * 0.9).max(8.0);
            if tw > 8.0 {
                scene.round_rect(tx, body.cy() - 4.5, tw * 0.85, 3.5, 1.75, rgba(theme.on_surface, 0.55));
                scene.round_rect(tx, body.cy() + 1.5, tw * 0.55, 3.0, 1.5, rgba(theme.on_surface_variant, 0.4));
            }
            let play = (art * 0.72).clamp(8.0, 18.0);
            scene.circle(body.right() - play * 0.5, body.cy(), play * 0.5, primary);
        }
        ControlCentreBlockKind::Gauges => {
            let count = model.panel.gauges.len().clamp(1, 4);
            let gap = 4.0;
            let d = ((body.w - gap * (count - 1) as f32) / count as f32)
                .min(body.h)
                .clamp(8.0, 20.0);
            let step = body.w / count as f32;
            for i in 0..count {
                let cx = body.x + step * (i as f32 + 0.5);
                let cy = body.cy();
                scene.outlined_round_rect(
                    cx - d * 0.5,
                    cy - d * 0.5,
                    d,
                    d,
                    d * 0.5,
                    2.0,
                    [0.0; 4],
                    if i % 2 == 0 { primary } else { pill },
                );
            }
        }
        ControlCentreBlockKind::Weather => {
            let r = (body.h * 0.36).clamp(4.0, 9.0);
            scene.circle(body.x + r + 2.0, body.cy(), r, pill);
            let bar_x = body.x + r * 2.0 + 8.0;
            if body.right() > bar_x + 10.0 {
                scene.round_rect(bar_x, body.cy() - 3.0, (body.right() - bar_x) * 0.7, 6.0, 3.0, track);
            }
        }
        ControlCentreBlockKind::Network => {
            let bars = 6usize;
            let gap = 2.0;
            let bw = ((body.w - gap * (bars - 1) as f32) / bars as f32).max(2.0);
            let heights = [0.35, 0.62, 0.48, 0.88, 0.7, 0.55];
            for (i, &h_frac) in heights.iter().enumerate() {
                let bh = (body.h * h_frac).max(3.0);
                scene.round_rect(
                    body.x + i as f32 * (bw + gap),
                    body.bottom() - bh,
                    bw,
                    bh,
                    bw * 0.4,
                    if i >= 3 { primary } else { track },
                );
            }
        }
        ControlCentreBlockKind::Power => {
            let gap = 3.0;
            let w = ((body.w - gap * 2.0) / 3.0).max(6.0);
            let h = body.h.min(look.dp(16.0));
            let y = body.cy() - h * 0.5;
            for i in 0..3 {
                scene.round_rect(
                    body.x + i as f32 * (w + gap),
                    y,
                    w,
                    h,
                    h * 0.5,
                    if i == 1 { primary } else { track },
                );
            }
        }
        ControlCentreBlockKind::Agenda => {
            let h = (body.h * 0.36).clamp(3.0, 7.0);
            scene.round_rect(body.x, body.y + 1.0, 3.0, body.h - 2.0, 1.5, primary);
            scene.round_rect(body.x + 6.0, body.y + 2.0, (body.w - 8.0) * 0.8, h, h * 0.5, track);
            if body.h > 14.0 {
                scene.round_rect(
                    body.x + 6.0,
                    body.y + h + 5.0,
                    (body.w - 8.0) * 0.55,
                    h * 0.85,
                    h * 0.4,
                    track,
                );
            }
        }
    }
}

fn paint_studio_inspector(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    insp: &StudioInspectorLayout,
) {
    let Some(kind) = model.panel.blocks.get(insp.index).copied() else {
        return;
    };
    let spot = model.panel.spot(kind);
    let r = look.rad(14.0).max(8.0);
    scene.outlined_round_rect(
        insp.rect.x,
        insp.rect.y,
        insp.rect.w,
        insp.rect.h,
        r,
        1.0,
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.68),
        color_alpha(rgba(theme.outline_variant, 1.0), 0.35),
    );
    let pad = look.dp(8.0).max(6.0);
    let top_cy = insp.up.cy();
    let icon_sz = look.dp(16.0).max(12.0);
    draw_icon(
        scene,
        rect(insp.rect.x + pad, top_cy - icon_sz * 0.5, icon_sz, icon_sz),
        kind.icon(),
        icon_sz,
        rgba(theme.primary, 1.0),
    );
    let title_sz = look.fs(11.0).max(9.0);
    let title = format!("{}  ·  {}×{}", kind.label(), spot.w, spot.h);
    let left_edge = if insp.lie.w > 0.0 {
        insp.lie.x
    } else {
        insp.up.x
    };
    scene.text(
        insp.rect.x + pad + icon_sz + look.dp(6.0),
        text_vcenter(top_cy, title_sz),
        capped_text(&title, (left_edge - insp.rect.x - pad - icon_sz - 12.0).max(20.0), title_sz),
        title_sz,
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );

    if insp.lie.w > 0.0 {
        paint_small_chip(
            scene,
            insp.lie,
            if spot.lie { "Horiz" } else { "Stand" },
            model,
            &ControlCentreTarget::Studio(StudioAction::ToggleLie(insp.index)),
            theme,
            look,
            !spot.lie,
        );
    }
    macro_rules! ctrl {
        ($r:expr, $g:expr, $a:expr) => {{
            let target = ControlCentreTarget::Studio($a);
            paint_icon_button(scene, $r, "", Some($g), model, &target, theme, look);
        }};
    }
    ctrl!(insp.up, "expand_less", StudioAction::MoveBlockUp(insp.index));
    ctrl!(insp.down, "expand_more", StudioAction::MoveBlockDown(insp.index));
    ctrl!(
        insp.shrink_w,
        "chevron_left",
        StudioAction::ResizeBlock { index: insp.index, dw: -1, dh: 0 }
    );
    ctrl!(
        insp.grow_w,
        "chevron_right",
        StudioAction::ResizeBlock { index: insp.index, dw: 1, dh: 0 }
    );
    ctrl!(
        insp.shrink_h,
        "remove",
        StudioAction::ResizeBlock { index: insp.index, dw: 0, dh: -1 }
    );
    ctrl!(
        insp.grow_h,
        "add",
        StudioAction::ResizeBlock { index: insp.index, dw: 0, dh: 1 }
    );
    ctrl!(insp.remove, "delete", StudioAction::RemoveBlock(insp.index));

    // Style chips row
    if let Some((_, _, first)) = insp.style_chips.first() {
        let lbl_sz = look.fs(9.5).max(8.0);
        scene.text(
            insp.rect.x + pad,
            text_vcenter(first.cy(), lbl_sz),
            "Style",
            lbl_sz,
            600,
            rgba(theme.on_surface_variant, 0.85),
            FontFamily::Sans,
        );
    }
    let active_style = model.panel.block_style(kind);
    for (style_val, label, chip_r) in &insp.style_chips {
        paint_small_chip(
            scene,
            *chip_r,
            label,
            model,
            &ControlCentreTarget::Studio(StudioAction::SetBlockStyle {
                index: insp.index,
                style: style_val.clone(),
            }),
            theme,
            look,
            active_style == style_val.as_str(),
        );
    }
}

fn paint_studio_tabs(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
) {
    for &(tab, r) in &studio.tab_buttons {
        let active = model.studio_tab == tab;
        let target = ControlCentreTarget::Studio(StudioAction::SetTab(tab));
        let rad = r.h * 0.5;
        let fill = if active {
            rgba(theme.primary_container, 1.0)
        } else {
            color_alpha(rgba(theme.surface_container_high, 1.0), 0.65)
        };
        scene.round_rect(r.x, r.y, r.w, r.h, rad, fill);
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(r.x, r.y, r.w, r.h, rad, rgba(theme.on_surface, alpha * 0.5));
        }
        let ink = if active {
            rgba(theme.on_primary_container, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.92)
        };
        let icon_sz = look.dp(14.0).max(11.0);
        let text_sz = look.fs(10.5).max(8.5);
        draw_icon(
            scene,
            rect(r.x + look.dp(10.0), r.cy() - icon_sz * 0.5, icon_sz, icon_sz),
            tab.icon(),
            icon_sz,
            ink,
        );
        scene.text(
            r.x + look.dp(10.0) + icon_sz + look.dp(5.0),
            text_vcenter(r.cy(), text_sz),
            tab.label(),
            text_sz,
            if active { 650 } else { 520 },
            ink,
            FontFamily::Sans,
        );
    }
}

fn paint_blocks_drawer(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
) {
    for &(kind, r) in &studio.block_chips {
        let active = model.panel.block_visible(kind);
        let target = ControlCentreTarget::Studio(StudioAction::ToggleBlock(kind));
        let rad = look.rad(11.0).max(6.0);
        scene.outlined_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            1.0,
            if active {
                color_alpha(rgba(theme.secondary_container, 1.0), 0.9)
            } else {
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.5)
            },
            if active {
                color_alpha(rgba(theme.primary, 1.0), 0.55)
            } else {
                color_alpha(rgba(theme.outline_variant, 1.0), 0.35)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(r.x, r.y, r.w, r.h, rad, rgba(theme.on_surface, alpha * 0.45));
        }
        let icon_sz = look.dp(15.0).max(12.0);
        let ink = if active {
            rgba(theme.on_secondary_container, 1.0)
        } else {
            rgba(theme.on_surface_variant, 0.9)
        };
        draw_icon(
            scene,
            rect(r.x + look.dp(8.0), r.cy() - icon_sz * 0.5, icon_sz, icon_sz),
            if active { "check" } else { "add" },
            icon_sz,
            if active { rgba(theme.primary, 1.0) } else { ink },
        );
        let fs = look.fs(10.5).max(8.5);
        scene.text(
            r.x + look.dp(8.0) + icon_sz + look.dp(5.0),
            text_vcenter(r.cy(), fs),
            capped_text(kind.label(), r.w - icon_sz - look.dp(18.0), fs),
            fs,
            if active { 620 } else { 520 },
            ink,
            FontFamily::Sans,
        );
    }
}

fn paint_sliders_drawer(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
) {
    for &(role, r) in &studio.slider_chips {
        let active = model.panel.sliders.contains(&role);
        let label = match role {
            SliderRole::Brightness => "Brightness",
            SliderRole::Volume => "Volume",
            SliderRole::Mic => "Microphone",
        };
        paint_small_chip(
            scene,
            r,
            label,
            model,
            &ControlCentreTarget::Studio(StudioAction::ToggleSlider(role)),
            theme,
            look,
            active,
        );
    }
    let is_lie = model.panel.spot(ControlCentreBlockKind::Sliders).lie;
    for &(lie_opt, r) in &studio.slider_orient_chips {
        let label = if lie_opt {
            "Horizontal sliders"
        } else {
            "Standing sliders"
        };
        let target = model
            .panel
            .block_index(ControlCentreBlockKind::Sliders)
            .map(|i| ControlCentreTarget::Studio(StudioAction::ToggleLie(i)))
            .unwrap_or(ControlCentreTarget::Panel);
        paint_small_chip(scene, r, label, model, &target, theme, look, is_lie == lie_opt);
    }
}

fn paint_gauges_drawer(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
) {
    for &(role, r) in &studio.gauge_chips {
        let active = model.panel.gauges.contains(&role);
        let label = match role {
            GaugeRole::Cpu => "CPU",
            GaugeRole::Ram => "RAM",
            GaugeRole::Disk => "Disk",
            GaugeRole::Battery => "Battery",
        };
        paint_small_chip(
            scene,
            r,
            label,
            model,
            &ControlCentreTarget::Studio(StudioAction::ToggleGauge(role)),
            theme,
            look,
            active,
        );
    }
}

fn paint_custom_tile_editor(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    editor_layout: &StudioTileEditorLayout,
) {
    let Some(tile) = model.panel.tiles.get(editor_layout.tile_index) else {
        return;
    };
    let Some(editor) = model.studio_tile_editor.as_ref() else {
        return;
    };
    let card_r = look.rad(14.0).max(8.0);
    scene.outlined_round_rect(
        editor_layout.card.x,
        editor_layout.card.y,
        editor_layout.card.w,
        editor_layout.card.h,
        card_r,
        1.0,
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.78),
        color_alpha(rgba(theme.primary, 1.0), 0.4),
    );

    // Live Tile Preview Pill
    let pr = editor_layout.preview;
    scene.round_rect(
        pr.x,
        pr.y,
        pr.w,
        pr.h,
        look.rad(12.0).max(6.0),
        color_alpha(rgba(theme.primary_container, 1.0), 0.88),
    );
    let ico_sz = look.dp(20.0).max(14.0);
    let glyph = if tile.icon.trim().is_empty() {
        "star"
    } else {
        tile.icon.trim()
    };
    draw_icon(
        scene,
        rect(pr.x + look.dp(12.0), pr.cy() - ico_sz * 0.5, ico_sz, ico_sz),
        glyph,
        ico_sz,
        rgba(theme.on_primary_container, 1.0),
    );
    let prev_title = if tile.label.trim().is_empty() {
        "Custom tile"
    } else {
        tile.label.trim()
    };
    let p_fs = look.fs(12.0).max(10.0);
    scene.text(
        pr.x + look.dp(12.0) + ico_sz + look.dp(8.0),
        text_vcenter(pr.cy(), p_fs),
        capped_text(prev_title, pr.w - ico_sz - look.dp(96.0), p_fs),
        p_fs,
        650,
        rgba(theme.on_primary_container, 1.0),
        FontFamily::Sans,
    );
    let badge_fs = look.fs(9.5).max(8.0);
    scene.text_anchored(
        pr.right() - look.dp(12.0),
        text_vcenter(pr.cy(), badge_fs),
        "Live preview",
        badge_fs,
        550,
        rgba(theme.on_primary_container, 0.7),
        FontFamily::Sans,
        TextAnchor::End,
    );

    // Interactive Text Fields (with caret blink on the active field)
    let text_sz = look.fs(10.5).max(8.5);
    for &(field, fr) in &editor_layout.fields {
        let focused_field = editor.field == field;
        let frad = look.rad(8.0).max(4.0);
        scene.outlined_round_rect(
            fr.x,
            fr.y,
            fr.w,
            fr.h,
            frad,
            if focused_field { 1.6 } else { 1.0 },
            color_alpha(rgba(theme.surface_container_lowest, 1.0), 0.92),
            if focused_field {
                rgba(theme.primary, 1.0)
            } else {
                color_alpha(rgba(theme.outline_variant, 1.0), 0.55)
            },
        );
        let raw = match field {
            CustomTileField::Label => tile.label.as_str(),
            CustomTileField::Icon => tile.icon.as_str(),
            CustomTileField::OnCommand => tile.on_command.as_str(),
            CustomTileField::OffCommand => tile.off_command.as_str(),
            CustomTileField::StatusCommand => tile.status_command.as_str(),
        };
        let label_prefix = format!("{}: ", field.label());
        let pad_x = look.dp(8.0);
        let prefix_w = crate::render::paint::full_text_width(&label_prefix, text_sz, 0.0);
        scene.text(
            fr.x + pad_x,
            text_vcenter(fr.cy(), text_sz),
            label_prefix,
            text_sz,
            600,
            rgba(theme.primary, 0.85),
            FontFamily::Sans,
        );
        let val_x = fr.x + pad_x + prefix_w;
        let avail_w = (fr.right() - val_x - pad_x).max(16.0);
        let (display, col) = if raw.is_empty() {
            (field.placeholder(), rgba(theme.on_surface_variant, 0.5))
        } else {
            (raw, rgba(theme.on_surface, 1.0))
        };
        scene.text(
            val_x,
            text_vcenter(fr.cy(), text_sz),
            capped_text(display, avail_w, text_sz),
            text_sz,
            500,
            col,
            FontFamily::Sans,
        );
        if focused_field && model.caret_visible {
            let caret_byte = editor.cursor.min(raw.len());
            let before = &raw[..caret_byte];
            let cx = (val_x + crate::render::paint::full_text_width(before, text_sz, 0.0))
                .min(fr.right() - pad_x);
            let ch = (fr.h * 0.58).max(10.0);
            scene.round_rect(cx, fr.cy() - ch * 0.5, 1.6, ch, 0.8, rgba(theme.primary, 1.0));
        }
    }

    // Quick Material Icon Picker Chips
    for &(glyph, ir) in &editor_layout.icon_chips {
        let active = tile.icon.trim() == glyph;
        let target = ControlCentreTarget::Studio(StudioAction::PickCustomTileIcon(glyph));
        let irad = look.rad(7.0).max(4.0);
        scene.round_rect(
            ir.x,
            ir.y,
            ir.w,
            ir.h,
            irad,
            if active {
                rgba(theme.primary, 1.0)
            } else {
                color_alpha(rgba(theme.surface_container, 1.0), 0.9)
            },
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(ir.x, ir.y, ir.w, ir.h, irad, rgba(theme.on_surface, alpha * 0.45));
        }
        draw_icon(
            scene,
            ir,
            glyph,
            look.dp(15.0).max(11.0),
            if active {
                rgba(theme.on_primary, 1.0)
            } else {
                rgba(theme.on_surface, 0.9)
            },
        );
    }

    // Done button
    paint_small_chip(
        scene,
        editor_layout.done,
        "Done editing tile",
        model,
        &ControlCentreTarget::Studio(StudioAction::CloseCustomTileEditor),
        theme,
        look,
        true,
    );
}

pub fn paint_studio_tile_row(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    row: &StudioTileRowLayout,
) {
    let Some(tile) = model.panel.tiles.get(row.index) else {
        return;
    };
    let radius = look.rad(10.0).max(6.0);
    scene.round_rect(
        row.rect.x,
        row.rect.y,
        row.rect.w,
        row.rect.h,
        radius,
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.6),
    );
    let target = ControlCentreTarget::Studio(StudioAction::ToggleTileBig(row.index));
    if let Some(alpha) = target_state(model, &target) {
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            rgba(theme.on_surface, alpha * 0.4),
        );
    }
    let icon_sz = look.dp(15.0).max(12.0);
    let glyph = if tile.icon.trim().is_empty() {
        "star"
    } else {
        tile.icon.trim()
    };
    draw_icon(
        scene,
        rect(row.select.x + look.dp(8.0), row.rect.cy() - icon_sz * 0.5, icon_sz, icon_sz),
        glyph,
        icon_sz,
        rgba(theme.primary, 0.92),
    );
    let title_size = look.fs(10.5).max(8.5);
    let title = if tile.custom {
        format!("{} · custom", tile.label)
    } else {
        tile.label.clone()
    };
    scene.text(
        row.select.x + look.dp(8.0) + icon_sz + look.dp(6.0),
        text_vcenter(row.rect.cy(), title_size),
        capped_text(&title, (row.select.w - icon_sz - look.dp(18.0)).max(20.0), title_size),
        title_size,
        550,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    macro_rules! ctrl {
        ($r:expr, $g:expr, $a:expr $(,)?) => {{
            let target = ControlCentreTarget::Studio($a);
            paint_icon_button(scene, $r, "", Some($g), model, &target, theme, look);
        }};
    }
    if row.edit.w > 0.0 {
        ctrl!(row.edit, "edit", StudioAction::EditCustomTile(row.index));
    }
    ctrl!(row.up, "expand_less", StudioAction::MoveTileUp(row.index));
    ctrl!(row.down, "expand_more", StudioAction::MoveTileDown(row.index));
    paint_small_chip(
        scene,
        row.big,
        if tile.big { "Big" } else { "Small" },
        model,
        &ControlCentreTarget::Studio(StudioAction::ToggleTileBig(row.index)),
        theme,
        look,
        tile.big,
    );
    ctrl!(row.remove, "delete", StudioAction::RemoveTile(row.index));
}
