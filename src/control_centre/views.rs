// SPDX-License-Identifier: MPL-2.0
//! Geometry, hit routing, keyboard focus and custom main layouts for Control
//! Centre subviews and PanelStudio.

use bwliss_shell::look::LookConfig;
use bwliss_shell::theme::ThemePalette;

use crate::render::paint::Rect;
use crate::render::{line_height, text_vcenter, Scene};

use super::{
    build_big_tile, build_slider, build_small_tile, color_alpha, rgba, ControlCentreAnim,
    ControlCentreBlockKind, ControlCentreHit, ControlCentreLayout, ControlCentreModel,
    ControlCentreSlider, ControlCentreTarget, ControlCentreView, ControlTile, CustomTileField,
    GaugeRole, NightLightSchedule, PanelPreset, PowerActionKind, SliderKind, SliderRole,
    StudioAction, StudioTab, STUDIO_QUICK_ICONS,
};

fn zero_rect() -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        x,
        y,
        w: w.max(0.0),
        h: h.max(0.0),
    }
}

// ---------------------------------------------------------------------------
// Layout structs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubviewRowLayout {
    pub index: usize,
    pub rect: Rect,
    pub primary: Rect,
    pub secondary: Option<Rect>,
    pub tertiary: Option<Rect>,
    pub trailing: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PasswordLayout {
    pub card: Rect,
    pub label_x: f32,
    pub label_y: f32,
    pub input: Rect,
    pub reveal: Rect,
    pub submit: Rect,
    pub cancel: Rect,
    pub error_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudioTileRowLayout {
    pub index: usize,
    pub rect: Rect,
    pub select: Rect,
    pub edit: Rect,
    pub up: Rect,
    pub down: Rect,
    pub big: Rect,
    pub remove: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioInspectorLayout {
    pub index: usize,
    pub rect: Rect,
    pub up: Rect,
    pub down: Rect,
    pub lie: Rect,
    pub shrink_w: Rect,
    pub grow_w: Rect,
    pub shrink_h: Rect,
    pub grow_h: Rect,
    pub remove: Rect,
    pub style_chips: Vec<(String, &'static str, Rect)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioTileEditorLayout {
    pub card: Rect,
    pub tile_index: usize,
    pub preview: Rect,
    pub fields: Vec<(CustomTileField, Rect)>,
    pub icon_chips: Vec<(&'static str, Rect)>,
    pub done: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelStudioLayout {
    pub body: Rect,
    pub preset_buttons: Vec<(PanelPreset, Rect)>,
    pub cards_toggle: Rect,
    pub undo: Rect,
    pub redo: Rect,
    pub reset: Rect,
    pub preview: Box<ControlCentreLayout>,
    pub header_buttons: Vec<(super::QuickAction, bool, Rect)>,
    pub done: Rect,
    pub grid_cells: Vec<(usize, Rect)>,
    pub draft: Option<StudioDraft>,
    pub library: Rect,
    pub context: Option<StudioContextLayout>,
    pub notice_y: f32,
    pub badge_size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioDraft {
    pub page: Box<ControlCentreLayout>,
    pub cells: Vec<(ControlCentreBlockKind, Rect)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioContextLayout {
    pub panel: Rect,
    pub close: Rect,
    pub tab_buttons: Vec<(StudioTab, Rect)>,
    pub inspector: Option<StudioInspectorLayout>,
    pub drawer_rect: Rect,
    pub block_chips: Vec<(ControlCentreBlockKind, Rect)>,
    pub slider_chips: Vec<(SliderRole, Rect)>,
    pub slider_orient_chips: Vec<(bool, Rect)>,
    pub gauge_chips: Vec<(GaugeRole, Rect)>,
    pub tile_rows: Vec<StudioTileRowLayout>,
    pub tile_viewport: Rect,
    pub tile_content_h: f32,
    pub tile_max_scroll: f32,
    pub tile_scrollbar: Option<glint::widgets::ScrollbarMetrics>,
    pub restore_tiles: Vec<(usize, String, Rect)>,
    pub add_tile: Rect,
    pub tile_editor: Option<StudioTileEditorLayout>,
}

impl PanelStudioLayout {
    pub(super) fn painted_cells(
        &self,
        panel: &super::PanelConfig,
    ) -> Vec<(ControlCentreBlockKind, Rect)> {
        self.draft.as_ref().map_or_else(
            || studio_cells(panel, &self.preview),
            |draft| draft.cells.clone(),
        )
    }

    pub fn height_rows(&self, index: usize, look: &LookConfig) -> u16 {
        let gap = look.dp(12.0).max(6.0);
        self.grid_cells
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, r)| ((r.h + gap) / (look.dp(20.0).max(12.0) + gap)).ceil() as u16)
            .unwrap_or(1)
            .clamp(1, 12)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubviewLayout {
    pub height: f32,
    pub header: Rect,
    pub back: Rect,
    pub title_x: f32,
    pub title_y: f32,
    pub toggle: Option<Rect>,
    pub body: Rect,
    pub scan: Option<Rect>,
    pub rows: Vec<SubviewRowLayout>,
    pub sliders: Vec<super::SliderLayout>,
    pub password: Option<PasswordLayout>,
    pub studio: Option<PanelStudioLayout>,
    pub footer: Option<Rect>,
    pub error_y: f32,
    pub label_y: f32,
}

impl Default for SubviewLayout {
    fn default() -> Self {
        Self {
            height: 0.0,
            header: zero_rect(),
            back: zero_rect(),
            title_x: 0.0,
            title_y: 0.0,
            toggle: None,
            body: zero_rect(),
            scan: None,
            rows: Vec::new(),
            sliders: Vec::new(),
            password: None,
            studio: None,
            footer: None,
            error_y: 0.0,
            label_y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomSliderLayout {
    pub slider: ControlCentreSlider,
    pub layout: super::SliderLayout,
    pub vertical: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomTileLayout {
    pub tile_index: usize,
    pub big: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomBlockLayout {
    pub kind: ControlCentreBlockKind,
    pub rect: Rect,
    pub sliders: Vec<CustomSliderLayout>,
    pub big_tiles: Vec<(CustomTileLayout, super::BigTileLayout)>,
    pub small_tiles: Vec<(CustomTileLayout, super::SmallTileLayout)>,
    pub media: Option<super::MediaLayout>,
    pub gauges: Vec<super::GaugeLayout>,
    pub sub_rect: Rect,
    pub power_buttons: Vec<(super::PowerProfile, Rect)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomMainLayout {
    pub height: f32,
    pub blocks: Vec<CustomBlockLayout>,
    pub grid: Option<CustomGridGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomGridGeometry {
    pub x: f32,
    pub pitch: f32,
    pub cols: Vec<u16>,
}

// ---------------------------------------------------------------------------
// Subview layout
// ---------------------------------------------------------------------------

pub fn build_subview(
    model: &ControlCentreModel,
    look: &LookConfig,
    content_x: f32,
    start_y: f32,
    content_w: f32,
    viewport: Option<Rect>,
) -> SubviewLayout {
    let view = model.view;
    let header_h = look.dp(44.0).max(34.0);
    let gap = look.dp(8.0).max(4.0);
    let header = rect(content_x, start_y, content_w, header_h);
    let back_size = look.dp(34.0).min(header_h);
    let back = rect(
        content_x,
        header.cy() - back_size * 0.5,
        back_size,
        back_size,
    );
    let title_size = look.fs(15.0).max(12.0);
    let title_x = back.right() + look.dp(6.0).max(4.0);
    let title_y = text_vcenter(header.cy(), title_size);
    let toggle = if view.has_toggle() {
        let w = look.dp(46.0).max(38.0);
        let h = look.dp(26.0).max(20.0);
        Some(rect(content_x + content_w - w, header.cy() - h * 0.5, w, h))
    } else {
        None
    };

    let mut layout = SubviewLayout {
        height: 0.0,
        header,
        back,
        title_x,
        title_y,
        toggle,
        body: zero_rect(),
        scan: None,
        rows: Vec::new(),
        sliders: Vec::new(),
        password: None,
        studio: None,
        footer: None,
        error_y: 0.0,
        label_y: 0.0,
    };
    let mut y = header.bottom() + gap;
    let row_gap = look.dp(4.0).max(2.0);
    let section_h = look.dp(22.0).max(16.0);

    match view {
        ControlCentreView::Main => {}
        ControlCentreView::Wifi => {
            if model.wifi_checked() {
                let scan_h = look.dp(40.0).max(32.0);
                layout.scan = Some(rect(content_x, y, content_w, scan_h));
                y += scan_h + gap;
            }
            if let Some(prompt) = model.wifi_password.as_ref() {
                let pad = look.dp(10.0).max(6.0);
                let input_h = look.dp(40.0).max(32.0);
                let btn_h = look.dp(32.0).max(26.0);
                let label_size = look.fs(11.0).max(9.0);
                let error_h = line_height(look.fs(9.5).max(8.0));
                let card_h =
                    pad * 2.0 + line_height(label_size) + gap + input_h + gap + btn_h + error_h;
                let card = rect(content_x, y, content_w, card_h);
                let label_y = card.y + pad;
                let input = rect(
                    card.x + pad,
                    label_y + line_height(label_size) + gap,
                    (card.w - pad * 2.0).max(40.0),
                    input_h,
                );
                let reveal_w = look.dp(40.0).max(32.0);
                let reveal = rect(input.right() - reveal_w, input.y, reveal_w, input_h);
                let btn_y = input.bottom() + gap + error_h;
                let btn_w = ((card.w - pad * 2.0 - gap) * 0.5).max(40.0);
                let cancel = rect(card.x + pad, btn_y, btn_w, btn_h);
                let submit = rect(cancel.right() + gap, btn_y, btn_w, btn_h);
                layout.password = Some(PasswordLayout {
                    card,
                    label_x: card.x + pad,
                    label_y,
                    input,
                    reveal,
                    submit,
                    cancel,
                    error_y: input.bottom() + 2.0,
                });
                y = card.bottom() + gap;
                let _ = prompt;
            }
            if model.wifi_error.is_some() {
                y += line_height(look.fs(10.0).max(8.0)) + row_gap;
            }
            if !model.wifi_checked() || model.wifi_networks.is_empty() {
                y += look.dp(96.0).max(76.0);
            } else {
                let row_h = look.dp(52.0).max(42.0);
                for (index, network) in model.wifi_networks.iter().enumerate() {
                    let row = rect(content_x, y, content_w, row_h);
                    let forget_w = if network.known || network.connected {
                        look.dp(62.0).max(48.0)
                    } else {
                        0.0
                    };
                    let secondary = (forget_w > 0.0).then(|| {
                        rect(
                            row.right() - forget_w - look.dp(8.0),
                            row.cy() - look.dp(15.0),
                            forget_w,
                            look.dp(30.0),
                        )
                    });
                    layout.rows.push(SubviewRowLayout {
                        index,
                        rect: row,
                        primary: row,
                        secondary,
                        tertiary: None,
                        trailing: None,
                    });
                    y += row_h + row_gap;
                }
            }
        }
        ControlCentreView::Bluetooth => {
            if model.bluetooth_checked() {
                let scan_h = look.dp(40.0).max(32.0);
                layout.scan = Some(rect(content_x, y, content_w, scan_h));
                y += scan_h + gap;
            }
            if !model.bluetooth_checked() || model.bluetooth_devices.is_empty() {
                y += look.dp(96.0).max(76.0);
            } else {
                let row_h = look.dp(58.0).max(44.0);
                for (index, device) in model.bluetooth_devices.iter().enumerate() {
                    let row = rect(content_x, y, content_w, row_h);
                    let action_w = look.dp(76.0).max(56.0);
                    let btn_h = look.dp(30.0).max(24.0);
                    let secondary = Some(rect(
                        row.right() - action_w - look.dp(6.0),
                        row.cy() - btn_h * 0.5,
                        action_w,
                        btn_h,
                    ));
                    let tertiary = (device.paired || device.connected).then(|| {
                        let size = look.dp(28.0).max(22.0);
                        rect(
                            secondary.unwrap().x - size - look.dp(4.0),
                            row.cy() - size * 0.5,
                            size,
                            size,
                        )
                    });
                    layout.rows.push(SubviewRowLayout {
                        index,
                        rect: row,
                        primary: row,
                        secondary,
                        tertiary,
                        trailing: None,
                    });
                    y += row_h + row_gap;
                }
            }
        }
        ControlCentreView::Audio => {
            layout.label_y = y;
            y += section_h;
            let sink_h = look.dp(48.0).max(38.0);
            if model.audio_outputs.is_empty() {
                y += look.dp(28.0).max(20.0) + row_gap;
            } else {
                for (index, _sink) in model.audio_outputs.iter().enumerate() {
                    let row = rect(content_x, y, content_w, sink_h);
                    layout.rows.push(SubviewRowLayout {
                        index,
                        rect: row,
                        primary: row,
                        secondary: None,
                        tertiary: None,
                        trailing: None,
                    });
                    y += sink_h + row_gap;
                }
            }
            if !model.audio_streams.is_empty() {
                y += gap + section_h;
                let slider_h = look.dp(50.0).max(36.0);
                let label_h = line_height(look.fs(11.0).max(9.0)) + look.dp(2.0);
                for _stream in &model.audio_streams {
                    y += label_h;
                    let slider = build_slider(rect(content_x, y, content_w, slider_h), look, false);
                    layout.sliders.push(slider);
                    y += slider_h + row_gap;
                }
            }
            if model.audio_error.is_some() {
                y += line_height(look.fs(10.0).max(8.0)) + row_gap;
            }
        }
        ControlCentreView::Power => {
            let row_h = look.dp(48.0).max(38.0);
            for (index, _action) in PowerActionKind::ALL.iter().enumerate() {
                let row = rect(content_x, y, content_w, row_h);
                layout.rows.push(SubviewRowLayout {
                    index,
                    rect: row,
                    primary: row,
                    secondary: None,
                    tertiary: None,
                    trailing: None,
                });
                y += row_h + row_gap;
            }
        }
        ControlCentreView::PowerProfile => {
            let profiles = model.active_power_profiles();
            let row_h = look.dp(50.0).max(40.0);
            for (index, _profile) in profiles.iter().enumerate() {
                let row = rect(content_x, y, content_w, row_h);
                let radio = look.dp(20.0).max(16.0);
                let trailing = Some(rect(
                    row.right() - look.dp(12.0) - radio,
                    row.cy() - radio * 0.5,
                    radio,
                    radio,
                ));
                layout.rows.push(SubviewRowLayout {
                    index,
                    rect: row,
                    primary: row,
                    secondary: None,
                    tertiary: None,
                    trailing,
                });
                y += row_h + row_gap;
            }
            if model.power_degradation.is_some()
                || model.power_error.is_some()
                || model.power_game_mode
            {
                y += line_height(look.fs(10.0).max(8.0)) * 2.0;
            }
        }
        ControlCentreView::NightLight => {
            layout.label_y = y;
            y += line_height(look.fs(11.0).max(9.0)) + gap;
            let slider_h = look.dp(42.0).max(34.0);
            let slider = build_slider(rect(content_x, y, content_w, slider_h), look, false);
            layout.sliders.push(slider);
            y += slider_h + look.dp(2.0);
            y += line_height(look.fs(9.5).max(8.0)) + gap;
            let row_h = look.dp(46.0).max(36.0);
            for (index, _schedule) in NightLightSchedule::ALL.iter().enumerate() {
                let row = rect(content_x, y, content_w, row_h);
                let radio = look.dp(18.0).max(14.0);
                let trailing = Some(rect(
                    row.right() - look.dp(12.0) - radio,
                    row.cy() - radio * 0.5,
                    radio,
                    radio,
                ));
                layout.rows.push(SubviewRowLayout {
                    index,
                    rect: row,
                    primary: row,
                    secondary: None,
                    tertiary: None,
                    trailing,
                });
                y += row_h + row_gap;
            }
            y += gap;
            let footer_h = look.dp(22.0).max(18.0);
            layout.footer = Some(rect(content_x, y, content_w, footer_h));
            y += footer_h;
        }
        ControlCentreView::Weather => {
            let card_h = look.dp(78.0).max(64.0);
            let mut body_h = card_h;
            if let Some(report) = model.weather.as_ref() {
                if !report.hours.is_empty() {
                    body_h += look.dp(72.0).max(56.0);
                }
                if !report.days.is_empty() {
                    body_h += look.dp(28.0) * report.days.len().min(4) as f32;
                }
            } else {
                body_h = look.dp(60.0).max(48.0);
            }
            layout.body = rect(content_x, y, content_w, body_h);
            y += body_h;
        }
        ControlCentreView::Network => {
            let stats_h = look.dp(128.0).max(104.0);
            let button_h = look.dp(42.0).max(34.0);
            layout.body = rect(content_x, y, content_w, stats_h);
            y += stats_h + gap;
            let row = rect(content_x, y, content_w, button_h);
            layout.rows.push(SubviewRowLayout {
                index: 0,
                rect: row,
                primary: row,
                secondary: None,
                tertiary: None,
                trailing: None,
            });
            y += button_h;
        }
        ControlCentreView::Agenda => {
            let row_h = look.dp(44.0).max(36.0);
            let count = model.agenda.len().min(5).max(1);
            let body_h =
                look.dp(22.0) + count as f32 * row_h + count.saturating_sub(1) as f32 * row_gap;
            layout.body = rect(content_x, y, content_w, body_h);
            y += body_h;
        }
        ControlCentreView::Studio => {
            let studio = build_studio(model, look, content_x, y, content_w, viewport);
            let h = studio.body.h;
            layout.body = rect(content_x, y, content_w, h);
            layout.studio = Some(studio);
            y += h;
        }
    }

    layout.height = (y - start_y).max(header_h);
    layout
}

fn build_studio(
    model: &ControlCentreModel,
    look: &LookConfig,
    content_x: f32,
    start_y: f32,
    content_w: f32,
    viewport: Option<Rect>,
) -> PanelStudioLayout {
    let gap = look.dp(8.0).max(4.0);
    let sm_gap = look.dp(5.0).max(3.0);
    let pill_h = look.dp(30.0).max(24.0);
    let icon_btn = pill_h;
    let done_w = look.dp(72.0).max(52.0);
    let done = rect(
        content_x + content_w - done_w,
        start_y - gap - look.dp(44.0).max(34.0) * 0.5 - pill_h * 0.5,
        done_w,
        pill_h,
    );

    let tools_w = content_w.min(look.dp(460.0));
    let tools_x = content_x + (content_w - tools_w) * 0.5;
    let mut y = start_y;
    let preset_w = (tools_w - sm_gap * 2.0) / 3.0;
    let mut preset_buttons = Vec::new();
    for (i, preset) in PanelPreset::ALL.iter().enumerate() {
        preset_buttons.push((
            *preset,
            rect(
                tools_x + i as f32 * (preset_w + sm_gap),
                y,
                preset_w,
                pill_h,
            ),
        ));
    }
    y += pill_h + sm_gap;
    let mut rx = tools_x + tools_w;
    let reset_w = look.dp(56.0).max(46.0);
    rx -= reset_w;
    let reset = rect(rx, y, reset_w, pill_h);
    rx -= sm_gap + icon_btn;
    let redo = rect(rx, y, icon_btn, pill_h);
    rx -= sm_gap + icon_btn;
    let undo = rect(rx, y, icon_btn, pill_h);
    let cards_toggle = rect(tools_x, y, (rx - sm_gap - tools_x).max(40.0), pill_h);
    y += pill_h + gap;
    let library = rect(tools_x, y, look.dp(128.0).min(tools_w), pill_h);
    let notice_y = y + (pill_h - line_height(look.fs(10.5).max(8.0))) * 0.5;
    y += pill_h + gap;

    let preview_w = super::helpers::main_page_width(model, look);
    let preview = super::helpers::layout_at(
        model,
        look,
        ControlCentreView::Main,
        Some((content_x + (content_w - preview_w) * 0.5, y)),
    );
    let grid_cells = studio_cells(&model.panel, &preview)
        .into_iter()
        .filter_map(|(kind, rect)| Some((model.panel.block_index(kind)?, rect)))
        .collect::<Vec<_>>();
    let hdr_btn = look.dp(34.0).min(preview.header.h);
    let hdr_gap = look.dp(2.0);
    let hdr_count = super::QuickAction::ALL.len() as f32;
    let hdr_x0 = preview.header.right() - (hdr_btn * hdr_count + hdr_gap * (hdr_count - 1.0));
    let hdr_y = preview.header.cy() - hdr_btn * 0.5;
    let header_buttons = super::QuickAction::ALL
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let enabled = configure_system::prefs_schema::header_button_enabled(
                &model.system_header_buttons,
                action.token(),
            );
            (
                *action,
                enabled,
                rect(hdr_x0 + i as f32 * (hdr_btn + hdr_gap), hdr_y, hdr_btn, hdr_btn),
            )
        })
        .collect::<Vec<_>>();
    let draft = viewport.and_then(|_| {
        let candidate = model.studio_drag.as_ref()?.draft_panel(&model.panel)?;
        let mut draft_model = model.clone();
        draft_model.panel = candidate;
        let page = super::helpers::layout_at(
            &draft_model,
            look,
            ControlCentreView::Main,
            Some((preview.panel.x, preview.panel.y)),
        );
        let cells = studio_cells(&draft_model.panel, &page);
        Some(StudioDraft {
            page: Box::new(page),
            cells,
        })
    });
    let context = viewport.and_then(|viewport| {
        let anchor = if model.studio_library {
            library
        } else {
            let index = model.panel.block_index(model.studio_properties?)?;
            grid_cells.iter().find(|(i, _)| *i == index)?.1
        };
        let edge = look.dp(10.0).max(6.0);
        let w = look.dp(404.0).min(viewport.w - 2.0 * edge);
        let h = build_studio_context(model, look, rect(0.0, 0.0, w, 0.0))
            .panel
            .h;
        let x = (anchor.cx() - w * 0.5).clamp(viewport.x + edge, viewport.right() - edge - w);
        let y = if anchor.bottom() + gap + h <= viewport.bottom() - edge {
            anchor.bottom() + gap
        } else if anchor.y - gap - h >= viewport.y + edge {
            anchor.y - gap - h
        } else {
            (anchor.cy() - h * 0.5).clamp(
                viewport.y + edge,
                (viewport.bottom() - edge - h).max(viewport.y + edge),
            )
        };
        Some(build_studio_context(model, look, rect(x, y, w, h)))
    });
    PanelStudioLayout {
        body: rect(
            content_x,
            start_y,
            content_w,
            preview.panel.bottom() - start_y,
        ),
        preset_buttons,
        cards_toggle,
        undo,
        redo,
        reset,
        library,
        done,
        preview: Box::new(preview),
        header_buttons,
        grid_cells,
        draft,
        context,
        notice_y,
        badge_size: look.dp(22.0).clamp(18.0, 26.0),
    }
}

fn studio_cells(
    panel: &super::PanelConfig,
    preview: &ControlCentreLayout,
) -> Vec<(ControlCentreBlockKind, Rect)> {
    if let Some(custom) = &preview.custom {
        custom.blocks.iter().map(|b| (b.kind, b.rect)).collect()
    } else {
        use ControlCentreBlockKind::*;
        [
            (Sliders, preview.sliders_card),
            (BigTiles, preview.bigtiles),
            (Tiles, preview.tiles),
            (Media, preview.media.card),
            (Gauges, preview.gauges),
        ]
        .into_iter()
        .filter(|(kind, _)| panel.blocks.contains(kind))
        .collect()
    }
}

fn build_studio_context(
    model: &ControlCentreModel,
    look: &LookConfig,
    popup: Rect,
) -> StudioContextLayout {
    let gap = look.dp(8.0).max(4.0);
    let sm_gap = look.dp(5.0).max(3.0);
    let pill_h = look.dp(30.0).max(24.0);
    let pad = look.dp(10.0).max(6.0);
    let content_x = popup.x + pad;
    let content_w = popup.w - 2.0 * pad;
    let close = rect(popup.right() - pad - pill_h, popup.y + pad, pill_h, pill_h);
    let mut y = close.bottom() + gap;
    // Always show the 4-tab bar when the gallery/library is open so Custom Tiles are 1 click away.
    let mut tab_buttons = Vec::new();
    if model.studio_library {
        let tabs = [
            StudioTab::Blocks,
            StudioTab::Tiles,
            StudioTab::Sliders,
            StudioTab::Gauges,
        ];
        let tab_h = look.dp(28.0).max(24.0);
        let tab_w = (content_w - sm_gap * (tabs.len() - 1) as f32) / tabs.len() as f32;
        for (i, tab) in tabs.iter().enumerate() {
            tab_buttons.push((
                *tab,
                rect(content_x + i as f32 * (tab_w + sm_gap), y, tab_w, tab_h),
            ));
        }
        y += tab_h + gap;
    }
    let selected_idx = model
        .studio_properties
        .and_then(|kind| model.panel.block_index(kind));
    let inspector = selected_idx.map(|index| {
        let kind = model.panel.blocks[index];
        let row_h = look.dp(36.0).max(28.0);
        let style_h = look.dp(26.0).max(22.0);
        let insp_pad = look.dp(8.0).max(6.0);
        let styles = super::studio::block_styles(kind, model.panel.sliders_standing());
        let total_h = insp_pad * 2.0
            + 2.0 * row_h
            + sm_gap
            + if styles.is_empty() {
                0.0
            } else {
                sm_gap + style_h
            };
        let card = rect(content_x, y, content_w, total_h);
        let top_cy = card.y + insp_pad + row_h * 0.5;
        let tiny = look.dp(30.0).max(22.0).min(card.w * 0.09);
        let mut cur = card.right() - insp_pad;
        let mut place_r = |w: f32| -> Rect {
            cur -= w;
            let r = rect(cur, top_cy - tiny * 0.5, w, tiny);
            cur -= 3.0;
            r
        };
        let remove = place_r(tiny);
        let down = place_r(tiny);
        let up = place_r(tiny);
        let lie = if kind == ControlCentreBlockKind::Sliders {
            place_r(look.dp(78.0).max(56.0).min(card.w * 0.24))
        } else {
            zero_rect()
        };

        let size_y = top_cy + row_h + sm_gap - tiny * 0.5;
        let grow_w = rect(card.cx() - sm_gap - tiny, size_y, tiny, tiny);
        let shrink_w = rect(grow_w.x - tiny - 3.0, size_y, tiny, tiny);
        let grow_h = rect(card.right() - insp_pad - tiny, size_y, tiny, tiny);
        let shrink_h = rect(grow_h.x - tiny - 3.0, size_y, tiny, tiny);
        let style_y = card.y + insp_pad + 2.0 * (row_h + sm_gap);
        let label_reserve = look.dp(52.0);
        let chip_area_w = (card.w - insp_pad * 2.0 - label_reserve).max(120.0);
        let count = styles.len().max(1) as f32;
        let chip_w = (chip_area_w - sm_gap * (count - 1.0)) / count;
        let mut style_chips = Vec::new();
        for (i, &(val, label)) in styles.iter().enumerate() {
            style_chips.push((
                val.to_owned(),
                label,
                rect(
                    card.x + insp_pad + label_reserve + i as f32 * (chip_w + sm_gap),
                    style_y,
                    chip_w,
                    style_h,
                ),
            ));
        }
        y = card.bottom() + gap;
        StudioInspectorLayout {
            index,
            rect: card,
            up,
            down,
            lie,
            shrink_w,
            grow_w,
            shrink_h,
            grow_h,
            remove,
            style_chips,
        }
    });

    let drawer_top = y;
    let mut block_chips = Vec::new();
    let mut slider_chips = Vec::new();
    let mut slider_orient_chips = Vec::new();
    let mut gauge_chips = Vec::new();
    let mut tile_rows = Vec::new();
    let mut tile_viewport = zero_rect();
    let mut tile_content_h = 0.0;
    let mut tile_max_scroll = 0.0;
    let mut tile_scrollbar = None;
    let mut restore_tiles = Vec::new();
    let mut add_tile = zero_rect();
    let mut tile_editor = None;

    let tab = model.studio_tab;
    match tab {
        StudioTab::Blocks if !model.studio_library => {}
        StudioTab::Blocks => {
            let cols = if content_w < look.dp(294.0) { 2 } else { 3 };
            let chip_h = look.dp(34.0).max(28.0);
            let chip_w = (content_w - sm_gap * (cols - 1) as f32) / cols as f32;
            let available = ControlCentreBlockKind::ALL
                .iter()
                .copied()
                .filter(|kind| !model.panel.blocks.contains(kind));
            for (i, kind) in available.enumerate() {
                let col = i % cols;
                let row = i / cols;
                block_chips.push((
                    kind,
                    rect(
                        content_x + col as f32 * (chip_w + sm_gap),
                        y + row as f32 * (chip_h + sm_gap),
                        chip_w,
                        chip_h,
                    ),
                ));
            }
            let rows = block_chips.len().div_ceil(cols).max(1);
            y += rows as f32 * chip_h + rows.saturating_sub(1) as f32 * sm_gap;
        }
        StudioTab::Sliders => {
            let chip_h = look.dp(36.0).max(28.0);
            let roles = [SliderRole::Brightness, SliderRole::Volume, SliderRole::Mic];
            let chip_w = (content_w - sm_gap * 2.0) / 3.0;
            for (i, role) in roles.iter().enumerate() {
                slider_chips.push((
                    *role,
                    rect(content_x + i as f32 * (chip_w + sm_gap), y, chip_w, chip_h),
                ));
            }
            y += chip_h + gap;
            let orient_w = ((content_w - sm_gap) * 0.5).max(80.0);
            slider_orient_chips.push((true, rect(content_x, y, orient_w, pill_h)));
            slider_orient_chips.push((
                false,
                rect(content_x + orient_w + sm_gap, y, orient_w, pill_h),
            ));
            y += pill_h;
        }
        StudioTab::Gauges => {
            let chip_h = look.dp(36.0).max(28.0);
            let count = GaugeRole::ALL.len();
            let chip_w = (content_w - sm_gap * (count - 1) as f32) / count as f32;
            for (i, &role) in GaugeRole::ALL.iter().enumerate() {
                gauge_chips.push((
                    role,
                    rect(content_x + i as f32 * (chip_w + sm_gap), y, chip_w, chip_h),
                ));
            }
            y += chip_h;
        }
        StudioTab::Tiles => {
            if let Some(editor) = model
                .studio_tile_editor
                .as_ref()
                .filter(|e| e.tile_index < model.panel.tiles.len())
            {
                let pad_e = look.dp(10.0).max(6.0);
                let field_h = look.dp(30.0).max(24.0);
                let preview_h = look.dp(42.0).max(34.0);
                let card_x = content_x;
                let mut ey = y + pad_e;
                let preview = rect(card_x + pad_e, ey, content_w - pad_e * 2.0, preview_h);
                ey += preview_h + sm_gap;

                let mut fields = Vec::new();
                // Label & Icon side-by-side; commands full-width below
                let half_w = ((content_w - pad_e * 2.0 - sm_gap) * 0.5).max(80.0);
                fields.push((
                    CustomTileField::Label,
                    rect(card_x + pad_e, ey, half_w, field_h),
                ));
                fields.push((
                    CustomTileField::Icon,
                    rect(card_x + pad_e + half_w + sm_gap, ey, half_w, field_h),
                ));
                ey += field_h + sm_gap;

                // Quick icon chips row (6 per row, 2 rows)
                let icon_cols = 6usize;
                let icon_chip_h = look.dp(26.0).max(22.0);
                let icon_chip_w = ((content_w - pad_e * 2.0 - sm_gap * (icon_cols - 1) as f32)
                    / icon_cols as f32)
                    .max(24.0);
                let mut icon_chips = Vec::new();
                for (i, &glyph) in STUDIO_QUICK_ICONS.iter().enumerate() {
                    let c = i % icon_cols;
                    let r = i / icon_cols;
                    icon_chips.push((
                        glyph,
                        rect(
                            card_x + pad_e + c as f32 * (icon_chip_w + sm_gap),
                            ey + r as f32 * (icon_chip_h + 3.0),
                            icon_chip_w,
                            icon_chip_h,
                        ),
                    ));
                }
                let icon_rows = (STUDIO_QUICK_ICONS.len() + icon_cols - 1) / icon_cols;
                ey += icon_rows as f32 * (icon_chip_h + 3.0) + 3.0;

                for field in [
                    CustomTileField::OnCommand,
                    CustomTileField::OffCommand,
                    CustomTileField::StatusCommand,
                ] {
                    fields.push((
                        field,
                        rect(card_x + pad_e, ey, content_w - pad_e * 2.0, field_h),
                    ));
                    ey += field_h + 4.0;
                }
                let done = rect(card_x + pad_e, ey + 2.0, content_w - pad_e * 2.0, pill_h);
                ey = done.bottom() + pad_e;
                let card = rect(card_x, y, content_w, ey - y);
                y = card.bottom();
                tile_editor = Some(StudioTileEditorLayout {
                    card,
                    tile_index: editor.tile_index,
                    preview,
                    fields,
                    icon_chips,
                    done,
                });
            } else {
                // Pin custom tiles at the top, then matching-size tiles for the inspected block.
                let prefer_big = model.studio_properties.and_then(|kind| match kind {
                    ControlCentreBlockKind::BigTiles => Some(true),
                    ControlCentreBlockKind::Tiles => Some(false),
                    _ => None,
                });
                let mut ordered_indices: Vec<usize> = (0..model.panel.tiles.len()).collect();
                ordered_indices.sort_by_key(|&i| {
                    let t = &model.panel.tiles[i];
                    let size_mismatch = prefer_big.is_some_and(|want| t.big != want);
                    (!t.custom, size_mismatch)
                });
                let row_h = look.dp(34.0).max(28.0);
                let row_gap = look.dp(3.0).max(2.0);
                let row_pitch = row_h + row_gap;
                let total_tiles = ordered_indices.len();
                tile_content_h = if total_tiles == 0 {
                    0.0
                } else {
                    total_tiles as f32 * row_h + total_tiles.saturating_sub(1) as f32 * row_gap
                };
                let max_visible_h = 6.0 * row_h + 5.0 * row_gap;
                let vp_h = tile_content_h.min(max_visible_h).max(row_h);
                tile_viewport = rect(content_x, y, content_w, vp_h);
                tile_max_scroll = (tile_content_h - vp_h).max(0.0);
                let scroll_px = model.studio_tile_scroll_px.clamp(0.0, tile_max_scroll);
                let has_sb = tile_max_scroll > 0.5;
                let sb_gutter = if has_sb { look.dp(12.0).max(10.0) } else { 0.0 };
                let row_w = (content_w - sb_gutter).max(80.0);
                if has_sb {
                    let sb_track = rect(
                        tile_viewport.right() - sb_gutter + look.dp(3.0),
                        tile_viewport.y + look.dp(2.0),
                        (sb_gutter - look.dp(3.0)).max(6.0),
                        (tile_viewport.h - look.dp(4.0)).max(16.0),
                    );
                    tile_scrollbar = glint::widgets::scrollbar_metrics(
                        sb_track,
                        vp_h,
                        tile_content_h,
                        scroll_px,
                        look.dp(28.0).max(20.0),
                    );
                }
                let tiny = look.dp(24.0).max(20.0);
                for (vis_idx, &index) in ordered_indices.iter().enumerate() {
                    let ry = tile_viewport.y + vis_idx as f32 * row_pitch - scroll_px;
                    let row = rect(content_x, ry, row_w, row_h);
                    let mut cursor = row.right() - 4.0;
                    let mut place = |w: f32| -> Rect {
                        cursor -= w;
                        let r = rect(cursor, row.cy() - tiny * 0.5, w, tiny);
                        cursor -= 3.0;
                        r
                    };
                    let remove = place(tiny);
                    let big = place(look.dp(46.0).max(38.0));
                    let down = place(tiny);
                    let up = place(tiny);
                    let is_custom = model.panel.tiles.get(index).is_some_and(|t| t.custom);
                    let edit = if is_custom { place(tiny) } else { zero_rect() };
                    let select = rect(row.x, row.y, (cursor - row.x).max(40.0), row.h);
                    tile_rows.push(StudioTileRowLayout {
                        index,
                        rect: row,
                        select,
                        edit,
                        up,
                        down,
                        big,
                        remove,
                    });
                }
                y = tile_viewport.bottom() + gap;
                add_tile = rect(content_x, y, content_w, pill_h);
                y += pill_h;
                let chip_w = (content_w - 2.0 * sm_gap) / 3.0;
                for (i, (index, tile)) in model.panel.missing_tiles().enumerate() {
                    if i % 3 == 0 {
                        y += sm_gap + pill_h;
                    }
                    restore_tiles.push((
                        index,
                        format!("+ {}", tile.label),
                        rect(
                            content_x + (i % 3) as f32 * (chip_w + sm_gap),
                            y - pill_h,
                            chip_w,
                            pill_h,
                        ),
                    ));
                }
            }
        }
    }
    let drawer_rect = rect(content_x, drawer_top, content_w, y - drawer_top);
    StudioContextLayout {
        panel: rect(
            popup.x,
            popup.y,
            popup.w,
            drawer_rect.bottom() + pad - popup.y,
        ),
        close,
        tab_buttons,
        inspector,
        drawer_rect,
        block_chips,
        slider_chips,
        slider_orient_chips,
        gauge_chips,
        tile_rows,
        tile_viewport,
        tile_content_h,
        tile_max_scroll,
        tile_scrollbar,
        restore_tiles,
        add_tile,
        tile_editor,
    }
}

// ---------------------------------------------------------------------------
// Hit routing
// ---------------------------------------------------------------------------

/// Click area of a standing slider's inset icon, mirroring the rotated Lucid
/// `Slider.qml` placement (bottom of the active fill, or just above the handle).
fn dynamic_vertical_icon_rect(
    model: &ControlCentreModel,
    layout: &super::SliderLayout,
    target: ControlCentreSlider,
) -> Rect {
    let frac = model.slider_value(target).unwrap_or(0) as f32 / 100.0;
    let bar = layout.bar;
    let track_h = bar.w.max(16.0);
    let handle_thick = 4.0;
    let gap = (5.0 * (track_h / 38.0).max(0.5)).max(2.0);
    let handle_y = bar.bottom() - (handle_thick * 0.5 + frac * (bar.h - handle_thick));
    let active_h = ((bar.bottom() - handle_y) - handle_thick * 0.5 - gap).max(0.0);
    let fits = active_h >= track_h + 8.0 * (track_h / 38.0).max(0.5);
    let start_from_bottom = if fits {
        0.0
    } else {
        (bar.bottom() - handle_y) + handle_thick * 0.5 + gap
    };
    let icon_size = (20.0 * (track_h / 38.0)).max(12.0);
    let center_from_bottom =
        start_from_bottom + ((track_h - icon_size) * 0.5).max(0.0) + icon_size * 0.5;
    let cy = bar.bottom() - center_from_bottom;
    Rect {
        x: bar.cx() - icon_size * 0.5 - 6.0,
        y: cy - icon_size * 0.5 - 6.0,
        w: icon_size + 12.0,
        h: icon_size + 12.0,
    }
}

/// Click area of a slider's inset icon: it sits on the active fill when the
/// fill fits it, otherwise at the start of the empty segment (Lucid Slider).
fn dynamic_slider_icon_rect(
    model: &ControlCentreModel,
    slider: &super::SliderLayout,
    target: ControlCentreSlider,
) -> Rect {
    let frac = model.slider_value(target).unwrap_or(0) as f32 / 100.0;
    let track_h = slider.bar.h;
    let gap = 5.0 * (track_h / 38.0).max(0.5);
    let center = slider.bar.x + frac * slider.bar.w + 2.0;
    let inactive_x = center + 2.0 + gap;
    let active_w = (center - 2.0 - gap) - slider.track.x;
    let fits = active_w >= track_h + 8.0 * (track_h / 38.0).max(0.5);
    let base = if fits { slider.track.x } else { inactive_x };
    Rect {
        x: base - 4.0,
        y: slider.row.y,
        w: track_h + 8.0,
        h: slider.row.h,
    }
}

pub fn hit_target(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    x: f32,
    y: f32,
) -> ControlCentreTarget {
    if !layout.panel.contains(x, y) {
        return ControlCentreTarget::Outside;
    }
    if model.view != ControlCentreView::Main {
        return hit_subview(model, layout, x, y);
    }
    for quick in &layout.quick {
        if quick.rect.contains(x, y) {
            return ControlCentreTarget::Main(ControlCentreHit::Quick(quick.action));
        }
    }
    if let Some(custom) = layout.custom.as_ref() {
        return hit_custom_main(model, custom, x, y);
    }
    for (tile, big, view) in [
        (ControlTile::Wifi, &layout.wifi, ControlCentreView::Wifi),
        (
            ControlTile::Bluetooth,
            &layout.bluetooth,
            ControlCentreView::Bluetooth,
        ),
    ] {
        if big.rect.contains(x, y) {
            if big.bubble.contains(x, y) && !(tile == ControlTile::Wifi && model.wifi_wired) {
                return ControlCentreTarget::Main(ControlCentreHit::Tile(tile));
            }
            return ControlCentreTarget::OpenView(view);
        }
    }
    if layout.volume.foot.is_some_and(|foot| foot.contains(x, y)) {
        return ControlCentreTarget::OpenView(ControlCentreView::Audio);
    }
    for (kind, slider) in [
        (SliderKind::Brightness, &layout.brightness),
        (SliderKind::Volume, &layout.volume),
    ] {
        let slider_target = ControlCentreSlider::from_kind(kind);
        if slider.track.contains(x, y) {
            return ControlCentreTarget::Slider(slider_target);
        }
    }
    if layout.dnd.cell.contains(x, y) {
        return ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Dnd));
    }
    if layout.mic_tile.cell.contains(x, y) {
        return ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Mic));
    }
    if layout.sound_tile.cell.contains(x, y) {
        return ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Sound));
    }
    if layout.media.enabled {
        if layout.media.play.contains(x, y) {
            return ControlCentreTarget::Main(ControlCentreHit::MediaPlayPause);
        }
        if layout.media.previous.contains(x, y) {
            return ControlCentreTarget::Main(ControlCentreHit::MediaPrevious);
        }
        if layout.media.next.contains(x, y) {
            return ControlCentreTarget::Main(ControlCentreHit::MediaNext);
        }
        let hit_half = (layout.media.progress.h * 2.75).max(10.0);
        if layout.media.progress.w > 4.0
            && x >= layout.media.progress.x
            && x <= layout.media.progress.right()
            && (y - layout.media.progress.cy()).abs() <= hit_half
        {
            return ControlCentreTarget::Main(ControlCentreHit::MediaSeek);
        }
        if layout.media.bg.contains(x, y) {
            return ControlCentreTarget::Main(ControlCentreHit::MediaOpen);
        }
    }
    for (profile, rect) in &layout.power_profile_buttons {
        if rect.contains(x, y) {
            return ControlCentreTarget::PowerProfile(*profile);
        }
    }
    ControlCentreTarget::Panel
}

/// Bounds/radius for the Material state-layer ripple Lucid draws for a press.
/// This follows the StateLayer parent in Lucid rather than returning the
/// whole hit region where only a bubble/icon/button ripples.
pub fn ripple_rect_for_target(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    target: &ControlCentreTarget,
    point: (f32, f32),
    look: &LookConfig,
) -> Option<(Rect, f32)> {
    ripple_rect_candidates(model, layout, target, look)
        .into_iter()
        .find(|(rect, _)| rect.contains(point.0, point.1))
}

fn push_ripple_rect(out: &mut Vec<(Rect, f32)>, rect: Rect, radius: f32) {
    if rect.w > 0.0 && rect.h > 0.0 {
        out.push((rect, radius.min(rect.h * 0.5).max(0.0)));
    }
}

/// All ripple-candidate parent rects for `target` in `layout`, in press
/// priority order (first containing candidate wins at press time). The
/// baked ripple stores the chosen candidate index at press and re-resolves
/// it against the current layout every frame, so the wave stays glued to
/// its parent through reflow, morphs and slides.
pub fn ripple_rect_candidates(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    target: &ControlCentreTarget,
    look: &LookConfig,
) -> Vec<(Rect, f32)> {
    let mut out: Vec<(Rect, f32)> = Vec::new();
    let slider_icon = |slider: &ControlCentreSlider, out: &mut Vec<(Rect, f32)>| {
        let found = match slider {
            ControlCentreSlider::Brightness => {
                Some(dynamic_slider_icon_rect(model, &layout.brightness, *slider))
            }
            ControlCentreSlider::Volume => {
                Some(dynamic_slider_icon_rect(model, &layout.volume, *slider))
            }
            ControlCentreSlider::Stream(index) => {
                layout.subview.sliders.get(*index).map(|s| s.icon)
            }
            ControlCentreSlider::Sink(index) => layout.subview.sliders.get(*index).map(|s| s.icon),
            _ => layout.custom.as_ref().and_then(|custom| {
                custom
                    .blocks
                    .iter()
                    .flat_map(|block| &block.sliders)
                    .find(|entry| entry.slider == *slider)
                    .map(|entry| entry.layout.icon)
            }),
        };
        if let Some(rect) = found {
            if rect.w > 0.0 && rect.h > 0.0 {
                out.push((rect, rect.h * 0.5));
            }
        }
    };
    let custom_tile = |index: usize, out: &mut Vec<(Rect, f32)>| {
        let Some(custom) = layout.custom.as_ref() else {
            return;
        };
        for block in &custom.blocks {
            for (tile, big) in &block.big_tiles {
                if tile.tile_index == index {
                    // Bubble first: a press inside it ripples the bubble.
                    for rect in [big.bubble, big.rect] {
                        if rect.w > 0.0 && rect.h > 0.0 {
                            out.push((rect, rect.h * 0.5));
                        }
                    }
                    return;
                }
            }
            for (tile, small) in &block.small_tiles {
                if tile.tile_index == index {
                    let rect = small.shape_rect;
                    if rect.w > 0.0 && rect.h > 0.0 {
                        out.push((rect, rect.h * 0.5));
                    }
                    return;
                }
            }
        }
    };
    let custom_open_view = |view: ControlCentreView, out: &mut Vec<(Rect, f32)>| {
        let Some(custom) = layout.custom.as_ref() else {
            return;
        };
        for block in &custom.blocks {
            for (tile, big) in &block.big_tiles {
                let Some(config) = model.panel.tiles.get(tile.tile_index) else {
                    continue;
                };
                let key_view = match config.key.as_str() {
                    "wifi" => ControlCentreView::Wifi,
                    "bluetooth" => ControlCentreView::Bluetooth,
                    "profile" => ControlCentreView::PowerProfile,
                    "nightlight" => ControlCentreView::NightLight,
                    _ => continue,
                };
                if key_view == view {
                    let rect = big.rect;
                    if rect.w > 0.0 && rect.h > 0.0 {
                        out.push((rect, rect.h * 0.5));
                    }
                    return;
                }
            }
            for (tile, small) in &block.small_tiles {
                let Some(config) = model.panel.tiles.get(tile.tile_index) else {
                    continue;
                };
                let key_view = match config.key.as_str() {
                    "wifi" => ControlCentreView::Wifi,
                    "bluetooth" => ControlCentreView::Bluetooth,
                    "profile" => ControlCentreView::PowerProfile,
                    "nightlight" => ControlCentreView::NightLight,
                    _ => continue,
                };
                if key_view == view {
                    let rect = small.shape_rect;
                    if rect.w > 0.0 && rect.h > 0.0 {
                        out.push((rect, rect.h * 0.5));
                    }
                    return;
                }
            }
        }
    };

    match target {
        ControlCentreTarget::Main(hit) => match hit {
            ControlCentreHit::Tile(tile) => {
                if layout.custom.is_some() {
                    let key = match tile {
                        ControlTile::Wifi => "wifi",
                        ControlTile::Bluetooth => "bluetooth",
                        ControlTile::Dnd => "dnd",
                        ControlTile::Mic => "mic",
                        ControlTile::Sound => "sound",
                    };
                    if let Some(index) = model.panel.tile_index(key) {
                        custom_tile(index, &mut out);
                        return out;
                    }
                }
                let rect = match tile {
                    ControlTile::Wifi => layout.wifi.bubble,
                    ControlTile::Bluetooth => layout.bluetooth.bubble,
                    ControlTile::Dnd => layout.dnd.shape_rect,
                    ControlTile::Mic => layout.mic_tile.shape_rect,
                    ControlTile::Sound => layout.sound_tile.shape_rect,
                };
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
            ControlCentreHit::SliderIcon(kind) => {
                slider_icon(&ControlCentreSlider::from_kind(*kind), &mut out)
            }
            ControlCentreHit::MediaPrevious => {
                let rect = layout.active_media().previous;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
            ControlCentreHit::MediaPlayPause => {
                let rect = layout.active_media().play;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
            ControlCentreHit::MediaNext => {
                let rect = layout.active_media().next;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
            ControlCentreHit::MediaSeek => {}
            ControlCentreHit::MediaOpen => {
                push_ripple_rect(&mut out, layout.active_media().bg, look.rad(20.0).max(12.0))
            }
            ControlCentreHit::Quick(action) => {
                if let Some(quick) = layout.quick.iter().find(|quick| quick.action == *action) {
                    let rect = quick.rect;
                    push_ripple_rect(&mut out, rect, rect.h * 0.5);
                }
            }
            ControlCentreHit::Close => {
                let rect = layout.close;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
            _ => {}
        },
        ControlCentreTarget::OpenView(view) => match view {
            ControlCentreView::Wifi => {
                if layout.custom.is_some() {
                    custom_open_view(*view, &mut out);
                } else {
                    let rect = layout.wifi.rect;
                    push_ripple_rect(&mut out, rect, rect.h * 0.5);
                }
            }
            ControlCentreView::Bluetooth => {
                if layout.custom.is_some() {
                    custom_open_view(*view, &mut out);
                } else {
                    let rect = layout.bluetooth.rect;
                    push_ripple_rect(&mut out, rect, rect.h * 0.5);
                }
            }
            ControlCentreView::PowerProfile | ControlCentreView::NightLight => {
                custom_open_view(*view, &mut out)
            }
            ControlCentreView::Audio => {
                if let Some(foot) = layout.volume.foot {
                    push_ripple_rect(&mut out, foot, foot.h * 0.5);
                } else if let Some(custom) = layout.custom.as_ref() {
                    for entry in custom.blocks.iter().flat_map(|block| &block.sliders) {
                        if let Some(foot) = entry.layout.foot {
                            push_ripple_rect(&mut out, foot, foot.h * 0.5);
                        }
                    }
                }
            }
            _ => {}
        },
        ControlCentreTarget::Back => {
            let rect = layout.subview.back;
            push_ripple_rect(&mut out, rect, rect.h * 0.5);
        }
        ControlCentreTarget::SubviewToggle => {
            if let Some(rect) = layout.subview.toggle {
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::SliderIcon(slider) => slider_icon(slider, &mut out),
        ControlCentreTarget::WifiScan | ControlCentreTarget::BluetoothScan => {
            if let Some(rect) = layout.subview.scan {
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::WifiNetwork(index) => {
            if let Some(row) = layout.subview.rows.get(*index) {
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::WifiForget(index) => {
            if let Some(rect) = layout
                .subview
                .rows
                .get(*index)
                .and_then(|row| row.secondary)
            {
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::WifiPasswordReveal => {
            if let Some(p) = &layout.subview.password {
                let rect = p.reveal;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::WifiPasswordSubmit => {
            if let Some(p) = &layout.subview.password {
                let rect = p.submit;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::WifiPasswordCancel => {
            if let Some(p) = &layout.subview.password {
                let rect = p.cancel;
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::BluetoothDevice(index) => {
            if let Some(row) = layout.subview.rows.get(*index) {
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::BluetoothPair(index)
        | ControlCentreTarget::BluetoothConnect(index)
        | ControlCentreTarget::BluetoothDisconnect(index) => {
            if let Some(rect) = layout
                .subview
                .rows
                .get(*index)
                .and_then(|row| row.secondary)
            {
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::BluetoothForget(index) => {
            if let Some(rect) = layout.subview.rows.get(*index).and_then(|row| row.tertiary) {
                push_ripple_rect(&mut out, rect, rect.h * 0.5);
            }
        }
        ControlCentreTarget::AudioSink(index) => {
            if let Some(row) = layout.subview.rows.get(*index) {
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::PowerAction(_) => {
            for row in &layout.subview.rows {
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::PowerProfile(profile) => {
            for (candidate, rect) in
                layout.power_profile_buttons.iter().chain(
                    layout.custom.as_ref().into_iter().flat_map(|custom| {
                        custom.blocks.iter().flat_map(|block| &block.power_buttons)
                    }),
                )
            {
                if candidate == profile {
                    push_ripple_rect(&mut out, *rect, rect.h * 0.5);
                }
            }
            for row in &layout.subview.rows {
                if let Some(rect) = row.trailing {
                    push_ripple_rect(&mut out, rect, rect.h * 0.5);
                }
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::NightLightSchedule(_) => {
            for row in &layout.subview.rows {
                if let Some(rect) = row.trailing {
                    push_ripple_rect(&mut out, rect, rect.h * 0.5);
                }
                push_ripple_rect(&mut out, row.primary, look.rad(12.0));
            }
        }
        ControlCentreTarget::OpenSettings => {
            if let Some(rect) = layout.subview.footer {
                push_ripple_rect(&mut out, rect, look.rad(12.0));
            }
        }
        ControlCentreTarget::CustomTile(index) => custom_tile(*index, &mut out),
        ControlCentreTarget::MainBlock(kind) => {
            if let Some(block) = layout
                .custom
                .as_ref()
                .and_then(|custom| custom.blocks.iter().find(|block| block.kind == *kind))
            {
                push_ripple_rect(&mut out, block.rect, look.rad(16.0));
            }
        }
        _ => {}
    }
    out
}

fn hit_custom_main(
    model: &ControlCentreModel,
    custom: &CustomMainLayout,
    x: f32,
    y: f32,
) -> ControlCentreTarget {
    for block in &custom.blocks {
        if !block.rect.contains(x, y) && !block.sub_rect.contains(x, y) {
            continue;
        }
        match block.kind {
            ControlCentreBlockKind::Sliders => {
                for slider in &block.sliders {
                    if slider.layout.foot.is_some_and(|foot| foot.contains(x, y)) {
                        return ControlCentreTarget::OpenView(ControlCentreView::Audio);
                    }
                    let icon_rect = if slider.vertical {
                        dynamic_vertical_icon_rect(model, &slider.layout, slider.slider)
                    } else {
                        dynamic_slider_icon_rect(model, &slider.layout, slider.slider)
                    };
                    if match slider.slider {
                        ControlCentreSlider::Brightness
                        | ControlCentreSlider::Volume
                        | ControlCentreSlider::Mic => false,
                        _ => icon_rect.contains(x, y),
                    } {
                        return ControlCentreTarget::SliderIcon(slider.slider);
                    }
                    let track = slider.layout.track;
                    // Include the entire handle and end stops in the grab area.
                    let handle = slider.vertical
                        && (x - track.cx()).abs()
                            <= (track.w * 0.72).min(slider.layout.row.w * 0.5)
                        && y >= slider.layout.row.y
                        && y <= track.bottom() + 3.0;
                    if handle || track.contains(x, y) || slider.layout.bar.contains(x, y) {
                        return ControlCentreTarget::Slider(slider.slider);
                    }
                }
            }
            ControlCentreBlockKind::BigTiles => {
                for (tile, big) in &block.big_tiles {
                    if big.rect.contains(x, y) {
                        return tile_target(model, tile, big.bubble.contains(x, y));
                    }
                }
            }
            ControlCentreBlockKind::Tiles => {
                for (tile, small) in &block.small_tiles {
                    if small.cell.contains(x, y) {
                        return tile_target(model, tile, true);
                    }
                }
            }
            ControlCentreBlockKind::Media => {
                if let Some(media) = block.media.as_ref() {
                    if media.enabled {
                        if media.play.contains(x, y) {
                            return ControlCentreTarget::Main(ControlCentreHit::MediaPlayPause);
                        }
                        if media.previous.contains(x, y) {
                            return ControlCentreTarget::Main(ControlCentreHit::MediaPrevious);
                        }
                        if media.next.contains(x, y) {
                            return ControlCentreTarget::Main(ControlCentreHit::MediaNext);
                        }
                        let hit_half = (media.progress.h * 2.75).max(10.0);
                        if media.progress.w > 4.0
                            && x >= media.progress.x
                            && x <= media.progress.right()
                            && (y - media.progress.cy()).abs() <= hit_half
                        {
                            return ControlCentreTarget::Main(ControlCentreHit::MediaSeek);
                        }
                        if media.bg.contains(x, y) {
                            return ControlCentreTarget::Main(ControlCentreHit::MediaOpen);
                        }
                    }
                }
            }
            ControlCentreBlockKind::Power => {
                for (profile, rect) in &block.power_buttons {
                    if rect.contains(x, y) {
                        return ControlCentreTarget::PowerProfile(*profile);
                    }
                }
                return ControlCentreTarget::Panel;
            }
            ControlCentreBlockKind::Weather
            | ControlCentreBlockKind::Network
            | ControlCentreBlockKind::Agenda => {
                return ControlCentreTarget::MainBlock(block.kind);
            }
            ControlCentreBlockKind::Gauges => {}
        }
        return ControlCentreTarget::Panel;
    }
    ControlCentreTarget::Panel
}

pub(super) fn tile_target(
    model: &ControlCentreModel,
    tile: &CustomTileLayout,
    bubble_or_small: bool,
) -> ControlCentreTarget {
    let Some(config) = model.panel.tiles.get(tile.tile_index) else {
        return ControlCentreTarget::Panel;
    };
    if config.custom {
        return ControlCentreTarget::CustomTile(tile.tile_index);
    }
    match config.key.as_str() {
        "wifi" => {
            if tile.big && (!bubble_or_small || model.wifi_wired) {
                ControlCentreTarget::OpenView(ControlCentreView::Wifi)
            } else {
                ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Wifi))
            }
        }
        "bluetooth" => {
            if tile.big && !bubble_or_small {
                ControlCentreTarget::OpenView(ControlCentreView::Bluetooth)
            } else {
                ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Bluetooth))
            }
        }
        "dnd" => ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Dnd)),
        "mic" => ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Mic)),
        "sound" => ControlCentreTarget::Main(ControlCentreHit::Tile(ControlTile::Sound)),
        "profile" => ControlCentreTarget::OpenView(ControlCentreView::PowerProfile),
        "nightlight" => ControlCentreTarget::OpenView(ControlCentreView::NightLight),
        "awake" | "dark" | "airplane" | "location" | "capture" | "record" | "picker"
        | "keyboard" | "timer" | "session" | "stopwatch" | "screenshot" | "ocr" | "overview"
        | "settings" | "keybinds" | "widgets" | "gamemode" | "vpn" | "dock" | "clipboard"
        | "emoji" | "wallpaper" | "theme" | "clear" | "lock" | "phone" | "scratchpad" => {
            ControlCentreTarget::CustomTile(tile.tile_index)
        }
        _ => ControlCentreTarget::Panel,
    }
}

fn hit_subview(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    x: f32,
    y: f32,
) -> ControlCentreTarget {
    let sub = &layout.subview;
    if sub.back.contains(x, y) {
        return ControlCentreTarget::Back;
    }
    if let Some(toggle) = sub.toggle {
        if toggle.contains(x, y) {
            return ControlCentreTarget::SubviewToggle;
        }
    }
    if let Some(scan) = sub.scan {
        if scan.contains(x, y) {
            return match model.view {
                ControlCentreView::Wifi => ControlCentreTarget::WifiScan,
                ControlCentreView::Bluetooth => ControlCentreTarget::BluetoothScan,
                _ => ControlCentreTarget::Panel,
            };
        }
    }
    if let Some(password) = sub.password {
        if password.reveal.contains(x, y) {
            return ControlCentreTarget::WifiPasswordReveal;
        }
        if password.input.contains(x, y) {
            return ControlCentreTarget::WifiPasswordField;
        }
        if password.submit.contains(x, y) {
            return ControlCentreTarget::WifiPasswordSubmit;
        }
        if password.cancel.contains(x, y) {
            return ControlCentreTarget::WifiPasswordCancel;
        }
    }
    match model.view {
        ControlCentreView::Wifi => {
            for row in &sub.rows {
                if let Some(secondary) = row.secondary {
                    if secondary.contains(x, y) {
                        return ControlCentreTarget::WifiForget(row.index);
                    }
                }
                if row.primary.contains(x, y) {
                    return ControlCentreTarget::WifiNetwork(row.index);
                }
            }
        }
        ControlCentreView::Bluetooth => {
            for row in &sub.rows {
                if let Some(tertiary) = row.tertiary {
                    if tertiary.contains(x, y) {
                        return ControlCentreTarget::BluetoothForget(row.index);
                    }
                }
                if let Some(secondary) = row.secondary {
                    if secondary.contains(x, y) {
                        let Some(device) = model.bluetooth_devices.get(row.index) else {
                            continue;
                        };
                        if !device.paired {
                            return ControlCentreTarget::BluetoothPair(row.index);
                        }
                        if device.connected {
                            return ControlCentreTarget::BluetoothDisconnect(row.index);
                        }
                        return ControlCentreTarget::BluetoothConnect(row.index);
                    }
                }
                if row.primary.contains(x, y) {
                    return ControlCentreTarget::BluetoothDevice(row.index);
                }
            }
        }
        ControlCentreView::Audio => {
            for row in &sub.rows {
                if row.primary.contains(x, y) {
                    return ControlCentreTarget::AudioSink(row.index);
                }
            }
            for (index, slider) in sub.sliders.iter().enumerate() {
                if slider.icon.contains(x, y) {
                    return ControlCentreTarget::SliderIcon(ControlCentreSlider::Stream(index));
                }
                if slider.track.contains(x, y) || slider.bar.contains(x, y) {
                    return ControlCentreTarget::Slider(ControlCentreSlider::Stream(index));
                }
            }
        }
        ControlCentreView::Power => {
            for row in &sub.rows {
                if row.primary.contains(x, y) {
                    if let Some(action) = PowerActionKind::ALL.get(row.index) {
                        return ControlCentreTarget::PowerAction(*action);
                    }
                }
            }
        }
        ControlCentreView::PowerProfile => {
            let profiles = model.active_power_profiles();
            for row in &sub.rows {
                if row.primary.contains(x, y) || row.trailing.is_some_and(|r| r.contains(x, y)) {
                    if let Some(profile) = profiles.get(row.index) {
                        return ControlCentreTarget::PowerProfile(*profile);
                    }
                }
            }
        }
        ControlCentreView::NightLight => {
            if let Some(slider) = sub.sliders.first() {
                if slider.track.contains(x, y) || slider.bar.contains(x, y) {
                    return ControlCentreTarget::Slider(ControlCentreSlider::NightLightTemperature);
                }
            }
            for row in &sub.rows {
                if row.primary.contains(x, y) || row.trailing.is_some_and(|r| r.contains(x, y)) {
                    if let Some(schedule) = NightLightSchedule::ALL.get(row.index) {
                        return ControlCentreTarget::NightLightSchedule(*schedule);
                    }
                }
            }
            if let Some(footer) = sub.footer {
                if footer.contains(x, y) {
                    return ControlCentreTarget::OpenSettings;
                }
            }
        }
        ControlCentreView::Network => {
            for row in &sub.rows {
                if row.primary.contains(x, y) {
                    return ControlCentreTarget::OpenView(ControlCentreView::Wifi);
                }
            }
        }
        ControlCentreView::Studio => {
            if let Some(studio) = sub.studio.as_ref() {
                if let Some(ctx) = studio
                    .context
                    .as_ref()
                    .filter(|ctx| ctx.panel.contains(x, y))
                {
                    if ctx.close.contains(x, y) {
                        return ControlCentreTarget::Studio(StudioAction::CloseTools);
                    }
                    for &(tab, r) in &ctx.tab_buttons {
                        if r.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::SetTab(tab));
                        }
                    }
                    if let Some(insp) = ctx.inspector.as_ref() {
                        let index = insp.index;
                        if insp.remove.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::RemoveBlock(index));
                        }
                        if insp.grow_w.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ResizeBlock {
                                index,
                                dw: 1,
                                dh: 0,
                            });
                        }
                        if insp.shrink_w.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ResizeBlock {
                                index,
                                dw: -1,
                                dh: 0,
                            });
                        }
                        if insp.grow_h.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ResizeBlock {
                                index,
                                dw: 0,
                                dh: 1,
                            });
                        }
                        if insp.shrink_h.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ResizeBlock {
                                index,
                                dw: 0,
                                dh: -1,
                            });
                        }
                        if insp.lie.w > 0.0 && insp.lie.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ToggleLie(index));
                        }
                        if insp.up.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::MoveBlockUp(index));
                        }
                        if insp.down.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::MoveBlockDown(index));
                        }
                        for (style, _, rect) in &insp.style_chips {
                            if rect.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::SetBlockStyle {
                                    index,
                                    style: style.clone(),
                                });
                            }
                        }
                    }
                    for (kind, rect) in &ctx.block_chips {
                        if rect.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::AddBlock(*kind));
                        }
                    }
                    for (role, rect) in &ctx.slider_chips {
                        if rect.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ToggleSlider(*role));
                        }
                    }
                    for (lie, rect) in &ctx.slider_orient_chips {
                        if rect.contains(x, y) {
                            if let Some(idx) =
                                model.panel.block_index(ControlCentreBlockKind::Sliders)
                            {
                                let cur = model.panel.spot(ControlCentreBlockKind::Sliders).lie;
                                if cur != *lie {
                                    return ControlCentreTarget::Studio(StudioAction::ToggleLie(
                                        idx,
                                    ));
                                }
                                return ControlCentreTarget::Studio(StudioAction::SelectBlock(idx));
                            }
                        }
                    }
                    for (role, rect) in &ctx.gauge_chips {
                        if rect.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::ToggleGauge(*role));
                        }
                    }
                    if let Some(editor) = ctx.tile_editor.as_ref() {
                        if editor.done.contains(x, y) {
                            return ControlCentreTarget::Studio(
                                StudioAction::CloseCustomTileEditor,
                            );
                        }
                        for (field, rect) in &editor.fields {
                            if rect.contains(x, y) {
                                return ControlCentreTarget::Studio(
                                    StudioAction::FocusCustomTileField(*field),
                                );
                            }
                        }
                        for (glyph, rect) in &editor.icon_chips {
                            if rect.contains(x, y) {
                                return ControlCentreTarget::Studio(
                                    StudioAction::PickCustomTileIcon(*glyph),
                                );
                            }
                        }
                    }
                    for (index, _, r) in &ctx.restore_tiles {
                        if r.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::RestoreTile(*index));
                        }
                    }
                    if ctx.tile_viewport.contains(x, y) {
                        for row in &ctx.tile_rows {
                            let index = row.index;
                            if row.remove.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::RemoveTile(
                                    index,
                                ));
                            }
                            if row.big.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::ToggleTileBig(
                                    index,
                                ));
                            }
                            if row.up.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::MoveTileUp(
                                    index,
                                ));
                            }
                            if row.down.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::MoveTileDown(
                                    index,
                                ));
                            }
                            if row.edit.w > 0.0 && row.edit.contains(x, y) {
                                return ControlCentreTarget::Studio(StudioAction::EditCustomTile(
                                    index,
                                ));
                            }
                            if row.select.contains(x, y) {
                                let is_custom =
                                    model.panel.tiles.get(index).is_some_and(|t| t.custom);
                                if is_custom {
                                    return ControlCentreTarget::Studio(
                                        StudioAction::EditCustomTile(index),
                                    );
                                }
                                return ControlCentreTarget::Studio(StudioAction::ToggleTileBig(
                                    index,
                                ));
                            }
                        }
                    }
                    if ctx.add_tile.w > 0.0 && ctx.add_tile.contains(x, y) {
                        return ControlCentreTarget::Studio(StudioAction::AddCustomTile);
                    }
                    return ControlCentreTarget::Panel;
                }
                if studio.done.contains(x, y) {
                    return ControlCentreTarget::Back;
                }
                for (preset, rect) in &studio.preset_buttons {
                    if rect.contains(x, y) {
                        return ControlCentreTarget::Studio(StudioAction::Preset(*preset));
                    }
                }
                if studio.cards_toggle.contains(x, y) {
                    return ControlCentreTarget::Studio(StudioAction::ToggleCards);
                }
                if studio.undo.contains(x, y) {
                    return ControlCentreTarget::Studio(StudioAction::Undo);
                }
                if studio.redo.contains(x, y) {
                    return ControlCentreTarget::Studio(StudioAction::Redo);
                }
                if studio.reset.contains(x, y) {
                    return ControlCentreTarget::Studio(StudioAction::ResetLayout);
                }
                if studio.library.contains(x, y) {
                    return ControlCentreTarget::Studio(StudioAction::ToggleLibrary);
                }
                let badge_pad = studio.badge_size * 0.2;
                for &(action, _, r) in &studio.header_buttons {
                    let hit = rect(
                        r.x,
                        r.y - badge_pad,
                        r.w + badge_pad,
                        r.h + badge_pad,
                    );
                    if hit.contains(x, y) {
                        return ControlCentreTarget::Studio(StudioAction::ToggleHeaderButton(
                            action,
                        ));
                    }
                }
                // Hit-test floating hover `×` remove and `edit` badges before the block body.
                let hovered_idx = match &model.hover_target {
                    Some(ControlCentreTarget::Studio(StudioAction::SelectBlock(i)))
                    | Some(ControlCentreTarget::Studio(StudioAction::RemoveBlock(i)))
                    | Some(ControlCentreTarget::Studio(StudioAction::OpenProperties(i))) => Some(*i),
                    _ => None,
                };
                for (index, rect) in &studio.grid_cells {
                    if model.studio_selected == Some(*index) || hovered_idx == Some(*index) {
                        let remove_r =
                            super::studio::studio_remove_badge_sz(*rect, studio.badge_size);
                        if model.panel.blocks.len() > 1 && remove_r.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::RemoveBlock(*index));
                        }
                        let edit_r = super::studio::studio_edit_badge_sz(*rect, studio.badge_size);
                        if edit_r.contains(x, y) {
                            return ControlCentreTarget::Studio(StudioAction::OpenProperties(
                                *index,
                            ));
                        }
                    }
                }
                for (index, rect) in &studio.grid_cells {
                    if rect.contains(x, y) {
                        return ControlCentreTarget::Studio(StudioAction::SelectBlock(*index));
                    }
                }
            }
        }
        ControlCentreView::Weather | ControlCentreView::Agenda | ControlCentreView::Main => {}
    }
    ControlCentreTarget::Panel
}

