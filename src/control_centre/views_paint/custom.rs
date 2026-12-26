// SPDX-License-Identifier: MPL-2.0
//! Custom main layout painting.

use super::super::views;
use super::super::{capped_text, text_width, tile_shapes_enabled, BigTileLayout, SmallTileLayout};
use super::*;
use super::{
    sliders::{paint_generic_horizontal_slider, paint_vertical_slider},
    weather::{paint_agenda_block, paint_network_stats, paint_weather_block},
};

pub fn paint_custom_main(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
    includes: impl Fn(ControlCentreBlockKind) -> bool,
) {
    let Some(custom) = layout.custom.as_ref() else {
        return;
    };
    let readings = gauge_readings(model);
    for block in custom.blocks.iter().filter(|block| includes(block.kind)) {
        let carded = model.panel.cards
            || matches!(
                block.kind,
                ControlCentreBlockKind::Media
                    | ControlCentreBlockKind::Gauges
                    | ControlCentreBlockKind::Weather
                    | ControlCentreBlockKind::Network
                    | ControlCentreBlockKind::Power
                    | ControlCentreBlockKind::Agenda
            );
        // The media card paints its own background (over the whole grid
        // box when stretched); every other carded block gets CcBlock's
        // card behind its padded content.
        if carded && block.kind != ControlCentreBlockKind::Media {
            scene.round_rect(
                block.rect.x,
                block.rect.y,
                block.rect.w,
                block.rect.h,
                look.rad(20.0).max(12.0),
                color_alpha(rgba(theme.surface_container_high, 1.0), 0.68),
            );
        }
        match block.kind {
            ControlCentreBlockKind::Sliders => {
                paint_custom_sliders(scene, model, theme, look, block, anim)
            }
            ControlCentreBlockKind::BigTiles => {
                for (tile, big_layout) in &block.big_tiles {
                    paint_tile(scene, model, anim, theme, look, tile, Some(big_layout), None);
                }
            }
            ControlCentreBlockKind::Tiles => {
                for (tile, small_layout) in &block.small_tiles {
                    paint_tile(scene, model, anim, theme, look, tile, None, Some(small_layout));
                }
            }
            ControlCentreBlockKind::Media => {
                if let Some(media) = block.media.as_ref() {
                    draw_media(scene, model, anim, media, theme, look);
                }
            }
            ControlCentreBlockKind::Gauges => {
                for (i, role) in model.panel.gauges.iter().enumerate() {
                    let Some(gauge_layout) = block.gauges.get(i) else {
                        continue;
                    };
                    let reading = &readings[role_index(*role)];
                    paint_gauge(scene, gauge_layout, reading, model, theme, look);
                }
            }
            ControlCentreBlockKind::Weather => {
                paint_block_surface(
                    scene,
                    model,
                    theme,
                    look,
                    block,
                    ControlCentreBlockKind::Weather,
                );
                paint_weather_block(
                    scene,
                    model,
                    block.sub_rect,
                    theme,
                    look,
                    look.units_is_metric(),
                );
            }
            ControlCentreBlockKind::Network => {
                paint_block_surface(
                    scene,
                    model,
                    theme,
                    look,
                    block,
                    ControlCentreBlockKind::Network,
                );
                paint_network_stats(scene, model, block.sub_rect, theme, look);
            }
            ControlCentreBlockKind::Power => {
                paint_block_surface(
                    scene,
                    model,
                    theme,
                    look,
                    block,
                    ControlCentreBlockKind::Power,
                );
                paint_power_buttons(scene, model, block, theme, look, anim);
            }
            ControlCentreBlockKind::Agenda => {
                paint_block_surface(
                    scene,
                    model,
                    theme,
                    look,
                    block,
                    ControlCentreBlockKind::Agenda,
                );
                paint_agenda_block(scene, model, block.sub_rect, theme, look, false);
            }
        }
    }
}

