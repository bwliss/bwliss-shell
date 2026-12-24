//! Generic Configure System page renderer for declarative preference pages.
// SPDX-License-Identifier: LicenseRef-Unknown

use crate::render::icon_vcenter;
use bwliss_shell::prefs_schema::{
    gate_open_with, gate_reason_with, glass, CurrentValue, PrefChoice, PrefControl, PrefPage,
    PrefRow,
};

use super::{
    capped_text, overlay_for, paint_hit_ripple, paint_switch, text_vcenter, with_alpha, FontFamily,
    Palette, Rect, RippleSurface, Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel,
    TextAnchor, TypeRole,
};
use crate::render::Rgba;
use bwliss_shell::theme::ThemePalette;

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
    pub scroll_rows: f32,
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

fn choice_columns(options: &[PrefChoice], width: f32) -> usize {
    let available = (width - ROW_PAD * 2.0).max(1.0);
    let capacity = (((available + 2.0) / 106.0).floor() as usize).clamp(2, 4);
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
                60.0
            }
        }
        PrefControl::Choice { options, .. } => {
            let base = if has_description { 112.0 } else { 92.0 };
            base + 44.0
                * options
                    .len()
                    .div_ceil(choice_columns(options, width))
                    .saturating_sub(1) as f32
        }
        PrefControl::FontChoice { .. } | PrefControl::Action { .. } => {
            if has_description {
                112.0
            } else {
                92.0
            }
        }
        PrefControl::Number {
            key: "glassAmount", ..
        } => {
            // Level labels hang below the track; the value bubble floats
            // above it. Leave room for both on every state.
            if has_description {
                156.0
            } else {
                144.0
            }
        }
        PrefControl::Number { .. } => {
            // The value bubble floats 26 px above the track bounds.
            if has_description {
                124.0
            } else {
                112.0
            }
        }
    }
}

fn choice_rects(control: PrefControl, row: Rect) -> Vec<(PrefChoice, Rect)> {
    let PrefControl::Choice { options, .. } = control else {
        return Vec::new();
    };
    let columns = choice_columns(options, row.w);
    let rows = options.len().div_ceil(columns);
    let start_y = row.bottom() - 48.0 - rows.saturating_sub(1) as f32 * 44.0;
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
                    start_y + line as f32 * 44.0,
                    width,
                    40.0,
                ),
            ));
        }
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
            y: row.bottom() - 48.0,
            w: row.w - ROW_PAD * 2.0,
            h: 40.0,
        },
        // Glass shifts the track up 22px so the level labels fit below it.
        PrefControl::Number {
            key: "glassAmount", ..
        } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 80.0,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: 44.0,
        },
        PrefControl::Number { .. } => Rect {
            x: row.x + ROW_PAD,
            y: row.bottom() - 48.0,
            w: (row.w - ROW_PAD * 2.0).max(1.0),
            h: 44.0,
        },
        // Tonal pill button on the right, like Lucid's M3Button rows.
        PrefControl::Action { .. } => Rect {
            x: row.right() - ROW_PAD - 160.0,
            y: row.bottom() - 48.0,
            w: 160.0,
            h: 40.0,
        },
    }
}

pub fn folds_sections(page: &PrefPage, model: &SettingsModel) -> bool {
    model.fold_sections && page.sections.len() >= 4
}