// ---------------------------------------------------------------------------
// Slider value mapping
// ---------------------------------------------------------------------------

fn percent_from_x(layout: &super::SliderLayout, x: f32) -> u8 {
    let progress = ((x - layout.bar.x) / layout.bar.w.max(1.0)).clamp(0.0, 1.0);
    (progress * 100.0).round().clamp(0.0, 100.0) as u8
}

fn percent_from_y_vertical(layout: &super::SliderLayout, y: f32) -> u8 {
    let progress = ((layout.bar.bottom() - y) / layout.bar.h.max(1.0)).clamp(0.0, 1.0);
    (progress * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Maps a pointer position to 0..=100 for any extended slider (horizontal or
/// vertical standing slider).
pub fn slider_value_at_point(
    layout: &ControlCentreLayout,
    slider: ControlCentreSlider,
    x: f32,
    y: f32,
) -> Option<u8> {
    if let Some(custom) = layout.custom.as_ref() {
        for block in &custom.blocks {
            for entry in &block.sliders {
                if entry.slider == slider {
                    return Some(if entry.vertical {
                        percent_from_y_vertical(&entry.layout, y)
                    } else {
                        percent_from_x(&entry.layout, x)
                    });
                }
            }
        }
    }
    match slider {
        ControlCentreSlider::Volume => Some(super::slider_value_at(layout, SliderKind::Volume, x)),
        ControlCentreSlider::Mic => layout
            .custom
            .as_ref()
            .and_then(|custom| {
                custom
                    .blocks
                    .iter()
                    .flat_map(|block| &block.sliders)
                    .find(|entry| entry.slider == ControlCentreSlider::Mic)
            })
            .map(|entry| percent_from_x(&entry.layout, x)),
        ControlCentreSlider::NightLightTemperature => {
            layout.subview.sliders.first().map(|s| percent_from_x(s, x))
        }
        ControlCentreSlider::Stream(index) => layout
            .subview
            .sliders
            .get(index)
            .map(|s| percent_from_x(s, x)),
        ControlCentreSlider::Brightness => {
            Some(super::slider_value_at(layout, SliderKind::Brightness, x))
        }
        ControlCentreSlider::Sink(_) => None,
    }
}

pub fn slider_value_at_ext(
    layout: &ControlCentreLayout,
    slider: ControlCentreSlider,
    x: f32,
    y: f32,
) -> u8 {
    slider_value_at_point(layout, slider, x, y).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Keyboard focus targets
// ---------------------------------------------------------------------------

pub fn focus_targets(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
) -> Vec<ControlCentreTarget> {
    let mut out = Vec::new();
    if model.view == ControlCentreView::Main {
        if let Some(custom) = layout.custom.as_ref() {
            for block in &custom.blocks {
                match block.kind {
                    ControlCentreBlockKind::Sliders => {
                        for entry in &block.sliders {
                            out.push(ControlCentreTarget::Slider(entry.slider));
                        }
                    }
                    ControlCentreBlockKind::BigTiles => {
                        for (tile, _) in &block.big_tiles {
                            out.push(tile_target(model, tile, true));
                        }
                    }
                    ControlCentreBlockKind::Tiles => {
                        for (tile, _) in &block.small_tiles {
                            out.push(tile_target(model, tile, true));
                        }
                    }
                    ControlCentreBlockKind::Media => {
                        if block.media.as_ref().is_some_and(|m| m.enabled) {
                            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaPrevious));
                            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaPlayPause));
                            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaNext));
                        }
                    }
                    ControlCentreBlockKind::Weather
                    | ControlCentreBlockKind::Network
                    | ControlCentreBlockKind::Power
                    | ControlCentreBlockKind::Agenda => {
                        out.push(ControlCentreTarget::MainBlock(block.kind));
                    }
                    ControlCentreBlockKind::Gauges => {}
                }
            }
            for quick in &layout.quick {
                out.push(ControlCentreTarget::Main(ControlCentreHit::Quick(
                    quick.action,
                )));
            }
            return out;
        }
        out.push(ControlCentreTarget::Slider(ControlCentreSlider::Volume));
        out.push(ControlCentreTarget::Slider(ControlCentreSlider::Mic));
        out.push(ControlCentreTarget::Main(ControlCentreHit::Tile(
            ControlTile::Wifi,
        )));
        out.push(ControlCentreTarget::Main(ControlCentreHit::Tile(
            ControlTile::Bluetooth,
        )));
        out.push(ControlCentreTarget::Main(ControlCentreHit::Tile(
            ControlTile::Dnd,
        )));
        out.push(ControlCentreTarget::Main(ControlCentreHit::Tile(
            ControlTile::Mic,
        )));
        out.push(ControlCentreTarget::Main(ControlCentreHit::Tile(
            ControlTile::Sound,
        )));
        if layout.media.enabled {
            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaPrevious));
            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaPlayPause));
            out.push(ControlCentreTarget::Main(ControlCentreHit::MediaNext));
        }
        for (profile, _) in &layout.power_profile_buttons {
            out.push(ControlCentreTarget::PowerProfile(*profile));
        }
        for quick in &layout.quick {
            out.push(ControlCentreTarget::Main(ControlCentreHit::Quick(
                quick.action,
            )));
        }
        return out;
    }

    out.push(ControlCentreTarget::Back);
    if layout.subview.toggle.is_some() {
        out.push(ControlCentreTarget::SubviewToggle);
    }
    if layout.subview.scan.is_some() {
        out.push(match model.view {
            ControlCentreView::Wifi => ControlCentreTarget::WifiScan,
            ControlCentreView::Bluetooth => ControlCentreTarget::BluetoothScan,
            _ => ControlCentreTarget::Panel,
        });
    }
    if layout.subview.password.is_some() {
        out.push(ControlCentreTarget::WifiPasswordField);
        out.push(ControlCentreTarget::WifiPasswordReveal);
        out.push(ControlCentreTarget::WifiPasswordSubmit);
        out.push(ControlCentreTarget::WifiPasswordCancel);
    }
    match model.view {
        ControlCentreView::Wifi => {
            for index in 0..model.wifi_networks.len() {
                out.push(ControlCentreTarget::WifiNetwork(index));
            }
        }
        ControlCentreView::Bluetooth => {
            for index in 0..model.bluetooth_devices.len() {
                out.push(ControlCentreTarget::BluetoothDevice(index));
            }
        }
        ControlCentreView::Audio => {
            for index in 0..model.audio_outputs.len() {
                out.push(ControlCentreTarget::AudioSink(index));
            }
            for index in 0..layout.subview.sliders.len() {
                out.push(ControlCentreTarget::Slider(ControlCentreSlider::Stream(
                    index,
                )));
            }
        }
        ControlCentreView::Power => {
            for action in PowerActionKind::ALL {
                out.push(ControlCentreTarget::PowerAction(action));
            }
        }
        ControlCentreView::PowerProfile => {
            for profile in model.active_power_profiles() {
                out.push(ControlCentreTarget::PowerProfile(profile));
            }
        }
        ControlCentreView::NightLight => {
            out.push(ControlCentreTarget::Slider(
                ControlCentreSlider::NightLightTemperature,
            ));
            for schedule in NightLightSchedule::ALL {
                out.push(ControlCentreTarget::NightLightSchedule(schedule));
            }
            out.push(ControlCentreTarget::OpenSettings);
        }
        ControlCentreView::Network => {
            out.push(ControlCentreTarget::OpenView(ControlCentreView::Wifi));
        }
        ControlCentreView::Studio => {
            if let Some(studio) = layout.subview.studio.as_ref() {
                for &(index, _) in &studio.grid_cells {
                    out.push(ControlCentreTarget::Studio(StudioAction::SelectBlock(
                        index,
                    )));
                }
                let mut action = |a| out.push(ControlCentreTarget::Studio(a));
                for &(preset, _) in &studio.preset_buttons {
                    action(StudioAction::Preset(preset));
                }
                action(StudioAction::ToggleCards);
                if !model.studio_undo.is_empty() {
                    action(StudioAction::Undo);
                }
                if !model.studio_redo.is_empty() {
                    action(StudioAction::Redo);
                }
                action(StudioAction::ToggleLibrary);
                if let Some(ctx) = &studio.context {
                    action(StudioAction::CloseTools);
                    if let Some(insp) = &ctx.inspector {
                        if insp.lie.w > 0.0 {
                            action(StudioAction::ToggleLie(insp.index));
                        }
                        for (style, _, _) in &insp.style_chips {
                            action(StudioAction::SetBlockStyle {
                                index: insp.index,
                                style: style.clone(),
                            });
                        }
                    }
                    for &(kind, _) in &ctx.block_chips {
                        action(StudioAction::AddBlock(kind));
                    }
                    for &(role, _) in &ctx.slider_chips {
                        action(StudioAction::ToggleSlider(role));
                    }
                    for &(role, _) in &ctx.gauge_chips {
                        action(StudioAction::ToggleGauge(role));
                    }
                    for (index, _, _) in &ctx.restore_tiles {
                        action(StudioAction::RestoreTile(*index));
                    }
                    for row in &ctx.tile_rows {
                        action(StudioAction::ToggleTileBig(row.index));
                    }
                    if ctx.add_tile.w > 0.0 {
                        action(StudioAction::AddCustomTile);
                    }
                }
            }
        }
        ControlCentreView::Main | ControlCentreView::Weather | ControlCentreView::Agenda => {}
    }
    out
}

