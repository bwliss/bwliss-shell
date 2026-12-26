// SPDX-License-Identifier: MPL-2.0
//! Shared colour, layout, hit-test and draw helpers.

use super::*;
use crate::render::icon_vcenter;

pub fn rgba(rgb: [u8; 3], alpha: f32) -> Rgba {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    ]
}

pub fn color_alpha(color: Rgba, alpha: f32) -> Rgba {
    with_alpha(color, (color[3] * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0))
}

pub fn glass_alpha(look: &LookConfig) -> f32 {
    if look.glass_alpha.is_finite() {
        look.glass_alpha.clamp(0.0, 1.0)
    } else {
        0.32
    }
}

pub fn finite_positive(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then_some(value)
}

pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * TEXT_CHAR_WIDTH
}

pub fn capped_text(text: &str, max_width: f32, size: f32) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    if text_width(text, size) <= max_width {
        return text.to_owned();
    }
    let char_w = (size * TEXT_CHAR_WIDTH).max(1.0);
    let max_chars = ((max_width / char_w).floor() as usize).max(1);
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub fn build_slider(row: Rect, look: &LookConfig, with_foot: bool) -> SliderLayout {
    // Lucid's CcLyingSlider (plain look): one Slider track spanning the row,
    // the icon inset inside it, and a foot button after it for volume.
    let spacing = look.dp(8.0).max(5.0);
    let bar_h = look.dp(38.0).max(16.0).min(row.h);
    let icon = Rect {
        x: row.x,
        y: row.y,
        w: bar_h + look.dp(16.0).max(8.0),
        h: row.h,
    };
    let foot = with_foot.then(|| {
        let foot_w = look.dp(50.0).max(32.0);
        Rect {
            x: row.right() - foot_w,
            y: row.cy() - bar_h * 0.5,
            w: foot_w,
            h: bar_h,
        }
    });
    let track_end = foot.map_or(row.right(), |foot_rect| foot_rect.x - spacing);
    let value = Rect {
        x: track_end,
        y: row.y,
        w: 0.0,
        h: row.h,
    };
    let track_x = row.x;
    let track_w = (track_end - track_x).max(20.0);
    let track = Rect {
        x: track_x,
        y: row.y,
        w: track_w,
        h: row.h,
    };
    let handle_r = look.dp(2.0);
    let bar_x = track.x + handle_r;
    let bar_w = (track.w - handle_r * 2.0).max(4.0);
    let bar = Rect {
        x: bar_x,
        y: track.cy() - bar_h * 0.5,
        w: bar_w,
        h: bar_h,
    };
    SliderLayout {
        row,
        icon,
        track,
        bar,
        value,
        foot,
    }
}

/// CcMedia's card look: 64dp cover inset 10dp, controls at the top right
/// (filled play between the skips), text beside the cover, and the wavy
/// progress under the text, 14dp up from the card's foot.
pub fn build_media_card(card: Rect, look: &LookConfig, enabled: bool) -> MediaLayout {
    let art_size = look
        .dp(64.0)
        .max(40.0)
        .min(card.h - look.dp(16.0).max(10.0));
    let art = Rect {
        x: card.x + look.dp(10.0).max(6.0),
        y: card.cy() - art_size * 0.5,
        w: art_size,
        h: art_size,
    };
    let play_size = look.dp(40.0).max(30.0);
    let side_size = look.dp(32.0).max(24.0);
    let icon_gap = look.dp(2.0).max(1.0);
    let controls_top = card.y + look.dp(12.0).max(8.0);
    let play_cy = controls_top + play_size * 0.5;
    let next = Rect {
        x: card.right() - look.dp(10.0).max(6.0) - side_size,
        y: play_cy - side_size * 0.5,
        w: side_size,
        h: side_size,
    };
    let play = Rect {
        x: next.x - icon_gap - play_size,
        y: controls_top,
        w: play_size,
        h: play_size,
    };
    let previous = Rect {
        x: play.x - icon_gap - side_size,
        y: play_cy - side_size * 0.5,
        w: side_size,
        h: side_size,
    };
    let text_x = art.right() + look.dp(12.0).max(8.0);
    let text_w = (previous.x - look.dp(8.0).max(4.0) - text_x).max(20.0);
    let progress_h = look.dp(3.0).max(2.0);
    let progress = Rect {
        x: text_x,
        y: card.bottom() - look.dp(14.0).max(8.0) - progress_h,
        w: (card.right() - look.dp(16.0).max(10.0) - text_x).max(20.0),
        h: progress_h,
    };
    MediaLayout {
        card,
        bg: card,
        art,
        art_radius: look.rad(16.0).max(10.0),
        text_x,
        text_w,
        previous,
        play,
        next,
        progress,
        enabled,
    }
}

