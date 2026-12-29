// SPDX-License-Identifier: MPL-2.0
//! State accessors, hover/animation progress and desktop sheet.

use super::*;

impl WidgetInput {
    pub fn animating(&self) -> bool {
        self.buttons
            .iter()
            .zip(&self.transitions)
            .any(|((_, _, value), anim)| *value != anim.end)
            || (self.hover_progress - self.hover_target).abs() > 1e-4
            || !self.shade.settled()
            || self
                .menu
                .as_ref()
                .is_some_and(|menu| !menu.reveal.settled())
            || !self.panel.reveal.settled()
            || self.panel.slides.is_animating()
            || !self.panel.chip_pos.is_settled()
            || !self.panel.cat_enter.is_settled()
            || !self.desktop_menu.reveal.settled()
            || self.panel.ghost.is_some()
            || (self.panel.scroll - self.panel.scroll_target).abs() > 0.05
            || (self.panel.chip_scroll - self.panel.chip_scroll_target).abs() > 0.05
            || self.control_springs.values().any(|s| !s.is_settled())
    }

    pub fn control_spring(&mut self, key: String, target: f32) -> f32 {
        let spring = self.control_springs.entry(key).or_insert_with(|| {
            let mut s = glint::design::spatial(target, glint::motion::MotionRole::FastSpatial);
            s.snap();
            s
        });
        spring.retarget(target);
        spring.value
    }

    pub fn scale(&self) -> f32 {
        if self.ui_scale.is_finite() && self.ui_scale > 0.0 {
            self.ui_scale
        } else {
            1.0
        }
    }

    pub(super) fn dp(&self, px: f32) -> f32 {
        (px * self.scale()).round()
    }

    pub fn sync_look(&mut self, look: &LookConfig) {
        self.ui_scale = look.ui_scale;
        self.bar_bottom = look.bar.position == "bottom";
        let bar_clear = if look.bar.enabled {
            look.bar_top_margin_px() + look.dp(look.bar.height)
        } else {
            0.0
        };
        let dock_reserve = if look.dock.enabled {
            look.dp(look.dock.icon_size) + look.dp(20.0) + look.dp(look.dock.bottom_margin)
        } else {
            0.0
        };
        self.reserved = super::super::desktop::reserved_strips(
            self.scale(),
            self.bar_bottom,
            if self.bar_bottom { 0.0 } else { bar_clear },
            if self.bar_bottom {
                bar_clear.max(dock_reserve)
            } else {
                dock_reserve
            },
        );
        self.top_clear = if self.bar_bottom { 0.0 } else { bar_clear };
        self.panel.top_inset = if self.bar_bottom { 0.0 } else { bar_clear };
        self.panel.bottom_inset = if self.bar_bottom { bar_clear } else { 0.0 };
        self.bottom_clear = if look.dock.enabled {
            dock_reserve + self.dp(30.0)
        } else if self.bar_bottom {
            bar_clear
        } else {
            0.0
        };
    }

    pub fn immersive(&self) -> bool {
        self.edit.is_active() || self.panel.open
    }

    pub fn menu_uid(&self) -> Option<&str> {
        self.menu.as_ref().map(|menu| menu.uid.as_str())
    }

    pub fn panel_up(&self) -> bool {
        self.panel.open
    }

    pub fn text_editing(&self) -> bool {
        self.text_edit.is_some()
    }

    pub fn is_dragging(&self) -> bool {
        self.icon_drag.as_ref().is_some_and(|drag| drag.started)
            || self.edit.is_dragging()
            || self.press_drag.as_ref().is_some_and(|drag| drag.started)
            || self.panel.ghost.as_ref().is_some_and(|ghost| ghost.carried)
            || self.marquee.as_ref().is_some_and(|m| m.dragging)
    }

