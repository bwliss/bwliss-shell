//! Generic Configure System page renderer for declarative preference pages.
// SPDX-License-Identifier: LicenseRef-Unknown

use crate::render::icon_vcenter;
use bwliss_shell::prefs_schema::{
    gate_open_with, gate_reason_with, glass, system, CurrentValue, PrefChoice, PrefControl,
    PrefPage, PrefRow,
};

use super::{
    capped_text, overlay_for, paint_hit_ripple, paint_switch, text_vcenter, with_alpha, FontFamily,
    Palette, Rect, RippleSurface, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel,
    TextAnchor, TypeRole,
};

/// Font dropdown geometry, in unscrolled page-content coordinates.
pub const FONT_ITEM_H: f32 = 36.0;
const FONT_SEARCH_H: f32 = 36.0;
const FONT_PANEL_PAD: f32 = 6.0;
pub const FONT_VISIBLE_ROWS: usize = 6;

/// Open dropdown panel for one font row, computed from the model snapshot so
/// painting and hit testing share identical geometry.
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
}

const ROW_PAD: f32 = 22.0;
const SECTION_GAP: f32 = 26.0;
const ROW_GAP: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct PrefRowLayout {
    pub key: &'static str,
    pub control: PrefControl,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    pub rect: Rect,
    pub control_rect: Rect,
    pub choices: Vec<(PrefChoice, Rect)>,
    pub font_panel: Option<FontPanelLayout>,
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

fn row_height(control: PrefControl) -> f32 {
    match control {
        PrefControl::Toggle { .. } => 72.0,
        PrefControl::Choice { .. }
        | PrefControl::FontChoice { .. }
        | PrefControl::Action { .. } => 120.0,
        PrefControl::Number { .. } => 144.0,
    }
}

fn choice_rects(control: PrefControl, row: Rect) -> Vec<(PrefChoice, Rect)> {
    let PrefControl::Choice { options, .. } = control else {
        return Vec::new();
    };
    let mut x = row.x + ROW_PAD;
    let y = row.bottom() - 56.0;
    let mut rects = Vec::with_capacity(options.len());
    let n = options.len().max(1) as f32;
    let width = ((row.w - ROW_PAD * 2.0 - (n - 1.0) * 2.0) / n).max(1.);
    for choice in options {
        rects.push((
            *choice,
            Rect {
                x,
                y,
                w: width,
                h: 40.0,
            },
        ));
        x += width + 2.0;
    }
    rects
}

fn control_rect(control: PrefControl, row: Rect) -> Rect {
    match control {
        PrefControl::Toggle { .. } => Rect {
            x: row.right() - 68.0,
            y: row.cy() - 16.0,
            w: 52.0,
            h: 32.0,
        },
        PrefControl::Choice { .. } | PrefControl::FontChoice { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 56.0,
            w: row.w - ROW_PAD * 2.0,
            h: 40.0,
        },
        PrefControl::Number { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 58.0,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: 44.0,
        },
        // Tonal pill button on the right, like Lucid's M3Button rows.
        PrefControl::Action { .. } => Rect {
            x: row.right() - ROW_PAD - 160.0,
            y: row.bottom() - 56.0,
            w: 160.0,
            h: 40.0,
        },
    }
}

/// Computes row geometry for `page` inside the Configure System pane.
pub fn layout_page(
    page: &'static PrefPage,
    layout: &SettingsLayout,
    model: &SettingsModel,
    start_y: f32,
) -> Vec<PrefRowLayout> {
    let x = layout.content_x;
    let w = layout.content_w;
    let mut y = start_y + 24.0;
    let mut rows = Vec::new();
    for (section_index, section) in page.sections.iter().enumerate() {
        if section_index > 0 {
            y += SECTION_GAP;
        }
        for row in section.rows {
            let h = row_height(row.control);
            let rect = Rect { x, y, w, h };
            let enabled = gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
            let disabled_reason = if enabled {
                None
            } else {
                gate_reason_with(&model.pref_look, &model.pref_extra, row.gate)
            };
            rows.push(PrefRowLayout {
                key: row.control.key(),
                control: row.control,
                enabled,
                disabled_reason,
                rect,
                control_rect: control_rect(row.control, rect),
                choices: choice_rects(row.control, rect),
                font_panel: None,
            });
            y += h + ROW_GAP;
        }
    }
    if let Some(dropdown) = &model.font_dropdown {
        if let Some(row) = rows
            .iter_mut()
            .find(|row| row.key == dropdown.key && row.enabled)
        {
            row.font_panel = Some(font_panel_layout(model, dropdown, row.control_rect));
        }
    }
    rows
}

/// Panel geometry for the open dropdown: below its trigger when the visible
/// pane has room, above it when it does not, and shrunk to whole rows when
/// neither side fits the full list. Rows are whole items only, so the list
/// never paints a half-clipped row (the scene has no per-item clip).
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
    let overhead = FONT_PANEL_PAD * 2.0 + FONT_SEARCH_H + 4.0;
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
        w: panel.w - FONT_PANEL_PAD * 2.0,
        h: FONT_SEARCH_H,
    };
    let list = Rect {
        x: panel.x + FONT_PANEL_PAD,
        y: search.bottom() + 4.0,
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
            first as f32 / max_first as f32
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
        .take(rows)
        .enumerate()
        .map(|(offset, &family_index)| {
            let filtered_index = first + offset;
            (
                dropdown.families[family_index].clone(),
                Rect {
                    x: list.x,
                    y: list.y + offset as f32 * FONT_ITEM_H,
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
    }
}

fn rows_fit(space: f32, overhead: f32, total: usize) -> usize {
    let fit = ((space - overhead) / FONT_ITEM_H).floor().max(1.0) as usize;
    fit.min(total.max(1)).min(FONT_VISIBLE_ROWS)
}

/// Hit for the open font dropdown (panel, search, scrollbar, items, and its
/// trigger as the toggle-close target), or `None` outside all of them.
/// Coordinates are unscrolled page-content coordinates.
pub fn font_dropdown_hit(layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    let row = layout
        .pref_rows
        .iter()
        .find(|row| row.font_panel.is_some())?;
    let panel = row.font_panel.as_ref().unwrap();
    if panel.search.contains(x, y) {
        return Some(SettingsHit::PrefFontSearch(row.key));
    }
    if panel.thumb.h > 0.0 && panel.track.contains(x, y) {
        return Some(SettingsHit::PrefFontScrollbar(row.key));
    }
    for (family, rect, _) in &panel.items {
        if rect.contains(x, y) {
            return Some(SettingsHit::PrefFontChoice(row.key, family.clone()));
        }
    }
    if row.control_rect.contains(x, y) {
        return Some(SettingsHit::PrefFontTrigger(row.key));
    }
    None
}

/// First-visible row for a scrollbar drag at `y` (content coordinates).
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
    if let Some(row_layout) = layout
        .pref_rows
        .iter()
        .find(|row| row.enabled && row.rect.contains(x, y))
    {
        return match row_layout.control {
            PrefControl::Toggle { .. } => row_layout.toggle_hit(),
            PrefControl::Choice { .. } => row_layout.choice_hit(x, y),
            PrefControl::FontChoice { key } => {
                if row_layout.control_rect.contains(x, y) {
                    Some(SettingsHit::PrefFontTrigger(key))
                } else {
                    None
                }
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
        };
    }
    for (hit, rect, _label) in glass_action_layouts(model, layout) {
        if rect.contains(x, y) {
            return Some(hit);
        }
    }
    for (class, rect) in glass_window_layouts(model, layout) {
        if rect.contains(x, y) {
            return Some(SettingsHit::GlassWindow(class));
        }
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
        _ => control.current_with(&model.pref_look, &model.pref_extra),
    }
}

fn displayed_value(model: &SettingsModel, key: &'static str, control: PrefControl) -> CurrentValue {
    control_value(model, key, control)
}

fn row_state_hit(model: &SettingsModel, key: &'static str) -> Option<SettingsHit> {
    [model.pressed.as_ref(), model.hover.as_ref()]
        .into_iter()
        .flatten()
        .find(|hit| hit.pref_key() == Some(key))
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
    scene.round_rect_radii(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radii,
        palette.with_blur(palette.container_high),
    );
    if let Some(hit) = row_state_hit(model, row.key) {
        if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
            scene.round_rect_radii(rect.x, rect.y, rect.w, rect.h, radii, overlay);
        }
    }
    let title_ink = if row.enabled {
        palette.on_surface
    } else {
        palette.on_surface_variant
    };
    let desc_ink = with_alpha(
        palette.on_surface_variant,
        if row.enabled { 1.0 } else { 0.55 },
    );
    scene.text(
        rect.x + ROW_PAD,
        rect.y + 14.0,
        meta.title,
        palette.role_size(TypeRole::BodyLarge),
        TypeRole::BodyLarge.weight(),
        title_ink,
        FontFamily::Sans,
    );

    let control_w = match row.control {
        PrefControl::Toggle { .. } => 76.0,
        PrefControl::Action { .. } => 176.0,
        PrefControl::Choice { .. } | PrefControl::FontChoice { .. } => 0.0,
        PrefControl::Number { .. } => 0.0,
    };
    let desc_w = if control_w > 0.0 {
        (rect.w - ROW_PAD * 2.0 - control_w).max(40.0)
    } else {
        (rect.w - ROW_PAD * 2.0).max(40.0)
    };
    let description = match &row.disabled_reason {
        Some(reason) => format!("{} — {reason}", meta.description),
        None => meta.description.to_owned(),
    };
    scene.paragraph(
        rect.x + ROW_PAD,
        rect.y + 14.0 + palette.role_size(TypeRole::BodyLarge) + 6.0,
        &description,
        palette.role_size(TypeRole::BodyMedium),
        TypeRole::BodyMedium.weight(),
        desc_ink,
        desc_w,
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
        }
        PrefControl::Choice { key, .. } => {
            let current = displayed_value(model, key, row.control).as_choice();
            for (index, (choice, option)) in row.choices.iter().enumerate() {
                let selected = current == choice.value;
                let sel_t = anim
                    .choice_sel(key, choice.value)
                    .unwrap_or(if selected { 1.0 } else { 0.0 })
                    .clamp(0.0, 1.0);
                let hit = SettingsHit::PrefChoice(row.key, choice.value);
                let base_bg = if row.enabled {
                    palette.container_highest
                } else {
                    with_alpha(palette.container_low, 0.5)
                };
                let sel_bg = if row.enabled {
                    palette.primary
                } else {
                    palette.outline_variant
                };
                let bg = super::lerp_color(base_bg, sel_bg, sel_t);
                let edge = 8.0 + 12.0 * sel_t;
                let left = if index == 0 { 20.0 } else { edge };
                let right = if index + 1 == row.choices.len() {
                    20.0
                } else {
                    edge
                };
                let radii = [left, right, right, left];
                scene.round_rect_radii(option.x, option.y, option.w, option.h, radii, bg);
                if row.enabled {
                    if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                        scene.round_rect_radii(
                            option.x, option.y, option.w, option.h, radii, overlay,
                        );
                    }
                }
                paint_hit_ripple(scene, anim, palette, &hit, RippleSurface::Content, *option, radii);
                let base_ink = if row.enabled {
                    palette.on_surface
                } else {
                    palette.on_surface_variant
                };
                let sel_ink = if row.enabled {
                    palette.on_primary
                } else {
                    palette.on_surface_variant
                };
                let ink = super::lerp_color(base_ink, sel_ink, sel_t);
                let label_size = palette.role_size(TypeRole::LabelLarge);
                let label_w = super::full_text_width(choice.label, label_size, 0.);
                let check = sel_t > 0.25 && label_w + 32. <= option.w;
                if check {
                    scene.text_anchored(
                        option.cx() - label_w * 0.5 - 3.,
                        icon_vcenter(option.cy(), 18.),
                        "check",
                        18. * sel_t.clamp(0.5, 1.0),
                        500,
                        with_alpha(ink, sel_t),
                        FontFamily::Icons,
                        TextAnchor::Center,
                    );
                }
                scene.text_anchored(
                    option.cx() + if check { 12. * sel_t } else { 0. },
                    text_vcenter(option.cy(), label_size),
                    choice.label,
                    label_size,
                    TypeRole::LabelLarge.weight(),
                    ink,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
            }
        }
        PrefControl::FontChoice { key } => {
            let current = displayed_value(model, key, row.control).as_choice();
            let unset = current.trim().is_empty();
            let label = if unset {
                "Not set".to_owned()
            } else {
                capped_text(&current, (row.control_rect.w - 72.0).max(40.0), 14.0)
            };
            let open = model
                .font_dropdown
                .as_ref()
                .is_some_and(|dropdown| dropdown.key == key);
            let focused = model.font_focus_key == Some(key);
            let rect = row.control_rect;
            let bg = if row.enabled {
                palette.container_highest
            } else {
                with_alpha(palette.container_low, 0.5)
            };
            let (border_w, border) = if row.enabled && (open || focused) {
                (2.0, palette.primary)
            } else if row.enabled {
                (1.0, palette.outline_variant)
            } else {
                (1.0, with_alpha(palette.outline_variant, 0.5))
            };
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                border_w,
                bg,
                border,
            );
            let hit = SettingsHit::PrefFontTrigger(key);
            if row.enabled {
                if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
                }
            }
            paint_hit_ripple(scene, anim, palette, &hit, RippleSurface::Content, rect, [rect.h * 0.5; 4]);
            let ink = if !row.enabled || unset {
                palette.on_surface_variant
            } else {
                palette.on_surface
            };
            scene.text_anchored(
                rect.x + 18.0,
                text_vcenter(rect.cy(), 14.0),
                &label,
                14.0,
                500,
                ink,
                FontFamily::Sans,
                TextAnchor::Start,
            );
            scene.text_anchored(
                rect.right() - 14.0,
                icon_vcenter(rect.cy(), 20.0),
                if open {
                    "arrow_drop_up"
                } else {
                    "arrow_drop_down"
                },
                20.0,
                400,
                if row.enabled {
                    palette.on_surface_variant
                } else {
                    with_alpha(palette.on_surface_variant, 0.55)
                },
                FontFamily::Icons,
                TextAnchor::End,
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
            super::settings_slider(
                scene,
                palette,
                model,
                anim,
                key,
                track,
                t,
                ((max - min) / step).round() as u32,
                &label,
                row.enabled,
            );
        }
        PrefControl::Action { key, label } => {
            let armed = model.armed_action == Some(key);
            let rect = row.control_rect;
            let bg = if armed {
                palette.primary
            } else if row.enabled {
                palette.container_highest
            } else {
                with_alpha(palette.container_low, 0.5)
            };
            let border = if row.enabled && !armed {
                palette.outline_variant
            } else {
                with_alpha(palette.outline_variant, 0.5)
            };
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                1.0,
                bg,
                border,
            );
            let hit = SettingsHit::PrefAction(key);
            if row.enabled {
                if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                    scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
                }
            }
            paint_hit_ripple(scene, anim, palette, &hit, RippleSurface::Content, rect, [rect.h * 0.5; 4]);
            let ink = if armed {
                palette.on_primary
            } else if row.enabled {
                palette.on_surface
            } else {
                palette.on_surface_variant
            };
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), 14.0),
                if armed { "Confirm" } else { label },
                14.0,
                600,
                ink,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
    }
}

