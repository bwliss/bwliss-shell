// SPDX-License-Identifier: MPL-2.0
//! Folded "Keybinds" editor inside Configure System -> Input.
//! Single-source-of-truth layout shared between painting and hit-testing,
//! with spring-driven fold drawer, height morphing, sliding segmented pills,
//! animated composer reveal, switch springs, and expressive press morphs.

use std::collections::HashMap;

use super::{
    capped_text, overlay_for, paint_switch, text_vcenter, with_alpha, FontFamily, Palette, Rect,
    Scene, SettingsAnim, SettingsHit, SettingsLayout, SettingsModel, TextAnchor,
};
use bwliss_shell::keybinds::{find_conflict, presets_for, KeybindCategory, UserKeybind};
use glint::controls::lerp_rgba;
use glint::field::advance_width;
use glint::render::icon_vcenter;

const ROW_PAD: f32 = 18.0;
const HEADER_H: f32 = 48.0;
const SECTION_RADIUS: f32 = 16.0;
const BIND_ROW_H: f32 = 58.0;
const CONTROL_H: f32 = 34.0;
const FILTER_SEG_H: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeybindDraftFocus {
    None,
    Command,
    Label,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindCaptureTarget {
    Draft,
    Row(String),
}

#[derive(Clone, Debug)]
pub struct KeybindDraft {
    pub editing_id: Option<String>,
    pub category: KeybindCategory,
    pub mods: Vec<String>,
    pub key: String,
    pub action: String,
    pub args: Vec<String>,
    pub command_text: String,
    pub label: String,
    pub release: bool,
}

impl KeybindDraft {
    pub fn new_empty() -> Self {
        Self {
            editing_id: None,
            category: KeybindCategory::Command,
            mods: vec!["SUPER".to_owned()],
            key: String::new(),
            action: "spawn".to_owned(),
            args: Vec::new(),
            command_text: String::new(),
            label: String::new(),
            release: false,
        }
    }

    pub fn from_existing(bind: &UserKeybind) -> Self {
        let category = bind.category_enum();
        let command_text = if bind.action == "spawn" || bind.action == "spawn_shell" {
            bind.args.join(" ")
        } else {
            String::new()
        };
        Self {
            editing_id: Some(bind.id.clone()),
            category,
            mods: bind.mods.clone(),
            key: bind.key.clone(),
            action: bind.action.clone(),
            args: bind.args.clone(),
            command_text,
            label: bind.label.clone(),
            release: bind.release,
        }
    }

    pub fn can_save(&self) -> bool {
        if self.key.trim().is_empty() {
            return false;
        }
        if self.category == KeybindCategory::Command {
            !self.command_text.trim().is_empty()
        } else {
            !self.action.trim().is_empty()
        }
    }
}

#[derive(Clone, Debug)]
pub struct KeybindsUiModel {
    pub open: bool,
    pub fold_t: f32,
    pub binds: Vec<UserKeybind>,
    pub filter_query: String,
    pub filter_category: Option<KeybindCategory>,
    pub filter_focused: bool,
    pub draft: Option<KeybindDraft>,
    /// Last draft kept alive while the composer collapses away.
    pub closing_draft: Option<KeybindDraft>,
    pub draft_focus: KeybindDraftFocus,
    pub capturing: Option<KeybindCaptureTarget>,
    pub held_mods: Vec<String>,
    pub reset_armed: bool,
    pub caret_visible: bool,
    pub notice: Option<String>,
    // Spring animation states (ticked inside `App::tick_keybinds_fold`).
    pub composer_t: f32,
    pub animated_body_h: f32,
    pub target_body_h: f32,
    pub filter_pill_idx: f32,
    pub draft_pill_idx: f32,
    pub tab_fade: f32,
    pub draft_tab_fade: f32,
    pub filter_slide: glint::SlideView,
    pub draft_slide: glint::SlideView,
    pub switch_anim: HashMap<String, f32>,
    pub hover_anim: HashMap<String, f32>,
    pub press_anim: HashMap<String, f32>,
}

impl Default for KeybindsUiModel {
    fn default() -> Self {
        Self {
            open: false,
            fold_t: 0.0,
            binds: Vec::new(),
            filter_query: String::new(),
            filter_category: None,
            filter_focused: false,
            draft: None,
            closing_draft: None,
            draft_focus: KeybindDraftFocus::None,
            capturing: None,
            held_mods: Vec::new(),
            reset_armed: false,
            caret_visible: true,
            notice: None,
            composer_t: 0.0,
            animated_body_h: 0.0,
            target_body_h: 0.0,
            filter_pill_idx: 0.0,
            draft_pill_idx: 0.0,
            tab_fade: 1.0,
            draft_tab_fade: 1.0,
            filter_slide: glint::SlideView::horizontal(6).with_duration(0.28),
            draft_slide: glint::SlideView::horizontal(5).with_duration(0.28),
            switch_anim: HashMap::new(),
            hover_anim: HashMap::new(),
            press_anim: HashMap::new(),
        }
    }
}

pub fn filter_cat_index(cat: Option<KeybindCategory>) -> usize {
    match cat {
        None => 0,
        Some(KeybindCategory::Command) => 1,
        Some(KeybindCategory::Window) => 2,
        Some(KeybindCategory::Workspace) => 3,
        Some(KeybindCategory::Shell) => 4,
        Some(KeybindCategory::System) => 5,
    }
}

pub fn draft_cat_index(cat: KeybindCategory) -> usize {
    match cat {
        KeybindCategory::Command => 0,
        KeybindCategory::Window => 1,
        KeybindCategory::Workspace => 2,
        KeybindCategory::Shell => 3,
        KeybindCategory::System => 4,
    }
}

fn filtered_binds(kb: &KeybindsUiModel) -> Vec<&UserKeybind> {
    let q = kb.filter_query.trim().to_ascii_lowercase();
    kb.binds
        .iter()
        .filter(|b| {
            if let Some(cat) = kb.filter_category {
                if b.category_enum() != cat {
                    return false;
                }
            }
            if q.is_empty() {
                return true;
            }
            b.label.to_ascii_lowercase().contains(&q)
                || b.summary().to_ascii_lowercase().contains(&q)
                || b.key.to_ascii_lowercase().contains(&q)
                || b.mods.iter().any(|m| m.to_ascii_lowercase().contains(&q))
                || b.args.iter().any(|a| a.to_ascii_lowercase().contains(&q))
        })
        .collect()
}

pub fn section_top(layout: &SettingsLayout) -> f32 {
    let after_rows = layout
        .pref_rows
        .iter()
        .map(|r| r.rect.bottom())
        .fold(layout.pane.y + 104.0, f32::max);
    after_rows + 18.0
}

fn active_draft(kb: &KeybindsUiModel) -> Option<(&KeybindDraft, bool)> {
    if let Some(d) = kb.draft.as_ref() {
        Some((d, true))
    } else if kb.composer_t > 0.01 {
        kb.closing_draft.as_ref().map(|d| (d, false))
    } else {
        None
    }
}

fn composer_full_height(kb: &KeybindsUiModel, draft: &KeybindDraft, cw: f32) -> f32 {
    let conflict = find_conflict(
        &kb.binds,
        draft.editing_id.as_deref(),
        &draft.mods,
        &draft.key,
        draft.release,
    )
    .is_some();
    let conflict_h = if conflict { 24.0 } else { 14.0 };
    let extra_h = if draft.category == KeybindCategory::Command {
        CONTROL_H + 2.0 + 14.0
    } else {
        let presets = presets_for(draft.category);
        let cols = if cw >= 420.0 { 2 } else { 1 };
        let total_rows = presets.len().div_ceil(cols);
        total_rows as f32 * 38.0 + 10.0
    };
    16.0 + 44.0 + conflict_h + FILTER_SEG_H + 12.0 + extra_h + CONTROL_H + 16.0
}

/// Computes the natural (unfolded) body height for smooth drawer & tab morphing.
pub fn compute_natural_body_h(kb: &KeybindsUiModel, w: f32) -> f32 {
    let inner_w = (w - ROW_PAD * 2.0).max(180.0);
    let mut h = 14.0 + CONTROL_H + 12.0 + FILTER_SEG_H + 14.0;
    if let Some((draft, _)) = active_draft(kb) {
        let cw = (inner_w - 32.0).max(140.0);
        let full_c = composer_full_height(kb, draft, cw);
        h += (full_c + 12.0) * kb.composer_t.clamp(0.0, 1.0);
    }
    let count = filtered_binds(kb).len();
    h += if count == 0 {
        58.0
    } else {
        count as f32 * BIND_ROW_H
    };
    h + 12.0
}

#[derive(Clone, Debug)]
struct HitRect {
    rect: Rect,
    hit: SettingsHit,
}

fn build_layout(kb: &KeybindsUiModel, x: f32, top: f32, w: f32) -> (Vec<HitRect>, f32, Rect) {
    let mut hits = Vec::new();
    let header = Rect::new(x, top, w, HEADER_H);
    hits.push(HitRect {
        rect: header,
        hit: SettingsHit::KeybindsToggle,
    });
    if !kb.open && kb.fold_t <= 0.01 {
        return (hits, top + HEADER_H + 12.0, header);
    }

    let inner_x = x + ROW_PAD;
    let inner_w = (w - ROW_PAD * 2.0).max(180.0);
    let body_y = header.bottom() + 4.0;
    let mut y = body_y + 14.0;

    // Toolbar: filter input + Reset + Add keybind
    let add_w = 118.0;
    let reset_w = 64.0;
    let gap = 8.0;
    let filter_w = (inner_w - add_w - reset_w - gap * 2.0).max(100.0);
    let filter_rect = Rect::new(inner_x, y, filter_w, CONTROL_H);
    if kb.open && kb.fold_t > 0.35 {
        hits.push(HitRect {
            rect: filter_rect,
            hit: SettingsHit::KeybindsFilterInput,
        });
        if !kb.filter_query.is_empty() {
            hits.push(HitRect {
                rect: Rect::new(filter_rect.right() - 28.0, y + 3.0, 26.0, CONTROL_H - 6.0),
                hit: SettingsHit::KeybindsFilterClear,
            });
        }
    }
    let reset_rect = Rect::new(filter_rect.right() + gap, y, reset_w, CONTROL_H);
    hits.push(HitRect {
        rect: reset_rect,
        hit: SettingsHit::KeybindsReset,
    });
    let add_rect = Rect::new(reset_rect.right() + gap, y, add_w, CONTROL_H);
    hits.push(HitRect {
        rect: add_rect,
        hit: SettingsHit::KeybindsAdd,
    });
    y += CONTROL_H + 12.0;

    // Category filter segmented control
    let cats: [Option<KeybindCategory>; 6] = [
        None,
        Some(KeybindCategory::Command),
        Some(KeybindCategory::Window),
        Some(KeybindCategory::Workspace),
        Some(KeybindCategory::Shell),
        Some(KeybindCategory::System),
    ];
    let seg_w = inner_w / cats.len() as f32;
    for (i, cat) in cats.iter().enumerate() {
        hits.push(HitRect {
            rect: Rect::new(inner_x + i as f32 * seg_w, y, seg_w, FILTER_SEG_H),
            hit: SettingsHit::KeybindsCategoryFilter(*cat),
        });
    }
    y += FILTER_SEG_H + 14.0;

    // Inline Add / Edit composer (hits active while open)
    if let Some((draft, is_live)) = active_draft(kb) {
        let pad = 16.0;
        let cx = inner_x + pad;
        let cw = (inner_w - pad * 2.0).max(140.0);
        let full_h = composer_full_height(kb, draft, cw);
        let scaled_h = (full_h + 12.0) * kb.composer_t.clamp(0.0, 1.0);
        if is_live && kb.composer_t > 0.35 {
            let mut cy = y + 16.0;
            let cap_h = 44.0;
            hits.push(HitRect {
                rect: Rect::new(cx, cy, cw, cap_h),
                hit: SettingsHit::KeybindsDraftCapture,
            });
            let has_conflict = find_conflict(
                &kb.binds,
                draft.editing_id.as_deref(),
                &draft.mods,
                &draft.key,
                draft.release,
            )
            .is_some();
            cy += cap_h + if has_conflict { 24.0 } else { 14.0 };

            let d_seg_w = cw / KeybindCategory::ALL.len() as f32;
            for (i, cat) in KeybindCategory::ALL.iter().enumerate() {
                hits.push(HitRect {
                    rect: Rect::new(cx + i as f32 * d_seg_w, cy, d_seg_w, FILTER_SEG_H),
                    hit: SettingsHit::KeybindsDraftCategory(*cat),
                });
            }
            cy += FILTER_SEG_H + 12.0;

            if draft.category == KeybindCategory::Command {
                let cmd_w = (cw * 0.62 - 5.0).max(100.0);
                let lbl_w = (cw - cmd_w - 10.0).max(80.0);
                hits.push(HitRect {
                    rect: Rect::new(cx, cy, cmd_w, CONTROL_H + 2.0),
                    hit: SettingsHit::KeybindsDraftCommandInput,
                });
                hits.push(HitRect {
                    rect: Rect::new(cx + cmd_w + 10.0, cy, lbl_w, CONTROL_H + 2.0),
                    hit: SettingsHit::KeybindsDraftLabelInput,
                });
                cy += CONTROL_H + 2.0 + 14.0;
            } else {
                let presets = presets_for(draft.category);
                let cols = if cw >= 420.0 { 2 } else { 1 };
                let col_gap = 6.0;
                let row_gap = 4.0;
                let item_h = 34.0;
                let item_w = (cw - col_gap * (cols as f32 - 1.0)) / cols as f32;
                let total_rows = presets.len().div_ceil(cols);
                for (idx, _preset) in presets.iter().enumerate() {
                    let r = idx / cols;
                    let c = idx % cols;
                    hits.push(HitRect {
                        rect: Rect::new(
                            cx + c as f32 * (item_w + col_gap),
                            cy + r as f32 * (item_h + row_gap),
                            item_w,
                            item_h,
                        ),
                        hit: SettingsHit::KeybindsDraftPreset(idx),
                    });
                }
                cy += total_rows as f32 * (item_h + row_gap) + 10.0;
            }

            let save_w = 124.0;
            let cancel_w = 76.0;
            let del_w = 76.0;
            let save_rect = Rect::new(cx + cw - save_w, cy, save_w, CONTROL_H);
            let cancel_rect = Rect::new(save_rect.x - 8.0 - cancel_w, cy, cancel_w, CONTROL_H);
            hits.push(HitRect {
                rect: save_rect,
                hit: SettingsHit::KeybindsDraftSave,
            });
            hits.push(HitRect {
                rect: cancel_rect,
                hit: SettingsHit::KeybindsDraftCancel,
            });
            if draft.editing_id.is_some() {
                hits.push(HitRect {
                    rect: Rect::new(cx, cy, del_w, CONTROL_H),
                    hit: SettingsHit::KeybindsDraftDelete,
                });
            }
        }
        y += scaled_h;
    }

    let visible = filtered_binds(kb);
    if visible.is_empty() {
        y += 58.0;
    } else {
        for bind in &visible {
            let row_rect = Rect::new(x, y, w, BIND_ROW_H);
            let del_rect = Rect::new(row_rect.right() - ROW_PAD - 30.0, row_rect.cy() - 15.0, 30.0, 30.0);
            let edit_rect = Rect::new(del_rect.x - 6.0 - 30.0, row_rect.cy() - 15.0, 30.0, 30.0);
            let sw_rect = Rect::new(edit_rect.x - 12.0 - 46.0, row_rect.cy() - 14.0, 46.0, 28.0);
            let chord_w = measure_chord_pill_w(
                bind,
                kb.capturing.as_ref() == Some(&KeybindCaptureTarget::Row(bind.id.clone())),
            );
            let cap_rect = Rect::new(sw_rect.x - 12.0 - chord_w, row_rect.cy() - 14.0, chord_w, 28.0);
            hits.push(HitRect {
                rect: row_rect,
                hit: SettingsHit::KeybindsRowEdit(bind.id.clone()),
            });
            hits.push(HitRect {
                rect: cap_rect,
                hit: SettingsHit::KeybindsRowCapture(bind.id.clone()),
            });
            hits.push(HitRect {
                rect: sw_rect,
                hit: SettingsHit::KeybindsRowToggle(bind.id.clone()),
            });
            hits.push(HitRect {
                rect: edit_rect,
                hit: SettingsHit::KeybindsRowEdit(bind.id.clone()),
            });
            hits.push(HitRect {
                rect: del_rect,
                hit: SettingsHit::KeybindsRowDelete(bind.id.clone()),
            });
            y += BIND_ROW_H;
        }
    }

    let natural_h = y + 12.0 - body_y;
    let body_h = if kb.animated_body_h > 1.0 {
        kb.animated_body_h
    } else {
        natural_h
    } * kb.fold_t.clamp(0.0, 1.0);
    (hits, body_y + body_h, header)
}

fn measure_chord_pill_w(bind: &UserKeybind, capturing: bool) -> f32 {
    if capturing {
        return 118.0;
    }
    let parts = bind.chord_parts();
    if parts.is_empty() {
        return 74.0;
    }
    let mut w = 0.0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            w += 4.0;
        }
        w += (advance_width(part, 11.5) + 14.0).max(24.0);
    }
    w.max(48.0)
}