pub fn paint_block_surface(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    block: &CustomBlockLayout,
    kind: ControlCentreBlockKind,
) {
    let target = ControlCentreTarget::MainBlock(kind);
    if let Some(alpha) = target_state(model, &target) {
        scene.round_rect(
            block.rect.x,
            block.rect.y,
            block.rect.w,
            block.rect.h,
            look.rad(20.0).max(12.0),
            rgba(theme.on_surface, alpha * 0.4),
        );
    }
    focus_outline(
        scene,
        block.rect,
        &target,
        model,
        theme,
        look.rad(20.0).max(12.0),
    );
}

pub fn paint_custom_sliders(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    block: &CustomBlockLayout,
    anim: &ControlCentreAnim,
) {
    for entry in &block.sliders {
        let percent = model.slider_value(entry.slider).unwrap_or(0);
        let muted = model.slider_is_muted(entry.slider).unwrap_or(false);
        let glyph = slider_glyph(model, entry.slider, percent, muted);
        if entry.vertical {
            paint_vertical_slider(
                scene, model, anim, theme, look, entry, percent, muted, glyph,
            );
        } else if let Some(kind) = entry.slider.as_kind() {
            draw_slider(
                scene,
                model,
                anim,
                &entry.layout,
                kind,
                percent,
                muted,
                theme,
                look,
            );
            focus_outline(
                scene,
                entry.layout.row,
                &ControlCentreTarget::Slider(entry.slider),
                model,
                theme,
                look.rad(10.0).max(6.0),
            );
        } else {
            paint_generic_horizontal_slider(
                scene,
                model,
                anim,
                theme,
                look,
                &entry.layout,
                entry.slider,
                percent,
                muted,
                glyph,
            );
        }
    }
}

pub fn role_index(role: GaugeRole) -> usize {
    match role {
        GaugeRole::Cpu => 0,
        GaugeRole::Ram => 1,
        GaugeRole::Disk => 2,
        GaugeRole::Battery => 3,
    }
}

pub fn slider_glyph(
    model: &ControlCentreModel,
    slider: ControlCentreSlider,
    percent: u8,
    muted: bool,
) -> &'static str {
    match slider {
        ControlCentreSlider::Volume => {
            if muted || percent == 0 {
                "volume_off"
            } else if percent < 50 {
                "volume_down"
            } else {
                "volume_up"
            }
        }
        ControlCentreSlider::Mic => {
            if muted {
                "mic_off"
            } else {
                "mic"
            }
        }
        ControlCentreSlider::Brightness => {
            if percent < 34 {
                "brightness_low"
            } else if percent < 67 {
                "brightness_medium"
            } else {
                "brightness_high"
            }
        }
        ControlCentreSlider::NightLightTemperature => {
            if model.night_light_active {
                "nightlight"
            } else {
                "bedtime"
            }
        }
        ControlCentreSlider::Sink(index) => model
            .audio_outputs
            .get(index)
            .map(|s| s.glyph())
            .unwrap_or("speaker"),
        ControlCentreSlider::Stream(index) => model
            .audio_streams
            .get(index)
            .map(|s| s.glyph())
            .unwrap_or(if muted { "volume_off" } else { "volume_up" }),
    }
}

pub struct TileVisual {
    label: String,
    glyph: String,
    checked: bool,
    subtitle: String,
    has_page: bool,
}

