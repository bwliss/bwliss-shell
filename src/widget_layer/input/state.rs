// SPDX-License-Identifier: LicenseRef-Unknown
//! State accessors, hover/animation progress and desktop sheet cleanup.

use super::*;

impl WidgetInput {
    pub fn animating(&self) -> bool {
        self.buttons
            .iter()
            .zip(&self.transitions)
            .any(|((_, _, value), anim)| *value != anim.end)
            || (self.hover_progress - self.hover_target).abs() > 1e-4
            || !self.shade.settled()
            || self.menu.as_ref().is_some_and(|menu| !menu.reveal.settled())
            || !self.panel.reveal.settled()
            || !self.desktop_menu.reveal.settled()
            || self.panel.ghost.is_some()
    }


    /// Interface scale for sheet geometry (1.0 until the glue syncs).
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


    /// Syncs sheet geometry inputs from the live look config. Called every
    /// frame by the poll loop and again at paint time.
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
            if self.bar_bottom { bar_clear.max(dock_reserve) } else { dock_reserve },
        );
        self.top_clear = if self.bar_bottom { 0.0 } else { bar_clear };
        self.bottom_clear = if look.dock.enabled {
            dock_reserve + self.dp(30.0)
        } else if self.bar_bottom {
            bar_clear
        } else {
            0.0
        };
    }


    /// Immersive edit is up (explicit edit toggle or the widget panel).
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
        self.edit.is_dragging()
            || self.press_drag.as_ref().is_some_and(|drag| drag.started)
            || self
                .panel
                .ghost
                .as_ref()
                .is_some_and(|ghost| ghost.carried)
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
            value.scale_delta = blend(
                anim.start.scale_delta,
                end.scale_delta,
                cubic_bezier_ease(phase(350.0), 0.42, 1.67, 0.21, 0.9),
            );
            value.morph = blend(anim.start.morph, end.morph, curve_standard(phase(500.0)));
            value.rotation = blend(
                anim.start.rotation,
                end.rotation,
                cubic_bezier_ease(phase(650.0), 0.39, 1.29, 0.35, 0.98),
            );
            changed = true;
        }
        // Smooth card/tile hover (fast effects 150ms, snap under reduced motion).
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
        let desktop_fired = self.advance_desktop(dt, look, reduced);
        changed || desktop_fired || self.animating()
    }


    pub(super) fn advance_desktop(&mut self, dt: f32, look: &LookConfig, reduced: bool) -> bool {
        let mut fired = false;
        self.sync_look(look);
        let secs_per_ms = spatial_duration_secs(look, 1000.0, reduced) / 1000.0;

        // Shade follows immersive edit (Lucid Desktop shade).
        self.shade.retarget(
            if self.edit.is_active() { 1.0 } else { 0.0 },
            DUR_SHADE,
            DUR_SHADE,
            secs_per_ms,
        );
        self.shade.step(dt, CURVE_OUT_CUBIC, CURVE_IN_CUBIC);

        // Options sheet reveal; drop the state once faded out.
        if let Some(menu) = self.menu.as_mut() {
            menu.reveal.retarget(
                if menu.open { 1.0 } else { 0.0 },
                DUR_MENU_ENTER,
                DUR_MENU_EXIT,
                secs_per_ms,
            );
            menu.reveal
                .step(dt, CURVE_DEFAULT_SPATIAL, CURVE_IN_CUBIC);
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| !menu.open && menu.reveal.value <= 0.01)
        {
            self.menu = None;
            self.edit.open_menu(None);
        }

        // Panel sheet: slides away while a card is in hand or being edited.
        if self.panel.open || self.panel.reveal.value > 0.01 {
            let outward = self.panel.away(
                self.edit.is_dragging(),
                self.menu.is_some(),
                self.text_edit.is_some(),
            );
            let target = if self.panel.open && !outward { 1.0 } else { 0.0 };
            self.panel
                .reveal
                .retarget(target, DUR_PANEL_ENTER, DUR_PANEL_EXIT, secs_per_ms);
            self.panel
                .reveal
                .step(dt, CURVE_EMPHASIZED_DECEL, CURVE_EMPHASIZED_ACCEL);
            if !self.panel.open && self.panel.reveal.value <= 0.01 {
                self.panel.reset_transient();
            }
        }

        // Empty-desktop menu reveal.
        self.desktop_menu.reveal.retarget(
            if self.desktop_menu.open { 1.0 } else { 0.0 },
            DUR_DESKTOP_ENTER,
            DUR_DESKTOP_EXIT,
            secs_per_ms,
        );
        self.desktop_menu
            .reveal
            .step(dt, CURVE_EMPHASIZED_DECEL, CURVE_OUT_CUBIC);
        if !self.desktop_menu.open && self.desktop_menu.reveal.value <= 0.01 {
            self.desktop_menu.rows.clear();
            self.desktop_menu.lit = None;
            self.desktop_menu.pressed = None;
        }

        // Ghost lift/drop-out motion.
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

        // Spot flash (1100ms) and remove-all arming (3000ms).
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

        // Delayed desktop-menu action (Lucid chosenTimer).
        if let Some((id, left)) = self.pending_desktop.as_mut() {
            *left -= dt.max(0.0) / secs_per_ms.max(1e-6);
            if *left <= 0.0 {
                self.pending_desktop_ready = Some(std::mem::take(id));
                self.pending_desktop = None;
                fired = true;
            }
        }
        fired
    }


    pub fn take_pending_desktop_action(&mut self) -> Option<String> {
        self.pending_desktop_ready.take()
    }


    pub fn changed_now(&self, board: &WidgetBoard) -> bool {
        match &self.edit.snapshot {
            Some(snapshot) => *board != *snapshot,
            None => false,
        }
    }

    /// Drops sheet state pointing at cards that no longer exist.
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
            self.text_press = false;
            self.edit.configure(None);
        }
        if self
            .spot_uid
            .as_ref()
            .is_some_and(|uid| board.instance(uid).is_none())
        {
            self.spot_uid = None;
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