pub fn build_big_tile(rect: Rect, look: &LookConfig) -> BigTileLayout {
    // Match CcBigTile.qml: 44dp bubble inset 10dp from the left, 22dp icon.
    let bubble_size = look.dp(44.0).max(28.0).min(rect.h - look.dp(16.0).max(8.0));
    let bubble = Rect {
        x: rect.x + look.dp(10.0).max(6.0),
        y: rect.cy() - bubble_size * 0.5,
        w: bubble_size,
        h: bubble_size,
    };
    let icon_size = look.dp(22.0).max(15.0).min(bubble_size);
    let icon = Rect {
        x: bubble.cx() - icon_size * 0.5,
        y: bubble.cy() - icon_size * 0.5,
        w: icon_size,
        h: icon_size,
    };
    let text_x = bubble.right() + look.dp(10.0).max(6.0);
    let text_w = (rect.right() - look.dp(28.0).max(16.0) - text_x).max(16.0);
    BigTileLayout {
        rect,
        bubble,
        icon,
        text_x,
        text_w,
    }
}

pub fn build_small_tile(cell: Rect, box_size: f32, look: &LookConfig) -> SmallTileLayout {
    let shape_size = box_size.min(cell.w).max(20.0);
    let shape_rect = Rect {
        x: cell.cx() - shape_size * 0.5,
        y: cell.y,
        w: shape_size,
        h: shape_size,
    };
    let icon_size = look.dp(22.0).max(15.0).min(shape_size);
    let icon = Rect {
        x: shape_rect.cx() - icon_size * 0.5,
        y: shape_rect.cy() - icon_size * 0.5,
        w: icon_size,
        h: icon_size,
    };
    SmallTileLayout {
        cell,
        shape_rect,
        icon,
    }
}

/// Computes the panel and every block's geometry. The panel hangs below the
/// System pill, centers on it, clamps inside the output and caps its width at
/// Lucid's 400 dp panel size.
pub fn control_centre_layout(model: &ControlCentreModel, look: &LookConfig) -> ControlCentreLayout {
    layout_at(model, look, model.view, None)
}

pub(super) fn main_page_width(model: &ControlCentreModel, look: &LookConfig) -> f32 {
    let screen_w = finite_positive(model.screen_w).unwrap_or(1280.0);
    let side = look.dp(17.0).max(8.0);
    let pad_x = look.dp(16.0).max(10.0);
    // Lucid's laid-out grid sizes the panel to the columns in use
    // (`gridPanelWidth`); the single column is capped at 400dp.
    let grid_cols = if model.panel.grid_laid_out() {
        let used = model.panel.grid_used_cols().len() as f32;
        let grid_w = used * look.dp(52.0) + (used - 1.0).max(0.0) * look.dp(12.0);
        let grid_panel_w = grid_w + pad_x * 2.0;
        (screen_w >= grid_panel_w + look.dp(34.0)).then_some(grid_panel_w)
    } else {
        None
    };
    grid_cols
        .unwrap_or_else(|| look.dp(PANEL_MAX_WIDTH))
        .min((screen_w - side * 2.0).max(220.0))
        .max(200.0)
}