// ---------------------------------------------------------------------------
// Custom main layout builder
// ---------------------------------------------------------------------------

fn cc_block_look(model: &ControlCentreModel, kind: ControlCentreBlockKind) -> String {
    model
        .panel
        .block_styles
        .get(kind.key())
        .cloned()
        .unwrap_or_default()
}

fn cc_block_carded(model: &ControlCentreModel, kind: ControlCentreBlockKind) -> bool {
    model.panel.cards
        || !matches!(
            kind,
            ControlCentreBlockKind::Sliders
                | ControlCentreBlockKind::BigTiles
                | ControlCentreBlockKind::Tiles
        )
}

/// CcBlock's inset inside its card: 12dp all round, except the media card
/// (flush) and the classic ring gauges (16dp wide, 14dp tall insets).
fn cc_block_pad(
    model: &ControlCentreModel,
    look: &LookConfig,
    kind: ControlCentreBlockKind,
    grid: bool,
) -> (f32, f32) {
    if !cc_block_carded(model, kind) || kind == ControlCentreBlockKind::Media {
        return (0.0, 0.0);
    }
    let style = cc_block_look(model, kind);
    if !grid && kind == ControlCentreBlockKind::Gauges && (style.is_empty() || style == "rings") {
        return (look.dp(8.0).max(4.0), look.dp(14.0).max(8.0));
    }
    (look.dp(12.0).max(6.0), look.dp(12.0).max(6.0))
}

