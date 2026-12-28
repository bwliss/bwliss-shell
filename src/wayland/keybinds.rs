// SPDX-License-Identifier: MPL-2.0
//! Event handlers, spring animations, and live `libatomical`.

use bwliss_shell::keybind_store::{self, presets_for};
use bwliss_shell::keybinds::{canonical_mods, find_conflict, KeybindCategory, UserKeybind};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};

use super::*;
use crate::render::paint::keybinds_ui::{
    compute_natural_body_h, draft_cat_index, filter_cat_index, hit_key, section_top,
};
use crate::render::paint::{KeybindCaptureTarget, KeybindDraft, KeybindDraftFocus};

fn step_exp(current: &mut f32, target: f32, speed: f32, dt: f32, reduced: bool) -> bool {
    let diff = target - *current;
    if diff.abs() < 0.002 {
        if *current != target {
            *current = target;
            return true;
        }
        return false;
    }
    if reduced {
        *current = target;
    } else {
        let k = (1.0 - (-dt * speed).exp()).clamp(0.0, 1.0);
        *current += diff * k;
    }
    true
}

impl App {
    pub(super) fn persist_keybinds(&mut self) {
        let Some(binds) = self.settings.as_ref().map(|s| s.keybinds.binds.clone()) else {
            return;
        };
        match keybind_store::save(&binds, self.super_launcher_pref()) {
            Ok(()) => self.announce_keybinds(),
            Err(err) => {
                atomical::log_error!("Bwliss: failed to save keybinds: {err}");
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.notice = Some(err);
                }
            }
        }
    }

    /// Tells KitWM to read the shortcuts again.
    fn announce_keybinds(&mut self) {
        if self.atomical_ctl.is_none() {
            self.atomical_ctl = super::lockscreen::open_atomical_ctl();
        }
        if let Some(ctl) = self.atomical_ctl.as_ref() {
            ctl.bump_keybinds();
        }
    }

    pub(super) fn super_launcher_pref(&self) -> Option<bool> {
        self.prefs
            .extra
            .get("keybindsSuperLauncher")
            .and_then(serde_json::Value::as_bool)
    }

    /// Makes shortcuts that call a script nobody installs work again.
    pub(super) fn repair_keybinds(&mut self) {
        match keybind_store::repair(self.super_launcher_pref()) {
            Ok(true) => {
                atomical::log_prod!("Bwliss: repaired shortcuts that ran a missing script");
                self.announce_keybinds();
            }
            Ok(false) => {}
            Err(err) => atomical::log_error!("Bwliss: could not repair shortcuts: {err}"),
        }
    }

    /// Keeps KitWM from acting on shortcuts while one is being recorded.
    pub(super) fn sync_shortcut_inhibitor(&mut self) {
        let recording = self
            .settings
            .as_ref()
            .filter(|settings| settings.visible && settings.keybinds.capturing.is_some());
        match (recording, self.shortcuts_inhibitor.is_some()) {
            (Some(settings), false) => {
                if let (Some(manager), Some(seat)) =
                    (&self.shortcuts_inhibit_manager, self.seat_state.seats().next())
                {
                    self.shortcuts_inhibitor = Some(manager.inhibit_shortcuts(
                        settings.window.wl_surface(),
                        &seat,
                        &self.qh,
                        (),
                    ));
                }
            }
            (None, true) => {
                if let Some(inhibitor) = self.shortcuts_inhibitor.take() {
                    inhibitor.destroy();
                }
            }
            _ => {}
        }
    }

    /// Records the Super key on its own, which counts when it is let go.
    pub(super) fn settings_keybinds_release(&mut self, event: &KeyEvent) {
        if self.page != SettingsPage::Keybinds
            || !matches!(event.keysym, Keysym::Super_L | Keysym::Super_R)
        {
            return;
        }
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        let alone = settings.keybinds.held_mods == ["SUPER"];
        settings.keybinds.held_mods.clear();
        if let (true, Some(target)) = (alone, settings.keybinds.capturing.clone()) {
            let key = if event.keysym == Keysym::Super_R {
                "Super_R"
            } else {
                "Super_L"
            };
            self.record_chord(target, vec!["SUPER".to_owned()], key.to_owned(), true);
        }
    }

    fn record_chord(
        &mut self,
        target: KeybindCaptureTarget,
        mods: Vec<String>,
        key: String,
        release: bool,
    ) {
        let mut persist = false;
        if let Some(s) = self.settings.as_mut() {
            match target {
                KeybindCaptureTarget::Draft => {
                    if let Some(draft) = s.keybinds.draft.as_mut() {
                        draft.mods = mods;
                        draft.key = key;
                        draft.release = release;
                    }
                }
                KeybindCaptureTarget::Row(id) => {
                    let conflict = find_conflict(&s.keybinds.binds, Some(&id), &mods, &key, release)
                        .map(|bind| bind.id.clone());
                    for bind in &mut s.keybinds.binds {
                        if Some(&bind.id) == conflict.as_ref() {
                            bind.enabled = false;
                        } else if bind.id == id {
                            bind.mods = mods.clone();
                            bind.key = key.clone();
                            bind.release = release;
                            bind.enabled = true;
                            persist = true;
                        }
                    }
                }
            }
            s.keybinds.capturing = None;
            s.keybinds.held_mods.clear();
        }
        if persist {
            self.persist_keybinds();
        }
        self.dirty_settings = true;
    }

    pub(super) fn ensure_keybinds_loaded(&mut self) {
        let super_launcher = self.super_launcher_pref();
        if let Some(s) = self.settings.as_mut() {
            if s.keybinds.binds.is_empty() {
                s.keybinds.binds = keybind_store::load(super_launcher);
            }
        }
    }

    pub(super) fn tick_keybinds_fold(&mut self, dt: f32) -> bool {
        let reduced = self.motion.reduced;
        let Some(s) = self.settings.as_mut() else {
            return false;
        };
        let mut dirty = false;
        let kb = &mut s.keybinds;

        let fold_target = if kb.open { 1.0 } else { 0.0 };
        dirty |= step_exp(&mut kb.fold_t, fold_target, 14.0, dt, reduced);

        let comp_target = if kb.draft.is_some() { 1.0 } else { 0.0 };
        dirty |= step_exp(&mut kb.composer_t, comp_target, 15.0, dt, reduced);
        if kb.draft.is_none() && kb.composer_t <= 0.004 && kb.closing_draft.is_some() {
            kb.closing_draft = None;
            dirty = true;
        }

        let filter_target = filter_cat_index(kb.filter_category) as f32;
        dirty |= step_exp(&mut kb.filter_pill_idx, filter_target, 17.0, dt, reduced);
        if let Some(d) = kb.draft.as_ref().or(kb.closing_draft.as_ref()) {
            let draft_target = draft_cat_index(d.category) as f32;
            dirty |= step_exp(&mut kb.draft_pill_idx, draft_target, 17.0, dt, reduced);
        }

        if reduced {
            kb.filter_slide.snap_to(kb.filter_slide.page());
            kb.draft_slide.snap_to(kb.draft_slide.page());
        } else {
            dirty |= kb.filter_slide.advance(dt);
            dirty |= kb.draft_slide.advance(dt);
        }
        dirty |= step_exp(&mut kb.tab_fade, 1.0, 12.0, dt, reduced);
        dirty |= step_exp(&mut kb.draft_tab_fade, 1.0, 12.0, dt, reduced);

        let content_w = (s.logical_w as f32 - 310.0).clamp(320.0, 1100.0);
        let natural_h = compute_natural_body_h(kb, content_w);
        kb.target_body_h = natural_h;
        if kb.animated_body_h <= 1.0 {
            kb.animated_body_h = natural_h;
        } else {
            dirty |= step_exp(&mut kb.animated_body_h, natural_h, 14.0, dt, reduced);
        }

        for bind in &kb.binds {
            let target = if bind.enabled { 1.0 } else { 0.0 };
            let entry = kb.switch_anim.entry(bind.id.clone()).or_insert(target);
            dirty |= step_exp(entry, target, 18.0, dt, reduced);
        }

        let hover_active = s.hover.as_ref().and_then(hit_key);
        let press_active = s.pressed.as_ref().and_then(hit_key);
        if let Some(k) = hover_active.as_ref() {
            kb.hover_anim.entry(k.clone()).or_insert(0.0);
        }
        if let Some(k) = press_active.as_ref() {
            kb.press_anim.entry(k.clone()).or_insert(0.0);
        }
        let mut stale_h = Vec::new();
        for (k, v) in &mut kb.hover_anim {
            let tgt = if hover_active.as_deref() == Some(k.as_str()) {
                1.0
            } else {
                0.0
            };
            dirty |= step_exp(v, tgt, 18.0, dt, reduced);
            if tgt == 0.0 && *v <= 0.002 {
                stale_h.push(k.clone());
            }
        }
        for k in stale_h {
            kb.hover_anim.remove(&k);
        }
        let mut stale_p = Vec::new();
        for (k, v) in &mut kb.press_anim {
            let tgt = if press_active.as_deref() == Some(k.as_str()) {
                1.0
            } else {
                0.0
            };
            dirty |= step_exp(v, tgt, 24.0, dt, reduced);
            if tgt == 0.0 && *v <= 0.002 {
                stale_p.push(k.clone());
            }
        }
        for k in stale_p {
            kb.press_anim.remove(&k);
        }

        dirty
    }

    pub(super) fn activate_keybinds_hit(&mut self, hit: SettingsHit) -> bool {
        let mut persist = false;
        let mut open_reset_modal = false;
        let mut open_delete_modal: Option<(String, String, String)> = None;
        let mut scroll_to_composer = false;

        let handled = match hit {
            SettingsHit::KeybindsToggle => {
                self.ensure_keybinds_loaded();
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.open = !s.keybinds.open;
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.keybinds.filter_focused = false;
                    s.keybinds.reset_armed = false;
                    s.search_focus = false;
                }
                true
            }
            SettingsHit::KeybindsAdd => {
                self.ensure_keybinds_loaded();
                if let Some(s) = self.settings.as_mut() {
                    let d = KeybindDraft::new_empty();
                    let d_idx = draft_cat_index(d.category);
                    s.keybinds.draft_pill_idx = d_idx as f32;
                    s.keybinds.draft_slide.snap_to(d_idx);
                    s.keybinds.open = true;
                    s.keybinds.closing_draft = None;
                    s.keybinds.draft = Some(d);
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.keybinds.filter_focused = false;
                    s.keybinds.capturing = Some(KeybindCaptureTarget::Draft);
                    s.keybinds.held_mods.clear();
                    s.keybinds.reset_armed = false;
                    s.search_focus = false;
                    scroll_to_composer = true;
                }
                true
            }
            SettingsHit::KeybindsReset => {
                open_reset_modal = true;
                true
            }
            SettingsHit::KeybindsFilterInput => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.filter_focused = true;
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                    s.search_focus = false;
                }
                self.caret_blink.reset(unix_millis_now());
                true
            }
            SettingsHit::KeybindsFilterClear => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.filter_query.clear();
                    s.keybinds.tab_fade = 0.45;
                }
                true
            }
            SettingsHit::KeybindsCategoryFilter(cat) => {
                if let Some(s) = self.settings.as_mut() {
                    if s.keybinds.filter_category != cat {
                        s.keybinds.filter_category = cat;
                        s.keybinds.filter_slide.set_page(filter_cat_index(cat));
                        s.keybinds.tab_fade = 0.22;
                    }
                    s.keybinds.reset_armed = false;
                }
                true
            }
            SettingsHit::KeybindsRowToggle(id) => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(bind) = s.keybinds.binds.iter_mut().find(|b| b.id == id) {
                        bind.enabled = !bind.enabled;
                        persist = true;
                    }
                }
                true
            }
            SettingsHit::KeybindsRowCapture(id) => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.capturing = Some(KeybindCaptureTarget::Row(id));
                    s.keybinds.held_mods.clear();
                    s.keybinds.filter_focused = false;
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.search_focus = false;
                }
                true
            }
            SettingsHit::KeybindsRowEdit(id) => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(bind) = s.keybinds.binds.iter().find(|b| b.id == id) {
                        let d = KeybindDraft::from_existing(bind);
                        let d_idx = draft_cat_index(d.category);
                        s.keybinds.draft_pill_idx = d_idx as f32;
                        s.keybinds.draft_slide.snap_to(d_idx);
                        s.keybinds.closing_draft = None;
                        s.keybinds.draft = Some(d);
                        s.keybinds.draft_tab_fade = 0.35;
                        s.keybinds.capturing = None;
                        s.keybinds.held_mods.clear();
                        s.keybinds.filter_focused = false;
                        s.keybinds.draft_focus = KeybindDraftFocus::None;
                        s.search_focus = false;
                        scroll_to_composer = true;
                    }
                }
                true
            }
            SettingsHit::KeybindsRowDelete(id) => {
                if let Some(s) = self.settings.as_ref() {
                    if let Some(bind) = s.keybinds.binds.iter().find(|b| b.id == id) {
                        let chord = bind.chord_parts().join(" + ");
                        open_delete_modal = Some((bind.id.clone(), bind.label.clone(), chord));
                    }
                }
                true
            }
            SettingsHit::KeybindsDraftCapture => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.capturing = Some(KeybindCaptureTarget::Draft);
                    s.keybinds.held_mods.clear();
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.keybinds.filter_focused = false;
                    s.search_focus = false;
                }
                true
            }
            SettingsHit::KeybindsDraftCategory(cat) => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(draft) = s.keybinds.draft.as_mut() {
                        if draft.category != cat {
                            draft.category = cat;
                            s.keybinds.draft_slide.set_page(draft_cat_index(cat));
                            s.keybinds.draft_tab_fade = 0.20;
                        }
                        s.keybinds.capturing = None;
                        s.keybinds.held_mods.clear();
                        if cat == KeybindCategory::Command {
                            draft.action = "spawn".to_owned();
                            draft.args = if draft.command_text.trim().is_empty() {
                                Vec::new()
                            } else {
                                vec![draft.command_text.trim().to_owned()]
                            };
                            s.keybinds.draft_focus = KeybindDraftFocus::Command;
                            self.caret_blink.reset(unix_millis_now());
                        } else {
                            let presets = presets_for(cat);
                            if let Some(first) = presets.first() {
                                draft.action = first.action.to_owned();
                                draft.args = first.args.iter().map(|a| (*a).to_owned()).collect();
                                if draft.label.trim().is_empty() {
                                    draft.label = first.label.to_owned();
                                }
                            }
                            s.keybinds.draft_focus = KeybindDraftFocus::None;
                        }
                        if matches!(
                            s.hover,
                            Some(
                                SettingsHit::KeybindsDraftCommandInput
                                    | SettingsHit::KeybindsDraftLabelInput
                            )
                        ) {
                            s.hover = None;
                        }
                    }
                }
                true
            }
            SettingsHit::KeybindsDraftPreset(idx) => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(draft) = s.keybinds.draft.as_mut() {
                        let presets = presets_for(draft.category);
                        if let Some(preset) = presets.get(idx) {
                            draft.action = preset.action.to_owned();
                            draft.args = preset.args.iter().map(|a| (*a).to_owned()).collect();
                            draft.label = preset.label.to_owned();
                        }
                    }
                }
                true
            }
            SettingsHit::KeybindsDraftCommandInput => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.draft_focus = KeybindDraftFocus::Command;
                    s.keybinds.filter_focused = false;
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                    s.search_focus = false;
                }
                self.caret_blink.reset(unix_millis_now());
                true
            }
            SettingsHit::KeybindsDraftLabelInput => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.draft_focus = KeybindDraftFocus::Label;
                    s.keybinds.filter_focused = false;
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                    s.search_focus = false;
                }
                self.caret_blink.reset(unix_millis_now());
                true
            }
            SettingsHit::KeybindsDraftSave => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(draft) = s.keybinds.draft.clone() {
                        if draft.can_save() {
                            let mods = canonical_mods(&draft.mods);
                            let args = if draft.category == KeybindCategory::Command {
                                vec![draft.command_text.trim().to_owned()]
                            } else {
                                draft.args.clone()
                            };
                            let label = if !draft.label.trim().is_empty() {
                                draft.label.trim().to_owned()
                            } else if draft.category == KeybindCategory::Command {
                                let first = draft
                                    .command_text
                                    .split_whitespace()
                                    .next()
                                    .unwrap_or("Command")
                                    .rsplit('/')
                                    .next()
                                    .unwrap_or("Command");
                                let mut name = first.to_owned();
                                if let Some(ch) = name.get_mut(..1) {
                                    ch.make_ascii_uppercase();
                                }
                                name
                            } else {
                                draft.action.replace('_', " ")
                            };
                            if let Some(conflict_id) = find_conflict(
                                &s.keybinds.binds,
                                draft.editing_id.as_deref(),
                                &mods,
                                &draft.key,
                                draft.release,
                            )
                            .map(|b| b.id.clone())
                            {
                                if let Some(c) =
                                    s.keybinds.binds.iter_mut().find(|b| b.id == conflict_id)
                                {
                                    c.enabled = false;
                                }
                            }
                            if let Some(existing_id) = draft.editing_id.clone() {
                                if let Some(target) =
                                    s.keybinds.binds.iter_mut().find(|b| b.id == existing_id)
                                {
                                    target.label = label;
                                    target.category = draft.category.as_str().to_owned();
                                    target.mods = mods;
                                    target.key = draft.key.clone();
                                    target.action = draft.action.clone();
                                    target.args = args;
                                    target.release = draft.release;
                                    target.enabled = true;
                                }
                            } else {
                                let id = format!("user-{}", unix_millis_now());
                                s.keybinds.binds.insert(
                                    0,
                                    UserKeybind {
                                        id,
                                        label,
                                        category: draft.category.as_str().to_owned(),
                                        mods,
                                        key: draft.key.clone(),
                                        action: draft.action.clone(),
                                        args,
                                        enabled: true,
                                        release: draft.release,
                                    },
                                );
                            }
                            s.keybinds.closing_draft = s.keybinds.draft.take();
                            s.keybinds.draft_focus = KeybindDraftFocus::None;
                            s.keybinds.capturing = None;
                            s.keybinds.held_mods.clear();
                            persist = true;
                        }
                    }
                }
                true
            }
            SettingsHit::KeybindsDraftCancel => {
                if let Some(s) = self.settings.as_mut() {
                    if let Some(d) = s.keybinds.draft.take() {
                        s.keybinds.closing_draft = Some(d);
                    }
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                }
                true
            }
            SettingsHit::KeybindsDraftDelete => {
                if let Some(s) = self.settings.as_ref() {
                    if let Some(id) = s.keybinds.draft.as_ref().and_then(|d| d.editing_id.clone()) {
                        if let Some(bind) = s.keybinds.binds.iter().find(|b| b.id == id) {
                            let chord = bind.chord_parts().join(" + ");
                            open_delete_modal = Some((bind.id.clone(), bind.label.clone(), chord));
                        }
                    }
                }
                true
            }
            _ => false,
        };
        if open_reset_modal {
            self.open_reset_keybinds_modal();
        }
        if let Some((id, label, chord)) = open_delete_modal {
            self.open_delete_keybind_modal(id, label, chord);
        }
        if scroll_to_composer {
            if let Some(model) = self.settings_model_for(None, None, String::new()) {
                let layout = crate::render::paint::with_pref_layout(
                    crate::render::paint::settings_layout_for(&model, model.height, model.page),
                    &model,
                );
                let top = section_top(&layout);
                let target = (top - layout.pane.y - 24.0).max(0.0);
                if let Some(s) = self.settings.as_mut() {
                    s.scroll_target = target.min(s.scroll_limit.max(target));
                }
            }
        }
        if persist {
            self.persist_keybinds();
        }
        if handled {
            if let Some(pos) = self.settings.as_ref().and_then(|s| s.pointer_pos) {
                let next_hover = self.settings_hit_at(pos.0, pos.1);
                if let Some(s) = self.settings.as_mut() {
                    s.hover = next_hover;
                }
                self.sync_settings_cursor_shape();
            }
            self.dirty_settings = true;
        }
        handled
    }

    pub(super) fn settings_keybinds_key(&mut self, event: &KeyEvent) -> bool {
        if self.page != SettingsPage::Keybinds {
            return false;
        }
        let capturing = self
            .settings
            .as_ref()
            .and_then(|s| s.keybinds.capturing.clone());
        if let Some(target) = capturing {
            let sym = event.keysym;
            if sym == Keysym::Escape {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.capturing = None;
                    s.keybinds.held_mods.clear();
                }
                self.dirty_settings = true;
                return true;
            }
            let mut mods = Vec::new();
            if self.super_pressed || matches!(sym, Keysym::Super_L | Keysym::Super_R) {
                mods.push("SUPER".to_owned());
            }
            if self.ctrl_pressed || matches!(sym, Keysym::Control_L | Keysym::Control_R) {
                mods.push("CTRL".to_owned());
            }
            if self.alt_pressed || matches!(sym, Keysym::Alt_L | Keysym::Alt_R) {
                mods.push("ALT".to_owned());
            }
            if self.shift_pressed || matches!(sym, Keysym::Shift_L | Keysym::Shift_R) {
                mods.push("SHIFT".to_owned());
            }
            let is_mod_only = matches!(
                sym,
                Keysym::Super_L
                    | Keysym::Super_R
                    | Keysym::Control_L
                    | Keysym::Control_R
                    | Keysym::Alt_L
                    | Keysym::Alt_R
                    | Keysym::Shift_L
                    | Keysym::Shift_R
                    | Keysym::Meta_L
                    | Keysym::Meta_R
                    | Keysym::ISO_Level3_Shift
            );
            if is_mod_only {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.held_mods = canonical_mods(&mods);
                }
                self.dirty_settings = true;
                return true;
            }
            let key_name = keysym_to_kit_name(sym, event.utf8.as_deref());
            if key_name.is_empty() {
                return true;
            }
            self.record_chord(target, canonical_mods(&mods), key_name, false);
            return true;
        }

        let focus = self
            .settings
            .as_ref()
            .map(|s| (s.keybinds.filter_focused, s.keybinds.draft_focus));
        let Some((filter_focused, draft_focus)) = focus else {
            return false;
        };
        if !filter_focused && draft_focus == KeybindDraftFocus::None {
            return false;
        }
        match event.keysym {
            Keysym::Escape => {
                if let Some(s) = self.settings.as_mut() {
                    s.keybinds.filter_focused = false;
                    s.keybinds.draft_focus = KeybindDraftFocus::None;
                }
                self.dirty_settings = true;
                return true;
            }
            Keysym::Return | Keysym::KP_Enter => {
                if draft_focus != KeybindDraftFocus::None {
                    self.activate_keybinds_hit(SettingsHit::KeybindsDraftSave);
                } else if let Some(s) = self.settings.as_mut() {
                    s.keybinds.filter_focused = false;
                    self.dirty_settings = true;
                }
                return true;
            }
            Keysym::BackSpace => {
                if let Some(s) = self.settings.as_mut() {
                    let target = if filter_focused {
                        s.keybinds.tab_fade = 0.72;
                        &mut s.keybinds.filter_query
                    } else if let Some(draft) = s.keybinds.draft.as_mut() {
                        match draft_focus {
                            KeybindDraftFocus::Command => &mut draft.command_text,
                            KeybindDraftFocus::Label => &mut draft.label,
                            KeybindDraftFocus::None => return false,
                        }
                    } else {
                        return false;
                    };
                    target.pop();
                }
                self.caret_blink.reset(unix_millis_now());
                self.dirty_settings = true;
                return true;
            }
            _ => {}
        }
        if !self.ctrl_pressed && !self.alt_pressed && !self.super_pressed {
            if let Some(text) = event.utf8.as_deref() {
                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                if !clean.is_empty() {
                    if let Some(s) = self.settings.as_mut() {
                        let target = if filter_focused {
                            s.keybinds.tab_fade = 0.72;
                            &mut s.keybinds.filter_query
                        } else if let Some(draft) = s.keybinds.draft.as_mut() {
                            match draft_focus {
                                KeybindDraftFocus::Command => &mut draft.command_text,
                                KeybindDraftFocus::Label => &mut draft.label,
                                KeybindDraftFocus::None => return false,
                            }
                        } else {
                            return false;
                        };
                        if target.len() + clean.len() <= 240 {
                            target.push_str(&clean);
                        }
                    }
                    self.caret_blink.reset(unix_millis_now());
                    self.dirty_settings = true;
                    return true;
                }
            }
        }
        false
    }
}