/// The open font dropdown, painted last so it overlays the rows beneath it.
/// Item names render in the current interface face: per-family preview faces
/// need a core-text change this layer does not own.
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
    let current = PrefControl::FontChoice { key: dropdown.key }
        .current_with(&model.pref_look, &model.pref_extra)
        .as_choice();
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
    // Search field (the dropdown holds keyboard focus while open).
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
    // Caret and selection follow the shared edit state (click-to-caret,
    // Ctrl+A/C/X/V, double-click word) rather than sitting at the end.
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
                scene.round_rect(sx, panel.search.cy() - 9.0, ex - sx, 18.0, 4.0, with_alpha(palette.primary, 0.35));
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
            (text_x + super::full_text_width(&filter[..clamp_idx(dropdown.filter_cursor)], 13.0, 0.0) + 1.0)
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
        paint_hit_ripple(scene, anim, palette, &hit, RippleSurface::Content, *rect, [rect.h * 0.5; 4]);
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

/// Paints a declarative preference page body without the open font dropdown.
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
    let mut row_index = 0usize;
    for (_, section) in page.sections.iter().enumerate() {
        let heading_y = if let Some(first) = layout.pref_rows.get(row_index) {
            first.rect.y - 24.0
        } else if let Some(first_row) = layout.pref_rows.first() {
            first_row.rect.y - 24.0
        } else {
            layout.pane.y + 108.0
        };
        scene.text(
            layout.content_x + ROW_PAD,
            heading_y,
            section.title,
            13.5,
            600,
            palette.primary,
            FontFamily::Sans,
        );
        for (i, meta) in section.rows.iter().enumerate() {
            if let Some(row) = layout.pref_rows.get(row_index) {
                let top = if i == 0 { 26. } else { 6. };
                let bottom = if i + 1 == section.rows.len() { 26. } else { 6. };
                paint_row(
                    scene,
                    palette,
                    model,
                    anim,
                    row,
                    meta,
                    [top, top, bottom, bottom],
                );
            }
            row_index += 1;
        }
    }
    paint_page_extras(scene, palette, model, layout, anim);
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