    pub fn advance(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let mut changed = false;
        for ((target, (_, _, value)), anim) in self
            .targets
            .iter()
            .zip(&mut self.buttons)
            .zip(&mut self.transitions)
        {
            let hover = self.hover.as_ref() == Some(target);
            let down = hover && self.pressed.as_ref() == Some(target);
            let mut end = ButtonMotion::default();
            match target.1.action {
                MediaControl::Toggle if hover => end.scale_delta = if down { -0.08 } else { 0.06 },
                MediaControl::Previous | MediaControl::Next if hover => {
                    end.scale_delta = if down { -0.1 } else { 0.0 };
                    end.morph = 1.0;
                    end.rotation = 20.0;
                }
                _ => (),
            }
            if end != anim.end {
                *anim = Transition {
                    start: *value,
                    end,
                    elapsed: 0.0,
                };
            }
            if *value == end {
                continue;
            }
            anim.elapsed += dt.max(0.0);
            let phase = |ms| {
                let duration = spatial_duration_secs(look, ms, reduced);
                if duration > 0.0 {
                    anim.elapsed / duration
                } else {
                    1.0
                }
            };
            let blend = |a, b, t| if t == 1.0 { b } else { a + (b - a) * t };
            let style = glint::motion::active_style();
            value.scale_delta = blend(
                anim.start.scale_delta,
                end.scale_delta,
                style.fast_spatial_curve(phase(350.0)),
            );
            value.morph = blend(anim.start.morph, end.morph, curve_standard(phase(500.0)));
            value.rotation = blend(
                anim.start.rotation,
                end.rotation,
                style.spatial_curve(phase(650.0)),
            );
            changed = true;
        }

        let hover_gap = self.hover_target - self.hover_progress;
        if hover_gap.abs() > 1e-4 {
            let duration = spatial_duration_secs(look, 150.0, reduced);
            if reduced || duration <= 1e-5 {
                self.hover_progress = self.hover_target;
            } else {
                let step = (dt.max(0.0) / duration).clamp(0.0, 1.0);
                let next = self.hover_progress + hover_gap * step;
                self.hover_progress = if (self.hover_target - next).abs() < 1e-3 {
                    self.hover_target
                } else {
                    next.clamp(0.0, 1.0)
                };
            }
            changed = true;
        }

        self.icon_poll += dt.max(0.0);
        if self.icon_poll > 0.5 {
            self.icon_poll = 0.0;
            let (w, h) = (self.edit.screen_w, self.edit.screen_h);
            if !self.icons_hidden {
                changed |= self.refresh_icons(w, h);
            }
        }
        let confirm_animating = self.icon_confirm_advance(dt, look, reduced);
        let icons_animating = self.advance_icon_anims(dt, look, reduced);
        let desktop_fired = self.advance_desktop(dt, look, reduced);
        changed || desktop_fired || confirm_animating || icons_animating || self.animating()
    }