fn section_label(title: &str) -> String {
    let mut label = title.to_ascii_lowercase();
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

/// Computes row geometry for `page` inside the Configure System pane.
pub fn layout_page(
    page: &'static PrefPage,
    layout: &SettingsLayout,
    model: &SettingsModel,
    start_y: f32,
) -> (Vec<PrefRowLayout>, Vec<(usize, Rect)>) {
    let x = layout.content_x;
    let w = layout.content_w;
    let fold = folds_sections(page, model);
    let mut y = start_y;
    let mut rows = Vec::new();
    let mut sections = Vec::new();
    for (section_index, section) in page.sections.iter().enumerate() {
        let heading_h = if fold { 46.0 } else { 24.0 };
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
        if fold && model.open_section != Some(section_index) {
            y += ROW_GAP;
            continue;
        }
        if fold {
            y += ROW_GAP;
        }
        for row in section.rows {
            let enabled = gate_open_with(&model.pref_look, &model.pref_extra, row.gate);
            let disabled_reason = if enabled {
                None
            } else {
                gate_reason_with(&model.pref_look, &model.pref_extra, row.gate)
            };
            let has_description = !row.description.is_empty() || disabled_reason.is_some();
            let h = row_height(row.control, w, has_description);
            let rect = Rect { x, y, w, h };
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
        y += if fold { 8.0 } else { SECTION_GAP };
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
        if panel.list.contains(x, y) && rect.contains(x, y) {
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
    if layout
        .pref_page
        .is_some_and(|page| folds_sections(page, model))
    {
        for &(index, rect) in &layout.pref_sections {
            if rect.contains(x, y) {
                return Some(SettingsHit::SectionToggle(index));
            }
        }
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
        PrefControl::Toggle { .. } => 76.0,
        PrefControl::Action { .. } => 176.0,
        PrefControl::Choice { .. } | PrefControl::FontChoice { .. } => 0.0,
        PrefControl::Number { .. } => 0.0,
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
    let overlay =
        row_state_hit(model, row.key).and_then(|hit| overlay_for(model, anim, &hit, palette));
    let title_size = palette.role_size(TypeRole::BodyLarge);
    let pad_y = if title_only && matches!(row.control, PrefControl::Toggle { .. }) {
        ((rect.h - title_size * 1.32) * 0.5).max(8.0)
    } else {
        14.0
    };
    let tile_style = glint::views::ListTileStyle {
        pad_x: ROW_PAD,
        pad_y,
        title_size,
        title_weight: TypeRole::BodyLarge.weight(),
        desc_size: palette.role_size(TypeRole::BodyMedium),
        desc_weight: TypeRole::BodyMedium.weight(),
        gap: 6.0,
    };
    glint::views::paint_list_tile(
        scene,
        &glint::views::ListTileSpec {
            rect,
            radii,
            fill: palette.with_blur(palette.container_high),
            overlay,
            title: meta.title,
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
        }
        PrefControl::Choice { key, .. } => {
            let current = displayed_value(model, key, row.control).as_choice();
            let style = glint::controls::SegmentedStyle {
                gap: 2.0,
                radius: 20.0,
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
            colors.selected_ink = if row.enabled {
                palette.on_primary
            } else {
                palette.on_surface_variant
            };
            colors.state_tint = palette.on_surface;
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
            glint::dropdown::paint_select_field(
                scene,
                rect,
                if unset { "" } else { &current },
                "Not set",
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
            // Glass is a locked 4-level control, never a raw float: snap to
            // the level, show its name in the bubble, and label every step
            // under the track.
            let glass_level = (key == "glassAmount").then(|| glass::snap_blur(value));
            let shown = glass_level.unwrap_or(value);
            let t = ((shown - min) / (max - min)).clamp(0.0, 1.0);
            let label = match glass_level {
                Some(level) => glass::level_label(level).to_owned(),
                None if decimals == 0 => format!("{}{}", value.round() as i32, suffix),
                None => format!("{:.*}{}", decimals as usize, value, suffix),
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
            if let Some(level) = glass_level {
                paint_glass_level_labels(scene, palette, track, level, row.enabled);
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
    let folded = folds_sections(page, model);
    let mut rows = layout.pref_rows.iter();
    for &(index, rect) in &layout.pref_sections {
        let section = &page.sections[index];
        let open = !folded || model.open_section == Some(index);
        let label = section_label(section.title);
        if folded {
            let hit = SettingsHit::SectionToggle(index);
            let fill = if open {
                palette.container_highest
            } else {
                palette.container_high
            };
            scene.round_rect(rect.x, rect.y, rect.w, rect.h, 13.0, fill);
            if let Some(overlay) = overlay_for(model, anim, &hit, palette) {
                scene.round_rect(rect.x, rect.y, rect.w, rect.h, 13.0, overlay);
            }
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Content,
                rect,
                [13.0; 4],
            );
            scene.text(
                rect.x + 18.0,
                text_vcenter(rect.cy(), 15.0),
                &label,
                15.0,
                600,
                palette.on_surface,
                FontFamily::Sans,
            );
            scene.text_anchored(
                rect.right() - 23.0,
                icon_vcenter(rect.cy(), 20.0),
                if open { "expand_less" } else { "expand_more" },
                20.0,
                400,
                if open {
                    palette.primary
                } else {
                    palette.on_surface_variant
                },
                FontFamily::Icons,
                TextAnchor::Center,
            );
        } else {
            scene.text(
                rect.x + ROW_PAD,
                text_vcenter(rect.cy(), 14.0),
                &label,
                14.0,
                600,
                palette.primary,
                FontFamily::Sans,
            );
        }
        if open {
            for (i, meta) in section.rows.iter().enumerate() {
                let Some(row) = rows.next() else { break };
                let top = if i == 0 { 16.0 } else { 6.0 };
                let bottom = if i + 1 == section.rows.len() {
                    16.0
                } else {
                    6.0
                };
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

/// Low / Medium / Heavy / Full labels under the glass track, one at each
/// locked step's handle centre (the 4px-wide handle geometry the slider
/// hit-test uses). The active level reads in the accent ink.
fn paint_glass_level_labels(
    scene: &mut Scene,
    palette: &Palette,
    track: Rect,
    level: f32,
    enabled: bool,
) {
    let y = track.bottom() + 13.0;
    for (index, (label, _)) in glass::LEVELS.iter().enumerate() {
        let fraction = index as f32 / (glass::LEVELS.len() - 1) as f32;
        let mut x = track.x + 2.0 + (track.w - 4.0).max(0.0) * fraction;
        x = x.clamp(track.x + 18.0, (track.right() - 26.0).max(track.x + 18.0));
        let active = enabled && (level - glass::LEVELS[index].1).abs() < 0.001;
        let ink = if active {
            palette.primary
        } else if enabled {
            palette.on_surface_variant
        } else {
            with_alpha(palette.on_surface_variant, 0.55)
        };
        scene.text_anchored(
            x,
            text_vcenter(y, 11.5),
            *label,
            11.5,
            if active { 600 } else { 500 },
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
    }
}

/// The merged Appearance page hosts the glass row, so glass extras key off
/// the row's presence rather than a dedicated page slug.
fn page_has_glass(layout: &SettingsLayout) -> bool {
    layout.pref_rows.iter().any(|row| row.key == "glassAmount")
}

/// Bottom of the last pref row (where page extras hang below).
fn pref_rows_bottom(layout: &SettingsLayout) -> f32 {
    layout
        .pref_rows
        .iter()
        .map(|row| row.rect.bottom())
        .fold(layout.pane.y + 108.0, f32::max)
}

/// Explicit Glass reset action: the single shell-side Glass level.
pub fn glass_action_layouts(
    model: &SettingsModel,
    layout: &SettingsLayout,
) -> Vec<(SettingsHit, Rect, &'static str)> {
    let Some(_page) = layout.pref_page else {
        return Vec::new();
    };
    if model.fold_sections || !page_has_glass(layout) {
        return Vec::new();
    }
    let y = pref_rows_bottom(layout) + 26.0 + 12.0;
    let w = (layout.content_w - 44.0).max(100.0);
    vec![(
        SettingsHit::ResetPref("glassAmount"),
        Rect {
            x: layout.content_x + 22.0,
            y,
            w,
            h: 34.0,
        },
        "Reset Glass",
    )]
}

fn paint_page_extras(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) {
    let Some(_page) = layout.pref_page else {
        return;
    };
    // No summary cards trail declarative pages any more: the glass
    // level reads in its own row (bubble + tick labels), and machine
    // info dumps duplicated what the controls already say. The one
    // surviving extra is the explicit Reset Glass action.
    if page_has_glass(layout) {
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
            paint_hit_ripple(
                scene,
                anim,
                palette,
                &hit,
                RippleSurface::Content,
                rect,
                [rect.h * 0.5; 4],
            );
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
    }
}