pub fn hit_key(hit: &SettingsHit) -> Option<String> {
    match hit {
        SettingsHit::KeybindsToggle => Some("toggle".to_owned()),
        SettingsHit::KeybindsAdd => Some("add".to_owned()),
        SettingsHit::KeybindsReset => Some("reset".to_owned()),
        SettingsHit::KeybindsDraftSave => Some("draft:save".to_owned()),
        SettingsHit::KeybindsDraftCancel => Some("draft:cancel".to_owned()),
        SettingsHit::KeybindsDraftDelete => Some("draft:delete".to_owned()),
        SettingsHit::KeybindsRowEdit(id) => Some(format!("edit:{id}")),
        SettingsHit::KeybindsRowDelete(id) => Some(format!("del:{id}")),
        SettingsHit::KeybindsRowCapture(id) => Some(format!("cap:{id}")),
        SettingsHit::KeybindsRowToggle(id) => Some(format!("sw:{id}")),
        _ => None,
    }
}

pub fn hit(model: &SettingsModel, layout: &SettingsLayout, x: f32, y: f32) -> Option<SettingsHit> {
    if model.page != super::SettingsPage::Input {
        return None;
    }
    let kb = model.keybinds.as_ref()?;
    let top = section_top(layout);
    let (hits, bottom, header) = build_layout(kb, layout.content_x, top, layout.content_w);
    if !kb.open && !header.contains(x, y) {
        return None;
    }
    if kb.open && y > bottom {
        return None;
    }
    hits.into_iter()
        .rev()
        .find(|item| item.rect.y < bottom && item.rect.contains(x, y))
        .map(|item| item.hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybinds_composer_tabs_never_return_text_input_hit() {
        let mut model = SettingsModel::new("Test".into());
        model.page = super::super::SettingsPage::Input;
        let mut kb = KeybindsUiModel::default();
        kb.open = true;
        kb.fold_t = 1.0;
        kb.composer_t = 1.0;
        kb.draft = Some(KeybindDraft {
            editing_id: None,
            category: KeybindCategory::Window,
            mods: vec!["SUPER".into()],
            key: String::new(),
            action: "killclient".into(),
            args: Vec::new(),
            command_text: String::new(),
            label: String::new(),
            release: false,
        });
        model.keybinds = Some(kb);
        let layout = super::super::with_pref_layout(
            super::super::settings_layout_for(&model, 900.0, model.page),
            &model,
        );
        let kb_ref = model.keybinds.as_ref().unwrap();
        let top = section_top(&layout);
        let (hits, _, _) = build_layout(kb_ref, layout.content_x, top, layout.content_w);
        assert!(
            !hits.iter().any(|h| matches!(
                h.hit,
                SettingsHit::KeybindsDraftCommandInput | SettingsHit::KeybindsDraftLabelInput
            )),
            "Window tab must not expose Command/Label text input hits"
        );
        let win = hits
            .iter()
            .find(|h| h.hit == SettingsHit::KeybindsDraftCategory(KeybindCategory::Window))
            .expect("Window tab rect exists");
        assert_eq!(
            hit(&model, &layout, win.rect.cx(), win.rect.cy()),
            Some(SettingsHit::KeybindsDraftCategory(KeybindCategory::Window))
        );
    }

    #[test]
    fn scrolled_above_keybinds_filter_is_not_hit_behind_sticky_header() {
        let mut model = SettingsModel::new("Test".into());
        model.page = super::super::SettingsPage::Input;
        let mut kb = KeybindsUiModel::default();
        kb.open = true;
        kb.fold_t = 1.0;
        model.keybinds = Some(kb);
        let layout = super::super::with_pref_layout(
            super::super::settings_layout_for(&model, 900.0, model.page),
            &model,
        );
        let top = section_top(&layout);
        let filter_y = top + HEADER_H + 4.0 + 14.0 + 12.0;
        let scroll = filter_y - (layout.pane.y + 30.0);
        assert_eq!(
            super::super::settings_hit_scrolled(
                &model,
                layout.content_x + 40.0,
                layout.pane.y + 30.0,
                900.0,
                scroll
            ),
            None
        );
    }
}

fn morph_rect(rect: Rect, hover_t: f32, press_t: f32, base_r: f32, press_r: f32) -> (Rect, f32) {
    let scale = 1.0 + hover_t * 0.045 - press_t * 0.11;
    let w = rect.w * scale;
    let h = rect.h * scale;
    let r = base_r + (press_r - base_r) * press_t.max(hover_t * 0.25);
    (Rect::new(rect.cx() - w * 0.5, rect.cy() - h * 0.5, w, h), r)
}

fn paint_keycaps(
    scene: &mut Scene,
    palette: &Palette,
    right_x: f32,
    cy: f32,
    parts: &[String],
    hover_t: f32,
    press_t: f32,
) {
    let mut x = right_x;
    for part in parts.iter().rev() {
        let kw = (advance_width(part, 11.5) + 14.0).max(24.0);
        x -= kw;
        let base = Rect::new(x, cy - 13.0, kw, 26.0);
        let (rect, radius) = morph_rect(base, hover_t, press_t, 7.0, 12.0);
        let fill = lerp_rgba(
            palette.container_highest,
            with_alpha(palette.primary, 0.24),
            hover_t.max(press_t),
        );
        let stroke = lerp_rgba(
            with_alpha(palette.outline_variant, 0.55),
            with_alpha(palette.primary, 0.78),
            hover_t.max(press_t),
        );
        let ink = lerp_rgba(palette.on_surface, palette.primary, hover_t.max(press_t));
        scene.outlined_round_rect(rect.x, rect.y, rect.w, rect.h, radius, 1.0, fill, stroke);
        scene.text_anchored(
            rect.cx(),
            text_vcenter(rect.cy(), 11.5),
            part,
            11.5,
            600,
            ink,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        x -= 4.0;
    }
}

fn ctrl_t(map: &HashMap<String, f32>, key: &str) -> f32 {
    map.get(key).copied().unwrap_or(0.0).clamp(0.0, 1.0)
}

pub fn paint(
    scene: &mut Scene,
    palette: &Palette,
    model: &SettingsModel,
    layout: &SettingsLayout,
    anim: &SettingsAnim,
) -> f32 {
    if model.page != super::SettingsPage::Input {
        return layout.pane.y;
    }
    let Some(kb) = model.keybinds.as_ref() else {
        return layout.pane.y;
    };
    let x = layout.content_x;
    let w = layout.content_w;
    let top = section_top(layout);
    let (_, bottom, header) = build_layout(kb, x, top, w);

    // Header card with smooth hover/press overlay and rotating chevron.
    let fold_t = kb.fold_t.clamp(0.0, 1.0);
    let bottom_r = 16.0 - 10.0 * fold_t;
    let header_radii = [SECTION_RADIUS, SECTION_RADIUS, bottom_r, bottom_r];
    let header_fill = lerp_rgba(
        palette.with_blur(palette.container_high),
        palette.container_highest,
        fold_t,
    );
    scene.round_rect_radii(header.x, header.y, header.w, header.h, header_radii, header_fill);
    if let Some(ov) = overlay_for(model, anim, &SettingsHit::KeybindsToggle, palette) {
        scene.round_rect_radii(header.x, header.y, header.w, header.h, header_radii, ov);
    }
    scene.text(
        header.x + ROW_PAD,
        text_vcenter(header.cy(), 14.5),
        "Keybinds",
        14.5,
        600,
        palette.on_surface,
        FontFamily::Sans,
    );
    let count_text = if kb.binds.len() == 1 {
        "1 shortcut".to_owned()
    } else {
        format!("{} shortcuts", kb.binds.len())
    };
    let badge_w = (advance_width(&count_text, 11.5) + 18.0).clamp(68.0, 116.0);
    let badge_x = header.right() - 46.0 - badge_w;
    scene.round_rect(
        badge_x,
        header.cy() - 11.0,
        badge_w,
        22.0,
        11.0,
        lerp_rgba(palette.container_highest, palette.secondary_container, fold_t),
    );
    scene.text_anchored(
        badge_x + badge_w * 0.5,
        text_vcenter(header.cy(), 11.5),
        &count_text,
        11.5,
        500,
        lerp_rgba(palette.on_surface_variant, palette.on_secondary_container, fold_t),
        FontFamily::Sans,
        TextAnchor::Center,
    );
    glint::context_menu::paint_rotating_chevron(
        scene,
        Rect::new(header.right() - 32.0, header.cy() - 10.0, 20.0, 20.0),
        fold_t,
        lerp_rgba(palette.on_surface_variant, palette.primary, fold_t),
    );

    if fold_t <= 0.005 {
        return bottom;
    }

    let body_y = header.bottom() + 4.0;
    let body_h = (bottom - body_y).max(20.0);
    let clip_bottom = body_y + body_h;
    let body_radii = [6.0, 6.0, SECTION_RADIUS, SECTION_RADIUS];
    let body_alpha = (fold_t * 1.15).clamp(0.0, 1.0);
    // Reserve exact animated height in `content.rects` so scroll_limit tracks smoothly.
    scene.round_rect_radii(
        x,
        body_y,
        w,
        body_h,
        body_radii,
        with_alpha(palette.container_high, body_alpha),
    );

    let edge_alpha = |y_pos: f32, item_h: f32| -> f32 {
        let vis = ((clip_bottom - y_pos) / item_h.max(24.0)).clamp(0.0, 1.0);
        vis * body_alpha
    };

    let inner_x = x + ROW_PAD;
    let inner_w = (w - ROW_PAD * 2.0).max(180.0);
    let slide_y = (1.0 - fold_t) * -10.0;
    let mut y = body_y + 14.0 + slide_y;

    // Toolbar
    let tb_alpha = edge_alpha(y, CONTROL_H);
    if tb_alpha > 0.02 {
        let mut tb = Scene::new([0.0; 4]);
        let add_w = 118.0;
        let reset_w = 64.0;
        let gap = 8.0;
        let filter_w = (inner_w - add_w - reset_w - gap * 2.0).max(100.0);
        let filter_rect = Rect::new(inner_x, y, filter_w, CONTROL_H);
        let filter_stroke = if kb.filter_focused {
            palette.primary
        } else {
            with_alpha(palette.outline_variant, 0.45)
        };
        tb.outlined_round_rect(
            filter_rect.x,
            filter_rect.y,
            filter_rect.w,
            filter_rect.h,
            10.0,
            if kb.filter_focused { 1.5 } else { 1.0 },
            with_alpha(palette.surface, 0.55),
            filter_stroke,
        );
        tb.text_anchored(
            filter_rect.x + 17.0,
            icon_vcenter(filter_rect.cy(), 16.0),
            "search",
            16.0,
            400,
            if kb.filter_focused {
                palette.primary
            } else {
                palette.on_surface_variant
            },
            FontFamily::Icons,
            TextAnchor::Center,
        );
        let filter_text = if kb.filter_query.is_empty() {
            "Filter shortcuts or commands"
        } else {
            kb.filter_query.as_str()
        };
        let max_fw = (filter_rect.w - 62.0).max(40.0);
        let shown_filter = capped_text(filter_text, max_fw, 12.5);
        tb.text(
            filter_rect.x + 32.0,
            text_vcenter(filter_rect.cy(), 12.5),
            &shown_filter,
            12.5,
            450,
            if kb.filter_query.is_empty() {
                with_alpha(palette.on_surface_variant, 0.72)
            } else {
                palette.on_surface
            },
            FontFamily::Sans,
        );
        if kb.filter_focused && kb.caret_visible {
            let cw = if kb.filter_query.is_empty() {
                0.0
            } else {
                advance_width(&shown_filter, 12.5)
            };
            tb.rect(
                filter_rect.x + 33.0 + cw.min(max_fw),
                filter_rect.cy() - 8.0,
                1.5,
                16.0,
                palette.primary,
            );
        }
        if !kb.filter_query.is_empty() {
            let clr = Rect::new(filter_rect.right() - 28.0, y + 3.0, 26.0, CONTROL_H - 6.0);
            tb.text_anchored(
                clr.cx(),
                icon_vcenter(clr.cy(), 15.0),
                "close",
                15.0,
                400,
                palette.on_surface_variant,
                FontFamily::Icons,
                TextAnchor::Center,
            );
        }

        let reset_base = Rect::new(filter_rect.right() + gap, y, reset_w, CONTROL_H);
        let (reset_rect, reset_r) = morph_rect(
            reset_base,
            ctrl_t(&kb.hover_anim, "reset"),
            ctrl_t(&kb.press_anim, "reset"),
            17.0,
            9.0,
        );
        tb.round_rect(
            reset_rect.x,
            reset_rect.y,
            reset_rect.w,
            reset_rect.h,
            reset_r,
            with_alpha(palette.on_surface, ctrl_t(&kb.hover_anim, "reset") * 0.08 + ctrl_t(&kb.press_anim, "reset") * 0.08),
        );
        tb.text_anchored(
            reset_rect.cx(),
            text_vcenter(reset_rect.cy(), 12.5),
            "Reset",
            12.5,
            550,
            palette.on_surface_variant,
            FontFamily::Sans,
            TextAnchor::Center,
        );

        let add_base = Rect::new(reset_base.right() + gap, y, add_w, CONTROL_H);
        let (add_rect, add_r) = morph_rect(
            add_base,
            ctrl_t(&kb.hover_anim, "add"),
            ctrl_t(&kb.press_anim, "add"),
            17.0,
            9.0,
        );
        tb.round_rect(add_rect.x, add_rect.y, add_rect.w, add_rect.h, add_r, palette.primary);
        let add_ov = ctrl_t(&kb.hover_anim, "add") * 0.1 + ctrl_t(&kb.press_anim, "add") * 0.12;
        if add_ov > 0.005 {
            tb.round_rect(
                add_rect.x,
                add_rect.y,
                add_rect.w,
                add_rect.h,
                add_r,
                with_alpha(palette.on_primary, add_ov),
            );
        }
        tb.text_anchored(
            add_rect.cx(),
            text_vcenter(add_rect.cy(), 12.5),
            "+ Add keybind",
            12.5,
            600,
            palette.on_primary,
            FontFamily::Sans,
            TextAnchor::Center,
        );
        scene.append_transformed(&tb, (0.0, 0.0), tb_alpha);
    }
    y += CONTROL_H + 12.0;

    // Sliding category filter strip
    let seg_alpha = edge_alpha(y, FILTER_SEG_H);
    if seg_alpha > 0.02 {
        let mut segs = Scene::new([0.0; 4]);
        let cats: [(Option<KeybindCategory>, &str); 6] = [
            (None, "All"),
            (Some(KeybindCategory::Command), "Command"),
            (Some(KeybindCategory::Window), "Window"),
            (Some(KeybindCategory::Workspace), "Workspace"),
            (Some(KeybindCategory::Shell), "Shell"),
            (Some(KeybindCategory::System), "System"),
        ];
        segs.round_rect(
            inner_x,
            y,
            inner_w,
            FILTER_SEG_H,
            16.0,
            with_alpha(palette.container_highest, 0.72),
        );
        let seg_w = inner_w / cats.len() as f32;
        let pill_x = inner_x + kb.filter_pill_idx.clamp(0.0, (cats.len() - 1) as f32) * seg_w;
        segs.round_rect(
            pill_x + 2.0,
            y + 2.0,
            seg_w - 4.0,
            FILTER_SEG_H - 4.0,
            14.0,
            palette.secondary_container,
        );
        for (i, (cat, label)) in cats.iter().enumerate() {
            let seg = Rect::new(inner_x + i as f32 * seg_w, y, seg_w, FILTER_SEG_H);
            let proximity = (1.0 - (kb.filter_pill_idx - i as f32).abs()).clamp(0.0, 1.0);
            if model.hover == Some(SettingsHit::KeybindsCategoryFilter(*cat)) && proximity < 0.5 {
                segs.round_rect(
                    seg.x + 2.0,
                    seg.y + 2.0,
                    seg.w - 4.0,
                    seg.h - 4.0,
                    14.0,
                    with_alpha(palette.on_surface, 0.06),
                );
            }
            segs.text_anchored(
                seg.cx(),
                text_vcenter(seg.cy(), 12.0),
                *label,
                12.0,
                if proximity > 0.5 { 600 } else { 500 },
                lerp_rgba(palette.on_surface_variant, palette.on_secondary_container, proximity),
                FontFamily::Sans,
                TextAnchor::Center,
            );
        }
        scene.append_transformed(&segs, (0.0, 0.0), seg_alpha);
    }
    y += FILTER_SEG_H + 14.0;

    // Animated inline composer reveal/collapse
    if let Some((draft, _)) = active_draft(kb) {
        let pad = 16.0;
        let cx = inner_x + pad;
        let cw = (inner_w - pad * 2.0).max(140.0);
        let full_h = composer_full_height(kb, draft, cw);
        let ct = kb.composer_t.clamp(0.0, 1.0);
        let composer_alpha = (ct * edge_alpha(y, 44.0)).clamp(0.0, 1.0);
        if composer_alpha > 0.01 {
            let mut cs = Scene::new([0.0; 4]);
            let visible_h = (full_h * ct).max(20.0);
            cs.outlined_round_rect(
                inner_x,
                y,
                inner_w,
                visible_h,
                14.0,
                1.0,
                with_alpha(palette.surface, 0.48),
                with_alpha(palette.outline_variant, 0.36),
            );
            let inner_alpha = ((ct - 0.16) / 0.84).clamp(0.0, 1.0);
            if inner_alpha > 0.02 {
                let mut ci = Scene::new([0.0; 4]);
                let mut cy = y + 16.0;
                let is_cap = kb.capturing == Some(KeybindCaptureTarget::Draft);
                let cap_rect = Rect::new(cx, cy, cw, 44.0);
                ci.outlined_round_rect(
                    cap_rect.x,
                    cap_rect.y,
                    cap_rect.w,
                    cap_rect.h,
                    11.0,
                    if is_cap { 1.8 } else { 1.0 },
                    if is_cap {
                        with_alpha(palette.primary, 0.14)
                    } else {
                        with_alpha(palette.container_highest, 0.65)
                    },
                    if is_cap {
                        palette.primary
                    } else {
                        with_alpha(palette.outline_variant, 0.45)
                    },
                );
                ci.text(
                    cap_rect.x + 14.0,
                    text_vcenter(cap_rect.cy(), 12.5),
                    if is_cap {
                        "Press shortcut keys  (Esc cancels)"
                    } else {
                        "Shortcut"
                    },
                    12.5,
                    550,
                    if is_cap {
                        palette.primary
                    } else {
                        palette.on_surface_variant
                    },
                    FontFamily::Sans,
                );
                let parts: Vec<String> = if is_cap {
                    kb.held_mods
                        .iter()
                        .map(|m| bwliss_shell::keybinds::pretty_mod(m))
                        .collect()
                } else {
                    let mut p: Vec<String> = draft
                        .mods
                        .iter()
                        .map(|m| bwliss_shell::keybinds::pretty_mod(m))
                        .collect();
                    if !draft.key.is_empty() {
                        let k = bwliss_shell::keybinds::pretty_key(&draft.key);
                        if !(draft.release && p.len() == 1 && p[0].eq_ignore_ascii_case(&k)) {
                            p.push(k);
                        }
                    }
                    p
                };
                if !parts.is_empty() {
                    paint_keycaps(
                        &mut ci,
                        palette,
                        cap_rect.right() - 12.0,
                        cap_rect.cy(),
                        &parts,
                        if is_cap { 1.0 } else { 0.0 },
                        0.0,
                    );
                } else if !is_cap {
                    ci.text_anchored(
                        cap_rect.right() - 14.0,
                        text_vcenter(cap_rect.cy(), 12.0),
                        "Click to record",
                        12.0,
                        500,
                        palette.primary,
                        FontFamily::Sans,
                        TextAnchor::End,
                    );
                }
                cy += 44.0;
                if let Some(other) = find_conflict(
                    &kb.binds,
                    draft.editing_id.as_deref(),
                    &draft.mods,
                    &draft.key,
                    draft.release,
                ) {
                    let msg = format!(
                        "Conflicts with {} (replaces on save)",
                        other.label
                    );
                    ci.text(
                        cx + 4.0,
                        cy + 5.0,
                        capped_text(&msg, cw - 8.0, 11.5),
                        11.5,
                        500,
                        palette.error,
                        FontFamily::Sans,
                    );
                    cy += 24.0;
                } else {
                    cy += 14.0;
                }

                // Sliding action category selector inside composer
                ci.round_rect(
                    cx,
                    cy,
                    cw,
                    FILTER_SEG_H,
                    16.0,
                    with_alpha(palette.container_highest, 0.72),
                );
                let d_seg_w = cw / KeybindCategory::ALL.len() as f32;
                let d_pill_x = cx
                    + kb.draft_pill_idx
                        .clamp(0.0, (KeybindCategory::ALL.len() - 1) as f32)
                        * d_seg_w;
                ci.round_rect(
                    d_pill_x + 2.0,
                    cy + 2.0,
                    d_seg_w - 4.0,
                    FILTER_SEG_H - 4.0,
                    14.0,
                    palette.secondary_container,
                );
                for (i, cat) in KeybindCategory::ALL.iter().enumerate() {
                    let seg = Rect::new(cx + i as f32 * d_seg_w, cy, d_seg_w, FILTER_SEG_H);
                    let prox = (1.0 - (kb.draft_pill_idx - i as f32).abs()).clamp(0.0, 1.0);
                    ci.text_anchored(
                        seg.cx(),
                        text_vcenter(seg.cy(), 12.0),
                        cat.label(),
                        12.0,
                        if prox > 0.5 { 600 } else { 500 },
                        lerp_rgba(palette.on_surface_variant, palette.on_secondary_container, prox),
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
                cy += FILTER_SEG_H + 12.0;

                // Crossfading target body (Command fields or preset grid)
                let mut target_scene = Scene::new([0.0; 4]);
                if draft.category == KeybindCategory::Command {
                    let cmd_w = (cw * 0.62 - 5.0).max(100.0);
                    let lbl_w = (cw - cmd_w - 10.0).max(80.0);
                    let cmd_rect = Rect::new(cx, cy, cmd_w, CONTROL_H + 2.0);
                    let lbl_rect = Rect::new(cx + cmd_w + 10.0, cy, lbl_w, CONTROL_H + 2.0);
                    let cmd_active = kb.draft_focus == KeybindDraftFocus::Command;
                    let lbl_active = kb.draft_focus == KeybindDraftFocus::Label;
                    target_scene.outlined_round_rect(
                        cmd_rect.x,
                        cmd_rect.y,
                        cmd_rect.w,
                        cmd_rect.h,
                        10.0,
                        if cmd_active { 1.5 } else { 1.0 },
                        with_alpha(palette.surface, 0.72),
                        if cmd_active {
                            palette.primary
                        } else {
                            with_alpha(palette.outline_variant, 0.45)
                        },
                    );
                    let cmd_shown = if draft.command_text.is_empty() {
                        "Command, e.g. kitty or bwliss-files".to_owned()
                    } else {
                        capped_text(&draft.command_text, cmd_rect.w - 26.0, 12.5)
                    };
                    target_scene.text(
                        cmd_rect.x + 12.0,
                        text_vcenter(cmd_rect.cy(), 12.5),
                        &cmd_shown,
                        12.5,
                        450,
                        if draft.command_text.is_empty() {
                            with_alpha(palette.on_surface_variant, 0.72)
                        } else {
                            palette.on_surface
                        },
                        FontFamily::Sans,
                    );
                    if cmd_active && kb.caret_visible {
                        let tw = if draft.command_text.is_empty() {
                            0.0
                        } else {
                            advance_width(&cmd_shown, 12.5)
                        };
                        target_scene.rect(
                            cmd_rect.x + 13.0 + tw.min(cmd_rect.w - 26.0),
                            cmd_rect.cy() - 8.0,
                            1.5,
                            16.0,
                            palette.primary,
                        );
                    }
                    target_scene.outlined_round_rect(
                        lbl_rect.x,
                        lbl_rect.y,
                        lbl_rect.w,
                        lbl_rect.h,
                        10.0,
                        if lbl_active { 1.5 } else { 1.0 },
                        with_alpha(palette.surface, 0.72),
                        if lbl_active {
                            palette.primary
                        } else {
                            with_alpha(palette.outline_variant, 0.45)
                        },
                    );
                    let lbl_shown = if draft.label.is_empty() {
                        "Label (optional)".to_owned()
                    } else {
                        capped_text(&draft.label, lbl_rect.w - 26.0, 12.5)
                    };
                    target_scene.text(
                        lbl_rect.x + 12.0,
                        text_vcenter(lbl_rect.cy(), 12.5),
                        &lbl_shown,
                        12.5,
                        450,
                        if draft.label.is_empty() {
                            with_alpha(palette.on_surface_variant, 0.72)
                        } else {
                            palette.on_surface
                        },
                        FontFamily::Sans,
                    );
                    if lbl_active && kb.caret_visible {
                        let tw = if draft.label.is_empty() {
                            0.0
                        } else {
                            advance_width(&lbl_shown, 12.5)
                        };
                        target_scene.rect(
                            lbl_rect.x + 13.0 + tw.min(lbl_rect.w - 26.0),
                            lbl_rect.cy() - 8.0,
                            1.5,
                            16.0,
                            palette.primary,
                        );
                    }
                    cy += CONTROL_H + 2.0 + 14.0;
                } else {
                    let presets = presets_for(draft.category);
                    let cols = if cw >= 420.0 { 2 } else { 1 };
                    let col_gap = 6.0;
                    let row_gap = 4.0;
                    let item_h = 34.0;
                    let item_w = (cw - col_gap * (cols as f32 - 1.0)) / cols as f32;
                    let total_rows = presets.len().div_ceil(cols);
                    for (idx, preset) in presets.iter().enumerate() {
                        let r = idx / cols;
                        let c = idx % cols;
                        let rect = Rect::new(
                            cx + c as f32 * (item_w + col_gap),
                            cy + r as f32 * (item_h + row_gap),
                            item_w,
                            item_h,
                        );
                        let selected = draft.action == preset.action
                            && draft.args.join(" ") == preset.args.join(" ");
                        let hovered = model.hover == Some(SettingsHit::KeybindsDraftPreset(idx));
                        if selected {
                            target_scene.round_rect(
                                rect.x,
                                rect.y,
                                rect.w,
                                rect.h,
                                9.0,
                                palette.secondary_container,
                            );
                        } else if hovered {
                            target_scene.round_rect(
                                rect.x,
                                rect.y,
                                rect.w,
                                rect.h,
                                9.0,
                                with_alpha(palette.on_surface, 0.06),
                            );
                        }
                        target_scene.text(
                            rect.x + 12.0,
                            text_vcenter(rect.cy(), 12.5),
                            capped_text(preset.label, rect.w - 34.0, 12.5),
                            12.5,
                            if selected { 600 } else { 500 },
                            if selected {
                                palette.on_secondary_container
                            } else {
                                palette.on_surface
                            },
                            FontFamily::Sans,
                        );
                        if selected {
                            target_scene.text_anchored(
                                rect.right() - 16.0,
                                icon_vcenter(rect.cy(), 16.0),
                                "check",
                                16.0,
                                500,
                                palette.on_secondary_container,
                                FontFamily::Icons,
                                TextAnchor::Center,
                            );
                        }
                    }
                    cy += total_rows as f32 * (item_h + row_gap) + 10.0;
                }
                let draft_cat = draft_cat_index(draft.category);
                let draft_dx = kb.draft_slide.offset(draft_cat, cw * 0.16);
                let draft_a = (kb.draft_tab_fade * (1.0 - (draft_dx.abs() / (cw * 0.16).max(1.0)) * 0.65))
                    .clamp(0.05, 1.0);
                ci.append_transformed(&target_scene, (draft_dx, 0.0), draft_a);

                // Footer buttons with spring hover/press radius morphing
                let save_w = 124.0;
                let cancel_w = 76.0;
                let del_w = 76.0;
                let save_base = Rect::new(cx + cw - save_w, cy, save_w, CONTROL_H);
                let cancel_base = Rect::new(save_base.x - 8.0 - cancel_w, cy, cancel_w, CONTROL_H);
                let ready = draft.can_save();
                let (save_rect, save_r) = morph_rect(
                    save_base,
                    if ready { ctrl_t(&kb.hover_anim, "draft:save") } else { 0.0 },
                    if ready { ctrl_t(&kb.press_anim, "draft:save") } else { 0.0 },
                    17.0,
                    9.0,
                );
                ci.round_rect(
                    save_rect.x,
                    save_rect.y,
                    save_rect.w,
                    save_rect.h,
                    save_r,
                    if ready {
                        palette.primary
                    } else {
                        with_alpha(palette.on_surface, 0.14)
                    },
                );
                ci.text_anchored(
                    save_rect.cx(),
                    text_vcenter(save_rect.cy(), 12.5),
                    "Save shortcut",
                    12.5,
                    600,
                    if ready {
                        palette.on_primary
                    } else {
                        with_alpha(palette.on_surface_variant, 0.55)
                    },
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                let (cancel_rect, cancel_r) = morph_rect(
                    cancel_base,
                    ctrl_t(&kb.hover_anim, "draft:cancel"),
                    ctrl_t(&kb.press_anim, "draft:cancel"),
                    17.0,
                    9.0,
                );
                ci.round_rect(
                    cancel_rect.x,
                    cancel_rect.y,
                    cancel_rect.w,
                    cancel_rect.h,
                    cancel_r,
                    with_alpha(
                        palette.on_surface,
                        ctrl_t(&kb.hover_anim, "draft:cancel") * 0.08
                            + ctrl_t(&kb.press_anim, "draft:cancel") * 0.08,
                    ),
                );
                ci.text_anchored(
                    cancel_rect.cx(),
                    text_vcenter(cancel_rect.cy(), 12.5),
                    "Cancel",
                    12.5,
                    550,
                    palette.on_surface_variant,
                    FontFamily::Sans,
                    TextAnchor::Center,
                );
                if draft.editing_id.is_some() {
                    let del_base = Rect::new(cx, cy, del_w, CONTROL_H);
                    let (del_rect, del_r) = morph_rect(
                        del_base,
                        ctrl_t(&kb.hover_anim, "draft:delete"),
                        ctrl_t(&kb.press_anim, "draft:delete"),
                        17.0,
                        9.0,
                    );
                    ci.round_rect(
                        del_rect.x,
                        del_rect.y,
                        del_rect.w,
                        del_rect.h,
                        del_r,
                        with_alpha(
                            palette.error,
                            ctrl_t(&kb.hover_anim, "draft:delete") * 0.16
                                + ctrl_t(&kb.press_anim, "draft:delete") * 0.16,
                        ),
                    );
                    ci.text_anchored(
                        del_rect.cx(),
                        text_vcenter(del_rect.cy(), 12.5),
                        "Delete",
                        12.5,
                        550,
                        palette.error,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                }
                cs.append_transformed(&ci, (0.0, (1.0 - inner_alpha) * -8.0), inner_alpha);
            }
            scene.append_transformed(&cs, (0.0, (1.0 - ct) * -6.0), composer_alpha);
        }
        y += (full_h + 12.0) * ct;
    }

    // Bind rows with SlideView horizontal tab slide, switches, and expressive buttons
    let list_cat = filter_cat_index(kb.filter_category);
    let list_slide_x = kb.filter_slide.offset(list_cat, w * 0.16);
    let list_fade = (kb.tab_fade * (1.0 - (list_slide_x.abs() / (w * 0.16).max(1.0)) * 0.65))
        .clamp(0.0, 1.0);
    let visible = filtered_binds(kb);
    if visible.is_empty() {
        let a = edge_alpha(y, 58.0) * list_fade;
        if a > 0.02 {
            let mut empty = Scene::new([0.0; 4]);
            empty.text_anchored(
                x + w * 0.5,
                text_vcenter(y + 28.0, 13.0),
                "No matching shortcuts",
                13.0,
                500,
                palette.on_surface_variant,
                FontFamily::Sans,
                TextAnchor::Center,
            );
            scene.append_transformed(&empty, (list_slide_x, 0.0), a);
        }
    } else {
        for (idx, bind) in visible.iter().enumerate() {
            let row_a = edge_alpha(y, BIND_ROW_H) * list_fade;
            if row_a > 0.02 {
                let mut rs = Scene::new([0.0; 4]);
                let row = Rect::new(x, y, w, BIND_ROW_H);
                if idx > 0 {
                    rs.rect(
                        x + ROW_PAD,
                        y,
                        w - ROW_PAD * 2.0,
                        1.0,
                        with_alpha(palette.outline_variant, 0.24),
                    );
                }
                let edit_key = format!("edit:{}", bind.id);
                let del_key = format!("del:{}", bind.id);
                let cap_key = format!("cap:{}", bind.id);
                let row_hov = ctrl_t(&kb.hover_anim, &edit_key)
                    .max(ctrl_t(&kb.hover_anim, &del_key))
                    .max(ctrl_t(&kb.hover_anim, &cap_key));
                if row_hov > 0.01 {
                    rs.round_rect(
                        row.x + 6.0,
                        row.y + 3.0,
                        row.w - 12.0,
                        row.h - 6.0,
                        10.0,
                        with_alpha(palette.on_surface, 0.045 * row_hov),
                    );
                }

                let del_base = Rect::new(row.right() - ROW_PAD - 30.0, row.cy() - 15.0, 30.0, 30.0);
                let edit_base = Rect::new(del_base.x - 6.0 - 30.0, row.cy() - 15.0, 30.0, 30.0);
                let sw_rect = Rect::new(edit_base.x - 12.0 - 46.0, row.cy() - 14.0, 46.0, 28.0);
                let is_cap =
                    kb.capturing.as_ref() == Some(&KeybindCaptureTarget::Row(bind.id.clone()));
                let chord_w = measure_chord_pill_w(bind, is_cap);
                let cap_rect =
                    Rect::new(sw_rect.x - 12.0 - chord_w, row.cy() - 14.0, chord_w, 28.0);
                let text_w = (cap_rect.x - (row.x + ROW_PAD) - 14.0).max(80.0);

                let sw_pos = kb
                    .switch_anim
                    .get(&bind.id)
                    .copied()
                    .unwrap_or(if bind.enabled { 1.0 } else { 0.0 })
                    .clamp(0.0, 1.0);
                let dim = 0.48 + 0.52 * sw_pos;
                rs.text(
                    row.x + ROW_PAD,
                    row.y + 12.0,
                    capped_text(&bind.label, text_w, 13.5),
                    13.5,
                    550,
                    with_alpha(palette.on_surface, dim),
                    FontFamily::Sans,
                );
                let detail = if bind.release {
                    format!("On release · {}", bind.summary())
                } else {
                    bind.summary()
                };
                rs.text(
                    row.x + ROW_PAD,
                    row.y + 33.0,
                    capped_text(&detail, text_w, 12.0),
                    12.0,
                    450,
                    with_alpha(palette.on_surface_variant, dim * 0.9),
                    FontFamily::Sans,
                );

                if is_cap {
                    rs.outlined_round_rect(
                        cap_rect.x,
                        cap_rect.y,
                        cap_rect.w,
                        cap_rect.h,
                        8.0,
                        1.5,
                        with_alpha(palette.primary, 0.16),
                        palette.primary,
                    );
                    let label = if kb.held_mods.is_empty() {
                        "Press keys…".to_owned()
                    } else {
                        format!(
                            "{} + …",
                            kb.held_mods
                                .iter()
                                .map(|m| bwliss_shell::keybinds::pretty_mod(m))
                                .collect::<Vec<_>>()
                                .join(" + ")
                        )
                    };
                    rs.text_anchored(
                        cap_rect.cx(),
                        text_vcenter(cap_rect.cy(), 11.5),
                        label,
                        11.5,
                        600,
                        palette.primary,
                        FontFamily::Sans,
                        TextAnchor::Center,
                    );
                } else {
                    paint_keycaps(
                        &mut rs,
                        palette,
                        cap_rect.right(),
                        row.cy(),
                        &bind.chord_parts(),
                        ctrl_t(&kb.hover_anim, &cap_key),
                        ctrl_t(&kb.press_anim, &cap_key),
                    );
                }

                paint_switch(&mut rs, palette, sw_rect, sw_pos, sw_pos);

                let e_hov = ctrl_t(&kb.hover_anim, &edit_key);
                let e_prs = ctrl_t(&kb.press_anim, &edit_key);
                let (edit_rect, edit_r) = morph_rect(edit_base, e_hov, e_prs, 15.0, 7.0);
                if e_hov > 0.01 || e_prs > 0.01 {
                    rs.round_rect(
                        edit_rect.x,
                        edit_rect.y,
                        edit_rect.w,
                        edit_rect.h,
                        edit_r,
                        with_alpha(palette.on_surface, e_hov * 0.10 + e_prs * 0.10),
                    );
                }
                rs.text_anchored(
                    edit_rect.cx(),
                    icon_vcenter(edit_rect.cy(), 16.0),
                    "edit",
                    16.0,
                    400,
                    lerp_rgba(palette.on_surface_variant, palette.on_surface, e_hov.max(e_prs)),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );

                let d_hov = ctrl_t(&kb.hover_anim, &del_key);
                let d_prs = ctrl_t(&kb.press_anim, &del_key);
                let (del_rect, del_r) = morph_rect(del_base, d_hov, d_prs, 15.0, 7.0);
                if d_hov > 0.01 || d_prs > 0.01 {
                    rs.round_rect(
                        del_rect.x,
                        del_rect.y,
                        del_rect.w,
                        del_rect.h,
                        del_r,
                        with_alpha(palette.error, d_hov * 0.16 + d_prs * 0.14),
                    );
                }
                rs.text_anchored(
                    del_rect.cx(),
                    icon_vcenter(del_rect.cy(), 16.0),
                    "delete",
                    16.0,
                    400,
                    lerp_rgba(
                        with_alpha(palette.on_surface_variant, 0.8),
                        palette.error,
                        d_hov.max(d_prs),
                    ),
                    FontFamily::Icons,
                    TextAnchor::Center,
                );
                scene.append_transformed(&rs, (list_slide_x, 0.0), row_a);
            }
            y += BIND_ROW_H;
        }
    }

    bottom
}