fn glass_summary_rows(model: &SettingsModel) -> Vec<(String, String)> {
    let look = &model.pref_look;
    let pct = |value: f32| format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as i32);
    let extra_num = |key: &str| {
        model
            .pref_extra
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .map(|value| value as f32)
    };
    let files = if look.files_glass_override {
        look.files_glass_opacity
    } else {
        glass::shell_opacity(look.blur)
    };
    let kitty = extra_num("kittyOpacity").unwrap_or_else(|| glass::kitty_opacity(look.blur));
    let apps = extra_num("glassAppOpacity").unwrap_or_else(|| glass::app_follow(look.blur));
    vec![
        (
            "Shared Glass".to_owned(),
            format!(
                "{} shell · {} kitty · {} app windows · {} Files",
                pct(glass::shell_opacity(look.blur)),
                pct(kitty),
                pct(apps),
                pct(files),
            ),
        ),
        (
            "KitWM frost & legibility".to_owned(),
            glass::legibility_summary().to_owned(),
        ),
    ]
}

fn cards_height(rows: &[(String, String)], width: f32) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let text_width = (width - 44.0).max(40.0);
    rows.iter()
        .map(|(_, desc)| super::row_height_for(desc, text_width) + 3.0)
        .sum::<f32>()
        - 3.0
}

