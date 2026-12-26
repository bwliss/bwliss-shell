// SPDX-License-Identifier: MPL-2.0
//! Native xdg_popup surface hosting the Configure System pick list.
//!
//! Pick lists (font family dropdowns, and any future combo row) are painted
//! with libglint's `ComboBox`/`Menu` core on their own xdg_popup surface, so
//! they composite above the settings window with compositor blur and can
//! never be overdrawn by scrolled page content.

use super::*;
use crate::render::paint::{settings_layout_for, with_pref_layout, FontPanelLayout, FONT_ITEM_H};
use smithay_client_toolkit::reexports::protocols::xdg::shell::client::xdg_positioner;

const FONT_PANEL_PAD: f32 = 6.0;
const FONT_SEARCH_H: f32 = 36.0;
/// Logical pixels kept clear around a popup card for its shadow falloff.
const POPUP_MARGIN: f32 = 24.0;

impl App {
    /// Window-space popup geometry for the open font dropdown.
    pub(super) fn settings_popup_geometry(&self) -> Option<(FontPanelLayout, Rect, bool)> {
        let settings = self.settings.as_ref()?;
        if !settings.visible || settings.font_dropdown.is_none() {
            return None;
        }
        let model = self.settings_model_for(None, None, String::new())?;
        let content_height = settings.content_height.max(model.height);
        let scroll = settings.scroll;
        let mut probe = model.clone();
        probe.content_scroll = scroll;
        let layout = with_pref_layout(
            settings_layout_for(&probe, content_height, model.page),
            &probe,
        );
        let key = probe.font_dropdown.as_ref()?.key;
        let row = layout.pref_rows.iter().find(|row| row.key == key)?;
        let panel = row.font_panel.as_ref()?.clone();
        let trigger = Rect {
            x: row.control_rect.x,
            y: row.control_rect.y - scroll,
            w: row.control_rect.w,
            h: row.control_rect.h,
        };
        let above = panel.panel.bottom() <= row.control_rect.y - 3.0;
        Some((panel, trigger, above))
    }