/// Studio embeds the same main page at its own origin. The enclosing
/// viewport handles overflow, so the embedded page keeps its full height.
pub(super) fn layout_at(
    model: &ControlCentreModel,
    look: &LookConfig,
    view: ControlCentreView,
    preview_origin: Option<(f32, f32)>,
) -> ControlCentreLayout {
    let screen_w = finite_positive(model.screen_w).unwrap_or(1280.0);
    let screen_h = finite_positive(model.screen_h).unwrap_or(800.0);
    let side = look.dp(17.0).max(8.0);
    let margin_top = look.dp(8.0).max(6.0);
    let margin_bottom = look.dp(12.0).max(6.0);
    let pad_x = look.dp(16.0).max(10.0);
    let pad_y = look.dp(8.0).max(6.0);
    let gap = look.dp(12.0).max(6.0);
    let inner_gap = look.dp(8.0).max(4.0);
    let radius = look.rad(28.0).max(look.dp(16.0));
    let base_panel_w = if matches!(view, ControlCentreView::Main | ControlCentreView::Studio) {
        main_page_width(model, look)
    } else {
        look.dp(PANEL_MAX_WIDTH)
            .min((screen_w - side * 2.0).max(220.0))
    };
    let panel_w = if view == ControlCentreView::Studio {
        (base_panel_w + 2.0 * pad_x).min((screen_w - 2.0 * side).max(220.0))
    } else {
        base_panel_w
    };
    let content_w = (panel_w - pad_x * 2.0).max(160.0);

    let title_size = look.fs(16.0).max(12.5);
    let header_h = look.dp(52.0).max(42.0);
    let slider_row_h = look.dp(50.0).max(36.0);
    let sliders_pad = look.dp(2.0).max(0.0);
    let sliders_h = sliders_pad * 2.0 + slider_row_h * 2.0 + inner_gap;
    // Match CcBigTile.qml (64dp) and CcSmallTile.qml proportions.
    let big_h = look.dp(64.0).max(48.0);
    let small_box = look.dp(52.0).max(38.0);
    let small_label_size = look.fs(11.0).max(8.5);
    let small_tile_h = small_box + look.dp(4.0).max(2.0) + line_height(small_label_size);
    // CcMedia's card look is 84dp tall.
    let media_h = look.dp(84.0).max(72.0);
    let gauge_pad = look.dp(8.0).max(6.0);
    let gauge_gap = look.dp(6.0).max(4.0);
    let gauge_cell_w = ((content_w - gauge_pad * 2.0 - gauge_gap * 3.0) / 4.0).max(24.0);
    let ring = look.dp(42.0).max(30.0).min((gauge_cell_w - 4.0).max(24.0));
    let gauge_label_size = look.fs(11.5).max(9.0);
    let gauge_detail_size = look.fs(9.5).max(8.0);
    let gauge_text_h = line_height(gauge_label_size) + line_height(gauge_detail_size);
    let gauge_inner_h = ring + look.dp(3.0).max(2.0) + gauge_text_h;
    let gauges_h = gauge_pad * 2.0 + gauge_inner_h;

    // Only the old built-in column keeps the legacy painting; every other
    // configuration (Lucid defaults included) uses the configurable layout.
    let default_main = view == ControlCentreView::Main && model.panel.is_legacy_layout();
    let power_profiles = model.active_power_profiles();
    let power_block_h = if default_main && power_profiles.len() > 1 {
        look.dp(26.0) + look.dp(48.0)
    } else {
        0.0
    };
    let content_h = if view == ControlCentreView::Main {
        if default_main {
            pad_y
                + pad_x
                + header_h
                + look.dp(4.)
                + sliders_h
                + gap
                + big_h
                + gap
                + small_tile_h
                + gap
                + media_h
                + gap
                + gauges_h
                + if power_block_h > 0.0 {
                    gap + power_block_h
                } else {
                    0.0
                }
        } else {
            let probe = views::build_custom_main(model, look, 0.0, 0.0, content_w);
            pad_y + pad_x + header_h + look.dp(4.) + probe.height
        }
    } else {
        let probe = views::build_subview(model, look, 0.0, 0.0, content_w, None);
        pad_y + pad_x + probe.height
    };

    let max_scroll = if preview_origin.is_none() {
        (content_h - (screen_h - margin_top - margin_bottom).max(1.0)).max(0.0)
    } else {
        0.0
    };
    let content_h = content_h - max_scroll;
    let scroll = model.scroll.clamp(0.0, max_scroll);
    let desired_x = match model.anchor {
        Some(anchor) => anchor.cx() - panel_w * 0.5,
        None => (screen_w - panel_w) * 0.5,
    };
    let max_x = (screen_w - side - panel_w).max(side);
    let panel_x = desired_x.clamp(side, max_x.max(side));
    let desired_y = match model.anchor {
        Some(anchor) if look.bar.position == "bottom" => {
            anchor.y - look.dp(8.0).max(6.0) - content_h
        }
        Some(anchor) => anchor.bottom() + look.dp(8.0).max(6.0),
        None => margin_top,
    };
    let max_y = (screen_h - margin_bottom - content_h).max(margin_top);
    let panel_y = desired_y.clamp(margin_top, max_y.max(margin_top));
    let (panel_x, panel_y) = preview_origin.unwrap_or((panel_x, panel_y));
    let panel = Rect {
        x: panel_x,
        y: panel_y,
        w: panel_w,
        h: content_h,
    };

    let content_x = panel.x + pad_x;
    let header = Rect {
        x: content_x,
        y: panel.y + pad_y - scroll,
        w: content_w,
        h: header_h,
    };
    let hdr_btn = look.dp(34.0).min(header_h);
    let hdr_gap = look.dp(2.0);
    // Header buttons follow Lucid's systemHeaderButtons order.
    let mut quick_actions: Vec<QuickAction> = look
        .system_header_buttons
        .split(',')
        .filter_map(|token| match token.trim() {
            "edit" => Some(QuickAction::Edit),
            "settings" => Some(QuickAction::Configure),
            "lock" => Some(QuickAction::Lock),
            "suspend" => Some(QuickAction::Suspend),
            "power" => Some(QuickAction::PowerOff),
            _ => None,
        })
        .collect();
    if quick_actions.is_empty() {
        quick_actions = QUICK_ACTIONS.to_vec();
    }
    let quick_count = quick_actions.len().max(1) as f32;
    let actions = Rect {
        x: header.right() - (hdr_btn * quick_count + hdr_gap * (quick_count - 1.0)),
        y: header.cy() - hdr_btn * 0.5,
        w: hdr_btn * quick_count + hdr_gap * (quick_count - 1.0),
        h: hdr_btn,
    };
    let quick = quick_actions
        .iter()
        .enumerate()
        .map(|(index, action)| QuickActionLayout {
            action: *action,
            rect: Rect {
                x: actions.x + index as f32 * (hdr_btn + hdr_gap),
                y: actions.y,
                w: hdr_btn,
                h: hdr_btn,
            },
        })
        .collect::<Vec<_>>();
    // Lucid dismisses the panel via outside click or Escape rather than a close button.
    let close = Rect {
        x: actions.x,
        y: header.cy(),
        w: 0.0,
        h: 0.0,
    };
    let title_x = header.x + look.dp(4.0);
    let title_y = text_vcenter(
        header.cy()
            - if model.uptime.is_empty() {
                0.
            } else {
                look.dp(9.)
            },
        title_size,
    );

    let mut cursor_y = header.bottom() + look.dp(4.);

    let sliders_card = Rect {
        x: content_x,
        y: cursor_y,
        w: content_w,
        h: sliders_h,
    };
    let row_x = sliders_card.x + sliders_pad;
    let row_w = (content_w - sliders_pad * 2.0).max(60.0);
    let brightness_row = Rect {
        x: row_x,
        y: sliders_card.y + sliders_pad,
        w: row_w,
        h: slider_row_h,
    };
    let volume_row = Rect {
        x: row_x,
        y: brightness_row.bottom() + inner_gap,
        w: row_w,
        h: slider_row_h,
    };
    let brightness = build_slider(brightness_row, look, false);
    let volume = build_slider(volume_row, look, true);
    cursor_y = sliders_card.bottom() + gap;

    let bigtiles = Rect {
        x: content_x,
        y: cursor_y,
        w: content_w,
        h: big_h,
    };
    let tile_w = ((content_w - inner_gap) * 0.5).max(40.0);
    let wifi_rect = Rect {
        x: content_x,
        y: bigtiles.y,
        w: tile_w,
        h: big_h,
    };
    let bluetooth_rect = Rect {
        x: wifi_rect.right() + inner_gap,
        y: bigtiles.y,
        w: (content_w - tile_w - inner_gap).max(40.0),
        h: big_h,
    };
    let wifi = build_big_tile(wifi_rect, look);
    let bluetooth = build_big_tile(bluetooth_rect, look);
    cursor_y = bigtiles.bottom() + gap;

    let tiles = Rect {
        x: content_x,
        y: cursor_y,
        w: content_w,
        h: small_tile_h,
    };
    let cell_w = ((content_w - inner_gap * 2.0) / 3.0).max(24.0);
    let dnd_cell = Rect {
        x: content_x,
        y: tiles.y,
        w: cell_w,
        h: small_tile_h,
    };
    let mic_cell = Rect {
        x: dnd_cell.right() + inner_gap,
        y: tiles.y,
        w: cell_w,
        h: small_tile_h,
    };
    let sound_cell = Rect {
        x: mic_cell.right() + inner_gap,
        y: tiles.y,
        w: (content_x + content_w - (mic_cell.right() + inner_gap)).max(24.0),
        h: small_tile_h,
    };
    let dnd = build_small_tile(dnd_cell, small_box, look);
    let mic_tile = build_small_tile(mic_cell, small_box, look);
    let sound_tile = build_small_tile(sound_cell, small_box, look);
    cursor_y = tiles.bottom() + gap;

    let card = Rect {
        x: content_x,
        y: cursor_y,
        w: content_w,
        h: media_h,
    };
    let media = build_media_card(card, look, model.media.is_some());
    cursor_y = card.bottom() + gap;

    let gauges = Rect {
        x: content_x,
        y: cursor_y,
        w: content_w,
        h: gauges_h,
    };
    let gauge_cell_h = gauges_h - gauge_pad * 2.0;
    let gauge_rect = |index: usize| GaugeLayout {
        cell: {
            let cell = Rect {
                x: content_x + gauge_pad + index as f32 * (gauge_cell_w + gauge_gap),
                y: gauges.y + gauge_pad,
                w: gauge_cell_w,
                h: gauge_cell_h,
            };
            cell
        },
        ring: {
            let cell_x = content_x + gauge_pad + index as f32 * (gauge_cell_w + gauge_gap);
            let cell_cx = cell_x + gauge_cell_w * 0.5;
            Rect {
                x: cell_cx - ring * 0.5,
                y: gauges.y + gauge_pad,
                w: ring,
                h: ring,
            }
        },
    };
    let gauges_layout = [gauge_rect(0), gauge_rect(1), gauge_rect(2), gauge_rect(3)];

    let (power_head, power_profile_buttons) = if power_block_h > 0.0 {
        let head_y = gauges.bottom() + gap;
        let head_h = look.dp(26.0);
        let btn_y = head_y + head_h;
        let btn_h = look.dp(48.0);
        let btn_gap = look.dp(4.0).max(2.0);
        let count = power_profiles.len().max(1) as f32;
        let btn_w = ((content_w - btn_gap * (count - 1.0)) / count).max(24.0);
        let buttons = power_profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                (
                    *profile,
                    Rect {
                        x: content_x + index as f32 * (btn_w + btn_gap),
                        y: btn_y,
                        w: btn_w,
                        h: btn_h,
                    },
                )
            })
            .collect();
        (
            Some(Rect {
                x: content_x,
                y: head_y,
                w: content_w,
                h: head_h,
            }),
            buttons,
        )
    } else {
        (None, Vec::new())
    };

    let subview = if view != ControlCentreView::Main {
        views::build_subview(
            model,
            look,
            content_x,
            panel.y + pad_y - scroll,
            content_w,
            Some(panel),
        )
    } else {
        SubviewLayout::default()
    };
    let custom = if view == ControlCentreView::Main && !default_main {
        let y = header.bottom() + look.dp(4.);
        Some(views::build_custom_main(
            model, look, content_x, y, content_w,
        ))
    } else {
        None
    };

    ControlCentreLayout {
        panel,
        max_scroll,
        radius,
        pad: pad_x,
        header,
        title_x,
        title_y,
        close,
        sliders_card,
        brightness,
        volume,
        bigtiles,
        wifi,
        bluetooth,
        tiles,
        dnd,
        mic_tile,
        sound_tile,
        media,
        gauges,
        gauges_layout,
        power_head,
        power_profile_buttons,
        actions,
        quick,
        view,
        subview,
        custom,
    }
}