fn cc_block_has_pieces(model: &ControlCentreModel, kind: ControlCentreBlockKind) -> bool {
    match kind {
        ControlCentreBlockKind::Sliders => !model.panel.sliders.is_empty(),
        ControlCentreBlockKind::BigTiles => model.panel.tiles.iter().any(|t| t.big),
        ControlCentreBlockKind::Tiles => model.panel.tiles.iter().any(|t| !t.big),
        ControlCentreBlockKind::Gauges => !model.panel.gauges.is_empty(),
        _ => true,
    }
}

/// Builds one block's content at a content origin. `avail_h` is the height
/// the grid box gives the content (used by the network graph, standing
/// sliders and spreading lying sliders); `cols` is the small-tile column
/// count from the grid spot. Returns the block (rect not yet set to the
/// outer card) and the content's natural height.
#[allow(clippy::too_many_arguments)]
fn build_block_content(
    model: &ControlCentreModel,
    look: &LookConfig,
    kind: ControlCentreBlockKind,
    content_x: f32,
    content_y: f32,
    content_w: f32,
    grid: bool,
    avail_h: Option<f32>,
    cols: usize,
) -> Option<(CustomBlockLayout, f32)> {
    let gap = if grid {
        look.dp(12.0).max(6.0)
    } else {
        look.dp(8.0).max(4.0)
    };
    let style = cc_block_look(model, kind);
    let mut block = CustomBlockLayout {
        kind,
        rect: rect(content_x, content_y, content_w, 0.0),
        sliders: Vec::new(),
        big_tiles: Vec::new(),
        small_tiles: Vec::new(),
        media: None,
        gauges: Vec::new(),
        sub_rect: rect(content_x, content_y, content_w, 0.0),
        power_buttons: Vec::new(),
    };
    let height: f32 = match kind {
        ControlCentreBlockKind::Sliders => {
            let roles = model.panel.sliders.clone();
            if roles.is_empty() {
                return None;
            }
            let spot = model.panel.spot(kind);
            if spot.lie {
                // CcBlock lying: each slider as tall as its handle
                // (bold 64, thin 36, plain/wavy 50), 8dp between.
                let each = match style.as_str() {
                    "bold" => look.dp(64.0).max(48.0),
                    "thin" => look.dp(36.0).max(28.0),
                    _ => look.dp(50.0).max(36.0),
                };
                let n = roles.len().max(1) as f32;
                let spacing = match avail_h {
                    Some(avail) if roles.len() > 1 => {
                        ((avail - n * each) / (n - 1.0)).max(look.dp(8.0).max(4.0))
                    }
                    _ => look.dp(8.0).max(4.0),
                };
                let mut cursor = content_y;
                if avail_h.is_some() && roles.len() == 1 {
                    cursor += ((avail_h.unwrap_or(each) - each) * 0.5).max(0.0);
                }
                for role in &roles {
                    let layout = build_slider(
                        rect(content_x, cursor, content_w, each),
                        look,
                        *role == SliderRole::Volume,
                    );
                    block.sliders.push(CustomSliderLayout {
                        slider: role.slider(),
                        layout,
                        vertical: false,
                    });
                    cursor += each + spacing;
                }
                (cursor - spacing - content_y).max(each)
            } else {
                let n = roles.len().max(1) as f32;
                let col_w = ((content_w - gap * (n - 1.0)) / n).max(36.0);
                let standing_h = avail_h.unwrap_or_else(|| look.dp(160.0).max(120.0));
                for (i, role) in roles.iter().enumerate() {
                    let col_x = content_x + i as f32 * (col_w + gap);
                    let row_rect = rect(col_x, content_y, col_w, standing_h);
                    // CcStandingSlider: a 38dp-wide track (rotated Slider size m)
                    // spanning the room, with the volume picker foot beneath it.
                    let foot_w = look.dp(50.0).max(32.0);
                    let foot_h = look.dp(38.0).max(28.0);
                    let has_foot = *role == SliderRole::Volume;
                    let reserve = if has_foot {
                        foot_h + look.dp(8.0).max(4.0)
                    } else {
                        0.0
                    };
                    let top_pad = look.dp(4.0).max(2.0);
                    let bar_w = look
                        .dp(38.0)
                        .max(24.0)
                        .min((col_w - look.dp(8.0).max(4.0)).max(24.0));
                    let bar = rect(
                        col_x + col_w * 0.5 - bar_w * 0.5,
                        content_y + top_pad,
                        bar_w,
                        (standing_h - top_pad - reserve).max(40.0),
                    );
                    let icon_size = look.dp(20.0).max(14.0).min(bar_w);
                    let icon = rect(
                        col_x + col_w * 0.5 - icon_size * 0.5,
                        bar.bottom() - icon_size - look.dp(6.0),
                        icon_size,
                        icon_size,
                    );
                    let foot = has_foot.then(|| {
                        rect(
                            col_x + col_w * 0.5 - foot_w * 0.5,
                            content_y + standing_h - foot_h,
                            foot_w,
                            foot_h,
                        )
                    });
                    let value = rect(col_x, content_y, col_w, look.dp(14.0));
                    block.sliders.push(CustomSliderLayout {
                        slider: role.slider(),
                        layout: super::SliderLayout {
                            row: row_rect,
                            icon,
                            track: bar,
                            bar,
                            value,
                            foot,
                        },
                        vertical: true,
                    });
                }
                standing_h
            }
        }
        ControlCentreBlockKind::BigTiles => {
            let big_tiles: Vec<(usize, &super::PanelTileConfig)> = model
                .panel
                .tiles
                .iter()
                .enumerate()
                .filter(|(_, t)| t.big)
                .collect();
            if big_tiles.is_empty() {
                return None;
            }
            // CcBlock: two to a row in the column, three grid columns each
            // on the laid-out grid. Compact look is 48dp, the rest 64dp.
            let per_row = if grid { (cols / 3).max(1) } else { 2 };
            let tile_w = ((content_w - gap * (per_row - 1) as f32) / per_row as f32).max(40.0);
            let big_h = if style == "compact" {
                look.dp(48.0).max(40.0)
            } else {
                look.dp(64.0).max(48.0)
            };
            for (i, (tile_index, _)) in big_tiles.iter().enumerate() {
                let col = i % per_row;
                let row = i / per_row;
                let tile_rect = rect(
                    content_x + col as f32 * (tile_w + gap),
                    content_y + row as f32 * (big_h + gap),
                    tile_w,
                    big_h,
                );
                block.big_tiles.push((
                    CustomTileLayout {
                        tile_index: *tile_index,
                        big: true,
                    },
                    build_big_tile(tile_rect, look),
                ));
            }
            let rows = (big_tiles.len() + per_row - 1) / per_row;
            rows as f32 * big_h + rows.saturating_sub(1) as f32 * gap
        }
        ControlCentreBlockKind::Tiles => {
            let small_tiles: Vec<(usize, &super::PanelTileConfig)> = model
                .panel
                .tiles
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.big)
                .collect();
            if small_tiles.is_empty() {
                return None;
            }
            // CcSmallTile: the tile fills its column's width, its name in
            // the 20dp under it (icons-only look drops the name).
            let per_row = cols.max(1);
            let cell_w = ((content_w - gap * (per_row - 1) as f32) / per_row as f32)
                .floor()
                .max(24.0);
            let labelled = style != "icons";
            let tile_h = cell_w
                + if labelled {
                    look.dp(24.0).max(16.0)
                } else {
                    0.0
                };
            for (i, (tile_index, _)) in small_tiles.iter().enumerate() {
                let col = i % per_row;
                let row = i / per_row;
                let cell = rect(
                    content_x + col as f32 * (cell_w + gap),
                    content_y + row as f32 * (tile_h + gap),
                    cell_w,
                    tile_h,
                );
                block.small_tiles.push((
                    CustomTileLayout {
                        tile_index: *tile_index,
                        big: false,
                    },
                    build_small_tile(cell, cell_w, look),
                ));
            }
            let rows = (small_tiles.len() + per_row - 1) / per_row;
            rows as f32 * tile_h + rows.saturating_sub(1) as f32 * gap
        }
        ControlCentreBlockKind::Media => {
            // CcMedia's card look (84dp). Other looks keep the card geometry.
            let media_h = look.dp(84.0).max(72.0);
            let card = rect(content_x, content_y, content_w, media_h);
            block.media = Some(super::build_media_card(card, look, model.media.is_some()));
            media_h
        }
        ControlCentreBlockKind::Gauges => {
            let roles = model.panel.gauges.clone();
            if roles.is_empty() {
                return None;
            }
            let n = roles.len().max(1);
            let look_name = if style.is_empty() {
                "rings"
            } else {
                style.as_str()
            };
            let stretch = matches!(look_name, "tiles" | "graph");
            let col_gap = if stretch {
                look.dp(8.0).max(4.0)
            } else if look_name == "bars" {
                look.dp(20.0).max(10.0)
            } else {
                0.0
            };
            let row_gap = if stretch {
                look.dp(8.0).max(4.0)
            } else {
                look.dp(12.0).max(6.0)
            };
            let least = match look_name {
                "bars" => look.dp(180.0),
                "tiles" => look.dp(104.0),
                "compact" => look.dp(112.0),
                "graph" => look.dp(140.0),
                _ => look.dp(88.0),
            }
            .max(64.0);
            let classic_rings = !grid && (look_name == "rings");
            let per_row = if classic_rings {
                n.min(4)
            } else {
                let most = (((content_w + col_gap) / (least + col_gap)).floor() as usize)
                    .clamp(1, n.max(1));
                let rows = (n + most - 1) / most;
                (n + rows - 1) / rows.max(1)
            }
            .max(1);
            let cell_w = ((content_w - col_gap * (per_row - 1) as f32) / per_row as f32).max(24.0);
            let ring = look.dp(42.0).max(30.0).min((cell_w - 4.0).max(24.0));
            let label_size = look.fs(10.5).max(8.5);
            let detail_size = look.fs(8.5).max(7.5);
            let gauge_h =
                ring + look.dp(3.0).max(2.0) + line_height(label_size) + line_height(detail_size);
            let rows = (n + per_row - 1) / per_row;
            for i in 0..n {
                let col = i % per_row;
                let row = i / per_row;
                let cell_x = content_x + col as f32 * (cell_w + col_gap);
                let cell_y = content_y + row as f32 * (gauge_h + row_gap);
                block.gauges.push(super::GaugeLayout {
                    cell: rect(cell_x, cell_y, cell_w, gauge_h),
                    ring: rect(cell_x + cell_w * 0.5 - ring * 0.5, cell_y, ring, ring),
                });
            }
            rows as f32 * gauge_h + rows.saturating_sub(1) as f32 * row_gap
        }
        ControlCentreBlockKind::Weather => {
            let h = if style == "line" {
                look.dp(40.0).max(32.0)
            } else if model.weather.is_some() {
                look.dp(76.0).max(60.0)
            } else {
                look.dp(56.0).max(44.0)
            };
            block.sub_rect = rect(content_x, content_y, content_w, h);
            h
        }
        ControlCentreBlockKind::Network => {
            // CcNetwork's graph look is 96dp (line look 40dp) and fills the
            // height its grid box gives it.
            let natural = if style == "line" {
                look.dp(40.0).max(32.0)
            } else {
                look.dp(96.0).max(76.0)
            };
            let h = avail_h.unwrap_or(natural).max(natural);
            block.sub_rect = rect(content_x, content_y, content_w, h);
            h
        }
        ControlCentreBlockKind::Power => {
            // CcPower's buttons look: a 26dp head (icons/list looks have
            // none) over 48dp buttons, 4dp apart.
            let head_h = if matches!(style.as_str(), "icons" | "list") {
                0.0
            } else {
                look.dp(26.0).max(18.0)
            };
            let button_h = look.dp(48.0).max(36.0);
            let h = head_h + button_h;
            block.sub_rect = rect(content_x, content_y, content_w, h);
            let profiles = model.active_power_profiles();
            let gap = look.dp(4.0).max(2.0);
            let n = profiles.len().max(1) as f32;
            let widget_w = ((content_w - gap * (n - 1.0)) / n).max(30.0);
            block.power_buttons = profiles
                .iter()
                .enumerate()
                .map(|(index, profile)| {
                    (
                        *profile,
                        rect(
                            content_x + index as f32 * (widget_w + gap),
                            content_y + head_h,
                            widget_w,
                            button_h,
                        ),
                    )
                })
                .collect();
            h
        }
        ControlCentreBlockKind::Agenda => {
            let rows = model.agenda.len().min(3).max(1);
            let h = look.dp(24.0)
                + rows as f32 * look.dp(38.0).max(30.0)
                + rows.saturating_sub(1) as f32 * look.dp(4.0);
            block.sub_rect = rect(content_x, content_y, content_w, h);
            h
        }
    };
    if height <= 0.0 {
        return None;
    }
    Some((block, height))
}