fn keysym_to_kit_name(sym: Keysym, utf8: Option<&str>) -> String {
    match sym {
        Keysym::Return | Keysym::KP_Enter => "Return".to_owned(),
        Keysym::Escape => "Escape".to_owned(),
        Keysym::space => "space".to_owned(),
        Keysym::Tab => "Tab".to_owned(),
        Keysym::BackSpace => "BackSpace".to_owned(),
        Keysym::Delete => "Delete".to_owned(),
        Keysym::Left => "left".to_owned(),
        Keysym::Right => "right".to_owned(),
        Keysym::Up => "up".to_owned(),
        Keysym::Down => "down".to_owned(),
        Keysym::Home => "Home".to_owned(),
        Keysym::End => "End".to_owned(),
        Keysym::Page_Up => "Prior".to_owned(),
        Keysym::Page_Down => "Next".to_owned(),
        Keysym::Print => "Print".to_owned(),
        Keysym::period => "period".to_owned(),
        Keysym::comma => "comma".to_owned(),
        Keysym::slash => "slash".to_owned(),
        Keysym::minus => "minus".to_owned(),
        Keysym::equal => "equal".to_owned(),
        Keysym::F1 => "F1".to_owned(),
        Keysym::F2 => "F2".to_owned(),
        Keysym::F3 => "F3".to_owned(),
        Keysym::F4 => "F4".to_owned(),
        Keysym::F5 => "F5".to_owned(),
        Keysym::F6 => "F6".to_owned(),
        Keysym::F7 => "F7".to_owned(),
        Keysym::F8 => "F8".to_owned(),
        Keysym::F9 => "F9".to_owned(),
        Keysym::F10 => "F10".to_owned(),
        Keysym::F11 => "F11".to_owned(),
        Keysym::F12 => "F12".to_owned(),
        Keysym::XF86_AudioMute => "XF86AudioMute".to_owned(),
        Keysym::XF86_AudioMicMute => "XF86AudioMicMute".to_owned(),
        Keysym::XF86_AudioRaiseVolume => "XF86AudioRaiseVolume".to_owned(),
        Keysym::XF86_AudioLowerVolume => "XF86AudioLowerVolume".to_owned(),
        Keysym::XF86_MonBrightnessUp => "XF86MonBrightnessUp".to_owned(),
        Keysym::XF86_MonBrightnessDown => "XF86MonBrightnessDown".to_owned(),
        Keysym::XF86_AudioPlay => "XF86AudioPlay".to_owned(),
        Keysym::XF86_AudioPause => "XF86AudioPause".to_owned(),
        Keysym::XF86_AudioNext => "XF86AudioNext".to_owned(),
        Keysym::XF86_AudioPrev => "XF86AudioPrev".to_owned(),
        _ => {
            if let Some(ch) = utf8.and_then(|s| s.chars().next()) {
                if ch.is_ascii_alphanumeric() {
                    return ch.to_ascii_uppercase().to_string();
                }
            }
            let raw = sym.raw();
            if (0x20..=0x7e).contains(&raw) {
                let ch = raw as u8 as char;
                if ch.is_ascii_alphanumeric() {
                    return ch.to_ascii_uppercase().to_string();
                }
            }
            String::new()
        }
    }
}
