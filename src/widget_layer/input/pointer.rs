// SPDX-License-Identifier: LicenseRef-Unknown
//! Target regions, media/widget hit regions and pointer press/release handling.

use super::*;

impl WidgetInput {
    pub fn update_targets(&mut self, lists: &[&WidgetDrawList]) {
        let targets = lists
            .iter()
            .flat_map(|list| list.targets.iter().map(|t| (list.uid.clone(), *t)))
            .collect::<Vec<_>>();
        let widget_targets = lists
            .iter()
            .flat_map(|list| list.widget_targets.iter().map(|t| (list.uid.clone(), *t)))
            .collect::<Vec<_>>();
        let media_changed = self.targets != targets;
        let widget_changed = self.widget_targets != widget_targets;
        if !media_changed && !widget_changed {
            return;
        }
        if media_changed {
            self.cancel();
            self.hover = None;
            self.buttons = targets
                .iter()
                .map(|(id, t)| (id.clone(), t.action, ButtonMotion::default()))
                .collect();
            self.transitions = targets.iter().map(|_| Transition::default()).collect();
            self.targets = targets;
        }
        if widget_changed {
            self.pressed_widget = None;
            self.hover_widget = None;
            self.icon_hover = None;
            self.icon_pressed = None;
            self.icon_drag = None;
            self.widget_targets = widget_targets;
            self.hover_target = 0.0;
        }
    }

    /// Input region rectangles for the layer surface. In edit mode the whole
    /// board grabs the pointer (matching Lucid's full-screen mask).
    pub fn regions(&self) -> Vec<[i32; 4]> {
        let full = self.edit.is_active()
            || self.desktop_field
            || self.menu.is_some()
            || self.panel.open
            || self.desktop_menu.open
            || self.icon_confirm.is_some()
            || self.text_edit.is_some()
            || self.marquee.is_some()
            || self.press_drag.is_some();
        if full {
            let w = self.edit.screen_w.ceil().max(1.0) as i32;
            let h = self.edit.screen_h.ceil().max(1.0) as i32;
            if w > 1 && h > 1 {
                return vec![[0, 0, w, h]];
            }
        }
        let mut out = Vec::with_capacity(self.targets.len() + self.widget_targets.len());
        for (_, t) in &self.targets {
            out.push(bounds_region(t.bounds));
        }
        for (_, t) in &self.widget_targets {
            let rect = bounds_region(t.bounds);
            if !out.contains(&rect) {
                out.push(rect);
            }
        }
        out
    }

    /// Input regions for the sheets surface (panel/menus/toolbar/drag):
    /// fullscreen while any sheet is open (modal grab), empty otherwise
    /// so pointer falls through to the widgets surface below.
    pub fn sheet_regions(&self) -> Vec<[i32; 4]> {
        // NOTE: `desktop_field` must NOT be in this list — it is true in
        // normal operation, and this surface sits in Overlay above all
        // windows: a fullscreen region here swallows every pointer
        // event session-wide.
        let open = self.edit.is_active()
            || self.menu.is_some()
            || self.panel.open
            || self.desktop_menu.open
            || self.icon_confirm.is_some()
            || self.text_edit.is_some()
            || self.marquee.is_some()
            || self.press_drag.is_some();
        if !open {
            return Vec::new();
        }
        let w = self.edit.screen_w.ceil().max(1.0) as i32;
        let h = self.edit.screen_h.ceil().max(1.0) as i32;
        if w > 1 && h > 1 {
            vec![[0, 0, w, h]]
        } else {
            Vec::new()
        }
    }

    pub fn widget_regions(&self) -> Vec<[i32; 4]> {
        self.widget_targets
            .iter()
            .map(|(_, t)| bounds_region(t.bounds))
            .collect()
    }

    pub fn cancel(&mut self) {
        self.pressed = None;
        self.pressed_widget = None;
        self.preview = None;
    }

    pub fn leave(&mut self) {
        self.text_drag = false;
        self.panel_search_drag = false;
        self.text_press = false;
        self.hover = None;
        self.hover_widget = None;
        self.hover_target = 0.0;
        self.icon_drag = None;
        self.badge_hover = None;
        self.toolbar_hover = None;
        self.panel.tile_press = None;
        self.panel.pressed = None;
        self.panel.hover = None;
        if self.spot_row.take().is_some() && self.spot_uid.is_some() {
            self.spot_uid = None;
            self.spot_timer = 0.0;
        }
        self.cancel();
    }