/// One block laid out at an outer (card) origin. `drop` centres the content
/// inside a taller grid box; the card itself fills `avail_h` when given.
#[allow(clippy::too_many_arguments)]
fn build_block_outer(
    model: &ControlCentreModel,
    look: &LookConfig,
    kind: ControlCentreBlockKind,
    outer_x: f32,
    outer_y: f32,
    outer_w: f32,
    grid: bool,
    avail_h: Option<f32>,
    cols: usize,
    drop: f32,
) -> Option<CustomBlockLayout> {
    let (pad_x, pad_y) = cc_block_pad(model, look, kind, grid);
    let content_x = outer_x + pad_x;
    let content_w = (outer_w - pad_x * 2.0).max(40.0);
    let avail_content = avail_h.map(|h| (h - pad_y * 2.0).max(0.0));
    // Only the network graph and the sliders use the height they are given.
    let content_avail = match kind {
        ControlCentreBlockKind::Sliders | ControlCentreBlockKind::Network => avail_content,
        _ => None,
    };
    let (mut block, natural) = build_block_content(
        model,
        look,
        kind,
        content_x,
        outer_y + pad_y + drop,
        content_w,
        grid,
        content_avail,
        cols,
    )?;
    let total = avail_h.unwrap_or(natural + pad_y * 2.0);
    block.rect = rect(outer_x, outer_y, outer_w, total);
    if kind == ControlCentreBlockKind::Media {
        if let Some(media) = block.media.as_mut() {
            media.bg = block.rect;
        }
    }
    if block.sub_rect.h <= 0.0 {
        block.sub_rect = rect(content_x, outer_y + pad_y + drop, content_w, natural);
    }
    Some(block)
}

