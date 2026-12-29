// SPDX-License-Identifier: MPL-2.0
//! Generic Configure System page renderer for declarative.

use crate::render::icon_vcenter;
use bwliss_shell::shell_prefs::{current_value, gate_open_with, gate_reason_with};
use bwliss_shell::prefs_schema::{
    glass, CurrentValue, EasingValue, PrefChoice, PrefControl,
    PrefPage, PrefRow, PrefSection, PrefSectionLayout,
};

use super::{
    capped_text, lerp_color, overlay_for, paint_hit_ripple, paint_switch, settings_slider_key,
    text_vcenter, with_alpha, EasingDragTarget, FontFamily, Palette, Rect, RippleSurface, Scene,
    SettingsAnim, SettingsHit, SettingsLayout, SettingsModel, TextAnchor, TypeRole,
};
use crate::render::Rgba;
use bwliss_shell::theme::ThemePalette;

pub const FONT_ITEM_H: f32 = 36.0;
const FONT_SEARCH_H: f32 = 36.0;
const FONT_PANEL_PAD: f32 = 6.0;
pub const FONT_VISIBLE_ROWS: usize = 6;

#[derive(Clone, Debug)]
pub struct FontPanelLayout {
    pub panel: Rect,
    pub search: Rect,
    pub list: Rect,
    pub track: Rect,
    pub thumb: Rect,
    pub items: Vec<(String, Rect, usize)>,
    pub total: usize,
    pub visible_rows: usize,
    pub first_visible: usize,
    pub scroll_rows: f32,
}

const ROW_PAD: f32 = 22.0;
const SECTION_GAP: f32 = 24.0;
const ROW_GAP: f32 = 4.0;
const GRID_GAP: f32 = 4.0;
const STEPPER_W: f32 = 132.0;
const STEPPER_H: f32 = 34.0;
const STEPPER_BTN_W: f32 = 34.0;

#[derive(Clone, Debug)]
pub struct PrefRowLayout {
    pub key: &'static str,
    pub control: PrefControl,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    pub rect: Rect,
    pub control_rect: Rect,
    pub choices: Vec<(PrefChoice, Rect)>,
    pub glass_segments: Vec<(f32, &'static str, Rect)>,
    pub stepper_minus: Option<Rect>,
    pub stepper_plus: Option<Rect>,
    pub inline_choice: bool,
    pub radii: [f32; 4],
    pub font_panel: Option<FontPanelLayout>,

    pub module_open: Option<(usize, Rect)>,
}

impl PrefRowLayout {
    pub fn toggle_hit(&self) -> Option<SettingsHit> {
        if !self.enabled {
            return None;
        }
        match self.control {
            PrefControl::Toggle { key } => Some(SettingsHit::PrefToggle(key)),
            _ => None,
        }
    }

    pub fn choice_hit(&self, x: f32, y: f32) -> Option<SettingsHit> {
        if !self.enabled {
            return None;
        }
        self.choices
            .iter()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(choice, _)| SettingsHit::PrefChoice(self.key, choice.value))
    }

