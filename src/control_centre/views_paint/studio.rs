// SPDX-License-Identifier: LicenseRef-Unknown
//! PanelStudio painting.

use super::super::{capped_text, StudioAction};
use super::controls::{paint_icon_button, paint_small_chip};
use super::*;

pub fn paint_studio(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
) {
    let Some(studio) = layout.subview.studio.as_ref() else {
        return;
    };
    let sub = &layout.subview;
    for (preset, rect) in &studio.preset_buttons {
        let target = ControlCentreTarget::Studio(StudioAction::Preset(*preset));
        paint_small_chip(
            scene,
            *rect,
            preset.label(),
            model,
            &target,
            theme,
            look,
            false,
        );
    }
    let reset_target = ControlCentreTarget::Studio(StudioAction::ResetLayout);
    paint_small_chip(
        scene,
        studio.reset,
        "Reset",
        model,
        &reset_target,
        theme,
        look,
        false,
    );

    let section_x = sub.header.x;
    let blocks_y = studio
        .preset_buttons
        .first()
        .map(|(_, r)| r.bottom() + look.dp(4.0))
        .unwrap_or(sub.body.y);
    scene.text(
        section_x + look.dp(4.0),
        blocks_y,
        "Blocks",
        look.fs(10.5).max(8.5),
        620,
        rgba(theme.primary, 1.0),
        FontFamily::Sans,
    );
    for row in &studio.block_rows {
        paint_studio_block_row(scene, model, theme, look, row);
    }
    for (kind, rect) in &studio.add_buttons {
        let target = ControlCentreTarget::Studio(StudioAction::AddBlock(*kind));
        paint_small_chip(
            scene,
            *rect,
            &format!("+ {}", kind.label()),
            model,
            &target,
            theme,
            look,
            false,
        );
    }
    let tiles_label_y = studio
        .tile_rows
        .first()
        .map(|row| row.rect.y - line_height(look.fs(10.5).max(8.5)) - look.dp(4.0))
        .unwrap_or(studio.add_tile.y);
    scene.text(
        section_x + look.dp(4.0),
        tiles_label_y,
        "Tiles",
        look.fs(10.5).max(8.5),
        620,
        rgba(theme.primary, 1.0),
        FontFamily::Sans,
    );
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
    scene.round_rect(
        studio.grid_rect.x,
        studio.grid_rect.y,
        studio.grid_rect.w,
        studio.grid_rect.h,
        look.rad(10.0).max(6.0),
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.5),
    );
    for (index, cell) in &studio.grid_cells {
        let Some(kind) = model.panel.blocks.get(*index).copied() else {
            continue;
        };
        let target = ControlCentreTarget::Studio(StudioAction::SelectBlock(*index));
        let selected = model.studio_selected == Some(*index);
        let fill = if selected {
            color_alpha(rgba(theme.primary, 1.0), 0.9)
        } else {
            color_alpha(rgba(theme.secondary_container, 1.0), 0.85)
        };
        scene.round_rect(
            cell.x + 1.0,
            cell.y + 1.0,
            cell.w - 2.0,
            cell.h - 2.0,
            look.rad(6.0).max(3.0),
            fill,
        );
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect(
                cell.x + 1.0,
                cell.y + 1.0,
                cell.w - 2.0,
                cell.h - 2.0,
                look.rad(6.0).max(3.0),
                rgba(theme.on_surface, alpha * 0.5),
            );
        }
        let label_size = look.fs(8.0).max(7.0);
        scene.text_anchored(
            cell.cx(),
            text_vcenter(cell.cy(), label_size),
            capped_text(kind.label(), cell.w - 4.0, label_size),
            label_size,
            600,
            if selected {
                rgba(theme.on_primary, 1.0)
            } else {
                rgba(theme.on_secondary_container, 1.0)
            },
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    scene.text(
        section_x + look.dp(4.0),
        studio.notice_y,
        model
            .studio_notice
            .as_deref()
            .map(|n| capped_text(n, sub.header.w - 8.0, look.fs(9.5).max(8.0)))
            .unwrap_or_else(|| "Changes save to bwliss/control_centre.json.".to_owned()),
        look.fs(9.5).max(8.0),
        500,
        rgba(theme.on_surface_variant, 0.85),
        FontFamily::Sans,
    );
}