/// The block's natural outer height (card plus padding), measured at a
/// dummy origin.
fn measure_block_outer(
    model: &ControlCentreModel,
    look: &LookConfig,
    kind: ControlCentreBlockKind,
    outer_w: f32,
    grid: bool,
    cols: usize,
) -> Option<f32> {
    build_block_outer(model, look, kind, 0.0, 0.0, outer_w, grid, None, cols, 0.0)
        .map(|block| block.rect.h)
}

pub fn build_custom_main(
    model: &ControlCentreModel,
    look: &LookConfig,
    content_x: f32,
    start_y: f32,
    content_w: f32,
) -> CustomMainLayout {
    let block_gap = look.dp(12.0).max(6.0);
    let shown: Vec<ControlCentreBlockKind> = model
        .panel
        .blocks
        .iter()
        .copied()
        .filter(|kind| cc_block_has_pieces(model, *kind))
        .collect();

    // Lucid draws the laid-out grid only on the main view while it fits the
    // screen; otherwise the single column it always was.
    let grid_used = model.panel.grid_used_cols();
    let grid_unit = look.dp(52.0).max(36.0);
    let grid_gap = look.dp(12.0).max(6.0);
    let grid_span =
        |n: u16| -> f32 { n as f32 * grid_unit + (n.saturating_sub(1)) as f32 * grid_gap };
    let screen_w = if model.screen_w > 0.0 {
        model.screen_w
    } else {
        1280.0
    };
    let grid_panel_w = grid_span(grid_used.len() as u16) + look.dp(16.0).max(8.0) * 2.0;
    let grid_mode = model.panel.grid_laid_out()
        && !shown.is_empty()
        && screen_w >= grid_panel_w + look.dp(34.0).max(16.0);

    if !grid_mode {
        let mut y = start_y;
        let mut blocks = Vec::new();
        for kind in model.panel.column_order() {
            if !shown.contains(&kind) {
                continue;
            }
            let cols = 6usize;
            let Some(block) = build_block_outer(
                model, look, kind, content_x, y, content_w, false, None, cols, 0.0,
            ) else {
                continue;
            };
            y += block.rect.h + block_gap;
            blocks.push(block);
        }
        let total = if blocks.is_empty() {
            0.0
        } else {
            (y - block_gap - start_y).max(0.0)
        };
        return CustomMainLayout {
            height: total,
            blocks,
            grid: None,
        };
    }

    // --- the laid-out grid (Prefs.systemGridPlace / Fill, System.qml) ---
    let unit = if grid_span(grid_used.len() as u16) > content_w && !grid_used.is_empty() {
        ((content_w - grid_gap * (grid_used.len() - 1) as f32) / grid_used.len() as f32).max(24.0)
    } else {
        grid_unit
    };
    let span = |n: u16| -> f32 { n as f32 * unit + (n.saturating_sub(1)) as f32 * grid_gap };
    let col_index = |x: u16| -> usize { grid_used.iter().position(|c| *c == x).unwrap_or(0) };

    // Fit each saved spot, then place: rising as far as the blocks above in
    // its columns allow, with no empty rows left between.
    #[derive(Clone, Copy)]
    struct Placed {
        kind: ControlCentreBlockKind,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
        lie: bool,
        need: u16,
        own_h: u16,
        natural: f32,
        index: usize,
    }
    let mut fitted: Vec<Placed> = Vec::new();
    for (index, kind) in shown.iter().enumerate() {
        let saved = model.panel.saved_spot(*kind);
        let raw = saved.unwrap_or(super::PanelGridSpot {
            x: 0,
            y: 0,
            w: 6,
            h: 1,
            lie: true,
        });
        let clamped = super::PanelConfig::clamp_spot(*kind, raw);
        let (fx, fy, fw, fh, lie) = (clamped.x, clamped.y, clamped.w, clamped.h, clamped.lie);
        let outer_w = span(fw);
        let cols = fw as usize;
        let natural = measure_block_outer(model, look, *kind, outer_w, true, cols).unwrap_or(0.0);
        let need =
            (((natural + grid_gap) / (look.dp(20.0).max(12.0) + grid_gap)).ceil() as u16).max(1);
        let h = fh.max(1).max(need);
        fitted.push(Placed {
            kind: *kind,
            x: fx,
            y: fy,
            w: fw,
            h,
            lie,
            need,
            own_h: fh.max(1),
            natural,
            index,
        });
    }
    let stretches = |p: &Placed| -> bool {
        let style = cc_block_look(model, p.kind);
        match p.kind {
            ControlCentreBlockKind::Sliders => !p.lie,
            ControlCentreBlockKind::Gauges => matches!(style.as_str(), "tiles" | "graph"),
            ControlCentreBlockKind::Network => style != "line",
            _ => false,
        }
    };
    let has_saved = |p: &Placed| model.panel.saved_spot(p.kind).is_some();
    let mut order: Vec<usize> = (0..fitted.len()).collect();
    order.sort_by(|a, b| {
        let (p, q) = (&fitted[*a], &fitted[*b]);
        (p.y, p.x, p.index).cmp(&(q.y, q.x, q.index))
    });
    let mut placed: Vec<Placed> = Vec::new();
    for oi in order {
        let mut p = fitted[oi];
        if has_saved(&p) {
            p.y = placed
                .iter()
                .filter(|t| t.x < p.x + p.w && p.x < t.x + t.w)
                .map(|t| t.y + t.h)
                .max()
                .unwrap_or(0);
        } else {
            p.y = placed.iter().map(|t| t.y + t.h).max().unwrap_or(0);
        }
        placed.push(p);
    }
    // Fill: the last block in each column runs down to the foot, unless it
    // puts its height to use or only a strip or two is left.
    let bottom = placed.iter().map(|p| p.y + p.h).max().unwrap_or(0);
    for i in 0..placed.len() {
        let p = placed[i];
        let under = placed
            .iter()
            .enumerate()
            .any(|(j, q)| j != i && q.y >= p.y + p.h && q.x < p.x + p.w && p.x < q.x + q.w);
        let room = bottom.saturating_sub(p.y + p.h);
        if !(under || room == 0 || (room > 2 && !stretches(&p))) {
            placed[i].h = bottom - p.y;
        }
    }
    // Row edges in pixels: just under the tallest block ending on the row.
    let mut boundaries: Vec<u16> = Vec::new();
    for p in &placed {
        for v in [p.y, p.y + p.h] {
            if !boundaries.contains(&v) {
                boundaries.push(v);
            }
        }
    }
    boundaries.sort_unstable();
    let mut at: std::collections::BTreeMap<u16, f32> = std::collections::BTreeMap::new();
    let mut last = 0.0f32;
    for row in &boundaries {
        let mut val = last;
        for p in &placed {
            if p.y + p.h == *row {
                let extra =
                    (p.own_h.saturating_sub(p.need)) as f32 * (look.dp(20.0).max(12.0) + grid_gap);
                let top = at.get(&p.y).copied().unwrap_or(0.0);
                val = val.max(top + p.natural + extra + grid_gap);
            }
        }
        at.insert(*row, val);
        last = val;
    }
    let total_h = (at.values().copied().fold(0.0f32, f32::max) - grid_gap).max(0.0);

    let mut blocks = Vec::new();
    for p in &placed {
        let ci = col_index(p.x);
        let box_x = content_x + ci as f32 * (unit + grid_gap);
        let box_w = span(p.w);
        let box_y = start_y + at.get(&p.y).copied().unwrap_or(0.0);
        let box_h = (at.get(&(p.y + p.h)).copied().unwrap_or(0.0)
            - grid_gap
            - at.get(&p.y).copied().unwrap_or(0.0))
        .max(0.0);
        let cols = p.w as usize;
        let natural = measure_block_outer(model, look, p.kind, box_w, true, cols).unwrap_or(box_h);
        let centered = matches!(
            p.kind,
            ControlCentreBlockKind::BigTiles
                | ControlCentreBlockKind::Gauges
                | ControlCentreBlockKind::Media
                | ControlCentreBlockKind::Power
        );
        let drop = if centered {
            ((box_h - natural) * 0.5).max(0.0)
        } else if p.kind == ControlCentreBlockKind::Sliders && p.lie {
            0.0
        } else {
            0.0
        };
        if let Some(block) = build_block_outer(
            model,
            look,
            p.kind,
            box_x,
            box_y,
            box_w,
            true,
            Some(box_h),
            cols,
            drop,
        ) {
            blocks.push(block);
        }
    }
    CustomMainLayout {
        height: total_h,
        blocks,
        grid: Some(CustomGridGeometry {
            x: content_x,
            pitch: unit + grid_gap,
            cols: grid_used,
        }),
    }
}