    pub fn glass_hit(&self, x: f32, y: f32) -> Option<SettingsHit> {
        if !self.enabled || !self.control_rect.contains(x, y) {
            return None;
        }
        self.glass_segments
            .iter()
            .find(|(_, _, rect)| rect.contains(x, y))
            .or_else(|| {
                self.glass_segments.iter().min_by(|(_, _, a), (_, _, b)| {
                    (a.cx() - x)
                        .abs()
                        .partial_cmp(&(b.cx() - x).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            })
            .map(|(level, _, _)| SettingsHit::PrefValue(self.key, *level))
    }

    pub fn stepper_hit(&self, current: f32, x: f32, y: f32) -> Option<SettingsHit> {
        if !self.enabled {
            return None;
        }
        let PrefControl::Number { min, max, step, .. } = self.control else {
            return None;
        };
        if self.stepper_minus.is_some_and(|r| r.contains(x, y)) {
            let next = ((current - step).max(min) * 100.0).round() / 100.0;
            return Some(SettingsHit::PrefValue(self.key, next));
        }
        if self.stepper_plus.is_some_and(|r| r.contains(x, y)) {
            let next = ((current + step).min(max) * 100.0).round() / 100.0;
            return Some(SettingsHit::PrefValue(self.key, next));
        }
        None
    }

    pub fn slider_value(&self, x: f32) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        match self.control {
            PrefControl::Number { min, max, step, .. } => {
                let t = crate::render::slider::fraction_at(self.control_rect, 4., x);
                let steps = ((max - min) / step).round();
                let value = min + (steps * t).round() * step;
                Some(((value * 100.0).round() / 100.0).clamp(min, max))
            }
            _ => None,
        }
    }
}

fn choice_is_inline(options: &[PrefChoice], width: f32) -> bool {
    options.len() >= 2
        && options.len() <= 3
        && width >= 480.0
        && options.iter().all(|c| c.label.chars().count() <= 11)
}

fn inline_choice_width(options: &[PrefChoice], row_w: f32) -> f32 {
    let per = options
        .iter()
        .map(|c| (c.label.chars().count() as f32 * 8.0 + 34.0).clamp(76.0, 118.0))
        .fold(0.0_f32, f32::max);
    let wanted = per * options.len() as f32 + (options.len().saturating_sub(1)) as f32 * 2.0;
    wanted.min((row_w * 0.50).max(168.0)).max(156.0)
}

fn choice_columns(options: &[PrefChoice], width: f32) -> usize {
    let available = (width - ROW_PAD * 2.0).max(1.0);
    let capacity = (((available + 2.0) / 108.0).floor() as usize).clamp(2, 4);
    options
        .len()
        .max(1)
        .div_ceil(options.len().max(1).div_ceil(capacity))
}

fn row_height(control: PrefControl, width: f32, has_description: bool) -> f32 {
    match control {
        PrefControl::Toggle { .. } => {
            if has_description {
                72.0
            } else {
                58.0
            }
        }
        PrefControl::Choice { options, .. } => {
            if choice_is_inline(options, width) {
                if has_description {
                    74.0
                } else {
                    60.0
                }
            } else {
                let base = if has_description { 104.0 } else { 86.0 };
                base + 42.0
                    * options
                        .len()
                        .div_ceil(choice_columns(options, width))
                        .saturating_sub(1) as f32
            }
        }
        PrefControl::MultiChoice { options, .. } => {
            let cols = multi_choice_columns(width);
            let rows = options.len().div_ceil(cols);
            let header = if has_description { 84.0 } else { 64.0 };
            header + rows as f32 * 40.0 + (rows.saturating_sub(1) as f32) * 6.0 + 18.0
        }
        PrefControl::Dropdown { .. } | PrefControl::FontChoice { .. } => {
            if has_description {
                104.0
            } else {
                88.0
            }
        }
        PrefControl::Action { .. } => {
            if has_description {
                74.0
            } else {
                60.0
            }
        }
        PrefControl::Number {
            key: "glassAmount", ..
        } => {
            if has_description {
                108.0
            } else {
                90.0
            }
        }
        PrefControl::Number { .. } if control.prefers_stepper() => {
            if has_description {
                74.0
            } else {
                60.0
            }
        }
        PrefControl::Number { .. } => {
            if has_description {
                98.0
            } else {
                82.0
            }
        }

        PrefControl::Easing { .. } => {
            if has_description {
                416.0
            } else {
                398.0
            }
        }
    }
}

const EASING_CONTROL_H: f32 = 344.0;

const SPRING_SLIDERS: [(f32, f32, f32); 3] = [
    (10.0, 2000.0, 1.0),
    (1.0, 200.0, 0.1),
    (0.25, 10.0, 0.05),
];

const SPRING_SLIDER_LABELS: [&str; 3] = ["Stiffness", "Damping", "Mass"];

#[derive(Clone, Copy, Debug)]
struct EasingLayout {
    kind_curve: Rect,
    kind_spring: Rect,
    editor: Rect,
    sliders: [Rect; 3],

    panel_x: f32,
    panel_w: f32,
}

fn easing_layout(control: Rect) -> EasingLayout {
    let editor_w = (control.w * 0.54).clamp(240.0, 340.0);
    let editor_h = control.h.max(260.0);
    let editor = Rect::new(control.x, control.y, editor_w, editor_h);
    let gap = 20.0;
    let panel_x = editor.right() + gap;
    let panel_w = (control.right() - panel_x).max(160.0);
    let seg_h = 34.0;
    let seg_w = ((panel_w - 4.0) * 0.5).clamp(68.0, 130.0);
    let panel_top = control.y + 42.0;
    let kind_curve = Rect::new(panel_x, panel_top, seg_w, seg_h);
    let kind_spring = Rect::new(kind_curve.right() + 4.0, panel_top, seg_w, seg_h);
    let sliders_y = kind_curve.bottom() + 26.0;
    let label_w = 72.0;
    let value_w = 48.0;
    let track_w = (panel_w - label_w - value_w).max(48.0);
    let sliders = [0, 1, 2].map(|i| {
        Rect::new(
            panel_x + label_w,
            sliders_y + i as f32 * 56.0 + 18.0,
            track_w,
            8.0,
        )
    });
    EasingLayout {
        kind_curve,
        kind_spring,
        editor,
        sliders,
        panel_x,
        panel_w,
    }
}

fn easing_value_of(model: &SettingsModel, control: PrefControl) -> EasingValue {
    let PrefControl::Easing {
        default_curve,
        default_spring,
        ..
    } = control
    else {
        return EasingValue::Curve([0.0, 0.0, 1.0, 1.0]);
    };
    match current_value(control, &model.pref_look, &model.pref_extra) {
        CurrentValue::Choice(text) => EasingValue::parse(&text).unwrap_or_else(|| {
            if text.starts_with("spring") {
                EasingValue::Spring {
                    stiffness: default_spring[0],
                    damping: default_spring[1],
                    mass: default_spring[2],
                }
            } else {
                EasingValue::Curve(default_curve)
            }
        }),
        _ => EasingValue::Curve(default_curve),
    }
}

fn easing_display_value(
    model: &SettingsModel,
    key: &'static str,
    control: PrefControl,
) -> EasingValue {
    match (&model.pressed, &model.hover) {
        (
            Some(SettingsHit::PrefEasingPress(pressed, _)),
            Some(SettingsHit::PrefEasing(hovered, value)),
        ) if *pressed == key && *hovered == key => *value,
        _ => easing_value_of(model, control),
    }
}

fn easing_hit(
    model: &SettingsModel,
    row: &PrefRowLayout,
    x: f32,
    y: f32,
    key: &'static str,
    default_curve: [f32; 4],
    default_spring: [f32; 3],
) -> Option<SettingsHit> {
    let layout = easing_layout(row.control_rect);
    let current = easing_value_of(model, row.control);

    if let Some(SettingsHit::PrefEasingPress(pressed, target)) = &model.pressed {
        if *pressed == key {
            let value = match (*target, current) {
                (EasingDragTarget::CurveHandle(handle), EasingValue::Curve(points)) => {
                    let glint_curve = glint::motion::CubicBezier::new(
                        points[0], points[1], points[2], points[3],
                    );
                    let dragged =
                        glint::motion_editors::curve_editor_drag(layout.editor, handle, x, y, glint_curve);
                    EasingValue::Curve([dragged.x1, dragged.y1, dragged.x2, dragged.y2])
                }
                (
                    EasingDragTarget::SpringSlider(i),
                    EasingValue::Spring {
                        stiffness,
                        damping,
                        mass,
                    },
                ) => {
                    let (min, max, step) = SPRING_SLIDERS[i];
                    let frac = crate::render::slider::fraction_at(layout.sliders[i], 4.0, x);
                    let raw = min + frac * (max - min);
                    let snapped = ((raw / step).round() * step).clamp(min, max);
                    let mut params = [stiffness, damping, mass];
                    params[i] = snapped;
                    EasingValue::Spring {
                        stiffness: params[0],
                        damping: params[1],
                        mass: params[2],
                    }
                }
                _ => current,
            };
            return Some(SettingsHit::PrefEasing(key, value));
        }
    }

    if layout.kind_curve.contains(x, y) {
        return current
            .is_spring()
            .then(|| SettingsHit::PrefEasing(key, EasingValue::Curve(default_curve)));
    }
    if layout.kind_spring.contains(x, y) {
        return (!current.is_spring()).then(|| {
            SettingsHit::PrefEasing(
                key,
                EasingValue::Spring {
                    stiffness: default_spring[0],
                    damping: default_spring[1],
                    mass: default_spring[2],
                },
            )
        });
    }
    match current {
        EasingValue::Curve(points) => {
            if let Some(i) = glint::motion_editors::curve_preset_at(layout.editor, x, y) {
                let preset = glint::motion_editors::CURVE_PRESETS[i].1;
                return Some(SettingsHit::PrefEasing(
                    key,
                    EasingValue::Curve([preset.x1, preset.y1, preset.x2, preset.y2]),
                ));
            }
            if layout.editor.contains(x, y) {
                let glint_curve =
                    glint::motion::CubicBezier::new(points[0], points[1], points[2], points[3]);
                let handle = glint::motion_editors::curve_editor_handle_at(
                    layout.editor,
                    glint_curve,
                    x,
                    y,
                )
                .unwrap_or(if x < layout.editor.x + layout.editor.w * 0.5 {
                    0
                } else {
                    1
                });
                return Some(SettingsHit::PrefEasingPress(
                    key,
                    EasingDragTarget::CurveHandle(handle),
                ));
            }
        }
        EasingValue::Spring { .. } => {
            if let Some(i) = glint::motion_editors::spring_preset_at(layout.editor, x, y) {
                let preset = glint::motion_editors::SPRING_PRESETS[i].1;
                return Some(SettingsHit::PrefEasing(
                    key,
                    EasingValue::Spring {
                        stiffness: preset.stiffness,
                        damping: preset.damping,
                        mass: preset.mass,
                    },
                ));
            }
            for (i, slider) in layout.sliders.iter().enumerate() {

                let grab = Rect::new(slider.x - 8.0, slider.y - 14.0, slider.w + 16.0, 36.0);
                if grab.contains(x, y) {
                    return Some(SettingsHit::PrefEasingPress(
                        key,
                        EasingDragTarget::SpringSlider(i),
                    ));
                }
            }
        }
    }
    None
}

fn multi_choice_columns(width: f32) -> usize {
    let available = (width - ROW_PAD * 2.0).max(1.0);
    if available >= 560.0 {
        4
    } else if available >= 380.0 {
        3
    } else {
        2
    }
}

fn choice_rects(control: PrefControl, row: Rect) -> (Vec<(PrefChoice, Rect)>, bool) {
    if let PrefControl::MultiChoice { options, .. } = control {
        let cols = multi_choice_columns(row.w);
        let gap = 6.0;
        let chip_h = 38.0;
        let cell_w = ((row.w - ROW_PAD * 2.0 - gap * (cols.saturating_sub(1) as f32))
            / cols as f32)
            .max(1.0);
        let rows = options.len().div_ceil(cols);
        let total_h = rows as f32 * chip_h + (rows.saturating_sub(1) as f32) * gap;
        let start_y = row.bottom() - 18.0 - total_h;
        let mut rects = Vec::with_capacity(options.len());
        for (idx, choice) in options.iter().enumerate() {
            let r = idx / cols;
            let c = idx % cols;
            rects.push((
                *choice,
                Rect::new(
                    row.x + ROW_PAD + c as f32 * (cell_w + gap),
                    start_y + r as f32 * (chip_h + gap),
                    cell_w,
                    chip_h,
                ),
            ));
        }
        return (rects, false);
    }
    let PrefControl::Choice { options, .. } = control else {
        return (Vec::new(), false);
    };
    if choice_is_inline(options, row.w) {
        let total_w = inline_choice_width(options, row.w);
        let h = 36.0;
        let x0 = row.right() - ROW_PAD - total_w;
        let y0 = row.cy() - h * 0.5;
        let gap = 2.0;
        let seg_w = ((total_w - gap * (options.len().saturating_sub(1)) as f32)
            / options.len().max(1) as f32)
            .max(1.0);
        let rects = options
            .iter()
            .enumerate()
            .map(|(i, choice)| {
                (
                    *choice,
                    Rect::new(x0 + i as f32 * (seg_w + gap), y0, seg_w, h),
                )
            })
            .collect();
        return (rects, true);
    }
    let columns = choice_columns(options, row.w);
    let rows = options.len().div_ceil(columns);
    let start_y = row.bottom() - 46.0 - rows.saturating_sub(1) as f32 * 42.0;
    let mut rects = Vec::with_capacity(options.len());
    for (line, choices) in options.chunks(columns).enumerate() {
        let width = ((row.w - ROW_PAD * 2.0 - (choices.len().saturating_sub(1) as f32) * 2.0)
            / choices.len() as f32)
            .max(1.0);
        for (column, choice) in choices.iter().enumerate() {
            rects.push((
                *choice,
                Rect::new(
                    row.x + ROW_PAD + column as f32 * (width + 2.0),
                    start_y + line as f32 * 42.0,
                    width,
                    38.0,
                ),
            ));
        }
    }
    (rects, false)
}

fn glass_segment_rects(row: Rect) -> Vec<(f32, &'static str, Rect)> {
    let count = glass::LEVELS.len();
    let gap = 2.0;
    let avail = (row.w - ROW_PAD * 2.0).max(1.0);
    let seg_w = ((avail - gap * (count - 1) as f32) / count as f32).max(1.0);
    let y = row.bottom() - 46.0;
    glass::LEVELS
        .iter()
        .enumerate()
        .map(|(i, (label, blur))| {
            (
                *blur,
                *label,
                Rect::new(row.x + ROW_PAD + i as f32 * (seg_w + gap), y, seg_w, 38.0),
            )
        })
        .collect()
}

fn control_rect(control: PrefControl, row: Rect) -> Rect {
    match control {
        PrefControl::Toggle { .. } => Rect {
            x: row.right() - ROW_PAD - 52.0,
            y: row.cy() - 16.0,
            w: 52.0,
            h: 32.0,
        },
        PrefControl::Choice { options, .. } if choice_is_inline(options, row.w) => {
            let w = inline_choice_width(options, row.w);
            Rect {
                x: row.right() - ROW_PAD - w,
                y: row.cy() - 18.0,
                w,
                h: 36.0,
            }
        }
        PrefControl::Choice { .. }
        | PrefControl::MultiChoice { .. }
        | PrefControl::Dropdown { .. }
        | PrefControl::FontChoice { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 46.0,
            w: row.w - ROW_PAD * 2.0,
            h: 38.0,
        },
        PrefControl::Number {
            key: "glassAmount", ..
        } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 46.0,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: 38.0,
        },
        PrefControl::Number { .. } if control.prefers_stepper() => Rect {
            x: row.right() - ROW_PAD - STEPPER_W,
            y: row.cy() - STEPPER_H * 0.5,
            w: STEPPER_W,
            h: STEPPER_H,
        },
        PrefControl::Number { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 40.0,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: 32.0,
        },
        PrefControl::Easing { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 8.0 - EASING_CONTROL_H,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: EASING_CONTROL_H,
        },

        PrefControl::Action { key, .. } => {
            let w = if key == "chooseTimeZone" {
                176.0
            } else {
                148.0
            };
            Rect {
                x: row.right() - ROW_PAD - w,
                y: row.cy() - 18.0,
                w,
                h: 36.0,
            }
        }
    }
}

pub fn folds_sections(page: &PrefPage, model: &SettingsModel) -> bool {
    model.fold_sections && page.sections.len() >= 4
}

pub fn section_is_collapsible(section: &PrefSection, page: &PrefPage, model: &SettingsModel) -> bool {
    section.collapsed || folds_sections(page, model)
}

pub fn section_is_open(
    section_index: usize,
    section: &PrefSection,
    page: &PrefPage,
    model: &SettingsModel,
) -> bool {
    if folds_sections(page, model) {
        model.open_section == Some(section_index)
    } else if section.collapsed {
        model.expanded_sections.contains(&section_index)
    } else {
        true
    }
}

fn section_label(title: &str) -> String {
    if title.chars().any(|ch| ch.is_lowercase()) {
        return title.to_owned();
    }
    let mut label = title.to_ascii_lowercase();
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

pub fn layout_page(
    page: &'static PrefPage,
    layout: &SettingsLayout,
    model: &SettingsModel,
    start_y: f32,
) -> (Vec<PrefRowLayout>, Vec<(usize, Rect)>) {
    let x = layout.content_x;
    let w = layout.content_w;
    let mut y = start_y;
    let mut rows = Vec::new();
    let mut sections = Vec::new();
    for (section_index, section) in page.sections.iter().enumerate() {
        let collapsible = section_is_collapsible(section, page, model);
        let open = section_is_open(section_index, section, page, model);
        let heading_h = if collapsible { 48.0 } else { 26.0 };
        sections.push((
            section_index,
            Rect {
                x,
                y,
                w,
                h: heading_h,
            },
        ));
        y += heading_h;
        if !open {
            y += if collapsible { 10.0 } else { ROW_GAP };
            continue;
        }
        if collapsible {
            y += ROW_GAP;
        }
        let use_grid = section.layout == PrefSectionLayout::ToggleGrid && w >= 460.0;
        if use_grid {
            let count = section.rows.len();
            let col_w = (w - GRID_GAP) * 0.5;
            let row_h = 54.0;
            let total_rows = count.div_ceil(2);
            for (i, row) in section.rows.iter().enumerate() {
                let enabled = gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
                let disabled_reason = if enabled {
                    None
                } else {
                    gate_reason_with(&model.pref_look, &model.pref_extra, row.gate)
                };
                let grid_row = i / 2;
                let col = i % 2;
                let span_full = i + 1 == count && count % 2 == 1;
                let tile_x = if span_full {
                    x + (w - col_w) * 0.5
                } else {
                    x + col as f32 * (col_w + GRID_GAP)
                };
                let tile_w = col_w;
                let tile_y = y + grid_row as f32 * (row_h + GRID_GAP);
                let rect = Rect {
                    x: tile_x,
                    y: tile_y,
                    w: tile_w,
                    h: row_h,
                };
                let is_top = grid_row == 0 && !collapsible;
                let is_bottom = grid_row + 1 == total_rows;
                let r_tl = if is_top && (col == 0 || span_full) { 16.0 } else { 6.0 };
                let r_tr = if is_top && (col == 1 || span_full) { 16.0 } else { 6.0 };
                let r_br = if is_bottom && (col == 1 || span_full) { 16.0 } else { 6.0 };
                let r_bl = if is_bottom && (col == 0 || span_full) { 16.0 } else { 6.0 };
                let module_section = if page.slug == "bar-layout" {
                    super::bar_module_section(row.control.key())
                } else {
                    None
                };
                let (ctrl_rect, module_open) = if let Some(sec_idx) = module_section {
                    let btn_s = 28.0;
                    let btn_rect = Rect {
                        x: rect.right() - ROW_PAD - btn_s,
                        y: rect.cy() - btn_s * 0.5,
                        w: btn_s,
                        h: btn_s,
                    };
                    let mut toggle_rect = control_rect(row.control, rect);
                    toggle_rect.x = btn_rect.x - 8.0 - toggle_rect.w;
                    (toggle_rect, Some((sec_idx, btn_rect)))
                } else {
                    (control_rect(row.control, rect), None)
                };
                rows.push(PrefRowLayout {
                    key: row.control.key(),
                    control: row.control,
                    enabled,
                    disabled_reason,
                    rect,
                    control_rect: ctrl_rect,
                    choices: Vec::new(),
                    glass_segments: Vec::new(),
                    stepper_minus: None,
                    stepper_plus: None,
                    inline_choice: false,
                    radii: [r_tl, r_tr, r_br, r_bl],
                    font_panel: None,
                    module_open,
                });
            }
            if total_rows > 0 {
                y += total_rows as f32 * (row_h + GRID_GAP);
            }
        } else {
            let count = section.rows.len();
            let mut i = 0;
            while i < count {
                let row = &section.rows[i];

                if row.control.key() == "clockAutoLocation"
                    && i + 1 < count
                    && section.rows[i + 1].control.key() == "chooseTimeZone"
                {
                    let tz_row = &section.rows[i + 1];
                    let enabled = gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
                    let h = 64.0;
                    let half = w * 0.5;
                    let btn_w = (half - ROW_PAD * 2.0).clamp(180.0, 224.0);
                    let toggle_w = 52.0;
                    let left_rect = Rect {
                        x,
                        y,
                        w: half,
                        h,
                    };
                    let right_rect = Rect {
                        x: left_rect.right(),
                        y,
                        w: w - half,
                        h,
                    };
                    let btn_rect = Rect {
                        x: right_rect.cx() - btn_w * 0.5,
                        y: y + (h - 36.0) * 0.5,
                        w: btn_w,
                        h: 36.0,
                    };
                    let toggle_rect = Rect {
                        x: left_rect.right() - ROW_PAD - toggle_w,
                        y: y + (h - 32.0) * 0.5,
                        w: toggle_w,
                        h: 32.0,
                    };
                    let top = if i == 0 && !collapsible { 16.0 } else { 6.0 };
                    let bottom = if i + 2 == count { 16.0 } else { 6.0 };
                    rows.push(PrefRowLayout {
                        key: row.control.key(),
                        control: row.control,
                        enabled,
                        disabled_reason: None,
                        rect: left_rect,
                        control_rect: toggle_rect,
                        choices: Vec::new(),
                        glass_segments: Vec::new(),
                        stepper_minus: None,
                        stepper_plus: None,
                        inline_choice: false,
                        radii: [top, 0.0, 0.0, bottom],
                        font_panel: None,
                        module_open: None,
                    });
                    rows.push(PrefRowLayout {
                        key: tz_row.control.key(),
                        control: tz_row.control,
                        enabled: true,
                        disabled_reason: None,
                        rect: right_rect,
                        control_rect: btn_rect,
                        choices: Vec::new(),
                        glass_segments: Vec::new(),
                        stepper_minus: None,
                        stepper_plus: None,
                        inline_choice: false,
                        radii: [0.0, top, bottom, 0.0],
                        font_panel: None,
                        module_open: None,
                    });
                    y += h + ROW_GAP;
                    i += 2;
                    continue;
                }
                let paired = i + 1 < count
                    && matches!(
                        (row.control.key(), section.rows[i + 1].control.key()),
                        ("dockIndicatorMode", "chooseIndicatorColor")
                            | ("barOutlineMode", "chooseOutlineColor")
                            | ("cursorSize", "envCursorTheme")
                            | ("compositorBlurNoise", "compositorBlurNoiseMono")
                    );
                if paired {
                    let right_row = &section.rows[i + 1];
                    let left_enabled =
                        gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
                    let right_enabled =
                        gate_open_with(&model.pref_look, &model.pref_extra, right_row.gate);
                    let left_reason = if left_enabled {
                        None
                    } else {
                        gate_reason_with(&model.pref_look, &model.pref_extra, row.gate)
                    };
                    let right_reason = if right_enabled {
                        None
                    } else {
                        gate_reason_with(&model.pref_look, &model.pref_extra, right_row.gate)
                    };
                    let half_w = ((w - GRID_GAP) * 0.5).max(120.0);
                    let right_w = (w - half_w - GRID_GAP).max(120.0);
                    let left_desc = !row.description.is_empty() || left_reason.is_some();
                    let right_desc = !right_row.description.is_empty() || right_reason.is_some();
                    let h = row_height(row.control, half_w, left_desc)
                        .max(row_height(right_row.control, right_w, right_desc));
                    let left_rect = Rect { x, y, w: half_w, h };
                    let right_rect = Rect {
                        x: x + half_w + GRID_GAP,
                        y,
                        w: right_w,
                        h,
                    };
                    let left_ctrl = control_rect(row.control, left_rect);
                    let right_ctrl = control_rect(right_row.control, right_rect);
                    let (left_choices, left_inline) = choice_rects(row.control, left_rect);
                    let (right_choices, right_inline) = choice_rects(right_row.control, right_rect);
                    let top = if i == 0 && !collapsible { 16.0 } else { 6.0 };
                    let bottom = if i + 2 == count { 16.0 } else { 6.0 };
                    rows.push(PrefRowLayout {
                        key: row.control.key(),
                        control: row.control,
                        enabled: left_enabled,
                        disabled_reason: left_reason,
                        rect: left_rect,
                        control_rect: left_ctrl,
                        choices: left_choices,
                        glass_segments: Vec::new(),
                        stepper_minus: None,
                        stepper_plus: None,
                        inline_choice: left_inline,
                        radii: [top, 6.0, 6.0, bottom],
                        font_panel: None,
                        module_open: None,
                    });
                    rows.push(PrefRowLayout {
                        key: right_row.control.key(),
                        control: right_row.control,
                        enabled: right_enabled,
                        disabled_reason: right_reason,
                        rect: right_rect,
                        control_rect: right_ctrl,
                        choices: right_choices,
                        glass_segments: Vec::new(),
                        stepper_minus: None,
                        stepper_plus: None,
                        inline_choice: right_inline,
                        radii: [6.0, top, bottom, 6.0],
                        font_panel: None,
                        module_open: None,
                    });
                    y += h + ROW_GAP;
                    i += 2;
                    continue;
                }
                let enabled = gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
                let disabled_reason = if enabled {
                    None
                } else {
                    gate_reason_with(&model.pref_look, &model.pref_extra, row.gate)
                };
                let has_description = !row.description.is_empty() || disabled_reason.is_some();
                let h = row_height(row.control, w, has_description);
                let rect = Rect { x, y, w, h };
                let ctrl_rect = control_rect(row.control, rect);
                let (choices, inline_choice) = choice_rects(row.control, rect);
                let glass_segments = if row.control.key() == "glassAmount" {
                    glass_segment_rects(rect)
                } else {
                    Vec::new()
                };
                let (stepper_minus, stepper_plus) = if row.control.prefers_stepper() {
                    (
                        Some(Rect::new(ctrl_rect.x, ctrl_rect.y, STEPPER_BTN_W, STEPPER_H)),
                        Some(Rect::new(
                            ctrl_rect.right() - STEPPER_BTN_W,
                            ctrl_rect.y,
                            STEPPER_BTN_W,
                            STEPPER_H,
                        )),
                    )
                } else {
                    (None, None)
                };
                let top = if i == 0 && !collapsible { 16.0 } else { 6.0 };
                let bottom = if i + 1 == count { 16.0 } else { 6.0 };
                rows.push(PrefRowLayout {
                    key: row.control.key(),
                    control: row.control,
                    enabled,
                    disabled_reason,
                    rect,
                    control_rect: ctrl_rect,
                    choices,
                    glass_segments,
                    stepper_minus,
                    stepper_plus,
                    inline_choice,
                    radii: [top, top, bottom, bottom],
                    font_panel: None,
                    module_open: None,
                });
                y += h + ROW_GAP;
                i += 1;
            }
        }
        y += if collapsible { 12.0 } else { SECTION_GAP };
    }
    if let Some(dropdown) = &model.font_dropdown {
        if let Some(row) = rows
            .iter_mut()
            .find(|row| row.key == dropdown.key && row.enabled)
        {
            row.font_panel = Some(font_panel_layout(model, dropdown, row.control_rect));
        }
    }
    (rows, sections)
}

fn font_panel_layout(
    model: &SettingsModel,
    dropdown: &super::FontDropdownModel,
    trigger: Rect,
) -> FontPanelLayout {
    let query = dropdown.filter.trim().to_lowercase();
    let indices: Vec<usize> = dropdown
        .families
        .iter()
        .enumerate()
        .filter(|(_, family)| query.is_empty() || family.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect();
    let total = indices.len();
    let has_search = dropdown.families.len() > 8 || !dropdown.filter.is_empty();
    let search_h = if has_search { FONT_SEARCH_H } else { 0.0 };
    let search_gap = if has_search { 4.0 } else { 0.0 };
    let overhead = FONT_PANEL_PAD * 2.0 + search_h + search_gap;
    let visible_bottom = model.height - super::PANE_INSET + model.content_scroll;
    let visible_top = super::PANE_INSET + model.content_scroll;
    let below_space = (visible_bottom - trigger.bottom() - 4.0).max(0.0);
    let above_space = (trigger.y - 4.0 - visible_top).max(0.0);
    let wanted_rows = total.clamp(1, FONT_VISIBLE_ROWS);
    let wanted_h = overhead + wanted_rows as f32 * FONT_ITEM_H;
    let (above, rows) = if wanted_h <= below_space {
        (false, wanted_rows)
    } else if wanted_h <= above_space {
        (true, wanted_rows)
    } else if above_space > below_space {
        (true, rows_fit(above_space, overhead, total))
    } else {
        (false, rows_fit(below_space, overhead, total))
    };
    let panel_h = overhead + rows as f32 * FONT_ITEM_H;
    let panel = Rect {
        x: trigger.x,
        y: if above {
            trigger.y - 4.0 - panel_h
        } else {
            trigger.bottom() + 4.0
        },
        w: trigger.w,
        h: panel_h,
    };
    let search = Rect {
        x: panel.x + FONT_PANEL_PAD,
        y: panel.y + FONT_PANEL_PAD,
        w: if has_search {
            panel.w - FONT_PANEL_PAD * 2.0
        } else {
            0.0
        },
        h: search_h,
    };
    let list = Rect {
        x: panel.x + FONT_PANEL_PAD,
        y: search.bottom() + search_gap,
        w: panel.w - FONT_PANEL_PAD * 2.0,
        h: rows as f32 * FONT_ITEM_H,
    };
    let max_first = total.saturating_sub(rows);
    let mut first = dropdown.first_visible.min(max_first);
    if total > 0 {
        let highlighted = dropdown.highlighted.min(total - 1);
        if highlighted < first {
            first = highlighted;
        } else if highlighted >= first + rows {
            first = highlighted + 1 - rows;
        }
    }
    let scroll_rows = model
        .font_scroll_rows
        .unwrap_or(first as f32)
        .clamp(0.0, max_first as f32);
    let first = scroll_rows.floor() as usize;
    let fractional = scroll_rows.fract();
    let scrollbar = total > rows;
    let track = Rect {
        x: list.right() - 12.0,
        y: list.y,
        w: 12.0,
        h: list.h,
    };
    let thumb = if scrollbar {
        let thumb_h = (list.h * rows as f32 / total as f32).max(28.0).min(list.h);
        let travel = (list.h - thumb_h).max(0.0);
        let frac = if max_first == 0 {
            0.0
        } else {
            scroll_rows / max_first as f32
        };
        Rect {
            x: track.x + 2.0,
            y: track.y + frac * travel,
            w: track.w - 4.0,
            h: thumb_h,
        }
    } else {
        Rect {
            x: track.x,
            y: track.y,
            w: 0.0,
            h: 0.0,
        }
    };
    let item_w = list.w - if scrollbar { 14.0 } else { 0.0 };
    let items = indices
        .iter()
        .skip(first)
        .take(rows + usize::from(fractional > 0.0))
        .enumerate()
        .map(|(offset, &family_index)| {
            let filtered_index = first + offset;
            (
                dropdown.families[family_index].clone(),
                Rect {
                    x: list.x,
                    y: list.y + (offset as f32 - fractional) * FONT_ITEM_H,
                    w: item_w,
                    h: FONT_ITEM_H,
                },
                filtered_index,
            )
        })
        .collect();
    FontPanelLayout {
        panel,
        search,
        list,
        track,
        thumb,
        items,
        total,
        visible_rows: rows,
        first_visible: first,
        scroll_rows,
    }
}

fn rows_fit(space: f32, overhead: f32, total: usize) -> usize {
    let fit = ((space - overhead) / FONT_ITEM_H).floor().max(1.0) as usize;
    fit.min(total.max(1)).min(FONT_VISIBLE_ROWS)
}

pub fn font_dropdown_hit(layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.font_panel.is_some())?;
    let panel = row.font_panel.as_ref().unwrap();
    if panel.search.w > 0.0 && panel.search.contains(x, y) {
        return Some(SettingsHit::PrefFontSearch(row.key));
    }
    if panel.thumb.h > 0.0 && panel.track.contains(x, y) {
        return Some(SettingsHit::PrefFontScrollbar(row.key));
    }
    for (family, rect, _) in &panel.items {
        if panel.list.contains(x, y) && rect.contains(x, y) {
            return Some(SettingsHit::PrefFontChoice(row.key, family.clone()));
        }
    }
    if row.control_rect.contains(x, y) {
        return Some(SettingsHit::PrefFontTrigger(row.key));
    }
    None
}

pub fn font_scroll_at(layout: &SettingsLayout, key: &str, y: f32) -> Option<usize> {
    let row = layout.pref_rows.iter().find(|row| row.key == key)?;
    let panel = row.font_panel.as_ref()?;
    if panel.total <= panel.visible_rows || panel.track.h <= 0.0 {
        return Some(0);
    }
    let frac = ((y - panel.track.y) / panel.track.h).clamp(0.0, 1.0);
    let max_first = panel.total - panel.visible_rows;
    Some((frac * max_first as f32).round() as usize)
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    if let Some(hit) = font_dropdown_hit(layout, x, y) {
        return Some(hit);
    }
    if let Some(page) = layout.pref_page {
        for &(index, rect) in &layout.pref_sections {
            if section_is_collapsible(&page.sections[index], page, model) && rect.contains(x, y) {
                return Some(SettingsHit::SectionToggle(index));
            }
        }
    }
    if let Some(row_layout) = layout
        .pref_rows
        .iter()
        .find(|row| row.enabled && row.rect.contains(x, y))
    {
        if let Some((sec_idx, btn_rect)) = row_layout.module_open {
            if btn_rect.contains(x, y) {
                return Some(SettingsHit::BarWidgetOpen(sec_idx));
            }
        }
        return match row_layout.control {
            PrefControl::Toggle { .. } => row_layout.toggle_hit(),
            PrefControl::Choice { .. } | PrefControl::MultiChoice { .. } => {
                row_layout.choice_hit(x, y)
            }
            PrefControl::Dropdown { key, .. } | PrefControl::FontChoice { key } => {
                if row_layout.control_rect.contains(x, y) {
                    Some(SettingsHit::PrefFontTrigger(key))
                } else {
                    None
                }
            }
            PrefControl::Number {
                key: "glassAmount", ..
            } => row_layout.glass_hit(x, y),
            PrefControl::Number { key, min, .. } if row_layout.control.prefers_stepper() => {
                let current = current_value(row_layout.control, &model.pref_look, &model.pref_extra)
                    .as_number()
                    .unwrap_or(min);
                let _ = key;
                row_layout.stepper_hit(current, x, y)
            }
            PrefControl::Number { key, .. } => {
                if row_layout.control_rect.contains(x, y) {
                    row_layout
                        .slider_value(x)
                        .map(|value| SettingsHit::PrefValue(key, value))
                } else {
                    None
                }
            }
            PrefControl::Action { key, .. } => {
                if row_layout.control_rect.contains(x, y) {
                    Some(SettingsHit::PrefAction(key))
                } else {
                    None
                }
            }
            PrefControl::Easing {
                key,
                default_curve,
                default_spring,
            } => easing_hit(model, row_layout, x, y, key, default_curve, default_spring),
        };
    }
    None
}

fn control_value(model: &SettingsModel, key: &'static str, control: PrefControl) -> CurrentValue {
    match (&model.pressed, &model.hover) {
        (Some(SettingsHit::PrefValue(pressed, _)), Some(SettingsHit::PrefValue(hover, value)))
            if *pressed == key && *hover == key =>
        {
            CurrentValue::Number(*value)
        }
        _ => current_value(control, &model.pref_look, &model.pref_extra),
    }
}

fn displayed_value(model: &SettingsModel, key: &'static str, control: PrefControl) -> CurrentValue {
    control_value(model, key, control)
}

fn row_state_hit(model: &SettingsModel, key: &'static str) -> Option<SettingsHit> {
    [model.pressed.as_ref(), model.hover.as_ref()]
        .into_iter()
        .flatten()
        .find(|hit| {
            hit.pref_key() == Some(key)
                && !matches!(
                    hit,
                    SettingsHit::PrefFontChoice(..)
                        | SettingsHit::PrefFontScrollbar(..)
                        | SettingsHit::PrefFontSearch(..)
                )
        })
        .cloned()
}

fn paint_row(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    row: &PrefRowLayout,
    meta: &PrefRow,
    radii: [f32; 4],
) {
    let rect = row.rect;
    let control_w = match row.control {
        PrefControl::Toggle { .. } => 72.0,
        PrefControl::Action { key, .. } => {
            if matches!(
                key,
                "chooseThemeColor" | "chooseOutlineColor" | "chooseIndicatorColor"
            ) {
                if row.rect.w < 360.0 { 160.0 } else { 200.0 }
            } else {
                164.0
            }
        }
        PrefControl::Choice { .. } if row.inline_choice => row.control_rect.w + 16.0,
        PrefControl::Choice { .. }
        | PrefControl::MultiChoice { .. }
        | PrefControl::Dropdown { .. }
        | PrefControl::FontChoice { .. } => 0.0,
        PrefControl::Number { .. } if row.control.prefers_stepper() => STEPPER_W + 16.0,
        PrefControl::Number {
            key: "glassAmount", ..
        } => 0.0,
        PrefControl::Number { .. } => 86.0,
        PrefControl::Easing { .. } => 0.0,
    };
    let description = match &row.disabled_reason {
        Some(reason) => reason.clone(),
        None if meta.description.is_empty() => String::new(),
        None => capped_text(
            meta.description,
            (rect.w - ROW_PAD * 2.0 - control_w).max(32.0),
            palette.role_size(TypeRole::BodyMedium),
        ),
    };
    let title_only = description.is_empty();
    let title_ink = if row.enabled {
        palette.on_surface
    } else {
        palette.on_surface_variant
    };
    let desc_ink = with_alpha(
        palette.on_surface_variant,
        if row.enabled { 1.0 } else { 0.55 },
    );
    let overlay = match row.control {
        PrefControl::Toggle { .. } => {
            row_state_hit(model, row.key).and_then(|hit| overlay_for(model, anim, &hit, palette))
        }
        _ => None,
    };
    let title_size = palette.role_size(TypeRole::BodyLarge);
    let is_single_line = matches!(row.control, PrefControl::Toggle { .. } | PrefControl::Action { .. })
        || row.inline_choice
        || row.control.prefers_stepper();
    let pad_y = if title_only && is_single_line {
        ((rect.h - title_size * 1.32) * 0.5).max(8.0)
    } else {
        13.0
    };
    let tile_style = glint::views::ListTileStyle {
        pad_x: ROW_PAD,
        pad_y,
        title_size,
        title_weight: TypeRole::BodyLarge.weight(),
        desc_size: palette.role_size(TypeRole::BodyMedium),
        desc_weight: TypeRole::BodyMedium.weight(),
        gap: 4.0,
    };
    glint::views::paint_list_tile(
        scene,
        &glint::views::ListTileSpec {
            rect,
            radii,
            fill: palette.with_blur(palette.container_high),
            overlay,
            title: if row.key == "chooseTimeZone" {
                ""
            } else {
                meta.title
            },
            description: &description,
            trailing_width: control_w,
            enabled: row.enabled,
            title_ink,
            desc_ink,
        },
        &tile_style,
    );

    match row.control {
        PrefControl::Toggle { .. } => {
            let on = if control_value(model, row.key, row.control).as_bool() {
                1.0
            } else {
                0.0
            };
            let pos = anim.toggle_pos(row.key).unwrap_or(on);
            let switch = Rect {
                x: row.control_rect.x,
                y: row.control_rect.y,
                w: 52.0,
                h: 32.0,
            };
            let color = if row.enabled {
                pos.clamp(0.0, 1.0)
            } else {
                0.0
            };
            paint_switch(scene, palette, switch, pos, color);
            if let Some((sec_idx, btn_rect)) = row.module_open {
                let open_hit = SettingsHit::BarWidgetOpen(sec_idx);
                let hovered = model.hover.as_ref() == Some(&open_hit);
                let pressed = model.pressed.as_ref() == Some(&open_hit);
                let r = btn_rect.h * 0.5;
                scene.round_rect(
                    btn_rect.x,
                    btn_rect.y,
                    btn_rect.w,
                    btn_rect.h,
                    r,
                    if pressed {
                        with_alpha(palette.primary, 0.24)
                    } else if hovered {
                        palette.container_highest
                    } else {
                        with_alpha(palette.on_surface, 0.06)
                    },
                );
                scene.text_anchored(
                    btn_rect.cx(),
                    icon_vcenter(btn_rect.cy(), 16.0),
                    "chevron_right",
                    16.0,
                    500,
                    if hovered || pressed {
                        palette.on_surface
                    } else {
                        palette.on_surface_variant
                    },
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
        }
        PrefControl::Choice { key, .. } => {
            let current = displayed_value(model, key, row.control).as_choice();
            let style = glint::controls::SegmentedStyle {
                gap: 2.0,
                radius: if row.inline_choice { 18.0 } else { 19.0 },
                inner_radius: 7.0,
                font_size: palette.role_size(if row.inline_choice {
                    TypeRole::LabelMedium
                } else {
                    TypeRole::LabelLarge
                }),
                weight: TypeRole::LabelLarge.weight(),
                check_size: if row.inline_choice { 15.0 } else { 17.0 },
                enabled: row.enabled,
            };
            let mut colors = glint::controls::SegmentedColors::from_theme(&ThemePalette::default());
            colors.idle_bg = if row.enabled {
                palette.container_highest
            } else {
                with_alpha(palette.container_low, 0.5)
            };
            colors.selected_bg = if row.enabled {
                palette.primary
            } else {
                palette.outline_variant
            };
            colors.idle_ink = if row.enabled {
                palette.on_surface
            } else {
                palette.on_surface_variant
            };
            colors.selected_ink = if row.enabled {
                palette.on_primary
            } else {
                palette.on_surface_variant
            };
            colors.state_tint = palette.on_surface;

            let single_row = !row.choices.is_empty()
                && row
                    .choices
                    .iter()
                    .all(|(_, opt)| (opt.y - row.choices[0].1.y).abs() < 2.0);
            if single_row {
                let mut total_w = 0.0_f32;
                let mut weighted_x = 0.0_f32;
                let mut weighted_w = 0.0_f32;
                let mut weighted_r_l = 0.0_f32;
                let mut weighted_r_r = 0.0_f32;
                let n = row.choices.len();
                for (index, (choice, option)) in row.choices.iter().enumerate() {
                    let selected = current == choice.value;
                    let sel_t = anim
                        .choice_sel(key, choice.value)
                        .unwrap_or(if selected { 1.0 } else { 0.0 })
                        .clamp(0.0, 1.0);
                    if sel_t > 0.001 {
                        total_w += sel_t;
                        weighted_x += option.x * sel_t;
                        weighted_w += option.w * sel_t;
                        weighted_r_l += (if index == 0 { style.radius } else { style.inner_radius }) * sel_t;
                        weighted_r_r += (if index + 1 == n { style.radius } else { style.inner_radius }) * sel_t;
                    }
                }
                for (index, (choice, option)) in row.choices.iter().enumerate() {
                    let hit = SettingsHit::PrefChoice(row.key, choice.value);
                    let state_alpha = if row.enabled {
                        overlay_for(model, anim, &hit, palette).map_or(0.0, |c| c[3])
                    } else {
                        0.0
                    };
                    let radii = [
                        if index == 0 { style.radius } else { style.inner_radius },
                        if index + 1 == n { style.radius } else { style.inner_radius },
                        if index + 1 == n { style.radius } else { style.inner_radius },
                        if index == 0 { style.radius } else { style.inner_radius },
                    ];
                    scene.round_rect_radii(
                        option.x,
                        option.y,
                        option.w,
                        option.h,
                        radii,
                        colors.idle_bg,
                    );
                    if state_alpha > 0.001 {
                        scene.round_rect_radii(
                            option.x,
                            option.y,
                            option.w,
                            option.h,
                            radii,
                            with_alpha(colors.state_tint, state_alpha),
                        );
                    }
                }
                if total_w > 0.001 {
                    let inv = 1.0 / total_w;
                    let px = weighted_x * inv;
                    let pw = weighted_w * inv;
                    let py = row.choices[0].1.y;
                    let ph = row.choices[0].1.h;
                    let rl = weighted_r_l * inv;
                    let rr = weighted_r_r * inv;
                    scene.round_rect_radii(px, py, pw, ph, [rl, rr, rr, rl], colors.selected_bg);
                }
                for (choice, option) in row.choices.iter() {
                    let selected = current == choice.value;
                    let sel_t = anim
                        .choice_sel(key, choice.value)
                        .unwrap_or(if selected { 1.0 } else { 0.0 })
                        .clamp(0.0, 1.0);
                    let ink = glint::controls::lerp_rgba(colors.idle_ink, colors.selected_ink, sel_t);
                    scene.text_anchored(
                        option.cx(),
                        text_vcenter(option.cy(), style.font_size),
                        choice.label,
                        style.font_size,
                        style.weight,
                        ink,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
            } else {

                for (index, (choice, option)) in row.choices.iter().enumerate() {
                    let selected = current == choice.value;
                    let sel_t = anim
                        .choice_sel(key, choice.value)
                        .unwrap_or(if selected { 1.0 } else { 0.0 })
                        .clamp(0.0, 1.0);
                    let hit = SettingsHit::PrefChoice(row.key, choice.value);
                    let state_alpha = if row.enabled {
                        overlay_for(model, anim, &hit, palette).map_or(0.0, |c| c[3])
                    } else {
                        0.0
                    };
                    glint::controls::paint_segment(
                        scene,
                        *option,
                        choice.label,
                        None,
                        sel_t,
                        selected,
                        index,
                        row.choices.len(),
                        state_alpha,
                        &style,
                        &colors,
                    );
                }
            }
        }
        PrefControl::MultiChoice { key, options } => {
            let raw = displayed_value(model, key, row.control).as_choice();
            let selected_ids: Vec<&str> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            let mode_badge = if selected_ids.len() == 1 {
                let name = options
                    .iter()
                    .find(|o| o.value == selected_ids[0])
                    .map_or(selected_ids[0], |o| o.label);
                format!("Forced: {name}")
            } else {
                format!("Random from {} selected", selected_ids.len())
            };
            let badge_y = row.rect.y + 32.0;
            scene.text_anchored(
                row.rect.right() - ROW_PAD,
                badge_y,
                &mode_badge,
                palette.role_size(TypeRole::LabelMedium),
                TypeRole::LabelMedium.weight(),
                if selected_ids.len() == 1 {
                    palette.primary
                } else {
                    palette.on_surface_variant
                },
                FontFamily::Sans,
                TextAnchor::End,
            );
            for (choice, option) in row.choices.iter() {
                let checked = selected_ids.contains(&choice.value);
                let hit = SettingsHit::PrefChoice(row.key, choice.value);
                let state_alpha = if row.enabled {
                    overlay_for(model, anim, &hit, palette).map_or(0.0, |c| c[3])
                } else {
                    0.0
                };
                let bg = if checked {
                    palette.secondary_container
                } else {
                    palette.container_highest
                };
                let border_c = if checked {
                    with_alpha(palette.primary, 0.55)
                } else {
                    with_alpha(palette.outline_variant, 0.6)
                };
                let chip_r = 12.0;
                scene.outlined_round_rect(
                    option.x,
                    option.y,
                    option.w,
                    option.h,
                    chip_r,
                    1.0,
                    bg,
                    border_c,
                );
                if state_alpha > 0.001 {
                    scene.round_rect(
                        option.x,
                        option.y,
                        option.w,
                        option.h,
                        chip_r,
                        with_alpha(palette.on_surface, state_alpha),
                    );
                }
                let box_sz = 18.0;
                let bx = option.x + 10.0;
                let by = option.cy() - box_sz * 0.5;
                if checked {
                    scene.round_rect(bx, by, box_sz, box_sz, 5.0, palette.primary);
                    scene.text_anchored(
                        bx + box_sz * 0.5,
                        icon_vcenter(by + box_sz * 0.5, 13.0),
                        "check",
                        13.0,
                        400,
                        palette.on_primary,
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                } else {
                    scene.outlined_round_rect(
                        bx,
                        by,
                        box_sz,
                        box_sz,
                        5.0,
                        1.5,
                        [0.0, 0.0, 0.0, 0.0],
                        palette.on_surface_variant,
                    );
                }
                let ink = if checked {
                    palette.on_secondary_container
                } else {
                    palette.on_surface
                };
                let label_w = (option.w - 38.0).max(16.0);
                let label = capped_text(
                    choice.label,
                    label_w,
                    palette.role_size(TypeRole::LabelMedium),
                );
                scene.text_anchored(
                    bx + box_sz + 8.0,
                    text_vcenter(option.cy(), palette.role_size(TypeRole::LabelMedium)),
                    &label,
                    palette.role_size(TypeRole::LabelMedium),
                    TypeRole::LabelMedium.weight(),
                    ink,
                    FontFamily::Sans,
                    TextAnchor::Start,
                );
            }
        }
        PrefControl::Dropdown { key, options } => {
            let current = displayed_value(model, key, row.control).as_choice();
            let display_label = options
                .iter()
                .find(|opt| opt.value == current)
                .map_or(current.as_str(), |opt| opt.label);
            let open = model
                .font_dropdown
                .as_ref()
                .is_some_and(|dropdown| dropdown.key == key);
            let focused = model.font_focus_key == Some(key);
            let rect = row.control_rect;
            let to_rgb = |c: Rgba| -> [u8; 3] {
                [
                    (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            };
            let theme = ThemePalette {
                primary: palette.primary_rgb,
                on_primary: to_rgb(palette.on_primary),
                surface_container_highest: to_rgb(palette.container_highest),
                surface_container_low: to_rgb(palette.container_low),
                on_surface: palette.on_surface_rgb,
                on_surface_variant: to_rgb(palette.on_surface_variant),
                outline_variant: to_rgb(palette.outline_variant),
                ..Default::default()
            };
            glint::dropdown::paint_select_field(
                scene,
                rect,
                display_label,
                "Choose",
                &theme,
                rect.h * 0.5,
                14.0,
                18.0,
                focused,
                open,
                row.enabled,
            );
        }
        PrefControl::FontChoice { key } => {
            let current = displayed_value(model, key, row.control).as_choice();
            let unset = current.trim().is_empty();
            let open = model
                .font_dropdown
                .as_ref()
                .is_some_and(|dropdown| dropdown.key == key);
            let focused = model.font_focus_key == Some(key);
            let rect = row.control_rect;
            let to_rgb = |c: Rgba| -> [u8; 3] {
                [
                    (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            };
            let theme = ThemePalette {
                primary: palette.primary_rgb,
                on_primary: to_rgb(palette.on_primary),
                surface_container_highest: to_rgb(palette.container_highest),
                surface_container_low: to_rgb(palette.container_low),
                on_surface: palette.on_surface_rgb,
                on_surface_variant: to_rgb(palette.on_surface_variant),
                outline_variant: to_rgb(palette.outline_variant),
                ..Default::default()
            };
            let placeholder = if key == "inputKbLayoutAdd" {
                "Add layout"
            } else {
                "Not set"
            };
            glint::dropdown::paint_select_field(
                scene,
                rect,
                if unset { "" } else { &current },
                placeholder,
                &theme,
                rect.h * 0.5,
                14.0,
                18.0,
                focused,
                open,
                row.enabled,
            );
            let hit = SettingsHit::PrefFontTrigger(key);
            if row.enabled {
                if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
                }
            }
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Content,
                rect,
                [rect.h * 0.5; 4],
            );
        }
        PrefControl::Number {
            key: "glassAmount", ..
        } => {
            let value = displayed_value(model, "glassAmount", row.control)
                .as_number()
                .unwrap_or(glass::LEVELS[0].1);
            let snapped = glass::snap_blur(value);
            let style = glint::controls::SegmentedStyle {
                gap: 2.0,
                radius: 19.0,
                inner_radius: 7.0,
                font_size: palette.role_size(TypeRole::LabelLarge),
                weight: TypeRole::LabelLarge.weight(),
                check_size: 17.0,
                enabled: row.enabled,
            };
            let mut colors = glint::controls::SegmentedColors::from_theme(&ThemePalette::default());
            colors.idle_bg = if row.enabled {
                palette.container_highest
            } else {
                with_alpha(palette.container_low, 0.5)
            };
            colors.selected_bg = if row.enabled {
                palette.primary
            } else {
                palette.outline_variant
            };
            colors.idle_ink = if row.enabled {
                palette.on_surface
            } else {
                palette.on_surface_variant
            };
            colors.selected_ink = if row.enabled {
                palette.on_primary
            } else {
                palette.on_surface_variant
            };
            colors.state_tint = palette.on_surface;
            for (index, (level, label, seg_rect)) in row.glass_segments.iter().enumerate() {
                let selected = (snapped - *level).abs() < 0.001;
                let hovered = matches!(
                    model.hover,
                    Some(SettingsHit::PrefValue("glassAmount", v)) if (v - *level).abs() < 0.001
                );
                let state_alpha = if row.enabled && hovered { 0.08 } else { 0.0 };
                glint::controls::paint_segment(
                    scene,
                    *seg_rect,
                    label,
                    None,
                    if selected { 1.0 } else { 0.0 },
                    selected,
                    index,
                    row.glass_segments.len(),
                    state_alpha,
                    &style,
                    &colors,
                );
            }
        }
        PrefControl::Number {
            key,
            min,
            max,
            step,
            suffix,
            decimals,
        } if row.control.prefers_stepper() => {
            let value = displayed_value(model, key, row.control)
                .as_number()
                .unwrap_or(min);
            let label = if decimals == 0 {
                format!("{}{}", value.round() as i32, suffix)
            } else {
                format!("{:.*}{}", decimals as usize, value, suffix)
            };
            let box_rect = row.control_rect;
            scene.round_rect(
                box_rect.x,
                box_rect.y,
                box_rect.w,
                box_rect.h,
                box_rect.h * 0.5,
                palette.container_highest,
            );
            let can_minus = row.enabled && value > min + step * 0.25;
            let can_plus = row.enabled && value < max - step * 0.25;
            if let Some(minus) = row.stepper_minus {
                let hot = can_minus
                    && matches!(
                        model.hover,
                        Some(SettingsHit::PrefValue(k, v)) if k == key && v < value
                    );
                scene.round_rect(
                    minus.x + 2.0,
                    minus.y + 2.0,
                    minus.w - 4.0,
                    minus.h - 4.0,
                    (minus.h - 4.0) * 0.5,
                    if hot {
                        palette.secondary_container
                    } else {
                        with_alpha(palette.container_low, 0.7)
                    },
                );
                scene.text_anchored(
                    minus.cx(),
                    icon_vcenter(minus.cy(), 18.0),
                    "remove",
                    18.0,
                    500,
                    if can_minus {
                        palette.on_surface
                    } else {
                        with_alpha(palette.on_surface_variant, 0.35)
                    },
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
            if let Some(plus) = row.stepper_plus {
                let hot = can_plus
                    && matches!(
                        model.hover,
                        Some(SettingsHit::PrefValue(k, v)) if k == key && v > value
                    );
                scene.round_rect(
                    plus.x + 2.0,
                    plus.y + 2.0,
                    plus.w - 4.0,
                    plus.h - 4.0,
                    (plus.h - 4.0) * 0.5,
                    if hot {
                        palette.secondary_container
                    } else {
                        with_alpha(palette.container_low, 0.7)
                    },
                );
                scene.text_anchored(
                    plus.cx(),
                    icon_vcenter(plus.cy(), 18.0),
                    "add",
                    18.0,
                    500,
                    if can_plus {
                        palette.on_surface
                    } else {
                        with_alpha(palette.on_surface_variant, 0.35)
                    },
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
            }
            scene.text_anchored(
                box_rect.cx(),
                text_vcenter(box_rect.cy(), 13.0),
                &label,
                13.0,
                600,
                if row.enabled {
                    palette.on_surface
                } else {
                    with_alpha(palette.on_surface_variant, 0.45)
                },
                FontFamily::Mono,
                TextAnchor::Center,
            );
        }
        PrefControl::Number {
            key,
            min,
            max,
            step,
            suffix,
            decimals,
        } => {
            let track = row.control_rect;
            let value = displayed_value(model, key, row.control)
                .as_number()
                .unwrap_or(min);
            let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
            let label = if decimals == 0 {
                format!("{}{}", value.round() as i32, suffix)
            } else {
                format!("{:.*}{}", decimals as usize, value, suffix)
            };
            paint_compact_slider(
                scene,
                palette,
                model,
                anim,
                key,
                rect,
                track,
                t,
                ((max - min) / step).round() as u32,
                &label,
                row.enabled,
            );
        }
        PrefControl::Easing { key, .. } => {
            let value = easing_display_value(model, key, row.control);
            let layout = easing_layout(row.control_rect);

            let style = glint::controls::SegmentedStyle {
                gap: 2.0,
                radius: 16.0,
                inner_radius: 8.0,
                font_size: palette.role_size(TypeRole::LabelLarge),
                weight: TypeRole::LabelLarge.weight(),
                check_size: 18.0,
                enabled: row.enabled,
            };
            let mut colors = glint::controls::SegmentedColors::from_theme(&ThemePalette::default());
            colors.idle_bg = if row.enabled {
                palette.container_highest
            } else {
                with_alpha(palette.container_low, 0.5)
            };
            colors.selected_bg = if row.enabled {
                palette.primary
            } else {
                palette.outline_variant
            };
            colors.idle_ink = if row.enabled {
                palette.on_surface
            } else {
                palette.on_surface_variant
            };
            colors.selected_ink = palette.on_primary;
            colors.state_tint = palette.on_surface;
            for (index, (label, seg_rect, selected)) in [
                ("Curve", layout.kind_curve, !value.is_spring()),
                ("Spring", layout.kind_spring, value.is_spring()),
            ]
            .iter()
            .enumerate()
            {
                glint::controls::paint_segment(
                    scene,
                    *seg_rect,
                    label,
                    None,
                    if *selected { 1.0 } else { 0.0 },
                    *selected,
                    index,
                    2,
                    0.0,
                    &style,
                    &colors,
                );
            }
            let active_handle = match &model.pressed {
                Some(SettingsHit::PrefEasingPress(pk, EasingDragTarget::CurveHandle(h)))
                    if *pk == key =>
                {
                    Some(*h)
                }
                _ => None,
            };
            let preview_t = anim.easing_preview_t;
            match value {
                EasingValue::Curve(points) => {
                    glint::motion_editors::paint_curve_editor(
                        scene,
                        &glint::motion_editors::CurveEditorSpec {
                            rect: layout.editor,
                            value: glint::motion::CubicBezier::new(
                                points[0], points[1], points[2], points[3],
                            ),
                            panel: palette.container_highest,
                            curve: palette.primary,
                            handle: palette.primary,
                            grid: with_alpha(palette.outline_variant, 0.5),
                            track: palette.container_highest,
                            preview: palette.primary,
                            on_preview: palette.on_primary,
                            chip_idle: palette.container_highest,
                            ink: palette.on_surface_variant,
                            preview_t,
                            active_handle,
                            hover_handle: None,
                            enabled: row.enabled,
                            _marker: std::marker::PhantomData,
                        },
                    );

                    let chip_gap = 8.0;
                    let chip_w = (layout.panel_w - chip_gap) * 0.5;
                    let chip_h = 36.0;
                    let chips_y = layout.kind_curve.bottom() + 18.0;
                    for (i, (name, component)) in
                        ["x1", "y1", "x2", "y2"].iter().zip(points.iter()).enumerate()
                    {
                        let col = (i % 2) as f32;
                        let row_i = (i / 2) as f32;
                        let chip = Rect::new(
                            layout.panel_x + col * (chip_w + chip_gap),
                            chips_y + row_i * (chip_h + chip_gap),
                            chip_w,
                            chip_h,
                        );
                        scene.round_rect(
                            chip.x,
                            chip.y,
                            chip.w,
                            chip.h,
                            10.0,
                            palette.container_highest,
                        );
                        scene.text_anchored(
                            chip.cx(),
                            text_vcenter(chip.cy(), 12.0),
                            format!("{name}  {component:.2}"),
                            12.0,
                            500,
                            palette.on_surface_variant,
                            FontFamily::Mono,
                            TextAnchor::Center,
                        );
                    }

                    let eased = glint::motion::CubicBezier::new(
                        points[0], points[1], points[2], points[3],
                    )
                    .ease(preview_t);
                    let box_y = chips_y + 2.0 * (chip_h + chip_gap) + 12.0;
                    let box_h = (layout.editor.bottom() - box_y).max(0.0);
                    if box_h >= 64.0 {
                        let frame = Rect::new(layout.panel_x, box_y, layout.panel_w, box_h);
                        scene.round_rect(
                            frame.x,
                            frame.y,
                            frame.w,
                            frame.h,
                            12.0,
                            palette.container_lowest,
                        );
                        scene.text(
                            frame.x + 12.0,
                            text_vcenter(frame.y + 14.0, 10.5),
                            "LIVE PREVIEW",
                            10.5,
                            600,
                            with_alpha(palette.on_surface_variant, 0.72),
                            FontFamily::Sans,
                        );
                        let inner_y = frame.y + 24.0;
                        let inner_h = (frame.bottom() - 10.0 - inner_y).max(20.0);
                        let inner_w = (frame.w - 24.0).max(40.0);
                        let win_rect = match key {
                            "animMaximizeEasing" => {
                                let w = inner_w * (0.42 + 0.58 * eased.clamp(0.0, 1.1));
                                let h = inner_h * (0.58 + 0.42 * eased.clamp(0.0, 1.1));
                                Rect::new(
                                    frame.cx() - w * 0.5,
                                    inner_y + (inner_h - h) * 0.5,
                                    w,
                                    h,
                                )
                            }
                            "animMoveEasing" | "workspaceEasing" => {
                                let w = inner_w * 0.44;
                                let h = inner_h * 0.82;
                                let travel = (inner_w - w).max(0.0);
                                Rect::new(
                                    frame.x + 12.0 + travel * eased.clamp(-0.08, 1.08),
                                    inner_y + (inner_h - h) * 0.5,
                                    w,
                                    h,
                                )
                            }
                            "animCloseEasing" => {
                                let s = (1.0 - eased.clamp(0.0, 1.0) * 0.45).clamp(0.2, 1.1);
                                let w = inner_w * 0.58 * s;
                                let h = inner_h * 0.86 * s;
                                Rect::new(
                                    frame.cx() - w * 0.5,
                                    inner_y + (inner_h - h) * 0.5,
                                    w,
                                    h,
                                )
                            }
                            _ => {
                                let s = (0.55 + 0.45 * eased.clamp(0.0, 1.15)).clamp(0.3, 1.18);
                                let w = inner_w * 0.58 * s;
                                let h = inner_h * 0.86 * s;
                                Rect::new(
                                    frame.cx() - w * 0.5,
                                    inner_y + (inner_h - h) * 0.5,
                                    w,
                                    h,
                                )
                            }
                        };
                        let win_alpha = match key {
                            "animFadeOutEasing" | "animCloseEasing" => {
                                (1.0 - eased.clamp(0.0, 1.0) * 0.78).clamp(0.18, 1.0)
                            }
                            "windowDimInEasing" => {
                                (1.0 - eased.clamp(0.0, 1.0) * 0.55).clamp(0.35, 1.0)
                            }
                            "windowDimOutEasing" => {
                                (0.45 + eased.clamp(0.0, 1.0) * 0.55).clamp(0.35, 1.0)
                            }
                            _ => (0.28 + eased.clamp(0.0, 1.0) * 0.72).clamp(0.2, 1.0),
                        };
                        scene.outlined_round_rect(
                            win_rect.x,
                            win_rect.y,
                            win_rect.w,
                            win_rect.h,
                            8.0,
                            1.5,
                            with_alpha(palette.secondary_container, win_alpha),
                            with_alpha(palette.primary, win_alpha),
                        );
                    }
                }
                EasingValue::Spring {
                    stiffness,
                    damping,
                    mass,
                } => {
                    glint::motion_editors::paint_spring_editor(
                        scene,
                        &glint::motion_editors::SpringEditorSpec {
                            rect: layout.editor,
                            params: glint::motion::SpringParams::new(stiffness, damping, mass),
                            panel: palette.container_highest,
                            curve: palette.primary,
                            grid: with_alpha(palette.outline_variant, 0.5),
                            track: palette.container_highest,
                            preview: palette.primary,
                            on_preview: palette.on_primary,
                            chip_idle: palette.container_highest,
                            ink: palette.on_surface_variant,
                            preview_t,
                            enabled: row.enabled,
                            _marker: std::marker::PhantomData,
                        },
                    );
                    for (i, param) in [stiffness, damping, mass].iter().enumerate() {
                        let (min, max, _) = SPRING_SLIDERS[i];
                        let dragging = matches!(
                            &model.pressed,
                            Some(SettingsHit::PrefEasingPress(pk, EasingDragTarget::SpringSlider(pi)))
                                if *pk == key && *pi == i
                        );
                        let fraction = ((param - min) / (max - min)).clamp(0.0, 1.0);
                        let track = layout.sliders[i];
                        let cy = track.cy();
                        scene.text(
                            layout.panel_x,
                            text_vcenter(cy, 12.5),
                            SPRING_SLIDER_LABELS[i],
                            12.5,
                            500,
                            palette.on_surface_variant,
                            FontFamily::Sans,
                        );
                        scene.round_rect(
                            track.x,
                            track.y,
                            track.w,
                            track.h,
                            track.h * 0.5,
                            palette.container_highest,
                        );
                        let fill_w = (track.w * fraction).max(track.h);
                        scene.round_rect(
                            track.x,
                            track.y,
                            fill_w,
                            track.h,
                            track.h * 0.5,
                            palette.primary,
                        );

                        let hx = track.x + fraction * (track.w - 4.0).max(0.0);
                        scene.round_rect(hx, cy - 14.0, 4.0, 28.0, 2.0, palette.primary);
                        if dragging {
                            scene.circle(hx + 2.0, cy, 10.0, with_alpha(palette.primary, 0.25));
                            scene.round_rect(hx, cy - 14.0, 4.0, 28.0, 2.0, palette.primary);
                        }
                        let value_text = match i {
                            0 => format!("{param:.0}"),
                            1 => format!("{param:.1}"),
                            _ => format!("{param:.2}"),
                        };
                        scene.text_anchored(
                            track.right() + 8.0,
                            text_vcenter(cy, 12.0),
                            value_text,
                            12.0,
                            500,
                            palette.on_surface_variant,
                            FontFamily::Mono,
                            TextAnchor::Start,
                        );
                    }
                }
            }
        }
        PrefControl::Action { key, label } => {
            let armed = model.armed_action == Some(key);
            let color = match key {
                "chooseThemeColor" => model
                    .pref_extra
                    .get("themeColour")
                    .and_then(serde_json::Value::as_str),
                "chooseOutlineColor" => Some(model.pref_look.bar.outline_color.as_str()),
                "chooseIndicatorColor" => Some(model.pref_look.dock.indicator_color.as_str()),
                _ => None,
            };
            let color = color.and_then(|hex| {
                let hex = hex.strip_prefix('#')?;
                if hex.len() != 6 {
                    return None;
                }
                let value = u32::from_str_radix(hex, 16).ok()?;
                Some(glint::render::hex(
                    value,
                    if row.enabled { 1.0 } else { 0.4 },
                ))
            });
            if let Some(color) = color {
                let swatch = Rect::new(
                    row.control_rect.x - 40.0,
                    row.control_rect.cy() - 14.0,
                    28.0,
                    28.0,
                );
                scene.outlined_round_rect(
                    swatch.x,
                    swatch.y,
                    swatch.w,
                    swatch.h,
                    9.0,
                    1.0,
                    color,
                    with_alpha(palette.on_surface, 0.18),
                );
            }
            let rect = row.control_rect;
            let hit = SettingsHit::PrefAction(key);
            let to_rgb = |c: Rgba| -> [u8; 3] {
                [
                    (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                    (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                ]
            };
            let theme = ThemePalette {
                primary: palette.primary_rgb,
                on_primary: to_rgb(palette.on_primary),
                surface: to_rgb(palette.surface),
                on_surface: palette.on_surface_rgb,
                secondary_container: to_rgb(palette.secondary_container),
                on_secondary_container: to_rgb(palette.on_secondary_container),
                outline: to_rgb(palette.outline),
                ..Default::default()
            };
            let state = glint::widgets::ControlState {
                hovered: model.hover.as_ref() == Some(&hit),
                pressed: model.pressed.as_ref() == Some(&hit),
                focused: false,
                disabled: !row.enabled,
            };
            if key == "chooseTimeZone" {
                let press = crate::render::paint::press_progress(anim, model, &hit);
                let radius = crate::render::paint::pressed_radius(rect.h * 0.5, press);
                let bg = palette.primary;
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, bg);
                if let Some(hl) = overlay_for(model, anim, &hit, palette) {
                    scene.round_rect(rect.x, rect.y, rect.w, rect.h, radius, hl);
                }
                scene.text_anchored(
                    rect.cx(),
                    text_vcenter(rect.cy(), 13.0),
                    label,
                    13.0,
                    600,
                    palette.on_primary,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            } else {
                let variant = if armed {
                    glint::widgets::ButtonVariant::Filled
                } else {
                    glint::widgets::ButtonVariant::Tonal
                };
                glint::widgets::button(
                    scene,
                    rect,
                    if armed { "Confirm" } else { label },
                    &theme,
                    variant,
                    state,
                    1.0,
                );
            }
        }
    }
}

pub fn paint_font_dropdown(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let Some(dropdown) = &model.font_dropdown else {
        return;
    };
    let Some(row) = layout.pref_rows.iter().find(|row| row.key == dropdown.key) else {
        return;
    };
    let Some(panel) = &row.font_panel else {
        return;
    };
    let current_raw = current_value(row.control, &model.pref_look, &model.pref_extra)
        .as_choice();
    let current = bwliss_shell::prefs_schema::pref_dropdown_options_for_key(dropdown.key)
        .and_then(|opts| opts.iter().find(|opt| opt.value == current_raw))
        .map_or(current_raw, |opt| opt.label.to_owned());
    scene.outlined_round_rect(
        panel.panel.x,
        panel.panel.y,
        panel.panel.w,
        panel.panel.h,
        16.0,
        1.0,
        palette.container_highest,
        palette.outline_variant,
    );

    if panel.search.w > 0.0 {
        scene.outlined_round_rect(
            panel.search.x,
            panel.search.y,
            panel.search.w,
            panel.search.h,
            panel.search.h * 0.5,
            2.0,
            palette.container_low,
            palette.primary,
        );
        if let Some(overlay) = overlay_for(
            model,
            anim,
            &SettingsHit::PrefFontSearch(dropdown.key),
            palette,
        ) {
            scene.round_rect(
                panel.search.x,
                panel.search.y,
                panel.search.w,
                panel.search.h,
                panel.search.h * 0.5,
                overlay,
            );
        }

        let filter = &dropdown.filter;
        let clamp_idx = |idx: usize| {
            let mut i = idx.min(filter.len());
            while i > 0 && !filter.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let sel_start = clamp_idx(dropdown.filter_anchor.min(dropdown.filter_cursor));
        let sel_end = clamp_idx(dropdown.filter_anchor.max(dropdown.filter_cursor));
        if dropdown.filter.is_empty() {
            let placeholder = capped_text(
                &format!("Search {} installed fonts", dropdown.families.len()),
                (panel.search.w - 24.0).max(40.0),
                13.0,
            );
            scene.text_anchored(
                panel.search.x + 14.0,
                text_vcenter(panel.search.cy(), 13.0),
                &placeholder,
                13.0,
                420,
                palette.on_surface_variant,
                FontFamily::Sans,
                TextAnchor::Start,
            );
            glint::widgets::text_caret(
                scene,
                panel.search.x + 14.0,
                panel.search.cy(),
                16.0,
                1.5,
                palette.primary,
                model.caret_visible,
            );
        } else {
            let text_x = panel.search.x + 14.0;
            let max_text_x = (panel.search.x + panel.search.w - 12.0).max(text_x);
            if sel_end > sel_start {
                let sx = (text_x + super::full_text_width(&filter[..sel_start], 13.0, 0.0))
                    .clamp(text_x, max_text_x);
                let ex = (text_x + super::full_text_width(&filter[..sel_end], 13.0, 0.0))
                    .clamp(text_x, max_text_x);
                if ex - sx > 0.5 {
                    scene.round_rect(
                        sx,
                        panel.search.cy() - 9.0,
                        ex - sx,
                        18.0,
                        4.0,
                        with_alpha(palette.primary, 0.35),
                    );
                }
            }
            let shown = capped_text(filter, (panel.search.w - 40.0).max(40.0), 13.0);
            scene.text_anchored(
                panel.search.x + 14.0,
                text_vcenter(panel.search.cy(), 13.0),
                &shown,
                13.0,
                420,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Start,
            );
            glint::widgets::text_caret(
                scene,
                (text_x
                    + super::full_text_width(&filter[..clamp_idx(dropdown.filter_cursor)], 13.0, 0.0)
                    + 1.0)
                    .clamp(text_x, max_text_x),
                panel.search.cy(),
                16.0,
                1.5,
                palette.primary,
                model.caret_visible,
            );
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &SettingsHit::PrefFontSearch(dropdown.key),
            RippleSurface::Content,
            panel.search,
            [panel.search.h * 0.5; 4],
        );
    }
    if panel.total == 0 {
        let message = if dropdown.families.is_empty() {
            "Nothing installed to choose from".to_owned()
        } else {
            format!("No fonts match \u{201c}{}\u{201d}", dropdown.filter.trim())
        };
        scene.text_anchored(
            panel.list.cx(),
            text_vcenter(panel.list.cy(), 13.0),
            capped_text(&message, (panel.list.w - 28.0).max(40.0), 13.0),
            13.0,
            420,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
    for (family, rect, filtered_index) in &panel.items {
        let is_current = family.eq_ignore_ascii_case(&current);
        let highlighted = *filtered_index == dropdown.highlighted;
        if is_current {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                palette.primary,
            );
        } else if highlighted {
            scene.round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                with_alpha(palette.on_surface, 0.10),
            );
        }
        let hit = SettingsHit::PrefFontChoice(dropdown.key, family.clone());
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
        }
        paint_hit_ripple(
            scene,
            anim,
            palette,
            &hit,
            RippleSurface::Content,
            *rect,
            [rect.h * 0.5; 4],
        );
        let ink = if is_current {
            palette.on_primary
        } else {
            palette.on_surface
        };
        let text_x = if is_current {
            rect.x + 40.0
        } else {
            rect.x + 16.0
        };
        if is_current {
            scene.text_anchored(
                rect.x + 22.0,
                icon_vcenter(rect.cy(), 18.0),
                "check",
                18.0,
                500,
                ink,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }
        scene.text_anchored(
            text_x,
            text_vcenter(rect.cy(), 13.5),
            capped_text(family, (rect.right() - text_x - 12.0).max(40.0), 13.5),
            13.5,
            if highlighted || is_current { 600 } else { 500 },
            ink,
            FontFamily::Sans,
            TextAnchor::Start,
        );
    }
    if panel.thumb.h > 0.0 {
        let hit = SettingsHit::PrefFontScrollbar(dropdown.key);
        let pressed = model.pressed.as_ref() == Some(&hit);
        let hovered = model.hover.as_ref() == Some(&hit);
        let sb_theme = palette.to_tooltip_theme();
        let sb_theme = bwliss_shell::theme::ThemePalette {
            primary: [
                (palette.primary[0] * 255.0).round() as u8,
                (palette.primary[1] * 255.0).round() as u8,
                (palette.primary[2] * 255.0).round() as u8,
            ],
            ..sb_theme
        };
        let _ = (hovered, pressed);
        glint::widgets::scrollbar_animated(
            scene,
            glint::widgets::ScrollbarMetrics {
                track: panel.track,
                thumb: panel.thumb,
            },
            &sb_theme,
            anim.font_sb_hot,
            anim.font_sb_press,
            5.0,
            8.0,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_compact_slider(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    anim: &SettingsAnim,
    key: &str,
    row_rect: Rect,
    bounds: Rect,
    fraction: f32,
    intervals: u32,
    label: &str,
    enabled: bool,
) {
    let hot_t = anim.slider_hot(key).unwrap_or_else(|| {
        let dragging = model.pressed.as_ref().and_then(settings_slider_key) == Some(key);
        let hot = dragging || model.hover.as_ref().and_then(settings_slider_key) == Some(key);
        if hot { 1.0 } else { 0.0 }
    });
    let drag_t = anim.slider_drag(key).unwrap_or_else(|| {
        if model.pressed.as_ref().and_then(settings_slider_key) == Some(key) {
            1.0
        } else {
            0.0
        }
    });
    let hot = hot_t.clamp(0.0, 1.2);
    let drag = drag_t.clamp(0.0, 1.0);
    let accent = if enabled {
        palette.primary
    } else {
        palette.outline_variant
    };

    let pill_w = (glint::field::advance_width(label, 12.0) + 18.0).clamp(44.0, 96.0);
    let pill_h = 24.0;
    let pill_x = row_rect.right() - ROW_PAD - pill_w;
    let pill_y = row_rect.y + 11.0;
    let pill_bg = lerp_color(palette.container_highest, accent, drag);
    let pill_fg = lerp_color(
        if enabled {
            palette.on_surface_variant
        } else {
            with_alpha(palette.on_surface_variant, 0.45)
        },
        palette.on_primary,
        drag,
    );
    scene.round_rect(pill_x, pill_y, pill_w, pill_h, pill_h * 0.5, pill_bg);
    scene.text_anchored(
        pill_x + pill_w * 0.5,
        text_vcenter(pill_y + pill_h * 0.5, 12.0),
        label,
        12.0,
        600,
        pill_fg,
        FontFamily::Mono,
        TextAnchor::Center,
    );

    let base_w = 4.0 + (5.5 - 4.0) * hot;
    let handle_w = (base_w + (2.5 - base_w) * drag).max(2.0);
    let handle_h = 28.0 + (32.0 - 28.0) * hot;
    let slider = glint::render::slider::Slider {
        track: Rect::new(bounds.x, bounds.cy() - 7.0, bounds.w, 14.0),
        handle_w,
        handle_h,
        gap: 6.0,
        active: accent,
        inactive: lerp_color(
            palette.container_highest,
            palette.secondary_container,
            hot.clamp(0.0, 1.0),
        ),
    };
    slider.paint(scene, fraction, None);
    let center = slider.center(fraction);
    if (1..=10).contains(&intervals) && bounds.w >= 12.0 {
        for i in 0..=intervals {
            let x = slider
                .center(i as f32 / intervals as f32)
                .clamp(bounds.x + 6.0, bounds.right() - 6.0);
            if (x - center).abs() >= 10.0 {
                scene.circle(
                    x,
                    bounds.cy(),
                    1.8,
                    if x < center {
                        palette.on_primary
                    } else {
                        palette.on_surface_variant
                    },
                );
            }
        }
    }
}

pub fn paint_body(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let Some(page) = layout.pref_page else {
        return;
    };
    let mut rows = layout.pref_rows.iter();
    for &(index, rect) in &layout.pref_sections {
        let section = &page.sections[index];
        let collapsible = section_is_collapsible(section, page, model);
        let open = section_is_open(index, section, page, model);
        let label = section_label(section.title);
        if collapsible {
            let hit = SettingsHit::SectionToggle(index);
            let fill = if open {
                palette.container_highest
            } else {
                palette.with_blur(palette.container_high)
            };
            let header_radii = if open {
                [16.0, 16.0, 6.0, 6.0]
            } else {
                [16.0; 4]
            };
            scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, header_radii, fill);
            if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, header_radii, overlay);
            }
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Content,
                rect,
                header_radii,
            );
            scene.text(
                rect.x + ROW_PAD,
                text_vcenter(rect.cy(), 14.5),
                &label,
                14.5,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            let count_text = if section.rows.len() == 1 {
                "1 option".to_owned()
            } else {
                format!("{} options", section.rows.len())
            };
            let badge_w = (glint::field::advance_width(&count_text, 11.5) + 18.0).clamp(62.0, 108.0);
            let badge_x = rect.right() - 46.0 - badge_w;
            let badge_y = rect.cy() - 11.0;
            scene.round_rect(
                badge_x,
                badge_y,
                badge_w,
                22.0,
                11.0,
                if open {
                    palette.secondary_container
                } else {
                    palette.container_highest
                },
            );
            scene.text_anchored(
                badge_x + badge_w * 0.5,
                text_vcenter(badge_y + 11.0, 11.5),
                &count_text,
                11.5,
                500,
                if open {
                    palette.on_secondary_container
                } else {
                    palette.on_surface_variant
                },
                FontFamily::Sans,
                TextAnchor::Center,
            );
            let fold_id = format!("{}:{index}", page.slug);
            let fold_t = anim
                .section_fold
                .iter()
                .find(|(k, _)| k == &fold_id)
                .map_or(if open { 1.0 } else { 0.0 }, |(_, v)| *v)
                .clamp(0.0, 1.0);
            glint::context_menu::paint_rotating_chevron(
                scene,
                Rect::new(rect.right() - 32.0, rect.cy() - 10.0, 20.0, 20.0),
                fold_t,
                if open {
                    palette.primary
                } else {
                    palette.on_surface_variant
                },
            );
        } else {
            scene.text(
                rect.x + ROW_PAD,
                text_vcenter(rect.cy(), 13.5),
                &label,
                13.5,
                600,
                palette.primary,
                FontFamily::Sans,
            );
        }
        if open {
            let fold_id = format!("{}:{index}", page.slug);

            let fold_t = if collapsible {
                anim.section_fold
                    .iter()
                    .find(|(k, _)| k == &fold_id)
                    .map_or(1.0, |(_, v)| *v)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
            let mut section_scene = Scene::new([0.0; 4]);
            for meta in section.rows.iter() {
                let Some(row) = rows.next() else { break };
                paint_row(&mut section_scene, palette, model, anim, row, meta, row.radii);
            }
            if fold_t >= 0.995 {
                scene.append_transformed(&section_scene, (0.0, 0.0), 1.0);
            } else {
                scene.append_transformed(
                    &section_scene,
                    (0.0, (1.0 - fold_t) * -12.0),
                    fold_t,
                );
            }
        }
    }
}

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    paint_body(scene, palette, model, layout, anim);
    paint_font_dropdown(scene, palette, model, layout, anim);
}

pub fn glass_action_layouts(
    _model: &SettingsModel,
    _layout: &SettingsLayout,
) -> Vec<(SettingsHit, Rect, &'static str)> {
    Vec::new()
}