    pub fn motion(&mut self, x: f32, y: f32) {
        if self.panel.open || self.menu.is_some() || self.desktop_menu.open {
            self.hover = None;
            self.hover_widget = None;
            self.hover_target = 0.0;
            return;
        }
        self.hover = self
            .targets
            .iter()
            .rev()
            .find(|(_, t)| t.bounds.contains(x, y))
            .cloned();
        let next_widget = self
            .widget_targets
            .iter()
            .rev()
            .find(|(_, t)| t.bounds.contains(x, y))
            .cloned();
        self.hover_widget = next_widget;
        self.hover_target = if self.hover_widget.is_some() {
            1.0
        } else {
            0.0
        };
        if let Some((_, t)) = &self.pressed {
            if t.action == MediaControl::Seek && t.bounds.w.is_finite() && t.bounds.w.abs() > 1e-4 {
                self.preview = Some(((x - t.bounds.x) / t.bounds.w).clamp(0.0, 1.0) as f64);
            }
        }
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.cancel();
        self.motion(x, y);
        self.pressed = self.hover.clone();
        // Media controls layered over a widget card win the press; otherwise the
        // topmost widget action (tile/day/username) takes it.
        if self.pressed.is_none() {
            self.pressed_widget = self.hover_widget.clone();
        }
        self.motion(x, y);
    }

    pub(super) fn release_common(&mut self, x: f32, y: f32) -> WidgetRelease {
        self.motion(x, y);
        let mut widget = None;
        let mut uid = None;
        if let Some(pressed) = self.pressed_widget.take() {
            let matched = self
                .hover_widget
                .as_ref()
                .is_some_and(|(hover_uid, hover_target)| {
                    *hover_uid == pressed.0
                        && hover_target.action == pressed.1.action
                        && hover_target.bounds == pressed.1.bounds
                });
            if matched {
                uid = Some(pressed.0);
                widget = Some(pressed.1.action);
            }
        }
        let media = self.pressed.take().and_then(|pressed| {
            let action = pressed.1.action;
            (action == MediaControl::Seek || self.hover.as_ref() == Some(&pressed))
                .then_some(action)
        });
        if let (Some(uid), Some(action)) = (uid.clone(), widget) {
            self.pending_widget_action = Some((uid, action));
        }
        WidgetRelease { media, widget, uid }
    }

    pub fn release(&mut self, x: f32, y: f32) -> Option<MediaControl> {
        self.release_common(x, y).media
    }

    /// Additive release entry point for new wayland glue: returns both the
    /// media control and any widget action (Clock, Weather, SystemMetric,
    /// GithubProfile/GithubEditUser/GithubDay, …).
    pub fn release_pointer(&mut self, x: f32, y: f32) -> WidgetRelease {
        self.release_common(x, y)
    }

    pub fn release_widget(&mut self, x: f32, y: f32) -> Option<WidgetAction> {
        self.release_common(x, y).widget
    }

    pub fn release_action(&mut self, x: f32, y: f32) -> Option<WidgetAction> {
        self.release_widget(x, y)
    }

    pub fn take_widget_action(&mut self) -> Option<(String, WidgetAction)> {
        self.pending_widget_action.take()
    }

    pub fn take_action(&mut self) -> Option<WidgetAction> {
        self.pending_widget_action.take().map(|(_, action)| action)
    }

    pub fn pending_action(&self) -> Option<(String, WidgetAction)> {
        self.pending_widget_action.clone()
    }

    /// Right-click / context action under the pointer.
    pub fn context_target(&self, x: f32, y: f32) -> Option<(String, WidgetAction)> {
        self.widget_targets
            .iter()
            .rev()
            .find(|(_, t)| t.bounds.contains(x, y))
            .map(|(uid, t)| (uid.clone(), t.action))
    }

    pub fn secondary_press(&mut self, x: f32, y: f32) -> Option<(String, WidgetAction)> {
        self.cancel();
        self.motion(x, y);
        let hit = self.hover_widget.clone();
        self.pressed_widget = hit.clone();
        hit.map(|(uid, t)| (uid, t.action))
    }

    pub fn secondary_release(&mut self, x: f32, y: f32) -> Option<(String, WidgetAction)> {
        self.motion(x, y);
        let pressed = self.pressed_widget.take()?;
        let matched = self.hover_widget.as_ref().is_some_and(|(uid, target)| {
            *uid == pressed.0
                && target.action == pressed.1.action
                && target.bounds == pressed.1.bounds
        });
        matched.then(|| (pressed.0, pressed.1.action))
    }

    pub fn hovered_widget(&self) -> Option<(&str, WidgetAction)> {
        self.hover_widget
            .as_ref()
            .map(|(uid, t)| (uid.as_str(), t.action))
    }

    pub fn hovered_widget_uid(&self) -> Option<&str> {
        self.hover_widget.as_ref().map(|(uid, _)| uid.as_str())
    }

    pub fn hovered_action(&self) -> Option<WidgetAction> {
        self.hover_widget.as_ref().and_then(|(_, t)| {
            if t.action == WidgetAction::Card {
                None
            } else {
                Some(t.action)
            }
        })
    }

    pub fn hover_progress(&self) -> f32 {
        self.hover_progress
    }
}