// ---------------------------------------------------------------------------
// Morph geometry
// ---------------------------------------------------------------------------

/// Geometry/anchor morph for the System pill opening into the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlCentreMorph {
    pub progress: f32,
    pub panel: Rect,
    pub radius: f32,
    pub origin: (f32, f32),
    pub scale: f32,
    pub translate_x: f32,
    pub translate_y: f32,
    pub alpha: f32,
    pub content_alpha: f32,
    pub blur: f32,
    pub backdrop_alpha: f32,
}

/// Computes the Lucid-style panel morph for both the full bar (panel unfolds
/// down from the strip) and floating island/notch bars (panel rises out of the
/// System pill). `elapsed` is seconds since opening/closing began.
pub fn control_centre_morph(
    model: &ControlCentreModel,
    layout: &ControlCentreLayout,
    look: &LookConfig,
    elapsed: f32,
    closing: bool,
    reduced: bool,
) -> ControlCentreMorph {
    // Mirrors the notifications shade entry (`notify_ui::motion`):
    // the panel rect morphs from the anchor pill (right edge pinned)
    // on the emphasized-decel curve while the unscaled content fades
    // in behind a delay and is clipped to the morphing rect; a
    // linear-decay blur overlay softens the first frames. Exit is
    // the emphasized-accel reverse with a (1-t)^1.4 content fade.
    let panel = layout.panel;
    let morph_ms = look.bar_ms(360.0);
    let duration_ms = if closing {
        look.bar_ms(200.0)
    } else {
        morph_ms
    };
    let duration = (duration_ms / 1000.0).max(0.01);
    let frac = |e_ms: f32, d_ms: f32| -> f32 {
        if d_ms <= 0.0 {
            if e_ms >= 0.0 {
                1.0
            } else {
                0.0
            }
        } else {
            (e_ms / d_ms).clamp(0.0, 1.0)
        }
    };
    let linear = (elapsed / duration).clamp(0.0, 1.0);
    // Entry overshoots slightly (y2 > 1) and settles back; exit clamps.
    let p = if reduced {
        if closing {
            0.0
        } else {
            1.0
        }
    } else if closing {
        (1.0 - crate::render::paint::cubic_bezier_ease(linear, 0.3, 0.0, 0.8, 0.15)).clamp(0.0, 1.0)
    } else {
        crate::render::paint::cubic_bezier_ease(linear, 0.05, 0.7, 0.1, 1.12).max(0.0)
    };
    let start = model.anchor.unwrap_or(Rect {
        x: panel.cx() - panel.w * 0.5,
        y: panel.y - look.dp(8.0),
        w: panel.w,
        h: look.dp(30.0),
    });
    let mix = |from: f32, to: f32| from + (to - from) * p;
    let w = mix(start.w, panel.w);
    let h = mix(start.h, panel.h);
    let current = Rect {
        x: mix(start.x + start.w, panel.x + panel.w) - w,
        y: mix(start.y, panel.y),
        w,
        h,
    };
    let radius = mix((start.h * 0.5).min(layout.radius), layout.radius);
    let content_alpha = if reduced {
        if closing {
            0.0
        } else {
            1.0
        }
    } else if closing {
        p.powf(1.4)
    } else {
        let delay_ms = look.bar_ms(70.0);
        let fade_ms = look.bar_ms(180.0);
        let t = frac(elapsed * 1000.0 - delay_ms, fade_ms);
        1.0 - (1.0 - t).powi(3)
    };
    let blur = if reduced {
        0.0
    } else if closing {
        look.dp(16.0) * (1.0 - p)
    } else {
        look.dp(16.0) * (1.0 - frac(elapsed * 1000.0, look.bar_ms(200.0)))
    };
    ControlCentreMorph {
        progress: p,
        panel: current,
        radius,
        origin: (panel.cx(), panel.y),
        scale: 1.0,
        translate_x: 0.0,
        translate_y: 0.0,
        alpha: 1.0,
        content_alpha,
        blur,
        backdrop_alpha: p,
    }
}