fn glass_summary_bottom(model: &SettingsModel, layout: &SettingsLayout) -> f32 {
    let last_bottom = layout
        .pref_rows
        .iter()
        .map(|row| row.rect.bottom())
        .fold(layout.pane.y + 108.0, f32::max);
    let summary = glass_summary_rows(model);
    last_bottom + 26.0 + 22.0 + cards_height(&summary, layout.content_w)
}

/// Explicit Glass reset actions: shared Glass reset and Files revert.
pub fn glass_action_layouts(
    model: &SettingsModel,
    layout: &SettingsLayout,
) -> Vec<(SettingsHit, Rect, &'static str)> {
    let Some(page) = layout.pref_page else {
        return Vec::new();
    };
    if page.slug != "glass" {
        return Vec::new();
    }
    let y = glass_summary_bottom(model, layout) + 12.0;
    let gap = 8.0;
    let w = ((layout.content_w - 44.0 - gap) * 0.5).max(100.0);
    vec![
        (
            SettingsHit::ResetPref("glassAmount"),
            Rect {
                x: layout.content_x + 22.0,
                y,
                w,
                h: 34.0,
            },
            "Reset Glass",
        ),
        (
            SettingsHit::ResetPref("filesGlassOverride"),
            Rect {
                x: layout.content_x + 22.0 + w + gap,
                y,
                w,
                h: 34.0,
            },
            "Files follow Glass",
        ),
    ]
}