pub fn tile_visual(model: &ControlCentreModel, tile: &CustomTileLayout) -> TileVisual {
    let Some(config) = model.panel.tiles.get(tile.tile_index) else {
        return TileVisual {
            label: String::new(),
            glyph: "star".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        };
    };
    if config.custom {
        return TileVisual {
            label: config.label.clone(),
            glyph: if config.icon.trim().is_empty() {
                "star".to_owned()
            } else {
                config.icon.clone()
            },
            checked: model
                .custom_tile_states
                .get(tile.tile_index)
                .copied()
                .unwrap_or(false),
            subtitle: String::new(),
            has_page: false,
        };
    }
    match config.key.as_str() {
        "wifi" => {
            let checked = model.wifi_checked();
            let glyph = if model.wifi_wired {
                "lan"
            } else if !checked {
                "signal_wifi_off"
            } else if model.wifi_label.trim().is_empty() {
                "signal_wifi_0_bar"
            } else {
                "wifi"
            };
            TileVisual {
                label: if model.wifi_wired {
                    "Ethernet".to_owned()
                } else {
                    "Wi-Fi".to_owned()
                },
                glyph: glyph.to_owned(),
                checked,
                subtitle: model.wifi_subtitle(),
                has_page: true,
            }
        }
        "bluetooth" => {
            let checked = model.bluetooth_checked();
            let glyph = if !checked {
                "bluetooth_disabled"
            } else if model.bluetooth_connected > 0 {
                "bluetooth_connected"
            } else {
                "bluetooth"
            };
            TileVisual {
                label: "Bluetooth".to_owned(),
                glyph: glyph.to_owned(),
                checked,
                subtitle: model.bluetooth_subtitle(),
                has_page: true,
            }
        }
        "dnd" => TileVisual {
            label: if tile.big {
                "Do not disturb".to_owned()
            } else {
                "Silence".to_owned()
            },
            glyph: if model.dnd {
                "notifications_off".to_owned()
            } else {
                "notifications".to_owned()
            },
            checked: model.dnd,
            subtitle: if model.dnd { "Silenced" } else { "Off" }.to_owned(),
            has_page: false,
        },
        "mic" => TileVisual {
            label: if tile.big {
                "Microphone".to_owned()
            } else {
                "Mic".to_owned()
            },
            glyph: if model.mic_muted { "mic_off" } else { "mic" }.to_owned(),
            checked: !model.mic_muted,
            subtitle: if model.mic_muted { "Muted" } else { "On" }.to_owned(),
            has_page: false,
        },
        "sound" => TileVisual {
            label: "Sound".to_owned(),
            glyph: if model.volume_muted {
                "volume_off"
            } else {
                "volume_up"
            }
            .to_owned(),
            checked: !model.volume_muted,
            subtitle: if model.volume_muted { "Muted" } else { "On" }.to_owned(),
            has_page: false,
        },
        "profile" => TileVisual {
            label: "Power profile".to_owned(),
            glyph: model.power_profile.symbol().to_owned(),
            checked: model.power_profile != PowerProfile::Balanced,
            subtitle: model.power_profile.name().to_owned(),
            has_page: true,
        },
        "awake" => TileVisual {
            label: if tile.big {
                "Stay awake".to_owned()
            } else {
                "Awake".to_owned()
            },
            glyph: "coffee".to_owned(),
            checked: model.keep_awake,
            subtitle: if model.keep_awake {
                "Staying awake".to_owned()
            } else {
                "Idle allowed".to_owned()
            },
            has_page: false,
        },
        "dark" => TileVisual {
            label: if tile.big {
                "Dark mode".to_owned()
            } else {
                "Dark".to_owned()
            },
            glyph: "dark_mode".to_owned(),
            checked: model.dark_mode,
            subtitle: if model.dark_mode {
                "Dark".to_owned()
            } else {
                "Light".to_owned()
            },
            has_page: false,
        },
        "airplane" => TileVisual {
            label: "Airplane".to_owned(),
            glyph: "flight".to_owned(),
            checked: model.airplane_mode,
            subtitle: if model.airplane_mode {
                "Radios off".to_owned()
            } else {
                "Off".to_owned()
            },
            has_page: false,
        },
        "location" => TileVisual {
            label: "Location".to_owned(),
            glyph: "location_on".to_owned(),
            checked: model.gps_enabled,
            subtitle: if model.gps_enabled {
                "On".to_owned()
            } else {
                "Off".to_owned()
            },
            has_page: false,
        },
        "capture" => TileVisual {
            label: "Capture".to_owned(),
            glyph: "screenshot_region".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
        "record" => TileVisual {
            label: if model.recording_active {
                "Recording".to_owned()
            } else {
                "Record".to_owned()
            },
            glyph: if model.recording_active {
                "stop_circle".to_owned()
            } else {
                "screen_record".to_owned()
            },
            checked: model.recording_active,
            subtitle: String::new(),
            has_page: false,
        },
        "picker" => TileVisual {
            label: "Picker".to_owned(),
            glyph: "colorize".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
        "keyboard" => TileVisual {
            label: "Keyboard".to_owned(),
            glyph: "keyboard".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
        "timer" => TileVisual {
            label: "Timer".to_owned(),
            glyph: "timer".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
        "session" => TileVisual {
            label: "Session".to_owned(),
            glyph: "power_settings_new".to_owned(),
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
        "nightlight" => TileVisual {
            label: "Night light".to_owned(),
            glyph: if model.night_light_active {
                "nightlight"
            } else {
                "bedtime"
            }
            .to_owned(),
            checked: model.night_light_active,
            subtitle: if model.night_light_active {
                "On"
            } else {
                "Off"
            }
            .to_owned(),
            has_page: true,
        },
        _ => TileVisual {
            label: config.label.clone(),
            glyph: if config.icon.trim().is_empty() {
                "star".to_owned()
            } else {
                config.icon.clone()
            },
            checked: false,
            subtitle: String::new(),
            has_page: false,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_tile(
    scene: &mut Scene,
    model: &ControlCentreModel,
    anim: &ControlCentreAnim,
    theme: &ThemePalette,
    look: &LookConfig,
    tile: &CustomTileLayout,
    big_layout: Option<&BigTileLayout>,
    small_layout: Option<&SmallTileLayout>,
) {
    let Some(config) = model.panel.tiles.get(tile.tile_index) else {
        return;
    };
    let visual = tile_visual(model, tile);
    let ct = anim.tile_blend(&config.key, visual.checked);
    let rt = anim.tile_radius_t(&config.key, visual.checked);
    let pop = 1.0 + 0.14 * anim.tile_pop(&config.key);
    let target = views::tile_target(model, tile, true);
    let state = target_state(model, &target).or_else(|| {
        if tile.big {
            let label_target = views::tile_target(model, tile, false);
            target_state(model, &label_target)
        } else {
            None
        }
    });
    if let Some(big) = big_layout {
        let on_primary = rgba(theme.on_primary, 1.0);
        let fill = mix_rgba(
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
            rgba(theme.primary, 1.0),
            ct,
        );
        let pill_r = big.rect.h * 0.5;
        let active_r = look.rad(20.0).max(12.0);
        let radius = (pill_r + (active_r - pill_r) * rt).clamp(look.dp(10.0), pill_r);
        scene.round_rect(big.rect.x, big.rect.y, big.rect.w, big.rect.h, radius, fill);
        if let Some(alpha) = state {
            let ink = mix_rgba(
                rgba(theme.on_surface, alpha * 0.8),
                rgba(theme.on_primary, alpha * 0.8),
                ct,
            );
            scene.round_rect(big.rect.x, big.rect.y, big.rect.w, big.rect.h, radius, ink);
        }
        focus_outline(scene, big.rect, &target, model, theme, radius);
        let bubble_fill = mix_rgba(
            color_alpha(rgba(theme.on_surface, 1.0), 0.1),
            color_alpha(on_primary, 0.2),
            ct,
        );
        draw_shape_morph_tile(
            scene,
            big.bubble,
            &config.key,
            visual.checked,
            bubble_fill,
            tile_shapes_enabled(model, "bigtiles"),
            big.bubble.w * 0.5,
        );
        let fg = mix_rgba(rgba(theme.on_surface, 1.0), on_primary, ct);
        let sub_fg = mix_rgba(
            rgba(theme.on_surface_variant, 1.0),
            color_alpha(on_primary, 0.78),
            ct,
        );
        draw_icon(
            scene,
            big.icon,
            &visual.glyph,
            (look.dp(22.0).max(15.0).min(big.icon.w) * pop).min(big.bubble.w * 0.78),
            fg,
        );
        let name_size = look.fs(13.0).max(10.0);
        let sub_size = look.fs(10.5).max(8.5);
        let line_gap = look.dp(1.0).max(0.5);
        let stack_h = line_height(name_size) + line_gap + line_height(sub_size);
        let top = big.rect.cy() - stack_h * 0.5;
        scene.text(
            big.text_x,
            top,
            capped_text(&visual.label, big.text_w, name_size),
            name_size,
            620,
            fg,
            FontFamily::Sans,
        );
        scene.text(
            big.text_x,
            top + line_height(name_size) + line_gap,
            capped_text(&visual.subtitle, big.text_w, sub_size),
            sub_size,
            450,
            sub_fg,
            FontFamily::Sans,
        );
        if visual.has_page {
            let chev_size = look.dp(18.0).max(14.0);
            draw_icon(
                scene,
                rect(
                    big.rect.right() - look.dp(10.0) - chev_size,
                    big.rect.cy() - chev_size * 0.5,
                    chev_size,
                    chev_size,
                ),
                "chevron_right",
                chev_size,
                mix_rgba(
                    rgba(theme.on_surface_variant, 0.72),
                    color_alpha(on_primary, 0.85),
                    ct,
                ),
            );
        }
    } else if let Some(small) = small_layout {
        let fill = mix_rgba(
            color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
            rgba(theme.primary, 1.0),
            ct,
        );
        let shapes = tile_shapes_enabled(model, "tiles");
        let tiles_style = model
            .panel
            .block_styles
            .get("tiles")
            .map(String::as_str)
            .unwrap_or("");
        let square = tiles_style == "square";
        let pill_r = small.shape_rect.w * 0.5;
        let checked_radius = look.rad(16.0).min(pill_r);
        let morph_r = (pill_r + (checked_radius - pill_r) * rt).clamp(look.dp(8.0), pill_r);
        if square && !shapes {
            scene.round_rect(
                small.shape_rect.x,
                small.shape_rect.y,
                small.shape_rect.w,
                small.shape_rect.h,
                checked_radius,
                fill,
            );
            if let Some(alpha) = state {
                scene.round_rect(
                    small.shape_rect.x,
                    small.shape_rect.y,
                    small.shape_rect.w,
                    small.shape_rect.h,
                    checked_radius,
                    mix_rgba(
                        rgba(theme.on_surface, alpha * 0.8),
                        rgba(theme.on_primary, alpha * 0.8),
                        ct,
                    ),
                );
            }
        } else if !shapes {
            scene.round_rect(
                small.shape_rect.x,
                small.shape_rect.y,
                small.shape_rect.w,
                small.shape_rect.h,
                morph_r,
                fill,
            );
            if let Some(alpha) = state {
                scene.round_rect(
                    small.shape_rect.x,
                    small.shape_rect.y,
                    small.shape_rect.w,
                    small.shape_rect.h,
                    morph_r,
                    mix_rgba(
                        rgba(theme.on_surface, alpha * 0.8),
                        rgba(theme.on_primary, alpha * 0.8),
                        ct,
                    ),
                );
            }
        } else {
            draw_shape_morph_tile(
                scene,
                small.shape_rect,
                &config.key,
                visual.checked,
                fill,
                shapes,
                morph_r,
            );
            if let Some(alpha) = state {
                let ink = mix_rgba(
                    rgba(theme.on_surface, alpha * 0.8),
                    rgba(theme.on_primary, alpha * 0.8),
                    ct,
                );
                draw_shape_morph_tile(
                    scene,
                    small.shape_rect,
                    &config.key,
                    visual.checked,
                    ink,
                    shapes,
                    morph_r,
                );
            }
        }
        focus_outline(
            scene,
            small.shape_rect,
            &target,
            model,
            theme,
            morph_r,
        );
        draw_icon(
            scene,
            small.icon,
            &visual.glyph,
            (look.dp(22.0).max(15.0).min(small.icon.w) * pop).min(small.shape_rect.w * 0.72),
            mix_rgba(rgba(theme.on_surface, 1.0), rgba(theme.on_primary, 1.0), ct),
        );
        if tiles_style != "icons" {
            let label_size = look.fs(11.0).max(8.5);
            let label_y = small.shape_rect.bottom() + look.dp(4.0).max(2.0);
            scene.text_anchored(
                small.cell.cx(),
                label_y,
                capped_text(&visual.label, small.cell.w, label_size),
                label_size,
                560,
                mix_rgba(
                    rgba(theme.on_surface_variant, 1.0),
                    rgba(theme.on_surface, 1.0),
                    ct,
                ),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

/// CcPower's buttons look: the profile in use and what it does on one
/// head line, then a connected group of 48dp buttons — outer ends pill,
/// inner corners tight, the one in use a pill. Names show only where a
/// button has 92dp to spare; the icons look never has a head or names.
pub fn paint_power_buttons(
    scene: &mut Scene,
    model: &ControlCentreModel,
    block: &CustomBlockLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    anim: &ControlCentreAnim,
) {
    let area = block.sub_rect;
    let style = model
        .panel
        .block_styles
        .get("power")
        .map(String::as_str)
        .unwrap_or("");
    let bare = style == "icons";
    let head_h = if bare || style == "list" {
        0.0
    } else {
        look.dp(26.0).max(18.0)
    };
    if head_h > 0.0 {
        let name = model.power_profile.name();
        let name_size = look.fs(11.5).max(9.5);
        let name_w = text_width(name, name_size) * 1.08;
        scene.text(
            area.x,
            area.y,
            name,
            name_size,
            600,
            rgba(theme.on_surface, 1.0),
            FontFamily::Sans,
        );
        let desc = if model.power_degradation.is_some()
            && model.power_profile == PowerProfile::Performance
        {
            "Held back"
        } else {
            model.power_profile.description()
        };
        let desc_size = look.fs(10.5).max(8.5);
        let desc_x = area.x + name_w + look.dp(8.0).max(4.0);
        scene.text(
            desc_x,
            area.y + (line_height(name_size) - line_height(desc_size)) * 0.35,
            capped_text(desc, (area.right() - desc_x).max(20.0), desc_size),
            desc_size,
            450,
            rgba(theme.on_surface_variant, 1.0),
            FontFamily::Sans,
        );
    }
    let profiles = model.active_power_profiles();
    let count = profiles.len().max(1);
    for (i, (profile, btn)) in block.power_buttons.iter().enumerate() {
        let on = *profile == model.power_profile;
        let sel_t = anim.power_sel_for(*profile, on);
        let pill = btn.h * 0.5;
        let tight = look.dp(8.0).max(5.0);
        let grown = tight + (pill - tight) * sel_t;
        let lead = if i == 0 { pill } else { grown };
        let tail = if i + 1 == count { pill } else { grown };
        let radii = [lead, tail, tail, lead];
        scene.round_rect_radii(
            btn.x,
            btn.y,
            btn.w,
            btn.h,
            radii,
            mix_rgba(
                color_alpha(rgba(theme.surface_container_highest, 1.0), 0.88),
                rgba(theme.primary, 1.0),
                sel_t,
            ),
        );
        let target = ControlCentreTarget::PowerProfile(*profile);
        if let Some(alpha) = target_state(model, &target) {
            scene.round_rect_radii(
                btn.x,
                btn.y,
                btn.w,
                btn.h,
                radii,
                rgba(
                    if on {
                        theme.on_primary
                    } else {
                        theme.on_surface
                    },
                    alpha * 0.8,
                ),
            );
        }
        focus_outline(scene, *btn, &target, model, theme, pill);
        let fg = mix_rgba(
            rgba(theme.on_surface, 1.0),
            rgba(theme.on_primary, 1.0),
            sel_t,
        );
        let named = !bare && style != "list" && btn.w >= look.dp(92.0).max(64.0);
        let icon_size = look.dp(20.0).max(15.0);
        if named {
            let label = profile.short_name();
            let label_size = look.fs(11.0).max(9.0);
            let group_w = icon_size + look.dp(6.0).max(3.0) + text_width(label, label_size) * 1.08;
            let start_x = btn.cx() - group_w * 0.5;
            draw_icon(
                scene,
                rect(start_x, btn.cy() - icon_size * 0.5, icon_size, icon_size),
                profile.symbol(),
                icon_size,
                fg,
            );
            scene.text(
                start_x + icon_size + look.dp(6.0).max(3.0),
                text_vcenter(btn.cy(), label_size),
                label,
                label_size,
                600,
                fg,
                FontFamily::Sans,
            );
        } else {
            draw_icon(
                scene,
                rect(
                    btn.cx() - icon_size * 0.5,
                    btn.cy() - icon_size * 0.5,
                    icon_size,
                    icon_size,
                ),
                profile.symbol(),
                icon_size,
                fg,
            );
        }
    }
}

#[allow(dead_code)]
pub fn _unused(_: ControlCentreHit) {}