    pub(super) fn advance_desktop(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let mut fired = false;
        self.sync_look(look);
        let secs_per_ms = spatial_duration_secs(look, 1000.0, reduced) / 1000.0;

        self.shade.retarget(
            if self.edit.is_active() { 1.0 } else { 0.0 },
            DUR_SHADE,
            DUR_SHADE,
            secs_per_ms,
        );
        self.shade.step(dt, CURVE_OUT_CUBIC, CURVE_IN_CUBIC);

        if let Some(menu) = self.menu.as_mut() {
            menu.reveal.retarget(
                if menu.open { 1.0 } else { 0.0 },
                DUR_MENU_ENTER,
                DUR_MENU_EXIT,
                secs_per_ms,
            );
            let style = glint::motion::active_style();
            menu.reveal
                .step(dt, style.spatial_control_points(), style.exit_control_points());
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| !menu.open && menu.reveal.value <= 0.01)
        {
            self.menu = None;
            self.edit.open_menu(None);
        }

        if self.panel.open || self.panel.reveal.value > 0.01 {
            let outward = self.panel.away(
                self.edit.is_dragging(),
                self.menu.as_ref().is_some_and(|menu| menu.open),
                self.text_edit.is_some(),
            );
            let target = if self.panel.open && !outward {
                1.0
            } else {
                0.0
            };
            self.panel
                .reveal
                .retarget(target, DUR_PANEL_ENTER, DUR_PANEL_EXIT, secs_per_ms);
            let style = glint::motion::active_style();
            self.panel
                .reveal
                .step(dt, style.enter_control_points(), style.exit_control_points());
            if !self.panel.open && self.panel.reveal.value <= 0.01 {
                self.panel.reset_transient();
            }
        }

        self.panel.slides.reduced_motion = reduced;
        self.panel.slides.duration = (spatial_duration_secs(look, 340.0, reduced)).max(0.05);
        if self.panel.slides.advance(dt) {
            fired = true;
        }

        {
            let follow = |current: &mut f32, target: f32| -> bool {
                if reduced {
                    if (*current - target).abs() > 0.05 {
                        *current = target;
                        return true;
                    }
                    return false;
                }
                let gap = target - *current;
                if gap.abs() <= 0.05 {
                    if gap != 0.0 {
                        *current = target;
                        return true;
                    }
                    return false;
                }
                let k = 1.0 - (-dt.max(0.0) * 18.0).exp();
                *current += gap * k;
                true
            };
            if follow(&mut self.panel.scroll, self.panel.scroll_target) {
                fired = true;
            }
            if follow(&mut self.panel.chip_scroll, self.panel.chip_scroll_target) {
                fired = true;
            }
        }

        self.desktop_menu.reveal.retarget(
            if self.desktop_menu.open { 1.0 } else { 0.0 },
            DUR_DESKTOP_ENTER,
            DUR_DESKTOP_EXIT,
            secs_per_ms,
        );
        let style = glint::motion::active_style();
        self.desktop_menu
            .reveal
            .step(dt, style.enter_control_points(), style.exit_control_points());
        if !self.desktop_menu.open && self.desktop_menu.reveal.value <= 0.01 {
            self.desktop_menu.rows.clear();
            self.desktop_menu.lit = None;
            self.desktop_menu.pressed = None;
        }

        let mut springs_active = false;
        for spring in self.control_springs.values_mut() {
            if reduced {
                if !spring.is_settled() {
                    spring.snap();
                    springs_active = true;
                }
            } else if !spring.is_settled() {
                spring.step(dt);
                springs_active = true;
            }
        }
        let _ = springs_active;

        for spring in [&mut self.panel.chip_pos, &mut self.panel.cat_enter] {
            if reduced {
                if !spring.is_settled() {
                    spring.snap();
                    fired = true;
                }
            } else if !spring.is_settled() {
                spring.step(dt);
                fired = true;
            }
        }

        let ghost_out = DUR_GHOST_OUT * secs_per_ms;
        if let Some(ghost) = self.panel.ghost.as_mut() {
            if ghost.carried {
                let dur = (DUR_GHOST_LIFT * secs_per_ms).max(1e-4);
                ghost.lift = (ghost.lift + dt.max(0.0) / dur).min(1.0);
            } else {
                let dur = ghost_out.max(1e-4);
                ghost.lift = (ghost.lift - dt.max(0.0) / dur).max(0.0);
                ghost.fade = (ghost.fade - dt.max(0.0) / dur).max(0.0);
            }
        }
        if self
            .panel
            .ghost
            .as_ref()
            .is_some_and(|ghost| !ghost.carried && ghost.fade <= 0.01)
        {
            self.panel.ghost = None;
        }

        if self.panel.open {
            if let Some(PanelHit::Row(uid)) = self.panel.hover.clone() {
                self.spot_uid = Some(uid.clone());
                self.spot_row = Some(uid);
                self.spot_timer = 1.1;
            }
        }

        if self.spot_timer > 0.0 {
            self.spot_timer -= dt.max(0.0);
            if self.spot_timer <= 0.0 {
                self.spot_uid = None;
                fired = true;
            }
        }
        if self.panel.clear_armed {
            self.panel.clear_timer -= dt.max(0.0);
            if self.panel.clear_timer <= 0.0 {
                self.panel.clear_armed = false;
            }
        }

        if let Some((id, left)) = self.pending_desktop.as_mut() {
            *left -= dt.max(0.0) / secs_per_ms.max(1e-6);
            if *left <= 0.0 {
                self.pending_desktop_ready.push_back(std::mem::take(id));
                self.pending_desktop = None;
                fired = true;
            }
        }
        fired
    }

    pub fn take_pending_desktop_action(&mut self) -> Option<String> {
        self.pending_desktop_ready.pop_front()
    }

    pub fn changed_now(&self, board: &WidgetBoard) -> bool {
        self.surface_changed
            || self
                .edit
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| *board != *snapshot)
    }

    pub fn toolbar_can_undo(&self) -> bool {
        self.surface_undo_at.is_some() || self.edit.can_undo()
    }

    pub fn prune_missing(&mut self, board: &WidgetBoard) {
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| board.instance(&menu.uid).is_none())
        {
            self.menu = None;
            self.edit.open_menu(None);
        }
        if self
            .text_edit
            .as_ref()
            .is_some_and(|(uid, _)| board.instance(uid).is_none())
        {
            self.text_edit = None;
            self.text_kind = TextFieldKind::GithubUser;
            self.text_edit_cursor = 0;
            self.text_edit_anchor = 0;
            self.text_edit_history = glint::text_input::TextEditHistory::default();
            self.text_press = false;
            self.text_drag = false;
            self.edit.configure(None);
        }
        if self
            .spot_uid
            .as_ref()
            .is_some_and(|uid| board.instance(uid).is_none())
        {
            self.spot_uid = None;
            self.spot_row = None;
        }
        if self
            .spot_row
            .as_ref()
            .is_some_and(|uid| board.instance(uid).is_none())
        {
            self.spot_row = None;
        }
        if self
            .badge_hover
            .as_ref()
            .is_some_and(|uid| board.instance(uid).is_none())
        {
            self.badge_hover = None;
        }
    }
}