/// Routes a pointer in output logical pixels to a control-centre target.
pub fn hit_control_centre(layout: &ControlCentreLayout, x: f32, y: f32) -> ControlCentreHit {
    if !layout.panel.contains(x, y) {
        return ControlCentreHit::Outside;
    }
    if layout.close.contains(x, y) {
        return ControlCentreHit::Close;
    }
    for (kind, slider) in [
        (SliderKind::Brightness, &layout.brightness),
        (SliderKind::Volume, &layout.volume),
    ] {
        if slider.track.contains(x, y) {
            return ControlCentreHit::Slider(kind);
        }
    }
    if layout.wifi.rect.contains(x, y) {
        return ControlCentreHit::Tile(ControlTile::Wifi);
    }
    if layout.bluetooth.rect.contains(x, y) {
        return ControlCentreHit::Tile(ControlTile::Bluetooth);
    }
    if layout.dnd.cell.contains(x, y) {
        return ControlCentreHit::Tile(ControlTile::Dnd);
    }
    if layout.mic_tile.cell.contains(x, y) {
        return ControlCentreHit::Tile(ControlTile::Mic);
    }
    if layout.sound_tile.cell.contains(x, y) {
        return ControlCentreHit::Tile(ControlTile::Sound);
    }
    if layout.media.enabled {
        if layout.media.play.contains(x, y) {
            return ControlCentreHit::MediaPlayPause;
        }
        if layout.media.previous.contains(x, y) {
            return ControlCentreHit::MediaPrevious;
        }
        if layout.media.next.contains(x, y) {
            return ControlCentreHit::MediaNext;
        }
        let hit_half = (layout.media.progress.h * 2.75).max(10.0);
        if layout.media.progress.w > 4.0
            && x >= layout.media.progress.x
            && x <= layout.media.progress.right()
            && (y - layout.media.progress.cy()).abs() <= hit_half
        {
            return ControlCentreHit::MediaSeek;
        }
    }
    for quick in &layout.quick {
        if quick.rect.contains(x, y) {
            return ControlCentreHit::Quick(quick.action);
        }
    }
    if layout.panel.contains(x, y) {
        ControlCentreHit::Panel
    } else {
        ControlCentreHit::Outside
    }
}