/// Applies the morph to a fully-painted content scene: draws the interpolated
/// panel shell and scales/fades/blur the content around the anchor pivot.
pub fn apply_morph_scene(
    content: Scene,
    layout: &ControlCentreLayout,
    theme: &ThemePalette,
    look: &LookConfig,
    morph: &ControlCentreMorph,
) -> Scene {
    let mut frame = Scene::new([0.0; 4]);
    let fill = color_alpha(
        rgba(theme.surface_container, 1.0),
        super::glass_alpha(look) * morph.alpha,
    );
    let border = color_alpha(rgba(theme.outline_variant, 1.0), 0.45 * morph.alpha);
    let radii = look.bar_panel_radii(
        morph.radius,
        (morph.panel.x, morph.panel.right()),
        None,
    );
    frame.outlined_round_rect_radii(
        morph.panel.x,
        morph.panel.y,
        morph.panel.w,
        morph.panel.h,
        radii,
        1.0,
        fill,
        border,
    );
    if morph.content_alpha > 0.001 {
        // Content stays unscaled (only faded); the caller clips to
        // the morphing panel rect, like the notifications entry.
        let _ = layout;
        frame.append_transformed(
            &content,
            (morph.translate_x, morph.translate_y),
            morph.content_alpha,
        );
    }
    if morph.blur > 0.25 {
        frame.blurred_clipped(
            morph.blur,
            crate::render::BlurClip {
                rect: [morph.panel.x, morph.panel.y, morph.panel.w, morph.panel.h],
                radius: morph.radius,
                feather: 0.0,
            },
        )
    } else {
        frame
    }
}

/// Paint is kept in a sibling module; re-exported here for discoverability.
pub fn paint_subview_scene(
    scene: &mut Scene,
    model: &ControlCentreModel,
    theme: &ThemePalette,
    look: &LookConfig,
    layout: &ControlCentreLayout,
    anim: &ControlCentreAnim,
) {
    super::views_paint::paint_subview(scene, model, theme, look, layout, anim);
}
