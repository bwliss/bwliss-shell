// SPDX-License-Identifier: MPL-2.0
//! The live Control Centre with a selection layer and editing controls.

use super::super::{
    capped_text, ControlCentreAnim, ControlCentreBlockKind, CustomTileField, GaugeRole,
    PanelStudioLayout, SliderRole, StudioAction, StudioContextLayout, StudioInspectorLayout,
    StudioTab, StudioTileEditorLayout, StudioTileRowLayout,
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
    super::controls::paint_text_button(
        scene,
        studio.done,
        "Done",
        model,
        &ControlCentreTarget::Back,
        theme,
        look,
        true,
    );

    let mut preset_layout = model.panel.clone();
    for (preset, rect) in &studio.preset_buttons {
        let target = ControlCentreTarget::Studio(StudioAction::Preset(*preset));
        preset_layout.apply_preset(*preset);
        let active = !model.panel.blocks.is_empty()
            && model
                .panel
                .blocks
                .iter()
                .all(|kind| model.panel.spot(*kind) == preset_layout.spot(*kind));
        paint_small_chip(
            scene,
            *rect,
            preset.label(),
            model,
            &target,
            theme,
            look,
            active,
        );
    }
    paint_small_chip(
        scene,
        studio.cards_toggle,
        "Block backgrounds",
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

    paint_live_panel(scene, model, theme, look, studio, anim);

    paint_small_chip(
        scene,
        studio.library,
        "+ Add widgets",
        model,
        &ControlCentreTarget::Studio(StudioAction::ToggleLibrary),
        theme,
        look,
        model.studio_library,
    );
    let size = look.fs(10.5).max(8.0);
    let hint = model
        .studio_notice
        .as_deref()
        .filter(|notice| notice.starts_with("Could not"))
        .unwrap_or("Drag to move · Hover × to remove · Right-click to edit");
    let x = studio.library.right() + look.dp(10.0);
    scene.text(
        x,
        studio.notice_y,
        capped_text(hint, studio.body.right() - x, size),
        size,
        500,
        rgba(theme.on_surface_variant, 0.90),
        FontFamily::Sans,
    );
}

pub fn paint_studio_context_overlay(
    scene: &mut Scene,
    tile_list_scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) {
    if model.view != super::super::ControlCentreView::Studio
        || (!model.studio_library && model.studio_properties.is_none())
    {
        return;
    }
    let layout = super::super::control_centre_layout(model, look);
    let Some(studio) = layout.subview.studio.as_ref() else {
        return;
    };
    let Some(ctx) = studio.context.as_ref() else {
        return;
    };
    let panel = layout.panel;
    let open_t = anim.studio_context_alpha.clamp(0.05, 1.0);
    let mut ov = Scene::new([0.0; 4]);
    let p = ctx.panel;
    let radius = look.rad(20.0).max(12.0);
    ov.soft_shadow_round_rect(
        p.x,
        p.y + look.dp(4.0),
        p.w,
        p.h,
        radius,
        9.0,
        [0.0, 0.0, 0.0, 0.48],
    );
    ov.outlined_round_rect(
        p.x,
        p.y,
        p.w,
        p.h,
        radius,
        1.0,
        rgba(theme.surface_container, 1.0),
        rgba(theme.outline, 0.75),
    );
    let title = if model.studio_library {
        match model.studio_tab {
            StudioTab::Blocks => "Add widgets",
            StudioTab::Tiles => "Manage & custom tiles",
            StudioTab::Sliders => "Sliders",
            StudioTab::Gauges => "Gauges",
        }
    } else {
        "Widget properties"
    };
    let size = look.fs(13.0).max(10.0);
    ov.text(
        p.x + look.dp(14.0),
        text_vcenter(ctx.close.cy(), size),
        title,
        size,
        650,
        rgba(theme.on_surface, 1.0),
        FontFamily::Display,
    );
    paint_icon_button(
        &mut ov,
        ctx.close,
        "",
        Some("close"),
        model,
        &ControlCentreTarget::Studio(StudioAction::CloseTools),
        theme,
        look,
    );
    for &(tab, r) in &ctx.tab_buttons {
        let label = match tab {
            StudioTab::Blocks => "Widgets",
            StudioTab::Tiles => "Tiles",
            StudioTab::Sliders => "Sliders",
            StudioTab::Gauges => "Gauges",
        };
        paint_small_chip(
            &mut ov,
            r,
            label,
            model,
            &ControlCentreTarget::Studio(StudioAction::SetTab(tab)),
            theme,
            look,
            model.studio_tab == tab,
        );
    }
    if let Some(insp) = ctx.inspector.as_ref() {
        paint_studio_inspector(
            &mut ov,
            model,
            theme,
            look,
            insp,
            studio.height_rows(insp.index, look),
        );
    }

    match model.studio_tab {
        StudioTab::Blocks if model.studio_library => {
            paint_blocks_drawer(&mut ov, model, theme, look, ctx)
        }
        StudioTab::Blocks => {}
        StudioTab::Sliders => paint_sliders_drawer(&mut ov, model, theme, look, ctx),
        StudioTab::Gauges => paint_gauges_drawer(&mut ov, model, theme, look, ctx),
        StudioTab::Tiles => {
            if let Some(editor) = ctx.tile_editor.as_ref() {
                paint_custom_tile_editor(&mut ov, model, theme, look, editor);
            } else {
                let vp = ctx.tile_viewport;
                // Crisp hairline divider above the scrollable tile list.
                ov.round_rect(
                    vp.x,
                    vp.y - look.dp(4.0),
                    vp.w,
                    1.0,
                    0.5,
                    color_alpha(rgba(theme.outline_variant, 1.0), 0.35),
                );
                let mut list_scene = Scene::new([0.0; 4]);
                for row in &ctx.tile_rows {
                    if row.rect.bottom() < vp.y - 2.0 || row.rect.y > vp.bottom() + 2.0 {
                        continue;
                    }
                    paint_studio_tile_row(&mut list_scene, model, theme, look, row);
                }
                let lift_dy = (1.0 - open_t) * look.dp(8.0);
                let clip_y0 = vp.y.max(panel.y);
                let clip_y1 = vp.bottom().min(panel.bottom());
                tile_list_scene.append_transformed(&list_scene, (0.0, lift_dy), open_t);
                tile_list_scene.clip = Some([
                    vp.x.max(panel.x),
                    clip_y0,
                    (vp.right().min(panel.right()) - vp.x.max(panel.x)).max(0.0),
                    (clip_y1 - clip_y0).max(0.0),
                ]);

                // Animated Material 3 scrollbar beside the tile list when content overflows.
                if let Some(metrics) = ctx.tile_scrollbar {
                    glint::widgets::scrollbar_animated(
                        &mut ov,
                        metrics,
                        theme,
                        anim.studio_scrollbar_hover_t,
                        anim.studio_scrollbar_press_t,
                        look.dp(3.0).max(2.0),
                        look.dp(6.0).max(4.0),
                    );
                }

                // Hairline divider separating the scrollable list from [+ Custom tile].
                ov.round_rect(
                    vp.x,
                    vp.bottom() + look.dp(3.5),
                    vp.w,
                    1.0,
                    0.5,
                    color_alpha(rgba(theme.outline_variant, 1.0), 0.35),
                );

                for (index, label, r) in &ctx.restore_tiles {
                    paint_small_chip(
                        &mut ov,
                        *r,
                        label,
                        model,
                        &ControlCentreTarget::Studio(StudioAction::RestoreTile(*index)),
                        theme,
                        look,
                        false,
                    );
                }
                let add_target = ControlCentreTarget::Studio(StudioAction::AddCustomTile);
                let add_r = ctx.add_tile;
                let add_rad = look.rad(11.0).max(7.0);
                ov.outlined_round_rect(
                    add_r.x,
                    add_r.y,
                    add_r.w,
                    add_r.h,
                    add_rad,
                    1.0,
                    color_alpha(rgba(theme.primary_container, 1.0), 0.72),
                    color_alpha(rgba(theme.primary, 1.0), 0.45),
                );
                if let Some(alpha) = target_state(model, &add_target) {
                    ov.round_rect(
                        add_r.x,
                        add_r.y,
                        add_r.w,
                        add_r.h,
                        add_rad,
                        rgba(theme.primary, alpha * 0.65),
                    );
                }
                let lbl = "+ New custom tile";
                let lbl_sz = look.fs(11.5).max(9.5);
                ov.text_anchored(
                    add_r.cx(),
                    text_vcenter(add_r.cy(), lbl_sz),
                    lbl,
                    lbl_sz,
                    620,
                    rgba(theme.on_primary_container, 1.0),
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
    }
    scene.clip = Some([panel.x, panel.y, panel.w, panel.h]);
    let lift_dy = (1.0 - open_t) * look.dp(8.0);
    scene.append_transformed(&ov, (0.0, lift_dy), open_t);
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
    focus_outline(scene, r, target, model, theme, radius);
    let icon_size = look.dp(15.0).max(12.0);
    draw_icon(
        scene,
        r,
        glyph,
        icon_size,
        rgba(theme.on_surface, if enabled { 0.92 } else { 0.32 }),
    );
}

fn paint_live_panel(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &PanelStudioLayout,
    anim: &ControlCentreAnim,
) {
    let page = studio
        .draft
        .as_ref()
        .map_or(&*studio.preview, |draft| &*draft.page);
    super::super::paint_panel_shell(scene, page.panel, page.radius, theme, look);
    let actions_left = studio
        .header_buttons
        .first()
        .map_or(page.actions.x, |(_, _, r)| r.x);
    super::super::paint_main_header_title(scene, model, theme, look, page, actions_left);
    let quick_icon_size = look.dp(19.0).max(15.0);
    let badge_d = look.dp(14.0).clamp(12.0, 17.0);
    let badge_r = badge_d * 0.5;
    let badge_glyph_sz = look.dp(10.0).clamp(8.5, 12.0);
    for &(action, enabled, r) in &studio.header_buttons {
        let target = ControlCentreTarget::Studio(StudioAction::ToggleHeaderButton(action));
        let hovered = target_state(model, &target).is_some() || focused(model, &target);
        let is_power = action == super::super::QuickAction::PowerOff;
        let alpha = if enabled { 1.0 } else { 0.30 };
        let radius = r.h * 0.5;
        if is_power {
            scene.round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                radius,
                rgba(theme.secondary_container, alpha),
            );
        }
        if let Some(state_alpha) = target_state(model, &target) {
            let ink = if is_power {
                theme.on_secondary_container
            } else {
                theme.on_surface
            };
            scene.round_rect(r.x, r.y, r.w, r.h, radius, rgba(ink, state_alpha));
        }
        let fg = if is_power {
            rgba(theme.on_secondary_container, alpha)
        } else {
            rgba(theme.on_surface_variant, alpha)
        };
        draw_icon(scene, r, action.icon(), quick_icon_size, fg);
        if !enabled {
            let bx = r.right() - badge_r * 0.7;
            let by = r.y + badge_r * 0.7;
            scene.circle(bx, by, badge_r, rgba(theme.primary, 1.0));
            let br = Rect {
                x: bx - badge_r,
                y: by - badge_r,
                w: badge_d,
                h: badge_d,
            };
            draw_icon(scene, br, "add", badge_glyph_sz, rgba(theme.on_primary, 1.0));
        } else if hovered {
            let bx = r.right() - badge_r * 0.7;
            let by = r.y + badge_r * 0.7;
            scene.circle(bx, by, badge_r, rgba(theme.error, 1.0));
            let br = Rect {
                x: bx - badge_r,
                y: by - badge_r,
                w: badge_d,
                h: badge_d,
            };
            draw_icon(scene, br, "close", badge_glyph_sz, rgba(theme.on_error, 1.0));
        }
    }
    if page.custom.is_none() {
        // The legacy page can show an extra power row when supported.
        super::super::paint_power_block(scene, model, page, theme, look, anim);
    }
    let drag = model.studio_drag.as_ref().filter(|drag| drag.activated);
    // Animated dimmed destination ghost preview showing where the dragged widget will land.
    if anim.studio_ghost_alpha > 0.01 {
        if let Some([gx, gy, gw, gh]) = anim.studio_ghost_rect {
            let ga = anim.studio_ghost_alpha.clamp(0.0, 1.0);
            let scale = 0.94 + 0.06 * ga;
            let dw = gw * scale;
            let dh = gh * scale;
            let dx = gx + (gw - dw) * 0.5;
            let dy = gy + (gh - dh) * 0.5;
            let r_ghost = look.rad(16.0).min(dh * 0.5);
            scene.outlined_round_rect(
                dx,
                dy,
                dw,
                dh,
                r_ghost,
                2.0,
                color_alpha(rgba(theme.primary, 1.0), 0.14 * ga),
                color_alpha(rgba(theme.primary, 1.0), 0.85 * ga),
            );
        }
    }
    for (kind, target_rect) in studio.painted_cells(&model.panel) {
        let Some(index) = model.panel.block_index(kind) else {
            continue;
        };
        let is_dragged_move = drag.is_some_and(|d| d.index == index && !d.resizing);
        let [x, y, ..] = anim.studio_board.rect_for(kind as u64).unwrap_or([
            target_rect.x,
            target_rect.y,
            target_rect.w,
            target_rect.h,
        ]);
        let r = Rect {
            x,
            y,
            ..target_rect
        };
        let target = ControlCentreTarget::Studio(StudioAction::SelectBlock(index));
        let selected = drag.map_or(model.studio_selected == Some(index), |drag| {
            drag.index == index
        });
        let hot =
            drag.is_none() && (target_state(model, &target).is_some() || focused(model, &target));
        let lift = anim.studio_board.lift_for(kind as u64);
        let mut block = Scene::new([0.0; 4]);
        super::super::paint_main_blocks(&mut block, model, theme, look, anim, page, |item| {
            item == kind
        });
        let block_alpha = if is_dragged_move {
            0.28
        } else {
            1.0 - lift * 0.55
        };
        scene.append_transformed(&block, (x - target_rect.x, y - target_rect.y), block_alpha);
        let pad = look.dp(3.0);
        let radius = look.rad(17.0).min(r.h * 0.5);
        let alpha = if selected {
            0.95
        } else if hot {
            0.72
        } else {
            0.2
        };
        scene.outlined_round_rect(
            r.x - pad,
            r.y - pad,
            r.w + pad * 2.0,
            r.h + pad * 2.0,
            radius,
            if selected { 2.0 } else { 1.0 },
            rgba(theme.primary, lift * 0.10),
            rgba(theme.primary, alpha * (1.0 - 0.35 * lift)),
        );
        // Floating hover/selected controls: `×` remove (top-left), `edit` (top-right), resize (bottom-right).
        let badge_t = anim
            .studio_hover_badge(kind)
            .max(if selected && drag.is_none() { 1.0 } else { 0.0 });
        if badge_t > 0.02 && drag.is_none() {
            if model.panel.blocks.len() > 1 {
                let rem = super::super::studio::studio_remove_badge(r, look);
                let rem_hit = ControlCentreTarget::Studio(StudioAction::RemoveBlock(index));
                let rem_hot = model.hover_target.as_ref() == Some(&rem_hit);
                let rad = (rem.w * 0.5) * (0.45 + 0.55 * badge_t);
                scene.circle(
                    rem.cx(),
                    rem.cy(),
                    rad,
                    color_alpha(
                        rgba(
                            if rem_hot {
                                theme.error
                            } else {
                                theme.error_container
                            },
                            1.0,
                        ),
                        badge_t,
                    ),
                );
                if badge_t > 0.35 {
                    draw_icon(
                        scene,
                        rem,
                        "close",
                        (rem.w * 0.60) * badge_t,
                        color_alpha(
                            rgba(
                                if rem_hot {
                                    theme.on_error
                                } else {
                                    theme.on_error_container
                                },
                                1.0,
                            ),
                            badge_t,
                        ),
                    );
                }
            }
            let ed = super::super::studio::studio_edit_badge(r, look);
            let ed_hit = ControlCentreTarget::Studio(StudioAction::OpenProperties(index));
            let ed_hot = model.hover_target.as_ref() == Some(&ed_hit);
            let ed_rad = (ed.w * 0.5) * (0.45 + 0.55 * badge_t);
            scene.circle(
                ed.cx(),
                ed.cy(),
                ed_rad,
                color_alpha(
                    rgba(
                        if ed_hot {
                            theme.primary
                        } else {
                            theme.secondary_container
                        },
                        1.0,
                    ),
                    badge_t,
                ),
            );
            if badge_t > 0.35 {
                draw_icon(
                    scene,
                    ed,
                    "tune",
                    (ed.w * 0.58) * badge_t,
                    color_alpha(
                        rgba(
                            if ed_hot {
                                theme.on_primary
                            } else {
                                theme.on_secondary_container
                            },
                            1.0,
                        ),
                        badge_t,
                    ),
                );
            }
            let grip = super::super::studio_resize_grip(r, look);
            let g_rad = (grip.w * 0.5) * (0.45 + 0.55 * badge_t);
            scene.circle(
                grip.cx(),
                grip.cy(),
                g_rad,
                color_alpha(rgba(theme.primary, 1.0), badge_t),
            );
            if badge_t > 0.35 {
                draw_icon(
                    scene,
                    grip,
                    "south_east",
                    (grip.w * 0.62) * badge_t,
                    color_alpha(rgba(theme.on_primary, 1.0), badge_t),
                );
            }
        }
        // Floating W × H badge pill while resizing this widget.
        if let Some(d) = drag.filter(|d| d.resizing && d.index == index) {
            let spot = d
                .resize_target_spot()
                .unwrap_or_else(|| model.panel.spot(kind));
            let badge = format!("{} × {}", spot.w, spot.h);
            let b_fs = look.fs(11.0).max(9.0);
            let bw = (crate::render::paint::full_text_width(&badge, b_fs, 0.0) + look.dp(16.0))
                .max(look.dp(46.0));
            let bh = look.dp(24.0).max(20.0);
            let bx = (r.right() - bw).max(r.x);
            let by = (r.bottom() + look.dp(6.0)).min(page.panel.bottom() - bh);
            scene.round_rect(bx, by, bw, bh, bh * 0.5, rgba(theme.inverse_surface, 0.96));
            scene.text_anchored(
                bx + bw * 0.5,
                text_vcenter(by + bh * 0.5, b_fs),
                &badge,
                b_fs,
                650,
                rgba(theme.inverse_on_surface, 1.0),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

pub fn paint_studio_drag_overlay(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) {
    let Some(drag) = model
        .studio_drag
        .as_ref()
        .filter(|drag| drag.activated && !drag.resizing)
    else {
        return;
    };
    let layout = super::super::control_centre_layout(model, look);
    let Some(studio) = layout.subview.studio.as_ref() else {
        return;
    };
    let Some((_, source)) = studio
        .grid_cells
        .iter()
        .find(|(index, _)| *index == drag.index)
    else {
        return;
    };
    let floating = drag.floating_rect();
    let panel = layout.panel;
    scene.clip = Some([panel.x, panel.y, panel.w, panel.h]);
    let radius = look.rad(16.0);
    scene.soft_shadow_round_rect(
        floating.x,
        floating.y + 4.0,
        floating.w,
        floating.h,
        radius,
        10.0,
        [0.0, 0.0, 0.0, 0.25],
    );
    scene.outlined_round_rect(
        floating.x,
        floating.y,
        floating.w,
        floating.h,
        radius,
        1.5,
        rgba(theme.surface_container, 1.0),
        rgba(theme.primary, 1.0),
    );
    let kind = model.panel.blocks[drag.index];
    let mut block = Scene::new([0.0; 4]);
    super::super::paint_main_blocks(
        &mut block,
        model,
        theme,
        look,
        anim,
        &studio.preview,
        |block| block == kind,
    );
    scene.append_transformed(&block, (floating.x - source.x, floating.y - source.y), 1.0);
}

fn paint_studio_inspector(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    insp: &StudioInspectorLayout,
    rows: u16,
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
    let title_sz = look.fs(13.0).max(10.0);
    let title = kind.label();
    let left_edge = if insp.lie.w > 0.0 {
        insp.lie.x
    } else {
        insp.up.x
    };
    scene.text(
        insp.rect.x + pad + icon_sz + look.dp(6.0),
        text_vcenter(top_cy, title_sz),
        capped_text(
            title,
            (left_edge - insp.rect.x - pad - icon_sz - 12.0).max(20.0),
            title_sz,
        ),
        title_sz,
        620,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );

    if insp.lie.w > 0.0 {
        paint_small_chip(
            scene,
            insp.lie,
            if spot.lie { "Horizontal" } else { "Vertical" },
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
    let _ = rows;
    let size = look.fs(11.5).max(9.5);
    let (min_w, max_w, min_h, max_h) = super::super::PanelConfig::size_limits(kind, spot.lie);
    for (x, button, label, value, lo, hi) in [
        (insp.rect.x + pad, insp.shrink_w, "Width", spot.w, min_w, max_w),
        (insp.rect.cx() + pad, insp.shrink_h, "Height", spot.h, min_h, max_h),
    ] {
        let text = if button.x - x < look.dp(74.0) {
            format!("{label} {value}")
        } else {
            format!("{label} {value} ({lo}-{hi})")
        };
        scene.text(
            x,
            text_vcenter(button.cy(), size),
            text,
            size,
            560,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
    }
    ctrl!(
        insp.up,
        "expand_less",
        StudioAction::MoveBlockUp(insp.index)
    );
    ctrl!(
        insp.down,
        "expand_more",
        StudioAction::MoveBlockDown(insp.index)
    );
    ctrl!(
        insp.shrink_w,
        "remove",
        StudioAction::ResizeBlock {
            index: insp.index,
            dw: -1,
            dh: 0
        }
    );
    ctrl!(
        insp.grow_w,
        "add",
        StudioAction::ResizeBlock {
            index: insp.index,
            dw: 1,
            dh: 0
        }
    );
    ctrl!(
        insp.shrink_h,
        "remove",
        StudioAction::ResizeBlock {
            index: insp.index,
            dw: 0,
            dh: -1
        }
    );
    ctrl!(
        insp.grow_h,
        "add",
        StudioAction::ResizeBlock {
            index: insp.index,
            dw: 0,
            dh: 1
        }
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

fn paint_blocks_drawer(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &StudioContextLayout,
) {
    if studio.block_chips.is_empty() {
        let size = look.fs(11.0).max(9.0);
        scene.text(
            studio.drawer_rect.x,
            studio.drawer_rect.y,
            "All widgets are on the panel",
            size,
            500,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
    }
    for &(kind, r) in &studio.block_chips {
        let active = model.panel.block_visible(kind);
        let target = ControlCentreTarget::Studio(StudioAction::AddBlock(kind));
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
            scene.round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                rgba(theme.on_surface, alpha * 0.45),
            );
        }
        focus_outline(scene, r, &target, model, theme, rad);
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
            if active {
                rgba(theme.primary, 1.0)
            } else {
                ink
            },
        );
        let fs = look.fs(11.5).max(9.0);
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
    studio: &StudioContextLayout,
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
        paint_small_chip(
            scene,
            r,
            label,
            model,
            &target,
            theme,
            look,
            is_lie == lie_opt,
        );
    }
}

fn paint_gauges_drawer(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    studio: &StudioContextLayout,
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
    let text_sz = look.fs(11.5).max(9.0);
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
            scene.round_rect(
                cx,
                fr.cy() - ch * 0.5,
                1.6,
                ch,
                0.8,
                rgba(theme.primary, 1.0),
            );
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
            scene.round_rect(
                ir.x,
                ir.y,
                ir.w,
                ir.h,
                irad,
                rgba(theme.on_surface, alpha * 0.45),
            );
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
    let bg = if model.studio_selected_tile == Some(row.index) {
        rgba(theme.primary, 0.22)
    } else if tile.custom {
        color_alpha(rgba(theme.primary_container, 1.0), 0.36)
    } else {
        rgba(theme.surface_container_high, 0.62)
    };
    scene.round_rect(row.rect.x, row.rect.y, row.rect.w, row.rect.h, radius, bg);
    if tile.custom {
        scene.outlined_round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            1.0,
            [0.0; 4],
            color_alpha(rgba(theme.primary, 1.0), 0.32),
        );
    }
    let target = ControlCentreTarget::Studio(if tile.custom {
        StudioAction::EditCustomTile(row.index)
    } else {
        StudioAction::ToggleTileBig(row.index)
    });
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
        rect(
            row.select.x + look.dp(8.0),
            row.rect.cy() - icon_sz * 0.5,
            icon_sz,
            icon_sz,
        ),
        glyph,
        icon_sz,
        rgba(theme.primary, 0.92),
    );
    let title_size = look.fs(11.5).max(9.0);
    let title = if tile.custom {
        format!("{} · custom", tile.label)
    } else {
        tile.label.clone()
    };
    let text_x = row.select.x + look.dp(8.0) + icon_sz + look.dp(6.0);
    let dot_reserve = if tile.custom { look.dp(12.0) } else { 0.0 };
    scene.text(
        text_x,
        text_vcenter(row.rect.cy(), title_size),
        capped_text(
            &title,
            (row.select.right() - text_x - dot_reserve - look.dp(4.0)).max(20.0),
            title_size,
        ),
        title_size,
        if tile.custom { 620 } else { 550 },
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    if tile.custom {
        let wired = !tile.on_command.trim().is_empty() || !tile.off_command.trim().is_empty();
        scene.circle(
            row.select.right() - look.dp(6.0),
            row.rect.cy(),
            look.dp(3.0).max(2.5),
            if wired {
                rgba(theme.primary, 0.95)
            } else {
                rgba(theme.outline, 0.55)
            },
        );
    }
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
    ctrl!(
        row.down,
        "expand_more",
        StudioAction::MoveTileDown(row.index)
    );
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
    let rem_target = ControlCentreTarget::Studio(StudioAction::RemoveTile(row.index));
    let rem_hot = model.hover_target.as_ref() == Some(&rem_target);
    let rem_rad = row.remove.h * 0.5;
    if rem_hot {
        scene.round_rect(
            row.remove.x,
            row.remove.y,
            row.remove.w,
            row.remove.h,
            rem_rad,
            rgba(theme.error_container, 1.0),
        );
    }
    draw_icon(
        scene,
        row.remove,
        "delete",
        look.dp(15.0).max(12.0),
        rgba(
            if rem_hot {
                theme.on_error_container
            } else {
                theme.on_surface_variant
            },
            if rem_hot { 1.0 } else { 0.85 },
        ),
    );
}