/// Maps an x coordinate over a slider's bar to a 0..=100 percentage.
pub fn slider_value_at(layout: &ControlCentreLayout, kind: SliderKind, x: f32) -> u8 {
    let slider = match kind {
        SliderKind::Brightness => &layout.brightness,
        SliderKind::Volume => &layout.volume,
    };
    let progress = ((x - slider.bar.x) / slider.bar.w.max(1.0)).clamp(0.0, 1.0);
    (progress * 100.0).round().clamp(0.0, 100.0) as u8
}

pub fn lit_shape(key: &str) -> MaterialShape {
    const SHAPES: [MaterialShape; 4] = [
        MaterialShape::Cookie9Sided,
        MaterialShape::Clover4Leaf,
        MaterialShape::Sunny,
        MaterialShape::Flower,
    ];
    let mut hash = 0u32;
    for ch in key.chars() {
        hash = (hash.wrapping_mul(31).wrapping_add(ch as u32)) % 997;
    }
    SHAPES[(hash % SHAPES.len() as u32) as usize]
}

pub fn tile_shapes_enabled(model: &ControlCentreModel, block: &str) -> bool {
    model
        .panel
        .block_styles
        .get(block)
        .is_some_and(|look| look == "shapes")
}

pub fn draw_shape_morph_tile(
    scene: &mut Scene,
    rect: Rect,
    key: &str,
    checked: bool,
    fill: Rgba,
    shapes_enabled: bool,
    checked_radius: f32,
) {
    glint::controls::paint_shape_toggle(
        scene,
        rect,
        if checked { 1.0 } else { 0.0 },
        MaterialShape::Circle,
        lit_shape(key),
        fill,
        checked_radius,
        shapes_enabled,
    );
}

pub fn state_layer(model: &ControlCentreModel, hit: ControlCentreHit) -> Option<f32> {
    if model.pressed == Some(hit) {
        Some(STATE_PRESSED)
    } else if model.hover == Some(hit) {
        Some(STATE_HOVER)
    } else {
        None
    }
}

pub fn draw_icon(scene: &mut Scene, rect: Rect, glyph: &str, size: f32, color: Rgba) {
    scene.text_anchored(
        rect.cx(),
        icon_vcenter(rect.cy(), size),
        glyph,
        size,
        400,
        color,
        FontFamily::Icons,
        TextAnchor::Center,
    );
}

pub fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

pub fn cc_step(value: &mut f32, target: f32, dt: f32, duration_secs: f32) -> bool {
    if (*value - target).abs() <= 0.001 {
        *value = target;
        return false;
    }
    if duration_secs <= 0.0 {
        *value = target;
        return true;
    }
    let alpha = 1.0 - (-dt.max(0.0) * (5.0 / duration_secs)).exp();
    *value += (target - *value) * alpha;
    if (*value - target).abs() <= 0.001 {
        *value = target;
    }
    true
}