fn glass_windows_top(model: &SettingsModel, layout: &SettingsLayout) -> f32 {
    glass_summary_bottom(model, layout) + 12.0 + 34.0 + 26.0
}

/// Clickable open-window classes offered under the Glass catalogue.
pub fn glass_window_layouts(model: &SettingsModel, layout: &SettingsLayout) -> Vec<(String, Rect)> {
    let Some(page) = layout.pref_page else {
        return Vec::new();
    };
    if page.slug != "glass" {
        return Vec::new();
    }
    let classes = system::open_window_classes();
    if classes.is_empty() {
        return Vec::new();
    }
    let classes: Vec<String> = classes
        .into_iter()
        .filter(|class| !model.pref_extra.contains_key(&format!("glassApp.@{class}")))
        .take(8)
        .collect();
    if classes.is_empty() {
        return Vec::new();
    }
    let y = glass_windows_top(model, layout) + 22.0;
    let gap = 8.0;
    let width = ((layout.content_w - 44.0 - gap) * 0.5).max(80.0);
    let mut out = Vec::new();
    for (index, class) in classes.into_iter().enumerate() {
        let col = index % 2;
        let row = index / 2;
        out.push((
            class.clone(),
            Rect {
                x: layout.content_x + 22.0 + col as f32 * (width + gap),
                y: y + row as f32 * 42.0,
                w: width,
                h: 34.0,
            },
        ));
    }
    out
}