pub fn paint_studio_block_row(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    row: &StudioBlockRowLayout,
) {
    let Some(kind) = model.panel.blocks.get(row.index).copied() else {
        return;
    };
    let selected = model.studio_selected == Some(row.index);
    let radius = look.rad(10.0).max(6.0);
    scene.round_rect(
        row.rect.x,
        row.rect.y,
        row.rect.w,
        row.rect.h,
        radius,
        if selected {
            color_alpha(rgba(theme.secondary_container, 1.0), 0.8)
        } else {
            color_alpha(rgba(theme.surface_container_high, 1.0), 0.55)
        },
    );
    let target_select = ControlCentreTarget::Studio(StudioAction::SelectBlock(row.index));
    if let Some(alpha) = target_state(model, &target_select) {
        scene.round_rect(
            row.rect.x,
            row.rect.y,
            row.rect.w,
            row.rect.h,
            radius,
            rgba(theme.on_surface, alpha * 0.5),
        );
    }
    focus_outline(scene, row.rect, &target_select, model, theme, radius);
    let icon_size = look.dp(16.0).max(12.0);
    draw_icon(
        scene,
        rect(
            row.select.x + look.dp(6.0),
            row.rect.cy() - icon_size * 0.5,
            icon_size,
            icon_size,
        ),
        kind.icon(),
        icon_size,
        rgba(theme.on_surface, 1.0),
    );
    let title_size = look.fs(10.5).max(8.5);
    let spot = model.panel.spot(kind);
    let meta = format!(
        "{}  ·  {}×{} @ {},{}",
        kind.label(),
        spot.w,
        spot.h,
        spot.x,
        spot.y
    );
    scene.text(
        row.select.x + look.dp(26.0),
        text_vcenter(row.rect.cy(), title_size),
        capped_text(&meta, row.select.w - look.dp(28.0), title_size),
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
    ctrl!(row.up, "expand_less", StudioAction::MoveBlockUp(row.index));
    ctrl!(
        row.down,
        "expand_more",
        StudioAction::MoveBlockDown(row.index),
    );
    ctrl!(row.remove, "delete", StudioAction::RemoveBlock(row.index),);
    if row.lie.w > 0.0 {
        let target = ControlCentreTarget::Studio(StudioAction::ToggleLie(row.index));
        paint_small_chip(
            scene,
            row.lie,
            if spot.lie { "Lie" } else { "Stand" },
            model,
            &target,
            theme,
            look,
            !spot.lie,
        );
    }
    ctrl!(
        row.left,
        "chevron_left",
        StudioAction::NudgeBlock {
            index: row.index,
            dx: -1,
            dy: 0,
        },
    );
    ctrl!(
        row.right,
        "chevron_right",
        StudioAction::NudgeBlock {
            index: row.index,
            dx: 1,
            dy: 0,
        },
    );
    ctrl!(
        row.grid_up,
        "expand_less",
        StudioAction::NudgeBlock {
            index: row.index,
            dx: 0,
            dy: -1,
        },
    );
    ctrl!(
        row.grid_down,
        "expand_more",
        StudioAction::NudgeBlock {
            index: row.index,
            dx: 0,
            dy: 1,
        },
    );
    ctrl!(
        row.grow,
        "add",
        StudioAction::ResizeBlock {
            index: row.index,
            dw: 1,
            dh: 0,
        },
    );
    ctrl!(
        row.shrink,
        "remove",
        StudioAction::ResizeBlock {
            index: row.index,
            dw: -1,
            dh: 0,
        },
    );
    ctrl!(
        row.taller,
        "add",
        StudioAction::ResizeBlock {
            index: row.index,
            dw: 0,
            dh: 1,
        },
    );
    ctrl!(
        row.shorter,
        "remove",
        StudioAction::ResizeBlock {
            index: row.index,
            dw: 0,
            dh: -1,
        },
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
        color_alpha(rgba(theme.surface_container_high, 1.0), 0.55),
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
    let title_size = look.fs(10.5).max(8.5);
    let title = format!(
        "{}  ·  {}  ·  {}",
        tile.label,
        tile.icon,
        if tile.big { "Big" } else { "Small" }
    );
    scene.text(
        row.select.x + look.dp(8.0),
        text_vcenter(row.rect.cy(), title_size),
        capped_text(&title, row.select.w - look.dp(10.0), title_size),
        title_size,
        500,
        rgba(theme.on_surface, 1.0),
        FontFamily::Sans,
    );
    macro_rules! ctrl {
        ($r:expr, $g:expr, $a:expr $(,)?) => {{
            let target = ControlCentreTarget::Studio($a);
            paint_icon_button(scene, $r, "", Some($g), model, &target, theme, look);
        }};
    }
    ctrl!(row.up, "expand_less", StudioAction::MoveTileUp(row.index));
    ctrl!(
        row.down,
        "expand_more",
        StudioAction::MoveTileDown(row.index),
    );
    ctrl!(
        row.big,
        if tile.big { "check" } else { "crop_square" },
        StudioAction::ToggleTileBig(row.index),
    );
    ctrl!(row.remove, "delete", StudioAction::RemoveTile(row.index),);
}