    /// Keeps the xdg_popup in step with `settings.font_dropdown`; called from
    /// every settings render/tick.
    pub(super) fn sync_settings_popup(&mut self) {
        if self
            .settings_popup
            .as_ref()
            .is_some_and(|popup| popup.done || popup.failed)
        {
            self.settings_popup = None;
            self.close_font_dropdown(false);
            self.dirty_settings = true;
            return;
        }
        let want = self.settings_is_visible()
            && self
                .settings
                .as_ref()
                .is_some_and(|settings| settings.font_dropdown.is_some());
        if !want {
            if self.settings_popup.take().is_some() {
                self.dirty_settings = true;
            }
            return;
        }
        let Some((panel, _trigger, _above)) = self.settings_popup_geometry() else {
            return;
        };
        let scroll = self.settings.as_ref().map_or(0.0, |s| s.scroll);
        // The card sits inset by POPUP_MARGIN inside a larger surface so
        // its shadow falls off inside the surface instead of clipping
        // square at the edges.
        let origin = (
            panel.panel.x - POPUP_MARGIN,
            panel.panel.y - scroll - POPUP_MARGIN,
        );
        let size = (
            (panel.panel.w + 2.0 * POPUP_MARGIN).round().max(1.0) as u32,
            (panel.panel.h + 2.0 * POPUP_MARGIN).round().max(1.0) as u32,
        );
        if let Some(popup) = self.settings_popup.as_mut() {
            if popup.origin != origin {
                // The page scrolled while the list was open; reposition by
                // recreating the popup surface at the new anchor.
                self.settings_popup = None;
            } else {
                if popup.logical_w != size.0 || popup.logical_h != size.1 {
                    popup.logical_w = size.0;
                    popup.logical_h = size.1;
                    popup.dirty = true;
                }
                popup.dirty = true;
                return;
            }
        }
        let Some(parent) = self
            .settings
            .as_ref()
            .map(|settings| settings.window.xdg_surface().clone())
        else {
            return;
        };
        let positioner = match XdgPositioner::new(&self.xdg_shell) {
            Ok(positioner) => positioner,
            Err(err) => {
                atomical::log_prod!("Bwliss: settings popup positioner: {err}");
                return;
            }
        };
        let (w_i, h_i) = (size.0 as i32, size.1 as i32);
        positioner.set_size(w_i, h_i);
        // Surface top-left lands on the inset origin; the card inside
        // then sits exactly on the panel geometry (which already
        // flips above the trigger when the pane bottom is near).
        positioner.set_anchor_rect(origin.0.round() as i32, origin.1.round() as i32, 1, 1);
        positioner.set_anchor(xdg_positioner::Anchor::TopLeft);
        positioner.set_gravity(xdg_positioner::Gravity::BottomRight);
        positioner.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::SlideX
                | xdg_positioner::ConstraintAdjustment::SlideY,
        );
        match Popup::new(
            &parent,
            &positioner,
            &self.qh,
            &self.compositor_state,
            &self.xdg_shell,
        ) {
            Ok(popup) => {
                self.track_fractional_surface(popup.wl_surface());
                self.settings_popup = Some(SettingsPopupSurface {
                    popup,
                    target: None,
                    configured: false,
                    done: false,
                    failed: false,
                    dirty: true,
                    logical_w: size.0,
                    logical_h: size.1,
                    origin,
                });
            }
            Err(err) => atomical::log_error!("Bwliss: settings popup create failed ({err})"),
        }
    }

    /// Routes pointer events received on the popup surface back through the
    /// settings pointer handler in window coordinates.
    pub(super) fn settings_popup_pointer(&mut self, kind: &PointerEventKind, position: (f64, f64)) {
        let origin = self
            .settings_popup
            .as_ref()
            .map(|p| p.origin)
            .unwrap_or((0.0, 0.0));
        let win = (
            position.0 + f64::from(origin.0),
            position.1 + f64::from(origin.1),
        );
        self.settings_pointer(kind, win);
    }

    /// Builds and paints the popup scene with libglint's ComboBox/Menu core.
    pub(super) fn render_settings_popup(&mut self) {
        self.sync_settings_popup();
        let Some(mut popup) = self.settings_popup.take() else {
            return;
        };
        if !popup.configured || !popup.dirty {
            self.settings_popup = Some(popup);
            return;
        }
        let Some((panel, _trigger, _above)) = self.settings_popup_geometry() else {
            self.settings_popup = Some(popup);
            return;
        };
        let Some(model) = self.settings_model_for(None, None, String::new()) else {
            self.settings_popup = Some(popup);
            return;
        };
        let Some(dropdown) = model.font_dropdown.as_ref() else {
            self.settings_popup = Some(popup);
            return;
        };
        let theme = self
            .theme
            .with_accent_punch(self.look.accent_punch)
            .with_surface_tint_and_darkness(self.look.surface_tint, self.look.surface_darkness);
        let glass = self.look.glass_alpha.clamp(0.94, 1.0);
        let mut scene = Scene::new([0.0; 4]);
        // Build a glint ComboBox view from the live Bwliss font-dropdown
        // state; its popup painter draws the card, search field and rows
        // through the shared Menu core.
        let current_raw = bwliss_shell::prefs_schema::current_choice_with(
            &model.pref_look,
            &model.pref_extra,
            dropdown.key,
        )
        .unwrap_or_default();
        let current = bwliss_shell::prefs_schema::pref_dropdown_options_for_key(dropdown.key)
            .and_then(|opts| opts.iter().find(|opt| opt.value == current_raw))
            .map_or(current_raw, |opt| opt.label.to_owned());
        let selected_index = dropdown
            .families
            .iter()
            .position(|family| family.eq_ignore_ascii_case(&current));
        let mut combo =
            glint::dropdown::ComboBox::new((*dropdown.families).clone(), selected_index);
        combo.set_filter(dropdown.filter.clone());
        combo.cursor = dropdown.filter_cursor.min(dropdown.filter.len());
        combo.anchor = dropdown.filter_anchor.min(dropdown.filter.len());
        combo.highlighted = dropdown.highlighted;
        combo.first_visible = dropdown.first_visible;
        let local = |rect: Rect, origin: (f32, f32)| Rect {
            x: rect.x - origin.0,
            y: rect.y - origin.1,
            w: rect.w,
            h: rect.h,
        };
        let origin = (panel.panel.x - POPUP_MARGIN, panel.panel.y - POPUP_MARGIN);
        let card = Rect::new(POPUP_MARGIN, POPUP_MARGIN, panel.panel.w, panel.panel.h);
        let layout = glint::dropdown::ComboBoxPopupLayout {
            card,
            search: local(panel.search, origin),
            list: local(panel.list, origin),
            track: local(panel.track, origin),
            thumb: local(panel.thumb, origin),
            rows: panel
                .items
                .iter()
                .map(|(_, rect, filtered_index)| (*filtered_index, 0usize, local(*rect, origin)))
                .collect(),
            total: panel.total,
            first_visible: panel.first_visible,
            visible_rows: panel.visible_rows,
        };
        // Entry indices in the full families list, so selected/checked state
        // maps back to the right family.
        let query = dropdown.filter.trim().to_lowercase();
        let filtered: Vec<usize> = dropdown
            .families
            .iter()
            .enumerate()
            .filter(|(_, family)| query.is_empty() || family.to_lowercase().contains(&query))
            .map(|(index, _)| index)
            .collect();
        let mut layout = layout;
        for (row, (_, _, filtered_index)) in layout.rows.iter_mut().zip(panel.items.iter()) {
            row.1 = filtered
                .get(*filtered_index)
                .copied()
                .unwrap_or(*filtered_index);
        }
        let style = glint::dropdown::ComboBoxStyle {
            width: card.w,
            max_height: card.h,
            field_size: 14.0,
            field_pad_x: 16.0,
            radius: 16.0,
            row_h: FONT_ITEM_H,
            search_h: FONT_SEARCH_H,
            visible_rows: panel.visible_rows.max(1),
            popup_pad: FONT_PANEL_PAD,
            font_size: 13.5,
            search_size: 13.0,
            show_search: None,
        };
        let settings = self.settings.as_ref();
        let scrolling = settings
            .and_then(|state| state.font_scroll)
            .is_some_and(|(current, target)| (current - target).abs() > 0.001);
        let highlight = if settings.is_some_and(|state| state.font_pointer_navigation) {
            match settings.and_then(|state| state.hover.as_ref()) {
                Some(SettingsHit::PrefFontChoice(_, family)) if !scrolling => panel
                    .items
                    .iter()
                    .find(|(name, _, _)| name == family)
                    .map(|(_, _, index)| *index),
                _ => None,
            }
        } else {
            Some(dropdown.highlighted)
        };
        let mut rows = Scene::new([0.0; 4]);
        combo.paint_popup_layers(
            &mut scene,
            Some(&mut rows),
            &layout,
            (0.0, 0.0),
            1.0,
            1.0,
            1.0,
            &theme,
            glass,
            &style,
            model.caret_visible,
            highlight,
            self.motion.settings.font_sb.progress(),
        );
        if popup.target.is_none() {
            let scale = self
                .settings
                .as_ref()
                .map_or(1.0, |settings| settings.scale);
            let (display, handle) = raw_handles(&self.conn, popup.popup.wl_surface());
            match self.renderer.create_surface(display, handle) {
                Ok(surface) => {
                    let _ = self.renderer.ensure_adapter_for_surface(&surface);
                    match self.renderer.create_target(
                        surface,
                        true,
                        popup.logical_w,
                        popup.logical_h,
                        scale,
                    ) {
                        Ok(target) => popup.target = Some(target),
                        Err(err) => {
                            atomical::log_prod!("Bwliss: settings popup target: {err}");
                            popup.failed = true;
                        }
                    }
                }
                Err(err) => {
                    atomical::log_prod!("Bwliss: settings popup surface: {err}");
                    popup.failed = true;
                }
            }
        }
        if let Some(target) = popup.target.as_mut() {
            if target.logical_w != popup.logical_w || target.logical_h != popup.logical_h {
                target.resize(
                    self.renderer.device(),
                    popup.logical_w,
                    popup.logical_h,
                    target.scale,
                );
            }
            match self.renderer.render_layers(target, &[&scene, &rows]) {
                Ok(RenderOutcome::Presented) => popup.dirty = false,
                Ok(RenderOutcome::Deferred) => {}
                Err(err) => atomical::log_prod!("Bwliss: settings popup render: {err}"),
            }
        }
        self.settings_popup = Some(popup);
    }
}