fn paint_page_extras(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let Some(page) = layout.pref_page else {
        return;
    };
    let last_bottom = layout
        .pref_rows
        .iter()
        .map(|row| row.rect.bottom())
        .fold(layout.pane.y + 108.0, f32::max);
    let mut y = last_bottom + 26.0;
    if page.slug == "glass" {
        let rows = glass_summary_rows(model);
        scene.text(
            layout.content_x + 22.0,
            y,
            "GLASS SUMMARY",
            13.5,
            600,
            palette.primary,
            FontFamily::Sans,
        );
        super::paint_card_rows(
            scene,
            palette,
            layout.content_x,
            y + 22.0,
            layout.content_w,
            &rows,
        );
        for (hit, rect, label) in glass_action_layouts(model, layout) {
            scene.outlined_round_rect(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                rect.h * 0.5,
                1.0,
                palette.container_high,
                with_alpha(palette.outline_variant, 0.9),
            );
            if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, rect.h * 0.5, overlay);
            }
            paint_hit_ripple(scene, anim, palette, &hit, RippleSurface::Content, rect, [rect.h * 0.5; 4]);
            scene.text_anchored(
                rect.cx(),
                text_vcenter(rect.cy(), 12.5),
                label,
                12.5,
                500,
                palette.on_surface,
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        y = glass_windows_top(model, layout);
        let windows = glass_window_layouts(model, layout);
        scene.text(
            layout.content_x + 22.0,
            y,
            "OPEN WINDOWS",
            13.5,
            600,
            palette.primary,
            FontFamily::Sans,
        );
        if windows.is_empty() {
            scene.paragraph(
                layout.content_x + 22.0,
                y + 22.0,
                "No open window classes reported yet. Open a window and it appears here so it can be added to the Glass catalogue.",
                13.0,
                400,
                palette.on_surface_variant,
                (layout.content_w - 44.0).max(40.0),
            );
        } else {
            for (class, rect) in &windows {
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, 17.0, palette.container_high);
                scene.text_anchored(
                    rect.x + 16.0,
                    text_vcenter(rect.cy(), 13.0),
                    &format!("Add @{class}"),
                    13.0,
                    500,
                    palette.on_surface,
                    FontFamily::Sans,
                    TextAnchor::Start,
                );
            }
        }
        y +=
            22.0 + if windows.is_empty() {
                42.0
            } else {
                (windows.len().div_ceil(2) as f32) * 42.0
            } + 26.0;
    }
    let cards = system::info_cards(page.slug);
    if cards.is_empty() {
        return;
    }
    scene.text(
        layout.content_x + 22.0,
        y,
        "THIS MACHINE",
        13.5,
        600,
        palette.primary,
        FontFamily::Sans,
    );
    super::paint_card_rows(
        scene,
        palette,
        layout.content_x,
        y + 22.0,
        layout.content_w,
        &cards,
    );
}
